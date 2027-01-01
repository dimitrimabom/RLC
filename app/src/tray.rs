//! Petite icône à côté de l'horloge : elle remplace celle de la barre des tâches pendant que la vidéo est réduite.
use crate::{Main, TrayMenu, T};
use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, PhysicalPosition};
use std::cell::{Cell, RefCell};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const SAID: u32 = WM_APP + 78;
thread_local! {
    static HOME: Cell<isize> = const { Cell::new(0) };      // la fenêtre qui porte l'icône ; 0 : pas d'icône
    static BACK: Cell<u32> = const { Cell::new(0) };        // l'Explorateur a redémarré : l'icône est à remettre
    static MENU: RefCell<Option<TrayMenu>> = const { RefCell::new(None) };
}
fn note(h: isize) -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: HWND(h as _), uID: 1, ..Default::default() } }
unsafe fn add(h: isize) -> bool {
    let mut n = note(h);
    let s = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(n.hWnd).max(96));
    let inst = GetModuleHandleW(None).unwrap_or_default();
    n.hIcon = LoadImageW(Some(inst.into()), PCWSTR(1 as _), IMAGE_ICON, s, s, LR_DEFAULTCOLOR).map(|i| HICON(i.0)).unwrap_or_default();
    if n.hIcon.is_invalid() { return false }
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    n.uCallbackMessage = SAID;
    for (a, b) in n.szTip.iter_mut().zip("RLC".encode_utf16()) { *a = b }
    let ok = Shell_NotifyIconW(NIM_ADD, &n).as_bool();
    if ok { n.Anonymous.uVersion = NOTIFYICON_VERSION_4; let _ = Shell_NotifyIconW(NIM_SETVERSION, &n); }
    let _ = DestroyIcon(n.hIcon);
    ok
}
fn bar(ui: &Main, there: bool) { use winit::platform::windows::WindowExtWindows; ui.window().with_winit_window(|w| w.set_skip_taskbar(!there)); }
/// L'icône passe à côté de l'horloge. Si Windows la refuse, celle de la barre des tâches reste.
pub fn on(ui: &Main) {
    let Some(h) = crate::hwnd(ui) else { return };
    if HOME.get() != 0 { return }
    BACK.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    if unsafe { add(h) } { HOME.set(h); bar(ui, false) }
}
pub fn off(ui: &Main) {
    let h = HOME.replace(0);
    if h == 0 { return }
    unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &note(h)); }
    MENU.with_borrow(|m| if let Some(m) = m { let _ = m.hide(); });
    bar(ui, true)
}
/// Messages de l'icône, reçus par la fenêtre. Vrai s'ils sont pour elle.
pub fn heard(m: u32, wp: WPARAM, lp: LPARAM) -> bool {
    if HOME.get() == 0 { return false }
    if m == BACK.get() && m != 0 { unsafe { add(HOME.get()); } return false }
    if m != SAID { return false }
    let at = ((wp.0 & 0xffff) as i16 as i32, (wp.0 >> 16 & 0xffff) as i16 as i32);
    match lp.0 as u32 & 0xffff {
        NIN_SELECT => later(|a| a.tray_act("big")),
        WM_CONTEXTMENU => later(move |a| menu(&a.ui(), at)),
        _ => {}
    }
    true
}
pub fn later(f: impl FnOnce(&std::rc::Rc<crate::App>) + Send + 'static) { let _ = slint::invoke_from_event_loop(|| { let a = crate::HERE.with(|h| h.borrow().clone()); if let Some(a) = a { f(&a) } }); }

fn menu(ui: &Main, (x, y): (i32, i32)) {
    MENU.with_borrow_mut(|slot| {
        if slot.is_none() {
            let Ok(m) = TrayMenu::new() else { return };
            let k = m.as_weak();
            m.on_pick(move |id| { if let Some(m) = k.upgrade() { let _ = m.hide(); } if !id.is_empty() { later(move |a| a.tray_act(&id)) } });
            let k = m.as_weak();
            // un clic ailleurs le ferme
            m.window().on_winit_window_event(move |_, e| { if matches!(e, winit::event::WindowEvent::Focused(false)) { if let Some(m) = k.upgrade() { let _ = m.hide(); } } EventResult::Propagate });
            *slot = Some(m);
        }
        let Some(m) = slot.as_ref() else { return };
        let (from, to) = (ui.global::<T>(), m.global::<T>());
        to.set_clear(from.get_clear()); to.set_fr(from.get_fr()); to.set_u(from.get_u());
        let k = ui.window().scale_factor() * from.get_u();
        let (wide, tall, gap) = ((260.0 * k).round() as i32, (206.0 * k).round() as i32, (6.0 * k) as i32);
        // au-dessus de l'icône, sans mordre sur la barre des tâches
        let r = desk(x, y);
        let left = (x - wide / 2).clamp(r.left + gap, (r.right - wide - gap).max(r.left + gap));
        let top = if y - tall > r.top { y.min(r.bottom) - tall - gap } else { y.max(r.top) + gap };
        let w = m.window();
        // la toute première fois, la fenêtre se prépare hors de l'écran
        let new = !w.has_winit_window();
        w.set_position(if new { PhysicalPosition::new(-20000, -20000) } else { PhysicalPosition::new(left, top) });
        if m.show().is_err() { return }
        let m = m.as_weak();
        let _ = slint::spawn_local(async move {
            let Some(m) = m.upgrade() else { return };
            let Ok(w) = m.window().winit_window().await else { return };
            if new { frame(&w) }
            m.window().set_position(PhysicalPosition::new(left, top));
            if let Some(h) = handle(&w) { unsafe { let _ = SetForegroundWindow(h); } }
            m.invoke_start()
        });
    })
}
/// Surface du bureau sans la barre des tâches, sur l'écran de ce point.
fn desk(x: i32, y: i32) -> RECT {
    use windows::Win32::Graphics::Gdi::*;
    let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut i); }
    i.rcWork
}
fn handle(w: &winit::window::Window) -> Option<HWND> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().ok()?.as_raw() { RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as _)), _ => None }
}
/// Coins ronds, bord gris, et pas d'icône à elle dans la barre des tâches.
fn frame(w: &winit::window::Window) {
    use winit::platform::windows::WindowExtWindows;
    let Some(h) = handle(w) else { return };
    let (round, edge) = (2i32, 0x3a3a3au32);
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &edge as *const _ as _, 4);
        // Windows ne montre pas dans sa barre une fenêtre qui appartient à une autre, invisible
        if let Ok(o) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("Static"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None) { SetWindowLongPtrW(h, GWLP_HWNDPARENT, o.0 as isize); }
    }
    w.set_skip_taskbar(true)
}
