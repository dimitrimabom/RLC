//! Fichiers .ts : ils n'ont pas de table des images. On cherche nous-mêmes l'image complète la plus proche, sinon l'écran reste vide jusqu'à la suivante.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

pub fn is(p: &str) -> bool { let p = p.to_lowercase(); [".ts", ".m2ts", ".mts"].iter().any(|e| p.ends_with(e)) }
const STEP: u64 = 1 << 20;
const TURN: i64 = (1i64 << 33) / 90;        // l'horloge du fichier repart de zéro toutes les 26 heures
struct Ts { f: File, size: u64, unit: u64, off: usize, first: i64 }
/// Ce qu'un morceau contient : l'heure, ou une image complète et son heure.
enum Hit { Clock(i64), Key(i64) }

impl Ts {
    fn open(p: &str) -> Option<Ts> {
        let mut f = File::open(p).ok()?;
        let size = f.metadata().ok()?.len();
        let mut b = [0u8; 192 * 4];
        f.read_exact(&mut b).ok()?;
        let (unit, off) = if (0..4).all(|i| b[i * 188] == 0x47) { (188, 0) } else if (0..4).all(|i| b[i * 192 + 4] == 0x47) { (192, 4) } else { return None };
        let mut t = Ts { f, size, unit, off, first: 0 };
        t.first = t.clock(0)?;
        Some(t)
    }
    fn read(&mut self, at: u64, n: u64) -> Vec<u8> {
        let mut b = vec![];
        if self.f.seek(SeekFrom::Start(at / self.unit * self.unit)).is_ok() { let _ = (&mut self.f).take(n / self.unit * self.unit).read_to_end(&mut b); }
        b
    }
    fn scan(&self, b: &[u8]) -> Vec<Hit> {
        let (mut out, mut now, mut early) = (vec![], None, 0);
        for p in b.chunks_exact(self.unit as usize).map(|p| &p[self.off..]) {
            if p[0] != 0x47 { continue }
            let (start, extra, body) = (p[1] & 0x40 != 0, p[3] & 0x20 != 0, p[3] & 0x10 != 0);
            let (long, flags) = if extra { (p[4] as usize + 1, if p[4] > 0 { p[5] } else { 0 }) } else { (0, 0) };
            if flags & 0x10 != 0 && long >= 8 {
                let c = ((p[6] as i64) << 25 | (p[7] as i64) << 17 | (p[8] as i64) << 9 | (p[9] as i64) << 1 | (p[10] as i64) >> 7) / 90;
                let c = (c - self.first).rem_euclid(TURN);
                for _ in 0..std::mem::take(&mut early) { out.push(Hit::Key(c)) }
                now = Some(c); out.push(Hit::Clock(c));
            }
            let q = p.get(4 + long..188).unwrap_or(&[]);
            if !start || !body || q.len() < 9 || q[..3] != [0, 0, 1] || q[3] & 0xf0 != 0xe0 { continue }
            // le début d'une image complète : annoncé par le fichier, ou reconnu à ses réglages (H.264, H.265, MPEG-2)
            let es = q.get(9 + q[8] as usize..).unwrap_or(&[]);
            let sets = es.windows(5).any(|w| w[..3] == [0, 0, 1] && (w[3] & 0x9f == 7 || w[3] == 0xb3 || (matches!(w[3], 0x40 | 0x42) && w[4] == 1)));
            if flags & 0x40 != 0 || sets { match now { Some(c) => out.push(Hit::Key(c)), None => early += 1 } }
        }
        out
    }
    fn clock(&mut self, at: u64) -> Option<i64> { let b = self.read(at, STEP / 2); self.scan(&b).iter().find_map(|h| if let Hit::Clock(c) = h { Some(*c) } else { None }) }
    /// Les images complètes juste avant et juste après cet instant.
    fn near(&mut self, to: i64) -> (Option<i64>, Option<i64>) {
        let (mut lo, mut hi) = (0, self.size);
        while hi - lo > STEP / 2 { let mid = lo + (hi - lo) / 2; match self.clock(mid) { Some(c) if c <= to => lo = mid, _ => hi = mid } }
        let (mut before, mut after) = (None, None);
        let keys = |t: &mut Ts, at: u64| { let b = t.read(at, STEP); t.scan(&b).into_iter().filter_map(|h| if let Hit::Key(c) = h { Some(c) } else { None }).collect::<Vec<_>>() };
        for i in 0..24 {
            for c in keys(self, lo + i * STEP) { if c <= to { before = Some(c) } else if after.is_none() { after = Some(c) } }
            if after.is_some() || lo + (i + 1) * STEP >= self.size { break }
        }
        let mut at = lo;
        for _ in 0..24 { if before.is_some() || at == 0 { break } at = at.saturating_sub(STEP); before = keys(self, at).into_iter().filter(|c| *c <= to).last() }
        (before, after)
    }
}
/// Où se poser vraiment pour aller à `to`. `from` : où l'on est, pour qu'avancer avance toujours ; -1 si rien ne joue.
pub fn land(p: &str, from: i64, to: i64) -> i64 {
    if to <= 0 { return to }
    let Some((before, after)) = Ts::open(p).map(|mut t| t.near(to)) else { return to };
    match before { Some(b) if from >= 0 && to > from && b <= from + 1000 => after.unwrap_or(to), Some(b) => b, None => to }
}
#[cfg(test)]
mod tests {
    /// RLC_TS : un fichier dont les images complètes tombent toutes les quatre secondes.
    #[test]
    fn lands() {
        let Ok(p) = std::env::var("RLC_TS") else { return };
        let l: Vec<i64> = [(-1, 9000), (-1, 3000), (9000, 14000), (8100, 11000), (15000, 10000), (-1, 19500)].iter().map(|(a, b)| super::land(&p, *a, *b)).collect();
        println!("{l:?}");
        for (g, w) in l.iter().zip([8000, 0, 12000, 12000, 8000, 16000]) { assert!((g - w).abs() < 700, "{g} au lieu de {w}") }
    }
}
