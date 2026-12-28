//! Sous-titres en ligne : chercher sur OpenSubtitles.com, télécharger et ajouter.
//! Rien ne part sans un clic. La recherche envoie le titre, la langue et une empreinte du fichier, jamais la vidéo.
use crate::{sys, App, Entry, Hit};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const HOST: &str = "https://api.opensubtitles.com";
const AGENT: &str = concat!("RLC v", env!("CARGO_PKG_VERSION"));
const LANGS: [(&str, &str, &str); 8] = [("fr", "Français", "French"), ("en", "Anglais", "English"), ("es", "Espagnol", "Spanish"), ("de", "Allemand", "German"), ("it", "Italien", "Italian"), ("pt", "Portugais", "Portuguese"), ("ja", "Japonais", "Japanese"), ("ar", "Arabe", "Arabic")];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Bad { Net, Limit, Key, Hurry, Login, Disk }
#[derive(Clone, PartialEq, Debug)]
struct Found { id: i64, name: String, count: i64, same: bool, deaf: bool }
enum Mail { List(u32, Result<Vec<Found>, Bad>), File(u32, Result<PathBuf, Bad>), Login(Result<(), Bad>) }
/// Jeton d'une connexion réussie, et le serveur donné avec lui.
type Pass = Arc<Mutex<Option<(String, String)>>>;
#[derive(Default)]
pub struct Online { mail: Arc<Mutex<Vec<Mail>>>, turn: Cell<u32>, of: RefCell<Option<PathBuf>>, list: RefCell<Vec<Found>>, query: RefCell<String>, pass: Pass, form: RefCell<(String, String)>, joining: Cell<bool> }

/// Clé de RLC chez OpenSubtitles : un fichier du dossier de données, sinon celle mise à la compilation (`app/opensubtitles.key`).
fn key() -> String {
    let own = std::fs::read_to_string(crate::store::dir().join("opensubtitles.key")).unwrap_or_default();
    let k = if own.trim().is_empty() { env!("RLC_OS_KEY") } else { own.trim() };
    k.chars().filter(char::is_ascii_alphanumeric).collect()
}
/// Le service ; une adresse de ce PC peut le remplacer pour les essais.
fn host() -> String { std::env::var("RLC_SUBS").ok().filter(|h| h.starts_with("http://127.0.0.1:")).unwrap_or(HOST.into()) }

// --- titre et empreinte ---
fn year(t: &str) -> Option<u32> { t.parse().ok().filter(|y| t.len() == 4 && (1900..=2035).contains(y)) }
/// « S01E02 » : (1, 2).
fn episode(t: &str) -> Option<(u32, u32)> { let l = t.to_lowercase(); let (s, e) = l.strip_prefix('s')?.split_once('e')?; Some((s.parse().ok()?, e.parse().ok()?)) }
/// Titre lisible tiré du nom d'un fichier : « Low.Tide.2024.1080p.WEB » donne « Low Tide 2024 ».
fn title(stem: &str) -> String {
    const END: [&str; 20] = ["web", "webrip", "web-dl", "webdl", "bluray", "blu-ray", "brrip", "bdrip", "dvdrip", "hdrip", "hdtv", "x264", "x265", "h264", "h265", "hevc", "multi", "vostfr", "truefrench", "remux"];
    let (mut s, mut deep) = (String::new(), 0);
    for c in stem.chars() { match c { '[' => deep += 1, ']' => deep = (deep - 1).max(0), _ if deep > 0 => {} '.' | '_' | '(' | ')' => s.push(' '), c => s.push(c) } }
    let mut out: Vec<&str> = vec![];
    for t in s.split_whitespace() {
        let l = t.to_lowercase();
        if END.contains(&l.as_str()) || l.strip_suffix('p').is_some_and(|n| n.len() > 2 && n.parse::<u32>().is_ok()) { break }
        out.push(t);
        if out.len() > 1 && (year(t).is_some() || episode(t).is_some()) { break }
    }
    while out.last() == Some(&"-") { out.pop(); }
    if out.is_empty() { stem.trim().into() } else { out.join(" ") }
}
fn escape(s: &str) -> String { s.bytes().map(|b| match b { b' ' => "+".into(), b if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) => (b as char).to_string(), b => format!("%{b:02X}") }).collect() }
/// Paramètres de la recherche, dans l'ordre et en minuscules comme le service le demande.
fn wish(query: &str, lang: &str, print: Option<&str>) -> String {
    let (mut words, mut y, mut ep) = (vec![], None, None);
    for (i, t) in query.split_whitespace().enumerate() {
        if i > 0 && episode(t).is_some() { ep = episode(t) } else if i > 0 && year(t).is_some() { y = year(t) } else { words.push(t.to_lowercase()) }
    }
    let mut o = vec![];
    if let Some((_, e)) = ep { o.push(format!("episode_number={e}")) }
    o.push(format!("languages={lang}"));
    if let Some(p) = print { o.push(format!("moviehash={p}")) }
    o.push(format!("query={}", escape(&words.join(" "))));
    if let Some((s, _)) = ep { o.push(format!("season_number={s}")) }
    if let Some(y) = y { o.push(format!("year={y}")) }
    o.join("&")
}
/// Empreinte d'OpenSubtitles : la taille, et la somme du premier et du dernier bloc de 64 Ko.
fn print(p: &Path) -> Option<String> {
    const N: u64 = 65536;
    let m = std::fs::metadata(p).ok()?;
    if !m.is_file() || m.len() < N * 2 || sys::away(&m) { return None }
    let (mut f, mut sum, mut b) = (std::fs::File::open(p).ok()?, m.len(), vec![0u8; N as usize]);
    for at in [0, m.len() - N] {
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut b).ok()?;
        for w in b.chunks_exact(8) { sum = sum.wrapping_add(u64::from_le_bytes(w.try_into().unwrap())) }
    }
    Some(format!("{sum:016x}"))
}

// --- le service ---
fn call(verb: &str, url: &str, key: &str, pass: Option<&str>, body: Option<Value>) -> Result<Value, Bad> {
    let mut h = vec![("Api-Key", key.to_string()), ("Accept", "application/json".into())];
    if let Some(p) = pass { h.push(("Authorization", format!("Bearer {p}"))) }
    if body.is_some() { h.push(("Content-Type", "application/json".into())) }
    let (code, b) = sys::ask_net(verb, url, AGENT, &h, body.map(|b| b.to_string()).unwrap_or_default().as_bytes(), 4_000_000).ok_or(Bad::Net)?;
    match code { 200 => serde_json::from_slice(&b).map_err(|_| Bad::Net), 401 => Err(Bad::Login), 403 => Err(Bad::Key), 406 => Err(Bad::Limit), 429 => Err(Bad::Hurry), _ => Err(Bad::Net) }
}
fn parse(v: &Value) -> Vec<Found> {
    let mut l: Vec<Found> = v["data"].as_array().into_iter().flatten().filter_map(|d| {
        let a = &d["attributes"];
        let f = &a["files"][0];
        let name = [&a["release"], &f["file_name"], &a["feature_details"]["title"]].iter().filter_map(|n| n.as_str()).map(str::trim).find(|n| !n.is_empty())?.to_string();
        Some(Found { id: f["file_id"].as_i64()?, name, count: a["download_count"].as_i64().unwrap_or(0), same: a["moviehash_match"] == true, deaf: a["hearing_impaired"] == true })
    }).collect();
    l.sort_by_key(|f| (!f.same, -f.count));
    l
}
fn login(key: &str, user: &str, word: &str) -> Result<(String, String), Bad> {
    let v = call("POST", &format!("{}/api/v1/login", host()), key, None, Some(json!({ "username": user, "password": word })))?;
    let own = v["base_url"].as_str().filter(|h| h.ends_with(".opensubtitles.com") && h.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)));
    Ok((v["token"].as_str().ok_or(Bad::Login)?.into(), own.filter(|_| host() == HOST).map_or(host(), |h| format!("https://{h}"))))
}
fn account() -> Option<(String, String)> {
    let v: Value = serde_json::from_slice(&sys::kept(&crate::store::dir().join("opensubtitles.account"))?).ok()?;
    Some((v["user"].as_str()?.into(), v["word"].as_str()?.into()))
}
fn download(key: &str, id: i64, pass: &Pass) -> Result<Vec<u8>, Bad> {
    let mut link = Err(Bad::Login);
    for again in [false, true] {
        let mut p = pass.lock().unwrap().clone();
        if p.is_none() { if let Some((u, w)) = account() { p = Some(login(key, &u, &w)?); *pass.lock().unwrap() = p.clone() } }
        let at = p.as_ref().map_or(host(), |p| p.1.clone());
        link = call("POST", &format!("{at}/api/v1/download"), key, p.as_ref().map(|p| p.0.as_str()), Some(json!({ "file_id": id })));
        // jeton trop vieux : une nouvelle connexion, une seule fois
        if again || p.is_none() || link != Err(Bad::Login) { break }
        *pass.lock().unwrap() = None;
    }
    let v = link?;
    let l = v["link"].as_str().ok_or(Bad::Net)?;
    if !l.starts_with("https://") && !l.starts_with(&host()) { return Err(Bad::Net) }
    let b = crate::net::fetch(l, 8_000_000).ok_or(Bad::Net)?;
    if b.is_empty() || b.trim_ascii_start().starts_with(b"<") { Err(Bad::Net) } else { Ok(b) }
}
/// Range les sous-titres à côté de la vidéo, sinon dans les données de RLC. Aucun fichier n'est remplacé.
fn put(of: &Path, lang: &str, b: &[u8]) -> Option<PathBuf> {
    let far = crate::net::url(&of.to_string_lossy());
    let stem: String = if far { crate::net::name(&of.to_string_lossy()) } else { of.file_stem()?.to_string_lossy().into_owned() };
    let stem: String = if far { stem.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).take(80).collect() } else { stem };
    let own = crate::store::dir().join("subtitles");
    let beside = of.parent().filter(|_| !far).map(Path::to_path_buf);
    for d in beside.into_iter().chain([own.clone()]) {
        if d == own { let _ = std::fs::create_dir_all(&d); }
        for n in 1..50 {
            let p = d.join(if n == 1 { format!("{stem}.{lang}.srt") } else { format!("{stem}.{lang}.{n}.srt") });
            if std::fs::read(&p).is_ok_and(|o| o == b) { return Some(p) }
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                Ok(mut f) => { if f.write_all(b).is_ok() { return Some(p) } drop(f); let _ = std::fs::remove_file(&p); break }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => break,
            }
        }
    }
    None
}
fn spaced(n: i64) -> String { let s = n.to_string(); s.char_indices().flat_map(|(i, c)| (i > 0 && (s.len() - i) % 3 == 0).then_some(' ').into_iter().chain([c])).collect() }

impl App {
    /// Sans clé, le service refuse tout : RLC ne montre alors rien de la recherche en ligne.
    pub fn online_ready(&self) -> bool { !key().is_empty() }
    fn online_lang(&self) -> String { [self.set.text("osLang"), self.set.text("subLang")].into_iter().find(|l| LANGS.iter().any(|x| x.0 == l)).unwrap_or(self.l("fr", "en").into()) }
    pub fn online_open(self: &Rc<Self>) {
        let Some(f) = self.file.borrow().clone() else { return };
        let s = f.to_string_lossy();
        let stem = if crate::net::url(&s) { crate::net::name(&s) } else { f.file_stem().unwrap_or_default().to_string_lossy().into_owned() };
        *self.online.query.borrow_mut() = title(&stem);
        *self.online.of.borrow_mut() = Some(f.clone());
        self.ui().set_online_query(self.online.query.borrow().as_str().into());
        self.ui().set_online(true);
        self.online_search()
    }
    fn online_search(self: &Rc<Self>) {
        let (o, ui, lang) = (&self.online, self.ui(), self.online_lang());
        ui.set_online_lang(LANGS.iter().find(|l| l.0 == lang).map_or("", |l| self.l(l.1, l.2)).into());
        ui.set_online_getting(-1);
        let q = o.query.borrow().trim().to_string();
        if q.is_empty() { return }
        ui.set_online_state(1);
        o.turn.set(o.turn.get() + 1);
        let (turn, mail, of) = (o.turn.get(), o.mail.clone(), o.of.borrow().clone());
        std::thread::spawn(move || {
            let p = of.and_then(|f| print(&f));
            let r = call("GET", &format!("{}/api/v1/subtitles?{}", host(), wish(&q, &lang, p.as_deref())), &key(), None, None).map(|v| parse(&v));
            mail.lock().unwrap().push(Mail::List(turn, r))
        });
    }
    fn online_get(self: &Rc<Self>, i: usize) {
        let o = &self.online;
        if self.ui().get_online_getting() >= 0 { return }
        let (Some(f), Some(of)) = (o.list.borrow().get(i).cloned(), o.of.borrow().clone()) else { return };
        self.ui().set_online_getting(i as i32);
        let (turn, mail, pass, lang) = (o.turn.get(), o.mail.clone(), o.pass.clone(), self.online_lang());
        std::thread::spawn(move || { let r = download(&key(), f.id, &pass).and_then(|b| put(&of, &lang, &b).ok_or(Bad::Disk)); mail.lock().unwrap().push(Mail::File(turn, r)) });
    }
    /// Message à la place des résultats : (état, titre, texte, bouton, action, bouton bleu).
    fn online_say(&self, state: i32, head: &str, text: &str, button: &str, action: &str, main: bool) {
        let ui = self.ui();
        ui.set_online_head(head.into()); ui.set_online_text(text.into()); ui.set_online_button(button.into()); ui.set_online_action(action.into()); ui.set_online_main(main);
        ui.set_online_getting(-1);
        ui.set_online_state(state)
    }
    fn online_bad(&self, b: Bad) {
        let retry = self.l("Réessayer", "Try again");
        match b {
            Bad::Net => self.online_say(3, self.l("Pas de connexion", "No connection"), self.l("RLC n'arrive pas à joindre OpenSubtitles.", "RLC can't reach OpenSubtitles."), retry, "again", true),
            Bad::Limit if account().is_some() => self.online_say(4, self.l("Limite du jour atteinte", "Daily limit reached"), self.l("Tu pourras en télécharger d'autres demain.", "You can download more tomorrow."), "", "", false),
            Bad::Limit => self.online_say(4, self.l("Limite du jour atteinte", "Daily limit reached"), self.l("Reviens demain, ou connecte ton compte gratuit pour en avoir plus.", "Come back tomorrow, or connect your free account to get more."), self.l("Connecter mon compte", "Connect my account"), "account", true),
            Bad::Hurry => self.online_say(3, self.l("Trop de demandes", "Too many requests"), self.l("Attends quelques secondes, puis réessaie.", "Wait a few seconds, then try again."), retry, "again", true),
            Bad::Login => self.online_say(4, self.l("Compte refusé", "Account refused"), self.l("Vérifie ton nom et ton mot de passe dans les préférences.", "Check your name and password in the preferences."), self.l("Ouvrir les préférences", "Open preferences"), "account", true),
            Bad::Key => self.online_say(3, self.l("RLC est refusé", "RLC was refused"), self.l("OpenSubtitles n'accepte pas la clé de RLC.", "OpenSubtitles does not accept RLC's key."), retry, "again", true),
            Bad::Disk => self.online_say(4, self.l("Enregistrement impossible", "Could not save"), self.l("Les sous-titres n'ont pas pu être écrits sur le disque.", "The subtitles could not be written to the disk."), retry, "again", true),
        }
    }
    pub fn online_act(self: &Rc<Self>, id: &str, text: &str, at: f32) {
        let ui = self.ui();
        match id {
            "open" => self.online_open(),
            "back" => { ui.set_online(false); ui.invoke_refocus() }
            "close" => { ui.set_online(false); ui.set_panel_open(false); ui.invoke_refocus() }
            "search" => { *self.online.query.borrow_mut() = text.into(); ui.invoke_refocus(); self.online_search() }
            "again" => self.online_search(),
            "english" => self.online_pick("en"),
            "get" => self.online_get(at as usize),
            "account" => self.prefs("subs"),
            _ => {}
        }
    }
    pub fn online_menu(self: &Rc<Self>, x: f32, y: f32) {
        let now = self.online_lang();
        self.pop(LANGS.iter().map(|l| Entry { id: format!("oslang:{}", l.0).into(), text: self.l(l.1, l.2).into(), checked: l.0 == now, ..Default::default() }).collect(), x, y, 200.0, 38.0)
    }
    pub fn online_pick(self: &Rc<Self>, lang: &str) { self.set.set("osLang", lang); self.keep(); self.online_search() }
    /// Réponses arrivées des autres fils.
    pub fn online_tick(self: &Rc<Self>) {
        let (o, ui) = (&self.online, self.ui());
        if ui.get_online() && *o.of.borrow() != *self.file.borrow() { ui.set_online(false) }
        let l = std::mem::take(&mut *o.mail.lock().unwrap());
        for m in l { match m {
            Mail::List(t, r) if t == o.turn.get() => match r {
                Err(b) => self.online_bad(b),
                Ok(l) if l.is_empty() => {
                    let lang = self.online_lang();
                    let name = LANGS.iter().find(|x| x.0 == lang).map_or("", |x| self.l(x.1, x.2));
                    let head = if self.fr.get() { format!("Aucun sous-titre en {}", name.to_lowercase()) } else { format!("No {name} subtitles") };
                    let en = lang != "en";
                    self.online_say(2, &head, self.l("Change le titre, ou essaie une autre langue.", "Change the title, or try another language."), if en { self.l("Chercher en anglais", "Search in English") } else { "" }, "english", false)
                }
                Ok(l) => {
                    let hits: Vec<Hit> = l.iter().map(|f| Hit { name: f.name.as_str().into(), same: f.same, count: format!("{} {}", spaced(f.count), self.l("téléch.", "downl.")).into(),
                        note: if f.same { self.l("Correspond à ton fichier", "Matches your file") } else if f.deaf { self.l("Pour malentendants", "Hearing impaired") } else { self.l("Autre version", "Another version") }.into() }).collect();
                    *o.list.borrow_mut() = l;
                    ui.set_online_hits(hits.as_slice().into());
                    ui.set_online_state(0)
                }
            },
            Mail::File(t, r) if t == o.turn.get() => match r {
                Err(b) => self.online_bad(b),
                Ok(p) => { ui.set_online_getting(-1); if *o.of.borrow() == *self.file.borrow() { self.add_sub(&p); ui.set_online(false); self.refresh() } }
            },
            Mail::Login(r) => {
                o.joining.set(false);
                if r.is_ok() { *o.form.borrow_mut() = Default::default() }
                self.toast(match r { Ok(()) => self.l("Compte connecté", "Account connected"), Err(Bad::Net) => self.l("OpenSubtitles ne répond pas", "OpenSubtitles is not answering"), Err(Bad::Hurry) => self.l("Trop de demandes, attends un peu", "Too many requests, wait a little"), Err(Bad::Disk) => self.l("Le compte n'a pas pu être gardé", "The account could not be kept"), Err(_) => self.l("Nom ou mot de passe refusé", "Name or password refused") });
                self.show_prefs()
            }
            _ => {}
        } }
    }
    // --- compte, dans les préférences ---
    pub fn account_name(&self) -> Option<String> { account().map(|a| a.0) }
    pub fn account_type(&self, id: &str, text: &str) { let mut f = self.online.form.borrow_mut(); if id == "osUser" { f.0 = text.into() } else { f.1 = text.into() } }
    pub fn account_join(self: &Rc<Self>) {
        let o = &self.online;
        let (u, w) = { let f = o.form.borrow(); (f.0.trim().to_string(), f.1.clone()) };
        if u.is_empty() || w.is_empty() { return self.toast(self.l("Écris ton nom et ton mot de passe", "Enter your name and password")) }
        if o.joining.replace(true) { return }
        self.toast(self.l("Connexion…", "Connecting…"));
        let (mail, pass) = (o.mail.clone(), o.pass.clone());
        std::thread::spawn(move || {
            let r = login(&key(), &u, &w).and_then(|p| {
                let _ = std::fs::create_dir_all(crate::store::dir());
                if !sys::keep(&crate::store::dir().join("opensubtitles.account"), json!({ "user": u, "word": w }).to_string().as_bytes()) { return Err(Bad::Disk) }
                *pass.lock().unwrap() = Some(p);
                Ok(())
            });
            mail.lock().unwrap().push(Mail::Login(r))
        });
    }
    pub fn account_leave(&self) { let _ = std::fs::remove_file(crate::store::dir().join("opensubtitles.account")); *self.online.pass.lock().unwrap() = None; *self.online.form.borrow_mut() = Default::default() }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn titles_and_wishes() {
        assert_eq!(title("Low.Tide.2024.1080p.WEB"), "Low Tide 2024");
        assert_eq!(title("[Team] Ma_serie S01E02 MULTI 720p"), "Ma serie S01E02");
        assert_eq!((title("2012"), title("1917.2019.BluRay"), title("Mes vacances")), ("2012".into(), "1917 2019".into(), "Mes vacances".to_string()));
        assert_eq!(wish("Ma Série S01E02", "fr", None), "episode_number=2&languages=fr&query=ma+s%C3%A9rie&season_number=1");
        assert_eq!(wish("Low Tide 2024", "en", Some("0a")), "languages=en&moviehash=0a&query=low+tide&year=2024");
        assert_eq!((spaced(12480), spaced(7)), ("12 480".into(), "7".to_string()));
    }
    #[test]
    fn answers() {
        let v = json!({ "data": [{ "attributes": { "release": "A", "download_count": 9, "files": [{ "file_id": 1 }] } }, { "attributes": { "release": "", "moviehash_match": true, "download_count": 2, "files": [{ "file_id": 2, "file_name": "B" }] } }, { "attributes": { "release": "C", "files": [] } }] });
        assert_eq!(parse(&v).iter().map(|f| (f.id, f.name.as_str(), f.same)).collect::<Vec<_>>(), [(2, "B", true), (1, "A", false)]);
    }
    #[test]
    fn prints_and_files() {
        let d = std::env::temp_dir().join(format!("rlc-subs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("Film.mp4");
        std::fs::write(&f, vec![1u8; 131072]).unwrap();
        // 16384 mots de 0x0101010101010101, plus la taille
        assert_eq!(print(&f), Some(format!("{:016x}", 0x0101010101010101u64.wrapping_mul(16384).wrapping_add(131072))));
        let a = put(&f, "fr", b"1").unwrap();
        assert_eq!((a.clone(), put(&f, "fr", b"1").unwrap(), put(&f, "fr", b"2").unwrap()), (d.join("Film.fr.srt"), a, d.join("Film.fr.2.srt")));
        let k = d.join("secret");
        assert!(sys::keep(&k, b"mot") && sys::kept(&k).as_deref() == Some(b"mot"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
