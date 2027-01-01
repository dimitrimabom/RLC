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
/// Le bureau est-il clair ? Lu une fois : la question passe par un programme à part.
pub fn light() -> bool {
    static L: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *L.get_or_init(|| Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "color-scheme"]).output().is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).contains("dark")))
}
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
/// Demande avec en-têtes et contenu : (code, réponse). Seules les adresses http(s) passent.
pub fn ask_net(verb: &str, url: &str, agent: &str, heads: &[(&str, String)], body: &[u8], limit: usize) -> Option<(u32, Vec<u8>)> {
    if !url.starts_with("http://") && !url.starts_with("https://") { return None }
    let a: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(10))).timeout_global(Some(Duration::from_secs(30))).user_agent(agent).http_status_as_error(false).build().into();
    let mut r = if verb == "POST" { let mut q = a.post(url); for (k, v) in heads { q = q.header(*k, v) } q.send(body) } else { let mut q = a.get(url); for (k, v) in heads { q = q.header(*k, v) } q.call() }.ok()?;
    let code = r.status().as_u16() as u32;
    Some((code, r.body_mut().with_config().limit(limit as u64).read_to_vec().ok()?))
}
/// Garde un secret dans un fichier que seul cet utilisateur peut lire.
pub fn keep(p: &Path, b: &[u8]) -> bool {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let _ = std::fs::remove_file(p);
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(p).and_then(|mut f| f.write_all(b)).is_ok()
}
pub fn kept(p: &Path) -> Option<Vec<u8>> { std::fs::read(p).ok() }

/// Télécharge vers un fichier, en disant où il en est.
pub fn pull(u: &str, to: &Path, size: u64, done: &std::sync::atomic::AtomicU64, stop: &std::sync::atomic::AtomicBool) -> Result<(), crate::update::Why> {
    use crate::update::Why;
    use std::{io::{Read, Write}, sync::atomic::Ordering::SeqCst};
    let mut out = std::fs::File::create(to).map_err(|_| Why::Disk)?;
    let a: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(20))).timeout_recv_response(Some(Duration::from_secs(20))).user_agent("RLC").build().into();
    let mut r = a.get(u).call().map_err(|_| Why::Net)?;
    if r.status() != 200 { return Err(Why::Net) }
    let mut f = r.body_mut().as_reader();
    let (mut b, mut all) = (vec![0u8; 1 << 16], 0u64);
    loop {
        if stop.load(SeqCst) { return Err(Why::Stopped) }
        let n = f.read(&mut b).map_err(|_| Why::Net)?;
        if n == 0 { return if all == size { Ok(()) } else { Err(Why::Net) } }
        all += n as u64;
        if all > size { return Err(Why::Wrong) }
        out.write_all(&b[..n]).map_err(|_| Why::Disk)?;
        done.store(all, SeqCst);
    }
}
/// RLC vient du paquet .deb.
pub fn installed() -> bool { std::env::current_exe().is_ok_and(|p| p.starts_with("/usr/lib/rlc")) && Path::new("/var/lib/dpkg/info/rlc.list").exists() }
/// Le système demande lui-même le mot de passe, puis installe le paquet.
pub fn install(p: &Path) -> Result<(), crate::update::Why> {
    let ok = Command::new("pkexec").args(["apt-get", "install", "-y"]).arg(p).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    if ok { Ok(()) } else { Err(crate::update::Why::Refused) }
}
/// La nouvelle version est déjà en place : il ne reste qu'à la rouvrir.
pub fn replace(_: &Path, again: bool) -> bool { !again || Command::new("/usr/bin/rlc").arg("--updated").spawn().is_ok() }
/// Chiffre de la rangée du haut d'un clavier français.
pub fn digit(c: char) -> Option<char> { "à&é\"'(§è".chars().position(|x| x == c).map(|i| (b'0' + i as u8) as char) }
