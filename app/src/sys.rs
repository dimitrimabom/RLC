//! Ce que RLC demande à Windows. `sys_linux.rs` donne les mêmes fonctions sous Linux.
use crate::{Ask, Main, AUDIO, SUBS, T, VIDEO};
use slint::{winit_030::{winit, WinitWindowAccessor}, ComponentHandle};
use std::path::{Path, PathBuf};
use std::os::windows::{fs::MetadataExt, process::CommandExt};
use windows::core::{w, HSTRING, PCSTR};
use windows::Win32::Networking::WinInet::*;

/// Ce qui sépare les dossiers dans un chemin.
pub const SEP: char = '\\';
pub fn data(name: &str) -> PathBuf { PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(name) }
pub fn french() -> bool { unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff == 0x0c } }
pub fn gentle() {}
pub fn hidden(m: &std::fs::Metadata) -> bool { m.file_attributes() & 6 != 0 }
/// Fichier resté en ligne (OneDrive) : le lire le ferait télécharger.
pub fn away(m: &std::fs::Metadata) -> bool { m.file_attributes() & 0x401000 != 0 }
/// Dernière modification, en secondes depuis 1970.
pub fn changed(m: &std::fs::Metadata) -> i64 { m.last_write_time() as i64 / 10_000_000 - 11_644_473_600 }
/// Garde l'écran allumé.
pub fn awake(on: bool) { use windows::Win32::System::Power::*; unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) }; }
/// Montre un fichier, ou ouvre un dossier, dans l'Explorateur.
pub fn reveal(v: &str, file: bool) { let _ = std::process::Command::new("explorer.exe").raw_arg(if file { format!("/select,\"{v}\"") } else { format!("\"{v}\"") }).spawn(); }
pub fn no_engine() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe { MessageBoxW(None, w!("VLC 3 (64 bits) est introuvable sur ce PC. RLC en a besoin pour lire les fichiers."), w!("RLC"), MB_ICONERROR) };
}
/// La bibliothèque libVLC, chargée au lancement.
pub struct Lib(windows::Win32::Foundation::HMODULE);
impl Lib {
    pub unsafe fn open() -> Option<Lib> {
        use windows::Win32::System::LibraryLoader::*;
        let here = std::env::current_exe().ok()?.parent()?.join("vlc");
        let pf = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(r"VideoLAN\VLC"));
        let d = [Some(here), pf].into_iter().flatten().find(|d| d.join("libvlc.dll").exists())?;
        Some(Lib(LoadLibraryExW(&HSTRING::from(d.join("libvlc.dll").as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH).ok()?))
    }
    /// `name` finit par un zéro.
    pub unsafe fn get(&self, name: &str) -> Option<*const ()> { windows::Win32::System::LibraryLoader::GetProcAddress(self.0, PCSTR(name.as_ptr())).map(|f| f as *const ()) }
}

pub fn hwnd(ui: &Main) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    ui.window().with_winit_window(|w| match w.window_handle().ok()?.as_raw() { RawWindowHandle::Win32(h) => Some(h.hwnd.get()), _ => None }).flatten()
}
/// Texte copié, ou chemin du premier fichier copié.
pub fn clipboard() -> String {
    use windows::Win32::{Foundation::HGLOBAL, System::{DataExchange::*, Memory::*}, UI::Shell::{DragQueryFileW, HDROP}};
    unsafe {
        if OpenClipboard(None).is_err() { return String::new() }
        let out = if let Ok(h) = GetClipboardData(15) { let mut b = [0u16; 2048]; let n = DragQueryFileW(HDROP(h.0), 0, Some(&mut b)); String::from_utf16_lossy(&b[..n as usize]) }
            else if let Ok(h) = GetClipboardData(13) { let g = HGLOBAL(h.0); let p = GlobalLock(g) as *const u16; if p.is_null() { String::new() } else { let l = std::slice::from_raw_parts(p, GlobalSize(g) / 2); let s = String::from_utf16_lossy(&l[..l.iter().position(|c| *c == 0).unwrap_or(l.len()).min(4096)]); let _ = GlobalUnlock(g); s } }
            else { String::new() };
        let _ = CloseClipboard();
        out
    }
}
pub fn ask(ui: &Main, what: Ask) -> Vec<PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, *};
    let run = || unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let fr = ui.global::<T>().get_fr();
        let ext = |l: &mut dyn Iterator<Item = &&str>| HSTRING::from(l.map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";"));
        let (s, name) = if what == Ask::Subs { (ext(&mut SUBS.iter()), if fr { w!("Sous-titres") } else { w!("Subtitles") }) } else { (ext(&mut VIDEO.iter().chain(&AUDIO)), if fr { w!("Vidéos et musique") } else { w!("Videos and music") }) };
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: name, pszSpec: PCWSTR(s.as_ptr()) }, COMDLG_FILTERSPEC { pszName: if fr { w!("Tous les fichiers") } else { w!("All files") }, pszSpec: w!("*.*") }])?;
        if what == Ask::Folder { d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS)? }
        if what == Ask::Many { d.SetOptions(d.GetOptions()? | FOS_ALLOWMULTISELECT)? }
        d.Show(hwnd(ui).map(|h| windows::Win32::Foundation::HWND(h as _)))?;
        let l = d.GetResults()?;
        let mut out = vec![];
        for i in 0..l.GetCount()? { let n = l.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?; out.push(PathBuf::from(n.to_string().unwrap_or_default())); CoTaskMemFree(Some(n.0 as _)) }
        windows::core::Result::Ok(out)
    };
    run().unwrap_or_default()       // annulé : rien
}
/// Dossiers Vidéos et Musique de Windows, là où l'utilisateur les a mis.
pub fn videos() -> String { known(&windows::Win32::UI::Shell::FOLDERID_Videos) }
pub fn music() -> String { known(&windows::Win32::UI::Shell::FOLDERID_Music) }
fn known(id: &windows::core::GUID) -> String {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{SHGetKnownFolderPath, KNOWN_FOLDER_FLAG}};
    unsafe { SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }).unwrap_or_default() }
}
/// Demande où enregistrer ; Windows prévient s'il faut remplacer un fichier.
pub fn save_as(ui: &Main, at: &Path, ext: &str) -> Option<PathBuf> {
    use windows::{core::PCWSTR, Win32::{Foundation::HWND, System::Com::*, UI::Shell::{Common::COMDLG_FILTERSPEC, *}}};
    let run = || unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        let (name, spec, e) = (HSTRING::from(ext.to_uppercase()), HSTRING::from(format!("*.{ext}")), HSTRING::from(ext));
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }])?;
        d.SetDefaultExtension(&e)?;
        d.SetFileName(&HSTRING::from(at.file_name().unwrap_or_default()))?;
        if let Some(dir) = at.parent() { if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) { d.SetFolder(&i)? } }
        d.Show(hwnd(ui).map(|h| HWND(h as _)))?;
        let n = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let s = n.to_string().unwrap_or_default();
        CoTaskMemFree(Some(n.0 as _));
        windows::core::Result::Ok(PathBuf::from(s))
    };
    run().ok()
}
/// Contenu d'une adresse http(s), refusé au-delà de `limit` octets.
pub fn fetch(p: &str, limit: usize) -> Option<Vec<u8>> {
    let low = p.to_lowercase();
    if !low.starts_with("http://") && !low.starts_with("https://") { return None }
    unsafe {
        let net = InternetOpenW(w!("RLC"), INTERNET_OPEN_TYPE_PRECONFIG.0, None, None, 0);
        if net.is_null() { return None }
        let wait = 10_000u32;
        for o in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT] { let _ = InternetSetOptionW(Some(net), o, Some(&wait as *const u32 as _), 4); }
        let f = InternetOpenUrlW(net, &HSTRING::from(p), None, INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI | INTERNET_FLAG_RELOAD, None);
        let mut out = vec![];
        // une adresse absente répond quand même : par une page d'erreur
        let (mut code, mut n) = (0u32, 4u32);
        let mut ok = !f.is_null() && HttpQueryInfoW(f, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, Some(&mut code as *mut u32 as _), &mut n, None).is_ok() && code == 200;
        let mut b = [0u8; 16384];
        while ok {
            let mut n = 0;
            ok = InternetReadFile(f, b.as_mut_ptr() as _, b.len() as u32, &mut n).is_ok() && out.len() + n as usize <= limit;
            if n == 0 { break }
            out.extend_from_slice(&b[..n as usize]);
        }
        if !f.is_null() { let _ = InternetCloseHandle(f); }
        let _ = InternetCloseHandle(net);
        ok.then_some(out)
    }
}
/// Ouvre une page dans le navigateur.
pub fn browse(u: &str) { unsafe { windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &HSTRING::from(u), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL); } }
