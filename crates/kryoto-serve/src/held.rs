//! The held-ranges store: what a sharing player's Desktop keeps and serves
//! (SHARING.md, "What a sharer holds"; CONTRACT.md decision 33).
//!
//! A sharer is not in the placement. It keeps the sealed KDN bytes it
//! downloaded itself, by release:
//!
//! - [`HeldStore::want`] names a release and the object ranges its manifest
//!   uses ([`ranges_of`]), before or while it downloads.
//! - [`HeldStore::keep`] stores bytes of a pack (or a lone chunk object) once
//!   every chunk in them was checked. Only checked bytes go in: a download's
//!   gap bytes (fetched between two wanted chunks and thrown away) never do.
//! - A release is **held** when all of its ranges are kept
//!   ([`HeldStore::held`], [`HeldStore::held_releases`] for `PUT /api/nodes/share/held`).
//!   Releases that share packs (older and newer builds) share the kept bytes.
//! - [`HeldStore::plan`] answers a `GET /o/<key>` with one explicit `Range`
//!   (`bytes=a-b`) only when every byte of it is kept; anything else (no
//!   range, open or suffix ranges, other kinds of object, a byte not kept)
//!   is `None`, a 404. [`Plan::serve`] streams it like a node does
//!   ([`crate::http::serve_file`]), throttled by the caller's ticket.
//! - A size cap: when kept bytes would pass it, the release shared least
//!   recently goes first (its bytes too, unless another kept release uses
//!   them). Being served a range or kept into counts as being shared.
//!
//! On disk, under the store's root, as kryoto-depot's FolderStore lays
//! objects out but with each object a folder of kept ranges:
//! `packs/<name>/<start>-<len>`, `chunks/<2 hex>/<name>/<start>-<len>`, and
//! `held.json` (the releases and their order; the ranges themselves are
//! whatever files are there, read back at [`HeldStore::open`]). A range file
//! is written beside its place and renamed in, so a crash leaves no half
//! range; a file whose size is not its name's is dropped.
//!
//! Every method is blocking file work except [`Plan::serve`]: call them from
//! `spawn_blocking` (or a thread) when the disk may be slow. They are cheap
//! apart from `keep` (one file write) and `open` (one folder walk).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use axum::body::Body;
use hyper::{Response, StatusCode};
use kryoto_depot::Manifest;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncSeekExt;

use crate::http::{plain, streamed, Progress};
use crate::keys::{Kind, ObjectKey};
use crate::limits::Ticket;
use crate::range;

/// The size cap a player starts with: 100 GB.
pub const DEFAULT_CAP: u64 = 100_000_000_000;
const INDEX: &str = "held.json";
const MAX_RELEASE_ID: usize = 128;

/// Bytes `start .. start + len` of one object (`packs/<sha>` or `chunks/<xx>/<sha>`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HeldRange {
    pub key: String,
    pub start: u64,
    pub len: u64,
}

impl HeldRange {
    fn end(&self) -> u64 {
        self.start.saturating_add(self.len)
    }
}

/// The object ranges a release's manifest uses: each chunk's place
/// (`kryoto_depot::store::location`), neighbours in one object joined. Sorted.
pub fn ranges_of(manifest: &Manifest) -> Vec<HeldRange> {
    let mut all: Vec<HeldRange> = manifest
        .chunks
        .iter()
        .map(|c| {
            let at = kryoto_depot::store::location(manifest, c);
            HeldRange { key: at.key, start: at.offset, len: u64::from(at.len) }
        })
        .filter(|r| r.len > 0)
        .collect();
    merge(&mut all);
    all
}

/// Sorts and joins overlapping or touching ranges of the same object.
fn merge(all: &mut Vec<HeldRange>) {
    all.sort();
    let mut out: Vec<HeldRange> = Vec::with_capacity(all.len());
    for r in all.drain(..) {
        match out.last_mut() {
            Some(last) if last.key == r.key && r.start <= last.end() => last.len = last.len.max(r.end() - last.start),
            _ => out.push(r),
        }
    }
    *all = out;
}

/// Why bytes were not kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeepError {
    /// Not a `packs/` or `chunks/` key, or no bytes.
    NotGameData,
    /// The release was not named with [`HeldStore::want`], or these bytes are
    /// not part of its ranges.
    NotWanted,
    /// They do not fit under the cap even with every other release gone.
    Full,
    Io(String),
}

impl std::fmt::Display for KeepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeepError::NotGameData => f.write_str("not game data"),
            KeepError::NotWanted => f.write_str("not part of a release being shared"),
            KeepError::Full => f.write_str("the sharing cache is full"),
            KeepError::Io(e) => write!(f, "the sharing cache could not be written ({e})"),
        }
    }
}

impl std::error::Error for KeepError {}

/// What [`HeldStore::keep`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    /// False when the bytes were already kept (nothing written).
    pub stored: bool,
    /// Releases dropped to make room, least recently shared first.
    pub evicted: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Release {
    /// Order of last use (a logical clock, not a time).
    last: u64,
    ranges: Vec<HeldRange>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    v: u32,
    clock: u64,
    releases: BTreeMap<String, Release>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Piece {
    start: u64,
    len: u64,
}

impl Piece {
    fn end(self) -> u64 {
        self.start + self.len
    }
}

struct Inner {
    cap: u64,
    index: Index,
    /// Object key -> the ranges kept of it, sorted by start.
    pieces: BTreeMap<String, Vec<Piece>>,
    /// Bytes in range files, and bytes being written now.
    used: u64,
    /// Ranges being written now, so two writers of one range write once.
    writing: HashSet<HeldRange>,
    dirty: bool,
    serial: u64,
}

/// See the module's notes. Shared behind an `Arc`; every method takes `&self`.
pub struct HeldStore {
    root: PathBuf,
    inner: Mutex<Inner>,
}

/// A range ready to send: [`HeldStore::plan`]'s answer.
#[derive(Debug, Clone)]
pub struct Plan {
    /// Each range file, where in it to start and how many bytes to send.
    parts: Vec<(PathBuf, u64, u64)>,
    start: u64,
    end: u64,
}

impl Plan {
    /// Bytes it sends.
    pub fn len(&self) -> u64 {
        self.end - self.start + 1
    }
    /// Never true (a plan has at least one byte); for clippy's sake.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The 206 answer, `Content-Range: bytes <a>-<b>/*` (a sharer may not know
    /// the object's full length). 404 when a range file went away since the plan.
    pub async fn serve(self, ticket: Ticket, progress: impl Progress) -> Response<Body> {
        let mut files = Vec::with_capacity(self.parts.len());
        for (path, from, len) in &self.parts {
            let Ok(mut f) = tokio::fs::File::open(path).await else { return plain(StatusCode::NOT_FOUND) };
            if f.seek(std::io::SeekFrom::Start(*from)).await.is_err() {
                return plain(StatusCode::NOT_FOUND);
            }
            files.push((f, *len));
        }
        let count = self.len();
        streamed(files, StatusCode::PARTIAL_CONTENT, "application/octet-stream", count, Some(format!("bytes {}-{}/*", self.start, self.end)), ticket, progress)
    }
}

fn io(e: std::io::Error) -> KeepError {
    KeepError::Io(e.to_string())
}

fn game_key(key: &str) -> Option<ObjectKey> {
    ObjectKey::parse(key).filter(|k| matches!(k.kind, Kind::Pack | Kind::Chunk))
}

/// The pieces of `pieces` that cover `start .. end` (exclusive) in order, as
/// `(piece, offset in it, bytes)`; `None` when a byte is missing.
fn cover(pieces: &[Piece], start: u64, end: u64) -> Option<Vec<(Piece, u64, u64)>> {
    let mut out = Vec::new();
    let mut at = start;
    while at < end {
        let best = pieces.iter().filter(|p| p.start <= at && p.end() > at).max_by_key(|p| p.end())?;
        let to = best.end().min(end);
        out.push((*best, at - best.start, to - at));
        at = to;
    }
    Some(out)
}

fn overlaps(a_start: u64, a_end: u64, b_start: u64, b_end: u64) -> bool {
    a_start < b_end && b_start < a_end
}

impl HeldStore {
    /// Opens (or makes) the store at `root` with a size cap in bytes: reads
    /// back what is there, drops half-written and unneeded range files, and
    /// drops releases until the cap holds.
    pub fn open(root: &Path, cap: u64) -> std::io::Result<HeldStore> {
        std::fs::create_dir_all(root)?;
        let index = std::fs::read(root.join(INDEX)).ok().and_then(|b| serde_json::from_slice::<Index>(&b).ok()).unwrap_or_default();
        let store = HeldStore { root: root.to_path_buf(), inner: Mutex::new(Inner { cap, index, pieces: BTreeMap::new(), used: 0, writing: HashSet::new(), dirty: false, serial: 0 }) };
        let found = store.scan();
        {
            let mut g = store.lock();
            for (key, piece) in found {
                g.used += piece.len;
                g.pieces.entry(key).or_default().push(piece);
            }
            for v in g.pieces.values_mut() {
                v.sort();
            }
            store.collect(&mut g);
            store.shrink_to(&mut g, cap, None);
            g.dirty = true;
            store.save(&mut g);
        }
        Ok(store)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Where the store lives.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Kept bytes (with bytes being written now).
    pub fn used(&self) -> u64 {
        self.lock().used
    }

    pub fn cap(&self) -> u64 {
        self.lock().cap
    }

    /// A new cap; releases least recently shared go until it holds. The ones dropped.
    pub fn set_cap(&self, cap: u64) -> Vec<String> {
        let mut g = self.lock();
        g.cap = cap;
        let gone = self.shrink_to(&mut g, cap, None);
        self.save(&mut g);
        gone
    }

    /// Names `release` and the ranges its manifest uses (from [`ranges_of`]);
    /// it becomes the most recently shared. Again for a release already
    /// named: its ranges are replaced. Bytes only it used and no longer
    /// names are dropped. `false` for an id that is empty or over 128 bytes.
    pub fn want(&self, release: &str, ranges: Vec<HeldRange>) -> bool {
        if release.is_empty() || release.len() > MAX_RELEASE_ID {
            return false;
        }
        let mut ranges: Vec<HeldRange> = ranges.into_iter().filter(|r| r.len > 0 && game_key(&r.key).is_some()).collect();
        merge(&mut ranges);
        let mut g = self.lock();
        g.index.clock += 1;
        let last = g.index.clock;
        g.index.releases.insert(release.to_string(), Release { last, ranges });
        self.collect(&mut g);
        g.dirty = true;
        self.save(&mut g);
        true
    }

    /// Stops sharing `release` (deleted, or the player took it out); its bytes go unless another release uses them.
    pub fn forget(&self, release: &str) {
        let mut g = self.lock();
        if g.index.releases.remove(release).is_some() {
            self.collect(&mut g);
            g.dirty = true;
            self.save(&mut g);
        }
    }

    /// Every release named, held or not, most recently shared first.
    pub fn releases(&self) -> Vec<String> {
        let g = self.lock();
        let mut all: Vec<(&String, u64)> = g.index.releases.iter().map(|(id, r)| (id, r.last)).collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.1));
        all.into_iter().map(|(id, _)| id.clone()).collect()
    }

    /// Whether every range of `release` is kept.
    pub fn held(&self, release: &str) -> bool {
        let g = self.lock();
        g.index.releases.get(release).is_some_and(|r| Self::all_kept(&g, r))
    }

    /// The releases held in full, sorted: the list for `PUT /api/nodes/share/held`.
    pub fn held_releases(&self) -> Vec<String> {
        let g = self.lock();
        g.index.releases.iter().filter(|(_, r)| Self::all_kept(&g, r)).map(|(id, _)| id.clone()).collect()
    }

    fn all_kept(g: &Inner, r: &Release) -> bool {
        r.ranges.iter().all(|x| g.pieces.get(&x.key).is_some_and(|p| cover(p, x.start, x.end()).is_some()))
    }

    /// Whether `len` bytes of `key` from `start` are all kept.
    pub fn covers(&self, key: &str, start: u64, len: u64) -> bool {
        let g = self.lock();
        len > 0 && g.pieces.get(key).is_some_and(|p| cover(p, start, start.saturating_add(len)).is_some())
    }

    /// Keeps `bytes` of `key` from `offset`, for `release` (named with
    /// [`HeldStore::want`]; the bytes must touch one of its ranges). Call it
    /// only with bytes whose every chunk was checked; contiguous checked
    /// chunks can go in one call. Makes room by dropping the releases shared
    /// least recently (never `release` itself), and marks `release` shared now.
    pub fn keep(&self, release: &str, key: &str, offset: u64, bytes: &[u8]) -> Result<Kept, KeepError> {
        let Some(object) = game_key(key) else { return Err(KeepError::NotGameData) };
        let len = bytes.len() as u64;
        let end = offset.checked_add(len).ok_or(KeepError::NotGameData)?;
        if len == 0 {
            return Err(KeepError::NotGameData);
        }
        let range = HeldRange { key: key.to_string(), start: offset, len };
        let (evicted, serial) = {
            let mut g = self.lock();
            let Some(r) = g.index.releases.get(release) else { return Err(KeepError::NotWanted) };
            if !r.ranges.iter().any(|x| x.key == key && overlaps(x.start, x.end(), offset, end)) {
                return Err(KeepError::NotWanted);
            }
            Self::touch(&mut g, release);
            let kept = g.pieces.get(key).is_some_and(|p| cover(p, offset, end).is_some());
            if kept || g.writing.contains(&range) {
                return Ok(Kept { stored: false, evicted: vec![] });
            }
            if len > g.cap {
                return Err(KeepError::Full);
            }
            let cap = g.cap - len;
            let evicted = self.shrink_to(&mut g, cap, Some(release));
            if g.used > cap {
                self.save(&mut g);
                return Err(KeepError::Full);
            }
            g.used += len;
            g.writing.insert(range.clone());
            g.serial += 1;
            (evicted, g.serial)
        };
        let dir = object.path_in(&self.root);
        let file = dir.join(format!("{offset}-{len}"));
        let part = dir.join(format!("{offset}-{len}.{serial}.part"));
        let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&part, bytes)).and_then(|_| std::fs::rename(&part, &file));
        let mut g = self.lock();
        g.writing.remove(&range);
        if let Err(e) = written {
            let _ = std::fs::remove_file(&part);
            g.used -= len;
            self.save(&mut g);
            return Err(io(e));
        }
        let pieces = g.pieces.entry(key.to_string()).or_default();
        let new = Piece { start: offset, len };
        if pieces.contains(&new) {
            // Kept twice by two writers at once (the rename put the same bytes in place).
            g.used -= len;
        } else {
            pieces.push(new);
            pieces.sort();
        }
        // Ranges now inside the new one are not needed any more.
        let inside: Vec<Piece> = g.pieces[key].iter().copied().filter(|p| *p != new && p.start >= offset && p.end() <= end).collect();
        for p in inside {
            self.drop_piece(&mut g, key, p);
        }
        self.save(&mut g);
        Ok(Kept { stored: true, evicted })
    }

    /// The answer to `GET /o/<key>` with this `Range` header, when every byte
    /// asked for is kept (see the module's notes); marks the releases using
    /// those bytes shared now. `None`: answer 404.
    pub fn plan(&self, key: &str, range_header: Option<&str>) -> Option<Plan> {
        let object = game_key(key)?;
        // The object's length is not known here: only `bytes=a-b` can be answered.
        let range::Wanted::Part { start, end } = range::wanted(range_header, u64::MAX) else { return None };
        if end == u64::MAX - 1 {
            return None;
        }
        let mut g = self.lock();
        let parts = cover(g.pieces.get(key)?, start, end + 1)?;
        let dir = object.path_in(&self.root);
        let parts = parts.into_iter().map(|(p, from, n)| (dir.join(format!("{}-{}", p.start, p.len)), from, n)).collect();
        let users: Vec<String> = g.index.releases.iter().filter(|(_, r)| r.ranges.iter().any(|x| x.key == key && overlaps(x.start, x.end(), start, end + 1))).map(|(id, _)| id.clone()).collect();
        for id in users {
            Self::touch(&mut g, &id);
        }
        Some(Plan { parts, start, end })
    }

    /// Writes the releases' order if it changed since the last write. Call it
    /// every few minutes while sharing and once on quit; everything else is
    /// written at once.
    pub fn flush(&self) {
        let mut g = self.lock();
        self.save(&mut g);
    }

    fn touch(g: &mut Inner, release: &str) {
        g.index.clock += 1;
        let now = g.index.clock;
        if let Some(r) = g.index.releases.get_mut(release) {
            r.last = now;
            g.dirty = true;
        }
    }

    fn save(&self, g: &mut Inner) {
        if !g.dirty {
            return;
        }
        g.index.v = 1;
        let Ok(bytes) = serde_json::to_vec(&g.index) else { return };
        let tmp = self.root.join(format!("{INDEX}.tmp"));
        if std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, self.root.join(INDEX))).is_ok() {
            g.dirty = false;
        }
    }

    /// Drops releases least recently shared first (never `keep`) until at
    /// most `cap` bytes are kept. The ones dropped.
    fn shrink_to(&self, g: &mut Inner, cap: u64, keep: Option<&str>) -> Vec<String> {
        let mut gone = Vec::new();
        while g.used > cap {
            let Some(id) = g.index.releases.iter().filter(|(id, _)| Some(id.as_str()) != keep).min_by_key(|(_, r)| r.last).map(|(id, _)| id.clone()) else { break };
            g.index.releases.remove(&id);
            g.dirty = true;
            self.collect(g);
            gone.push(id);
        }
        gone
    }

    /// Deletes every range file that no named release uses.
    fn collect(&self, g: &mut Inner) {
        let mut unused = Vec::new();
        for (key, pieces) in &g.pieces {
            for p in pieces {
                let used = g.index.releases.values().any(|r| r.ranges.iter().any(|x| &x.key == key && overlaps(x.start, x.end(), p.start, p.end())));
                if !used {
                    unused.push((key.clone(), *p));
                }
            }
        }
        for (key, p) in unused {
            self.drop_piece(g, &key, p);
        }
    }

    /// Deletes one range file. One that cannot go now (open while it is being
    /// sent, on Windows) stays listed and is tried again at the next clean-up.
    fn drop_piece(&self, g: &mut Inner, key: &str, p: Piece) {
        let Some(object) = ObjectKey::parse(key) else { return };
        let dir = object.path_in(&self.root);
        let file = dir.join(format!("{}-{}", p.start, p.len));
        if std::fs::remove_file(&file).is_err() && file.exists() {
            return;
        }
        g.used -= p.len;
        if let Some(v) = g.pieces.get_mut(key) {
            v.retain(|x| *x != p);
            if v.is_empty() {
                g.pieces.remove(key);
                let _ = std::fs::remove_dir(&dir);
            }
        }
    }

    /// Every range file on disk, removing what is not one.
    fn scan(&self) -> Vec<(String, Piece)> {
        let mut found = Vec::new();
        let mut objects: Vec<(String, PathBuf)> = Vec::new();
        let list = |p: &Path| -> Vec<(String, PathBuf)> { std::fs::read_dir(p).map(|d| d.flatten().filter_map(|e| Some((e.file_name().into_string().ok()?, e.path()))).collect()).unwrap_or_default() };
        for (name, path) in list(&self.root.join("packs")) {
            objects.push((format!("packs/{name}"), path));
        }
        for (dir, path) in list(&self.root.join("chunks")) {
            for (name, path) in list(&path) {
                objects.push((format!("chunks/{dir}/{name}"), path));
            }
        }
        for (key, path) in objects {
            // Only folders kryoto-depot would name; anything else is left alone.
            if game_key(&key).is_none() || !path.is_dir() {
                continue;
            }
            for (name, file) in list(&path) {
                let parsed = name.split_once('-').and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)));
                let size = std::fs::metadata(&file).ok().filter(|m| m.is_file()).map(|m| m.len());
                match (parsed, size) {
                    (Some((start, len)), Some(size)) if len > 0 && size == len && start.checked_add(len).is_some() && name == format!("{start}-{len}") => {
                        found.push((key.clone(), Piece { start, len }));
                    }
                    (_, Some(_)) => {
                        let _ = std::fs::remove_file(&file);
                    }
                    _ => {}
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::{LimitConfig, Limits, Who};

    const P1: &str = "packs/1111111111111111111111111111111111111111111111111111111111111111";
    const P2: &str = "packs/2222222222222222222222222222222222222222222222222222222222222222";
    const C1: &str = "chunks/ab/ab33333333333333333333333333333333333333333333333333333333333333";

    fn r(key: &str, start: u64, len: u64) -> HeldRange {
        HeldRange { key: key.into(), start, len }
    }
    fn bytes(start: u64, len: u64) -> Vec<u8> {
        (start..start + len).map(|i| (i % 251) as u8).collect()
    }
    fn store(cap: u64) -> (tempfile::TempDir, HeldStore) {
        let tmp = tempfile::tempdir().unwrap();
        let s = HeldStore::open(tmp.path(), cap).unwrap();
        (tmp, s)
    }
    fn ticket() -> Ticket {
        let l = Limits::new(LimitConfig { requests_per_minute_per_ip: 1000, ..LimitConfig::default() });
        let tag = l.tag("203.0.113.5".parse().unwrap());
        l.admit(Who::Anonymous, tag).unwrap()
    }

    #[test]
    fn ranges_join_neighbours_per_object() {
        let mut v = vec![r(P1, 100, 50), r(P1, 0, 100), r(P2, 0, 10), r(P1, 200, 10), r(P1, 120, 10)];
        merge(&mut v);
        assert_eq!(v, vec![r(P1, 0, 150), r(P1, 200, 10), r(P2, 0, 10)]);
    }

    #[test]
    fn a_release_is_held_once_every_range_is_kept() {
        let (_t, s) = store(1 << 20);
        assert!(s.want("rel-a", vec![r(P1, 0, 100), r(P1, 200, 50), r(C1, 0, 30)]));
        assert!(!s.held("rel-a"));
        s.keep("rel-a", P1, 0, &bytes(0, 60)).unwrap();
        s.keep("rel-a", P1, 60, &bytes(60, 40)).unwrap();
        s.keep("rel-a", P1, 200, &bytes(200, 50)).unwrap();
        assert!(!s.held("rel-a"), "the lone chunk is missing");
        s.keep("rel-a", C1, 0, &bytes(0, 30)).unwrap();
        assert!(s.held("rel-a"));
        assert_eq!(s.held_releases(), vec!["rel-a".to_string()]);
        assert_eq!(s.used(), 180);
        // Kept twice: nothing written.
        assert_eq!(s.keep("rel-a", P1, 10, &bytes(10, 20)).unwrap(), Kept { stored: false, evicted: vec![] });
    }

    #[test]
    fn only_game_data_of_a_named_release_goes_in() {
        let (_t, s) = store(1 << 20);
        s.want("rel-a", vec![r(P1, 0, 100)]);
        assert_eq!(s.keep("rel-b", P1, 0, &bytes(0, 10)), Err(KeepError::NotWanted));
        assert_eq!(s.keep("rel-a", P2, 0, &bytes(0, 10)), Err(KeepError::NotWanted));
        assert_eq!(s.keep("rel-a", P1, 500, &bytes(0, 10)), Err(KeepError::NotWanted));
        let img = format!("img/{}", "1".repeat(64));
        assert_eq!(s.keep("rel-a", &img, 0, &bytes(0, 10)), Err(KeepError::NotGameData));
        assert_eq!(s.keep("rel-a", P1, 0, &[]), Err(KeepError::NotGameData));
        assert_eq!(s.keep("rel-a", "packs/../x", 0, &bytes(0, 10)), Err(KeepError::NotGameData));
        assert!(!s.want("", vec![]));
        assert!(!s.want(&"x".repeat(129), vec![]));
        assert_eq!(s.used(), 0);
    }

    #[test]
    fn only_kept_bytes_are_answered() {
        let (_t, s) = store(1 << 20);
        s.want("rel-a", vec![r(P1, 0, 100), r(P1, 150, 50)]);
        s.keep("rel-a", P1, 0, &bytes(0, 60)).unwrap();
        s.keep("rel-a", P1, 60, &bytes(60, 40)).unwrap();
        s.keep("rel-a", P1, 150, &bytes(150, 50)).unwrap();
        // Across two kept pieces.
        let p = s.plan(P1, Some("bytes=10-89")).unwrap();
        assert_eq!(p.len(), 80);
        assert_eq!(p.parts.len(), 2);
        assert!(s.plan(P1, Some("bytes=0-99")).is_some());
        assert!(s.plan(P1, Some("bytes=150-199")).is_some());
        // The gap, a byte past, no range, open and suffix ranges, several ranges, another object.
        for h in [Some("bytes=90-160"), Some("bytes=0-100"), Some("bytes=100-149"), None, Some("bytes=150-"), Some("bytes=-10"), Some("bytes=0-1,5-6"), Some("bytes=200-209")] {
            assert!(s.plan(P1, h).is_none(), "{h:?}");
        }
        assert!(s.plan(P2, Some("bytes=0-9")).is_none());
        assert!(s.plan(&format!("img/{}", "1".repeat(64)), Some("bytes=0-9")).is_none());
        assert!(s.covers(P1, 0, 100) && !s.covers(P1, 0, 101) && !s.covers(P1, 0, 0));
    }

    #[tokio::test]
    async fn the_answer_is_the_kept_bytes() {
        let (_t, s) = store(1 << 20);
        let len = 200_000u64;
        s.want("rel-a", vec![r(P1, 1000, len)]);
        s.keep("rel-a", P1, 1000, &bytes(1000, 70_000)).unwrap();
        s.keep("rel-a", P1, 71_000, &bytes(71_000, len - 70_000)).unwrap();
        let res = s.plan(P1, Some("bytes=1500-150999")).unwrap().serve(ticket(), crate::http::NoProgress).await;
        assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(res.headers()["content-range"], "bytes 1500-150999/*");
        assert_eq!(res.headers()["content-length"], "149500");
        assert_eq!(res.headers()["cache-control"], "public, max-age=31536000, immutable");
        let body = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        assert_eq!(body.as_ref(), bytes(1500, 149_500).as_slice());
    }

    #[test]
    fn the_cap_drops_the_release_shared_least_recently() {
        let (_t, s) = store(300);
        s.want("old", vec![r(P1, 0, 100)]);
        s.want("mid", vec![r(P2, 0, 100)]);
        s.want("new", vec![r(C1, 0, 100)]);
        s.keep("old", P1, 0, &bytes(0, 100)).unwrap();
        s.keep("mid", P2, 0, &bytes(0, 100)).unwrap();
        s.keep("new", C1, 0, &bytes(0, 100)).unwrap();
        // "old" is served, so "mid" is now the least recently shared.
        assert!(s.plan(P1, Some("bytes=0-9")).is_some());
        s.want("next", vec![r(P1, 100, 100)]);
        let kept = s.keep("next", P1, 100, &bytes(100, 100)).unwrap();
        assert_eq!(kept.evicted, vec!["mid".to_string()]);
        assert!(s.plan(P2, Some("bytes=0-9")).is_none());
        assert_eq!(s.held_releases(), vec!["new".to_string(), "next".to_string(), "old".to_string()]);
        assert_eq!(s.used(), 300);
        // Lowering the cap drops the oldest until it holds.
        assert_eq!(s.set_cap(150), vec!["new".to_string(), "old".to_string()]);
        assert_eq!(s.held_releases(), vec!["next".to_string()]);
        assert_eq!(s.used(), 100);
    }

    #[test]
    fn shared_bytes_stay_while_another_release_uses_them() {
        let (_t, s) = store(1 << 20);
        // An older and a newer build sharing the first half of one pack.
        s.want("v1", vec![r(P1, 0, 100)]);
        s.want("v2", vec![r(P1, 0, 50), r(P2, 0, 50)]);
        s.keep("v1", P1, 0, &bytes(0, 100)).unwrap();
        assert!(s.held("v1") && !s.held("v2"));
        s.keep("v2", P2, 0, &bytes(0, 50)).unwrap();
        assert!(s.held("v2"), "v1's bytes count for v2 too");
        s.forget("v1");
        assert!(s.held("v2"));
        assert!(s.plan(P1, Some("bytes=0-49")).is_some());
        s.forget("v2");
        assert_eq!(s.used(), 0);
        assert!(s.plan(P1, Some("bytes=0-9")).is_none());
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let (_t, s) = store(100);
        s.want("big", vec![r(P1, 0, 500)]);
        assert_eq!(s.keep("big", P1, 0, &bytes(0, 101)), Err(KeepError::Full));
        s.keep("big", P1, 0, &bytes(0, 100)).unwrap();
        // Its own bytes are never dropped for itself.
        assert_eq!(s.keep("big", P1, 100, &bytes(100, 10)), Err(KeepError::Full));
        assert_eq!(s.used(), 100);
        assert_eq!(s.releases(), vec!["big".to_string()]);
    }

    #[test]
    fn a_wider_range_replaces_the_ones_inside_it() {
        let (_t, s) = store(1 << 20);
        s.want("a", vec![r(P1, 0, 100)]);
        s.keep("a", P1, 10, &bytes(10, 10)).unwrap();
        s.keep("a", P1, 40, &bytes(40, 10)).unwrap();
        s.keep("a", P1, 0, &bytes(0, 100)).unwrap();
        assert_eq!(s.used(), 100);
        assert_eq!(s.plan(P1, Some("bytes=0-99")).unwrap().parts.len(), 1);
    }

    #[test]
    fn it_reopens_as_it_was_and_drops_broken_files() {
        let tmp = tempfile::tempdir().unwrap();
        {
            let s = HeldStore::open(tmp.path(), 1 << 20).unwrap();
            s.want("a", vec![r(P1, 0, 100)]);
            s.want("b", vec![r(C1, 0, 10)]);
            s.keep("a", P1, 0, &bytes(0, 100)).unwrap();
            s.keep("b", C1, 0, &bytes(0, 10)).unwrap();
            assert!(s.plan(P1, Some("bytes=0-0")).is_some());
            s.flush();
        }
        let dir = ObjectKey::parse(P1).unwrap().path_in(tmp.path());
        std::fs::write(dir.join("0-100.7.part"), b"half").unwrap();
        std::fs::write(dir.join("200-50"), b"short").unwrap();
        let cdir = ObjectKey::parse(C1).unwrap().path_in(tmp.path());
        std::fs::write(cdir.join("0-10"), b"cut").unwrap();
        let s = HeldStore::open(tmp.path(), 1 << 20).unwrap();
        assert_eq!(s.held_releases(), vec!["a".to_string()]);
        assert_eq!(s.used(), 100);
        assert_eq!(s.releases(), vec!["a".to_string(), "b".to_string()], "a was shared last");
        assert!(!dir.join("0-100.7.part").exists() && !dir.join("200-50").exists());
        // Reopening with a smaller cap drops releases at once.
        drop(s);
        let s = HeldStore::open(tmp.path(), 50).unwrap();
        assert_eq!(s.used(), 0);
        assert!(!s.releases().contains(&"a".to_string()));
    }

    #[test]
    fn a_manifest_names_its_ranges() {
        use kryoto_depot::manifest::{Chunk, Manifest};
        let mut m = Manifest::new(kryoto_depot::chunker::KDN);
        let id = |b: u8| kryoto_depot::ChunkId([b; 32]);
        m.packs = vec!["1".repeat(64)];
        m.chunks = vec![
            Chunk { id: id(1), size: 5, sealed: 40, pack: Some((0, 0)) },
            Chunk { id: id(2), size: 5, sealed: 60, pack: Some((0, 40)) },
            Chunk { id: id(3), size: 5, sealed: 10, pack: Some((0, 500)) },
        ];
        let got = ranges_of(&m);
        assert_eq!(got, vec![r(P1, 0, 100), r(P1, 500, 10)]);
    }
}
