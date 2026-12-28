//! Vignettes de la bibliothèque, préparées hors du fil de l'interface à la taille exacte de l'écran, coins arrondis compris.
use crate::art;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};

#[derive(Hash, Eq, PartialEq, Clone)]
pub struct Pic { pub thumb: String, pub name: String, pub audio: bool, pub kind: u8, pub w: u32, pub h: u32, pub r: u32 }      // kind : 0 couverture, 1 fichier abîmé, 2 playlist
/// Photos des genres, toutes du domaine public (voir `setup/licenses/LISEZMOI.txt`).
const GENRES: [(&str, &[u8]); 6] = [("Rap", include_bytes!("../ui/genres/rap.jpg")), ("R&B", include_bytes!("../ui/genres/rnb.jpg")), ("Pop", include_bytes!("../ui/genres/pop.jpg")),
    ("Afro", include_bytes!("../ui/genres/afro.jpg")), ("Trap", include_bytes!("../ui/genres/trap.jpg")), ("Dance", include_bytes!("../ui/genres/dance.jpg"))];
/// Adresse de la photo d'un genre, s'il en a une.
pub fn genre(name: &str) -> Option<String> { GENRES.iter().find(|g| g.0.eq_ignore_ascii_case(name)).map(|g| format!("genre:{}", g.0)) }
fn load(p: &str) -> Option<image::DynamicImage> { match p.strip_prefix("genre:") { Some(n) => image::load_from_memory(GENRES.iter().find(|g| g.0 == n)?.1).ok(), None => crate::vlc::picture(p) } }
type Pixels = SharedPixelBuffer<Rgba8Pixel>;
#[derive(Default)]
struct Desk { todo: Mutex<Vec<Pic>>, wake: Condvar, done: Mutex<Vec<(Pic, Pixels)>> }
pub struct Pics { desk: Arc<Desk>, ready: RefCell<HashMap<Pic, (Option<Image>, u64)>>, turn: Cell<u64> }

impl Pics {
    pub fn new(tell: impl Fn() + Send + Clone + 'static) -> Pics {
        let desk = Arc::new(Desk::default());
        for _ in 0..2 {
            let (d, tell) = (desk.clone(), tell.clone());
            let _ = std::thread::Builder::new().name("images".into()).spawn(move || loop {
                let p = { let mut l = d.todo.lock().unwrap(); loop { if let Some(p) = l.pop() { break p } l = d.wake.wait(l).unwrap() } };
                let px = std::panic::catch_unwind(|| paint(&p)).ok().flatten().unwrap_or_else(|| Pixels::new(1, 1));
                d.done.lock().unwrap().push((p, px));
                tell();
            });
        }
        Pics { desk, ready: Default::default(), turn: Default::default() }
    }
    /// Image prête, ou rien pour l'instant : elle est alors demandée. `soon` : pas encore à l'écran, elle passe après les autres.
    pub fn get(&self, p: Pic, soon: bool) -> Image {
        let mut m = self.ready.borrow_mut();
        let now = self.turn.get() + 1;
        self.turn.set(now);
        if let Some((i, used)) = m.get_mut(&p) {
            *used = now;
            // demandée d'avance et déjà à l'écran : elle passe devant
            if i.is_none() && !soon { let mut l = self.desk.todo.lock().unwrap(); if let Some(k) = l.iter().position(|x| *x == p) { let x = l.remove(k); l.push(x) } }
            return i.clone().unwrap_or_default()
        }
        // trop d'images : seules les plus anciennes partent, jamais celles de l'écran
        if m.len() > 1500 || m.keys().map(|p| p.w as u64 * p.h as u64).sum::<u64>() > 40_000_000 { let mut l: Vec<u64> = m.values().filter(|v| v.0.is_some()).map(|v| v.1).collect(); l.sort_unstable(); if let Some(&old) = l.get(l.len() / 4) { m.retain(|_, v| v.0.is_none() || v.1 > old) } }
        m.insert(p.clone(), (None, now));
        { let mut l = self.desk.todo.lock().unwrap(); if soon { l.insert(0, p) } else { l.push(p) } }
        self.desk.wake.notify_one();
        Image::default()
    }
    /// L'image si elle est déjà prête, sans la demander.
    pub fn peek(&self, p: &Pic) -> Option<Image> { self.ready.borrow().get(p).and_then(|x| x.0.clone()) }
    /// Range ce qui vient d'être fini ; vrai s'il y a du nouveau.
    pub fn collect(&self) -> bool {
        let l = std::mem::take(&mut *self.desk.done.lock().unwrap());
        for (p, px) in &l { let now = self.turn.get(); self.ready.borrow_mut().insert(p.clone(), (Some(Image::from_rgba8_premultiplied(px.clone())), now)); }
        !l.is_empty()
    }
}
fn paint(p: &Pic) -> Option<Pixels> {
    if p.kind == 0 && !p.thumb.is_empty() { if let Some(i) = photo(p) { return Some(i) } }
    let (svg, ground) = match p.kind { 1 => (include_str!("../ui/icons/broken.svg").to_string(), 0x161a20), 2 => (include_str!("../ui/icons/cover_playlist.svg").to_string(), 0x0a1f2b), _ => art::cover(&p.name, p.audio) };
    let (bw, bh) = if p.kind == 2 || (p.kind == 0 && p.audio) { (200.0f32, 200.0f32) } else { (316.0, 178.0) };
    let (w, h) = (p.w as f32, p.h as f32);
    let k = (w / bw).max(h / bh);
    let s = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}"><clipPath id="zz"><rect width="{w}" height="{h}" rx="{r}"/></clipPath><g clip-path="url(#zz)"><rect width="{w}" height="{h}" fill="#{ground:06x}"/><g transform="translate({} {}) scale({k})">{}</g></g></svg>"##,
        (w - bw * k) / 2.0, (h - bh * k) / 2.0, svg.split_once('>')?.1.strip_suffix("</svg>")?, r = p.r);
    let tree = resvg::usvg::Tree::from_str(&s, &Default::default()).ok()?;
    let mut map = resvg::tiny_skia::Pixmap::new(p.w, p.h)?;
    resvg::render(&tree, Default::default(), &mut map.as_mut());
    Some(Pixels::clone_from_slice(map.data(), p.w, p.h))
}
fn photo(p: &Pic) -> Option<Pixels> {
    let fit = |s: &str, w, h| Some(load(s)?.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgb8());
    let l: Vec<&str> = p.thumb.split('\n').collect();
    let i = if l.len() < 4 { fit(l[0], p.w, p.h)? } else {
        // quatre images en carré
        let (a, b, mut all) = (p.w / 2, p.h / 2, image::RgbImage::new(p.w, p.h));
        for (k, s) in l[..4].iter().enumerate() {
            let (x, y) = (if k % 2 == 0 { 0 } else { a }, if k < 2 { 0 } else { b });
            image::imageops::replace(&mut all, &fit(s, if x == 0 { a } else { p.w - a }, if y == 0 { b } else { p.h - b })?, x as i64, y as i64);
        }
        all
    };
    let (w, h, r) = (p.w as f32, p.h as f32, p.r as f32);
    let mut out = Vec::with_capacity((p.w * p.h * 4) as usize);
    for (x, y, c) in i.enumerate_pixels() {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let (dx, dy) = ((r - x).max(x - (w - r)).max(0.0), (r - y).max(y - (h - r)).max(0.0));
        let a = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
        out.extend(c.0.iter().map(|v| (*v as f32 * a) as u8));
        out.push((a * 255.0) as u8);
    }
    Some(Pixels::clone_from_slice(&out, p.w, p.h))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paints_every_kind() {
        for kind in 0..3 { for audio in [false, true] {
            let i = paint(&Pic { thumb: String::new(), name: "a".into(), audio, kind, w: 100, h: 60, r: 12 }).unwrap();
            assert_eq!(i.as_slice()[0].a, 0);           // coin arrondi
            assert_eq!(i.as_slice()[3050].a, 255);
        } }
    }
}
