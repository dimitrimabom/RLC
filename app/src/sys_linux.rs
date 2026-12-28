//! Ce que RLC demande à Linux : les mêmes fonctions que `sys.rs`.
use crate::{Ask, Main, AUDIO, SUBS, T, VIDEO};
use slint::{winit_030::WinitWindowAccessor, ComponentHandle};
use std::ffi::{c_int, c_void, CString};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Ce qui sépare les dossiers dans un chemin.
pub const SEP: char = '/';
fn home() -> PathBuf { std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default() }
pub fn data(name: &str) -> PathBuf { std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local/share")).join(name.to_lowercase()) }
pub fn french() -> bool { ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).is_some_and(|v| v.starts_with("fr")) }
/// Travail de fond : ce fil, et ceux que VLC ouvre depuis lui, passent après tout le reste.
pub fn gentle() { unsafe { libc::setpriority(libc::PRIO_PROCESS as _, 0, 10); } }
/// Les fichiers cachés commencent par un point : c'est vu ailleurs.
pub fn hidden(_: &std::fs::Metadata) -> bool { false }
pub fn away(_: &std::fs::Metadata) -> bool { false }
/// Dernière modification, en secondes depuis 1970.
pub fn changed(m: &std::fs::Metadata) -> i64 { m.mtime() }

/// Garde l'écran allumé : le bureau libère tout seul la demande si RLC s'arrête.
pub fn awake(on: bool) {
    use std::sync::{mpsc::{channel, Sender}, Mutex};
    static ASK: Mutex<(bool, Option<Sender<bool>>)> = Mutex::new((false, None));
    let mut a = ASK.lock().unwrap();
    if a.0 == on { return }
    a.0 = on;
    let tx = a.1.get_or_insert_with(|| {
        let (tx, rx) = channel::<bool>();
        std::thread::spawn(move || {
            let Ok(c) = zbus::blocking::Connection::session() else { return };
            let (to, at) = ("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver");
            let mut held: Option<u32> = None;
            for on in rx {
                if on && held.is_none() { held = c.call_method(Some(to), at, Some(to), "Inhibit", &("RLC", "Video")).ok().and_then(|m| m.body().deserialize().ok()) }
                else if let Some(n) = held.take_if(|_| !on) { let _ = c.call_method(Some(to), at, Some(to), "UnInhibit", &(n,)); }
            }
        });
        tx
    });
    let _ = tx.send(on);
}
/// Lance un programme du système. Les réglages propres à l'AppImage ne doivent pas le suivre.
fn run(name: &str, arg: &std::ffi::OsStr) {
    let mut c = Command::new(name);
    c.arg(arg).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).env_remove("LD_LIBRARY_PATH").env_remove("VLC_PLUGIN_PATH");
    if let Ok(mut p) = c.spawn() { std::thread::spawn(move || p.wait()); }
}
/// Ouvre une page ou un fichier avec le programme habituel.
pub fn browse(u: &str) { run("xdg-open", u.as_ref()) }
/// Montre un fichier dans le gestionnaire de fichiers, ou ouvre un dossier.
pub fn reveal(v: &str, file: bool) {
    let v = v.to_string();
    std::thread::spawn(move || {
        if file {
            let to = "org.freedesktop.FileManager1";
            let ok = zbus::blocking::Connection::session().is_ok_and(|c| c.call_method(Some(to), "/org/freedesktop/FileManager1", Some(to), "ShowItems", &(vec![crate::vlc::uri(&v).to_string_lossy().into_owned()], "")).is_ok());
            if !ok { if let Some(d) = Path::new(&v).parent() { run("xdg-open", d.as_os_str()) } }
        } else { run("xdg-open", v.as_ref()) }
    });
}
pub fn no_engine() {
    let t = if french() { "VLC 3 est introuvable. RLC en a besoin pour lire les fichiers." } else { "VLC 3 was not found. RLC needs it to play files." };
    eprintln!("{t}");
    let _ = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("RLC").set_description(t).show();
}

/// La bibliothèque libVLC : celle livrée avec RLC, sinon celle du système.
pub struct Lib(*mut c_void);
impl Lib {
    pub unsafe fn open() -> Option<Lib> {
        let load = |p: &str, how: c_int| { let p = CString::new(p).unwrap_or_default(); libc::dlopen(p.as_ptr(), how) };
        let here = std::env::current_exe().ok()?.parent()?.join("vlc");
        let own = here.join("libvlc.so.5");
        if own.exists() {
            std::env::set_var("VLC_PLUGIN_PATH", here.join("plugins"));
            load(&here.join("libvlccore.so.9").to_string_lossy(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
        }
        let m = if own.exists() { load(&own.to_string_lossy(), libc::RTLD_NOW) } else { load("libvlc.so.5", libc::RTLD_NOW) };
        (!m.is_null()).then_some(Lib(m))
    }
    /// `name` finit par un zéro.
    pub unsafe fn get(&self, name: &str) -> Option<*const ()> { let f = libc::dlsym(self.0, name.as_ptr() as _); (!f.is_null()).then_some(f as *const ()) }
}

/// Vrai (0) dès que la fenêtre existe.
pub fn hwnd(ui: &Main) -> Option<isize> { ui.window().with_winit_window(|_| 0) }
/// Texte copié, ou chemin du premier fichier copié.
pub fn clipboard() -> String {
    let Ok(mut c) = arboard::Clipboard::new() else { return String::new() };
    if let Some(p) = c.get().file_list().ok().and_then(|l| l.into_iter().next()) { return p.to_string_lossy().into_owned() }
    let t = c.get_text().unwrap_or_default();
    if t.starts_with("file://") { crate::vlc::file_of(t.lines().next().unwrap_or("")).unwrap_or(t) } else { t.chars().take(4096).collect() }
}
pub fn ask(ui: &Main, what: Ask) -> Vec<PathBuf> {
    let fr = ui.global::<T>().get_fr();
    // Linux distingue « .MP4 » de « .mp4 »
    let both = |l: &mut dyn Iterator<Item = &&str>| l.flat_map(|e| [e.to_string(), e.to_uppercase()]).collect::<Vec<_>>();
    let (l, name) = if what == Ask::Subs { (both(&mut SUBS.iter()), if fr { "Sous-titres" } else { "Subtitles" }) } else { (both(&mut VIDEO.iter().chain(&AUDIO)), if fr { "Vidéos et musique" } else { "Videos and music" }) };
    let d = rfd::FileDialog::new();
    if what == Ask::Folder { return d.pick_folder().into_iter().collect() }
    let d = d.add_filter(name, &l).add_filter(if fr { "Tous les fichiers" } else { "All files" }, &["*"]);
    if what == Ask::Many { d.pick_files().unwrap_or_default() } else { d.pick_file().into_iter().collect() }
}
/// Dossiers des vidéos et de la musique, tels que le bureau les nomme.
pub fn videos() -> String { known("XDG_VIDEOS_DIR=", ["Videos", "Vidéos"]) }
pub fn music() -> String { known("XDG_MUSIC_DIR=", ["Music", "Musique"]) }
fn known(key: &str, names: [&str; 2]) -> String {
    let conf = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("user-dirs.dirs");
    let said = std::fs::read_to_string(conf).ok().and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix(key).map(|v| v.trim_matches('"').replace("$HOME", &home().to_string_lossy()))));
    // un dossier rangé à la racine du dossier personnel veut dire « aucun »
    said.map(PathBuf::from).into_iter().chain(names.map(|n| home().join(n))).find(|p| p.is_dir() && *p != home()).map_or(String::new(), |p| p.to_string_lossy().into_owned())
}
/// Demande où enregistrer ; le bureau prévient s'il faut remplacer un fichier.
pub fn save_as(_: &Main, at: &Path, ext: &str) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new().add_filter(ext.to_uppercase(), &[ext]).set_file_name(at.file_name().unwrap_or_default().to_string_lossy());
    if let Some(p) = at.parent() { d = d.set_directory(p) }
    let mut p = d.save_file()?;
    if p.extension().is_none() { p.set_extension(ext); }
    Some(p)
}
/// Contenu d'une adresse http(s), refusé au-delà de `limit` octets.
pub fn fetch(p: &str, limit: usize) -> Option<Vec<u8>> {
    let low = p.to_lowercase();
    if !low.starts_with("http://") && !low.starts_with("https://") { return None }
    let a: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(10))).timeout_global(Some(Duration::from_secs(30))).user_agent("RLC").build().into();
    let mut r = a.get(p).call().ok()?;
    if r.status() != 200 { return None }
    r.body_mut().with_config().limit(limit as u64).read_to_vec().ok()
}
