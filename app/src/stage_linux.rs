//! La fenêtre sous Linux. VLC remet ses images à l'interface, qui les peint elle-même : il n'y a qu'une fenêtre,
//! et c'est le bureau qui l'anime. Mêmes fonctions que `stage.rs`.
use slint::winit_030::{winit, WinitWindowAccessor};
use crate::film::{self, Film, Painter};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};
use winit::{dpi::{PhysicalPosition, PhysicalSize}, event::{ElementState, MouseButton, WindowEvent}, window::{CursorIcon, Fullscreen, ResizeDirection, Window}};

/// Place d'une fenêtre : sa taille normale, et si elle est agrandie.
#[derive(Clone, Copy, Debug)]
pub struct Spot { pub at: [i32; 4], pub big: bool }

#[derive(Default)]
struct Here {
    full: Cell<bool>, ratio: Cell<f32>, flat: Cell<i32>, holes: Cell<[[i32; 4]; 3]>, drag: Cell<bool>, twice: Cell<bool>, over: Cell<bool>, bars: Cell<[i32; 4]>,
    mouse: Cell<(i32, i32)>, edge: Cell<bool>, press: Cell<Option<Instant>>, tidy: slint::Timer, normal: Cell<Option<[i32; 4]>>, goal: RefCell<Option<Spot>>,
    /// Certains bureaux comptent une bordure invisible : l'écart entre la place demandée et la place obtenue.
    shift: Cell<(i32, i32)>,
    want: Cell<Option<[i32; 4]>>,
}
thread_local! { static ME: Here = Here::default(); }
fn me<R>(f: impl FnOnce(&Here) -> R) -> R { ME.with(f) }
fn win<R>(f: impl FnOnce(&Window) -> R) -> Option<R> {
    let ui = crate::HERE.with(|h| h.borrow().as_ref().map(|a| a.ui()))?;
    ui.window().with_winit_window(f)
}

// --- les images ---
static ASKED: AtomicBool = AtomicBool::new(false);
thread_local! { static PAINTER: RefCell<Painter> = RefCell::default(); }
/// Une image de VLC est prête : la fenêtre se redessine et la prend au passage. En retard, seule la dernière compte.
pub fn frame(f: Film) {
    film::give(f);
    if ASKED.swap(true, SeqCst) { return }
    let sent = slint::invoke_from_event_loop(|| {
        ASKED.store(false, SeqCst);
        crate::HERE.with(|h| if let Some(a) = &*h.borrow() { a.ui().window().request_redraw() });
    });
    if sent.is_err() { ASKED.store(false, SeqCst) }
}
/// À brancher avant d'ouvrir la fenêtre.
pub fn paint(ui: &crate::Main) {
    let weak = ui.as_weak();
    let _ = ui.window().set_rendering_notifier(move |state, api| {
        let Some(ui) = weak.upgrade() else { return };
        let (k, s) = (ui.window().scale_factor(), ui.window().size());
        let room = if ui.get_lib_open() && !ui.get_mini() { ((ui.get_card_w() * k) as u32, (ui.get_card_h() * k) as u32) } else if ui.get_pic_wide() > 0.0 { (u32::MAX, u32::MAX) } else { (s.width, s.height) };
        if let Some(i) = PAINTER.with(|p| p.borrow_mut().step(state, api, room)) { ui.set_frame(i) }
    });
}
pub fn show(on: bool) { if !on { film::drop_all(); PAINTER.with(|p| p.borrow_mut().clear()); crate::HERE.with(|h| if let Some(a) = &*h.borrow() { a.ui().set_frame(Default::default()) }) } }

// --- ce que l'interface fait seule ici ---
pub fn card(_: Option<[i32; 4]>) {}
pub fn hit() -> bool { false }
pub fn video() -> isize { 0 }
pub fn create() { crate::HERE.with(|h| if let Some(a) = &*h.borrow() { a.ui().set_inner(true) }) }
pub fn side(_: i32) {}
pub fn shape(_: f32) {}
pub fn halo(_: bool) {}
pub fn busy() -> bool { false }
pub fn veil() {}
pub fn unveil() {}
pub fn arrive(_: usize) {}
pub fn rest() {}
pub fn leave(act: impl FnOnce()) { act() }

// --- la fenêtre ---
pub fn attach(_: isize) {}
pub fn sizes(top: i32, bottom: i32, left: i32, right: i32) { me(|m| m.bars.set([top, bottom, left, right])) }
pub fn ratio(r: f32) { me(|m| m.ratio.set(r)) }
pub fn flat(tall: i32, holes: [[i32; 4]; 3]) { me(|m| { m.flat.set(tall); m.holes.set(holes) }) }
/// La petite fenêtre se tire par l'image.
pub fn drag(on: bool) { me(|m| m.drag.set(on)) }
/// Double-clic sur l'image de la petite fenêtre.
pub fn twice() -> bool { me(|m| m.twice.replace(false)) }
pub fn over() -> bool { me(|m| m.over.get()) }
pub fn full(on: bool) { me(|m| m.full.set(on)) }
/// Surface de l'écran : gauche, haut, droite, bas. Linux ne dit pas où est la barre du bureau : on lui laisse une marge en bas.
pub fn desk() -> (i32, i32, i32, i32) {
    win(|w| w.current_monitor().map(|m| { let (p, s) = (m.position(), m.size()); (p.x, p.y, p.x + s.width as i32, p.y + s.height as i32 - (48.0 * m.scale_factor()) as i32) })).flatten().unwrap_or((0, 0, 1920, 1032))
}
fn now(w: &Window) -> [i32; 4] { let (p, s) = (w.inner_position().unwrap_or_default(), w.inner_size()); [p.x, p.y, p.x + s.width as i32, p.y + s.height as i32] }
/// Place actuelle. Agrandie ou en plein écran, c'est la dernière place normale qui compte.
pub fn spot() -> Spot {
    if let Some(s) = me(|m| *m.goal.borrow()) { return s }
    win(|w| { let big = w.is_maximized(); let at = now(w); Spot { at: if big { me(|m| m.normal.get()).unwrap_or(at) } else { at }, big } }).unwrap_or(Spot { at: [0, 0, 1280, 720], big: false })
}
/// Le bureau applique la taille minimale, ou quitte le plein écran, après coup : la place est redemandée si elle n'a pas tenu.
fn hold(at: [i32; 4]) {
    me(|m| m.want.set(Some(at)));
    for ms in [80, 230, 400, 650, 900] { slint::Timer::single_shot(Duration::from_millis(ms), move || {
        if me(|m| m.full.get() || m.want.get() != Some(at)) { return }
        win(|w| {
            let is = now(w);
            if w.fullscreen().is_some() || w.is_maximized() || is == at { return }
            let (dx, dy) = (at[0] - is[0], at[1] - is[1]);
            if ms > 200 && (dx, dy) != (0, 0) && dx.abs().max(dy.abs()) < 120 { me(|m| { let s = m.shift.get(); m.shift.set((s.0 + dx, s.1 + dy)) }) }
            put(w, at)
        });
    }) }
}
fn put(w: &Window, [x, y, r, b]: [i32; 4]) {
    let _ = w.request_inner_size(PhysicalSize::new((r - x).max(1) as u32, (b - y).max(1) as u32));
    let (dx, dy) = me(|m| m.shift.get());
    w.set_outer_position(PhysicalPosition::new(x + dx, y + dy));
}
pub fn screen() -> Spot { spot() }
pub fn glide(to: Spot, _: bool) {
    let full = me(|m| m.full.get());
    // la fenêtre change au tour suivant : d'ici là, on répond déjà la nouvelle place
    me(|m| *m.goal.borrow_mut() = Some(to));
    win(|w| {
        if full { return w.set_fullscreen(Some(Fullscreen::Borderless(None))) }
        if w.fullscreen().is_some() { w.set_fullscreen(None); if to.big { w.set_maximized(true) } return }
        if to.big { return w.set_maximized(true) }
        w.set_maximized(false);
        put(w, to.at);
    });
    if !full && !to.big { hold(to.at) }
}
pub fn minimize() { win(|w| w.set_minimized(true)); }
/// Ramène devant une fenêtre réduite.
pub fn wake() { win(|w| { w.set_minimized(false); w.focus_window() }); }
/// Agrandit la fenêtre, ou lui rend sa taille.
pub fn zoom() { me(|m| m.want.set(None)); win(|w| w.set_maximized(!w.is_maximized())); }
pub fn center(size: Option<(i32, i32)>) {
    let at = win(|w| {
        let m = w.current_monitor()?;
        let (p, s, old) = (m.position(), m.size(), w.inner_size());
        let (iw, ih) = size.unwrap_or((old.width as i32, old.height as i32));
        let (iw, ih) = (iw.min(s.width as i32), ih.min(s.height as i32));
        let (x, y) = (p.x + (s.width as i32 - iw) / 2, p.y + (s.height as i32 - ih) / 2);
        let at = [x, y, x + iw, y + ih];
        put(w, at);
        Some(at)
    }).flatten();
    if let Some(at) = at { hold(at) }
}

// --- la souris ---
enum Zone { Inside, Bar, Edge(ResizeDirection) }
fn zone(w: &Window, x: i32, y: i32) -> Zone {
    me(|m| {
        if m.full.get() { return Zone::Inside }
        let (s, [top, bottom, left, right], e) = (w.inner_size(), m.bars.get(), (6.0 * w.scale_factor()) as i32);
        let (wide, tall) = (s.width as i32, s.height as i32);
        if m.flat.get() > 0 && m.ratio.get() > 0.0 {
            if x < e { return Zone::Edge(ResizeDirection::West) }
            if x >= wide - e { return Zone::Edge(ResizeDirection::East) }
            let at = |v: i32| if v <= 0 { wide + v } else { v };
            return if m.holes.get().iter().any(|o| x >= at(o[0]) && x < at(o[1]) && y >= o[2] && y < o[3]) { Zone::Inside } else { Zone::Bar }
        }
        if !w.is_maximized() {
            use ResizeDirection::*;
            let hit = match (x < e, x >= wide - e, y < e, y >= tall - e) {
                (true, _, true, _) => Some(NorthWest), (_, true, true, _) => Some(NorthEast), (true, _, _, true) => Some(SouthWest), (_, true, _, true) => Some(SouthEast),
                (true, ..) => Some(West), (_, true, ..) => Some(East), (_, _, true, _) => Some(North), (_, _, _, true) => Some(South), _ => None,
            };
            if let Some(d) = hit { return Zone::Edge(d) }
        }
        if (m.drag.get() && y >= top && y < tall - bottom) || (y < top && x > left && x < wide - right) { Zone::Bar } else { Zone::Inside }
    })
}
/// Avant l'interface : les bords et la barre du haut servent à la fenêtre. Vrai si l'événement s'arrête là.
pub fn event(e: &WindowEvent) -> bool {
    match e {
        WindowEvent::CursorMoved { position: p, .. } => {
            let at = (p.x as i32, p.y as i32);
            me(|m| { m.mouse.set(at); m.over.set(true) });
            win(|w| match zone(w, at.0, at.1) {
                Zone::Edge(d) => { w.set_cursor(CursorIcon::from(d)); me(|m| m.edge.set(true)); true }
                _ => { if me(|m| m.edge.replace(false)) { w.set_cursor(CursorIcon::Default) } false }
            }).unwrap_or(false)
        }
        WindowEvent::CursorLeft { .. } => { me(|m| m.over.set(false)); false }
        WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
            let (x, y) = me(|m| m.mouse.get());
            me(|m| m.want.set(None));       // la personne reprend la main
            win(|w| match zone(w, x, y) {
                Zone::Edge(d) => { let _ = w.drag_resize_window(d); true }
                Zone::Bar => {
                    let again = me(|m| m.press.replace(Some(Instant::now()))).is_some_and(|t| t.elapsed() < Duration::from_millis(400));
                    if !again { let _ = w.drag_window(); return true }
                    me(|m| m.press.set(None));
                    if me(|m| m.ratio.get()) > 0.0 { me(|m| m.twice.set(true)) } else { w.set_maximized(!w.is_maximized()) }
                    true
                }
                Zone::Inside => false,
            }).unwrap_or(false)
        }
        WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
            win(|w| if !w.is_maximized() && w.fullscreen().is_none() && me(|m| m.ratio.get()) == 0.0 { me(|m| m.normal.set(Some(now(w)))) });
            // petite fenêtre : la forme de l'image, une fois le geste fini
            if me(|m| m.ratio.get()) > 0.0 { me(|m| m.tidy.start(slint::TimerMode::SingleShot, Duration::from_millis(180), tidy)) }
            false
        }
        _ => false,
    }
}
fn tidy() {
    win(|w| me(|m| {
        let (r, s, low) = (m.ratio.get(), w.inner_size(), m.flat.get());
        if r <= 0.0 { return }
        let tall = if low > 0 { low as u32 } else { (s.width as f32 / r).round() as u32 };
        if tall.abs_diff(s.height) > 1 { let _ = w.request_inner_size(PhysicalSize::new(s.width, tall)); }
    }));
}
/// Sous Linux, Ctrl + molette arrive par l'interface.
pub fn pinch(_: bool) {}
pub fn pump(_: usize) {}
