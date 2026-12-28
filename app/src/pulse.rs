//! Halo de la musique : ce que le son fait à chaque instant, et les images qui en dépendent.
use crate::art;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::time::Instant;

/// Mesures par seconde.
pub const FPS: f32 = 30.0;
/// Dessins d'avance pour un fichier sans pochette, du plus calme au plus ouvert.
pub const STEPS: usize = 16;
pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;

/// Pour chaque trentième de seconde : force des basses, force du reste, de 0 à 1.
pub fn analyse(s: &[f32], rate: f32) -> Vec<[f32; 2]> {
    let n = (rate / FPS) as usize;
    if n == 0 || s.len() < n { return vec![] }
    let k = 1.0 - (-std::f32::consts::TAU * 130.0 / rate).exp();
    let (mut a, mut b) = (0.0, 0.0);
    let raw: Vec<[f32; 2]> = s.chunks_exact(n).map(|c| {
        let (mut l, mut h) = (0.0, 0.0);
        for x in c { a += (x - a) * k; b += (a - b) * k; l += b * b; h += (x - a) * (x - a) }
        [(l / n as f32).sqrt(), (h / n as f32).sqrt()]
    }).collect();
    let top = |i: usize| { let mut v: Vec<f32> = raw.iter().map(|r| r[i]).collect(); v.sort_by(f32::total_cmp); v[(v.len() - 1) * 97 / 100] };
    let (tl, th) = (top(0), top(1));
    // un morceau presque sans basses ne doit pas trembler
    let (tl, th) = (tl.max(th * 0.25).max(1.0), th.max(tl * 0.25).max(1.0));
    let (mut slow, mut low, mut mid) = (0.0f32, 0.0f32, 0.0f32);
    raw.iter().map(|r| {
        let (l, m) = ((r[0] / tl).min(1.0).powf(0.8), (r[1] / th).min(1.0).powf(0.8));
        slow += (l - slow) * 0.05;
        let hit = (l * 0.45 + (l - slow) * 1.2).clamp(0.0, 1.0);
        low = if hit > low { low + (hit - low) * 0.75 } else { low * 0.87 };
        mid += (m - mid) * 0.3;
        [low, mid]
    }).collect()
}

/// VLC ne donne l'heure que quelques fois par seconde : on avance entre deux.
#[derive(Default)]
pub struct Clock { said: i64, at: Option<Instant>, now: f64 }
impl Clock {
    pub fn follow(&mut self, said: i64, speed: f64) -> f64 {
        let t = Instant::now();
        self.now += self.at.map_or(0.0, |a| (t - a).as_secs_f64() * 1000.0) * speed;
        if self.at.is_none() || (said != self.said && (said as f64 - self.now).abs() > 400.0) { self.now = said as f64 }
        else if said != self.said { self.now += (said as f64 - self.now) * 0.15 }
        (self.said, self.at) = (said, Some(t));
        self.now
    }
    pub fn stop(&mut self) { self.at = None }
}
pub fn at(p: &[[f32; 2]], ms: f64) -> [f32; 2] {
    let x = (ms / 1000.0 * FPS as f64).max(0.0);
    let (i, f) = (x as usize, x.fract() as f32);
    let (a, b) = (p.get(i).copied().unwrap_or_default(), p.get(i + 1).copied().unwrap_or_default());
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
}

/// Lumière autour de l'image : la même, floue et plus vive. Renvoie aussi un fond sombre de la même teinte.
pub fn glow(i: &image::RgbaImage, gain: f32) -> (Pixels, u32) {
    let small = image::imageops::thumbnail(i, 60, 60);
    let mut c = image::RgbaImage::new(100, 100);
    image::imageops::overlay(&mut c, &small, 20, 20);
    for p in c.pixels_mut() { let a = p[3] as u32; for k in 0..3 { p[k] = (p[k] as u32 * a / 255) as u8 } }
    let c = image::imageops::blur(&c, 8.6);
    let (mut sum, mut all) = ([0.0f32; 3], 1.0f32);
    for p in small.pixels() { let a = p[3] as f32 / 255.0; all += a; for k in 0..3 { sum[k] += p[k] as f32 * a } }
    let dark = sum.iter().fold(0u32, |v, s| (v << 8) | (s / all * 0.24) as u32);
    let mut out = Pixels::new(100, 100);
    for (o, p) in out.make_mut_slice().iter_mut().zip(c.pixels()) {
        let g = (p[0] as f32 + p[1] as f32 + p[2] as f32) / 3.0;
        let a = (p[3] as f32 * gain).min(255.0);
        let v = |k: usize| ((g + (p[k] as f32 - g) * 1.3) * gain).clamp(0.0, a) as u8;
        *o = Rgba8Pixel::new(v(0), v(1), v(2), a as u8);
    }
    (out, dark)
}
/// Pochette aux coins arrondis d'avance : l'arrondir à chaque image coûterait trop cher.
pub fn sleeve(i: &image::DynamicImage) -> Pixels {
    let i = if i.width().max(i.height()) > 720 { i.resize(720, 720, image::imageops::FilterType::Triangle) } else { i.clone() }.to_rgba8();
    let (w, h) = i.dimensions();
    let r = w.max(h) as f32 * 0.03;
    let mut out = Pixels::new(w, h);
    for (o, (x, y, p)) in out.make_mut_slice().iter_mut().zip(i.enumerate_pixels()) {
        let far = |v: u32, n: u32| (r - v.min(n - 1 - v) as f32 - 0.5).max(0.0);
        let a = p[3] as f32 / 255.0 * (r - far(x, w).hypot(far(y, h)) + 0.5).clamp(0.0, 1.0);
        *o = Rgba8Pixel::new((p[0] as f32 * a) as u8, (p[1] as f32 * a) as u8, (p[2] as f32 * a) as u8, (a * 255.0) as u8);
    }
    out
}
/// La pochette en grand derrière l'autre : floue et très sombre. Un grain léger évite les marches entre deux teintes.
pub fn backdrop(i: &image::DynamicImage) -> slint::SharedPixelBuffer<slint::Rgb8Pixel> {
    const DARK: f32 = 0.2;
    let small = image::imageops::blur(&i.thumbnail(200, 200).to_rgb8(), 3.5);
    let (w, h) = (small.width() * 4, small.height() * 4);
    let mut big = image::imageops::resize(&small, w, h, image::imageops::FilterType::Triangle);
    let mut z = 0x9e3779b97f4a7c15u64;
    for v in big.iter_mut() { z ^= z << 13; z ^= z >> 7; z ^= z << 17; *v = (*v as f32 * DARK + (z >> 40) as f32 / (1u64 << 24) as f32) as u8 }
    slint::SharedPixelBuffer::clone_from_slice(big.as_raw(), w, h)
}
/// Le dessin propre au fichier, de plus en plus ouvert.
pub fn rings(name: &str) -> Vec<Pixels> {
    (0..STEPS).filter_map(|i| {
        let tree = resvg::usvg::Tree::from_str(&art::ring(name, i as f32 / (STEPS - 1) as f32, false).0, &Default::default()).ok()?;
        let mut map = resvg::tiny_skia::Pixmap::new(560, 560)?;
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(2.8, 2.8).pre_scale(200.0 / tree.size().width(), 200.0 / tree.size().height()), &mut map.as_mut());
        let mut b = Pixels::new(560, 560);
        b.make_mut_bytes().copy_from_slice(map.data());
        Some(b)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn beats_are_felt() {
        // un coup de basse deux fois par seconde
        let s: Vec<f32> = (0..32000).map(|i| { let t = i as f32 / 4000.0; let u = t % 0.5; (t * 60.0 * std::f32::consts::TAU).sin() * 9000.0 * (-u * 14.0).exp() }).collect();
        let p = analyse(&s, 4000.0);
        let mean = |f: fn(f32) -> bool| { let v: Vec<f32> = p.iter().enumerate().skip(60).filter(|(i, _)| f((*i as f32 / FPS) % 0.5)).map(|(_, x)| x[0]).collect(); v.iter().sum::<f32>() / v.len() as f32 };
        assert!(mean(|u| u > 0.05 && u < 0.15) > 2.0 * mean(|u| u > 0.4), "{} {}", mean(|u| u > 0.05 && u < 0.15), mean(|u| u > 0.4));
        assert!(analyse(&vec![0.0; 8000], 4000.0).iter().all(|x| x[0] == 0.0 && x[1] == 0.0));
    }
}
