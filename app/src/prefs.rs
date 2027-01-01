//! Réglages : chaque page est une liste de lignes. N'y figurent que des réglages que RLC applique vraiment.
use crate::{panel, shelf::icon, store, App, Entry, Ico, Row, Side, T};
use slint::{Color, ComponentHandle, Model, ModelRc};
use std::rc::Rc;

pub const ACCENTS: [u32; 10] = [0x38BDF8, 0xD37918, 0xE15032, 0xC49E23, 0x19A234, 0x18AAD3, 0x185DD3, 0x8E42FF, 0xF052B3, 0xAFAFAF];
const PAGES: [(&str, &str, &str, &str); 10] = [("general", "Général", "General", "preferences"), ("interface", "Interface", "Interface", "interface"), ("privacy", "Confidentialité", "Privacy", "privacy"), ("controls", "Commandes", "Controls", "hotkeys"),
    ("playback", "Lecture", "Playback", "playback"), ("audio", "Audio", "Audio", "audio"), ("subs", "Sous-titres", "Subtitles", "subtitles"), ("library", "Bibliothèque", "Library", "folder"), ("about", "À propos", "About", "rlc"), ("deep", "Avancé", "Advanced", "")];
pub const LANGS: [(&str, &str, &str, &str); 9] = [("", "Celle du fichier", "The file's own", ""), ("fr", "Français", "French", "fre,fra,fr"), ("en", "Anglais", "English", "eng,en"), ("es", "Espagnol", "Spanish", "spa,es"), ("de", "Allemand", "German", "ger,deu,de"), ("it", "Italien", "Italian", "ita,it"), ("pt", "Portugais", "Portuguese", "por,pt"), ("ja", "Japonais", "Japanese", "jpn,ja"), ("ar", "Arabe", "Arabic", "ara,ar")];
/// Ce que VLC ne lit qu'à son démarrage.
const ENGINE: [&str; 4] = ["sameVol", "hwdec", "deint", "audLang"];
/// La couleur du thème, foncée jusqu'à se lire sur du blanc.
fn ink(c: u32) -> u32 {
    if c == 0x38BDF8 { return 0x0B78AD }
    let part = |n: u32| (c >> n & 255) as f32;
    let lum = |k: f32| [(16, 0.2126), (8, 0.7152), (0, 0.0722)].iter().map(|(n, w)| (part(*n) * k / 255.0).powf(2.2) * w).sum::<f32>();
    let mut k = 1.0;
    while lum(k) > 0.16 { k -= 0.02 }
    [16, 8, 0].iter().fold(0, |a, n| a | ((part(*n) * k) as u32) << n)
}
fn row(kind: &str, id: &str, text: &str) -> Row { Row { kind: kind.into(), id: id.into(), text: text.into(), ..Default::default() } }

impl App {
    pub fn accent(&self) -> String { let a = self.set.text("accent"); if a.len() == 7 && u32::from_str_radix(&a[1..], 16).is_ok() { a } else { "#38BDF8".into() } }
    /// Langue et couleur du thème, sur toute l'interface.
    pub fn dress(self: &Rc<Self>) {
        let ui = self.ui();
        let fr = match self.set.text("language").as_str() { "fr" => true, "en" => false, _ => crate::sys::french() };
        self.fr.set(fr);
        let (t, a) = (ui.global::<T>(), self.accent());
        t.set_fr(fr);
        let c = u32::from_str_radix(&a[1..], 16).unwrap_or(0x38BDF8);
        let shade = |k: f32| Color::from_rgb_u8(((c >> 16 & 255) as f32 * k) as u8, ((c >> 8 & 255) as f32 * k) as u8, ((c & 255) as f32 * k) as u8);
        t.set_accent(shade(1.0));
        t.set_deep(shade(0.37));
        t.set_pale({ let p = |n: u32| (255.0 - (255 - (c >> n & 255)) as f32 * 0.3) as u8; Color::from_rgb_u8(p(16), p(8), p(0)) });
        let k = ink(c);
        t.set_dark_ink(Color::from_argb_encoded(0xff000000 | k));
        t.set_clear(self.clear());
        t.set_accent_mid(shade(0.8125));
        let light = 0.299 * (c >> 16 & 255) as f32 + 0.587 * (c >> 8 & 255) as f32 + 0.114 * (c & 255) as f32;
        t.set_on_accent(if light > 105.0 { Color::from_rgb_u8(0x15, 0x15, 0x15) } else { Color::from_rgb_u8(255, 255, 255) });
        t.set_accents(ACCENTS.map(|c| Color::from_argb_encoded(0xff000000 | c)).as_slice().into());
        let i = ui.global::<Ico>();
        i.set_video(icon("video_duo", &a)); i.set_audio(icon("audio_duo", &a)); i.set_subs(icon("subtitles_duo", &a)); i.set_playback(icon("playback_selected_duo", &a)); i.set_queue(icon("queue_duo", &a)); i.set_bookmarks(icon("bookmarks_duo", &a)); i.set_chapters(icon("chapters_duo", &a));
        self.refresh();
        self.show_shelf();
        self.show_prefs();
    }
    /// Le thème clair est-il demandé ? Sombre tant que rien n'est choisi.
    pub fn clear(&self) -> bool { match self.set.text("theme").as_str() { "light" => true, "system" => crate::sys::light(), _ => false } }
    /// Le thème a changé dans Windows : RLC suit, s'il doit le suivre.
    pub fn theme_tick(self: &Rc<Self>) { if self.set.text("theme") == "system" && self.ui().global::<T>().get_clear() != self.clear() { self.dress() } }
    /// Couleur des icônes et des textes colorés, lisible sur le fond du moment.
    pub fn tint(&self) -> String { let a = self.accent(); if self.ui().global::<T>().get_light() { format!("#{:06X}", ink(u32::from_str_radix(&a[1..], 16).unwrap_or(0x38BDF8))) } else { a } }
    pub fn prefs(self: &Rc<Self>, page: &str) {
        let ui = self.ui();
        if ui.get_mini() { self.mini() }
        ui.set_panel_open(false);
        *self.page.borrow_mut() = (page.into(), String::new());
        ui.set_prefs_open(true);
        self.show_prefs();
        ui.invoke_pref_top();
        self.card();
        self.wake()
    }
    pub fn close_prefs(self: &Rc<Self>) { let ui = self.ui(); ui.set_prefs_open(false); ui.invoke_refocus(); self.keep(); self.card() }
    pub fn choices(&self, id: &str) -> Vec<(String, String)> {
        let l = |v: &[(&str, &'static str, &'static str)]| v.iter().map(|(a, f, e)| (a.to_string(), self.l(f, e).to_string())).collect::<Vec<_>>();
        let clicks = [("", "Rien", "Nothing"), ("play", "Lecture ou pause", "Play or pause"), ("full", "Plein écran", "Full screen"), ("mute", "Couper le son", "Mute")];
        match id {
            "language" => l(&[("", "Celle de l'ordinateur", "Same as the computer"), ("fr", "Français", "Français"), ("en", "English", "English")]),
            "clickAction" => l(&clicks),
            "doubleAction" => l(&[("", "Plein écran", "Full screen"), ("play", "Lecture ou pause", "Play or pause"), ("mute", "Couper le son", "Mute"), ("none", "Rien", "Nothing")]),
            "hwheelAction" => l(&[("", "Avancer ou reculer", "Seek"), ("volume", "Volume", "Volume"), ("none", "Rien", "Nothing")]),
            "wheelAction" => l(&[("", "Volume", "Volume"), ("seek", "Avancer ou reculer", "Seek"), ("none", "Rien", "Nothing")]),
            "resumeMode" => l(&[("ask", "Me le proposer", "Ask me"), ("always", "Toujours", "Always"), ("never", "Jamais", "Never")]),
            "after" => l(&[("", "Lire le suivant", "Play the next one"), ("stop", "S'arrêter", "Stop"), ("close", "Quitter RLC", "Quit RLC")]),
            "hwdec" => l(&[("", "Automatique", "Automatic"), ("d3d11va", "Direct3D 11", "Direct3D 11"), ("dxva2", "DirectX (DXVA 2)", "DirectX (DXVA 2)"), ("none", "Désactivé", "Off")]),
            "deint" => l(&[("", "Automatique", "Automatic"), ("1", "Toujours", "Always"), ("0", "Jamais", "Never")]),
            "sleep" => l(&[("0", "Jamais", "Never"), ("15", "15 minutes", "15 minutes"), ("30", "30 minutes", "30 minutes"), ("45", "45 minutes", "45 minutes"), ("60", "1 heure", "1 hour"), ("end", "À la fin de la vidéo", "When the video ends")]),
            "startVol" => l(&[("", "Le dernier utilisé", "The last one used"), ("25", "25 %", "25 %"), ("50", "50 %", "50 %"), ("75", "75 %", "75 %"), ("100", "100 %", "100 %")]),
            "volMax" => l(&[("", "200 %", "200 %"), ("150", "150 %", "150 %"), ("100", "100 % (sans amplifier)", "100 % (no boost)")]),
            "stereo" => l(&[("1", "Stéréo", "Stereo"), ("7", "Mono", "Mono"), ("3", "Gauche", "Left"), ("4", "Droite", "Right"), ("2", "Stéréo inversée", "Reverse stereo")]),
            "eq" => std::iter::once((String::new(), self.l("Aucun", "None").to_string())).chain(self.eq_names.borrow().iter().map(|n| (n.clone(), n.clone()))).collect(),
            "subColor" => l(&[("", "Blanc", "White"), ("16776960", "Jaune", "Yellow"), ("65280", "Vert", "Green"), ("65535", "Cyan", "Cyan"), ("12105912", "Gris", "Gray")]),
            "subFont" => crate::panel::FONTS.iter().map(|f| (f.0.to_string(), f.1.to_string())).collect(),
            "audLang" | "subLang" => LANGS.iter().map(|x| (x.0.to_string(), self.l(x.1, x.2).to_string())).collect(),
            _ => vec![],
        }
    }
    fn now(&self, id: &str) -> String { match id { "sleep" => if self.sleep_end.get() { "end".into() } else { self.sleep_pick.get().to_string() }, "stereo" => self.set.get(id).unwrap_or(1.0).to_string(), "resumeMode" => { let v = self.set.text(id); if v.is_empty() { "ask".into() } else { v } } _ => self.set.text(id) } }
    fn page_rows(&self, page: &str) -> Vec<Row> {
        let s = &self.set;
        let head = |f: &'static str, e: &'static str| row("head", "", self.l(f, e));
        let pick = |id: &str, f: &'static str, e: &'static str| { let now = self.now(id); let name = self.choices(id).into_iter().find(|c| c.0 == now).map_or(if now == "Custom" { self.l("Personnalisé", "Custom").to_string() } else { now.clone() }, |c| c.1); Row { value: name.into(), ..row("choice", id, self.l(f, e)) } };
        let flip = |id: &str, f: &'static str, e: &'static str| Row { on: s.on(id), ..row("toggle", id, self.l(f, e)) };
        let slide = |id: &str, f: &'static str, e: &'static str, unit: &str| { let v = s.num(id); Row { value: format!("{v}{unit}").into(), at: store::place(id, v), ..row("slider", id, self.l(f, e)) } };
        let button = |id: &str, f: &'static str, e: &'static str| row("button", id, self.l(f, e));
        let note = |f: &'static str, e: &'static str| row("note", "", self.l(f, e));
        match page {
            "general" => {
                vec![head("Apparence", "Appearance"), Row { labels: match s.text("theme").as_str() { "system" => 0, "light" => 2, _ => 1 }, ..row("theme", "theme", self.l("Thème", "Theme")) }, row("accents", "", self.l("Couleur du thème", "Accent color")), pick("language", "Langue", "Language"),
                    head("Démarrage", "Startup"), flip("rememberWindow", "Retrouver la taille de la fenêtre", "Remember the window size"), flip("startFull", "Ouvrir les vidéos en plein écran", "Open videos in full screen"), flip("onTop", "Garder RLC devant les autres fenêtres", "Keep RLC on top of other windows")]
            }
            "about" => {
                let busy = self.upping();
                vec![Row { value: self.l("Lecteur de vidéos et de musiques", "Video and music player").into(), ..row("about", "", &format!("RLC {}", env!("CARGO_PKG_VERSION"))) },
                    head("Mise à jour", "Update"), Row { on: busy.is_some(), value: busy.clone().unwrap_or_default().into(), ..row("up", "", if busy.is_some() { self.l("Mise à jour en cours", "Updating") } else { self.l("Mettre à jour RLC", "Update RLC") }) },
                    flip("updates", "Me prévenir quand une nouvelle version sort", "Tell me when a new version is out"),
                    head("Licences", "Licenses"), note("Lecture assurée par VLC (libVLC 3), de VideoLAN. Textes dans le dossier « licenses » de RLC.", "Playback by VLC (libVLC 3), from VideoLAN. Texts in RLC's “licenses” folder.")]
            }
            "interface" => vec![head("Lecteur", "Player"), slide("hideAfter", "Masquer les barres en plein écran après", "Hide the bars in full screen after", " s"), flip("titleFile", "Afficher le nom du fichier en haut", "Show the file name at the top")],
            "privacy" => vec![head("Historique", "History"), flip("history", "Garder la liste des fichiers lus", "Keep a list of played files"), flip("remember", "Retenir où j'en suis dans chaque fichier", "Remember my position in each file"), row("gap", "", ""), button("forget", "Effacer l'historique et les positions", "Clear history and positions")],
            "controls" => {
                let mut l = vec![head("Souris", "Mouse"), pick("clickAction", "Clic sur l'image", "Click on the picture"), pick("doubleAction", "Double-clic sur l'image", "Double click on the picture"), pick("wheelAction", "Molette", "Wheel"), pick("hwheelAction", "Défilement gauche-droite", "Horizontal scroll"),
                    head("Sauts et volume", "Jumps and volume"), slide("skip1", "Saut court", "Short jump", " s"), slide("skip2", "Saut moyen", "Medium jump", " s"), slide("skip3", "Saut long", "Long jump", " s"), slide("skip4", "Saut très long", "Very long jump", " s"), slide("volumeStep", "Pas du volume", "Volume step", " %"), head("Clavier", "Keyboard")];
                l.push(note("Clique sur une touche, puis appuie sur celle que tu veux. Échap annule.", "Click a key, then press the one you want. Esc cancels."));
                let now = self.catching.borrow().clone();
                l.extend(crate::keys::ACTIONS.iter().map(|k| if k.id == "#" { head(k.fr, k.en) } else { Row { on: now == k.id, value: if now == k.id { self.l("Appuie sur une touche…", "Press a key…").into() } else { self.key_text(k.id).into() }, ..row("key", k.id, self.l(k.fr, k.en)) } }));
                l.extend([row("gap", "", ""), button("keysreset", "Remettre les touches d'origine", "Restore the original keys")]);
                l
            }
            "playback" => vec![head("Ouverture", "Opening"), pick("resumeMode", "Reprendre où je me suis arrêté", "Continue where I left off"), flip("autoplay", "Lancer la lecture dès l'ouverture", "Start playing as soon as a file opens"), slide("defSpeed", "Vitesse au départ", "Default speed", "x"),
                head("Enchaînement", "Order"), pick("after", "À la fin d'un fichier", "When a file ends"), flip("repeat", "Répéter la liste", "Repeat the list"), flip("keepAwake", "Empêcher la mise en veille pendant une vidéo", "Keep the screen on during a video"),
                head("Sommeil", "Sleep"), pick("sleep", "Minuterie de sommeil", "Sleep timer"), note("À l'heure dite, la lecture s'arrête et ta place est gardée.", "When time is up, playback stops and your place is kept.")],
            "deep" => vec![note("Tu n'as normalement rien à changer ici.", "You normally have nothing to change here."), head("Image", "Picture"), pick("hwdec", "Accélération par la carte graphique", "Hardware acceleration"), pick("deint", "Désentrelacer", "Deinterlace"),
                slide("hue", "Teinte", "Hue", "°"), slide("bri", "Luminosité", "Brightness", ""), slide("con", "Contraste", "Contrast", ""), slide("sat", "Saturation", "Saturation", ""), slide("gam", "Gamma", "Gamma", ""), 
                head("Son et souris", "Sound and mouse"), pick("stereo", "Mode stéréo", "Stereo mode"), pick("volMax", "Volume maximum", "Maximum volume"), flip("wheelReverse", "Inverser la molette", "Reverse the wheel"),
                head("Dépannage", "Troubleshooting"), Row { on: crate::crash::report().exists(), ..row("repair", "", "") }],
            "audio" => vec![head("Volume", "Volume"), pick("startVol", "Volume au démarrage", "Volume at startup"), flip("sameVol", "Même volume d'un fichier à l'autre", "Same volume from one file to the next"), head("Son", "Sound"), pick("audLang", "Langue préférée", "Preferred language"), pick("eq", "Égaliseur", "Equalizer")],
            "subs" => {
                let mut l = vec![head("Chargement", "Loading"), flip("subsOn", "Charger les sous-titres posés à côté de la vidéo", "Load subtitles found next to the video"), flip("subBar", "Montrer les sous-titres dans la barre de lecture", "Show the subtitles in the seek bar"), pick("subLang", "Langue préférée", "Preferred language"),
                head("Apparence", "Appearance"), pick("subFont", "Police", "Font"), pick("subColor", "Couleur du texte", "Text color"), slide("subSize", "Taille", "Size", " %"), slide("subOutline", "Contour", "Outline", " px"), slide("subOffset", "Position verticale", "Vertical position", " px"), slide("subBg", "Opacité du fond", "Background opacity", " %"), flip("subBold", "Gras", "Bold")];
                if self.online_ready() {
                    l.push(head("Sous-titres en ligne", "Online subtitles"));
                    match self.account_name() {
                        Some(n) => l.extend([row("note", "", &format!("{} {n}", self.l("Compte OpenSubtitles :", "OpenSubtitles account:"))), row("gap", "", ""), button("osLeave", "Déconnecter le compte", "Disconnect the account")]),
                        None => l.extend([note("Sans compte, le nombre de téléchargements par jour est plus petit.", "Without an account, you get fewer downloads per day."), row("field", "osUser", self.l("Nom OpenSubtitles", "OpenSubtitles name")), row("field", "osPass", self.l("Mot de passe", "Password")),
                            row("gap", "", ""), button("osJoin", "Connecter mon compte", "Connect my account"), row("gap", "", ""), button("osSite", "Créer un compte gratuit", "Create a free account")]),
                    }
                }
                l
            }
            _ => {
                let mut l = vec![head("Dossiers suivis", "Media folders")];
                let d = self.shelf.lib.read();
                if d.folders.is_empty() { l.push(note("Aucun dossier pour l'instant", "No folder yet")) }
                l.extend(d.folders.iter().map(|f| row("folder", f, f)));
                l.extend([row("gap", "", ""), button("addFolder", "Ajouter un dossier", "Add a folder"), row("gap", "", ""), button("rescan", "Actualiser la bibliothèque", "Refresh the library"), row("gap", "", ""), note("Retirer un dossier ne supprime aucun fichier de l'ordinateur.", "Removing a folder never deletes files from your computer.")]);
                l
            }
        }
    }
    pub fn show_prefs(&self) {
        let ui = self.ui();
        if !ui.get_prefs_open() { return }
        let (page, find) = self.page.borrow().clone();
        let mut side = vec![];
        for (i, (id, f, e, ic)) in PAGES.iter().enumerate().filter(|p| p.1.0 != "deep") {
            if *id == "about" { side.push(Side::default()) }
            if i == 0 || i == 4 { side.push(Side { text: self.l(if i == 0 { "Application" } else { "Médias" }, if i == 0 { "App" } else { "Media" }).into(), ..Default::default() }) }
            side.push(Side { id: (*id).into(), text: self.l(f, e).into(), icon: icon(ic, &self.tint()), on: find.is_empty() && (*id == page || *id == "about" && page == "deep"), tint: true });
        }
        ui.set_pages(side.as_slice().into());
        let rows = if find.is_empty() { self.page_rows(&page) } else {
            let mut l = vec![];
            for p in PAGES { let m: Vec<Row> = self.page_rows(p.0).into_iter().filter(|r| !matches!(r.kind.as_str(), "head" | "gap" | "note" | "about" | "up" | "repair") && r.text.to_lowercase().contains(&find)).collect(); if !m.is_empty() { l.push(row("head", "", self.l(p.1, p.2))); l.extend(m) } }
            if l.is_empty() { l.push(row("head", "", self.l("Aucun résultat", "No results"))) }
            l
        };
        ui.set_prefs_deep(find.is_empty() && page == "deep");
        ui.set_prefs_title(if find.is_empty() { PAGES.iter().find(|p| p.0 == page).map_or("", |p| self.l(p.1, p.2)) } else { self.l("Recherche", "Search") }.into());
        // sur place si la page est la même : un curseur tenu n'est pas remplacé
        let old = ui.get_prefs();
        if old.row_count() == rows.len() && rows.iter().zip(old.iter()).all(|(a, b)| a.kind == b.kind && a.id == b.id) { for (i, r) in rows.into_iter().enumerate() { if old.row_data(i).as_ref() != Some(&r) { old.set_row_data(i, r) } } } else { ui.set_prefs(ModelRc::new(slint::VecModel::from(rows))) }
    }
    pub fn pref_menu(self: &Rc<Self>, id: &str, x: f32, y: f32) {
        let now = self.now(id);
        let l = self.choices(id).into_iter().map(|(v, t)| Entry { id: format!("set:{id}={v}").into(), text: t.into(), checked: v == now, ..Default::default() }).collect();
        self.pop(l, x, y, 318.0, 38.0)
    }
    pub fn pref_pick(self: &Rc<Self>, s: &str) {
        let (id, v) = s.split_once('=').unwrap_or((s, ""));
        if id == "sleep" { self.sleep_for(v) } else if id == "eq" || id == "stereo" { self.pick_option(id, v) } else { self.set.set(id, v); self.effect(id) }
        self.show_prefs()
    }
    pub fn pref(self: &Rc<Self>, kind: &str, id: &str, at: f32) {
        match (kind, id) {
            ("toggle", _) => { self.set.set(id, !self.set.on(id)); self.effect(id) }
            ("slider", _) => { self.set.set(id, store::snap(id, at as f64)); self.effect(id) }
            ("reset", _) => { self.set.set(id, store::range(id).3); self.effect(id) }
            ("accent", _) => { self.set.set("accent", format!("#{:06X}", ACCENTS[(at as usize).min(9)])); self.dress(); self.keep() }
            ("folder", _) => { self.shelf.lib.remove_folder(id); self.shelf.lib.save(); self.show_shelf() }
            ("theme", _) => { self.set.set("theme", ["system", "dark", "light"][(at as usize).min(2)]); self.dress(); self.keep() }
            (_, "addFolder") => { self.add_folder(); }
            (_, "rescan") => { self.shelf.lib.scan(self.vlc()); self.toast(self.l("Actualisation lancée", "Refreshing")) }
            ("key", _) => { let same = *self.catching.borrow() == id; *self.catching.borrow_mut() = if same { String::new() } else { id.into() }; self.ui().invoke_refocus() }
            ("unkey", _) => { self.catching.borrow_mut().clear(); self.set.set(&format!("key:{id}"), "none"); self.keep() }
            (_, "keysreset") => self.keys_reset(),
            (_, "osJoin") => self.account_join(),
            (_, "osLeave") => self.account_leave(),
            (_, "osSite") => crate::net::browse("https://www.opensubtitles.com/"),
            (_, "look") => self.look(true),
            (_, "crash") => crate::net::browse(&crate::crash::report().to_string_lossy()),
            (_, "hello") => return self.hello(),
            (_, "forget") => { self.shelf.lib.forget(); self.shelf.lib.save(); self.show_shelf(); self.toast(self.l("Historique effacé", "History cleared")) }
            (_, "picreset") => { self.set.clear(&["hue", "bri", "con", "sat", "gam"]); self.apply("hue") }
            _ => {}
        }
        self.show_prefs()
    }
    /// Applique un réglage tout de suite.
    fn effect(self: &Rc<Self>, id: &str) {
        match id {
            "language" => self.dress(),
            "onTop" => self.on_top(),
            "titleFile" => self.ui().set_show_name(self.set.on(id)),
            "volMax" => { let v = self.level.get(); if v > self.top() { self.set_level(v) } }
            "repeat" => self.ends(),
            "subsOn" => { let f = self.file.borrow().clone(); if let Some(f) = f { self.find_subs(&f); self.refresh() } }
            _ if ENGINE.contains(&id) => { let a = self.clone(); self.restyle.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(600), move || a.restart()) }
            "subSize" => { self.set.set("subExact", false); self.apply(id) }
            _ if id.starts_with("sub") || ["hue", "bri", "con", "sat", "gam"].contains(&id) => self.apply(id),
            _ => {}
        }
        self.keep()
    }
    pub fn on_top(&self) { use slint::winit_030::{winit::window::WindowLevel, WinitWindowAccessor}; let on = self.set.on("onTop") || self.ui().get_mini() || self.test; self.ui().window().with_winit_window(|w| w.set_window_level(if on { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal })); }
    pub fn top(&self) -> f32 { self.set.text("volMax").parse::<f32>().map_or(2.0, |v| v / 100.0) }
    /// Options données à VLC à son démarrage.
    pub fn engine_options(s: &store::Store) -> Vec<String> {
        let mut o = panel::sub_options(s);
        let v = s.text("hwdec"); if !v.is_empty() { o.push(format!("--avcodec-hw={v}")) }
        if s.on("sameVol") { o.extend(["--audio-filter=normvol:gain", "--gain-value=2.5"].map(String::from)) }      // baisse ce qui est fort, puis remonte l'ensemble
        let v = s.text("deint"); if !v.is_empty() { o.push(format!("--deinterlace={v}")) }
        for (id, k) in [("audLang", "audio"), ("subLang", "sub")] { let v = s.text(id); if let Some(l) = LANGS.iter().find(|l| l.0 == v && !v.is_empty()) { o.push(format!("--{k}-language={}", l.3)) } }
        o.push("--no-sub-autodetect-file".into());      // RLC les cherche lui-même
        o
    }
    pub fn bind_prefs(self: &Rc<Self>, ui: &crate::Main) {
        let a = self.clone(); ui.on_pref_page(move |p| { a.catching.borrow_mut().clear(); *a.page.borrow_mut() = (p.into(), String::new()); a.show_prefs(); a.ui().invoke_pref_top() });
        let a = self.clone(); ui.on_pref_act(move |k, i, v, at| if k == "field" { a.account_type(&i, &v) } else { a.pref(&k, &i, at) });
        let a = self.clone(); ui.on_pref_drop(move |i, x, y| a.pref_menu(&i, x, y));
        let a = self.clone(); ui.on_pref_away(move || { a.catching.borrow_mut().clear(); a.close_prefs() });
        let a = self.clone(); ui.on_pref_find(move |t| { a.page.borrow_mut().1 = t.trim().to_lowercase(); a.show_prefs(); a.ui().invoke_pref_top() });
    }
}
