//! Le réseau de la lecture partagée : trouver RLC sur le Wi-Fi, prêter le fichier ouvert, garder une ligne ouverte avec chaque appareil. Le reste est dans `cast.rs`.
use crate::tray::later;
use serde_json::{json, Value};
use std::collections::hash_map::RandomState;
use std::fs::File;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Error, Read, Result, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicU32, Ordering::SeqCst}, mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const TV: u16 = 8770;       // l'appareil qui reçoit : commandes (TCP) et recherche (UDP)
const HERE: u16 = 8772;     // ce PC : le fichier prêté et les lignes ouvertes
const CALL: &[u8] = b"RLC?1";

#[derive(Clone, Debug, PartialEq)]
pub struct Device { pub name: String, pub ip: Ipv4Addr, pub tv: bool }

/// Un mot que personne ne peut deviner (les clés de `RandomState` viennent du système).
pub fn secret() -> String { (0..4).map(|i| { let mut h = RandomState::new().build_hasher(); h.write_u32(i); format!("{:016x}", h.finish()) }).collect() }
/// L'adresse de ce PC sur le réseau : celle par laquelle il sortirait. Rien n'est envoyé.
fn own() -> Option<Ipv4Addr> { let s = UdpSocket::bind("0.0.0.0:0").ok()?; s.connect("8.8.8.8:80").ok()?; match s.local_addr().ok()?.ip() { IpAddr::V4(i) => Some(i), _ => None } }

/// Appelle tout le monde sur le Wi-Fi ; si personne ne répond (certaines box bloquent l'appel), frappe à chaque adresse.
pub fn find() -> Vec<Device> {
    let Some(me) = own() else { return vec![] };
    let mut l = call(me).unwrap_or_default();
    if l.is_empty() { l = knock(me) }
    l.sort_by(|a, b| a.name.cmp(&b.name));
    l.dedup_by(|a, b| a.ip == b.ip);
    l
}
fn call(me: Ipv4Addr) -> Result<Vec<Device>> {
    let s = UdpSocket::bind((me, 0))?;
    s.set_broadcast(true)?;
    let [a, b, c, _] = me.octets();
    let (mut l, end, mut buf) = (vec![], Instant::now() + Duration::from_millis(900), [0u8; 256]);
    for to in [Ipv4Addr::BROADCAST, Ipv4Addr::new(a, b, c, 255)] { let _ = s.send_to(CALL, (to, TV)); }
    while let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
        s.set_read_timeout(Some(left))?;
        let Ok((n, SocketAddr::V4(from))) = s.recv_from(&mut buf) else { continue };
        if let Some(name) = std::str::from_utf8(&buf[..n]).ok().and_then(|t| t.strip_prefix("RLC!1 ")) { let (name, kind) = name.split_once('\t').unwrap_or((name, "tv")); l.push(Device { name: tidy(name), ip: *from.ip(), tv: kind == "tv" }) }
    }
    Ok(l)
}
fn knock(me: Ipv4Addr) -> Vec<Device> {
    let [a, b, c, d] = me.octets();
    let (tx, rx) = mpsc::channel();
    for i in (1..255).filter(|i| *i != d) {
        let (tx, ip) = (tx.clone(), Ipv4Addr::new(a, b, c, i));
        std::thread::spawn(move || { if let Ok((200, v)) = ask(ip, TV, "GET", "/hello", "", 600, 1500) { if let Some(n) = v["rlc"].as_str() { let _ = tx.send(Device { name: tidy(n), ip, tv: v["tv"].as_bool().unwrap_or(true) }); } } });
    }
    drop(tx);
    rx.iter().collect()
}
fn tidy(n: &str) -> String { n.chars().filter(|c| !c.is_control()).take(40).collect() }

/// Une demande et sa réponse en JSON.
fn ask(ip: Ipv4Addr, port: u16, verb: &str, path: &str, body: &str, open: u64, wait: u64) -> Result<(u16, Value)> {
    let mut s = TcpStream::connect_timeout(&(ip, port).into(), Duration::from_millis(open))?;
    s.set_read_timeout(Some(Duration::from_millis(wait)))?;
    write!(s, "{verb} {path} HTTP/1.1\r\nHost: {ip}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
    let mut t = vec![];
    s.take(65536).read_to_end(&mut t)?;
    let t = String::from_utf8_lossy(&t);
    let code = t.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or(Error::other("réponse illisible"))?;
    Ok((code, t.split_once("\r\n\r\n").and_then(|(_, b)| serde_json::from_str(b).ok()).unwrap_or(Value::Null)))
}

/// Le fichier prêté, un seul à la fois, derrière un mot secret : rien d'autre du disque n'est visible.
/// Le dernier champ : l'image de la musique, un fichier ou le nom d'où tirer le dessin.
pub type Art = std::result::Result<PathBuf, String>;
static LENT: Mutex<Option<(String, PathBuf, Art)>> = Mutex::new(None);
/// Les pochettes de la file envoyée : numéro du titre, image ou nom, musique ou non.
pub static THUMBS: Mutex<std::collections::BTreeMap<u32, (Art, bool)>> = Mutex::new(std::collections::BTreeMap::new());
static PORT: OnceLock<u16> = OnceLock::new();
/// Les appareils invités : leur mot secret, et la seule adresse d'où il vaut.
static GUESTS: Mutex<Vec<(String, Ipv4Addr)>> = Mutex::new(vec![]);
fn open() -> Result<u16> {
    Ok(match PORT.get() { Some(p) => *p, None => {
        let l = TcpListener::bind(("0.0.0.0", HERE)).or_else(|_| TcpListener::bind(("0.0.0.0", 0)))?;
        let port = l.local_addr()?.port();
        std::thread::spawn(move || for s in l.incoming().flatten() { std::thread::spawn(move || { let _ = serve(s); }); });
        *PORT.get_or_init(|| port)
    } })
}
pub fn invite(ip: Ipv4Addr) -> Result<(u16, String)> { let (port, key) = (open()?, secret()); GUESTS.lock().unwrap().push((key.clone(), ip)); Ok((port, key)) }
pub fn forget(key: &str) { GUESTS.lock().unwrap().retain(|g| g.0 != key) }
pub fn unlend() { *LENT.lock().unwrap() = None }
pub fn lend(p: &Path, art: Art) -> Result<(u16, String)> {
    let port = open()?;
    let word = secret();
    *LENT.lock().unwrap() = Some((word.clone(), p.into(), art));
    Ok((port, word))
}
/// La pochette trouvée en ouvrant le fichier remplace le dessin.
pub fn dress(p: PathBuf) { if let Some(l) = LENT.lock().unwrap().as_mut() { l.2 = Ok(p) } }
/// « bytes=10- », « bytes=10-20 » ou « bytes=-5 » : premier et dernier octets.
fn range(h: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = h.trim().strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (a, b) = match (a, b) { ("", n) => (size.saturating_sub(n.parse().ok()?), last), (a, "") => (a.parse().ok()?, last), (a, b) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(last)) };
    (a <= b).then_some((a, b))
}
fn serve(mut s: TcpStream) -> Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(60)))?;
    let mut r = BufReader::new(s.try_clone()?);
    loop {
        let (mut first, mut want) = (String::new(), None);
        if (&mut r).take(4096).read_line(&mut first)? == 0 { return Ok(()) }
        loop {
            let mut l = String::new();
            if (&mut r).take(4096).read_line(&mut l)? == 0 || l.trim().is_empty() { break }
            if let Some((k, v)) = l.split_once(':') { if k.eq_ignore_ascii_case("range") { want = Some(v.to_string()) } }
        }
        let mut w = first.split(' ');
        let (verb, path) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
        let word = path.trim_start_matches('/').split('/').next().unwrap_or("");
        if verb == "GET" && path.ends_with("/sync") {
            let from = s.peer_addr()?.ip();
            if GUESTS.lock().unwrap().iter().any(|g| g.0 == word && IpAddr::V4(g.1) == from) { return sync(s, r, word.to_string()) }
        }
        // les petites pochettes de la file, et d'elle seule
        if verb == "GET" && path.contains("/thumb/") {
            let from = s.peer_addr()?.ip();
            let known = GUESTS.lock().unwrap().iter().any(|g| g.0 == word && IpAddr::V4(g.1) == from);
            let id = path.rsplit('/').next().and_then(|i| i.parse::<u32>().ok());
            let art = id.filter(|_| known).and_then(|i| THUMBS.lock().unwrap().get(&i).cloned());
            let b = art.and_then(|(a, audio)| crate::pulse::thumb(&a, audio)).unwrap_or_default();
            write!(s, "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", if b.is_empty() { "404 Not Found" } else { "200 OK" }, b.len())?;
            return s.write_all(&b)
        }
        if verb == "GET" && path.contains("/art") {
            let art = LENT.lock().unwrap().as_ref().filter(|l| l.0 == word).map(|l| l.2.clone());
            let b = match art { Some(a) => crate::pulse::part(&a, path.rsplit('/').next().unwrap_or("")), None => None }.unwrap_or_default();
            write!(s, "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", if b.is_empty() { "404 Not Found" } else { "200 OK" }, b.len())?;
            return s.write_all(&b)
        }
        let file = LENT.lock().unwrap().as_ref().filter(|l| l.0 == word).map(|l| l.1.clone()).filter(|_| matches!(verb, "GET" | "HEAD"));
        let Some(mut f) = file.and_then(|p| File::open(p).ok()) else { return s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n") };
        let size = f.metadata()?.len();
        let part = want.as_deref().map(|h| range(h, size));
        if part == Some(None) { write!(s, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\n\r\n")?; continue }
        let (a, n) = part.flatten().map_or((0, size), |(a, b)| (a, b - a + 1));
        write!(s, "HTTP/1.1 {}\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Length: {n}\r\n", if part.is_some() { "206 Partial Content" } else { "200 OK" })?;
        if part.is_some() { write!(s, "Content-Range: bytes {a}-{}/{size}\r\n", a + n - 1)? }
        s.write_all(b"\r\n")?;
        if verb != "GET" { continue }
        f.seek(SeekFrom::Start(a))?;
        let (mut left, mut buf) = (n, vec![0u8; 1 << 18]);
        while left > 0 {
            let k = f.read(&mut buf[..left.min(1 << 18) as usize])?;
            if k == 0 || s.write_all(&buf[..k]).is_err() { break }
            left -= k as u64;
        }
        if left > 0 { return Ok(()) }
    }
}

/// La ligne ouverte avec un appareil : une phrase JSON par ligne, dans les deux sens.
fn sync(mut s: TcpStream, mut r: BufReader<TcpStream>, key: String) -> Result<()> {
    static LINES: AtomicU32 = AtomicU32::new(1);
    let conn = LINES.fetch_add(1, SeqCst);
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(12)))?;      // l'appareil parle toutes les 3 s : un silence est une panne
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n")?;
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || { for l in rx { if s.write_all((l + "\n").as_bytes()).is_err() { break } } let _ = s.shutdown(std::net::Shutdown::Both); });
    let k = key.clone();
    later(move |a| a.cast_in(&k, conn, tx));
    loop {
        let mut l = String::new();
        if !matches!((&mut r).take(8192).read_line(&mut l), Ok(n) if n > 0) { break }
        if let Ok(v) = serde_json::from_str::<Value>(&l) { let k = key.clone(); later(move |a| a.cast_said(&k, &v)) }
    }
    later(move |a| a.cast_out(&key, conn));
    Ok(())
}

pub enum Sent { Playing, Refused, Old, Silent }
/// Invite l'appareil. Il peut demander l'accord de la personne : on attend jusqu'à 45 s.
pub fn join(to: Ipv4Addr, who: (&str, &str), port: u16, key: &str) -> Sent {
    match ask(to, TV, "POST", "/join", &json!({ "id": who.0, "from": who.1, "port": port, "key": key }).to_string(), 3000, 45000) { Ok((200, _)) => Sent::Playing, Ok((403, _)) => Sent::Refused, Ok((404, _)) => Sent::Old, _ => Sent::Silent }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn get(port: u16, path: &str, range: &str) -> (String, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\n{range}Connection: close\r\n\r\n").unwrap();
        s.shutdown(std::net::Shutdown::Write).unwrap();
        let mut b = vec![]; s.read_to_end(&mut b).unwrap();
        let i = b.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (String::from_utf8_lossy(&b[..i]).into(), b[i + 4..].to_vec())
    }
    #[test]
    fn ranges() {
        assert_eq!((range("bytes=10-", 100), range("bytes=10-20", 100), range("bytes=-5", 100)), (Some((10, 99)), Some((10, 20)), Some((95, 99))));
        assert_eq!((range("bytes=90-500", 100), range("bytes=100-", 100), range("bytes=0-", 0), range("x", 9)), (Some((90, 99)), None, None, None));
    }
    /// Une fausse télé reçoit l'invitation, ouvre sa ligne, puis va chercher un morceau du fichier.
    #[test]
    fn a_file_reaches_the_tv() {
        let p = std::env::temp_dir().join("rlc-lien-essai.mkv");
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&p, &data).unwrap();
        let tv = TcpListener::bind(("127.0.0.1", TV)).unwrap();
        let t = std::thread::spawn(move || {
            let (mut s, _) = tv.accept().unwrap();
            let mut b = [0u8; 4096]; let mut got = String::new();
            while !got.ends_with('}') { let n = s.read(&mut b).unwrap(); got += &String::from_utf8_lossy(&b[..n]) }
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
            serde_json::from_str::<Value>(got.split_once("\r\n\r\n").unwrap().1).unwrap()
        });
        let (port, key) = invite(Ipv4Addr::LOCALHOST).unwrap();
        assert!(matches!(join(Ipv4Addr::LOCALHOST, ("id", "PC"), port, &key), Sent::Playing));
        let v = t.join().unwrap();
        assert_eq!((v["port"].as_u64(), v["key"].as_str()), (Some(port as u64), Some(key.as_str())));
        assert!(get(port, &format!("/{key}/sync"), "").0.starts_with("HTTP/1.1 200"));
        assert!(get(port, "/devine/sync", "").0.starts_with("HTTP/1.1 404"));
        forget(&key);
        assert!(get(port, &format!("/{key}/sync"), "").0.starts_with("HTTP/1.1 404"));
        let (port, word) = lend(&p, Err("essai".into())).unwrap();
        let path = format!("/{word}/v.mkv");
        let (h, b) = get(port, &path, "Range: bytes=1000-200999\r\n");
        assert!(h.starts_with("HTTP/1.1 206") && h.contains("bytes 1000-200999/300000"));
        assert_eq!(b, data[1000..201000]);
        assert_eq!(get(port, &path, "").1, data);
        assert!(get(port, "/devine/v.mkv", "").0.starts_with("HTTP/1.1 404"));
        let (h, b) = get(port, &format!("/{word}/art"), "");
        assert!(h.starts_with("HTTP/1.1 200") && b.starts_with(b"\x89PNG"));
        unlend();
        assert!(get(port, &path, "").0.starts_with("HTTP/1.1 404"));
        let _ = std::fs::remove_file(p);
    }
}
