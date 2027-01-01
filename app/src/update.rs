//! Mises à jour : RLC regarde sur GitHub, propose la nouvelle version, la télécharge, la vérifie et l'installe.
use crate::{store, App};
use serde_json::Value;
use slint::{ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

const RELEASES: &str = "https://api.github.com/repos/dimitrimabom/RLC/releases?per_page=20";
/// Les seuls fichiers que RLC accepte d'installer.
const FILES: &str = "https://github.com/dimitrimabom/RLC/releases/download/";
/// Nom des fichiers publiés pour ce système : début et fin.
const KIND: (&str, &str) = if cfg!(windows) { ("rlc-setup-", ".exe") } else { ("rlc_", "_amd64.deb") };
const DAY: f64 = 86400.0;

/// État de la petite fenêtre.
pub const NONE: i32 = 0;
const OFFER: i32 = 1;
const LOAD: i32 = 2;
const READY: i32 = 3;
const FAIL: i32 = 4;
const INSTALL: i32 = 5;
const SEARCH: i32 = 6;
const DONE: i32 = 7;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fresh { pub v: String, pub page: String, file: String, name: String, size: u64, sum: String, lines: [Vec<String>; 2] }
enum Letter { Seen(Option<Option<Fresh>>), Got(Result<PathBuf, Why>), Set(Result<(), Why>) }
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]       // « Refused » : Linux seulement
pub enum Why { Net, Wrong, Disk, Refused, Stopped }
#[derive(Default)]
pub struct News {
    mail: Arc<Mutex<Vec<Letter>>>, pub found: RefCell<Option<Fresh>>, asked: Cell<bool>, busy: Cell<bool>,
    done: Arc<AtomicU64>, stop: Arc<AtomicBool>, file: RefCell<Option<PathBuf>>, due: Cell<bool>,
}
/// Ce qu'il reste à lancer une fois RLC fermé : le fichier, et s'il faut rouvrir RLC ensuite.
static LAST: Mutex<Option<(PathBuf, String, bool)>> = Mutex::new(None);

fn parts(v: &str) -> Vec<u32> { v.trim_start_matches(['v', 'V']).split('-').next().unwrap_or("").split('.').map(|n| n.parse().unwrap_or(0)).collect() }
/// Trois nouveautés à montrer. `<!-- fr: une | deux -->` dans le texte de la publication, sinon ses premiers points en gras.
fn lines(body: &str) -> [Vec<String>; 2] {
    let hidden = |k: &str| -> Vec<String> { body.split("<!--").skip(1).filter_map(|c| c.split("-->").next()?.trim().strip_prefix(k)).flat_map(|c| c.split('|')).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).take(3).collect() };
    let bold = || -> Vec<String> { body.lines().filter_map(|l| l.trim().strip_prefix("- **")?.split_once("**").map(|x| x.0.trim().trim_end_matches([':', '.']).to_string())).take(3).collect() };
    ["fr:", "en:"].map(|k| { let l = hidden(k); if l.is_empty() { bold() } else { l } })
}
/// Version plus récente que `now`. Seules comptent les publications qui portent un fichier pour ce système.
fn newer(json: &[u8], now: &str, (start, end): (&str, &str)) -> Option<Option<Fresh>> {
    let l: Value = serde_json::from_slice(json).ok()?;
    Some(l.as_array()?.iter().filter(|r| r["draft"] != true).filter_map(|r| {
        let a = r["assets"].as_array()?.iter().find(|f| f["name"].as_str().is_some_and(|n| { let n = n.to_lowercase(); n.starts_with(start) && n.ends_with(end) }))?;
        let page = r["html_url"].as_str().filter(|u| u.starts_with("https://github.com/"))?;
        let name = a["name"].as_str()?;
        let v = parts(r["tag_name"].as_str()?);
        Some((v.clone(), Fresh {
            v: v.iter().map(u32::to_string).collect::<Vec<_>>().join("."), page: page.into(), file: a["browser_download_url"].as_str().unwrap_or("").into(),
            name: name.chars().filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).collect(), size: a["size"].as_u64().unwrap_or(0),
            sum: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or("").to_lowercase(), lines: lines(r["body"].as_str().unwrap_or("")),
        }))
    }).max_by(|a, b| a.0.cmp(&b.0)).filter(|r| r.0 > parts(now)).map(|r| r.1))
}

/// Empreinte SHA-256 d'un fichier, lue par morceaux.
pub fn sum(p: &Path) -> Option<String> {
    use std::io::Read;
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut block = |b: &[u8]| {
        let mut w = [0u32; 64];
        for (i, c) in b.chunks_exact(4).enumerate() { w[i] = u32::from_be_bytes(c.try_into().unwrap()) }
        for i in 16..64 {
            let (a, b) = (w[i - 15], w[i - 2]);
            w[i] = w[i - 16].wrapping_add(a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3)).wrapping_add(w[i - 7]).wrapping_add(b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10));
        }
        let mut s = h;
        for i in 0..64 {
            let x = s[7].wrapping_add(s[4].rotate_right(6) ^ s[4].rotate_right(11) ^ s[4].rotate_right(25)).wrapping_add((s[4] & s[5]) ^ (!s[4] & s[6])).wrapping_add(K[i]).wrapping_add(w[i]);
            let y = (s[0].rotate_right(2) ^ s[0].rotate_right(13) ^ s[0].rotate_right(22)).wrapping_add((s[0] & s[1]) ^ (s[0] & s[2]) ^ (s[1] & s[2]));
            s = [x.wrapping_add(y), s[0], s[1], s[2], s[3].wrapping_add(x), s[4], s[5], s[6]];
        }
        for i in 0..8 { h[i] = h[i].wrapping_add(s[i]) }
    };
    let mut f = std::fs::File::open(p).ok()?;
    let (mut b, mut have, mut all) = (vec![0u8; 1 << 16], 0usize, 0u64);
    loop {
        let n = f.read(&mut b[have..]).ok()?;
        have += n;
        all += n as u64;
        let whole = have / 64 * 64;
        b[..whole].chunks_exact(64).for_each(&mut block);
        b.copy_within(whole..have, 0);
        have -= whole;
        if n == 0 { break }
    }
    let mut end = b[..have].to_vec();
    end.push(0x80);
    while end.len() % 64 != 56 { end.push(0) }
    end.extend((all * 8).to_be_bytes());
    end.chunks_exact(64).for_each(&mut block);
    Some(h.iter().map(|x| format!("{x:08x}")).collect())
}
fn room() -> PathBuf { store::dir().join("update") }
/// Télécharge et vérifie. Rien d'incomplet ni de différent ne reste sur le disque.
fn load(f: &Fresh, done: &AtomicU64, stop: &AtomicBool) -> Result<PathBuf, Why> {
    let dir = room();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|_| Why::Disk)?;
    let p = dir.join(&f.name);
    let r = crate::sys::pull(&f.file, &p, f.size, done, stop).and_then(|_| if sum(&p).as_deref() == Some(f.sum.as_str()) { Ok(p.clone()) } else { Err(Why::Wrong) });
    if r.is_err() { let _ = std::fs::remove_dir_all(&dir); }
    r
}
/// Appelé tout à la fin, quand la fenêtre est fermée.
pub fn finish() {
    let Some((p, s, again)) = LAST.lock().unwrap().take() else { return };
    // le fichier a pu attendre longtemps : il est vérifié de nouveau juste avant de servir
    if s.is_empty() || sum(&p).as_deref() == Some(s.as_str()) { crate::sys::replace(&p, again); }
}

impl App {
    /// Demande à GitHub ; `loud` : quelqu'un attend la réponse.
    pub fn look(&self, loud: bool) {
        if loud {
            if !matches!(self.ui().get_up_state(), NONE | OFFER | FAIL | DONE) { return }
            self.news.asked.set(true);
            self.news.due.set(false);
            self.say_up(self.l("Recherche d'une nouvelle version", "Looking for a new version").into(), self.l("Quelques secondes", "A few seconds"), "");
            self.up_state(SEARCH)
        }
        if self.news.busy.replace(true) { return }
        let (mail, from) = (self.news.mail.clone(), self.source());
        std::thread::spawn(move || { let r = crate::net::fetch(&from, 2_000_000).and_then(|b| newer(&b, env!("CARGO_PKG_VERSION"), KIND)); mail.lock().unwrap().push(Letter::Seen(r)) });
    }
    /// Pour les essais seulement (`--top`) : une fausse liste, servie par ce PC.
    fn source(&self) -> String { std::env::var("RLC_RELEASES").ok().filter(|u| self.test && u.starts_with("http://127.0.0.1:")).unwrap_or_else(|| RELEASES.into()) }
    fn trusted(&self, f: &Fresh) -> bool { !f.sum.is_empty() && f.size > 0 && f.size < 1_000_000_000 && (f.file.starts_with(FILES) || (self.source() != RELEASES && f.file.starts_with("http://127.0.0.1:"))) }
    fn up_state(&self, n: i32) { let ui = self.ui(); if ui.get_up_state() != n { ui.set_up_state(n) } self.show_prefs() }
    /// Ce qui se passe, pour la page « À propos » ; rien si aucune mise à jour n'est en route.
    pub fn upping(&self) -> Option<String> {
        let v = self.news.found.borrow().as_ref().map(|f| f.v.clone()).unwrap_or_default();
        Some(match self.ui().get_up_state() {
            SEARCH => self.l("Recherche…", "Checking…").into(), LOAD => format!("RLC {v} {}", self.l("trouvée, téléchargement…", "found, downloading…")),
            READY => format!("RLC {v} {}", self.l("est prête", "is ready")), INSTALL => format!("{} RLC {v}…", self.l("Installation de", "Installing")), _ => return None })
    }
    pub fn news_tick(self: &Rc<Self>, beat: u32) {
        let n = &self.news;
        if beat == 50 {
            if self.ui().get_up_state() == NONE { let _ = std::fs::remove_dir_all(room()); }
            if self.set.on("updates") && (!self.test || self.source() != RELEASES) { self.look(false) }
        }
        let l: Vec<Letter> = std::mem::take(&mut *n.mail.lock().unwrap());
        for x in l { match x {
            Letter::Seen(r) => {
                n.busy.set(false);
                let loud = n.asked.replace(false);
                match r {
                    Some(Some(f)) => {
                        let later = !loud && self.set.text("laterFor") == f.v && self.set.get("laterAt").is_some_and(|t| (crate::library::now() as f64 - t).abs() < DAY);
                        *n.found.borrow_mut() = Some(f);
                        n.due.set(!later && !loud);
                        if loud { self.load_up() }
                    }
                    Some(None) if loud => { self.up_state(NONE); self.toast(self.l("RLC est à jour", "RLC is up to date")) }
                    None if loud => self.failed(Why::Net),
                    _ => {}
                }
            }
            Letter::Got(Ok(p)) => {
                *n.file.borrow_mut() = Some(p);
                if cfg!(windows) { self.ready() } else { self.install() }
            }
            // l'installateur est lancé : il attend que RLC se ferme
            Letter::Set(Ok(())) => if cfg!(windows) { self.quit() } else { self.ready() },
            Letter::Got(Err(Why::Stopped)) => self.up_state(NONE),
            Letter::Got(Err(w)) | Letter::Set(Err(w)) => self.failed(w),
        } }
        let ui = self.ui();
        // jamais pendant une vidéo, ni par-dessus une autre boîte
        let film = ui.get_playing() && !ui.get_audio();
        let clear = !ui.get_mini() && !ui.get_full() && !ui.get_name_open() && !ui.get_preset_open() && !self.boxed();
        if n.due.get() && ui.get_up_state() == NONE && clear && !ui.get_prefs_open() && !film { n.due.set(false); self.show_offer() }
        let on = clear && !(film && ui.get_up_state() == OFFER);
        if ui.get_up_shown() != on { ui.set_up_shown(on) }
        // prête : elle s'installe dès que plus rien n'est en lecture
        if ui.get_up_state() == READY && cfg!(windows) && (self.file.borrow().is_none() || self.over.get()) { self.swap(true) }
        if ui.get_up_state() == LOAD {
            let (d, all) = (n.done.load(SeqCst), n.found.borrow().as_ref().map_or(1, |f| f.size.max(1)));
            ui.set_up_part((d as f64 / all as f64).min(1.0) as f32);
            let mb = |v: u64| { let t = format!("{:.1}", v as f64 / 1e6); if self.fr.get() { t.replace('.', ",") } else { t } };
            ui.set_up_note(if self.fr.get() { format!("{} Mo sur {} Mo", mb(d), mb(all)) } else { format!("{} MB of {} MB", mb(d), mb(all)) }.into())
        }
    }
    fn say_up(&self, title: String, sub: &str, note: &str) { let ui = self.ui(); ui.set_up_title(title.into()); ui.set_up_sub(sub.into()); ui.set_up_note(note.into()) }
    fn show_offer(&self) {
        let Some(f) = self.news.found.borrow().clone() else { return };
        let l: Vec<SharedString> = f.lines[!self.fr.get() as usize].iter().map(Into::into).collect();
        self.say_up(format!("RLC {} {}", f.v, self.l("est disponible", "is available")), &format!("{} {}", self.l("Tu as la version", "You have version"), env!("CARGO_PKG_VERSION")), "");
        self.ui().set_up_lines(ModelRc::new(VecModel::from(l)));
        self.up_state(OFFER)
    }
    fn failed(&self, w: Why) {
        self.say_up(match w {
            Why::Wrong => self.l("Le fichier reçu n'est pas le bon", "The file received is not the right one"),
            Why::Disk => self.l("Le disque n'a pas pris le fichier", "The disk did not take the file"),
            Why::Refused => self.l("L'installation ne s'est pas faite", "The installation did not work"),
            _ => self.l("La connexion s'est coupée", "The connection was lost"),
        }.into(), self.l("Ta version actuelle marche toujours", "Your current version still works"), "");
        self.up_state(FAIL)
    }
    /// RLC vient de se rouvrir, à jour.
    pub fn arrived(&self) {
        let l: Vec<SharedString> = self.set.text("upLines").split('|').filter(|s| !s.is_empty()).map(Into::into).collect();
        self.set.clear(&["upLines"]);
        self.say_up(format!("RLC {} {}", env!("CARGO_PKG_VERSION"), self.l("est installé", "is installed")), self.l("Tu retrouves RLC comme tu l'as laissé", "RLC is as you left it"), "");
        self.ui().set_up_lines(ModelRc::new(VecModel::from(l)));
        self.up_state(DONE)
    }
    fn load_up(&self) {
        let Some(f) = self.news.found.borrow().clone() else { return };
        // publication sans empreinte, ou paquet que ce système ne peut pas poser
        if !self.trusted(&f) { return self.failed(Why::Wrong) }
        if cfg!(not(windows)) && !crate::sys::installed() { return self.failed(Why::Refused) }
        self.news.done.store(0, SeqCst);
        self.news.stop.store(false, SeqCst);
        self.ui().set_up_part(0.0);
        self.say_up(format!("RLC {} {}", f.v, self.l("trouvée", "found")), self.l("Téléchargement en cours", "Downloading"), "");
        self.up_state(LOAD);
        let (mail, done, stop) = (self.news.mail.clone(), self.news.done.clone(), self.news.stop.clone());
        std::thread::spawn(move || { let r = load(&f, &done, &stop); mail.lock().unwrap().push(Letter::Got(r)) });
    }
    /// Windows : l'installateur part en arrière-plan. Le système l'examine d'abord, quelques secondes : RLC reste ouvert jusque-là.
    fn launch(&self, p: PathBuf, f: Fresh) {
        self.say_up(format!("{} RLC {}", self.l("Installation de", "Installing"), f.v), self.l("RLC se ferme, puis se rouvre tout seul", "RLC closes, then opens again by itself"), "");
        *LAST.lock().unwrap() = None;
        self.set.set("upLines", f.lines[!self.fr.get() as usize].join("|"));
        self.up_state(INSTALL);
        let mail = self.news.mail.clone();
        std::thread::spawn(move || { let r = if sum(&p).as_deref() != Some(f.sum.as_str()) { Err(Why::Wrong) } else if crate::sys::replace(&p, true) { Ok(()) } else { Err(Why::Refused) }; mail.lock().unwrap().push(Letter::Set(r)) });
    }
    /// Linux : le système installe pendant que RLC tourne, après avoir demandé le mot de passe.
    fn install(&self) {
        let (Some(p), Some(f)) = (self.news.file.borrow().clone(), self.news.found.borrow().clone()) else { return };
        self.say_up(format!("{} RLC {}", self.l("Installation de", "Installing"), f.v), self.l("Le système demande ton mot de passe", "The system asks for your password"), "");
        self.up_state(INSTALL);
        let mail = self.news.mail.clone();
        std::thread::spawn(move || { let r = if sum(&p).as_deref() == Some(f.sum.as_str()) { crate::sys::install(&p) } else { Err(Why::Wrong) }; mail.lock().unwrap().push(Letter::Set(r)) });
    }
    fn ready(&self) {
        // rien ne joue : inutile de demander encore
        if !self.ui().get_playing() { return self.swap(true) }
        let v = self.news.found.borrow().as_ref().map(|f| f.v.clone()).unwrap_or_default();
        // fermer RLC suffit aussi : elle s'installe alors sans le rouvrir
        self.swap(false);
        self.say_up(format!("RLC {v} {}", self.l("est prête", "is ready")), if !cfg!(windows) { self.l("Elle s'ouvrira au prochain démarrage", "It will open next time") } else if self.ui().get_audio() { self.l("Elle s'installera quand ta musique sera finie", "It will install when your music ends") } else { self.l("Elle s'installera quand ta vidéo sera finie", "It will install when your video ends") }, "");
        self.up_state(READY)
    }
    /// Une version attend la fin de la vidéo ; une liste de musiques, elle, va jusqu'au bout.
    pub fn up_waits(&self) -> bool { cfg!(windows) && self.ui().get_up_state() == READY && !self.ui().get_audio() }
    pub fn up_ended(&self) -> bool { let w = self.up_waits(); if w { self.swap(true) } w }
    /// Laisse la place à la nouvelle version : tout de suite, ou quand RLC se fermera.
    fn swap(&self, now: bool) {
        let (Some(p), Some(f)) = (self.news.file.borrow().clone(), self.news.found.borrow().clone()) else { return };
        if cfg!(windows) && now { return self.launch(p, f) }
        // sous Linux, c'est déjà installé : il ne reste qu'à rouvrir
        *LAST.lock().unwrap() = if cfg!(windows) || now { Some((p, if cfg!(windows) { f.sum } else { String::new() }, now)) } else { None };
        self.up_state(NONE);
        self.news.due.set(false);
        if now { self.quit() }
    }
    fn later(self: &Rc<Self>) {
        if let Some(f) = &*self.news.found.borrow() { self.set.set("laterFor", f.v.clone()); self.set.set("laterAt", crate::library::now() as f64) }
        self.keep();
        self.up_state(NONE)
    }
    pub fn bind_update(self: &Rc<Self>, ui: &crate::Main) {
        let a = self.clone();
        ui.on_up_act(move |k| match k.as_str() {
            "go" => a.load_up(), "later" => a.later(), "retry" => a.look(true), "restart" => a.swap(true),
            "cancel" => { a.news.stop.store(true, SeqCst); a.up_state(NONE) }
            _ => a.up_state(NONE),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn releases() {
        let j = r#"[{"tag_name":"v0.9.0","html_url":"https://github.com/a/b","assets":[{"name":"Autre-Setup.exe"}]},
            {"tag_name":"v0.10.0","html_url":"https://github.com/a/d","assets":[{"name":"rlc_0.10.0_amd64.deb"}]},
            {"tag_name":"v0.2.0-alpha","html_url":"https://github.com/a/c","body":"- **Covers:** x\n- **Genres.** y\n<!-- fr: Pochettes | Genres -->","assets":[{"name":"RLC-Setup-0.2.0.exe","size":5,"digest":"sha256:AB","browser_download_url":"https://x/y"}]}]"#.as_bytes();
        let w = ("rlc-setup-", ".exe");
        let f = newer(j, "0.1.0", w).unwrap().unwrap();
        assert_eq!((f.v.as_str(), f.page.as_str(), f.file.as_str(), f.size, f.sum.as_str()), ("0.2.0", "https://github.com/a/c", "https://x/y", 5, "ab"));
        assert_eq!(f.lines, [vec!["Pochettes".to_string(), "Genres".into()], vec!["Covers".into(), "Genres".into()]]);
        assert_eq!((newer(j, "0.2.0", w), newer(b"{}", "0.2.0", w)), (Some(None), None));
        assert_eq!(newer(j, "0.2.0", ("rlc_", "_amd64.deb")).unwrap().unwrap().v, "0.10.0");
    }
    #[test]
    fn fingerprints() {
        let p = std::env::temp_dir().join(format!("rlc-sum-{}", std::process::id()));
        for (n, s) in [(0usize, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"), (1_000_000, "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0")] {
            std::fs::write(&p, vec![b'a'; n]).unwrap();
            assert_eq!(sum(&p).unwrap(), s);
        }
        std::fs::write(&p, "abc").unwrap();
        assert_eq!(sum(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let _ = std::fs::remove_file(&p);
    }
}
