//! Bibliothèque : dossiers suivis, fichiers, progression, playlists, épingles. Gardée dans `library.json`.
use crate::{natural, net::url, store, vlc::Vlc, AUDIO, VIDEO};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use crate::sys::{self, SEP};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Media {
    pub name: String, pub dir: String, pub audio: bool, pub size: u64, pub mtime: i64, pub added: i64,
    pub dur: i64, pub pos: i64, pub last: i64, pub seen: bool,          // durées en ms, dates en secondes
    pub thumb: String, pub read: bool,                                  // image ; déjà analysé
    pub title: String, pub artist: String, pub album: String, pub genre: String, pub track: u32,
    pub out: bool,                                                      // lu, mais hors de la bibliothèque
}
impl Media {
    pub fn watched(&self) -> bool { self.seen || (self.dur > 0 && self.pos as f64 / self.dur as f64 >= 0.85) }
    pub fn label(&self) -> String {
        if !self.audio { return self.name.clone() }
        if self.title.is_empty() { return Path::new(&self.name).file_stem().unwrap_or_default().to_string_lossy().into_owned() }
        self.title.clone()
    }
}
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct List { pub id: u32, pub name: String, pub items: Vec<String> }
impl List { /// Rien que des adresses.
    pub fn net(&self) -> bool { !self.items.is_empty() && self.items.iter().all(|p| url(p)) } }
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Data {
    pub folders: BTreeSet<String>, pub files: BTreeSet<String>, pub media: BTreeMap<String, Media>,
    pub titles: BTreeMap<String, String>,                              // noms donnés aux adresses
    pub lists: Vec<List>, pub pins: Vec<String>, pub visits: BTreeMap<String, (u32, i64)>,
    pub look: u32,                                                      // façon de lire les fichiers : si elle change, on relit ce qui en dépend
}
pub struct Library { data: Mutex<Data>, pub stamp: AtomicU64, pub scanning: AtomicBool, again: AtomicBool, dirty: AtomicBool, pub busy: AtomicBool, pub new: bool }

pub fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }
pub fn base(p: &str) -> String { if url(p) { return crate::net::name(p) } let t = p.trim_end_matches(SEP); t.rsplit(SEP).next().filter(|s| !s.is_empty()).unwrap_or(t).to_string() }
pub fn parent(p: &str) -> String { if url(p) { return crate::net::host(p) } Path::new(p).parent().map_or(String::new(), |d| d.to_string_lossy().into_owned()) }
fn head(d: &str) -> String { format!("{}{SEP}", d.trim_end_matches(SEP)) }
pub fn inside(p: &str, d: &str) -> bool { p == d || p.starts_with(&head(d)) }
/// Playlist des favoris, comme dans l'ancienne version : une playlist ordinaire, à ce nom.
pub const FAVS: &str = "Favorites";
pub fn shown(name: &str, fr: bool) -> String { if name == FAVS && fr { "Favoris".into() } else { name.into() } }
pub fn thumbs() -> PathBuf { store::dir().join("thumbs") }
/// Nom d'image propre à un chemin.
pub fn thumb_of(p: &str) -> PathBuf { thumbs().join(format!("{:016x}.jpg", p.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)))) }

impl Data {
    /// Ajoute le dossier Musique du système, s'il existe et n'est pas déjà suivi.
    pub fn add_music(&mut self) { let m = sys::music(); if Path::new(&m).is_dir() && !self.folders.iter().any(|r| inside(&m, r)) { self.folders.insert(m); } }
    /// Met des lieux dans la colonne de gauche ; combien sont nouveaux.
    pub fn pin(&mut self, l: Vec<String>) -> usize { let n = self.pins.len(); for p in l { if !self.pins.contains(&p) { self.pins.push(p) } } self.pins.len() - n }
    pub fn favorite(&self, p: &str) -> bool { self.lists.iter().any(|l| l.name == FAVS && l.items.iter().any(|x| x == p)) }
    /// Ajoute aux favoris ou retire ; vrai s'il y est maintenant.
    pub fn toggle_favorite(&mut self, p: &str) -> bool {
        let on = !self.favorite(p);
        if !self.lists.iter().any(|l| l.name == FAVS) { let id = self.lists.iter().map(|l| l.id).max().unwrap_or(0) + 1; self.lists.push(List { id, name: FAVS.into(), items: vec![] }) }
        for l in self.lists.iter_mut().filter(|l| l.name == FAVS) { l.items.retain(|x| x != p) }
        if on { if let Some(l) = self.lists.iter_mut().find(|l| l.name == FAVS) { l.items.push(p.into()) } }
        on
    }
}
impl Library {
    pub fn load() -> Arc<Library> {
        let f = std::fs::read(store::dir().join("library.json"));
        let new = f.is_err();
        let data = f.ok().and_then(|b| match serde_json::from_slice(&b) { Ok(d) => Some(d), Err(_) => { let _ = std::fs::copy(store::dir().join("library.json"), store::dir().join("library-abime.json")); None } }).unwrap_or_default();
        let mut data: Data = data;
        // jusqu'à la 0.5.1, des pochettes étaient manquées : ces morceaux sont relus une fois
        let old = data.look < 1;
        if old { data.look = 1; for m in data.media.values_mut() { if m.audio && m.thumb.is_empty() { m.read = false } } }
        // et le dossier Musique du système n'était jamais ajouté ; une seule fois : s'il est retiré ensuite, il ne revient pas
        if old && !data.folders.is_empty() { data.add_music() }
        Arc::new(Library { data: Mutex::new(data), stamp: AtomicU64::new(1), scanning: false.into(), again: false.into(), dirty: old.into(), busy: false.into(), new })
    }
    pub fn read(&self) -> MutexGuard<'_, Data> { self.data.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn edit<R>(&self, f: impl FnOnce(&mut Data) -> R) -> R { let r = f(&mut self.read()); self.dirty.store(true, SeqCst); self.stamp.fetch_add(1, SeqCst); r }
    /// Écrit sur le disque s'il y a du nouveau.
    pub fn save(&self) {
        if !self.dirty.swap(false, SeqCst) { return }
        let b = serde_json::to_vec(&*self.read()).unwrap_or_default();
        let _ = std::fs::create_dir_all(store::dir());
        let tmp = store::dir().join("library.tmp");
        if std::fs::write(&tmp, b).is_ok() { let _ = std::fs::rename(tmp, store::dir().join("library.json")); }
    }
    pub fn add(self: &Arc<Self>, paths: &[PathBuf]) -> usize {
        self.edit(|d| { let mut n = 0; for p in paths {
            let s = p.to_string_lossy().into_owned();
            if p.is_dir() { n += d.folders.insert(s) as usize } else if !d.media.get(&s).is_some_and(|m| !m.out) { n += d.files.insert(s) as usize }
        } n })
    }
    /// Fichiers mis dans la bibliothèque et dans la colonne de gauche, visibles tout de suite.
    pub fn pin_files(self: &Arc<Self>, l: &[PathBuf]) -> usize {
        let l: Vec<PathBuf> = l.iter().filter(|p| crate::is(p, &VIDEO) || crate::is(p, &AUDIO)).cloned().collect();
        self.add(&l);
        self.edit(|d| {
            for p in &l { let s = p.to_string_lossy().into_owned(); d.media.entry(s.clone()).or_insert_with(|| Media { name: base(&s), dir: parent(&s), audio: crate::is(p, &AUDIO), added: now(), ..Default::default() }).out = false }
            d.pin(l.iter().map(|p| format!("file:{}", p.display())).collect())
        })
    }
    /// Même chose pour un dossier. Celui qui n'a que de la musique s'ouvre côté musique.
    pub fn pin_folder(self: &Arc<Self>, f: &Path) -> usize {
        let s = f.to_string_lossy().into_owned();
        if !self.read().folders.iter().any(|r| inside(&s, r)) { self.add(&[f.into()]); }
        let (mut todo, mut song, mut seen) = (vec![f.to_path_buf()], false, 0);
        let film = 'look: {
            while let Some(d) = todo.pop() { for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                seen += 1;
                if seen > 5000 { break 'look false }
                if e.file_type().is_ok_and(|t| t.is_dir()) { todo.push(p) } else if crate::is(&p, &VIDEO) { break 'look true } else if crate::is(&p, &AUDIO) { song = true }
            } }
            false
        };
        self.edit(|d| d.pin(vec![format!("{}:{s}", if song && !film { "sdir" } else { "dir" })]))
    }
    pub fn remove_folder(&self, f: &str) {
        self.edit(|d| {
            d.folders.remove(f);
            let (roots, files) = (d.folders.clone(), d.files.clone());
            let kept = |p: &str| files.contains(p) || roots.iter().any(|r| inside(p, r));
            d.media.retain(|p, m| m.out || kept(p));
            d.pins.retain(|p| { let (k, v) = split(p); k == "pl" || kept(v) });
        })
    }
    /// Relit les dossiers, puis les étiquettes et images des nouveaux fichiers, dans un fil à part.
    pub fn scan(self: &Arc<Self>, vlc: Arc<Vlc>) {
        self.again.store(true, SeqCst);
        if self.scanning.swap(true, SeqCst) { return }
        let l = self.clone();
        std::thread::spawn(move || {
            sys::gentle();
            while l.again.swap(false, SeqCst) { l.walk(); l.study(&vlc); }
            l.scanning.store(false, SeqCst);
            l.stamp.fetch_add(1, SeqCst);
        });
    }
    fn walk(&self) {
        let (roots, files) = { let d = self.read(); (d.folders.clone(), d.files.clone()) };
        let (mut found, mut lost): (Vec<(String, std::fs::Metadata)>, Vec<String>) = (vec![], vec![]);
        let mut todo: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
        let hidden = |m: &std::fs::Metadata, n: &str| n.starts_with('.') || sys::hidden(m);
        while let Some(dir) = todo.pop() {
            let Ok(l) = std::fs::read_dir(&dir) else { lost.push(dir.to_string_lossy().into_owned()); continue };      // disque débranché : on garde ce qu'on en sait
            for e in l.flatten() {
                let (Ok(m), n) = (e.metadata(), e.file_name().to_string_lossy().into_owned()) else { continue };
                if hidden(&m, &n) || n.contains(".part.") || m.file_type().is_symlink() { continue }
                let p = e.path();
                if m.is_dir() { todo.push(p) } else if crate::is(&p, &VIDEO) || crate::is(&p, &AUDIO) { found.push((p.to_string_lossy().into_owned(), m)) }
            }
        }
        for f in &files { match std::fs::metadata(f) { Ok(m) => found.push((f.clone(), m)), Err(_) => if !Path::new(&parent(f)).is_dir() { lost.push(f.clone()) } } }
        let t = now();
        self.edit(|d| {
            let seen: HashSet<&String> = found.iter().map(|f| &f.0).collect();
            d.media.retain(|p, m| m.out || seen.contains(p) || lost.iter().any(|l| inside(p, l)));
            for (p, m) in &found {
                let e = d.media.entry(p.clone()).or_default();
                let (size, time) = (m.len(), sys::changed(m));
                if e.size != size || e.mtime != time { if e.size != 0 { e.read = false } e.size = size; e.mtime = time }
                if e.added == 0 { e.added = t }
                (e.name, e.dir, e.audio, e.out) = (base(p), parent(p), crate::is(Path::new(p), &AUDIO), false);
            }
        });
    }
    fn study(&self, vlc: &Vlc) {
        let mut todo: Vec<(String, bool)> = self.read().media.iter().filter(|(_, m)| !m.read && !m.out).map(|(p, m)| (p.clone(), m.audio)).collect();
        todo.sort_by_key(|t| t.1);
        let _ = std::fs::create_dir_all(thumbs());
        for (p, audio) in todo {
            while self.busy.load(SeqCst) { if self.again.load(SeqCst) { return } std::thread::sleep(std::time::Duration::from_millis(400)) }     // une vidéo joue : elle passe d'abord
            if self.again.load(SeqCst) { return }
            // fichier resté en ligne (OneDrive) : le lire le ferait télécharger
            if std::fs::metadata(&p).map_or(true, |m| sys::away(&m)) { continue }
            let t = std::time::Instant::now();
            let i = vlc.probe(&p, audio);
            let to = thumb_of(&p);
            let image = i.image.is_some_and(|m| m.save_with_format(&to, image::ImageFormat::Jpeg).is_ok());
            self.edit(|d| if let Some(m) = d.media.get_mut(&p) {
                m.read = true;
                if i.dur > 0 { m.dur = i.dur }
                m.thumb = if image { to.to_string_lossy().into_owned() } else { String::new() };
                [m.title, m.artist, m.album, m.genre] = i.tags;
                m.track = i.track;
            });
            // Linux : tout passe par le processeur, on le laisse souffler entre deux fichiers
            if cfg!(not(windows)) { std::thread::sleep((t.elapsed() * 3).min(std::time::Duration::from_millis(1500))) }
        }
    }
    /// Retient où on en est dans un fichier.
    pub fn played(&self, p: &str, pos: i64, dur: i64, ended: bool, history: bool, remember: bool) {
        if !history && !remember { return }
        self.edit(|d| {
            let (known, title) = (d.media.contains_key(p), d.titles.get(p).cloned());
            let m = d.media.entry(p.into()).or_default();
            if !known { (m.name, m.dir, m.audio, m.out) = (base(p), parent(p), crate::is(Path::new(p), &AUDIO), true) }
            if !known { if let Some(t) = title { m.name = t } }
            if dur > 0 { m.dur = dur }
            if remember { m.pos = if ended { 0 } else { pos }; if ended { m.seen = true } }
            if history { m.last = now() }
        });
    }
    pub fn forget(&self) { self.edit(|d| { d.media.retain(|_, m| !m.out); for m in d.media.values_mut() { (m.pos, m.last, m.seen) = (0, 0, false) } d.visits.clear() }) }
}

// --- lieux ---
pub fn split(p: &str) -> (&str, &str) { p.split_once(':').unwrap_or((p, "")) }
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Item { pub kind: &'static str, pub name: String, pub place: String, pub sub: String, pub thumb: String, pub round: bool, pub progress: f32, pub seen: bool, pub bad: bool, pub inner: Vec<(String, bool, String)>, pub dur: i64, pub size: u64, pub added: i64 }
pub const SORTS: [(&str, &str, &str); 12] = [("title", "Titre A-Z", "Title A-Z"), ("title-", "Titre Z-A", "Title Z-A"), ("newest", "Plus récents d'abord", "Newest first"), ("oldest", "Plus anciens d'abord", "Oldest first"),
    ("unwatched", "Non vus d'abord", "Unwatched first"), ("watched", "Vus d'abord", "Watched first"), ("artist", "Artiste A-Z", "Artist A-Z"), ("artist-", "Artiste Z-A", "Artist Z-A"), ("album", "Album A-Z", "Album A-Z"), ("album-", "Album Z-A", "Album Z-A"),
    ("track", "Numéro de piste croissant", "Track number ascending"), ("track-", "Numéro de piste décroissant", "Track number descending")];
pub fn sorts(place: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    match split(place).0 { "videos" | "dir" | "recent" | "pl" | "home" => &SORTS[..6], "songs" | "sdir" | "album" | "artist" | "genre" => &SORTS, _ => &SORTS[..2] }
}
/// Tris des colonnes de l'affichage Détails.
pub const COLUMNS: [&str; 8] = ["short", "long", "small", "big", "stale", "fresh", "type", "type-"];
/// Les colonnes se trient là où il y a des fichiers.
pub fn rich(place: &str) -> bool { sorts(place).len() > 2 }
pub fn sort_here<'a>(place: &str, sort: &'a str) -> &'a str { if sorts(place).iter().any(|s| s.0 == sort) || rich(place) && COLUMNS.contains(&sort) { sort } else { "title" } }
pub fn root(place: &str) -> &str { match split(place).0 { "home" => "home", "network" => "network", "videos" | "dir" => "videos", "playlists" | "pl" => "playlists", "recent" => "recent", _ => "music" } }

/// Noms d'artiste qui contiennent un signe de séparation.
const WHOLE: [&str; 3] = ["ac/dc", "earth, wind & fire", "tyler, the creator"];
fn clean(s: &str) -> &str { s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}') }
/// « Dadju, Tayc » : les deux.
fn artists(s: &str) -> Vec<String> {
    let s = clean(s);
    if WHOLE.contains(&s.to_lowercase().as_str()) { return vec![s.into()] }
    s.split(['/', ',', ';']).map(|a| clean(a).to_string()).filter(|a| !a.is_empty()).collect()
}
/// Genres qui ont leur photo (`ui/genres`), sous un seul nom : « Hip-Hop/Rap », « Rap/Hip Hop »… donnent « Rap ». Les autres gardent le leur.
fn genres(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in s.split(['/', ',', ';']).map(clean).filter(|t| !t.is_empty()) {
        let low = t.to_lowercase();
        let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).collect();
        let has = |l: &[&str]| words.iter().any(|w| l.contains(w));
        let hits = [("Rap", has(&["rap", "hip", "hiphop"])), ("R&B", low.contains("r&b") || has(&["rnb", "soul"])), ("Pop", has(&["pop", "поп"])), ("Afro", words.iter().any(|w| w.starts_with("afro") || *w == "amapiano")),
            ("Trap", has(&["trap"])), ("Dance", has(&["dance", "electro", "electronic", "house", "edm", "techno"]))];
        let known: Vec<String> = hits.iter().filter(|h| h.1).map(|h| h.0.to_string()).collect();
        for g in if known.is_empty() { vec![t.to_string()] } else { known } { if !out.contains(&g) { out.push(g) } }
    }
    out
}
/// « MP4 » ; vide pour une adresse sans extension.
pub fn ext(p: &str) -> String { let n = p.split(['?', '#']).next().unwrap_or(p); let n = n.rsplit(['/', '\\']).next().unwrap_or(n); n.rsplit_once('.').filter(|x| !x.0.is_empty() && x.1.len() < 6 && !x.1.contains(' ')).map_or(String::new(), |x| x.1.to_uppercase()) }
type Rows<'a> = Vec<(&'a String, &'a Media)>;
fn order(mut r: Rows, by: &str) -> Vec<(String, Media)> {
    r.sort_by_cached_key(|x| natural(&x.1.label()));
    match by {
        "title-" => r.reverse(), "newest" => r.sort_by_key(|x| -x.1.mtime), "oldest" => r.sort_by_key(|x| x.1.mtime),
        "unwatched" => r.sort_by_key(|x| x.1.watched()), "watched" => r.sort_by_key(|x| !x.1.watched()),
        "short" => r.sort_by_key(|x| x.1.dur), "long" => r.sort_by_key(|x| -x.1.dur), "small" => r.sort_by_key(|x| x.1.size), "big" => r.sort_by_key(|x| std::cmp::Reverse(x.1.size)),
        "stale" => r.sort_by_key(|x| x.1.added), "fresh" => r.sort_by_key(|x| -x.1.added), "type" => r.sort_by_cached_key(|x| ext(x.0)), "type-" => r.sort_by_cached_key(|x| std::cmp::Reverse(ext(x.0))),
        "artist" => r.sort_by_cached_key(|x| natural(&x.1.artist)), "artist-" => r.sort_by_cached_key(|x| std::cmp::Reverse(natural(&x.1.artist))),
        "album" => r.sort_by_cached_key(|x| natural(&x.1.album)), "album-" => r.sort_by_cached_key(|x| std::cmp::Reverse(natural(&x.1.album))),
        "track" => r.sort_by_key(|x| x.1.track), "track-" => r.sort_by_key(|x| std::cmp::Reverse(x.1.track)), _ => {}
    }
    r.into_iter().map(|(p, m)| (p.clone(), m.clone())).collect()
}
pub struct View<'a> { pub d: &'a Data, pub fr: bool, pub sort: &'a str }
impl View<'_> {
    fn l(&self, fr: &str, en: &str) -> String { if self.fr { fr } else { en }.into() }
    pub fn file(&self, p: &str, m: &Media) -> Item {
        let bad = m.read && !m.out && m.dur <= 0;
        let sub = if bad { self.l("Lecture impossible", "Can't be played") } else if m.audio && !m.artist.is_empty() { m.artist.clone() } else if m.dur > 0 { brief(m.dur) } else { String::new() };
        Item { kind: if m.audio { "audio" } else { "video" }, name: m.label(), place: p.into(), sub, thumb: m.thumb.clone(), bad,
            progress: if m.audio { 0.0 } else if m.seen { 1.0 } else if m.dur > 0 { (m.pos as f32 / m.dur as f32).min(1.0) } else { 0.0 }, seen: !m.audio && m.watched(), dur: m.dur, size: m.size, added: m.added, ..Default::default() }
    }
    fn files(&self, l: Vec<(String, Media)>) -> Vec<Item> { l.iter().map(|(p, m)| self.file(p, m)).collect() }
    fn all(&self) -> impl Iterator<Item = (&String, &Media)> { self.d.media.iter().filter(|(_, m)| !m.out) }
    fn under(&self, f: &str) -> impl Iterator<Item = (&String, &Media)> { let h = head(f); self.d.media.range(h.clone()..).take_while(move |(p, _)| p.starts_with(&h)).filter(|(_, m)| !m.out) }
    fn count(&self, n: usize, audio: bool) -> String {
        if n == 0 { self.l("Vide", "Empty") } else if audio { format!("{n} {}", if n > 1 { self.l("titres", "songs") } else { self.l("titre", "song") }) } else { format!("{n} {}", if n > 1 { self.l("vidéos", "videos") } else { self.l("vidéo", "video") }) }
    }
    fn folder(&self, f: &str, kind: &str) -> Item {
        let audio = kind == "sdir";
        let l: Vec<_> = self.under(f).filter(|(_, m)| m.audio == audio).collect();
        // d'abord les fichiers qui ont une vraie image
        let mut show: Vec<_> = l.iter().filter(|(_, m)| !m.thumb.is_empty()).chain(l.iter().filter(|(_, m)| m.thumb.is_empty())).take(3).map(|(p, m)| ((*p).clone(), m.audio, m.thumb.clone())).collect();
        show.reverse();
        Item { kind: "folder", name: base(f), place: format!("{kind}:{f}"), sub: self.count(l.len(), audio), inner: show, added: l.iter().map(|x| x.1.added).max().unwrap_or(0), ..Default::default() }
    }
    fn list(&self, l: &List) -> Item { let n = l.items.len(); Item { kind: "playlist", name: shown(&l.name, self.fr), place: format!("pl:{}", l.id), sub: if n == 0 { self.l("Vide", "Empty") } else { format!("{n} {}", if n > 1 { self.l("éléments", "items") } else { self.l("élément", "item") }) }, ..Default::default() } }
    /// Album, artiste ou genre, avec l'image qui le représente.
    fn group(&self, f: &str, name: &str, l: &Rows) -> Item {
        let thumb = match f { "genre" => crate::pics::genre(name).unwrap_or_else(|| Self::four(Self::covers(l))), _ => Self::covers(l).into_iter().next().unwrap_or_default() };
        Item { kind: "group", name: name.into(), place: format!("{f}:{name}"), sub: self.count(l.len(), true), thumb, round: f == "artist", ..Default::default() }
    }
    /// Une pochette par album, l'album le plus fourni d'abord.
    fn covers(l: &Rows) -> Vec<String> {
        let mut c: BTreeMap<&str, (usize, &str)> = BTreeMap::new();
        for (_, m) in l.iter().filter(|(_, m)| !m.thumb.is_empty()) { c.entry(if m.album.is_empty() { &m.thumb } else { &m.album }).or_insert((0, &m.thumb)).0 += 1 }
        let mut v: Vec<_> = c.into_values().collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        v.into_iter().map(|x| x.1.to_string()).collect()
    }
    /// Quatre images en carré ; une seule s'il n'y en a pas quatre.
    fn four(l: Vec<String>) -> String { l[..if l.len() < 4 { l.len().min(1) } else { 4 }].join("\n") }
    fn by(&self, field: &str, v: &str) -> Rows<'_> { let v = v.to_lowercase(); self.all().filter(|(_, m)| m.audio && self.field(m, field).iter().any(|x| x.to_lowercase() == v)).collect() }
    fn field(&self, m: &Media, f: &str) -> Vec<String> {
        let l = match f { "album" => vec![clean(&m.album).to_string()], "artist" => artists(&m.artist), _ => genres(&m.genre) };
        if l.iter().all(String::is_empty) { vec![self.none(f)] } else { l }
    }
    fn none(&self, f: &str) -> String { if f == "genre" { self.l("Sans genre", "No genre") } else { self.l("Inconnu", "Unknown") } }
    /// Tous les albums, artistes ou genres. « BABAL » et « Babal » ne font qu'un ; ceux sans nom sont à la fin.
    fn groups(&self, f: &str, sort: &str) -> Vec<Item> {
        let mut c: BTreeMap<String, (String, Rows)> = BTreeMap::new();
        for (p, m) in self.all().filter(|(_, m)| m.audio) { for n in self.field(m, f) {
            let e = c.entry(n.to_lowercase()).or_insert_with(|| (n.clone(), vec![]));
            if e.0 != n && e.0 == e.0.to_uppercase() { e.0 = n }
            if e.1.last().is_none_or(|x| x.0 != p) { e.1.push((p, m)) }
        } }
        let none = self.none(f);
        let mut v: Vec<_> = c.into_values().collect();
        v.sort_by_cached_key(|x| natural(&x.0));
        if sort == "title-" { v.reverse() }
        v.sort_by_key(|x| x.0 == none);
        v.iter().map(|(n, l)| self.group(f, n, l)).collect()
    }
    /// Les quatre portes de la musique, chacune avec quatre images de ce qu'elle contient.
    fn doors(&self) -> Vec<Item> {
        let l: Rows = self.all().filter(|(_, m)| m.audio).collect();
        if l.is_empty() { return vec![] }
        let c = Self::covers(&l);
        let door = |place: &str, fr: &str, en: &str, sub: String, thumb: String| Item { kind: "group", name: self.l(fr, en), place: place.into(), sub, thumb, ..Default::default() };
        let part = |f: &str, fr: &str, en: &str| {
            let mut g = self.groups(f, "title");
            g.retain(|i| i.name != self.none(f));
            let n = g.len();
            let mut size: Vec<(usize, String)> = g.into_iter().filter(|i| !i.thumb.is_empty() && !i.thumb.contains('\n')).map(|i| (i.sub.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0), i.thumb)).collect();
            size.sort_by_key(|x| std::cmp::Reverse(x.0));
            let mut four: Vec<String> = vec![];
            for (_, t) in size { if four.len() < 4 && !four.contains(&t) { four.push(t) } }
            (format!("{n} {}{}", self.l(fr, en), if n > 1 { "s" } else { "" }), Self::four(four))
        };
        let (albums, _) = part("album", "album", "album");
        let ((artists, faces), (genres, photos)) = (part("artist", "artiste", "artist"), part("genre", "genre", "genre"));
        // les albums montrent d'autres pochettes que les titres, s'il y en a assez
        vec![door("songs", "Titres", "Songs", self.count(l.len(), true), Self::four(c.clone())), door("albums", "Albums", "Albums", albums, Self::four(if c.len() >= 8 { c[4..].to_vec() } else { c })),
            door("artists", "Artistes", "Artists", artists, faces), door("genres", "Genres", "Genres", genres, photos)]
    }
    fn paths(&self, l: &[String]) -> Vec<(String, Media)> { l.iter().map(|p| (p.clone(), self.d.media.get(p).cloned().unwrap_or_else(|| Media { name: self.d.titles.get(p).cloned().unwrap_or_else(|| base(p)), dir: parent(p), audio: crate::is(Path::new(p), &AUDIO), out: true, ..Default::default() }))).collect() }
    /// Sous-dossiers puis fichiers d'un dossier.
    fn tree(&self, f: &str, kind: &str, sort: &str) -> Vec<Item> {
        let (h, audio, mut subs, mut own) = (head(f), kind == "sdir", BTreeSet::new(), vec![]);
        for (p, m) in self.under(f).filter(|(_, m)| m.audio == audio) { match p[h.len()..].split_once(SEP) { Some((s, _)) => { subs.insert(format!("{h}{s}")); } None => own.push((p, m)) } }
        self.sorted(subs.iter(), sort).iter().map(|s| self.folder(s, kind)).chain(self.files(order(own, sort))).collect()
    }
    fn sorted<'b>(&self, l: impl Iterator<Item = &'b String>, sort: &str) -> Vec<String> { let mut v: Vec<String> = l.cloned().collect(); v.sort_by_cached_key(|p| natural(&base(p))); if sort == "title-" { v.reverse() } v }
    fn roots(&self, kind: &str, sort: &str) -> Vec<Item> {
        let audio = kind == "sdir";
        let keep: Vec<String> = self.sorted(self.d.folders.iter(), sort).into_iter().filter(|f| self.under(f).any(|(_, m)| m.audio == audio) || (!audio && self.under(f).next().is_none())).collect();
        let loose = self.all().filter(|(p, m)| m.audio == audio && self.d.files.contains(*p) && !self.d.folders.iter().any(|f| inside(p, f))).collect();
        keep.iter().map(|f| self.folder(f, kind)).chain(self.files(order(loose, sort))).collect()
    }
    fn part(&self, part: &str) -> Vec<Item> {
        let last = |mut r: Rows| -> Vec<Item> { r.sort_by_key(|x| -x.1.last); r.truncate(100); r.iter().map(|(p, m)| self.file(p, m)).collect() };
        match part {
            "continue" => last(self.d.media.iter().filter(|(_, m)| !m.audio && m.pos > 0 && m.last > 0 && !m.watched()).collect()),
            "listen" => last(self.d.media.iter().filter(|(_, m)| m.audio && m.last > 0).collect()),
            "added" => { let mut r: Rows = self.all().filter(|(_, m)| !m.audio).collect(); if r.is_empty() { r = self.all().collect() } r.sort_by_key(|x| (-x.1.added, -x.1.mtime)); r.truncate(100); r.iter().map(|(p, m)| self.file(p, m)).collect() }
            _ => {
                let mut v: Vec<_> = self.d.visits.iter().filter(|(p, _)| matches!((split(p).0, part), ("dir" | "sdir", "folders") | ("pl", "lists") | ("artist", "artists"))).collect();
                v.sort_by_key(|(_, n)| (std::cmp::Reverse(n.0), -n.1));
                v.iter().filter_map(|(p, _)| self.place(p)).take(20).collect()
            }
        }
    }
    /// Un lieu comme élément (accueil, épingles) ; rien s'il n'existe plus.
    pub fn place(&self, p: &str) -> Option<Item> {
        let (k, v) = split(p);
        match k {
            "dir" | "sdir" => self.d.folders.iter().any(|f| inside(v, f)).then(|| self.folder(v, k)),
            "pl" => self.d.lists.iter().find(|l| l.id.to_string() == v).map(|l| self.list(l)),
            "file" => self.d.media.get(v).map(|m| self.file(v, m)),
            _ => { let l = self.by(k, v); (!l.is_empty()).then(|| self.group(k, v, &l)) }
        }
    }
    pub fn build(&self, place: &str, filter: &str, grid: bool) -> (Vec<Item>, usize) {
        let (k, v) = split(place);
        let sort = sort_here(place, self.sort);
        if !filter.is_empty() {
            let f = filter.to_lowercase();
            let mut r: Vec<Item> = if matches!(k, "playlists" | "network") { self.d.lists.iter().filter(|l| k == "playlists" || l.net()).map(|l| self.list(l)).collect() } else {
                let l: Rows = match k { "dir" | "sdir" => self.under(v).filter(|(_, m)| m.audio == (k == "sdir")).collect(), "album" | "artist" | "genre" => self.by(k, v), "recent" => self.d.media.iter().filter(|(_, m)| m.last > 0).collect(),
                    "pl" => { let keep: HashSet<String> = self.paths_of(place).into_iter().collect(); self.d.media.iter().filter(|(p, _)| keep.contains(*p)).collect() }
                    _ => self.all().filter(|(_, m)| match root(place) { "videos" => !m.audio, "music" => m.audio, _ => true }).collect() };
                self.files(order(l, sort))
            };
            r.retain(|i| i.name.to_lowercase().contains(&f) || i.sub.to_lowercase().contains(&f));
            let n = r.len(); r.truncate(500);
            return (r, n)
        }
        let r: Vec<Item> = match k {
            "home" if v.is_empty() => {
                let mut out: Vec<Item> = vec![];
                for (part, fr, en) in PARTS { let l = self.part(part); if !l.is_empty() { out.push(Item { kind: "head", name: self.l(fr, en), place: format!("home:{part}"), ..Default::default() }); out.extend(l.into_iter().take(if grid { 20 } else { 8 })) } }
                return (out, self.all().count())
            }
            "home" => self.part(v), "videos" => self.roots("dir", sort), "songs" => self.roots("sdir", sort), "dir" | "sdir" => self.tree(v, k, sort),
            "music" => self.doors(),
            "albums" | "artists" | "genres" => self.groups(&k[..k.len() - 1], sort),
            "album" | "artist" | "genre" => self.files(order(self.by(k, v), if k == "album" && sort == "title" { "track" } else { sort })),
            "playlists" | "network" => { let mut l: Vec<Item> = self.d.lists.iter().filter(|l| k == "playlists" || l.net()).map(|l| self.list(l)).collect(); if sort == "title-" { l.reverse() } l }
            "pl" => { let l = self.paths(&self.paths_of(place)); if sort == "title" { self.files(l) } else { self.files(order(l.iter().map(|x| (&x.0, &x.1)).collect(), sort)) } }
            _ => { let mut r: Rows = self.d.media.iter().filter(|(_, m)| m.last > 0).collect(); r.sort_by_key(|x| -x.1.last); r.truncate(100); if sort == "title" { r.iter().map(|(p, m)| self.file(p, m)).collect() } else { self.files(order(r, sort)) } }
        };
        let n = r.len();
        (r, n)
    }
    /// Fichiers d'un lieu : tout le dossier, l'album, la playlist.
    pub fn paths_of(&self, place: &str) -> Vec<String> {
        let (k, v) = split(place);
        match k {
            "pl" => self.d.lists.iter().find(|l| l.id.to_string() == v).map_or(vec![], |l| l.items.clone()),
            "dir" | "sdir" => { let mut l: Vec<String> = self.under(v).filter(|(_, m)| m.audio == (k == "sdir")).map(|x| x.0.clone()).collect(); l.sort_by_cached_key(|p| natural(p)); l }
            "album" | "artist" | "genre" => order(self.by(k, v), if k == "album" { "track" } else { "title" }).into_iter().map(|x| x.0).collect(),
            "file" => vec![v.into()], _ => vec![],
        }
    }
    pub fn name(&self, place: &str) -> String {
        let (k, v) = split(place);
        match k {
            "home" if !v.is_empty() => PARTS.iter().find(|p| p.0 == v).map_or(String::new(), |p| self.l(p.1, p.2)),
            "dir" | "sdir" | "file" => base(v), "pl" => self.d.lists.iter().find(|l| l.id.to_string() == v).map_or(String::new(), |l| shown(&l.name, self.fr)), "album" | "artist" | "genre" => v.into(),
            "home" => self.l("Accueil", "Home"), "videos" => self.l("Vidéos", "Videos"), "music" => self.l("Musique", "Music"), "songs" => self.l("Titres", "Songs"), "albums" => "Albums".into(),
            "artists" => self.l("Artistes", "Artists"), "genres" => "Genres".into(), "playlists" => "Playlists".into(), "network" => self.l("Réseau", "Network"), _ => self.l("Récents", "Recent"),
        }
    }
    /// Chemin affiché en haut : (nom, lieu).
    pub fn trail(&self, place: &str) -> Vec<(String, String)> {
        let (k, v) = split(place);
        let mut t = vec![root(place).to_string()];
        match k {
            "dir" | "sdir" => {
                if k == "sdir" { t.push("songs".into()) }
                let top = self.d.folders.iter().filter(|f| inside(v, f)).min_by_key(|f| f.len()).cloned().unwrap_or(v.into());
                t.push(format!("{k}:{top}"));
                let mut at = top.clone();
                for s in v[top.len()..].split(SEP).filter(|s| !s.is_empty()) { at = format!("{}{s}", head(&at)); t.push(format!("{k}:{at}")) }
            }
            _ => { if matches!(k, "album" | "artist" | "genre") { t.push(format!("{k}s")) } if t[0] != place { t.push(place.into()) } }
        }
        t.into_iter().map(|p| (self.name(&p), p)).collect()
    }
}
const PARTS: [(&str, &str, &str); 6] = [("continue", "Reprendre", "Continue watching"), ("added", "Ajoutés récemment", "Recently added"), ("listen", "Réécouter", "Listen again"), ("folders", "Dossiers les plus ouverts", "Frequently visited folders"),
    ("lists", "Playlists les plus ouvertes", "Frequently visited playlists"), ("artists", "Artistes les plus écoutés", "Frequently listened artists")];
pub fn brief(ms: i64) -> String { let s = (ms + 500) / 1000; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }

#[cfg(all(test, windows))]      // les chemins de ces essais sont ceux de Windows
mod tests {
    use super::*;
    #[test]
    fn places() {
        let mut d = Data::default();
        d.folders.insert(r"D:\Films".into());
        for (p, dur) in [(r"D:\Films\Ep 10.mp4", 9000), (r"D:\Films\Ep 2.mp4", 0), (r"D:\Films\Ete\a.mp4", 100), (r"D:\Films\Ete\son.mp3", 100), (r"D:\Films2\x.mp4", 1)] {
            d.media.insert(p.into(), Media { name: base(p), dir: parent(p), dur, read: true, audio: p.ends_with("mp3"), ..Default::default() });
        }
        d.lists.push(List { id: 1, name: "Soir".into(), items: vec![r"D:\Films\Ep 2.mp4".into(), r"E:\absent.mp4".into()] });
        let v = View { d: &d, fr: true, sort: "title" };
        let names = |p: &str| v.build(p, "", true).0.iter().map(|i| format!("{}|{}", i.name, i.sub)).collect::<Vec<_>>();
        assert_eq!(names("videos"), ["Films|3 vidéos"]);        // Films2 commence pareil mais n'est pas dedans
        assert_eq!(names(r"dir:D:\Films"), ["Ete|1 vidéo", "Ep 2.mp4|Lecture impossible", "Ep 10.mp4|0:09"]);
        assert_eq!(names("pl:1").len(), 2);
        assert_eq!(v.trail(r"dir:D:\Films\Ete").iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["Vidéos", "Films", "Ete"]);
        assert_eq!(v.build("videos", "ep", true).1, 2);
        assert_eq!((d.pin(vec!["pl:1".into(), "pl:1".into()]), d.pin(vec!["pl:1".into()])), (1, 0));
        assert_eq!(artists("Dadju, Tayc"), ["Dadju", "Tayc"]);
        assert_eq!(artists("AC/DC"), ["AC/DC"]);
        assert_eq!(genres("Rap/Hip Hop/Поп/R&B"), ["Rap", "Pop", "R&B"]);
        assert_eq!((genres("Trap"), genres("Trip Hop"), genres("Rock")), (vec!["Trap".into()], vec!["Trip Hop".into()], vec!["Rock".to_string()]));
        assert!(d.toggle_favorite("a") && d.favorite("a") && !d.toggle_favorite("a") && !d.favorite("a"));
    }
}
