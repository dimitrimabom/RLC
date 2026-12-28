//! Préréglages des sous-titres : un nom, des réglages, et la série à laquelle ils reviennent tout seuls.
use crate::{prefs::LANGS, App, Main, Preset};
use serde_json::{json, Map, Value};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::path::Path;
use std::rc::Rc;

/// Ce qui règle l'heure et la piste : ne vaut que pour la file en cours.
pub const TIMING: [&str; 4] = ["sdelay", "subSpeed", "subStay", "subPick"];
/// L'apparence et la langue, gardées d'une séance à l'autre.
const LOOK: [&str; 10] = ["subLang", "subFont", "subColor", "subExact", "subSize", "subPx", "subOutline", "subOffset", "subBg", "subBold"];

/// La série d'une vidéo : sa clé, son nom et sa saison. « Ma.Série.S01E03.mkv » donne « Ma Série », saison 1.
pub fn series(stem: &str) -> Option<(String, Option<u32>)> {
    let mut s = String::new();
    let mut deep = 0;
    for c in stem.chars() { match c { '[' | '(' => deep += 1, ']' | ')' => deep = (deep - 1).max(0), _ if deep > 0 => {} '.' | '_' => s.push(' '), c => s.push(c) } }
    let w: Vec<&str> = s.split_whitespace().collect();
    let digits = |t: &str, n: usize| (1..=n).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
    let name = |i: usize| { let n = w[..i].join(" "); let n = n.trim_end_matches([' ', '-', '–']).trim(); (!n.is_empty()).then(|| n.to_string()) };
    for (i, t) in w.iter().enumerate().skip(1) {
        let l = t.to_lowercase();
        if let Some((a, b)) = l.strip_prefix('s').and_then(|r| r.split_once('e')) { if digits(a, 2) && b.starts_with(|c: char| c.is_ascii_digit()) { return Some((name(i)?, a.parse().ok())) } }
        if let Some((a, b)) = l.split_once('x') { if digits(a, 2) && digits(b, 3) && b.len() > 1 { return Some((name(i)?, a.parse().ok())) } }
        let bare = l.trim_end_matches('.');
        if ["episode", "épisode", "ep", "e"].iter().any(|k| bare.strip_prefix(k).is_some_and(|r| digits(r, 4) || (r.is_empty() && *k != "e" && w.get(i + 1).is_some_and(|n| digits(n, 4))))) { return Some((name(i)?, None)) }
    }
    // « Nom - 012 »
    let i = w.len().checked_sub(1).filter(|i| *i > 0 && digits(w[*i], 3))?;
    Some((name(i)?, None))
}
/// Clé d'une vidéo : sa série, sinon son dossier.
fn key(p: &Path) -> String {
    match series(&p.file_stem().unwrap_or_default().to_string_lossy()) { Some((n, _)) => n.to_lowercase(), None => format!("dir:{}", p.parent().unwrap_or(p).to_string_lossy().to_lowercase()) }
}

impl App {
    fn presets(&self) -> Map<String, Value> { self.set.raw("presets").and_then(|v| v.as_object().cloned()).unwrap_or_default() }
    fn taken(&self, ids: &[&str]) -> Map<String, Value> { ids.iter().filter_map(|i| Some((i.to_string(), self.set.raw(i)?))).collect() }
    fn give(&self, ids: &[&str], from: &Value) { for i in ids { match from.get(*i) { Some(v) => self.set.set(i, v.clone()), None => self.set.clear(&[*i]) } } }
    /// L'apparence habituelle, celle d'avant tout préréglage.
    pub fn plain_subs(&self) {
        if !self.set.text("preset").is_empty() { self.give(&LOOK, &self.set.raw("presetBase").unwrap_or(json!({}))); self.set.set("preset", "") }
        self.set.clear(&TIMING);
    }
    fn wear(&self, name: &str) {
        let Some(p) = self.presets().get(name).cloned() else { return };
        if self.set.text("preset").is_empty() { self.set.set("presetBase", Value::Object(self.taken(&LOOK))) }
        let v = p.get("v").cloned().unwrap_or(json!({}));
        self.give(&LOOK, &v); self.give(&TIMING, &v);
        self.set.set("preset", name)
    }
    /// Une vidéo s'ouvre : le préréglage de sa série revient ; un autre ne la suit pas.
    pub fn preset_for(self: &Rc<Self>, p: &Path, new: bool) {
        let (now, k) = (self.set.text("preset"), key(p));
        let all = self.presets();
        let auto = |v: &Value| v["auto"].as_bool().unwrap_or(false);
        let mine = all.iter().find(|(_, v)| auto(v) && v["key"] == json!(k)).map(|x| x.0.clone());
        self.subs.tell.set(mine.is_some());
        match mine {
            Some(n) => if new || n != now { self.wear(&n) },
            None => if new || all.get(&now).is_some_and(auto) { self.plain_subs() },
        }
        if self.set.text("preset").is_empty() { *self.subs.was.borrow_mut() = self.taken(&LOOK) }
        self.retime();
        self.dress_subs()
    }
    /// Le nouveau choix se voit tout de suite.
    fn preset_seen(self: &Rc<Self>) {
        self.retime();
        self.apply("subColor");
        self.default_sub();
        self.apply("sdelay");
        self.show_presets();
        self.refresh()
    }
    pub fn preset_pick(self: &Rc<Self>, name: &str) { if name.is_empty() { self.plain_subs() } else { self.wear(name) } self.preset_seen() }
    pub fn preset_box(self: &Rc<Self>) {
        let ui = self.ui();
        let Some(p) = self.file.borrow().clone() else { return };
        let found = series(&p.file_stem().unwrap_or_default().to_string_lossy());
        let dir = p.parent().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy().into_owned();
        ui.set_preset_name(found.as_ref().map_or(dir.clone(), |f| f.0.clone()).into());
        ui.set_preset_auto(match found { Some(_) => self.l("L'appliquer seul à chaque épisode de la série", "Apply it to every episode of the show"), None => self.l("L'appliquer seul aux vidéos de ce dossier", "Apply it to the videos in this folder") }.into());
        ui.set_preset_found(match found { Some((n, Some(s))) => format!("{} {n}, {} {s}", self.l("Série reconnue :", "Show found:"), self.l("saison", "season")), Some((n, None)) => format!("{} {n}", self.l("Série reconnue :", "Show found:")), None => format!("{} {dir}", self.l("Dossier :", "Folder:")) }.into());
        ui.set_preset_open(true)
    }
    pub fn preset_close(&self) { let ui = self.ui(); ui.set_preset_open(false); ui.invoke_refocus() }
    fn preset_save(self: &Rc<Self>, name: &str, auto: bool) {
        let name = name.trim();
        let Some(p) = self.file.borrow().clone().filter(|_| !name.is_empty()) else { return };
        let mut all = self.presets();
        let k = key(&p);
        if auto { for v in all.values_mut() { if v["key"] == json!(k) { v["auto"] = json!(false) } } }      // un seul préréglage revient seul pour une série
        let mut v = self.taken(&LOOK);
        v.extend(self.taken(&TIMING));
        all.insert(name.into(), json!({ "auto": auto, "key": k, "v": v }));
        self.set.set("presets", Value::Object(all));
        // ce qui vient d'être réglé appartient au préréglage : l'apparence habituelle redevient celle d'avant
        if self.set.text("preset").is_empty() { let w = self.subs.was.borrow().clone(); self.set.set("presetBase", Value::Object(w)) }
        self.set.set("preset", name);
        self.preset_close();
        self.keep();
        self.show_presets();
        self.say(&format!("{} {name}", self.l("Préréglage enregistré :", "Preset saved:")))
    }
    fn preset_update(self: &Rc<Self>) {
        let (n, mut all) = (self.set.text("preset"), self.presets());
        let Some(p) = all.get_mut(&n) else { return };
        let mut v = self.taken(&LOOK);
        v.extend(self.taken(&TIMING));
        p["v"] = Value::Object(v);
        self.set.set("presets", Value::Object(all));
        self.keep();
        self.show_presets();
        self.say(&format!("{} {n}", self.l("Préréglage mis à jour :", "Preset updated:")))
    }
    fn preset_drop(self: &Rc<Self>, name: &str) {
        let mut all = self.presets();
        all.remove(name);
        self.set.set("presets", Value::Object(all));
        if self.set.text("preset") == name { self.preset_pick("") } else { self.show_presets() }
        self.keep()
    }
    /// « Français, −2,6 s, jaune, 130 % »
    fn preset_note(&self, v: &Value) -> String {
        let (n, t) = (|k: &str| v[k].as_f64(), |k: &str| v[k].as_str().unwrap_or_default());
        let mut o = vec![];
        if let Some(l) = LANGS.iter().find(|l| !l.0.is_empty() && l.0 == t("subLang")) { o.push(self.l(l.1, l.2).to_string()) }
        if let Some(d) = n("sdelay").filter(|d| d.abs() > 0.001) { o.push(self.seconds(d)) }
        if let Some(c) = self.choices("subColor").into_iter().find(|c| !c.0.is_empty() && c.0 == t("subColor")) { o.push(c.1.to_lowercase()) }
        if v["subExact"].as_bool().unwrap_or(false) { o.push(format!("{} px", n("subPx").unwrap_or(48.0))) } else if let Some(s) = n("subSize").filter(|s| *s != 100.0) { o.push(format!("{s} %")) }
        if o.is_empty() { self.l("Sans décalage, apparence d'origine", "No delay, original look").into() } else { o.join(", ") }
    }
    pub fn show_presets(&self) {
        let (ui, now) = (self.ui(), self.set.text("preset"));
        let mut l = vec![Preset { name: self.l("Par défaut", "Default").into(), note: self.l("Tes réglages habituels", "Your usual settings").into(), on: now.is_empty(), id: "".into() }];
        l.extend(self.presets().iter().map(|(n, p)| Preset { name: n.into(), note: self.preset_note(&p["v"]).into(), on: *n == now, id: n.into() }));
        ui.set_presets(ModelRc::new(VecModel::from(l)));
        ui.set_preset(now.into())
    }
    pub fn bind_presets(self: &Rc<Self>, ui: &Main) {
        self.plain_subs();
        let a = self.clone(); ui.on_preset_act(move |k, n| match k.as_str() { "pick" => a.preset_pick(&n), "new" => a.preset_box(), "update" => a.preset_update(), "drop" => a.preset_drop(&n), "prefs" => a.prefs("subs"), _ => a.preset_close() });
        let a = self.clone(); ui.on_preset_save(move |n, on| a.preset_save(&n, on));
        let _ = ui.window();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_show() {
        let s = |t: &str| series(t).map(|(n, s)| (n, s.unwrap_or(0)));
        let is = |n: &str, k: u32| Some((n.to_string(), k));
        assert_eq!(s("Low Tide - S01E03"), is("Low Tide", 1));
        assert_eq!(s("Ma.Série.s02e10.1080p.WEB"), is("Ma Série", 2));
        assert_eq!(s("Low Tide 1x04"), is("Low Tide", 1));
        assert_eq!(s("Low Tide Épisode 12"), is("Low Tide", 0));
        assert_eq!(s("[Groupe] Low Tide - 012 [1080p]"), is("Low Tide", 0));
        assert_eq!((s("Un film (2024)"), s("Un film 2024"), s("S01E02"), s("300")), (None, None, None, None));
        assert_eq!(key(Path::new("a/Low Tide - S01E03.mkv")), key(Path::new("b/low.tide.S02E01.mp4")));
    }
}
