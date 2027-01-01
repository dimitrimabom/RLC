//! Fenêtre où VLC dessine : elle suit la fenêtre de l'interface, juste derrière elle.
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering::SeqCst};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

static UI: AtomicIsize = AtomicIsize::new(0);
static VIDEO: AtomicIsize = AtomicIsize::new(0);
static VISIBLE: AtomicBool = AtomicBool::new(false);
static FULL: AtomicBool = AtomicBool::new(false);
/// Petite fenêtre : forme à garder quand on l'agrandit (0 : pas de petite fenêtre), en millièmes.
static RATIO: AtomicI32 = AtomicI32::new(0);
/// Petite barre audio : hauteur fixe, et zones où la souris agit au lieu de déplacer la fenêtre (x négatif : compté depuis la droite).
static FLAT: AtomicI32 = AtomicI32::new(0);
static HOLES: std::sync::Mutex<[[i32; 4]; 3]> = std::sync::Mutex::new([[0; 4]; 3]);
static DRAG: AtomicBool = AtomicBool::new(false);
static TWICE: AtomicBool = AtomicBool::new(false);
// tailles en pixels : barre du haut, barre du bas, zone de boutons à gauche et à droite de la barre du haut
/// Petite carte de la bibliothèque : la vidéo passe devant l'interface, à cette place (en pixels). Largeur 0 : cachée.
static CARD: std::sync::Mutex<Option<[i32; 4]>> = std::sync::Mutex::new(None);
static HIT: AtomicBool = AtomicBool::new(false);
static TOP: AtomicI32 = AtomicI32::new(41);
static BOTTOM: AtomicI32 = AtomicI32::new(54);
/// Bibliothèque à côté de la vidéo : largeur prise à gauche.
static SIDE: AtomicI32 = AtomicI32::new(0);
static LEFT: AtomicI32 = AtomicI32::new(300);
static RIGHT: AtomicI32 = AtomicI32::new(160);

/// Part des barres laissée autour de la vidéo, en millièmes : 0 quand l'image prend toute la fenêtre.
static INSET: AtomicI32 = AtomicI32::new(1000);
/// Pendant un mouvement, la vidéo ne suit que quand l'interface est peinte.
static MOVING: AtomicBool = AtomicBool::new(false);
/// La vidéo garde sa taille : le mouvement la changera au bon moment.
static HOLD: AtomicBool = AtomicBool::new(false);
static PINCH: AtomicBool = AtomicBool::new(false);
/// Où va la fenêtre, et si l'image y prend toute la place.
static GOAL: std::sync::Mutex<Option<(Spot, bool)>> = std::sync::Mutex::new(None);
const GLIDE: u32 = WM_APP + 77;

/// Place d'une fenêtre : sa taille normale, et si elle est agrandie.
#[derive(Clone, Copy, Debug)]
pub struct Spot { pub at: [i32; 4], pub big: bool }

fn h(a: &AtomicIsize) -> HWND { HWND(a.load(SeqCst) as _) }

pub fn card(at: Option<[i32; 4]>) { let mut c = CARD.lock().unwrap(); if *c != at { *c = at; drop(c); place() } }
/// La carte vient d'être cliquée.
pub fn hit() -> bool { HIT.swap(false, SeqCst) }
unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE { return LRESULT(MA_NOACTIVATE as isize) }
    if m == WM_LBUTTONDOWN || (m == WM_PARENTNOTIFY && w.0 & 0xffff == WM_LBUTTONDOWN as usize) { HIT.store(CARD.lock().unwrap().is_some(), SeqCst) }
    DefWindowProcW(h, m, w, l) }
/// Crée la fenêtre vidéo dans son propre fil : arrêter VLC ne peut pas bloquer l'interface.
pub fn video() -> isize { VIDEO.load(SeqCst) }
pub fn create() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let inst = GetModuleHandleW(None).unwrap();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: inst.into(), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), lpszClassName: w!("RlcVideo"), ..Default::default() });
        let v = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("RlcVideo"), w!("RLC video"), WS_POPUP | WS_CLIPCHILDREN, 0, 0, 16, 16, None, None, Some(inst.into()), None).unwrap();
        VIDEO.store(v.0 as isize, SeqCst);
        let _ = tx.send(());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    });
    let _ = rx.recv();
}
pub fn attach(ui: isize) { UI.store(ui, SeqCst); unsafe { let _ = SetWindowSubclass(h(&UI), Some(follow), 1, 0); } place(); }
pub fn sizes(top: i32, bottom: i32, left: i32, right: i32) { TOP.store(top, SeqCst); BOTTOM.store(bottom, SeqCst); LEFT.store(left, SeqCst); RIGHT.store(right, SeqCst); place(); }
pub fn side(w: i32) { if SIDE.swap(w, SeqCst) != w { place() } }
pub fn show(on: bool) { if VISIBLE.swap(on, SeqCst) != on { calm(on); place() } }
/// Windows n'anime que l'interface, jamais la vidéo : avec une image, ses effets sont coupés.
fn calm(on: bool) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
    let v = windows::core::BOOL::from(on);
    unsafe { let _ = DwmSetWindowAttribute(h(&UI), DWMWA_TRANSITIONS_FORCEDISABLED, &v as *const _ as _, 4); }
}
pub fn ratio(r: f32) { RATIO.store((r * 1000.0) as i32, SeqCst); place() }
pub fn flat(tall: i32, holes: [[i32; 4]; 3]) { *HOLES.lock().unwrap() = holes; FLAT.store(tall, SeqCst) }
/// La petite fenêtre se tire par l'image.
pub fn drag(on: bool) { DRAG.store(on, SeqCst) }
/// Double-clic sur l'image de la petite fenêtre.
pub fn twice() -> bool { TWICE.swap(false, SeqCst) }
/// La souris est sur notre fenêtre, et rien ne la cache à cet endroit.
pub fn over() -> bool {
    let (mut p, ui, v) = (POINT::default(), h(&UI), h(&VIDEO));
    unsafe { if GetCursorPos(&mut p).is_err() { return false } let w = GetAncestor(WindowFromPoint(p), GA_ROOT); !w.is_invalid() && (w == ui || w == v) }
}
pub fn full(on: bool) { FULL.store(on, SeqCst) }

/// Surface du bureau sans la barre des tâches, sur l'écran de la fenêtre : gauche, haut, droite, bas.
pub fn desk() -> (i32, i32, i32, i32) { let r = monitor(&seen()).rcWork; (r.left, r.top, r.right, r.bottom) }
fn monitor(at: &RECT) -> windows::Win32::Graphics::Gdi::MONITORINFO {
    use windows::Win32::Graphics::Gdi::*;
    let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(MonitorFromRect(at, MONITOR_DEFAULTTONEAREST), &mut i); }
    i
}
/// Rectangle visible de l'interface, à l'écran.
fn seen() -> RECT {
    let (mut r, mut p) = (RECT::default(), POINT::default());
    unsafe { let _ = GetClientRect(h(&UI), &mut r); let _ = ClientToScreen(h(&UI), &mut p); }
    RECT { left: p.x, top: p.y, right: p.x + r.right, bottom: p.y + r.bottom }
}
fn placement() -> WINDOWPLACEMENT { let mut w = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() }; unsafe { let _ = GetWindowPlacement(h(&UI), &mut w); } w }
/// Place actuelle, ou celle où la fenêtre est en train d'aller.
pub fn spot() -> Spot {
    if let Some((s, _)) = *GOAL.lock().unwrap() { return s }
    let big = unsafe { IsZoomed(h(&UI)).as_bool() };
    let mut r = seen();
    if big {
        // la taille normale est comptée depuis la surface libre du bureau
        let i = monitor(&r);
        r = placement().rcNormalPosition;
        let (x, y) = (i.rcWork.left - i.rcMonitor.left, i.rcWork.top - i.rcMonitor.top);
        r = RECT { left: r.left + x, top: r.top + y, right: r.right + x, bottom: r.bottom + y };
    }
    Spot { at: [r.left, r.top, r.right, r.bottom], big }
}
/// Tout l'écran de la fenêtre. Un pixel de plus : à la taille exacte, le pilote graphique fige l'interface transparente.
pub fn screen() -> Spot { let r = monitor(&seen()).rcMonitor; Spot { at: [r.left, r.top, r.right, r.bottom + 1], big: false } }
/// Mène la fenêtre à sa nouvelle place, la vidéo avec elle ; `bare` : l'image y passe sous les barres.
pub fn glide(to: Spot, bare: bool) {
    *GOAL.lock().unwrap() = Some((to, bare));
    // hors de l'interface : c'est là seulement qu'elle peut se repeindre à chaque pas
    unsafe { let _ = PostMessageW(Some(h(&UI)), GLIDE, WPARAM(0), LPARAM(0)); }
}
/// Réduit la fenêtre dans la barre des tâches.
pub fn minimize() { unsafe { let _ = PostMessageW(Some(h(&UI)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0)); } }
/// Ramène devant une fenêtre réduite.
pub fn wake() { let w = h(&UI); unsafe { if IsIconic(w).as_bool() { let _ = SendMessageW(w, WM_SYSCOMMAND, Some(WPARAM(SC_RESTORE as usize)), None); } let _ = SetForegroundWindow(w); } }
/// Agrandit la fenêtre, ou lui rend sa taille.
pub fn zoom() { let s = spot(); glide(Spot { big: !s.big, ..s }, false) }

/// Redemande `n` dessins de suite : pendant un fondu, Windows en perd, et l'interface resterait figée jusqu'au prochain geste.
pub fn pump(n: usize) {
    std::thread::spawn(move || for _ in 0..n { std::thread::sleep(std::time::Duration::from_millis(16)); unsafe { let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(h(&UI)), None, false); } });
}
fn paint() { use windows::Win32::Graphics::Gdi::*; unsafe { let _ = RedrawWindow(Some(h(&UI)), None, None, RDW_INVALIDATE | RDW_UPDATENOW); } }
fn arrange(at: RECT, cmd: SHOW_WINDOW_CMD) {
    let i = monitor(&at);
    let (x, y) = (i.rcWork.left - i.rcMonitor.left, i.rcWork.top - i.rcMonitor.top);
    let w = WINDOWPLACEMENT { showCmd: cmd.0 as u32, rcNormalPosition: RECT { left: at.left - x, top: at.top - y, right: at.right - x, bottom: at.bottom - y }, ..placement() };
    unsafe { let _ = SetWindowPlacement(h(&UI), &w); }
}
fn cloak(w: HWND, on: bool) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    let v = windows::core::BOOL::from(on);
    unsafe { let _ = DwmSetWindowAttribute(w, DWMWA_CLOAK, &v as *const _ as _, 4); }
}
/// Premier lancement : la fenêtre naît cachée, le temps d'être peinte et mise à sa place. `arrive` la montre.
static BORN: AtomicIsize = AtomicIsize::new(0);
pub fn veil() {
    unsafe extern "system" fn see(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        if n >= 0 {
            let m = &*(l.0 as *const CWPSTRUCT);
            if m.message == WM_SHOWWINDOW && m.wParam.0 != 0 && GetParent(m.hwnd).is_err() { cloak(m.hwnd, true) }
        }
        CallNextHookEx(None, n, w, l)
    }
    unsafe { if let Ok(k) = SetWindowsHookExW(WH_CALLWNDPROC, Some(see), None, windows::Win32::System::Threading::GetCurrentThreadId()) { BORN.store(k.0 as isize, SeqCst) } }
}
pub fn unveil() { let k = BORN.swap(0, SeqCst); if k != 0 { unsafe { let _ = UnhookWindowsHookEx(HHOOK(k as _)); } } }
/// Met la fenêtre au centre de l'écran, à la taille voulue si elle y tient.
pub fn center(size: Option<(i32, i32)>) {
    let (a, d) = (seen(), monitor(&seen()).rcWork);
    let (w, he) = size.unwrap_or((a.right - a.left, a.bottom - a.top));
    let (w, he) = (w.min(d.right - d.left), he.min(d.bottom - d.top));
    unsafe { let _ = SetWindowPos(h(&UI), None, (d.left + d.right - w) / 2, (d.top + d.bottom - he) / 2, w, he, SWP_NOZORDER | SWP_NOACTIVATE); }
}
/// La fenêtre cachée se repeint `n` fois, puis arrive en fondu.
pub fn arrive(n: usize) {
    SHOWS.fetch_add(1, SeqCst);
    std::thread::spawn(move || unsafe {
        use windows::Win32::Graphics::Gdi::InvalidateRect;
        for _ in 0..n { std::thread::sleep(std::time::Duration::from_millis(30)); let _ = InvalidateRect(Some(h(&UI)), None, false); }
        let b = seen();
        let (x, y) = ((b.right - b.left) / 20, (b.bottom - b.top) / 20);
        film(RECT { left: b.left + x, top: b.top + 2 * y, right: b.right - x, bottom: b.bottom }, b, Show::Enter, || ());
        SHOWS.fetch_sub(1, SeqCst);
        rest();
        let _ = SetForegroundWindow(h(&UI));      // cachée, elle n'a pas pu recevoir le clavier
    });
}
unsafe extern "system" fn still(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { DefWindowProcW(h, m, w, l) }
/// Nombre de mouvements en cours à l'écran.
static SHOWS: AtomicI32 = AtomicI32::new(0);
/// Attend la fin des mouvements, avant de quitter.
pub fn rest() { let t = std::time::Instant::now(); while SHOWS.load(SeqCst) > 0 && t.elapsed().as_millis() < 600 { std::thread::sleep(std::time::Duration::from_millis(5)) } }

/// Forme de l'image, en millièmes (0 : inconnue, ou agrandie par le zoom).
static SHAPE: AtomicI32 = AtomicI32::new(0);
pub fn shape(r: f32) { SHAPE.store((r * 1000.0) as i32, SeqCst) }
/// Place de la vidéo dans une fenêtre, entre les barres.
fn hole(w: RECT, inset: i32) -> RECT { let k = |a: &AtomicI32| a.load(SeqCst) * inset / 1000; RECT { left: w.left + k(&SIDE), top: w.top + k(&TOP), right: w.right, bottom: w.bottom - k(&BOTTOM) } }
/// L'image elle-même, sans les bandes noires.
fn picture(r: RECT) -> RECT {
    let q = SHAPE.load(SeqCst) as f32 / 1000.0;
    if q <= 0.0 { return r }
    let (x, y) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    let (pw, ph) = if x / y > q { (y * q, y) } else { (x, x / q) };
    let (l, t) = (r.left + ((x - pw) / 2.0).round() as i32, r.top + ((y - ph) / 2.0).round() as i32);
    RECT { left: l, top: t, right: l + pw.round() as i32, bottom: t + ph.round() as i32 }
}
/// Où VLC dessine l'image en ce moment, compté depuis sa fenêtre : il change de taille un peu après nous.
fn drawn() -> RECT {
    let v = h(&VIDEO);
    let (mut c, mut r, mut p, mut o) = (v, RECT::default(), POINT::default(), POINT::default());
    unsafe {
        while let Ok(n) = GetWindow(c, GW_CHILD) { if n.is_invalid() { break } c = n }
        let _ = GetClientRect(c, &mut r);
        let _ = ClientToScreen(c, &mut p);
        let _ = ClientToScreen(v, &mut o);
    }
    picture(moved(r, o.x - p.x, o.y - p.y))
}
fn mix(a: RECT, b: RECT, e: f32) -> RECT { let m = |p: i32, q: i32| p + ((q - p) as f32 * e).round() as i32; RECT { left: m(a.left, b.left), top: m(a.top, b.top), right: m(a.right, b.right), bottom: m(a.bottom, b.bottom) } }
fn moved(r: RECT, x: i32, y: i32) -> RECT { RECT { left: r.left - x, top: r.top - y, right: r.right - x, bottom: r.bottom - y } }
fn shared(a: RECT, b: RECT) -> RECT { RECT { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right).max(a.left.max(b.left)), bottom: a.bottom.min(b.bottom).max(a.top.max(b.top)) } }
/// Le plus grand morceau de `w` par `h`, au milieu, qui ait la forme de `r`.
fn middle(w: i32, h: i32, r: RECT) -> RECT {
    let k = (w as f32 / (r.right - r.left).max(1) as f32).min(h as f32 / (r.bottom - r.top).max(1) as f32);
    let (x, y) = (((r.right - r.left) as f32 * k) as i32, ((r.bottom - r.top) as f32 * k) as i32);
    RECT { left: (w - x) / 2, top: (h - y) / 2, right: (w + x) / 2, bottom: (h + y) / 2 }
}

/// Le halo de la musique est affiché.
static HALO: AtomicBool = AtomicBool::new(false);
pub fn halo(on: bool) { HALO.store(on, SeqCst) }
/// Un mouvement est en cours.
pub fn busy() -> bool { SHOWS.load(SeqCst) > 0 }
/// Carré qui porte la pochette ou le disque : même calcul que `k` du halo, dans main.slint.
fn disc(r: RECT) -> RECT {
    let k = ((r.bottom - r.top) as f32).min((r.right - r.left) as f32 * 0.8) / 2.0;
    let (x, y) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
    RECT { left: (x - k).round() as i32, top: (y - k).round() as i32, right: (x + k).round() as i32, bottom: (y + k).round() as i32 }
}
/// Suit `p` quand le rectangle `from` devient `to`.
fn carry(p: RECT, from: RECT, to: RECT) -> RECT {
    let x = |v: i32| to.left + ((v - from.left) as f32 * (to.right - to.left) as f32 / (from.right - from.left).max(1) as f32).round() as i32;
    let y = |v: i32| to.top + ((v - from.top) as f32 * (to.bottom - to.top) as f32 / (from.bottom - from.top).max(1) as f32).round() as i32;
    RECT { left: x(p.left), top: y(p.top), right: x(p.right), bottom: y(p.bottom) }
}
/// Ce qui bouge : l'image d'une place à l'autre (avec les barres d'avant et la nouvelle place de la vidéo), l'interface seule, ou la fenêtre qui s'en va.
#[derive(Clone, Copy)]
enum Show { Film { from: RECT, to: RECT, bars: (i32, i32), hole: RECT }, Halo { from: RECT, to: RECT, bars: (i32, i32), hole: RECT }, Swap, Page, Leave, Enter }

/// Joue le mouvement par-dessus la vraie fenêtre, cachée, qui prend sa place et se repeint pendant ce temps (`act`).
/// L'image, toujours en lecture, glisse sans changer de forme ; les barres s'effacent et reviennent, jamais étirées.
fn film(a: RECT, b: RECT, show: Show, act: impl FnOnce()) {
    use windows::Win32::{Graphics::{Dwm::*, Gdi::*}, Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS}};
    let mut soft = windows::core::BOOL::from(true);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut soft as *mut _ as _), Default::default()); }
    if !soft.as_bool() { HOLD.store(false, SeqCst); cloak(h(&VIDEO), false); cloak(h(&UI), false); return act() }
    let (ready, wait) = std::sync::mpsc::channel();
    let (done, end) = std::sync::mpsc::channel::<()>();
    SHOWS.fetch_add(1, SeqCst);
    let t0 = std::time::Instant::now();
    let (gone, enter) = (matches!(show, Show::Leave), matches!(show, Show::Enter));
    std::thread::spawn(move || unsafe {
        let (ui, video) = (h(&UI), h(&VIDEO));
        let inst = GetModuleHandleW(None).unwrap();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(still), hInstance: inst.into(), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), lpszClassName: w!("RlcMotion"), ..Default::default() });
        let all = RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) };
        let (w, he) = (a.right - a.left, a.bottom - a.top);
        let make = |r: RECT, x| CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | x, w!("RlcMotion"), w!(""), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(inst.into()), None);
        // un fond noir ; pour une page sans vidéo, une photo de l'ancienne
        let page = matches!(show, Show::Page | Show::Halo { .. } | Show::Swap);
        let base = if enter { b } else { a };
        let (Ok(under), Ok(scene)) = (make(if page { a } else { RECT { right: a.left + 16, bottom: a.top + 16, ..a } }, WINDOW_EX_STYLE(0)), make(all, WS_EX_TOPMOST)) else { HOLD.store(false, SeqCst); cloak(video, false); cloak(ui, false); SHOWS.fetch_sub(1, SeqCst); return };
        cloak(under, true);
        let _ = ShowWindow(under, SW_SHOWNOACTIVATE);
        if page {
            let (from, to) = (GetDC(None), GetDC(Some(under)));
            let _ = BitBlt(to, 0, 0, w, he, Some(from), a.left, a.top, SRCCOPY | CAPTUREBLT);
            ReleaseDC(None, from); ReleaseDC(Some(under), to);
        }
        let m = windows::Win32::UI::Controls::MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(scene, &m);
        // du fond vers le devant
        let [back, live, old, head, foot, face] = [under, video, if page { under } else { ui }, if page { under } else { ui }, if page { under } else { ui }, ui].map(|x| DwmRegisterThumbnail(scene, x).unwrap_or_default());
        let put = |t: isize, to: RECT, src: RECT, light: f32| {
            let on = light > 0.0 && to.right > to.left && to.bottom > to.top;
            let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE, rcDestination: moved(to, all.left, all.top), rcSource: src, opacity: (light.clamp(0.0, 1.0) * 255.0) as u8, fVisible: on.into(), ..Default::default() };
            let _ = DwmUpdateThumbnailProperties(t, &p);
        };
        let seen = VISIBLE.load(SeqCst);
        let (mut vo, mut vr) = (POINT::default(), RECT::default());
        let _ = GetClientRect(video, &mut vr);
        let _ = ClientToScreen(video, &mut vo);
        // `e` : chemin parcouru ; `calm` : effacement de l'ancienne interface ; `new` : arrivée de la nouvelle
        let draw = |e: f32, calm: f32, new: f32, live_on: f32, still_pic: Option<isize>| {
            let r = mix(a, b, e);
            match show {
                Show::Leave | Show::Enter => {
                    // toute la fenêtre change un peu de taille : la vidéo garde sa place dedans
                    let v = RECT { left: vo.x, top: vo.y, right: vo.x + vr.right, bottom: vo.y + vr.bottom };
                    let light = if enter { calm } else { 1.0 - calm };
                    put(live, carry(v, base, r), vr, if seen { light } else { 0.0 });
                    put(face, r, moved(base, base.left, base.top), light);
                }
                Show::Halo { from, to, bars: (t, l), hole: was } => {
                    // la pochette de l'ancienne page et celle de la nouvelle restent l'une sur l'autre
                    let at = mix(from, to, e);
                    let (x, y) = (was.left - a.left + 2, (was.top + was.bottom) / 2 - a.top);
                    put(back, r, RECT { left: x, top: y, right: x + 4, bottom: y + 4 }, 1.0);
                    let o = shared(r, carry(was, from, at));
                    put(old, o, moved(carry(o, at, from), a.left, a.top), 1.0);
                    let n = w.min(r.right - r.left);
                    put(head, RECT { left: r.left, top: r.top, right: r.left + n, bottom: r.top + t }, RECT { left: 0, top: 0, right: n, bottom: t }, 1.0 - calm);
                    put(foot, RECT { left: r.left, top: r.bottom - l, right: r.left + n, bottom: r.bottom }, RECT { left: 0, top: he - l, right: n, bottom: he }, 1.0 - calm);
                    let f = shared(r, carry(b, to, at));
                    put(face, f, moved(carry(f, at, to), b.left, b.top), new);
                }
                Show::Swap => {
                    // deux pages trop différentes : l'une s'efface avant que l'autre arrive
                    put(back, r, RECT { left: w - 8, top: he / 2, right: w - 4, bottom: he / 2 + 4 }, 1.0);      // au bord droit : à gauche de la petite barre, il y a la pochette
                    put(old, r, middle(w, he, r), 1.0 - calm);
                    put(face, r, middle(b.right - b.left, b.bottom - b.top, r), new);
                }
                Show::Film { from, to, bars: (t, l), .. } => {
                    let at = mix(from, to, e);
                    put(back, r, RECT { left: 0, top: 0, right: 16, bottom: 16 }, 1.0);
                    // dessous, l'image fixe ; dessus, la vidéo dès qu'elle est à sa nouvelle taille
                    if let Some(t) = still_pic { put(t, at, moved(from, vo.x, vo.y), if live_on >= 1.0 { 0.0 } else { 1.0 }) }
                    put(live, at, drawn(), live_on);
                    let n = w.min(r.right - r.left);
                    put(old, at, moved(from, a.left, a.top), 1.0 - calm);
                    put(head, RECT { left: r.left, top: r.top, right: r.left + n, bottom: r.top + t }, RECT { left: 0, top: 0, right: n, bottom: t }, 1.0 - calm);
                    put(foot, RECT { left: r.left, top: r.bottom - l, right: r.left + n, bottom: r.bottom }, RECT { left: 0, top: he - l, right: n, bottom: he }, 1.0 - calm);
                    let c = shared(r, b);
                    put(face, c, moved(c, b.left, b.top), new);
                }
                Show::Page => {
                    put(back, r, middle(w, he, r), 1.0);
                    put(face, r, middle(b.right - b.left, b.bottom - b.top, r), new);
                }
            }
        };
        draw(0.0, 0.0, 0.0, 1.0, None);
        let _ = ShowWindow(scene, SW_SHOWNOACTIVATE);
        let _ = DwmFlush();
        cloak(ui, true); cloak(video, true);
        let set = t0.elapsed().as_millis();
        // une image fixe se prépare à côté, pour le court moment où VLC change de taille
        let pure = if matches!(show, Show::Film { .. }) { make(RECT { left: vo.x, top: vo.y, right: vo.x + vr.right, bottom: vo.y + vr.bottom }, WINDOW_EX_STYLE(0)).ok() } else { None };
        let (shot, taken) = std::sync::mpsc::channel();
        if let Some(x) = pure {
            cloak(x, true);
            let _ = ShowWindow(x, SW_SHOWNOACTIVATE);
            let x = x.0 as isize;
            std::thread::spawn(move || {
                let x = HWND(x as _);
                let to = GetDC(Some(x));
                let ok = PrintWindow(h(&VIDEO), to, PRINT_WINDOW_FLAGS(2)).as_bool();      // 2 : avec ce que dessine la carte graphique
                ReleaseDC(Some(x), to);
                let _ = shot.send(ok);
            });
        } else { drop(shot) }
        let (mut fixed, mut sized): (Option<isize>, Option<f32>) = (None, None);
        if page || enter { let _ = ready.send(()); }
        let (t, long, mut n, mut there, mut told) = (std::time::Instant::now(), if gone { 0.16 } else if enter { 0.2 } else { 0.26 }, 0, None, page || enter);
        loop {
            let s = t.elapsed().as_secs_f32();
            if there.is_none() && (end.try_recv().is_ok() || s > 0.9) { there = Some(s) }
            // départ franc, arrivée douce
            let x = (s / long).min(1.0);
            let calm = if gone || enter { x } else { (s / 0.07).min(1.0) };
            let new = there.map_or(0.0, |v: f32| ((s - v) / 0.12).clamp(0.0, 1.0));
            if let Show::Film { hole: o, .. } = show {
                if fixed.is_none() && sized.is_none() && taken.try_recv() == Ok(true) { fixed = pure.and_then(|x| DwmRegisterThumbnail(scene, x).ok()) }
                // l'image fixe est affichée depuis un pas : la vidéo peut changer de taille derrière
                else if sized.is_none() && (fixed.is_some() || (x >= 1.0 && s > 0.6)) {
                    sized = Some(s);
                    let _ = SetWindowPos(video, None, o.left, o.top, (o.right - o.left).max(1), (o.bottom - o.top).max(1), SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
                    HOLD.store(false, SeqCst);
                }
            }
            let live_on = match (fixed, sized) { (None, _) => 1.0, (Some(_), None) => 0.0, (Some(_), Some(v)) => ((s - v - 0.09) / 0.07).clamp(0.0, 1.0) };
            draw(1.0 - (1.0 - x).powi(3), calm, new, live_on, fixed);
            let _ = DwmFlush();
            n += 1;
            // l'ancienne interface n'est plus visible : elle peut se refaire
            if !gone && !told && calm >= 1.0 { told = true; let _ = ready.send(()); }
            if x >= 1.0 && (gone || enter || (new >= 1.0 && live_on >= 1.0 && (page || sized.is_some()))) { break }
        }
        if gone { let _ = ready.send(()); let _ = end.recv_timeout(std::time::Duration::from_millis(500)); }
        if !gone { place() }
        cloak(video, false); cloak(ui, false);
        if !gone { let _ = DwmFlush(); let _ = DwmFlush(); }
        for t in [Some(back), Some(live), Some(old), Some(head), Some(foot), Some(face), fixed].into_iter().flatten() { let _ = DwmUnregisterThumbnail(t); }
        for x in [Some(scene), Some(under), pure].into_iter().flatten() { let _ = DestroyWindow(x); }
        if std::env::var_os("RLC_TIME").is_some() { println!("mouvement : départ {set} ms, {n} images, prête à {:.0} ms, vidéo à {:.0} ms, {} ms en tout", there.unwrap_or(0.0) * 1000.0, sized.unwrap_or(0.0) * 1000.0, t.elapsed().as_millis()) }
        SHOWS.fetch_sub(1, SeqCst);
    });
    let _ = wait.recv_timeout(std::time::Duration::from_millis(700));
    act();
    if gone { let _ = done.send(()); return }
    // le temps que l'interface soit peinte à sa nouvelle taille
    std::thread::spawn(move || {
        for _ in 0..5 { std::thread::sleep(std::time::Duration::from_millis(17)); unsafe { let _ = InvalidateRect(Some(h(&UI)), None, false); } }
        let _ = done.send(());
    });
}
/// La fenêtre s'en va (réduite ou fermée) : elle rapetisse un peu en s'effaçant.
pub fn leave(act: impl FnOnce()) {
    let ui = h(&UI);
    if ui.is_invalid() || unsafe { IsIconic(ui).as_bool() } { return act() }
    rest();
    let a = seen();
    let (x, y) = ((a.right - a.left) / 20, (a.bottom - a.top) / 20);
    calm(true);
    film(a, RECT { left: a.left + x, top: a.top + 2 * y, right: a.right - x, bottom: a.bottom }, Show::Leave, act);
    calm(VISIBLE.load(SeqCst));
}
fn run() {
    // un mouvement à la fois : le suivant part quand la vraie fenêtre est revenue
    if MOVING.swap(true, SeqCst) { return }
    rest();
    let Some((to, bare)) = GOAL.lock().unwrap().take() else { return MOVING.store(false, SeqCst) };
    calm(true);
    let ui = h(&UI);
    let a = seen();
    let rect = |r: [i32; 4]| RECT { left: r[0], top: r[1], right: r[2], bottom: r[3] };
    let b = if to.big { monitor(&rect(to.at)).rcWork } else { rect(to.at) };
    let was = INSET.load(SeqCst);
    let video = VISIBLE.load(SeqCst) && CARD.lock().unwrap().is_none();
    let to_hole = hole(b, if bare { 0 } else { 1000 });
    let show = if video { Show::Film { from: picture(hole(a, was)), to: picture(to_hole), bars: (TOP.load(SeqCst) * was / 1000, BOTTOM.load(SeqCst) * was / 1000), hole: to_hole } } else if [a, b].iter().any(|r| r.right - r.left > 3 * (r.bottom - r.top)) { Show::Swap }
        else if HALO.load(SeqCst) { let o = hole(a, was); Show::Halo { from: disc(o), to: disc(to_hole), bars: (TOP.load(SeqCst) * was / 1000, BOTTOM.load(SeqCst) * was / 1000), hole: o } }
        else { Show::Page };
    if video { HOLD.store(true, SeqCst) }
    film(a, b, show, || unsafe {
        INSET.store(if bare { 0 } else { 1000 }, SeqCst);
        if IsZoomed(ui).as_bool() { arrange(b, SW_SHOWNORMAL) }
        paint();      // l'interface apprend d'abord sa nouvelle taille minimale
        let _ = SetWindowPos(ui, None, b.left, b.top, b.right - b.left, b.bottom - b.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        if to.big { arrange(rect(to.at), SW_SHOWMAXIMIZED) }
        follow_up();
        paint();
        paint();
    });
    MOVING.store(false, SeqCst);
    place();
    calm(VISIBLE.load(SeqCst));
    if GOAL.lock().unwrap().is_some() { unsafe { let _ = PostMessageW(Some(ui), GLIDE, WPARAM(0), LPARAM(0)); } }
}
pub fn place() { if !MOVING.load(SeqCst) { follow_up() } }
fn follow_up() {
    if HOLD.load(SeqCst) { return }
    let (ui, v) = (h(&UI), h(&VIDEO));
    if ui.is_invalid() || v.is_invalid() { return }
    unsafe {
        if !VISIBLE.load(SeqCst) || IsIconic(ui).as_bool() || !IsWindowVisible(ui).as_bool() { let _ = ShowWindow(v, SW_HIDE); return }
        let (mut r, mut p) = (RECT::default(), POINT::default());
        let _ = GetClientRect(ui, &mut r);
        let _ = ClientToScreen(ui, &mut p);
        if let Some([x, y, w, h]) = *CARD.lock().unwrap() {
            if w == 0 { let _ = ShowWindow(v, SW_HIDE); return }
            // juste devant l'interface, sans passer devant les autres programmes
            let over = GetWindow(ui, GW_HWNDPREV).unwrap_or_default();
            let top = GetWindowLongW(ui, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            let (after, keep) = if over == v { (HWND_TOP, SWP_NOZORDER) } else if !over.is_invalid() { (over, SWP_SHOWWINDOW) } else if top { (HWND_TOPMOST, SWP_SHOWWINDOW) } else { (HWND_TOP, SWP_SHOWWINDOW) };
            let _ = SetWindowPos(v, Some(after), p.x + x, p.y + y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSENDCHANGING | keep);
            return
        }
        let i = INSET.load(SeqCst);
        let (t, b, s) = (TOP.load(SeqCst) * i / 1000, BOTTOM.load(SeqCst) * i / 1000, SIDE.load(SeqCst) * i / 1000);
        let _ = SetWindowPos(v, Some(ui), p.x + s, p.y + t, (r.right - s).max(1), (r.bottom - t - b).max(1), SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSENDCHANGING);
    }
}
/// Deux doigts sur le pavé tactile arrivent ici comme Ctrl + molette, sans touche Ctrl : seul le message le dit.
pub fn pinch(on: bool) { PINCH.store(on, SeqCst) }
unsafe extern "system" fn follow(hw: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if m == GLIDE { run(); return LRESULT(0) }
    if crate::tray::heard(m, wp, lp) { return LRESULT(0) }
    if m == WM_MOUSEWHEEL && wp.0 & 8 != 0 && PINCH.load(SeqCst) { let n = (wp.0 >> 16 & 0xffff) as i16 as f32 / 120.0; crate::tray::later(move |a| a.lib_zoom(n)); return LRESULT(0) }
    // double-clic sur la barre du haut, ou menu de Windows
    if m == WM_SYSCOMMAND && !FULL.load(SeqCst) && RATIO.load(SeqCst) == 0 && !IsIconic(hw).as_bool() && matches!(wp.0 as u32 & 0xfff0, SC_MAXIMIZE | SC_RESTORE) { zoom(); return LRESULT(0) }
    // retour de la barre des tâches : la fenêtre se repeint cachée, puis arrive en fondu
    if m == WM_SYSCOMMAND && wp.0 as u32 & 0xfff0 == SC_RESTORE && IsIconic(hw).as_bool() {
        rest();
        cloak(hw, true); cloak(h(&VIDEO), true);
        let r = DefSubclassProc(hw, m, wp, lp);
        paint(); paint(); place();
        arrive(3);
        return r
    }
    if m == WM_SYSCOMMAND && wp.0 as u32 & 0xfff0 == SC_MINIMIZE { leave(|| unsafe { let _ = ShowWindow(hw, SW_MINIMIZE); }); return LRESULT(0) }
    if m == WM_NCHITTEST && !FULL.load(SeqCst) {
        let mut r = RECT::default();
        let _ = GetWindowRect(hw, &mut r);
        let (x, y) = ((lp.0 & 0xffff) as i16 as i32 - r.left, ((lp.0 >> 16) & 0xffff) as i16 as i32 - r.top);
        let (w, he, e) = (r.right - r.left, r.bottom - r.top, 6);
        let flat = FLAT.load(SeqCst) > 0 && RATIO.load(SeqCst) > 0;
        if flat && x >= e && x < w - e {
            let (y, side) = (y, |v: i32| if v <= 0 { w + v } else { v });
            return LRESULT(if HOLES.lock().unwrap().iter().any(|o| x >= side(o[0]) && x < side(o[1]) && y >= o[2] && y < o[3]) { HTCLIENT } else { HTCAPTION } as isize);
        }
        if flat { return LRESULT(if x < e { HTLEFT } else { HTRIGHT } as isize) }
        if !IsZoomed(hw).as_bool() {
            let hit = match (x < e, x >= w - e, y < e, y >= he - e) {
                (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT,
                (true, ..) => HTLEFT, (_, true, ..) => HTRIGHT, (_, _, true, _) => HTTOP, (_, _, _, true) => HTBOTTOM, _ => HTCLIENT,
            };
            if hit != HTCLIENT { return LRESULT(hit as isize) }
        }
        if DRAG.load(SeqCst) && y >= TOP.load(SeqCst) && y < he - BOTTOM.load(SeqCst) { return LRESULT(HTCAPTION as isize) }
        return LRESULT(if y < TOP.load(SeqCst) && x > LEFT.load(SeqCst) && x < w - RIGHT.load(SeqCst) { HTCAPTION } else { HTCLIENT } as isize);
    }
    if RATIO.load(SeqCst) > 0 {
        if m == WM_NCLBUTTONDBLCLK { TWICE.store(true, SeqCst); return LRESULT(0) }      // et non « agrandir »
        // la molette arrive aussi là où l'image sert à tirer la fenêtre : on dit d'abord à l'interface où est la souris
        if matches!(m, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
            let mut p = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as i16 as i32 };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hw, &mut p);
            DefSubclassProc(hw, WM_MOUSEMOVE, WPARAM(0), LPARAM(((p.y << 16) | (p.x & 0xffff)) as isize));
        }
        if m == WM_SIZING && FLAT.load(SeqCst) > 0 {
            let (r, low) = (&mut *(lp.0 as *mut RECT), FLAT.load(SeqCst));
            let w = (r.right - r.left).max(low * 7 / 2);
            if wp.0 as u32 == WMSZ_LEFT { r.left = r.right - w } else { r.right = r.left + w }
            r.bottom = r.top + low;
            return LRESULT(1)
        }
        if m == WM_SIZING {
            let (r, q, side) = (&mut *(lp.0 as *mut RECT), RATIO.load(SeqCst) as f32 / 1000.0, wp.0 as u32);
            let w = if matches!(side, WMSZ_TOP | WMSZ_BOTTOM) { (r.bottom - r.top) as f32 * q } else { (r.right - r.left) as f32 }.max(240.0).max(135.0 * q);
            let he = (w / q).round() as i32;
            if matches!(side, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) { r.left = r.right - w as i32 } else { r.right = r.left + w as i32 }
            if matches!(side, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) { r.top = r.bottom - he } else { r.bottom = r.top + he }
            return LRESULT(1)
        }
    }
    let r = DefSubclassProc(hw, m, wp, lp);
    if matches!(m, WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_SIZE) { place() }
    r
}
