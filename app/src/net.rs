//! Adresses réseau : les reconnaître, les nommer, et lire les listes .m3u qu'elles désignent.
pub use crate::sys::{browse, fetch};

pub fn url(p: &str) -> bool { p.split_once("://").is_some_and(|(s, r)| s.len() > 1 && !r.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))) }
/// Une ligne tapée : une adresse complète, ou « www.site.com/film.mp4 » à laquelle il manque le début.
pub fn typed(t: &str) -> Option<String> {
    let t = t.trim();
    if url(t) { let s = t.split("://").next().unwrap_or("").to_lowercase(); return (s != "file").then(|| t.to_string()) }
    let site = t.split('/').next().unwrap_or("");
    (!t.contains([' ', '\\']) && site.contains('.') && !site.starts_with('.') && !site.ends_with('.') && !t.contains("://")).then(|| format!("https://{t}"))
}
pub fn host(p: &str) -> String { p.split("://").nth(1).unwrap_or(p).split(['/', '?']).next().unwrap_or("").rsplit('@').next().unwrap_or("").trim_start_matches("www.").to_string() }
fn plain(s: &str) -> String {
    let b = s.as_bytes();
    let (mut o, mut i) = (vec![], 0);
    while i < b.len() {
        match (b[i], b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) { (b'%', Some(c)) => { o.push(c); i += 3 } (c, _) => { o.push(c); i += 1 } }
    }
    String::from_utf8_lossy(&o).into_owned()
}
fn path(p: &str) -> &str { p.split(['?', '#']).next().unwrap_or(p) }
pub fn name(p: &str) -> String { let r = path(p).split("://").nth(1).unwrap_or(p).trim_end_matches('/'); match r.rsplit_once('/') { Some((_, n)) => plain(n), None => host(p) } }
/// Extension du fichier visé, sans les paramètres de l'adresse.
pub fn ends(p: &str, l: &[&str]) -> bool { let n = path(p).to_lowercase(); l.iter().any(|e| n.ends_with(&format!(".{e}"))) }

fn join(from: &str, p: &str) -> String {
    let Some((s, r)) = path(from).split_once("://") else { return p.into() };
    if let Some(p) = p.strip_prefix("//") { return format!("{s}://{p}") }
    let site = r.split('/').next().unwrap_or(r);
    if p.starts_with('/') { return format!("{s}://{site}{p}") }
    format!("{s}://{}/{p}", r.rsplit_once('/').map_or(site, |x| x.0))
}
/// (adresse, titre) de chaque ligne. Seules des adresses sortent : une liste du réseau ne désigne pas un fichier du PC.
fn parse(text: &str, from: &str) -> Vec<(String, String)> {
    let (mut out, mut title) = (vec![], String::new());
    for l in text.lines().map(|l| l.trim().trim_start_matches('\u{feff}')) {
        if l.to_uppercase().starts_with("#EXTINF") { title = l.split_once(',').map_or("", |x| x.1).trim().into() }
        else if !l.is_empty() && !l.starts_with('#') { let p = if l.contains("://") { l.to_string() } else { join(from, l) }; if typed(&p).is_some() { out.push((p, std::mem::take(&mut title))) } title.clear() }
    }
    out
}
/// Une liste .m3u donne ses éléments ; tout le reste, direct compris, est rendu tel quel.
pub fn expand(p: &str) -> Vec<(String, String)> {
    let one = || vec![(p.to_string(), String::new())];
    if !ends(p, &["m3u", "m3u8"]) { return one() }
    let Some(b) = fetch(p, 8_000_000) else { return one() };
    let t = String::from_utf8_lossy(&b);
    if t.contains("#EXT-X-") || t.trim_start_matches('\u{feff}').trim_start().starts_with('<') { return one() }        // direct découpé en morceaux, que VLC sait lire, ou page web
    let l = parse(&t, p);
    if l.is_empty() { one() } else { l }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Vraie liste servie par une adresse : `RLC_M3U`.
    #[test]
    fn reads_a_list() {
        let Ok(p) = std::env::var("RLC_M3U") else { return };
        let l = expand(&p);
        println!("{l:?}");
        assert!(l.len() > 1 && !l[0].1.is_empty());
        assert_eq!(expand(&p.replace(".m3u", "-absent.m3u")).len(), 1);
    }
    #[test]
    fn addresses() {
        assert!(url("rtsp://a/b") && !url(r"C:\a\b.mp4") && !url("C://a"));
        assert_eq!(typed(" www.a.com/f.mp4 ").as_deref(), Some("https://www.a.com/f.mp4"));
        assert!(typed("bonjour").is_none() && typed("file:///C:/a.mp4").is_none());
        assert_eq!((name("https://www.a.com/x/Mon%20film.mp4?k=1").as_str(), name("http://radio.fr:8000/").as_str(), host("https://www.a.com/x").as_str()), ("Mon film.mp4", "radio.fr:8000", "a.com"));
        assert_eq!(parse("#EXTM3U\n#EXTINF:-1,Une\nun.mp3\n/deux.mp3\nfile:///C:/x.mp3\n", "http://s.fr/l/a.m3u"), [("http://s.fr/l/un.mp3".into(), "Une".into()), ("http://s.fr/deux.mp3".into(), String::new())]);
    }
}
