//! Contenu du panneau de droite : chaque onglet est une liste de lignes, et `act` traite ce que l'utilisateur y fait.
use crate::{clock, library::brief, store, vlc::Kind, App, Main, Row};
use slint::{ComponentHandle, Model};
use std::rc::Rc;

pub const SPEEDS: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 4.0];
const BANDS: [&str; 11] = ["Preamp", "60 Hz", "170 Hz", "310 Hz", "600 Hz", "1 kHz", "3 kHz", "6 kHz", "12 kHz", "14 kHz", "16 kHz"];
pub const RATIOS: [&str; 5] = ["", "16:9", "4:3", "1:1", "21:9"];
/// Police des sous-titres : nom de la famille, nom affiché. La première est celle d'origine.
#[cfg(windows)]
pub const FONTS: [(&str, &str); 7] = [("", "Arial"), ("Verdana", "Verdana"), ("Trebuchet MS", "Trebuchet MS"), ("Segoe UI", "Segoe UI"), ("Georgia", "Georgia"), ("Times New Roman", "Times New Roman"), ("Courier New", "Courier New")];
#[cfg(not(windows))]
pub const FONTS: [(&str, &str); 6] = [("", "Sans"), ("DejaVu Sans", "DejaVu Sans"), ("Liberation Sans", "Liberation Sans"), ("Noto Sans", "Noto Sans"), ("DejaVu Serif", "DejaVu Serif"), ("DejaVu Sans Mono", "DejaVu Sans Mono")];
pub const CROPS: [&str; 5] = ["", "16:9", "4:3", "1:1", "235:100"];

fn row(kind: &str, id: &str, text: &str) -> Row { Row { kind: kind.into(), id: id.into(), text: text.into(), ..Default::default() } }
pub fn ratio_name(r: &str, none: &str) -> String { match r { "" => none.into(), "235:100" => "2.35:1".into(), r => r.into() } }

/// Options de sous-titres que VLC ne prend qu'à son démarrage.
pub fn sub_options(s: &store::Store) -> Vec<String> {
        let mut o = vec![
            format!("--freetype-color={}", s.text("subColor").parse().unwrap_or(0xFFFFFF)), format!("--freetype-rel-fontsize={}", (1600.0 / s.num("subSize")).round()),
            format!("--freetype-outline-thickness={}", s.num("subOutline")), format!("--freetype-background-opacity={}", (s.num("subBg") * 2.55).round()), "--freetype-background-color=0".into(), format!("--sub-margin={}", s.num("subOffset")),
        ];
        if s.on("subExact") { o.push(format!("--freetype-fontsize={}", s.num("subPx"))) }
        let f = s.text("subFont"); if !f.is_empty() { o.push(format!("--freetype-font={f}")) }
        if s.on("subBold") { o.push("--freetype-bold".into()) }
        o
    }
impl App {
    pub fn l(&self, fr: &'static str, en: &'static str) -> &'static str { if self.fr.get() { fr } else { en } }
    fn slider(&self, id: &str, text: &str, value: String) -> Row {
        Row { value: value.into(), at: store::place(id, self.set.num(id)), from: match id { "adelay" | "sdelay" | "subSpeed" | "subStay" => store::place(id, 0.0), _ => 0.0 },
            labels: match id { "adelay" => 1, "sdelay" => 3, "speed" => 2, "subSize" | "subPx" => 4, _ => 0 }, ..row("slider", id, text) }
    }
    /// Liste repliée ; ouverte, ses choix suivent.
    fn choice(&self, out: &mut Vec<Row>, id: &str, text: &str, now: &str, all: &[(String, String)]) {
        let open = *self.unfolded.borrow() == id;
        let name = all.iter().find(|a| a.0 == now).map_or("", |a| a.1.as_str());
        out.push(Row { value: name.into(), on: open, ..row("choice", id, text) });
        if open { out.extend(all.iter().map(|a| Row { value: a.0.as_str().into(), on: a.0 == now, ..row("option", id, &a.1) })) }
    }
    fn rows(&self, tab: &str) -> Vec<Row> {
        let (set, vlc, mut o) = (&self.set, self.vlc(), vec![]);
        let s = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        let pc = |id: &str| format!("{:.0} %", set.num(id) * 100.0);
        let sec = |id: &str| format!("{:.3} s", set.num(id));
        match tab {
            "video" | "audio" | "subs" => {
                let k = match tab { "video" => Kind::Video, "audio" => Kind::Audio, _ => Kind::Subs };
                let subs = if k == Kind::Subs { self.sub_tracks() } else { vec![] };
                let all: Vec<_> = if k == Kind::Subs { subs.iter().map(|t| (t.0, t.1.clone(), t.2)).collect() } else { vlc.tracks(k) };
                let outer = |id: i32| subs.iter().any(|t| t.0 == id && t.3);
                let line = |(id, name, on): &(i32, String, bool)| {
                    Row { value: id.to_string().into(), on: *on, ..row("line", "track", &match *id { i if outer(i) => name.clone(), ..0 => self.l("Aucune", "None").into(), _ => name.replace("Track ", self.l("Piste ", "Track ")) }) }
                };
                o.push(row("title", "", self.l("Pistes intégrées", "Embedded tracks")));
                o.extend(all.iter().filter(|t| !outer(t.0)).map(line));
                if k == Kind::Subs && all.is_empty() { o.push(line(&(-1, String::new(), true))) }
                if tab == "audio" {
                    let now = set.text("device");
                    o.push(row("rule", "", ""));
                    o.push(row("title", "refresh", self.l("Périphérique de sortie", "Output device")));
                    o.extend(vlc.devices().iter().map(|(id, name)| Row { value: id.as_str().into(), on: *id == now, ..row("line", "device", if id.is_empty() { self.l("Par défaut", "Default") } else { name }) }));
                }
                if tab == "subs" {
                    o.push(row("title", "addsubs", self.l("Pistes externes", "External tracks")));
                    o.extend(all.iter().filter(|t| outer(t.0)).map(line));
                    if self.online_ready() && self.file.borrow().is_some() {
                        let bare = !all.iter().any(|t| t.0 >= 0);      // aucune piste : la recherche est mise en avant
                        o.push(Row { on: bare, ..row("button", "online", self.l("Chercher en ligne", "Search online")) });
                        if bare { o.push(Row { labels: 1, ..row("note", "", self.l("Cherche des sous-titres pour cette vidéo sur OpenSubtitles.", "Looks for subtitles for this video on OpenSubtitles.")) }) }
                    }
                }
            }
            "playback" => {
                let left = self.sleep.get().map_or(0, |t| t.saturating_duration_since(std::time::Instant::now()).as_secs().div_ceil(60));
                let mut all = s(&[("0", self.l("Désactivée", "Off"))]);
                for m in ["15", "30", "45", "60"] { all.push((m.into(), if self.sleep_pick.get().to_string() == m { format!("{left} {}", self.l("min restantes", "min left")) } else { format!("{m} minutes") })) }
                all.push(("end".into(), self.l("À la fin de la vidéo", "When the video ends").into()));
                self.choice(&mut o, "sleep", self.l("Minuterie de sommeil", "Sleep timer"), &if self.sleep_end.get() { "end".to_string() } else { self.sleep_pick.get().to_string() }, &all);
                o.push(self.slider("speed", self.l("Vitesse", "Speed"), format!("{}x", set.num("speed"))));
            }
            "vset" => {
                let list = |r: &[&str], none: &str| r.iter().map(|x| (x.to_string(), ratio_name(x, none))).collect::<Vec<_>>();
                let d = self.l("Par défaut", "Default");
                o.push(row("head", "", self.l("Image", "Picture")));
                self.choice(&mut o, "zoom", "Zoom", &set.text("zoom"), &s(&[("", self.l("Ajusté à la fenêtre", "Fit the window")), ("0.25", "1:4"), ("0.5", "1:2"), ("1", "1:1 Original"), ("2", "2:1")]));
                self.choice(&mut o, "aspect", self.l("Format d'image", "Aspect ratio"), &set.text("aspect"), &list(&RATIOS, d));
                self.choice(&mut o, "crop", self.l("Rogner", "Crop"), &set.text("crop"), &list(&CROPS, d));
                o.push(row("rule", "", ""));
                o.push(row("head", "", self.l("Couleurs", "Colors")));
                o.push(self.slider("hue", self.l("Teinte", "Hue"), format!("{}°", set.num("hue"))));
                for (id, t) in [("bri", self.l("Luminosité", "Brightness")), ("con", self.l("Contraste", "Contrast")), ("sat", "Saturation")] { o.push(self.slider(id, t, pc(id))) }
                o.push(self.slider("gam", "Gamma", format!("{:.2}", set.num("gam"))));
                o.push(row("button", "picreset", self.l("Remettre l'image d'origine", "Reset the picture")));
            }
            "aset" => {
                o.push(row("head", "", self.l("Son", "Sound")));
                let st = set.get("stereo").unwrap_or(1.0).to_string();
                self.choice(&mut o, "stereo", self.l("Mode stéréo", "Stereo mode"), &st, &s(&[("1", self.l("Stéréo", "Stereo")), ("7", "Mono"), ("3", self.l("Gauche", "Left")), ("4", self.l("Droite", "Right")), ("2", self.l("Stéréo inversée", "Reverse stereo"))]));
                o.push(row("rule", "", ""));
                o.push(row("head", "", self.l("Synchronisation", "Synchronization")));
                o.push(self.slider("adelay", self.l("Décalage du son", "Audio delay"), sec("adelay")));
                o.push(row("rule", "", ""));
                o.push(row("head", "", self.l("Égaliseur", "Equalizer")));
                let mut all = s(&[("", self.l("Aucun", "None"))]);
                if set.text("eq") == "Custom" { all.push(("Custom".into(), self.l("Personnalisé", "Custom").into())) }
                all.extend(self.eq_names.borrow().iter().map(|n| (n.clone(), n.clone())));
                self.choice(&mut o, "eq", self.l("Préréglage", "Preset"), &set.text("eq"), &all);
                for (i, n) in BANDS.iter().enumerate() { let id = format!("eq{i}"); o.push(self.slider(&id, if i == 0 { self.l("Préampli", n) } else { n }, format!("{:+.1} dB", set.num(&id)))) }
            }
            "sset" => {
                let comma = |t: String| if self.fr.get() { t.replace('.', ",") } else { t };
                o.push(row("head", "", self.l("Par défaut", "Default")));
                let mut all = s(&[("", self.l("Automatique", "Automatic")), ("off", self.l("Aucune", "None"))]);
                all.extend(self.sub_tracks().iter().filter(|t| t.0 >= 0).enumerate().map(|(i, t)| ((i + 1).to_string(), if t.3 { t.1.clone() } else { t.1.replace("Track ", self.l("Piste ", "Track ")) })));
                let pick = set.text("subPick");
                self.choice(&mut o, "subPick", self.l("Piste", "Track"), if all.iter().any(|x| x.0 == pick) { &pick } else { "" }, &all);
                self.choice(&mut o, "subLang", self.l("Langue", "Language"), &set.text("subLang"), &self.choices("subLang"));
                o.push(row("rule", "", ""));
                o.push(row("head", "", self.l("Synchronisation", "Synchronization")));
                o.push(self.slider("sdelay", self.l("Décalage", "Delay"), self.seconds(set.num("sdelay"))));
                if self.own_subs() {      // VLC ne sait pas les changer pour les siens
                    o.push(self.slider("subSpeed", self.l("Vitesse", "Speed"), comma(format!("{:.3}", set.num("subSpeed")))));
                    o.push(self.slider("subStay", self.l("Durée à l'écran", "Time on screen"), comma(format!("{:.2} x", set.num("subStay")))));
                }
                o.push(row("rule", "", ""));
                o.push(row("head", "", self.l("Apparence", "Appearance")));
                self.choice(&mut o, "subFont", self.l("Police", "Font"), &set.text("subFont"), &self.choices("subFont"));
                self.choice(&mut o, "subColor", self.l("Couleur du texte", "Text color"), &set.text("subColor"), &self.choices("subColor"));
                let exact = set.on("subExact");
                o.push(Row { on: exact, ..if exact { self.slider("subPx", self.l("Taille de police", "Font size"), format!("{} px", set.num("subPx"))) } else { self.slider("subSize", self.l("Taille de police", "Font size"), format!("{} %", set.num("subSize"))) } });
                o.push(self.slider("subOutline", self.l("Épaisseur du contour", "Outline thickness"), format!("{} px", set.num("subOutline"))));
                o.push(self.slider("subOffset", self.l("Position verticale", "Vertical position"), format!("{} px", set.num("subOffset"))));
                o.push(self.slider("subBg", self.l("Opacité du fond", "Background opacity"), format!("{} %", set.num("subBg"))));
                o.push(Row { on: set.on("subBold"), ..row("toggle", "subBold", self.l("Gras", "Bold")) });
            }
            "queue" => {
                let (l, long) = (self.list.borrow(), self.lengths.lock().unwrap());
                let now = self.file.borrow();
                let total: i64 = l.iter().filter_map(|p| long.get(p)).sum::<i64>() / 60_000;
                let n = l.len();
                let t = format!("{n} {}{}", if n == 1 { self.l("élément", "item") } else { self.l("éléments", "items") }, match total { 0 => String::new(), m if m >= 60 => format!(" - {}h {}m", m / 60, m % 60), m => format!(" - {m}m") });
                o.push(Row { on: set.on("repeat"), at: self.shuffled.borrow().is_some() as i32 as f32, ..row("queuehead", "", &t) });
                o.extend(l.iter().enumerate().map(|(i, p)| Row { value: long.get(p).filter(|d| **d > 0).map_or(String::new(), |d| brief(*d)).into(), on: now.as_ref() == Some(p), at: i as f32, ..row("item", &i.to_string(), &self.label(p)) }));
            }
            "bookmarks" => {
                let m = self.marks();
                let name = self.file.borrow().as_ref().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default();
                o.push(row("markhead", "", &format!("{} {}", m.len(), if m.len() == 1 { self.l("signet", "bookmark") } else { self.l("signets", "bookmarks") })));
                if m.is_empty() { o.push(row("note", "", self.l("Appuie sur Ctrl+B pour en ajouter un", "Press Ctrl+B to add one"))) }
                o.extend(m.iter().enumerate().map(|(i, t)| Row { value: clock(*t).into(), ..row("mark", &i.to_string(), &format!("{name} {}", i + 1)) }));
            }
            _ => {
                let c = vlc.chapters();
                if c.is_empty() { o.push(row("note", "", self.l("Cette vidéo n'a pas de chapitres", "This video has no chapters"))) }
                o.extend(c.iter().enumerate().map(|(i, (t, n))| Row { value: clock(*t).into(), at: *t as f32, ..row("chapter", &t.to_string(), &if n.is_empty() { format!("{} {}", self.l("Chapitre", "Chapter"), i + 1) } else { n.clone() }) }));
            }
        }
        o
    }
    /// Met les lignes à jour sur place : un curseur tenu à la souris n'est pas remplacé sous elle.
    pub fn refresh(&self) {
        let ui = self.ui();
        if !ui.get_panel_open() { return }
        let new = self.rows(&ui.get_tab());
        let m = &self.rows;
        if m.row_count() == new.len() && new.iter().zip(m.iter()).all(|(a, b)| a.kind == b.kind && a.id == b.id) {
            for (i, r) in new.into_iter().enumerate() { if m.row_data(i).as_ref() != Some(&r) { m.set_row_data(i, r) } }
        } else { m.set_vec(new) }
    }
    pub fn show_panel(self: &Rc<Self>, group: &str, tab: &str) {
        let ui = self.ui();
        if ui.get_panel_open() && ui.get_group() == group && (group != "tracks" || ui.get_tab() == tab) { ui.set_panel_open(false); return }
        ui.set_group(group.into());
        self.show_tab(tab);
    }
    pub fn show_tab(self: &Rc<Self>, tab: &str) {
        let ui = self.ui();
        ui.set_group(match tab { "video" | "audio" | "subs" => "tracks", "queue" | "bookmarks" | "chapters" => "lists", _ => "settings" }.into());
        ui.set_tab(tab.into());
        ui.set_online(false);
        ui.set_panel_open(true);
        ui.invoke_to_top();
        self.unfolded.borrow_mut().clear();
        self.refresh();
        if tab == "sset" { self.show_presets() }
        if tab == "queue" { self.measure() }
    }
    /// Durées des fichiers de la liste, lues hors du fil de l'interface.
    fn measure(self: &Rc<Self>) {
        let todo: Vec<_> = { let l = self.lengths.lock().unwrap(); self.list.borrow().iter().filter(|p| !l.contains_key(*p) && !crate::net::url(&p.to_string_lossy())).cloned().collect() };
        if todo.is_empty() { return }
        let (vlc, long, busy) = (self.vlc(), self.lengths.clone(), self.busy.clone());
        if busy.swap(true, std::sync::atomic::Ordering::SeqCst) { return }
        std::thread::spawn(move || { for p in todo { let d = vlc.duration(&p.to_string_lossy()); long.lock().unwrap().insert(p, d); } busy.store(false, std::sync::atomic::Ordering::SeqCst) });
    }
    /// Ce que l'utilisateur fait sur une ligne. `at` : place du curseur, ou numéro de ligne visé.
    pub fn act(self: &Rc<Self>, kind: &str, id: &str, value: &str, at: f32) {
        let k = match self.ui().get_tab().as_str() { "video" => Kind::Video, "audio" => Kind::Audio, _ => Kind::Subs };
        match (kind, id) {
            ("online", _) => return self.online_act(id, value, at),
            ("button", "online") => return self.online_open(),
            ("slider", _) => self.adjust(id, store::snap(id, at as f64)),
            ("reset", _) => self.adjust(id, store::range(id).3),
            ("choice", _) => { let mut u = self.unfolded.borrow_mut(); *u = if *u == id { String::new() } else { id.into() } }
            ("option", _) => { self.unfolded.borrow_mut().clear(); self.pick_option(id, value) }
            ("toggle", "subExact") => { let on = at > 0.5; if on != self.set.on(id) { self.set.set(id, on); self.apply(id) } }
            ("toggle", _) => { self.set.set(id, !self.set.on(id)); self.apply(id) }
            ("line", "track") if k == Kind::Subs => self.pick_sub(value.parse().unwrap_or(-1)),
            ("nudge", _) => self.shift_subs(self.set.num(id) + at as f64),
            ("line", "track") => { self.vlc().pick(k, value.parse().unwrap_or(-1)); }
            ("line", "device") => { self.set.set("device", value); self.vlc().device(value); self.keep() }
            ("title", "addsubs") => { self.ui().set_online(false); self.add_subs() }
            ("button", "picreset") => { self.set.clear(&["hue", "bri", "con", "sat", "gam"]); self.apply("hue") }
            ("button", "prefs") => return self.prefs(match k { Kind::Video => "playback", Kind::Audio => "audio", Kind::Subs => "subs" }),
            ("item", _) => { let p = id.parse().ok().and_then(|i: usize| self.list.borrow().get(i).cloned()); if let Some(p) = p { self.turn_to(&p) } }
            ("move", _) => { let mut l = self.list.borrow_mut(); let (a, b) = (id.parse().unwrap_or(0), (at as usize).min(l.len().saturating_sub(1))); if a < l.len() { let p = l.remove(a); l.insert(b, p) } drop(l); self.ends() }
            ("remove", "item") | ("queue", "remove") => {
                let mut l = self.list.borrow_mut();
                let i = if kind == "queue" { l.len().wrapping_sub(1) } else { at as usize };
                if l.get(i).is_some_and(|p| self.file.borrow().as_ref() != Some(p)) { l.remove(i); }
                drop(l); self.ends()
            }
            ("queue", "reverse") => { self.list.borrow_mut().reverse(); self.ends() }
            ("queue", "repeat") => { self.set.set("repeat", !self.set.on("repeat")); self.keep(); self.ends() }
            ("queue", "shuffle") => self.shuffle(),
            ("queue", "add") => { let l = crate::ask(&self.ui(), crate::Ask::Many); if !l.is_empty() { let first = self.file.borrow().is_none().then(|| l[0].clone()); self.list.borrow_mut().extend(l); if let Some(p) = first { self.load(&p, 0) } self.ends(); self.measure() } }
            ("marks", "add") => self.add_mark(),
            ("marks", "remove") => self.drop_mark(usize::MAX),
            ("remove", "mark") => self.drop_mark(at as usize),
            ("mark", _) => { if let Some(t) = id.parse().ok().and_then(|i: usize| self.marks().get(i).copied()) { self.seek(t) } }
            ("chapter", _) => self.seek(id.parse().unwrap_or(0)),
            _ => {}
        }
        self.refresh()
    }
    pub fn pick_option(self: &Rc<Self>, id: &str, v: &str) {
        match id {
            "sleep" => self.sleep_for(v),
            "stereo" => { self.set.set(id, v.parse().unwrap_or(1.0)); self.apply(id) }
            "eq" => {
                if v != "Custom" {
                    let b = self.eq_names.borrow().iter().position(|n| n == v).map_or(vec![0.0; 11], |i| self.vlc().eq_values(i as u32));
                    for (i, x) in b.iter().enumerate() { self.set.set(&format!("eq{i}"), *x) }
                }
                self.set.set("eq", v); self.apply("eq0")
            }
            _ => { self.set.set(id, v); self.apply(id) }
        }
    }
    pub fn adjust(self: &Rc<Self>, id: &str, v: f64) {
        self.set.set(id, v);
        if id.starts_with("eq") { self.set.set("eq", "Custom") }
        self.apply(id)
    }
    /// Envoie un réglage à VLC.
    pub fn apply(self: &Rc<Self>, id: &str) {
        let (s, v) = (&self.set, self.vlc());
        match id {
            "speed" => v.rate(s.num("speed") as f32),
            "adelay" => v.delay(Kind::Audio, s.num(id)),
            "sdelay" => v.delay(Kind::Subs, if self.own_subs() { 0.0 } else { s.num(id) }),
            "subBar" => self.run_subs(),
            "subSpeed" | "subStay" => { self.retime(); self.run_subs() }
            "subPick" => self.default_sub(),
            "subLang" => self.lang_sub(),
            "zoom" => v.scale(s.text(id).parse().unwrap_or(0.0)),
            "aspect" => v.aspect(&s.text(id)),
            "crop" => v.crop(&s.text(id)),
            "stereo" => v.channel(s.get(id).unwrap_or(1.0) as i32),
            "hue" | "bri" | "con" | "sat" | "gam" => { let k = ["con", "bri", "hue", "sat", "gam"]; v.picture(k.iter().any(|i| s.num(i) != store::range(i).3).then(|| k.map(|i| s.num(i) as f32))) }
            _ if id.starts_with("eq") => { let b: Vec<f64> = (0..11).map(|i| s.num(&format!("eq{i}"))).collect(); v.equalizer((!s.text("eq").is_empty()).then_some(&b[..])) }
            // RLC affiche les sous-titres : c'est immédiat. VLC, lui, ne relit ces choix qu'à son démarrage
            _ if id.starts_with("sub") => { self.dress_subs(); if self.own_subs() || v.sub() < 0 { self.subs.stale.set(true); return self.keep() } let a = self.clone(); self.restyle.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(600), move || a.restart()) }
            _ => {}
        }
        self.keep()
    }
    pub fn bind_panel(self: &Rc<Self>, ui: &Main) {
        ui.set_rows(self.rows.clone().into());
        let a = self.clone(); ui.on_act(move |k, i, v, at| a.act(&k, &i, &v, at));
        let a = self.clone(); ui.on_panel(move |g, t| a.show_panel(&g, &t));
        let a = self.clone(); ui.on_online_menu(move |x, y| a.online_menu(x, y));
        let a = self.clone(); ui.on_show_tab(move |t| a.show_tab(&t));
        let _ = ui.window();
    }
}
