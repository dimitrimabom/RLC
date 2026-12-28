//! Trace des plantages : un petit fichier texte, gardé sur l'ordinateur et jamais envoyé.
use std::{fmt::Write as _, io::Write, path::PathBuf, time::SystemTime};
fn fresh() -> PathBuf { crate::store::dir().join("crash.txt") }
/// Rapport du dernier plantage, à joindre à un signalement.
pub fn report() -> PathBuf { crate::store::dir().join("crash-report.txt") }

/// Jour et heure universels, sans bibliothèque de dates.
pub fn date(secs: u64) -> String {
    let (d, s) = ((secs / 86400) as i64 + 719468, secs % 86400);
    let (era, doe) = (d / 146097, d % 146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02} {:02}:{:02} UTC", yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1, s / 3600, s / 60 % 60)
}
fn write(what: &str) {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut t = String::new();
    let _ = writeln!(t, "RLC {} ({} {})\n{}\n{what}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH, date(now));
    let _ = std::fs::create_dir_all(crate::store::dir());
    let small = std::fs::metadata(fresh()).map_or(true, |m| m.len() < 200_000);
    if small { if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(fresh()) { let _ = f.write_all(t.as_bytes()); } }
}
/// À appeler en premier. Les images illisibles ne comptent pas : leur erreur est rattrapée.
pub fn watch() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        let t = std::thread::current();
        if t.name() == Some("images") { return }
        let why = i.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| i.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        write(&format!("panic, {}\n{}\n{why}\n{}", t.name().unwrap_or("-"), i.location().map_or(String::new(), |l| format!("{}:{}", l.file(), l.line())), std::backtrace::Backtrace::force_capture()));
        usual(i)
    }));
    #[cfg(not(windows))]
    for s in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGABRT] { unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        a.sa_sigaction = fell as *const () as usize;
        a.sa_flags = libc::SA_SIGINFO | libc::SA_RESETHAND | libc::SA_ONSTACK;
        libc::sigaction(s, &a, std::ptr::null_mut());
    } }
    #[cfg(windows)]
    unsafe { windows::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(fell)); }
}
/// Plantage hors de Rust, sous Linux. L'alarme ferme RLC si l'écriture se bloque.
#[cfg(not(windows))]
extern "C" fn fell(s: i32, i: *mut libc::siginfo_t, c: *mut libc::c_void) {
    unsafe {
        libc::alarm(3);
        #[cfg(target_arch = "x86_64")]
        let at = (*(c as *const libc::ucontext_t)).uc_mcontext.gregs[libc::REG_RIP as usize] as usize;
        #[cfg(not(target_arch = "x86_64"))]
        let at = { let _ = c; (*i).si_addr() as usize };
        let _ = i;
        let mut d: libc::Dl_info = std::mem::zeroed();
        let known = libc::dladdr(at as _, &mut d) != 0 && !d.dli_fname.is_null();
        let path = if known { std::ffi::CStr::from_ptr(d.dli_fname).to_string_lossy().into_owned() } else { "?".into() };
        write(&format!("signal {s}\n{} + {:#x}", path.rsplit('/').next().unwrap_or("?"), at.wrapping_sub(d.dli_fbase as usize)));
        libc::raise(s);
    }
}
/// Plantage hors de Rust (VLC, pilote graphique) : l'erreur, et le module où elle a eu lieu.
#[cfg(windows)]
unsafe extern "system" fn fell(p: *const windows::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
    use windows::{core::PCWSTR, Win32::{Foundation::HMODULE, System::LibraryLoader::*}};
    if let Some(e) = p.as_ref().and_then(|p| p.ExceptionRecord.as_ref()) {
        let (mut m, mut name) = (HMODULE::default(), [0u16; 512]);
        let _ = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(e.ExceptionAddress as _), &mut m);
        let n = GetModuleFileNameW(Some(m), &mut name) as usize;
        let path = String::from_utf16_lossy(&name[..n]);
        // le nom du module seulement : le chemin contiendrait le nom de la personne
        write(&format!("exception {:#x}\n{} + {:#x}", e.ExceptionCode.0, path.rsplit('\\').next().unwrap_or("?"), (e.ExceptionAddress as usize).wrapping_sub(m.0 as usize)));
    }
    0      // Windows ferme ensuite le programme comme d'habitude
}
/// Au lancement : vrai si RLC s'est fermé tout seul la dernière fois.
pub fn before() -> bool { fresh().exists() && std::fs::rename(fresh(), report()).is_ok() }

#[cfg(test)]
mod tests {
    #[test]
    fn dates() { assert_eq!((super::date(0).as_str(), super::date(1798243200).as_str(), super::date(1709210096).as_str()), ("1970-01-01 00:00 UTC", "2026-12-26 00:00 UTC", "2024-02-29 12:34 UTC")); }
}
