//! La même lecture sur plusieurs appareils. Ce PC mène : il garde la file et l'heure, la télé et le téléphone suivent, et chacun peut lui envoyer des commandes.
use crate::{link, link::Device, net, pulse::Clock, sound, tray::later, vlc::State, App, Entry, Main, Screen};
use serde_json::{json, Value};
use slint::Model;
use std::cell::{Cell, RefCell};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{atomic::Ordering::SeqCst, mpsc::Sender};
use std::time::{Duration, Instant};

struct Member {
    ip: Ipv4Addr, name: String, tv: bool, key: String,
    out: Option<(u32, Sender<String>)>,     // la ligne ouverte, et son numéro
    since: Instant,                         // demandé, ou perdu, depuis
    asked: bool,                            // la personne n'a pas encore répondu
    see: bool,                              // il montre l'image ou joue le son ; sinon, simple télécommande
    ready: u32,                             // la dernière lecture qu'il a préparée
    vol: f32, heard: bool,                  // son choisi exprès : vaut même à côté d'une télé
}
impl Member { fn plays(&self) -> bool { self.see && !self.asked } }
#[derive(Default)]
pub struct Cast {
    on: RefCell<Vec<Member>>, found: RefCell<Vec<Device>>, search: RefCell<Vec<PathBuf>>, looking: Cell<bool>, waved: Cell<bool>,
    n: Cell<u32>, job: Cell<Option<u64>>, media: RefCell<Option<Value>>,
    hold: Cell<Option<Instant>>, resume: Cell<bool>, calm: Cell<Option<Instant>>,      // on attend que les appareils soient prêts, puis on repart
    clock: RefCell<Clock>, said: Cell<Option<(i64, Instant, bool, f64)>>, by: RefCell<Option<String>>,
    queue: RefCell<Option<Value>>, shown: RefCell<Vec<Screen>>, last: Cell<Option<Ipv4Addr>>, speed: Cell<Option<f64>>, start: Cell<i64>,
}
/// Une avance de l'horloge plus grande que ça est un saut, pas du retard.
const JUMP: i64 = 700;
fn here() -> String { std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "PC".into()) }

impl App {
    /// Vrai si l'image ou le son sort ailleurs.
    pub fn casting(&self) -> bool { self.cast.on.borrow().iter().any(|m| m.plays()) }
    fn all(&self, v: Value) { let t = v.to_string(); for m in self.cast.on.borrow().iter() { if let Some((_, o)) = &m.out { let _ = o.send(t.clone()); } } }
    fn tell(&self, key: &str, v: Value) { if let Some((_, o)) = self.cast.on.borrow().iter().find(|m| m.key == key).and_then(|m| m.out.as_ref()) { let _ = o.send(v.to_string()); } }

    // ---- choisir

    /// Cherche les appareils ; la liste se remplit quand ils répondent.
    pub fn cast_scan(self: &Rc<Self>) {
        if self.cast.looking.replace(true) { return }
        std::thread::spawn(move || { let l = link::find(); later(move |a| {
            a.cast.looking.set(false);
            *a.cast.found.borrow_mut() = l;
            if a.ui().get_menu_open() && a.ui().get_menu_sub_of() == "cast" { a.ui().set_menu_sub(a.cast_menu().as_slice().into()) }
            a.cast_show();
            a.cast_screens()
        }) });
    }
    /// La suite du menu : les appareils trouvés.
    pub fn cast_menu(&self) -> Vec<Entry> {
        let row = |id: &str, text: &str, icon: &str| Entry { id: id.into(), text: text.into(), icon: crate::shelf::icon(icon, &self.tint()), ..Default::default() };
        let mut l: Vec<Entry> = self.cast.on.borrow().iter().map(|m| Entry { checked: true, ..row("castbox", &m.name, if m.tv { "tv" } else { "phone" }) }).collect();
        for d in self.cast.found.borrow().iter() { if !self.cast.on.borrow().iter().any(|m| m.ip == d.ip) { l.push(row(&format!("cast:{}", d.ip), &d.name, if d.tv { "tv" } else { "phone" })) } }
        // la recherche part au moment où la suite s'ouvre : rien de connu encore, c'est qu'elle est en cours
        if l.is_empty() { let first = self.cast.looking.get() || self.ui().get_menu_sub_of() != "cast"; l.push(row("no", if first { self.l("Recherche des appareils…", "Looking for devices…") } else { self.l("Aucun appareil", "No devices") }, if first { "streaming" } else { "send" })) }
        l
    }
    /// Demande à un appareil de se joindre à la lecture. Il peut demander l'accord de la personne.
    pub fn cast_join(self: &Rc<Self>, ip: Ipv4Addr) {
        if self.cast.on.borrow().iter().any(|m| m.ip == ip && (m.see || m.asked)) { return }
        if let Some(k) = self.cast.on.borrow().iter().find(|m| m.ip == ip).map(|m| m.key.clone()) { return self.cast_see(&k, true) }
        let d = self.cast.found.borrow().iter().find(|d| d.ip == ip).cloned().unwrap_or(Device { name: "RLC".into(), ip, tv: true });
        let Ok((port, key)) = link::invite(ip) else { return self.toast(self.l("Windows ne laisse pas RLC utiliser le réseau.", "RLC can't use the network.")) };
        if self.set.text("linkId").is_empty() { self.set.set("linkId", link::secret()); self.keep() }
        let id = self.set.text("linkId");
        self.cast.last.set(Some(ip));
        self.ui().set_cast_left("".into());
        self.cast.on.borrow_mut().push(Member { ip, name: d.name.clone(), tv: d.tv, key: key.clone(), out: None, since: Instant::now(), asked: true, see: true, ready: 0, vol: 1.0, heard: false });
        self.toast(&if self.fr.get() { format!("{} : accepte sur l'appareil s'il le demande.", d.name) } else { format!("{}: accept on the device if it asks.", d.name) });
        std::thread::spawn(move || { let r = link::join(ip, (&id, &here()), port, &key); later(move |a| {
            let why = match r { link::Sent::Playing => return, link::Sent::Refused => a.l("a refusé", "declined"), link::Sent::Old => a.l(": mets RLC à jour sur cet appareil", ": update RLC on that device"), link::Sent::Silent => a.l("ne répond pas", "does not answer") };
            a.cast.on.borrow_mut().retain(|m| m.key != key || m.out.is_some());
            link::forget(&key);
            a.cast_show();
            a.toast(&format!("{} {why}", d.name))
        }) });
        self.cast_show()
    }
    /// Un appareil a ouvert sa ligne : il reçoit tout de suite où on en est.
    pub fn cast_in(self: &Rc<Self>, key: &str, conn: u32, out: Sender<String>) {
        let was = self.casting();
        let Some(new) = self.cast.on.borrow_mut().iter_mut().find(|m| m.key == key).map(|m| { m.out = Some((conn, out)); m.ready = 0; std::mem::replace(&mut m.asked, false) }) else { return };
        self.tell(key, json!({ "k": "hi", "from": here(), "you": self.cast.on.borrow().iter().find(|m| m.key == key).map(|m| m.ip.to_string()) }));
        if !was { self.cast_begin() }
        else {
            if self.cast.media.borrow().is_some() { self.cast_media(Some(key)) } else { self.tell(key, json!({ "k": "idle" })) }
            if let Some(q) = &*self.cast.queue.borrow() { self.tell(key, q.clone()) }
            self.cast.said.set(None);
        }
        if new { self.toast(&if self.fr.get() { format!("Connecté à {}", self.cast_name(key)) } else { format!("Connected to {}", self.cast_name(key)) }) }
        self.cast_volumes();
        self.cast_show();
        self.cast_screens()
    }
    /// Envoie la lecture en cours, à tous ou à un seul. Une télécommande la reçoit aussi, sans la lire.
    fn cast_media(&self, key: Option<&str>) {
        let Some(mut v) = self.cast.media.borrow().clone() else { return };
        v["at"] = self.cast_at().into();
        for m in self.cast.on.borrow().iter().filter(|m| key.is_none_or(|k| k == m.key)) { v["see"] = m.see.into(); if let Some((_, o)) = &m.out { let _ = o.send(v.to_string()); } }
    }
    pub fn cast_out(self: &Rc<Self>, key: &str, conn: u32) { if let Some(m) = self.cast.on.borrow_mut().iter_mut().find(|m| m.key == key && m.out.as_ref().is_some_and(|o| o.0 == conn)) { m.out = None; m.since = Instant::now() } }
    fn cast_name(&self, key: &str) -> String { self.cast.on.borrow().iter().find(|m| m.key == key).map_or(String::new(), |m| m.name.clone()) }

    // ---- commencer, finir

    /// Le son quitte ce PC ; la lecture en cours sera envoyée au prochain passage.
    fn cast_begin(self: &Rc<Self>) {
        self.cast.job.set(None);
        self.cast.queue.replace(None);
        self.cast.said.set(None);
        self.sent.set(-1);
        self.ui().set_cast_left("".into());
        if self.engine.borrow().is_some() { self.vlc().volume(0) }
        self.cast_level()
    }
    /// Tout revient ici. `pause` : personne ne l'a demandé, rien ne doit se mettre à jouer tout seul.
    fn cast_end(self: &Rc<Self>, pause: bool) {
        let resume = self.cast.hold.take().is_some() && self.cast.resume.get();
        link::unlend();
        self.cast.media.replace(None);
        self.cast.job.set(None);      // une télécommande restée là continue de suivre
        self.sent.set(-1);
        self.ui().set_level(self.level.get());
        if self.file.borrow().is_some() { if pause { self.vlc().pause(true) } else { self.apply_level(); if resume { self.vlc().pause(false) } } }
        self.ui().set_cast_box(false)
    }
    pub fn cast_bye(&self) { self.all(json!({ "k": "bye" })) }
    /// Ramène l'image ici : tous les appareils se ferment.
    pub fn cast_home(self: &Rc<Self>) {
        self.all(json!({ "k": "bye" }));
        self.cast_slow();
        for m in self.cast.on.borrow_mut().drain(..) { link::forget(&m.key) }
        self.cast_end(false);
        self.cast_show()
    }
    fn cast_slow(self: &Rc<Self>) { if let Some(s) = self.cast.speed.take() { self.adjust("speed", s) } }
    fn cast_drop(self: &Rc<Self>, key: &str, told: bool) {
        self.tell(key, json!({ "k": "bye" }));
        let was = self.casting();
        let Some(m) = ({ let mut l = self.cast.on.borrow_mut(); l.iter().position(|m| m.key == key).map(|i| l.remove(i)) }) else { return };
        link::forget(key);
        self.cast_slow();      // parti le doigt encore posé
        if was && !self.casting() { self.cast_last(&m.name, told) }
        self.cast_volumes();
        self.cast_show();
        self.cast_screens()
    }
    /// Le dernier écran est parti : pause, et on demande quoi faire.
    fn cast_last(self: &Rc<Self>, name: &str, told: bool) {
        self.cast_end(true);
        let some = self.file.borrow().is_some();
        self.ui().set_cast_left(if told && some { name } else { "" }.into());
        if !told && some { self.say(self.l("En pause", "Paused")) }
    }
    /// L'appareil montre l'image, ou reste une simple télécommande.
    fn cast_see(self: &Rc<Self>, key: &str, on: bool) {
        let was = self.casting();
        let Some(name) = self.cast.on.borrow_mut().iter_mut().find(|m| m.key == key).map(|m| { m.see = on; m.ready = 0; m.name.clone() }) else { return };
        if on {
            if !was { self.cast_begin() } else { self.cast_media(Some(key)) }
            self.cast.said.set(None)
        } else {
            self.tell(key, json!({ "k": "blind" }));
            if was && !self.casting() { self.cast_last(&name, true) }
        }
        self.cast_volumes();
        self.cast_show();
        self.cast_screens()
    }

    // ---- le son

    /// À côté d'une vidéo déjà sonore, un appareil ajouté reste muet ; la musique, elle, sort partout.
    fn cast_volumes(&self) {
        let audio = self.ui().get_audio();
        let mut first = true;
        for m in self.cast.on.borrow().iter().filter(|m| m.plays()) {
            let v = if audio || first || m.heard { m.vol } else { 0.0 };
            first = false;
            if let Some((_, o)) = &m.out { let _ = o.send(json!({ "k": "vol", "v": (v * 100.0).round() as i32 }).to_string()); }
        }
    }
    fn loud(&self, m: &Member) -> f32 { if self.ui().get_audio() || m.heard || self.cast.on.borrow().iter().find(|x| x.plays()).is_some_and(|x| x.key == m.key) { m.vol } else { 0.0 } }
    /// Le volume de la barre est celui du premier appareil.
    pub fn cast_volume(&self) -> Option<f32> { self.cast.on.borrow().iter().find(|m| m.plays()).map(|m| m.vol) }
    fn cast_level(&self) { if let Some(v) = self.cast_volume() { self.ui().set_level(v) } }
    pub fn cast_loud(self: &Rc<Self>, key: Option<&str>, v: f32) {
        if let Some(m) = self.cast.on.borrow_mut().iter_mut().find(|m| key.map_or(m.plays(), |k| k == m.key)) { (m.vol, m.heard) = ((v.clamp(0.0, 1.0) * 100.0).round() / 100.0, true) }
        self.cast_volumes();
        self.cast_level();
        self.cast_show();
        self.cast_screens()
    }

    // ---- mener

    /// Lecture ou pause pendant qu'on attend un appareil : on change seulement ce qui suivra.
    pub fn cast_play(self: &Rc<Self>) -> bool {
        if self.cast.hold.get().is_none() { return false }
        self.cast.resume.set(!self.cast.resume.get());
        self.cast_show();
        true
    }
    fn cast_wait(&self) {
        if self.cast.hold.get().is_some() { return }
        let v = self.vlc();
        self.cast.resume.set(v.state() == State::Playing);
        self.cast.hold.set(Some(Instant::now()));
        v.pause(true)
    }
    /// Où en est la lecture. Tant que ce PC n'a pas ouvert le fichier, VLC donne encore l'heure du précédent.
    fn cast_at(&self) -> i64 { if self.fresh.get() { self.cast.start.get() } else { self.vlc().time() } }
    /// Annonce une lecture à tout le monde. Appelé dès le choix du titre : les appareils l'ouvrent en même temps que ce PC.
    pub fn cast_new(self: &Rc<Self>, file: &std::path::Path, job: u64, len: i64, at: i64, run: bool) {
        let c = &self.cast;
        if c.on.borrow().iter().all(|m| m.asked) { return }
        c.job.set(Some(job));
        c.n.set(c.n.get() + 1);
        c.start.set(at);
        let path = file.to_string_lossy().into_owned();
        let audio = sound(file);
        let mut m = json!({ "k": "media", "n": c.n.get(), "title": self.label(file), "song": self.ui().get_song().as_str(), "artist": self.ui().get_artist().as_str(), "audio": audio, "len": len, "at": at });
        // la pochette connue de la bibliothèque, sinon le dessin propre au titre
        let thumb = self.shelf.lib.read().media.get(&path).map(|m| PathBuf::from(&m.thumb)).filter(|t| t.is_file());
        m["ring"] = thumb.is_none().into();
        if audio { m["ground"] = format!("#{:06x}", crate::art::cover(&self.label(file), true).1 & 0xffffff).into() }
        let art = thumb.ok_or(self.label(file));
        c.waved.set(false);
        if net::url(&path) { m["url"] = path.into() } else {
            let Ok((port, word)) = link::lend(file, art) else { return };
            // l'extension reste dans l'adresse : elle aide à reconnaître le format
            let ext: String = file.extension().map(|e| e.to_string_lossy().chars().filter(char::is_ascii_alphanumeric).collect()).unwrap_or_default();
            m["port"] = port.into(); m["path"] = format!("/{word}/v.{ext}").into(); m["art"] = format!("/{word}/art").into();
        }
        if self.casting() { c.resume.set(run); c.hold.set(Some(Instant::now())) }
        c.media.replace(Some(m));
        self.cast_media(None);
        c.said.set(None);
        let q = self.cast_queue(file);
        self.all(q.clone()); c.queue.replace(Some(q));      // le titre et la file changent ensemble
        self.cast_volumes();
    }
    /// Une musique que la bibliothèque ne connaissait pas : sa pochette part dès que VLC l'a trouvée.
    pub fn cast_cover(&self, p: &str) {
        let c = &self.cast;
        let mut media = c.media.borrow_mut();
        let Some(m) = media.as_mut().filter(|m| m["audio"] == true && m["ring"] == true && !m["art"].is_null()) else { return };
        if c.job.get() != Some(self.job.load(SeqCst)) || !std::path::Path::new(p).is_file() { return }
        link::dress(p.into());
        m["ring"] = false.into();
        self.all(json!({ "k": "art", "n": c.n.get() }));
    }
    pub fn cast_tick(self: &Rc<Self>) {
        let c = &self.cast;
        let lost: Vec<(String, bool)> = c.on.borrow().iter().filter(|m| m.out.is_none() && m.since.elapsed().as_secs() > if m.asked { 50 } else { 10 }).map(|m| (m.key.clone(), m.asked)).collect();
        for (k, asked) in lost { self.cast_drop(&k, !asked) }
        if c.on.borrow().iter().all(|m| m.asked) { return }
        if self.beat.get() % 30 == 0 { self.all(json!({ "k": "here" })) }      // un silence passerait pour une panne
        let (job, file) = (self.job.load(SeqCst), self.file.borrow().clone());
        let Some(file) = file else {
            if c.job.replace(Some(job)) != Some(job) { c.media.replace(None); c.hold.set(None); link::unlend(); self.all(json!({ "k": "idle" })) }
            return
        };
        let v = self.vlc();
        let st = v.state();
        // un appareil arrive pendant une lecture : on la lui envoie
        if c.job.get() != Some(job) {
            if self.fresh.get() || !matches!(st, State::Playing | State::Paused) { return }
            self.cast_new(&file, job, v.length(), v.time(), st == State::Playing);
            if self.art.get() { if let Some(p) = v.artwork() { self.cast_cover(&p) } }      // déjà trouvée ici avant de se connecter
        }
        // attendre, puis repartir ensemble
        if let Some(t) = c.hold.get() {
            let (all, any) = { let l = c.on.borrow(); let s: Vec<bool> = l.iter().filter(|m| m.plays()).map(|m| m.ready == c.n.get()).collect(); (s.iter().all(|r| *r), s.contains(&true)) };
            let t = t.elapsed().as_secs();
            if st == State::Error { c.hold.set(None) }
            else if self.fresh.get() {}      // ce PC l'ouvre encore ; l'arrêter maintenant le laisserait à moitié prêt
            else if all || (any && t > 6) || t > 120 { c.hold.set(None); if c.resume.get() { v.pause(false) } c.calm.set(Some(Instant::now())); c.said.set(None) } else if st == State::Playing { v.pause(true) }
        }
        // l'heure
        let (hold, rate) = (c.hold.get().is_some(), self.set.num("speed").max(0.1));
        let run = st == State::Playing && !hold;
        let now = if self.fresh.get() { c.clock.borrow_mut().stop(); c.start.get() } else if run { c.clock.borrow_mut().follow(v.time(), rate) as i64 } else { c.clock.borrow_mut().stop(); if st == State::Ended { v.length() } else { v.time() } };
        let (mut send, mut news) = (c.said.get().is_none(), None);
        if let Some((at, t, was, r)) = c.said.get() {
            let d = now - at - if was { (t.elapsed().as_millis() as f64 * r) as i64 } else { 0 };
            // repartir après un chargement n'est la commande de personne
            let own = c.by.borrow().is_none() && c.calm.get().is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
            if was != run { send = true; if !(run && own) { news = Some(if run { "play" } else { "pause" }.to_string()) } }
            if d.abs() > JUMP { news = Some(format!("{}", (d as f64 / 1000.0).round())) }
            send |= news.is_some() || r != rate || t.elapsed() > Duration::from_secs(1);
        }
        if send {
            let mut m = json!({ "k": "clock", "n": c.n.get(), "at": now, "run": run, "rate": rate, "wait": hold });
            if !self.fresh.get() && v.length() > 0 { m["len"] = v.length().into() }
            if let Some(w) = news.filter(|_| !hold) {
                let by = c.by.take();
                if let Some(b) = &by { self.cast_told(b, &w) }
                m["by"] = by.unwrap_or_else(here).into();
                m["news"] = w.into();
            }
            self.all(m);
            c.said.set(Some((now, Instant::now(), run, rate)));
        }
        if self.beat.get() % 5 == 0 {
            let q = self.cast_queue(&file);
            if c.queue.borrow().as_ref() != Some(&q) { self.all(q.clone()); c.queue.replace(Some(q)); }
            self.cast_show();
            // la forme du son, une fois mesurée
            let l = self.ui().get_levels();
            if !c.waved.get() && l.row_count() > 0 { c.waved.set(true); if let Some(m) = c.media.borrow_mut().as_mut() { 
                let w: Vec<i32> = l.iter().step_by(4).map(|v| (v * 100.0) as i32).collect();
                // ce que le son fait à chaque instant, pour que le halo suive aussi là-bas : deux lettres par mesure
                let b: String = self.halo.beats.borrow().iter().flat_map(|b| b.map(|v| (b'0' + (v.clamp(0.0, 1.0) * 60.0) as u8) as char)).collect();
                m["wave"] = json!(w); m["beat"] = b.as_str().into();
                self.all(json!({ "k": "wave", "n": c.n.get(), "list": w, "beat": b, "fps": crate::pulse::FPS })) } }
        }
    }
    fn cast_told(self: &Rc<Self>, by: &str, w: &str) {
        let what = match w { "play" => self.l("Lecture", "Play").to_string(), "pause" => "Pause".into(), s => format!("{}{} s", if s.starts_with('-') { "− " } else { "+ " }, s.trim_start_matches('-')) };
        self.say(&format!("{what} {} {by}", self.l("depuis", "from")))
    }
    /// Les titres autour de celui qu'on lit : une file de dix mille ne part pas entière.
    fn cast_queue(&self, file: &std::path::Path) -> Value {
        let l = self.list.borrow();
        let i = l.iter().position(|p| p == file);
        let from = i.unwrap_or(0).saturating_sub(50);
        let lens = self.lengths.lock().unwrap();
        let lib = self.shelf.lib.read();
        let mut thumbs = link::THUMBS.lock().unwrap();
        thumbs.clear();
        let mut thumb = |p: &PathBuf| {      // un numéro tiré du chemin : le même titre garde sa pochette quand la file bouge
            let id = p.to_string_lossy().bytes().fold(0x811c9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x1000193));
            let t = lib.media.get(&*p.to_string_lossy()).map(|m| PathBuf::from(&m.thumb)).filter(|t| !t.as_os_str().is_empty());
            // pas encore analysée par la bibliothèque : le morceau lui-même, sa pochette est dedans
            let t = t.or_else(|| Some(p.clone()).filter(|p| sound(p) && !net::url(&p.to_string_lossy())));
            thumbs.insert(id, (t.ok_or(self.label(p)), sound(p)));
            id
        };
        let rows: Vec<Value> = l.iter().skip(from).take(250).map(|p| { let m = lib.media.get(&*p.to_string_lossy()); json!([m.map(|m| m.label()).filter(|t| !t.is_empty()).unwrap_or_else(|| if sound(p) && !net::url(&p.to_string_lossy()) { p.file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { self.label(p) }), m.map(|m| m.dur).filter(|d| *d > 0).or(lens.get(p).copied()).unwrap_or(0), sound(p), thumb(p)]) }).collect();
        json!({ "k": "queue", "list": rows, "from": from, "i": i, "all": l.len(), "shuffle": self.shuffled.borrow().is_some(), "repeat": self.set.on("repeat") })
    }

    // ---- écouter

    pub fn cast_said(self: &Rc<Self>, key: &str, v: &Value) {
        let Some((name, ip)) = self.cast.on.borrow().iter().find(|m| m.key == key).map(|m| (m.name.clone(), m.ip)) else { return };
        let (n, to) = (v["n"].as_u64().unwrap_or(0) as u32, v["to"].as_i64().unwrap_or(0));
        let index = || v["i"].as_u64().unwrap_or(u64::MAX) as usize;
        let some = self.file.borrow().is_some();
        let by = || { self.cast.by.replace(Some(name.clone())); };
        match v["k"].as_str().unwrap_or("") {
            "hi" => { if let Some(m) = self.cast.on.borrow_mut().iter_mut().find(|m| m.key == key) { m.tv = v["tv"].as_bool().unwrap_or(m.tv) } self.cast_show() }
            "ready" => { if let Some(m) = self.cast.on.borrow_mut().iter_mut().find(|m| m.key == key) { m.ready = n } }
            // le premier appareil recharge : tout le monde l'attend. Les autres rattraperont seuls.
            "wait" if some && n == self.cast.n.get() => {
                let first = { let mut l = self.cast.on.borrow_mut(); let f = l.iter().position(|m| m.plays()).is_some_and(|i| l[i].key == key); if f { if let Some(m) = l.iter_mut().find(|m| m.key == key) { m.ready = 0 } } f };
                if first && self.vlc().state() == State::Playing { self.cast_wait() }
            }
            "play" | "pause" if some => { let on = v["k"] == "play"; by(); if self.cast.hold.get().is_some() { self.cast.resume.set(on) } else if (self.vlc().state() == State::Playing) != on { self.play() } }
            "seek" if some => { by(); self.seek(to) }
            // appui long sur le téléphone : vite pour tout le monde, puis la vitesse d'avant
            "fast" if some => { let on = v["on"] == true; let was = self.cast.speed.get(); if on && was.is_none() { self.cast.speed.set(Some(self.set.num("speed"))); self.adjust("speed", 2.0) } else if let Some(s) = was.filter(|_| !on) { self.cast.speed.set(None); self.adjust("speed", s) } }
            "next" => self.go(1), "prev" => self.go(-1),
            "pick" => { by(); let p = self.list.borrow().get(index()).cloned(); if let Some(p) = p { self.load(&p, 0) } }
            "move" => { let mut l = self.list.borrow_mut(); let a = index(); if a < l.len() && to >= 0 { let p = l.remove(a); let b = (to as usize).min(l.len()); l.insert(b, p) } drop(l); self.ends(); self.refresh() }
            "drop" => { let mut l = self.list.borrow_mut(); let a = index(); if l.get(a).is_some_and(|p| self.file.borrow().as_ref() != Some(p)) { l.remove(a); } drop(l); self.ends(); self.refresh() }
            "shuffle" => { self.shuffle(); self.refresh() }
            "repeat" => { self.set.set("repeat", !self.set.on("repeat")); self.keep(); self.ends(); self.refresh() }
            "vol" => { let who = v["id"].as_str().and_then(|i| i.parse::<Ipv4Addr>().ok()).and_then(|i| self.cast.on.borrow().iter().find(|m| m.ip == i).map(|m| m.key.clone())).unwrap_or(key.into()); self.cast_loud(Some(&who), v["v"].as_f64().unwrap_or(100.0) as f32 / 100.0) }
            "see" => self.cast_see(key, v["on"].as_bool().unwrap_or(true)),
            "home" => self.cast_home(),
            "scan" => { self.cast_screens(); self.cast_scan() }
            "join" => { if let Some(i) = v["id"].as_str().and_then(|i| i.parse().ok()).filter(|i| self.cast.found.borrow().iter().any(|d| d.ip == *i)) { self.cast_join(i) } }
            "stop" => { let k = v["id"].as_str().and_then(|i| i.parse::<Ipv4Addr>().ok()).unwrap_or(ip); let k = self.cast.on.borrow().iter().find(|m| m.ip == k).map(|m| m.key.clone()); if let Some(k) = k { self.cast_drop(&k, true) } }
            "find" => {
                let q = v["q"].as_str().unwrap_or("").to_lowercase();
                let mut l: Vec<(String, i64, bool, PathBuf)> = self.shelf.lib.read().media.iter().filter(|(_, m)| !m.out).map(|(p, m)| (m.label(), m.dur, m.audio, PathBuf::from(p))).filter(|x| x.0.to_lowercase().contains(&q)).collect();
                l.sort_by_cached_key(|x| crate::natural(&x.0));
                l.truncate(80);
                self.tell(key, json!({ "k": "found", "list": l.iter().map(|x| json!([x.0, x.1, x.2])).collect::<Vec<_>>() }));
                self.cast.search.replace(l.into_iter().map(|x| x.3).collect());
            }
            "add" => {
                let Some(p) = self.cast.search.borrow().get(index()).cloned() else { return };
                let t = self.label(&p);
                self.list.borrow_mut().push(p.clone());
                if some { self.ends(); self.refresh() } else { self.load(&p, 0) }
                let t = if self.fr.get() { format!("{name} : {t} ajouté à la file") } else { format!("{name}: {t} added to the queue") };
                self.say(&t);
                self.all(json!({ "k": "note", "t": t }))
            }
            _ => {}
        }
    }

    // ---- montrer

    /// Qui joue, pour les autres appareils : ils peuvent en ajouter ou en arrêter.
    fn cast_screens(&self) {
        let mut l: Vec<Value> = self.cast.on.borrow().iter().map(|m| json!({ "id": m.ip.to_string(), "name": m.name, "tv": m.tv, "on": m.plays(), "ask": m.asked, "vol": (self.loud(m) * 100.0).round() as i32 })).collect();
        l.extend(self.cast.found.borrow().iter().filter(|d| !self.cast.on.borrow().iter().any(|m| m.ip == d.ip)).map(|d| json!({ "id": d.ip.to_string(), "name": d.name, "tv": d.tv, "on": false, "ask": false, "vol": 0 })));
        self.all(json!({ "k": "screens", "list": l, "scan": self.cast.looking.get() }))
    }
    pub fn cast_show(&self) {
        let (ui, c) = (self.ui(), &self.cast);
        let audio = ui.get_audio();
        let first = c.on.borrow().iter().find(|m| m.plays()).map(|m| m.key.clone());
        let mut l: Vec<Screen> = c.on.borrow().iter().map(|m| {
            let v = self.loud(m);
            let sub = if m.asked { self.l("Attend ta réponse là-bas", "Waiting for your answer there") } else if !m.see { self.l("Télécommande", "Remote") } else if m.out.is_none() { self.l("Reconnexion…", "Reconnecting…") } else if ui.get_has_media() && m.ready != c.n.get() { self.l("Chargement…", "Loading…") } else if !ui.get_has_media() { self.l("Connecté", "Connected") } else if audio { self.l("Le son sort ici", "Sound plays here") } else if v > 0.0 { self.l("Image et son", "Picture and sound") } else { self.l("Image, son coupé", "Picture, muted") };
            Screen { id: m.key.as_str().into(), name: m.name.as_str().into(), sub: sub.into(), tv: m.tv, on: m.see || m.asked, vol: v }
        }).collect();
        let on = l.iter().filter(|s| c.on.borrow().iter().any(|m| m.key == s.id.as_str() && m.plays())).count();
        l.extend(c.found.borrow().iter().filter(|d| !c.on.borrow().iter().any(|m| m.ip == d.ip)).map(|d| Screen { id: d.ip.to_string().as_str().into(), name: d.name.as_str().into(), sub: self.l("Prêt", "Ready").into(), tv: d.tv, on: false, vol: 0.0 }));
        let name = first.map(|k| self.cast_name(&k)).unwrap_or_default();
        let chip = match on { 0 => String::new(), 1 => name.clone(), n => format!("{n} {}", self.l("appareils", "devices")) };
        let (hold, run) = (c.hold.get().is_some(), ui.get_playing());
        let title = if on > 1 { match (self.fr.get(), audio) { (true, true) => format!("La même musique sur {on} appareils"), (true, false) => format!("La même vidéo sur {on} écrans"), (false, true) => format!("The same music on {on} devices"), (false, false) => format!("The same video on {on} screens") } }
            else { format!("{} {name}", if hold { self.l("Chargement sur", "Loading on") } else if run { self.l("En lecture sur", "Playing on") } else { self.l("En pause sur", "Paused on") }) };
        for (now, new, put) in [(ui.get_cast_chip(), chip, Main::set_cast_chip as fn(&Main, slint::SharedString)), (ui.get_cast_title(), title, Main::set_cast_title)] { if now.as_str() != new { put(&ui, new.into()) } }
        if ui.get_cast_on() != (on > 0) { ui.set_cast_on(on > 0) }
        if ui.get_cast_count() != on as i32 { ui.set_cast_count(on as i32) }
        if ui.get_cast_looking() != c.looking.get() { ui.set_cast_looking(c.looking.get()) }
        if *c.shown.borrow() != l { ui.set_cast_list(l.as_slice().into()); c.shown.replace(l); }
    }
    pub fn cast_act(self: &Rc<Self>, what: &str, id: &str, v: f32) {
        let ui = self.ui();
        match what {
            "box" => { let on = !ui.get_cast_box(); ui.set_cast_box(on); if on { self.cast_scan(); self.cast_show() } }
            "home" => self.cast_home(),
            "vol" => self.cast_loud(Some(id), v),
            "join" => if let Ok(ip) = id.parse() { self.cast_join(ip) } else { self.cast_see(id, true) },
            "stop" => self.cast_drop(id, false),
            "stopall" => { let k = self.cast.on.borrow().iter().find(|m| m.plays()).map(|m| m.key.clone()); if let Some(k) = k { self.cast_drop(&k, false) } }
            "here" => { ui.set_cast_left("".into()); self.apply_level(); if self.vlc().state() == State::Paused { self.play() } }
            "again" => if let Some(ip) = self.cast.last.get() { self.cast_join(ip) },
            _ => {}
        }
    }
}
