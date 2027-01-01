//! RLC : le lecteur et sa fenêtre. VLC dessine l'image, l'interface est posée dessus.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod art;
mod cast;
mod convert;
mod crash;
#[cfg(not(windows))]
mod film;
mod library;
mod more;
mod keys;
mod link;
mod net;
mod peek;
mod online;
mod panel;
mod pics;
mod pulse;
mod prefs;
mod presets;
#[cfg(windows)]
mod pylon;
#[cfg(not(windows))]      // l'ancienne version n'existait que pour Windows
mod pylon { pub fn there() -> bool { false } pub fn import(_: &crate::library::Library, _: &crate::store::Store) -> (usize, usize, usize, usize) { (0, 0, 0, 0) } }
mod shelf;
#[cfg_attr(not(windows), path = "stage_linux.rs")]
mod stage;
#[cfg_attr(not(windows), path = "sys_linux.rs")]
mod sys;
#[cfg_attr(not(windows), path = "tray_linux.rs")]
mod tray;
mod store;
mod subs;
mod ts;
mod update;
mod vlc;
use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Image, ModelRc, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
pub use sys::{ask, hwnd};
use vlc::{Kind, State, Vlc};
slint::include_modules!();

const VIDEO: [&str; 22] = ["mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "m4v", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp", "ogv", "vob", "asf", "divx", "f4v", "mxf", "rmvb", "rm"];
const AUDIO: [&str; 12] = ["mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "wma", "aiff", "ape", "ac3", "mka"];
const SUBS: [&str; 8] = ["srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "txt"];
fn is(p: &Path, l: &[&str]) -> bool { p.extension().is_some_and(|e| l.contains(&e.to_string_lossy().to_lowercase().as_str())) }
fn sound(p: &Path) -> bool { let s = p.to_string_lossy(); if net::url(&s) { net::ends(&s, &AUDIO) } else { is(p, &AUDIO) } }
/// Un fichier présent, ou une adresse.
fn alive(p: &Path) -> bool { net::url(&p.to_string_lossy()) || p.exists() }
fn clock(ms: i64) -> String { let s = ms / 1000; format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
/// Clé de tri « naturelle » : Épisode 2 avant Épisode 10.
fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = vec![(0, String::new())];
    for c in s.to_lowercase().chars() {
        if let Some(d) = c.to_digit(10) {
            if !out.last().unwrap().1.is_empty() { out.push((0, String::new())) }
            let l = out.last_mut().unwrap(); l.0 = l.0.saturating_mul(10).saturating_add(d as u64);
        } else { out.last_mut().unwrap().1.push(c) }
    }
    out
}
thread_local! { static HERE: RefCell<Option<Rc<App>>> = const { RefCell::new(None) }; }
/// Tout ce que l'écran montre d'une pochette : la petite, celle du halo, sa lumière et le fond.
type Sleeve = (slint::SharedPixelBuffer<slint::Rgb8Pixel>, pulse::Pixels, pulse::Pixels, u32, slint::SharedPixelBuffer<slint::Rgb8Pixel>);
fn sleeve_of(i: &image::DynamicImage) -> Sleeve {
    let small = if i.width().max(i.height()) > 720 { i.thumbnail(720, 720) } else { i.clone() }.to_rgb8();
    let (light, dark) = pulse::glow(&i.thumbnail(240, 240).to_rgba8(), 1.0);
    (slint::SharedPixelBuffer::clone_from_slice(small.as_raw(), small.width(), small.height()), pulse::sleeve(i), light, dark, pulse::backdrop(i))
}
fn dress_song(ui: &Main, (cover, sleeve, light, dark, back): Sleeve) {
    ui.set_backdrop(Image::from_rgb8(back));
    ui.set_cover(Image::from_rgb8(cover)); ui.set_sleeve(Image::from_rgba8_premultiplied(sleeve)); ui.set_glow(Image::from_rgba8_premultiplied(light));
    ui.set_pictured(true); ui.set_ground(slint::Color::from_argb_encoded(0xff000000 | dark));
}
/// Passage d'une vidéo à l'autre : la première image de la suivante couvre l'écran pendant que VLC change de fichier.
#[derive(Default)]
struct Turn { on: Cell<bool>, n: Cell<u64>, to: RefCell<Option<PathBuf>>, lift: Cell<Option<(Instant, bool)>>, wait: Timer, ready: Cell<u64>, pics: Stills }
type Stills = Arc<Mutex<HashMap<PathBuf, (i64, slint::SharedPixelBuffer<slint::Rgb8Pixel>)>>>;
/// Halo de la musique en cours : mesures du son, dessins préparés, horloge.
#[derive(Default)]
struct Halo { beats: RefCell<Vec<[f32; 2]>>, rings: RefCell<Vec<Image>>, clock: RefCell<pulse::Clock>, now: Cell<[f32; 2]>, turn: Cell<f32>, timer: Timer }

struct App {
    ui: slint::Weak<Main>, engine: RefCell<Option<Arc<Vlc>>>, loading: Cell<Option<JoinHandle<Option<Vlc>>>>, quiet: bool, window: Cell<Option<stage::Spot>>,
    file: RefCell<Option<PathBuf>>, list: RefCell<Vec<PathBuf>>, job: Arc<AtomicU64>,
    level: Cell<f32>, before: Cell<f32>, sent: Cell<i32>,
    awake: Cell<Instant>, art: Cell<bool>, over: Cell<bool>,
    // geste gauche-droite : pixels parcourus, départ, dernier mouvement ; vrai si le dernier geste était horizontal
    slid: Cell<(f32, i64, Option<Instant>)>, side: Cell<bool>, slide: Timer, aim: Cell<Option<i64>>, hops: Cell<(i64, Option<Instant>)>, moved: Cell<Instant>, pinned: Cell<bool>, mini_ratio: Cell<f32>, mini_area: Cell<f32>,
    note: Timer, save: Timer, restyle: Timer,
    fr: Cell<bool>, set: store::Store, rows: Rc<VecModel<Row>>, unfolded: RefCell<String>, eq_names: RefCell<Vec<String>>,
    lengths: Arc<Mutex<HashMap<PathBuf, i64>>>, busy: Arc<AtomicBool>, shuffled: RefCell<Option<Vec<PathBuf>>>,
    added: RefCell<Vec<(i32, String)>>, waiting: RefCell<Vec<String>>, known: RefCell<Vec<i32>>, slaves: RefCell<Vec<PathBuf>>,
    sleep: Cell<Option<Instant>>, sleep_pick: Cell<u64>, sleep_end: Cell<bool>, fresh: Cell<bool>, again: Cell<Option<(i32, i32, bool)>>, beat: Cell<u32>, small: Cell<Option<stage::Spot>>,
    peek: peek::Peek, catching: RefCell<String>, news: update::News, online: online::Online,
    more: more::More, shelf: shelf::Shelf, about: RefCell<String>, page: RefCell<(String, String)>, test: bool, saved: Cell<Instant>, resume: Cell<i64>, offered: Cell<Instant>, hold: Cell<bool>,
    halo: Halo, turn: Turn, subs: subs::Subs, cast: cast::Cast,
}
impl App {
    fn ui(&self) -> Main { self.ui.unwrap() }
    /// VLC se charge pendant que la fenêtre s'ouvre ; on ne l'attend que si on en a besoin.
    fn vlc(&self) -> Arc<Vlc> {
        if let Some(v) = &*self.engine.borrow() { return v.clone() }
        let Some(v) = self.loading.take().map_or_else(|| Vlc::new(self.quiet, &App::engine_options(&self.set)), |t| t.join().ok().flatten()) else {
            sys::no_engine();
            std::process::exit(1)
        };
        v.hwnd(stage::video());
        if self.eq_names.borrow().is_empty() { *self.eq_names.borrow_mut() = v.eq_names() }
        let v = Arc::new(v);
        *self.engine.borrow_mut() = Some(v.clone());
        v
    }
    /// Vrai quand VLC peut servir sans faire attendre la fenêtre.
    fn engine_ready(self: &Rc<Self>) -> bool {
        if self.engine.borrow().is_some() { return true }
        let Some(t) = self.loading.take() else { return false };
        let ok = t.is_finished();
        self.loading.set(Some(t));
        if ok { self.vlc(); }
        ok
    }
    /// Retient la position du fichier en cours.
    fn record(&self, ended: bool) {
        let Some(f) = self.file.borrow().as_ref().map(|f| f.to_string_lossy().into_owned()) else { return };
        if self.fresh.get() || self.engine.borrow().is_none() || (self.over.get() && !ended) { return }
        let (t, n) = (self.vlc().time(), self.vlc().length());
        self.saved.set(Instant::now());
        if n > 0 && (t > 0 || ended) { self.shelf.lib.played(&f, t, n, ended, self.set.on("history"), self.set.on("remember")) }
    }
    fn close_file(self: &Rc<Self>) {
        self.record(false);
        self.turned();
        self.cover_with(false);
        self.vlc().stop();
        *self.file.borrow_mut() = None;
        self.drop_subs();
        stage::show(false);
        self.job.fetch_add(1, SeqCst);
        let ui = self.ui();
        ui.set_has_media(false); ui.set_playing(false); ui.set_video_shown(false); ui.set_failed(false); ui.set_audio(false); ui.set_name("".into()); ui.set_folder("".into()); ui.set_position(0.0); ui.set_now(clock(0).into()); ui.set_total(clock(0).into()); ui.set_levels(ModelRc::default()); ui.set_resume("".into()); ui.set_marks(ModelRc::default());
        self.ends();
        self.library(true)
    }
    /// Reprend là où on s'était arrêté, ou referme la question.
    fn resumed(self: &Rc<Self>, yes: bool) { self.ui().set_resume("".into()); if yes { self.seek(self.resume.get()) } }
    /// Relance VLC au même endroit : il ne lit certains réglages qu'à son démarrage.
    fn restart(self: &Rc<Self>) {
        let Some(old) = self.engine.borrow().clone() else { return };
        let (file, at, paused) = (self.file.borrow().clone(), old.time(), old.state() == State::Paused);
        let now = |k| old.tracks(k).iter().find(|t| t.2).map_or(-1, |t| t.0);
        let tracks = (now(Kind::Audio), now(Kind::Subs), paused);
        old.stop();
        *self.engine.borrow_mut() = None;
        let v = self.vlc();
        if let Some(p) = file {
            if self.over.get() { return }
            self.fresh.set(true);
            self.sent.set(-1);
            self.again.set(Some(tracks));
            v.open(&p.to_string_lossy(), at);
            for f in self.slaves.borrow().iter() { v.add_subs(&f.to_string_lossy()); }
        }
    }
    /// Ouvre un fichier : la liste devient celle de son dossier.
    fn open(self: &Rc<Self>, p: &Path) {
        self.subs.fresh.set(true);
        if net::url(&p.to_string_lossy()) { *self.list.borrow_mut() = vec![p.into()]; *self.shuffled.borrow_mut() = None; return self.load(p, 0) }
        let p = std::path::absolute(p).unwrap_or(p.to_path_buf());
        let mut l: Vec<PathBuf> = p.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path()).filter(|q| *q == p || is(q, &VIDEO) || is(q, &AUDIO)).collect();
        l.sort_by_cached_key(|q| natural(&q.file_name().unwrap_or_default().to_string_lossy()));
        *self.list.borrow_mut() = l;
        *self.shuffled.borrow_mut() = None;
        self.load(&p, 0);
    }
    /// Boutons précédent et suivant : actifs s'il y a où aller.
    fn ends(&self) {
        let (l, ui) = (self.list.borrow(), self.ui());
        let i = self.file.borrow().as_ref().and_then(|f| l.iter().position(|q| q == f));
        let turn = self.set.on("repeat") && l.len() > 1;
        ui.set_has_prev(i.is_some_and(|i| i > 0) || turn);
        ui.set_has_next(i.map_or(!l.is_empty(), |i| i + 1 < l.len()) || turn);
    }
    /// Lit un fichier sans changer la liste.
    fn load(self: &Rc<Self>, p: &Path, mut from: i64) {
        self.record(false);
        let smooth = self.turned();
        self.turn.lift.set(smooth.then(|| (Instant::now(), false)));
        self.cover_with(smooth);
        self.aim.set(None);
        self.ui().set_cast_left("".into());
        let (ui, p) = (self.ui(), p.to_path_buf());
        let (pos, dur) = self.shelf.lib.read().media.get(&*p.to_string_lossy()).map_or((0, 0), |m| (m.pos, m.dur));
        ui.set_resume("".into());
        if from == 0 && pos > 5000 && self.set.on("remember") && (dur == 0 || pos < dur * 97 / 100) {
            match self.set.text("resumeMode").as_str() { "always" => from = pos, "never" => {} _ => { self.resume.set(pos); self.offered.set(Instant::now()); ui.set_resume(clock(pos).into()) } }
        }
        self.set.set("speed", self.set.num("defSpeed"));
        self.hold.set(!self.set.on("autoplay"));
        let name = self.label(&p);
        let audio = sound(&p);
        let web = net::url(&p.to_string_lossy());
        self.blank();
        let (svg, ground) = art::cover(&name, audio);
        ui.set_cover(Image::load_from_svg_data(svg.as_bytes()).unwrap_or_default());
        ui.set_ground(slint::Color::from_argb_encoded(0xff000000 | ground));
        {
            let lib = self.shelf.lib.read();
            let m = lib.media.get(&*p.to_string_lossy()).filter(|m| !m.title.is_empty());
            ui.set_song(m.map(|m| m.title.clone()).unwrap_or_else(|| if web { name.clone() } else { p.file_stem().unwrap_or_default().to_string_lossy().into_owned() }).into());
            ui.set_artist(m.map(|m| m.artist.clone()).unwrap_or_default().into());
        }
        ui.set_name(name.into());
        ui.set_folder(if web { net::host(&p.to_string_lossy()) } else { p.parent().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy().into_owned() }.into());
        ui.set_total(clock(0).into());
        ui.set_audio(audio);
        ui.set_levels(ModelRc::default());
        self.halo.beats.borrow_mut().clear(); self.halo.rings.borrow_mut().clear(); self.halo.clock.borrow_mut().stop();
        ui.set_ring(Image::default()); ui.set_glow(Image::default()); ui.set_pictured(false); ui.set_backdrop(Image::default());
        // la pochette déjà connue de la bibliothèque est là tout de suite ; VLC donnera la grande ensuite
        if audio {
            let known = self.shelf.lib.read().media.get(&*p.to_string_lossy()).map(|m| m.thumb.clone()).filter(|t| !t.is_empty());
            if let Some(i) = known.and_then(|t| vlc::picture(&t)) { dress_song(&ui, sleeve_of(&i)) }
        }
        ui.set_peek_pic(Image::default());
        ui.set_has_media(true);
        ui.set_position(0.0);
        self.art.set(false);
        self.over.set(false);
        self.sent.set(-1);
        // ce qui ne vaut que pour un fichier repart de zéro
        self.set.clear(&["adelay", "aspect", "crop", "zoom"]);
        self.preset_for(&p, self.subs.fresh.replace(false));      // dans une même file, le calage suit d'une vidéo à l'autre
        for id in ["aspect", "crop", "zoom"] { self.apply(id) }
        self.added.borrow_mut().clear(); self.waiting.borrow_mut().clear(); self.slaves.borrow_mut().clear();
        self.fresh.set(true);
        self.again.set(None);
        *self.file.borrow_mut() = Some(p.clone());
        let id = self.job.fetch_add(1, SeqCst) + 1;
        self.cast_new(&p, id, dur, from, self.set.on("autoplay"));
        let ok = alive(&p) && self.vlc().open(&p.to_string_lossy(), from);
        ui.set_failed(!ok);
        self.find_subs(&p);
        self.ends();
        self.show_marks();
        self.refresh();
        if ok && !audio && self.set.on("startFull") && !ui.get_full() && !ui.get_mini() && !ui.get_lib_open() { self.fullscreen() }
        if audio && ok {
            let (job, weak, name) = (self.job.clone(), self.ui.clone(), self.label(&p));
            std::thread::spawn(move || {
                let rings = pulse::rings(&name);
                let Some(light) = rings.first().and_then(|b| image::RgbaImage::from_raw(b.width(), b.height(), b.as_bytes().to_vec())).map(|i| pulse::glow(&i, 2.2).0) else { return };
                let _ = weak.upgrade_in_event_loop(move |ui| if job.load(SeqCst) == id { HERE.with(|h| if let Some(a) = &*h.borrow() {
                    let l: Vec<Image> = rings.into_iter().map(Image::from_rgba8_premultiplied).collect();
                    ui.set_ring(l[0].clone());
                    *a.halo.rings.borrow_mut() = l;
                    if !ui.get_pictured() { ui.set_glow(Image::from_rgba8_premultiplied(light)) }
                }) });
            });
        }
        if audio && ok && !web {
            let (vlc, job, weak) = (self.vlc().clone(), self.job.clone(), self.ui.clone());
            let calm = self.casting();
            std::thread::spawn(move || if let Some(v) = { if calm { std::thread::sleep(Duration::from_millis(600)) } vlc.waveform(&p.to_string_lossy(), 512, || job.load(SeqCst) != id) } {      // d'abord la lecture là-bas, la mesure ensuite
                let _ = weak.upgrade_in_event_loop(move |ui| if job.load(SeqCst) == id { ui.set_levels(ModelRc::new(VecModel::from(v.0))); HERE.with(|h| if let Some(a) = &*h.borrow() { *a.halo.beats.borrow_mut() = v.1 }) });
            });
        }
        self.wake();
        self.fill(true);
    }
    /// Aperçu au survol de la barre (`v` négatif : la souris en est partie).
    fn peek_at(&self, v: f32) {
        let ui = self.ui();
        if v < 0.0 { self.peek.forget(); return ui.set_peek_pic(Image::default()) }
        let n = self.vlc().length();
        let at = (v as f64 * n as f64) as i64;
        ui.set_peek(clock(at).into());
        if n <= 0 || ui.get_audio() { return }
        if let Some(p) = self.file.borrow().as_ref().filter(|p| !net::url(&p.to_string_lossy())) { self.peek.ask((self.vlc(), p.clone(), peek::step(at, n), self.job.load(SeqCst)), &self.job, &self.ui) }
    }
    /// Nom affiché d'un fichier ou d'une adresse.
    fn label(&self, p: &Path) -> String { let s = p.to_string_lossy(); if net::url(&s) { self.shelf.lib.read().titles.get(&*s).cloned().unwrap_or_else(|| net::name(&s)) } else { p.file_name().unwrap_or_default().to_string_lossy().into_owned() } }
    fn marks(&self) -> Vec<i64> { self.file.borrow().as_ref().map_or(vec![], |f| self.set.marks(&f.to_string_lossy())) }
    fn put_marks(self: &Rc<Self>, l: Vec<i64>) { if let Some(f) = &*self.file.borrow() { self.set.set_marks(&f.to_string_lossy(), l) } self.set.save(); self.show_marks(); self.refresh() }
    fn show_marks(&self) { let n = self.vlc().length(); self.ui().set_marks(if n > 0 { self.marks().iter().map(|t| *t as f32 / n as f32).collect::<Vec<_>>().as_slice().into() } else { ModelRc::default() }) }
    fn add_mark(self: &Rc<Self>) { if self.file.borrow().is_none() { return } let (t, mut l) = (self.vlc().time(), self.marks()); l.push(t); self.put_marks(l); self.say(&format!("{} {}", self.l("Signet", "Bookmark"), clock(t))) }
    fn drop_mark(self: &Rc<Self>, i: usize) { let mut l = self.marks(); if l.is_empty() { return } l.remove(i.min(l.len() - 1)); self.put_marks(l) }
    fn shuffle(self: &Rc<Self>) {
        if let Some(l) = self.shuffled.take() { *self.list.borrow_mut() = l } else {
            let mut l = self.list.borrow().clone();
            *self.shuffled.borrow_mut() = Some(l.clone());
            let mut z = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
            for i in (1..l.len()).rev() { z ^= z << 13; z ^= z >> 7; z ^= z << 17; l.swap(i, (z % (i as u64 + 1)) as usize) }
            if let Some(i) = self.file.borrow().as_ref().and_then(|f| l.iter().position(|q| q == f)) { l.swap(0, i) }      // le fichier en cours passe devant
            *self.list.borrow_mut() = l;
        }
        self.ends()
    }
    fn add_subs(self: &Rc<Self>) { if self.file.borrow().is_some() { for p in ask(&self.ui(), Ask::Subs) { self.add_sub(&p) } } }
    fn add_sub(self: &Rc<Self>, p: &Path) {
        let Some(id) = self.take_sub(p) else { return self.hand_sub(p, true) };
        self.pick_sub(id);
        self.say(&format!("{} {}", self.l("Sous-titres :", "Subtitles:"), p.file_name().unwrap_or_default().to_string_lossy()));
        self.refresh()
    }
    /// Sous-titres que RLC ne lit pas : VLC s'en charge.
    fn hand_sub(self: &Rc<Self>, p: &Path, tell: bool) {
        let v = self.vlc();
        if tell { self.pick_sub(-1) }
        *self.known.borrow_mut() = v.tracks(Kind::Subs).iter().map(|t| t.0).collect();
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if v.add_subs(&p.to_string_lossy()) { self.slaves.borrow_mut().push(p.into()); if tell { self.say(&format!("{} {name}", self.l("Sous-titres :", "Subtitles:"))) } self.waiting.borrow_mut().push(name) }
    }
    /// Signe de lecture (1) ou de pause (2) dans l'image.
    fn sign(&self, n: i32) {
        let ui = self.ui();
        if ui.get_lib_open() { return }
        ui.set_note("".into());
        ui.set_sign(n);
        ui.set_noted(true);
        let w = self.ui.clone();
        self.note.start(TimerMode::SingleShot, Duration::from_millis(900), move || { w.unwrap().set_noted(false) });
    }
    /// Message sur l'image, à la place de celui du volume.
    fn say(&self, t: &str) {
        let ui = self.ui();
        if ui.get_lib_open() { return self.toast(t) }
        ui.set_note(t.into());
        ui.set_noted(true);
        let w = self.ui.clone();
        self.note.start(TimerMode::SingleShot, Duration::from_millis(1600), move || { w.unwrap().set_noted(false) });
    }
    /// Enregistre les réglages, une seconde après le dernier changement.
    fn keep(self: &Rc<Self>) { let a = self.clone(); self.save.start(TimerMode::SingleShot, Duration::from_secs(1), move || a.set.save()) }
    fn cycle(self: &Rc<Self>, k: Kind) {
        if k == Kind::Subs && self.own_subs() | self.sub_tracks().iter().any(|t| t.3) {
            let l = self.sub_tracks();
            let t = &l[l.iter().position(|t| t.2).map_or(0, |i| (i + 1) % l.len())];
            self.pick_sub(t.0);
            self.say(&format!("{} {}", self.l("Sous-titres :", "Subtitles:"), if t.0 < 0 { self.l("aucune", "none").to_string() } else { t.1.replace("Track ", self.l("Piste ", "Track ")) }));
            return self.refresh()
        }
        let l = self.vlc().tracks(k);
        if l.is_empty() { return self.say(if k == Kind::Subs { self.l("Aucun sous-titre", "No subtitles") } else { self.l("Aucune piste audio", "No audio track") }) }
        let i = l.iter().position(|t| t.2).map_or(0, |i| (i + 1) % l.len());
        self.vlc().pick(k, l[i].0);
        let name = if l[i].0 < 0 { self.l("aucune", "none").to_string() } else { self.added.borrow().iter().find(|a| k == Kind::Subs && a.0 == l[i].0).map_or(l[i].1.replace("Track ", self.l("Piste ", "Track ")), |a| a.1.clone()) };
        self.say(&format!("{} {name}", if k == Kind::Subs { self.l("Sous-titres :", "Subtitles:") } else { self.l("Audio :", "Audio:") }));
        self.refresh()
    }
    fn nudge(self: &Rc<Self>, id: &str, d: f64) {
        let v = ((self.set.num(id) + d) * 1000.0).round() / 1000.0;
        self.adjust(id, v);
        self.say(&format!("{} {v:+.2} s", if id == "adelay" { self.l("Décalage du son", "Audio delay") } else { self.l("Décalage des sous-titres", "Subtitle delay") }));
        self.refresh()
    }
    fn speed(self: &Rc<Self>, d: i32) {
        let now = self.set.num("speed");
        let i = (0..8).min_by(|a, b| (panel::SPEEDS[*a] - now).abs().total_cmp(&(panel::SPEEDS[*b] - now).abs())).unwrap_or(3);
        let v = if d == 0 { 1.0 } else { panel::SPEEDS[(i as i32 + d).clamp(0, 7) as usize] };
        self.adjust("speed", v);
        self.say(&format!("{} {v}x", self.l("Vitesse", "Speed")));
        self.refresh()
    }
    fn turn(self: &Rc<Self>, id: &str, all: &[&str]) {
        let now = self.set.text(id);
        let v = all[(all.iter().position(|x| *x == now).unwrap_or(0) + 1) % all.len()];
        self.set.set(id, v);
        self.apply(id);
        self.say(&format!("{} {}", if id == "crop" { self.l("Rogner :", "Crop:") } else { self.l("Format :", "Aspect ratio:") }, panel::ratio_name(v, self.l("par défaut", "default"))));
        self.refresh()
    }
    fn frame(self: &Rc<Self>, on: bool) {
        let v = self.vlc();
        if v.state() == State::Playing { v.pause(true) }
        if on { v.next_frame() } else { v.seek((v.time() - 40).max(0)) }
        self.say(if on { self.l("Image suivante", "Next frame") } else { self.l("Image précédente", "Previous frame") })
    }
    fn halt(self: &Rc<Self>) { self.record(false); self.over.set(true); self.vlc().stop(); let ui = self.ui(); ui.set_position(0.0); ui.set_now(clock(0).into()); self.wake() }
    /// Petite fenêtre toujours devant, dans le coin de l'écran ; le même bouton la remet comme avant.
    fn mini(self: &Rc<Self>) {
        let ui = self.ui();
        let w = ui.window();
        let on = !ui.get_mini();
        if on && ui.get_full() { self.fullscreen() }
        if on && ui.get_lib_open() { self.library(false) }
        ui.set_panel_open(false);
        if on {
            self.small.set(Some(stage::spot()));
            ui.set_mini(true);
            self.on_top();
            ui.set_bars(false);
            let (k, area) = (w.scale_factor(), stage::desk());
            self.fit(Some((area.2 - (20.0 * k) as i32, area.3 - (20.0 * k) as i32)));
            stage::drag(true);
            tray::on(&ui);
        } else if let Some(s) = self.small.take() {
            ui.set_mini(false);
            tray::off(&ui);
            stage::ratio(0.0); stage::flat(0, [[0; 4]; 3]); stage::drag(false);
            ui.set_bars(true);
            self.on_top();
            stage::glide(s, false);
        }
        self.grips()
    }
    /// Donne à la petite fenêtre la forme de l'image : pas de bandes noires. Le coin du bas à droite ne bouge pas, ou va en `to`.
    fn fit(&self, to: Option<(i32, i32)>) {
        let ui = self.ui();
        let w = ui.window();
        if ui.get_audio() {      // une musique : une barre basse, sans image à respecter
            if to.is_none() && self.mini_ratio.get() < 0.0 { return }
            let (k, area, p, s) = (w.scale_factor(), stage::desk(), w.position(), w.size());
            if to.is_none() && self.mini_ratio.get() > 0.0 { self.mini_area.set(s.width as f32 * s.height as f32) }
            self.mini_ratio.set(-1.0);
            let (right, low) = to.unwrap_or((p.x + s.width as i32, p.y + s.height as i32));
            let px = |n: f32| (n * k * ui.global::<T>().get_u()).round() as i32;
            stage::ratio(4.0);
            stage::flat(px(112.0), [[px(122.0), px(262.0), px(36.0), px(70.0)], [-px(80.0), -px(2.0), px(2.0), px(36.0)], [px(126.0), -px(12.0), px(72.0), px(104.0)]]);
            let (x, y) = ((right - px(460.0)).max(area.0), (low - px(112.0)).max(area.1));
            return stage::glide(stage::Spot { at: [x, y, x + px(460.0), y + px(112.0)], big: false }, true)
        }
        let was_flat = self.mini_ratio.get() < 0.0;
        let r = if ui.get_pic_ratio() <= 0.0 { 16.0 / 9.0 } else { ui.get_pic_ratio().clamp(0.3, 4.0) };
        if to.is_none() && (r - self.mini_ratio.get()).abs() < 0.005 { return }
        self.mini_ratio.set(r);
        let (k, area, p, mut s) = (w.scale_factor(), stage::desk(), w.position(), w.size());
        if to.is_some() { s = slint::PhysicalSize::new((480.0 * k) as u32, (270.0 * k) as u32) }      // à l'ouverture : la taille de départ
        let room = if was_flat && to.is_none() && self.mini_area.get() > 0.0 { self.mini_area.get() } else if was_flat && to.is_none() { 480.0 * 270.0 * k * k } else { s.width as f32 * s.height as f32 };
        stage::flat(0, [[0; 4]; 3]);
        let (right, low) = to.unwrap_or((p.x + s.width as i32, p.y + s.height as i32));
        // même surface qu'avant, sans devenir trop étroite pour les boutons ni plus haute que l'écran
        let wide = (room * r).sqrt().max(300.0 * k).min((area.3 - area.1) as f32 * 0.75 * r);
        let s = slint::PhysicalSize::new(wide.round() as u32, (wide / r).round() as u32);
        stage::ratio(r);
        let (x, y) = ((right - s.width as i32).max(area.0), (low - s.height as i32).max(area.1));
        stage::glide(stage::Spot { at: [x, y, x + s.width as i32, y + s.height as i32], big: false }, true);
        self.grips()
    }
    /// Tailles des barres, pour la fenêtre vidéo et pour déplacer la nôtre.
    fn grips(&self) {
        let ui = self.ui();
        let k = ui.global::<T>().get_u() * ui.window().scale_factor();
        let px = |n: f32| (n * k).round() as i32;
        if ui.get_mini() { let tight = (ui.window().size().width as f32) < 420.0 * k; stage::sizes(px(41.0), px(if tight { 92.0 } else { 54.0 }), 0, px(44.0)) } else { stage::sizes(px(41.0), px(54.0), px(290.0), px(188.0)) }
    }
    fn go(self: &Rc<Self>, d: isize) {
        let l = self.list.borrow().clone();
        let here = self.turn.to.borrow().clone().or_else(|| self.file.borrow().clone());
        let i = here.and_then(|f| l.iter().position(|q| *q == f));
        let n = l.len() as isize;
        if n == 0 { return }
        let to = i.map_or(0, |i| i as isize + d);
        let to = if self.set.on("repeat") { to.rem_euclid(n) } else { to };
        if (0..n).contains(&to) { self.turn_to(&l[to as usize]) }
    }
    /// La vidéo s'en va : l'interface couvre d'abord sa place, sinon on voit le bureau à travers.
    fn blank(&self) {
        self.ui().set_video_shown(false);
        stage::pump(6);
        let ui = self.ui.clone();
        Timer::single_shot(Duration::from_millis(70), move || if ui.upgrade().is_some_and(|u| !u.get_video_shown()) { stage::show(false) });
    }
    /// L'image préparée arrive ou s'en va en fondu.
    fn cover_with(&self, on: bool) { if self.ui().get_still_on() != on { self.ui().set_still_on(on) } stage::pump(24) }
    /// Le passage en cours est fini, ou abandonné. Vrai s'il y en avait un.
    fn turned(&self) -> bool { self.turn.n.set(self.turn.n.get() + 1); *self.turn.to.borrow_mut() = None; self.turn.on.replace(false) }
    /// Où cette vidéo commencera : le début, sauf si on reprend toujours où l'on s'était arrêté.
    fn first_at(&self, p: &Path) -> i64 {
        let (pos, dur) = self.shelf.lib.read().media.get(&*p.to_string_lossy()).map_or((0, 0), |m| (m.pos, m.dur));
        if pos > 5000 && self.set.on("remember") && (dur == 0 || pos < dur * 97 / 100) && self.set.text("resumeMode") == "always" { pos } else { 0 }
    }
    /// D'une vidéo à une autre, sans trou : la nouvelle image arrive en fondu, VLC change de fichier derrière, puis elle s'efface.
    fn turn_to(self: &Rc<Self>, p: &Path) {
        let ui = self.ui();
        let film = |q: &Path| !sound(q) && !net::url(&q.to_string_lossy());
        let smooth = cfg!(windows) && film(p) && alive(p) && self.file.borrow().as_ref().is_some_and(|f| film(f)) && (ui.get_video_shown() || self.turn.on.get()) && !ui.get_lib_open() && !self.casting();
        if !smooth { return self.load(p, 0) }
        if !self.turn.on.replace(true) { self.record(false); self.vlc().pause(true) }
        let k = self.turn.n.get() + 1;
        self.turn.n.set(k);
        *self.turn.to.borrow_mut() = Some(p.into());
        let at = self.first_at(p);
        ui.set_still(self.turn.pics.lock().unwrap().get(p).filter(|x| x.0 == at).map_or(Image::default(), |x| Image::from_rgb8(x.1.clone())));
        self.cover_with(true);
        ui.set_resume("".into()); ui.set_name(self.label(p).into()); ui.set_position(0.0); ui.set_now(clock(0).into());
        self.wake();
        let (a, p) = (self.clone(), p.to_path_buf());
        self.turn.wait.start(TimerMode::SingleShot, Duration::from_millis(190), move || {
            let (vlc, weak, p) = (a.vlc(), a.ui.clone(), p.clone());
            // arrêter VLC peut prendre une seconde : jamais sur le fil de l'interface
            std::thread::spawn(move || { vlc.stop(); let _ = weak.upgrade_in_event_loop(move |_| HERE.with(|h| if let Some(a) = &*h.borrow() { if a.turn.on.get() && a.turn.n.get() == k { a.load(&p, 0) } })); });
        });
    }
    /// Prépare la première image des deux vidéos d'avant et des deux d'après.
    fn ready_near(&self) {
        let id = self.job.load(SeqCst);
        if self.turn.ready.replace(id) == id || !cfg!(windows) || self.casting() { return }
        let l = self.list.borrow();
        let Some(i) = self.file.borrow().as_ref().and_then(|f| l.iter().position(|q| q == f)) else { return };
        let n = l.len() as isize;
        let mut want: Vec<(PathBuf, i64)> = vec![];
        for d in [1, -1, 2, -2, 0] {
            let to = i as isize + d;
            let to = if self.set.on("repeat") { to.rem_euclid(n) } else { to };
            if let Some(p) = usize::try_from(to).ok().and_then(|t| l.get(t)) { if !sound(p) && !net::url(&p.to_string_lossy()) && !want.iter().any(|w| w.0 == *p) { want.push((p.clone(), self.first_at(p))) } }
        }
        let (vlc, job, pics) = (self.vlc(), self.job.clone(), self.turn.pics.clone());
        std::thread::spawn(move || {
            pics.lock().unwrap().retain(|p, x| want.iter().any(|w| w.0 == *p && w.1 == x.0));
            for (p, at) in want {
                if job.load(SeqCst) != id { return }
                if pics.lock().unwrap().contains_key(&p) { continue }
                if let Some(i) = vlc.still(&p.to_string_lossy(), at) { pics.lock().unwrap().insert(p, (at, slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height()))); }
            }
        });
    }
    fn play(self: &Rc<Self>) {
        if self.file.borrow().is_none() { return self.pick() }
        self.ui().set_cast_left("".into());
        if self.cast_play() { return }
        match self.vlc().state() { State::Playing => { self.vlc().pause(true); self.sign(2) } State::Paused => { self.vlc().pause(false); self.sign(1) } State::Ended | State::Idle => { self.sign(1); self.over.set(false); self.vlc().stop(); self.vlc().play() } _ => {} }
        self.tick();
    }
    fn seek(&self, ms: i64) {
        let n = self.vlc().length();
        if n <= 0 { return }
        if self.over.replace(false) { self.vlc().stop(); self.vlc().play() }
        let ms = ms.clamp(0, (n - 300).max(0));
        self.vlc().seek(ms);
        let ui = self.ui();
        ui.set_position(ms as f32 / n as f32);
        ui.set_now(clock(ms).into());
        self.wake();
    }
    fn hop(&self, s: i64) { let a = s.abs(); self.say(&format!("{} {}", if s < 0 { "−" } else { "+" }, if a < 60 { format!("{a} s") } else if a % 60 == 0 { format!("{} min", a / 60) } else { format!("{} min {} s", a / 60, a % 60) })) }
    /// Saute de quelques secondes et dit de combien, en ajoutant les sauts qui se suivent.
    fn skip(&self, s: i64) {
        if self.file.borrow().is_none() || self.vlc().length() <= 0 { return }
        let (was, when) = self.hops.get();
        let all = if when.is_some_and(|w| w.elapsed() < Duration::from_millis(1200)) && (was < 0) == (s < 0) { was + s } else { s };
        self.hops.set((all, Some(Instant::now())));
        self.seek(self.vlc().time() + s * 1000);
        self.hop(all)
    }
    /// Molette et pavé tactile sur l'image. Un geste garde sa direction : un doigt qui dévie ne touche pas à l'autre réglage.
    fn wheel(self: &Rc<Self>, x: f32, y: f32) {
        let side = x.abs() > y.abs();
        let recent = self.slid.get().2.is_some_and(|w| w.elapsed() < Duration::from_millis(250));
        if recent && side != self.side.get() { return }
        let n = if side { x } else { y };
        if n == 0.0 { return }
        let n = if self.set.on("wheelReverse") { -n } else { n };
        let what = self.set.text(if side { "hwheelAction" } else { "wheelAction" });
        self.side.set(side);
        match (what.as_str(), side) {
            ("none", _) => {}
            ("seek", _) | ("", true) => self.glide(n),
            _ => { let (p, b, _) = self.slid.get(); self.slid.set((p, b, side.then(Instant::now))); self.step(if n > 0.0 { 1 } else { -1 }) }
        }
    }
    /// Molette sur la barre de lecture : cinq secondes par cran, quel que soit le réglage de la molette sur l'image.
    fn roll(self: &Rc<Self>, px: f32) { self.side.set(true); self.glide(if self.set.on("wheelReverse") { -px } else { px } / 2.0) }
    /// Avance ou recule au fil du geste : un cran de molette vaut dix secondes, un petit mouvement du doigt une seconde.
    fn glide(self: &Rc<Self>, px: f32) {
        let n = self.vlc().length();
        if self.file.borrow().is_none() || n <= 0 { return }
        let (mut all, mut from, last) = self.slid.get();
        if !last.is_some_and(|w| w.elapsed() < Duration::from_millis(700)) { all = 0.0; from = self.vlc().time() }
        let to = (from + ((all + px) / 6.0).round() as i64 * 1000).clamp(0, (n - 300).max(0));
        all = (all + px).clamp(-(from as f32) / 1000.0 * 6.0, (n - from) as f32 / 1000.0 * 6.0);
        self.slid.set((all, from, Some(Instant::now())));
        let ui = self.ui();
        ui.set_position(to as f32 / n as f32);
        ui.set_now(clock(to).into());
        self.hop(((to - from) as f64 / 1000.0).round() as i64);
        // VLC ne suit pas cent sauts par seconde : un seul à la fois, vers le dernier endroit voulu
        self.aim.set(Some(to));
        if !self.slide.running() { let a = self.clone(); self.slide.start(TimerMode::SingleShot, Duration::from_millis(150), move || if let Some(t) = a.aim.get() { a.seek(t) }) }
    }
    /// Où est l'image dans la scène : sa forme, et sa largeur si un zoom l'impose.
    fn shape(&self) {
        let ui = self.ui();
        let Some((w, h)) = self.vlc().size() else { return ui.set_pic_ratio(0.0) };
        let set = |id: &str| { let t = self.set.text(id); let (a, b) = t.split_once(':')?; Some(a.parse::<f32>().ok()? / b.parse::<f32>().ok()?) };
        let zoom = self.set.text("zoom").parse::<f32>().unwrap_or(0.0);
        ui.set_pic_ratio(set("crop").or_else(|| set("aspect")).unwrap_or(w / h));
        ui.set_cropped(set("crop").is_some());
        ui.set_pic_wide(w * zoom / ui.window().scale_factor());
        stage::shape(if zoom > 0.0 { 0.0 } else { ui.get_pic_ratio() });
        if ui.get_mini() { self.fit(None) }
    }
    /// La souris a bougé, à `edge` unités du bord haut ou bas. En plein écran, les barres ne viennent que près des bords.
    fn moved(&self, edge: f32) {
        self.moved.set(Instant::now());
        let ui = self.ui();
        ui.set_mouse_seen(true);
        if !ui.get_full() || edge < 80.0 { return self.wake() }
        if ui.get_bars() && !self.pinned.get() && !ui.get_panel_open() && !ui.get_menu_open() && self.awake.get().elapsed() > Duration::from_millis(400) { ui.set_bars(false) }
    }
    fn click(self: &Rc<Self>, what: &str) { match what { "play" => if self.file.borrow().is_some() { self.play() }, "full" => self.fullscreen(), "mute" => self.mute(), _ => {} } }
    fn pick_folder(self: &Rc<Self>) {
        let Some(d) = ask(&self.ui(), Ask::Folder).pop() else { return };
        let mut l: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|q| is(q, &VIDEO) || is(q, &AUDIO)).collect();
        l.sort_by_cached_key(|q| natural(&q.file_name().unwrap_or_default().to_string_lossy()));
        match l.first() { Some(p) => self.open(p), None => self.say(self.l("Rien à lire dans ce dossier", "Nothing to play in this folder")) }
    }
    fn paste(self: &Rc<Self>) {
        let t = sys::clipboard();
        let t = t.trim().trim_matches('"');
        let p = Path::new(t);
        if p.is_absolute() && p.is_file() { self.open(p) } else if let Some(u) = Some(t).filter(|t| t.contains("://")).and_then(net::typed) { self.open(Path::new(&u)) } else { self.say(self.l("Copie d'abord une adresse ou un fichier", "Copy a link or a file first")) }
    }
    fn set_level(self: &Rc<Self>, v: f32) {
        let away = self.casting();
        if away { self.cast_loud(None, v) } else { self.level.set((v.clamp(0.0, self.top()) * 100.0).round() / 100.0) }
        let ui = self.ui();
        if !away { ui.set_level(self.level.get()) }
        ui.set_note("".into());
        ui.set_sign(0);
        ui.set_noted(!ui.get_lib_open());
        let w = self.ui.clone();
        self.note.start(TimerMode::SingleShot, Duration::from_millis(1400), move || { w.unwrap().set_noted(false) });
        if away { return }
        self.apply_level();
        let v = self.level.get();
        if v > 0.0 { self.set.set("volume", v as f64); self.keep() }
    }
    fn apply_level(&self) { let v = (self.level.get() * 100.0).round() as i32; self.vlc().volume(if self.casting() { 0 } else { v }); self.sent.set(v) }
    /// Un cran de volume. La molette monte d'un trait jusqu'au maximum, en passant pile par 100 %.
    fn step(self: &Rc<Self>, d: i32) {
        let was = self.cast_volume().unwrap_or(self.level.get());
        let v = was + d as f32 * self.set.num("volumeStep") as f32 / 100.0;
        self.set_level(if (was < 0.999 && v > 1.0) || (was > 1.001 && v < 1.0) { 1.0 } else { v })
    }
    fn mute(self: &Rc<Self>) { let v = self.cast_volume().unwrap_or(self.level.get()); if v > 0.0 { self.before.set(v); self.set_level(0.0) } else { self.set_level(self.before.get()) } }
    fn fullscreen(self: &Rc<Self>) {
        let ui = self.ui();
        if ui.get_mini() { self.mini() }
        let on = !ui.get_full();
        ui.set_full(on);
        self.pinned.set(false);
        stage::full(on);
        if on { self.window.set(Some(stage::spot())); stage::glide(stage::screen(), true) } else if let Some(s) = self.window.take() { stage::glide(s, false) }
        self.wake();
    }
    fn wake(&self) { self.awake.set(Instant::now()); let ui = self.ui(); if ui.get_mini() && !stage::over() { return } if !ui.get_bars() { ui.set_bars(true) } }
    fn pick(self: &Rc<Self>) { if let Some(p) = ask(&self.ui(), Ask::One).first() { self.open(p) } }
    /// Le halo ne travaille que quand on le voit et que quelque chose bouge.
    fn pulse(self: &Rc<Self>) {
        let ui = self.ui();
        let seen = !ui.get_cast_on() && ui.get_audio() && ui.get_has_media() && !ui.get_video_shown() && !ui.get_lib_open() && !ui.get_mini() && !ui.window().is_minimized();
        stage::halo(seen);
        let lives = seen && !self.halo.beats.borrow().is_empty() && (ui.get_playing() || self.halo.now.get()[0] > 0.004 || self.halo.now.get()[1] > 0.004);
        if !lives { self.halo.clock.borrow_mut().stop(); return self.halo.timer.stop() }
        if self.halo.timer.running() { return }
        let app = self.clone();
        self.halo.timer.start(TimerMode::Repeated, Duration::from_millis(33), move || {
            let (ui, h) = (app.ui(), &app.halo);
            if stage::busy() { return }      // la fenêtre change de taille : rien ne pulse, les deux pages se superposent
            let was = h.now.get();
            let v = if ui.get_playing() {
                let t = h.clock.borrow_mut().follow(app.vlc().time(), app.set.num("speed").max(0.1));
                pulse::at(&h.beats.borrow(), t)
            } else { h.clock.borrow_mut().stop(); [was[0] * 0.85, was[1] * 0.85] };      // en pause : tout retombe
            h.now.set(v);
            ui.set_low(v[0]);
            if ui.get_pictured() { return }
            if ui.get_playing() { h.turn.set((h.turn.get() + 0.12) % 360.0); ui.set_turn(h.turn.get()) }
            let r = h.rings.borrow();
            if let Some(i) = r.get(((v[0] * 0.45 + v[1] * 0.55) * (pulse::STEPS - 1) as f32).round() as usize) { ui.set_ring(i.clone()) }
        });
    }
    pub fn sleep_for(&self, v: &str) {
        let m: u64 = v.parse().unwrap_or(0);
        self.sleep_end.set(v == "end");
        self.sleep_pick.set(m);
        self.sleep.set((m > 0).then(|| Instant::now() + Duration::from_secs(m * 60)))
    }
    fn tick(self: &Rc<Self>) {
        let ui = self.ui();
        if ui.get_mouse_seen() && self.moved.get().elapsed() > Duration::from_millis(1500) { ui.set_mouse_seen(false) }
        if ui.get_full() && ui.get_bars() && !self.pinned.get() && !ui.get_panel_open() && ui.get_video_shown() && self.awake.get().elapsed() > Duration::from_secs_f64(self.set.num("hideAfter")) && !ui.get_menu_open() && !ui.get_prefs_open() && !self.boxed() { ui.set_bars(false) }
        if self.sleep.get().is_some_and(|t| t <= Instant::now()) { self.sleep.set(None); self.sleep_pick.set(0); self.vlc().pause(true); self.say(self.l("Minuterie : en pause", "Sleep timer: paused")); self.refresh(); self.show_prefs() }
        self.beat.set(self.beat.get().wrapping_add(1));
        if ui.get_panel_open() && self.beat.get() % 10 == 0 { self.refresh() }
        if ui.get_mini() {      // les commandes ne sont là que quand la souris est sur la petite fenêtre
            if stage::twice() { return self.mini() }
            let on = stage::over();
            if on != ui.get_bars() { ui.set_bars(on) }
            self.grips();
            stage::drag(ui.get_resume().is_empty());
            if ui.get_audio() || ui.get_failed() { self.fit(None) }
        }
        self.shelf_tick();
        self.more_tick();
        self.pulse();
        self.cast_tick();
        if self.file.borrow().is_none() || self.turn.on.get() { return }
        if !ui.get_resume().is_empty() && self.offered.get().elapsed() > Duration::from_secs(12) { ui.set_resume("".into()) }
        let (st, n) = (self.vlc().state(), self.vlc().length());
        let playing = st == State::Playing;
        if playing && self.sent.get() != (self.level.get() * 100.0).round() as i32 { self.apply_level() }
        ui.set_playing(playing);
        if playing && self.vlc().time() > 0 && self.fresh.replace(false) {
            for id in ["stereo", "speed", "adelay", "sdelay", "aspect", "crop", "zoom", "hue"] { self.apply(id) }
            if !self.set.text("eq").is_empty() { self.apply("eq0") }
            let d = self.set.text("device");
            if !d.is_empty() { self.vlc().device(&d) }
            if let Some((a, s, paused)) = self.again.take() { self.vlc().pick(Kind::Audio, a); self.vlc().pick(Kind::Subs, s); if paused { self.vlc().pause(true) } } else if !ui.get_audio() {
                self.default_sub();
                if self.subs.tell.replace(false) { self.say(&format!("{} {}", self.l("Préréglage :", "Preset:"), self.set.text("preset"))) }
            }
            if self.hold.replace(false) { self.vlc().pause(true) }
            self.show_marks();
        }
        if self.own_subs() && self.vlc().sub() >= 0 { self.vlc().pick(Kind::Subs, -1) }      // une seule piste à l'image
        if playing && !self.fresh.get() && !self.own_subs() && self.subs.stale.get() && self.vlc().sub() >= 0 { self.subs.stale.set(false); self.restart() }
        if playing && self.saved.get().elapsed() > Duration::from_secs(5) { self.record(false) }
        if !self.waiting.borrow().is_empty() {      // la piste d'un fichier ajouté vient d'apparaître
            let mut known = self.known.borrow_mut();
            for (id, ..) in self.vlc().tracks(Kind::Subs) { if !known.contains(&id) { known.push(id); let mut w = self.waiting.borrow_mut(); if !w.is_empty() && id >= 0 { self.added.borrow_mut().push((id, w.remove(0))) } } }
        }
        if st == State::Error { ui.set_failed(true) }
        let shown = !ui.get_cast_on() && !ui.get_audio() && matches!(st, State::Playing | State::Paused) && self.vlc().shown();
        // la vidéo finie laisse sa place sans que l'écran se vide
        let after = self.set.text("after");
        let shown = shown || (st == State::Ended && ui.get_video_shown() && !self.over.get() && ui.get_has_next() && !self.sleep_end.get() && !self.up_waits() && after != "stop" && after != "close");
        if shown != ui.get_video_shown() { if shown { stage::show(true); ui.set_video_shown(true); self.shape() } else { self.blank() } }
        if let Some((t, seen)) = self.turn.lift.get() {
            let there = shown && self.vlc().time() > 0;
            if (there && seen) || matches!(st, State::Error | State::Ended) || t.elapsed().as_secs() > 8 { self.turn.lift.set(None); self.cover_with(false) } else if there { self.turn.lift.set(Some((t, true))) }
        }
        if playing && !ui.get_audio() && !self.fresh.get() && self.vlc().time() > 0 { self.ready_near() }
        if shown && (ui.get_noted() || self.beat.get() % 10 == 0) { self.shape() }
        sys::awake(playing && (shown || ui.get_cast_on()) && self.set.on("keepAwake"));
        if n > 0 && matches!(st, State::Playing | State::Paused) {
            // le geste est fini : on se pose exactement où il s'est arrêté, puis VLC reprend la main sur la position
            let still = self.slid.get().2.map_or(Duration::MAX, |w| w.elapsed());
            if still > Duration::from_millis(250) { if let Some(t) = self.aim.take() { self.seek(t) } }
            if still > Duration::from_millis(700) { let t = self.vlc().time().min(n);
            ui.set_position(t as f32 / n as f32);
            ui.set_now(clock(t).into()); }
            ui.set_total(clock(n).into());
        }
        if ui.get_mini() && ui.get_audio() && playing && self.beat.get() % 10 == 0 {      // étiquettes lues par VLC, ou ce qui passe à la radio
            let (t, a) = self.vlc().song();
            let raw = self.file.borrow().as_ref().is_some_and(|f| f.file_name().is_some_and(|n| n.to_string_lossy() == t));
            if !t.is_empty() && !raw && !net::url(&t) { ui.set_song(t.into()) }
            if !a.is_empty() { ui.set_artist(a.into()) }
        }
        if ui.get_audio() && playing && !self.art.get() {
            if let Some(p) = self.vlc().artwork() {
                self.art.set(true);
                self.cast_cover(&p);
                let (job, weak, id) = (self.job.clone(), self.ui.clone(), self.job.load(SeqCst));
                std::thread::spawn(move || if let Some(i) = vlc::picture(&p) {
                    let s = sleeve_of(&i);
                    let _ = weak.upgrade_in_event_loop(move |ui| if job.load(SeqCst) == id { dress_song(&ui, s) });
                });
            }
        }
        if n == 0 && playing && !self.fresh.get() { ui.set_now(clock(self.vlc().time()).into()); ui.set_total(self.l("Direct", "Live").into()) }
        if st == State::Ended && self.fresh.get() && self.vlc().follow() { return }
        if st == State::Ended && !self.over.replace(true) {
            self.record(true);
            if self.up_ended() { return }
            if self.sleep_end.replace(false) { ui.set_position(1.0); ui.set_now(clock(n).into()); self.say(self.l("Minuterie : fin de la lecture", "Sleep timer: playback ended")); self.refresh(); self.show_prefs(); return self.wake() }
            if after == "close" { return self.quit() }
            if ui.get_has_next() && after != "stop" { self.go(1) } else { ui.set_position(1.0); ui.set_now(clock(n).into()); self.wake() }
        }
    }
    fn key(self: &Rc<Self>, t: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        use slint::platform::Key;
        let is = |k: Key| t == slint::SharedString::from(k).as_str();
        let ui = self.ui();
        if ui.get_menu_open() { if is(Key::Escape) { self.close_menu() } return true }
        if ui.get_hello_open() { if is(Key::Return) { self.hello_next() } return true }
        if ui.get_preset_open() { if is(Key::Escape) { self.preset_close() } return true }
        if self.boxed() { if is(Key::Escape) { self.unbox() } return true }
        if ui.get_prefs_open() { if !self.catching.borrow().is_empty() { self.catch(t, ctrl, shift, alt) } else if is(Key::Escape) { self.close_prefs() } return true }
        // Échap : fixe
        if is(Key::Escape) { if ui.get_lib_open() { if self.file.borrow().is_some() { self.library(false) } } else if ui.get_panel_open() { if ui.get_online() { ui.set_online(false) } else { ui.set_panel_open(false) } } else if ui.get_full() { self.fullscreen() } return true }
        self.press(t, ctrl, shift, alt)
    }
    /// Clic sur la petite icône, ou choix dans son menu.
    fn tray_act(self: &Rc<Self>, k: &str) {
        match k { "play" => self.play(), "next" => self.go(1), "quit" => self.quit(), _ => { stage::wake(); if self.ui().get_mini() { self.mini() } } }
    }
    fn quit(&self) {
        self.more.work.cancel();
        self.record(false);
        self.cast_bye();
        self.shelf.lib.save();
        let ui = self.ui();
        let w = ui.window();
        if !ui.get_mini() && !ui.get_full() && !w.is_minimized() {
            let big = w.is_maximized();
            self.set.set("winMax", big);
            if !big { let s = w.size(); for (k, v) in [("winW", s.width as f64), ("winH", s.height as f64)] { self.set.set(k, v) } }
        }
        self.set.save();
        tray::off(&ui);
        stage::leave(|| { let _ = ui.hide(); stage::show(false); });
    }
    /// Ouvre toujours la fenêtre au centre de l'écran, à la taille où elle a été laissée.
    fn settle(&self) {
        let keep = self.set.on("rememberWindow") && !self.test;
        let size = self.set.get("winW").zip(self.set.get("winH")).filter(|(w, h)| keep && *w >= 300.0 && *h >= 200.0);
        stage::center(size.map(|(w, h)| (w as i32, h as i32)));
        if keep && self.set.on("winMax") { self.ui().window().set_maximized(true) }
    }
}

#[derive(PartialEq, Clone, Copy)]
pub enum Ask { One, Many, Subs, Folder }

fn main() {
    // une seule voie pour toutes les distributions : c'est aussi la seule où la petite fenêtre peut rester devant
    #[cfg(not(windows))]
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("RLC_WAYLAND").is_none() { std::env::remove_var("WAYLAND_DISPLAY"); std::env::remove_var("WAYLAND_SOCKET") }
    crash::watch();
    let fell = crash::before();
    let t0 = Instant::now();
    let lap = move |n: &str| if std::env::var_os("RLC_TIME").is_some() { println!("{n} : {} ms", t0.elapsed().as_millis()) };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|b| b == a);
    let quiet = has("--no-audio");
    let ui = Main::new().expect("interface");
    #[cfg(not(windows))]
    let _ = slint::set_xdg_app_id("rlc");       // le bureau relie la fenêtre à son icône
    lap("interface");
    let set = store::Store::load();
    let level = set.text("startVol").parse::<f32>().map_or(set.get("volume").unwrap_or(1.0) as f32, |v| v / 100.0).clamp(0.0, 1.0);
    let tell = { let w = ui.as_weak(); move || { let _ = w.upgrade_in_event_loop(|ui| ui.invoke_painted()); } };
    let app = Rc::new(App { ui: ui.as_weak(), engine: Default::default(), loading: Cell::new(None), quiet, window: Cell::new(None), file: Default::default(), list: Default::default(), job: Default::default(), level: Cell::new(level), before: Cell::new(level), sent: Cell::new(-1),
        awake: Cell::new(Instant::now()), art: Cell::new(false), over: Cell::new(false), slid: Default::default(), side: Default::default(), slide: Timer::default(), aim: Default::default(), hops: Default::default(), moved: Cell::new(Instant::now()), pinned: Default::default(), mini_ratio: Default::default(), mini_area: Default::default(), note: Timer::default(), save: Timer::default(), restyle: Timer::default(),
        fr: Cell::new(true), set, rows: Default::default(), unfolded: Default::default(), eq_names: Default::default(), lengths: Default::default(), busy: Default::default(), shuffled: Default::default(),
        added: Default::default(), waiting: Default::default(), known: Default::default(), slaves: Default::default(), sleep: Cell::new(None), sleep_pick: Cell::new(0), sleep_end: Cell::new(false), fresh: Cell::new(false), again: Cell::new(None), beat: Cell::new(0), small: Cell::new(None),
        peek: Default::default(), catching: Default::default(), news: Default::default(), online: Default::default(),
        more: Default::default(), shelf: shelf::Shelf::new(tell), about: Default::default(), page: Default::default(), test: has("--top"), saved: Cell::new(Instant::now()), resume: Cell::new(0), offered: Cell::new(Instant::now()), hold: Cell::new(false), halo: Default::default(), turn: Default::default(), subs: Default::default(), cast: Default::default() });
    HERE.with(|h| *h.borrow_mut() = Some(app.clone()));
    ui.set_level(level);
    app.dress();
    ui.set_show_name(app.set.on("titleFile"));
    if let Some(w) = app.set.get("leftWidth") { ui.set_side_span(w as f32) }
    app.bind_panel(&ui);
    app.bind_presets(&ui);
    app.bind_subs(&ui);
    app.bind_update(&ui);
    app.bind_shelf(&ui);
    app.bind_prefs(&ui);
    app.bind_more(&ui);

    macro_rules! on { ($($set:ident($($a:ident),*) $f:expr;)*) => { $({ let app = app.clone(); ui.$set(move |$($a),*| { #[allow(clippy::redundant_closure_call)] ($f)(&app) }); })* } }
    on! {
        on_play() |a: &Rc<App>| a.play();
        on_prev() |a: &Rc<App>| a.go(-1);
        on_next() |a: &Rc<App>| a.go(1);
        on_open() |a: &Rc<App>| a.library_here();
        on_resumed(y) |a: &Rc<App>| a.resumed(y);
        on_mute() |a: &Rc<App>| a.mute();
        on_cast_act(k, id, v) |a: &Rc<App>| a.cast_act(&k, &id, v);
        on_fullscreen() |a: &Rc<App>| a.fullscreen();
        on_woke(edge) |a: &Rc<App>| a.moved(edge);
        on_wheel(x, y) |a: &Rc<App>| a.wheel(x, y);
        on_roll(px) |a: &Rc<App>| a.roll(px);
        on_seek(v) |a: &Rc<App>| a.seek((v as f64 * a.vlc().length() as f64) as i64);
        on_hover(v) |a: &Rc<App>| a.peek_at(v);
        on_set_level(v) |a: &Rc<App>| a.set_level(if (v - 1.0f32).abs() < 0.08 { 1.0 } else { v });
        on_step(d) |a: &Rc<App>| { let d = if a.set.on("wheelReverse") { -d } else { d }; match a.set.text("wheelAction").as_str() { "seek" => a.seek(a.vlc().time() + d as i64 * 5000), "none" => {} _ => a.step(d) } };
        on_key(t, c, s, l) |a: &Rc<App>| a.key(&t, c, s, l);
        on_small() |a: &Rc<App>| a.mini();
        on_jump(s) |a: &Rc<App>| a.skip(s as i64);
        on_minimize() |_: &Rc<App>| stage::minimize();
        on_maximize() |_: &Rc<App>| stage::zoom();
        on_quit() |a: &Rc<App>| if a.ui().get_mini() { a.mini() } else { a.quit() };      // la croix de la petite fenêtre la rouvre en grand
        // comme dans VLC : un clic ne met pas en pause (sauf réglage contraire) ; il ferme le panneau ouvert
        on_stage_click() |a: &Rc<App>| { let ui = a.ui(); if ui.get_panel_open() { return ui.set_panel_open(false) } a.click(&a.set.text("clickAction")) };
        on_stage_double() |a: &Rc<App>| { let t = a.set.text("doubleAction"); a.click(if t.is_empty() { "full" } else { &t }) };
    }
    {
        let app = app.clone();
        ui.window().on_winit_window_event(move |_, e| { #[cfg(not(windows))] if stage::event(e) { return EventResult::PreventDefault } if let winit::event::WindowEvent::DroppedFile(p) = e { if is(p, &SUBS) && app.file.borrow().is_some() { app.add_sub(p) } else { app.dropped(p) } } EventResult::Propagate });
    }
    {
        // Alt+F4, ou « Fermer » demandé par le bureau : pareil que la croix
        let app = app.clone();
        ui.window().on_close_requested(move || { if app.ui().get_mini() { app.mini() } else { app.quit() } slint::CloseRequestResponse::KeepWindowShown });
    }
    stage::veil();
    #[cfg(not(windows))]
    stage::paint(&ui);
    ui.show().expect("fenêtre");
    lap("fenetre");
    let start = Timer::default();
    {
        let (app, file, updated) = (app.clone(), args.iter().find(|a| !a.starts_with("--")).cloned(), has("--updated"));
        let ready = Cell::new(false);
        start.start(TimerMode::Repeated, Duration::from_millis(100), move || {
            let ui = app.ui();
            if !ready.get() {
                let Some(h) = hwnd(&ui) else { return };
                ready.set(true);
                lap("dessinee");
                let (quiet, subs) = (app.quiet, App::engine_options(&app.set));
                app.loading.set(Some(std::thread::spawn(move || { let v = Vlc::new(quiet, &subs); if std::env::var_os("RLC_TIME").is_some() { println!("vlc pret : {} ms", t0.elapsed().as_millis()) } v })));
                app.on_top();
                let k = ui.window().scale_factor();
                let wide = ui.window().with_winit_window(|w| w.current_monitor().map(|m| m.size().width as f32 / k)).flatten().unwrap_or(1920.0);
                // Linux : le bureau fixe la taille des choses. Un écran très fin sans zoom ne doit pas grossir RLC tout seul
                let u = (wide / 1920.0).clamp(0.75, if cfg!(windows) { 1.5 } else { 1.0 });
                ui.global::<T>().set_u(u);
                stage::create();
                stage::attach(h);
                stage::unveil();
                app.settle();
                app.grips();
                match &file { Some(f) if Path::new(f).is_dir() => app.dropped(Path::new(f)), Some(f) => app.open(Path::new(f)), None => { app.library(true); if app.shelf.lib.new && !app.set.on("onboarded") { app.hello() } } }
                stage::arrive(5);
                if updated { app.arrived() }
                if fell { app.toast(app.l("RLC s'est fermé tout seul la dernière fois. Le rapport est dans Réglages, À propos, Avancé.", "RLC closed unexpectedly last time. The report is in Settings, About, Advanced.")) }
                match std::env::var("RLC_CRASH").as_deref() { Ok("rust") => panic!("essai"), Ok("natif") => unsafe { std::ptr::null_mut::<u8>().write_volatile(1) }, _ => {} }      // pour vérifier la trace
            }
            app.tick();
        });
    }
    let _ = slint::run_event_loop();
    stage::rest();
    let t = Instant::now();
    while app.more.work.busy.load(SeqCst) && t.elapsed().as_secs() < 5 { std::thread::sleep(Duration::from_millis(30)) }      // le temps d'effacer le fichier commencé
    update::finish();
    std::process::exit(0); // Windows libère VLC : inutile d'attendre son fil d'affichage
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn order_and_clock() {
        let mut l = ["Ép 10.mp4", "Ép 2.mp4", "Ép 1.mp4"]; l.sort_by_key(|s| natural(s));
        assert_eq!(l, ["Ép 1.mp4", "Ép 2.mp4", "Ép 10.mp4"]);
        assert_eq!(clock(3_725_000), "01:02:05");
    }
}
