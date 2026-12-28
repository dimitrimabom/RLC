//! Sous-titres écrits en texte : RLC les lit et les affiche lui-même. Décalage et apparence changent donc tout de suite.
//! Les sous-titres en images, ou enfermés dans la vidéo, restent affichés par VLC.
use crate::{pulse::Clock, vlc::Kind, vlc::State, App, Block, Line, Main};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Une réplique, en millisecondes.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue { pub a: i64, pub b: i64, pub text: String }
pub struct Track { pub id: i32, path: PathBuf, pub name: String, cues: Rc<Vec<Cue>> }
/// Numéro de la première piste tenue par RLC, loin de ceux de VLC.
const FIRST: i32 = 1_000_000;
/// Secondes gardées dans la loupe de chaque côté de la lecture, et distance avant de la refaire.
const AROUND: f64 = 60.0;
const AGAIN: f64 = 15.0;
/// La barre montre au plus ce nombre de passages : deux répliques plus proches n'en font qu'un.
const PARTS: i64 = 300;

#[derive(Default)]
pub struct Subs {
    tracks: RefCell<Vec<Track>>, now: Cell<Option<i32>>, next: Cell<i32>,
    clock: RefCell<Clock>, timer: Timer,
    timed: RefCell<Option<(i32, Rc<Vec<Cue>>)>>,      // les répliques, une fois vitesse et durée appliquées
    base: Cell<Option<f64>>,      // instant du film autour duquel la loupe est dessinée
    drawn: Cell<i64>,             // durée du film pour laquelle la barre est dessinée ; 0 : à refaire
    lens: Cell<Option<Instant>>, held: Cell<u8>,      // la loupe reste ouverte jusque-là
    pub fresh: Cell<bool>, pub tell: Cell<bool>,      // nouvelle file ; préréglage à annoncer
    pub was: RefCell<serde_json::Map<String, serde_json::Value>>,      // apparence à l'ouverture de la vidéo
    pub stale: Cell<bool>,        // l'apparence a changé sans que VLC le sache
}

/// Texte d'un fichier, quel que soit son codage.
fn decode(b: &[u8]) -> String {
    match b {
        [0xff, 0xfe, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        [0xfe, 0xff, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        _ => match std::str::from_utf8(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)) {
            Ok(s) => s.into(),
            Err(_) => { const HIGH: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];
                b.iter().map(|c| if (0x80..0xa0).contains(c) { HIGH[*c as usize - 0x80] } else { *c as char }).collect() }
        },
    }
}
/// « 01:02:03,456 », « 02:03.456 » ou « 1:02:03.45 ».
fn time(s: &str) -> Option<i64> {
    let (hms, frac) = s.trim().split_once([',', '.']).unwrap_or((s.trim(), "0"));
    let mut t = 0i64;
    for p in hms.split(':') { t = t.checked_mul(60)?.checked_add(p.trim().parse::<u32>().ok()? as i64)? }
    let f: String = frac.chars().take_while(char::is_ascii_digit).chain("000".chars()).take(3).collect();
    Some(t * 1000 + f.parse::<i64>().ok()?)
}
/// Retire les marques de mise en forme : <i>, {\an8}…
fn plain(s: &str) -> String {
    let (mut o, mut rest) = (String::new(), s);
    while let Some(i) = rest.find(['<', '{']) {
        o += &rest[..i];
        let (tag, end) = (&rest[i..], if rest[i..].starts_with('<') { '>' } else { '}' });
        let known = tag[1..].starts_with(|c: char| if end == '>' { c.is_ascii_alphanumeric() || c == '/' } else { c == '\\' });
        match tag.find(end).filter(|_| known) { Some(n) => rest = &tag[n + 1..], None => { o += &tag[..1]; rest = &tag[1..] } }
    }
    o += rest;
    for (a, b) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")] { if o.contains(a) { o = o.replace(a, b) } }
    o.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}
/// Les répliques d'un fichier SRT, VTT, ASS ou SSA, dans l'ordre. `None` : ce n'est pas du texte minuté.
pub fn parse(s: &str) -> Option<Vec<Cue>> {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let mut out: Vec<Cue> = vec![];
    if s.lines().any(|l| l.starts_with("Dialogue:")) {
        let (mut a, mut b, mut n) = (1, 2, 10);
        let mut events = false;
        for l in s.lines() {
            if l.starts_with('[') { events = l.trim().eq_ignore_ascii_case("[events]") }
            if let Some(f) = l.strip_prefix("Format:").filter(|_| events) {
                let f: Vec<_> = f.split(',').map(str::trim).collect();
                let at = |k: &str| f.iter().position(|x| x.eq_ignore_ascii_case(k));
                if let (Some(x), Some(y)) = (at("Start"), at("End")) { (a, b, n) = (x, y, f.len()) }
            }
            let Some(d) = l.strip_prefix("Dialogue:") else { continue };
            let f: Vec<_> = d.splitn(n, ',').collect();
            if f.len() < n || f[n - 1].contains("\\p1") { continue }      // \p1 : un dessin, pas du texte
            if let (Some(a), Some(b)) = (time(f[a]), time(f[b])) { out.push(Cue { a, b, text: plain(&f[n - 1].replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ")) }) }
        }
    } else {
        let l: Vec<_> = s.lines().collect();
        let span = |x: &str| { let (a, b) = x.split_once("-->")?; Some((time(a)?, time(b.split_whitespace().next()?)?)) };
        let starts: Vec<_> = l.iter().enumerate().filter_map(|(i, x)| span(x).map(|t| (i, t))).collect();
        for (k, (i, (a, b))) in starts.iter().enumerate() {
            let mut end = starts.get(k + 1).map_or(l.len(), |n| n.0);
            // la ligne juste avant la réplique suivante est son numéro
            if k + 1 < starts.len() && end > i + 1 && !l[end - 1].trim().is_empty() && (l[end - 1].trim().parse::<u32>().is_ok() || (end > i + 2 && l[end - 2].trim().is_empty())) { end -= 1 }
            let text = l[i + 1..end].iter().take_while(|x| !x.starts_with("NOTE") && !x.starts_with("STYLE")).copied().collect::<Vec<_>>().join("\n");
            out.push(Cue { a: *a, b: *b, text: plain(&text) })
        }
    }
    out.retain(|c| c.b > c.a && !c.text.is_empty());
    out.sort_by_key(|c| (c.a, c.b));
    out.dedup();
    (!out.is_empty()).then_some(out)
}
fn read(p: &Path) -> Option<Vec<Cue>> {
    if !crate::is(p, &["srt", "vtt", "ass", "ssa", "txt", "sub"]) || std::fs::metadata(p).ok()?.len() > 20 << 20 { return None }
    parse(&decode(&std::fs::read(p).ok()?))
}
/// Ce qui se dit à l'instant `t` ; deux répliques en même temps se suivent.
pub fn said(l: &[Cue], t: i64) -> String { l.iter().take_while(|c| c.a <= t).filter(|c| t < c.b).map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n") }
/// Début de la réplique d'avant (-1) ou d'après (1).
pub fn turn(l: &[Cue], t: i64, dir: i32) -> Option<i64> { if dir > 0 { l.iter().find(|c| c.a > t + 300).map(|c| c.a) } else { l.iter().rev().find(|c| c.a < t - 1000).map(|c| c.a) } }
/// Applique la vitesse, puis la durée à l'écran ; une réplique allongée s'arrête où commence la suivante.
pub fn paced(l: &[Cue], speed: f64, stay: f64) -> Vec<Cue> {
    let at = |t: i64| (t as f64 / speed).round() as i64;
    l.iter().enumerate().map(|(i, c)| {
        let (a, b) = (at(c.a), at(c.b));
        let long = a + ((b - a) as f64 * stay).round() as i64;
        let b = match l[i + 1..].iter().find(|n| n.a >= c.b).map(|n| at(n.a)) { Some(n) if long > b => long.min(n.max(b)), _ => long };
        Cue { a, b: b.max(a + 1), text: c.text.clone() }
    }).collect()
}
/// Les passages parlés d'un film de `n` ms.
pub fn passages(l: &[Cue], n: i64) -> Vec<(i64, i64)> {
    let mut o: Vec<(i64, i64)> = vec![];
    for c in l { match o.last_mut() { Some(p) if c.a - p.1 < n / PARTS => p.1 = p.1.max(c.b), _ => o.push((c.a, c.b)) } }
    o
}
/// Fichiers de sous-titres posés avec la vidéo, celui dans la langue voulue en tête.
fn speaks(rest: &str, lang: &str) -> bool {
    let Some(l) = crate::prefs::LANGS.iter().find(|l| !lang.is_empty() && l.0 == lang) else { return false };
    rest.split(|c: char| !c.is_alphanumeric()).any(|w| l.3.split(',').any(|k| k == w) || w == l.2.to_lowercase() || w == l.1.to_lowercase())
}
fn beside(p: &Path, lang: &str) -> Vec<PathBuf> {
    let (Some(d), Some(stem)) = (p.parent(), p.file_stem().map(|s| s.to_string_lossy().to_lowercase())) else { return vec![] };
    let mut l: Vec<PathBuf> = ["", "Subs", "Subtitles"].iter().filter_map(|s| std::fs::read_dir(d.join(s)).ok()).flatten().flatten().map(|e| e.path())
        .filter(|q| crate::is(q, &crate::SUBS) && q.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase().starts_with(&stem))).collect();
    let key = |q: &PathBuf| {
        let s = q.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        let rest = s[stem.len()..].to_string();
        (!speaks(&rest, lang), rest.len(), rest)
    };
    l.sort_by_cached_key(key);
    l
}

impl App {
    fn cues(&self) -> Option<Rc<Vec<Cue>>> {
        let n = self.subs.now.get()?;
        if let Some((_, l)) = self.subs.timed.borrow().as_ref().filter(|t| t.0 == n) { return Some(l.clone()) }
        let l = self.subs.tracks.borrow().iter().find(|t| t.id == n)?.cues.clone();
        let (speed, stay) = (self.set.num("subSpeed").max(0.1), self.set.num("subStay"));
        let l = if speed == 1.0 && stay == 1.0 { l } else { Rc::new(paced(&l, speed, stay)) };
        *self.subs.timed.borrow_mut() = Some((n, l.clone()));
        Some(l)
    }
    /// Les répliques ont changé d'heure : tout se redessine.
    pub fn retime(&self) { *self.subs.timed.borrow_mut() = None; self.subs.base.set(None); self.subs.drawn.set(0) }
    /// La piste voulue à chaque vidéo : celle choisie par son rang, sinon par sa langue.
    pub fn default_sub(self: &Rc<Self>) {
        let l = self.sub_tracks();
        match self.set.text("subPick").as_str() {
            "off" => self.pick_sub(-1),
            n => match n.parse::<usize>().ok().and_then(|n| l.iter().filter(|t| t.0 >= 0).nth(n.wrapping_sub(1))) {
                Some(t) => if !t.2 { self.pick_sub(t.0) },
                None => self.lang_sub(),
            }
        }
    }
    pub fn lang_sub(self: &Rc<Self>) {
        let (l, lang) = (self.sub_tracks(), self.set.text("subLang"));
        let film = self.file.borrow().as_ref().and_then(|p| p.file_stem()).map_or(0, |s| s.to_string_lossy().chars().count());
        let hit = |t: &&(i32, String, bool, bool)| t.0 >= 0 && speaks(&if t.3 { t.1.chars().skip(film).collect::<String>() } else { t.1.clone() }.to_lowercase(), &lang);
        let best = l.iter().filter(|t| t.3).find(hit).or_else(|| l.iter().find(hit)).or_else(|| l.iter().find(|t| t.2 && t.0 >= 0)).or_else(|| l.iter().find(|t| t.3));
        if let Some(t) = best { if !t.2 { self.pick_sub(t.0) } }
    }
    /// Vrai quand c'est RLC, et non VLC, qui affiche les sous-titres.
    pub fn own_subs(&self) -> bool { self.subs.now.get().is_some() }
    /// Toutes les pistes : celles de VLC, puis celles de RLC. Le dernier champ dit si elle vient d'un fichier.
    pub fn sub_tracks(&self) -> Vec<(i32, String, bool, bool)> {
        let now = self.subs.now.get();
        let added = self.added.borrow();
        let mut l: Vec<_> = self.vlc().tracks(Kind::Subs).into_iter().map(|(id, name, on)| { let own = added.iter().find(|a| a.0 == id); (id, own.map_or(name, |a| a.1.clone()), on && now.is_none(), own.is_some()) }).collect();
        let mine = self.subs.tracks.borrow();
        if l.is_empty() && !mine.is_empty() { l.push((-1, String::new(), now.is_none(), false)) }
        l.extend(mine.iter().map(|t| (t.id, t.name.clone(), now == Some(t.id), true)));
        l
    }
    pub fn pick_sub(self: &Rc<Self>, id: i32) {
        let own = id >= FIRST;
        self.subs.now.set(own.then_some(id));
        self.retime();
        // VLC affiche de nouveau : il doit connaître l'apparence choisie entre-temps
        if !own && id >= 0 && self.subs.stale.replace(false) { self.vlc().pick(Kind::Subs, id); self.restart() } else { self.vlc().pick(Kind::Subs, if own { -1 } else { id }) }
        self.apply("sdelay");
        self.run_subs()
    }
    /// Prend un fichier de texte ; faux s'il faut le laisser à VLC.
    pub fn take_sub(self: &Rc<Self>, p: &Path) -> Option<i32> {
        let cues = Rc::new(read(p)?);
        let mut l = self.subs.tracks.borrow_mut();
        if let Some(t) = l.iter_mut().find(|t| t.path == p) { t.cues = cues; self.retime(); return Some(t.id) }
        let id = FIRST + self.subs.next.replace(self.subs.next.get() + 1);
        l.push(Track { id, path: p.into(), name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(), cues });
        Some(id)
    }
    /// Nouvelle vidéo : reprend les sous-titres posés à côté d'elle.
    pub fn find_subs(self: &Rc<Self>, p: &Path) {
        self.subs.tracks.borrow_mut().clear();
        self.subs.now.set(None);
        self.retime();
        if self.set.on("subsOn") && !crate::sound(p) && !crate::net::url(&p.to_string_lossy()) {
            // sans langue choisie, celle de l'application passe devant
            let lang = self.set.text("subLang");
            let mut l = beside(p, if lang.is_empty() { self.l("fr", "en") } else { &lang });
            // une paire .idx et .sub ne compte qu'une fois
            let pairs: Vec<_> = l.iter().filter(|q| crate::is(q, &["idx"])).map(|q| q.with_extension("sub")).collect();
            l.retain(|q| !pairs.contains(q));
            for q in l { match self.take_sub(&q) { Some(id) => if self.subs.now.get().is_none() { self.subs.now.set(Some(id)) }, None => self.hand_sub(&q, false) } }
        }
        self.run_subs()
    }
    pub fn drop_subs(self: &Rc<Self>) { self.subs.tracks.borrow_mut().clear(); self.subs.now.set(None); self.run_subs() }
    /// L'affichage ne travaille que si RLC a des sous-titres à montrer.
    pub fn run_subs(self: &Rc<Self>) {
        let ui = self.ui();
        ui.set_cue_told(self.seconds(self.set.num("sdelay")).into());
        ui.set_cue_on(self.own_subs() && self.set.on("subBar"));
        if !self.own_subs() { self.subs.timer.stop(); ui.set_cue(Default::default()); ui.set_cues(ModelRc::default()); ui.set_lines(ModelRc::default()); ui.set_lens(false); return }
        self.show_sub();
        if self.subs.timer.running() { return }
        let a = self.clone();
        self.subs.timer.start(TimerMode::Repeated, Duration::from_millis(40), move || a.show_sub());
    }
    fn show_sub(self: &Rc<Self>) {
        let ui = self.ui();
        let (Some(l), Some(v)) = (self.cues(), self.engine.borrow().clone()) else { return };
        if crate::stage::busy() { return }
        let t = match (self.aim.get(), v.state()) {
            (Some(t), _) => { self.subs.clock.borrow_mut().stop(); t as f64 }
            (_, State::Playing) => self.subs.clock.borrow_mut().follow(v.time(), self.set.num("speed").max(0.1)),
            _ => { self.subs.clock.borrow_mut().stop(); v.time() as f64 }
        };
        let shift = self.set.num("sdelay");
        let text = if ui.get_video_shown() && !ui.get_lib_open() { said(&l, (t - shift * 1000.0) as i64) } else { String::new() };
        if ui.get_cue() != text { ui.set_cue(text.into()) }
        if !ui.get_cue_on() || ui.get_lib_open() || (ui.get_full() && !ui.get_bars()) { return }
        let n = v.length();
        if n > 0 && self.subs.drawn.replace(n) != n {
            ui.set_cues(ModelRc::new(VecModel::from(passages(&l, n).iter().map(|(a, b)| Block { a: *a as f32 / n as f32, b: *b as f32 / n as f32 }).collect::<Vec<_>>())));
        }
        if n > 0 { ui.set_cue_slip((shift * 1000.0 / n as f64) as f32) }
        // la loupe s'ouvre quand la souris se pose sur les petits boutons, et reste tant qu'on s'en sert
        let held = if ui.get_lens_held() { self.subs.held.get().saturating_add(1) } else { 0 };
        self.subs.held.set(held);
        if held > 0 && (held > 6 || ui.get_lens()) { self.keep_lens(1200) }
        let open = self.subs.lens.get().is_some_and(|t| t > Instant::now());
        if open != ui.get_lens() { ui.set_lens(open) }
        if !open { return }
        let s = t / 1000.0;
        let base = self.subs.base.get().filter(|b| (b - s).abs() < AGAIN).unwrap_or_else(|| {
            let far = AROUND + AGAIN + crate::store::range("sdelay").1;
            let sec = |t: i64| t as f64 / 1000.0 - s;
            ui.set_lines(ModelRc::new(VecModel::from(l.iter().filter(|c| sec(c.b) > -far && sec(c.a) < far).map(|c| Line { a: sec(c.a) as f32, b: sec(c.b) as f32, text: c.text.replace('\n', " ").into() }).collect::<Vec<_>>())));
            self.subs.base.set(Some(s));
            s
        });
        ui.set_cue_here((s - base) as f32);
        ui.set_cue_shift(shift as f32);
        // la réplique qu'on cale : celle qui se dit, sinon la prochaine
        let now = (t - shift * 1000.0) as i64;
        ui.set_cue_hot(l.iter().find(|c| c.b > now).map_or(f32::MAX, |c| (c.a as f64 / 1000.0 - base) as f32));
    }
    fn keep_lens(&self, ms: u64) { let t = Instant::now() + Duration::from_millis(ms); if self.subs.lens.get().is_none_or(|o| o < t) { self.subs.lens.set(Some(t)) } }
    /// Cale les sous-titres : la loupe montre le geste ; sans elle, un message le dit.
    pub fn shift_subs(self: &Rc<Self>, to: f64) {
        let (a, b, ..) = crate::store::range("sdelay");
        self.adjust("sdelay", ((to * 10.0).round() / 10.0).clamp(a, b));
        let ui = self.ui();
        let text = self.seconds(self.set.num("sdelay"));
        ui.set_cue_told(text.as_str().into());
        self.keep_lens(2500);
        if !ui.get_lens_able() { self.say(&format!("{} {text}", self.l("Décalage des sous-titres", "Subtitle delay"))) } else if ui.get_full() { self.wake() }
        self.show_sub();
        self.refresh()
    }
    /// « −2,6 s »
    pub fn seconds(&self, v: f64) -> String {
        let s = format!("{:.1}", v.abs());
        format!("{}{} s", if v < -0.001 { "−" } else if v > 0.001 { "+" } else { "" }, if self.fr.get() { s.replace('.', ",") } else { s })
    }
    fn turn_sub(self: &Rc<Self>, dir: i32) {
        let (Some(l), d) = (self.cues(), (self.set.num("sdelay") * 1000.0) as i64) else { return };
        if let Some(t) = turn(&l, self.vlc().time() - d, dir) { self.seek(t + d) }
    }
    /// L'apparence choisie, telle que l'image la montre.
    pub fn dress_subs(&self) {
        let (ui, s) = (self.ui(), &self.set);
        ui.set_cue_color(slint::Color::from_argb_encoded(0xff000000 | s.text("subColor").parse::<u32>().unwrap_or(0xFFFFFF)));
        let font = s.text("subFont");
        ui.set_cue_font(if !font.is_empty() { font.as_str() } else if cfg!(windows) { "Arial" } else { "sans-serif" }.into());
        ui.set_cue_size(s.num("subSize") as f32 / 100.0);
        ui.set_cue_px(if s.on("subExact") { s.num("subPx") as f32 } else { 0.0 });
        ui.set_cue_line(s.num("subOutline") as f32);
        ui.set_cue_up(s.num("subOffset") as f32);
        ui.set_cue_back(s.num("subBg") as f32 / 100.0);
        ui.set_cue_bold(s.on("subBold"));
    }
    pub fn bind_subs(self: &Rc<Self>, ui: &Main) {
        self.dress_subs();
        let a = self.clone(); ui.on_cue_moved(move |v| a.shift_subs(v as f64));
        let a = self.clone(); ui.on_cue_step(move |d| a.shift_subs(a.set.num("sdelay") + d as f64 * 0.1));
        let a = self.clone(); ui.on_cue_turn(move |d| a.turn_sub(d));
        let _ = (ui.window(), ui.get_cues().row_count());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_every_kind() {
        let srt = "1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Un</i>\r\n{\\an8}deux\r\n\r\n2\r\n00:01:00,000 --> 00:01:01,000\r\n1984\r\n\r\n3\r\n01:00:00,000 --> 01:00:01,000\r\n3 < 4\r\n";
        let l = parse(srt).unwrap();
        assert_eq!(l.iter().map(|c| (c.a, c.b, c.text.as_str())).collect::<Vec<_>>(), [(1000, 2500, "Un\ndeux"), (60_000, 61_000, "1984"), (3_600_000, 3_601_000, "3 < 4")]);
        let vtt = parse("WEBVTT\n\nintro\n00:01.000 --> 00:02.000 align:start\nHello\n\nNOTE rien\n\n00:03.000 --> 00:04.000\nBye\n").unwrap();
        assert_eq!(vtt.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Hello", "Bye"]);
        let ass = parse("[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.50,0:00:02.00,D,,0,0,0,,{\\b1}Oui, non\\Nfin\n").unwrap();
        assert_eq!(ass, [Cue { a: 1500, b: 2000, text: "Oui, non\nfin".into() }]);
        assert!(parse("un texte").is_none());
        assert_eq!(decode(b"\xe9t\xe9 \x9cuf"), "été œuf");
    }
    #[test]
    fn pace_and_passages() {
        let c = |a, b| Cue { a, b, text: "x".into() };
        let l = [c(1000, 2000), c(2500, 3000), c(60_000, 61_000)];
        assert_eq!(paced(&l, 1.0, 2.0), [c(1000, 2500), c(2500, 3500), c(60_000, 62_000)]);
        assert_eq!(paced(&l, 0.5, 0.5), [c(2000, 3000), c(5000, 5500), c(120_000, 121_000)]);
        assert_eq!(passages(&l, 300_000), [(1000, 3000), (60_000, 61_000)]);
        assert!(speaks(".fr", "fr") && speaks("track 1 - [french]", "fr") && !speaks(".en", "fr") && !speaks(".fr", ""));
    }
    #[test]
    fn who_speaks_when() {
        let c = |a, b, t: &str| Cue { a, b, text: t.into() };
        let l = [c(1000, 3000, "a"), c(2000, 4000, "b"), c(9000, 9500, "c")];
        assert_eq!((said(&l, 999), said(&l, 2500), said(&l, 3000), said(&l, 4000)), ("".into(), "a\nb".into(), "b".into(), "".into()));
        assert_eq!((turn(&l, 2500, 1), turn(&l, 2500, -1), turn(&l, 9500, 1), turn(&l, 500, -1)), (Some(9000), Some(1000), None, None));
    }
}
