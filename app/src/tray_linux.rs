//! Petite icône dans la zone des icônes du bureau (norme StatusNotifierItem). Le bureau dessine lui-même l'icône et son menu.
//! Sans cette zone, comme sous GNOME sans extension, il ne se passe rien : RLC garde son icône normale.
use crate::Main;
use slint::winit_030::WinitWindowAccessor;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, StructureBuilder, Value};

thread_local! { static LINE: RefCell<Option<zbus::blocking::Connection>> = const { RefCell::new(None) }; }
/// Change à chaque passage : une réponse en retard ne rallume pas une icône éteinte.
static TURN: AtomicU32 = AtomicU32::new(0);
pub fn later(f: impl FnOnce(&std::rc::Rc<crate::App>) + Send + 'static) { let _ = slint::invoke_from_event_loop(|| { let a = crate::HERE.with(|h| h.borrow().clone()); if let Some(a) = a { f(&a) } }); }
fn act(k: &'static str) { later(move |a| a.tray_act(k)) }

struct Item;
#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)] fn category(&self) -> &str { "ApplicationStatus" }
    #[zbus(property)] fn id(&self) -> &str { "rlc" }
    #[zbus(property)] fn title(&self) -> &str { "RLC" }
    #[zbus(property)] fn status(&self) -> &str { "Active" }
    #[zbus(property)] fn window_id(&self) -> i32 { 0 }
    #[zbus(property)] fn icon_name(&self) -> &str { "rlc" }
    #[zbus(property)] fn icon_theme_path(&self) -> &str { "" }
    #[zbus(property)] fn item_is_menu(&self) -> bool { false }
    #[zbus(property)] fn menu(&self) -> ObjectPath<'_> { ObjectPath::from_static_str_unchecked("/MenuBar") }
    fn activate(&self, _x: i32, _y: i32) { act("big") }
    fn secondary_activate(&self, _x: i32, _y: i32) { act("play") }
    fn context_menu(&self, _x: i32, _y: i32) {}
    fn scroll(&self, _delta: i32, _way: &str) {}
}

type Props = HashMap<String, OwnedValue>;
type Node = (i32, Props, Vec<OwnedValue>);
struct Menu { fr: bool }
impl Menu {
    /// Numéro, action, texte ; sans action, un trait.
    fn rows(&self) -> [(i32, &'static str, &'static str); 6] {
        let l = |f, e| if self.fr { f } else { e };
        [(1, "play", l("Lecture ou pause", "Play or pause")), (2, "next", l("Fichier suivant", "Next file")), (3, "", ""), (4, "big", l("Rouvrir en grand", "Back to the full window")), (5, "", ""), (6, "quit", l("Quitter RLC", "Quit RLC"))]
    }
    fn props(&self, id: i32) -> Props {
        let own = |v: Value<'_>| v.try_to_owned().ok();
        let l: Vec<(&str, Option<OwnedValue>)> = match self.rows().iter().find(|r| r.0 == id) {
            Some((_, "", _)) => vec![("type", own("separator".into()))],
            Some((_, _, t)) => vec![("label", own((*t).into())), ("enabled", own(true.into())), ("visible", own(true.into()))],
            None => vec![("children-display", own("submenu".into()))],
        };
        l.into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))).collect()
    }
}
#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)] fn version(&self) -> u32 { 3 }
    #[zbus(property)] fn status(&self) -> &str { "normal" }
    #[zbus(property)] fn text_direction(&self) -> &str { "ltr" }
    #[zbus(property)] fn icon_theme_path(&self) -> Vec<String> { vec![] }
    fn get_layout(&self, parent: i32, depth: i32, _names: Vec<String>) -> (u32, Node) {
        let kids = if parent != 0 || depth == 0 { vec![] } else {
            self.rows().iter().filter_map(|r| {
                let s = StructureBuilder::new().add_field(r.0).add_field(self.props(r.0)).add_field(Vec::<OwnedValue>::new()).build().ok()?;
                Value::from(s).try_to_owned().ok()
            }).collect()
        };
        (1, (parent, self.props(parent), kids))
    }
    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Props)> {
        let ids = if ids.is_empty() { (0..=6).collect() } else { ids };
        ids.into_iter().map(|i| (i, self.props(i))).collect()
    }
    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<OwnedValue> { self.props(id).remove(name).ok_or_else(|| zbus::fdo::Error::InvalidArgs(name.into())) }
    fn event(&self, id: i32, kind: &str, _data: Value<'_>, _time: u32) { if kind == "clicked" { if let Some(r) = self.rows().iter().find(|r| r.0 == id && !r.1.is_empty()) { act(r.1) } } }
    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> { for (id, kind, _, _) in events { if kind == "clicked" { if let Some(r) = self.rows().iter().find(|r| r.0 == id && !r.1.is_empty()) { act(r.1) } } } vec![] }
    fn about_to_show(&self, _id: i32) -> bool { false }
    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) { (vec![], vec![]) }
    #[zbus(signal)] async fn layout_updated(e: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

/// Pose l'icône ; rien si le bureau n'a pas de place pour elle.
fn hang(fr: bool) -> Option<zbus::blocking::Connection> {
    let (to, at) = ("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher");
    let c = zbus::blocking::connection::Builder::session().ok()?.serve_at("/StatusNotifierItem", Item).ok()?.serve_at("/MenuBar", Menu { fr }).ok()?.build().ok()?;
    let there: bool = zbus::blocking::Proxy::new(&c, to, at, to).ok()?.get_property("IsStatusNotifierHostRegistered").ok()?;
    if !there { return None }
    let me = c.unique_name()?.to_string();
    c.call_method(Some(to), at, Some(to), "RegisterStatusNotifierItem", &(me,)).ok()?;
    Some(c)
}
pub fn on(ui: &Main) {
    let (turn, fr) = (TURN.fetch_add(1, SeqCst) + 1, ui.global::<crate::T>().get_fr());
    let weak = ui.as_weak();
    // le bureau peut mettre du temps à répondre : jamais sur le fil de l'interface
    std::thread::spawn(move || {
        let Some(c) = hang(fr) else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| if TURN.load(SeqCst) == turn { LINE.with(|l| *l.borrow_mut() = Some(c)); bar(&ui, false) });
    });
}
pub fn off(ui: &Main) {
    TURN.fetch_add(1, SeqCst);
    if let Some(c) = LINE.with(|l| l.borrow_mut().take()) { bar(ui, true); std::thread::spawn(move || { let _ = c.close(); }); }
}
/// Demande au bureau de montrer ou non la fenêtre dans sa barre des tâches ; il reste libre de refuser.
fn bar(ui: &Main, there: bool) {
    let Some(id) = ui.window().with_winit_window(|w| u64::from(w.id()) as u32) else { return };
    if std::env::var_os("WAYLAND_DISPLAY").is_some() { return }
    std::thread::spawn(move || {
        use x11rb::{connection::Connection, protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask}, wrapper::ConnectionExt as _};
        let go = || -> Result<(), Box<dyn std::error::Error>> {
            let (c, n) = x11rb::connect(None)?;
            let root = c.setup().roots[n].root;
            let atom = |s: &str| -> Result<u32, Box<dyn std::error::Error>> { Ok(c.intern_atom(false, s.as_bytes())?.reply()?.atom) };
            let e = ClientMessageEvent::new(32, id, atom("_NET_WM_STATE")?, [!there as u32, atom("_NET_WM_STATE_SKIP_TASKBAR")?, 0, 1, 0]);
            c.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, e)?;
            c.sync()?;
            Ok(())
        };
        let _ = go();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Type;
    #[test]
    fn menu_as_the_desktop_reads_it() {
        let m = Menu { fr: true };
        let (_, (id, _, kids)) = m.get_layout(0, -1, vec![]);
        assert_eq!((id, kids.len(), Node::SIGNATURE.to_string().as_str()), (0, 6, "(ia{sv}av)"));
        assert!(kids.iter().all(|k| k.value_signature().to_string() == "(ia{sv}av)"));
        assert!(m.props(3).contains_key("type") && m.props(4).contains_key("label"));
    }
    /// Avec un faux bureau : l'icône s'annonce, et son menu se lit de l'extérieur. Demande une session D-Bus.
    #[test]
    #[ignore]
    fn hangs_on_a_desktop() {
        struct Desk(std::sync::mpsc::Sender<String>);
        #[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
        impl Desk {
            #[zbus(property)] fn is_status_notifier_host_registered(&self) -> bool { true }
            fn register_status_notifier_item(&self, name: String) { let _ = self.0.send(name); }
        }
        assert!(hang(true).is_none());      // pas de zone d'icônes : rien
        let (tx, rx) = std::sync::mpsc::channel();
        let desk = zbus::blocking::connection::Builder::session().unwrap().name("org.kde.StatusNotifierWatcher").unwrap().serve_at("/StatusNotifierWatcher", Desk(tx)).unwrap().build().unwrap();
        let c = hang(true).unwrap();
        let name = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        let item = zbus::blocking::Proxy::new(&desk, name.as_str(), "/StatusNotifierItem", "org.kde.StatusNotifierItem").unwrap();
        assert_eq!(item.get_property::<String>("IconName").unwrap(), "rlc");
        let m = desk.call_method(Some(name.as_str()), "/MenuBar", Some("com.canonical.dbusmenu"), "GetLayout", &(0i32, -1i32, Vec::<String>::new())).unwrap();
        assert_eq!(m.body().deserialize::<(u32, Node)>().unwrap().1.2.len(), 6);
        drop(c);
    }
}
