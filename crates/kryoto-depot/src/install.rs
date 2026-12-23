//! Writing a game's files from its manifest, chunk by chunk, as the chunks arrive.
//!
//! [`Install::begin`] creates every file at its full size first (the room is
//! taken at the start, so a full disk shows up straight away, not at 97%).
//! Each chunk is then opened, checked against its id and written straight
//! into every place the manifest puts it ([`Install::accept`]): downloading and
//! installing are one step, and the files grow as they download.
//!
//! [`Install::checkpoint`] saves which chunks are done (in `.kdn-progress`
//! inside the folder being written), so after a pause, a crash or a power cut
//! [`Install::begin`] carries on with only the missing chunks. What was written
//! survives the app being killed by itself; only the PC going down can lose
//! it. Files of [`FLUSHED`] bytes or more are flushed to the disk before their
//! chunks are recorded. Flushing each of a game's 50,000 small files would take
//! longer than the download on a hard disk, so theirs are recorded as they are,
//! and read back and checked if the PC was restarted since.
//!
//! The network side is the caller's: [`Install::plan`] says which ranges of
//! which stored objects to fetch, and [`Install::run`] is a plain driver for a
//! [`Source`] (the tests, the move's proof install). Kryoto Desktop drives it
//! over HTTP (`src-tauri/src/kdn.rs`).

use crate::local::{join, LocalChunks};
use crate::manifest::Manifest;
use crate::store::{location, Source};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The progress file inside the folder being written.
pub const PROGRESS_FILE: &str = ".kdn-progress";

/// Files this big are flushed at every checkpoint; smaller ones are checked
/// after a restart of the PC instead.
pub const FLUSHED: u64 = 1 << 20;

/// One request: a range of one stored object holding one or more chunks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetch {
    pub key: String,
    pub offset: u64,
    pub len: u64,
    /// `(chunk index, its offset inside this range, its sealed length)`, in order.
    pub chunks: Vec<(u32, u64, u32)>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    manifest: String,
    /// The files being written, so another selection (other parts ticked)
    /// starts over rather than trusting the wrong list.
    files: Vec<u32>,
    /// One bit per chunk of the manifest, hex: written.
    done: String,
    /// Which start of the PC it was saved in (`boot_id`).
    #[serde(default)]
    boot: Option<String>,
}

pub struct Install {
    manifest: Arc<Manifest>,
    manifest_id: String,
    root: PathBuf,
    files: Vec<u32>,
    /// Where each chunk goes: `(file index, offset)`.
    targets: HashMap<u32, Vec<(u32, u64)>>,
    /// Every chunk to write, in the order the files want them.
    order: Vec<u32>,
    done: Mutex<Vec<bool>>,
    /// Big files written to since the last checkpoint.
    touched: Mutex<HashSet<u32>>,
    /// One checkpoint at a time: a second one finding nothing left to flush
    /// must not record chunks the first is still flushing.
    checkpointing: Mutex<()>,
    handles: Mutex<Vec<(u32, Arc<std::fs::File>)>>,
    keep_progress: bool,
    written: AtomicU64,
    total: u64,
}

/// Files kept open for writing at once; more are reopened as needed.
const OPEN_FILES: usize = 64;

impl Install {
    /// Whether `root` holds this very install, begun before. When it does not,
    /// whatever is in there is something else's leftovers, for the caller to
    /// clear before `begin`: `begin` never deletes a file it does not know.
    pub fn resumes(manifest: &Manifest, manifest_id: &str, root: &Path, files: &[u32]) -> bool {
        let mut files = files.to_vec();
        files.sort_unstable();
        files.dedup();
        read_progress(root, manifest_id, &files, manifest.chunks.len()).is_some()
    }

    /// Start, or carry on, writing `files` (manifest indexes) of `manifest`
    /// into `root`. A progress file for the same manifest and files is taken
    /// up: its chunks count as written, and files that went missing or changed
    /// size meanwhile are created again with their chunks to fetch again.
    pub fn begin(manifest: Arc<Manifest>, manifest_id: &str, root: &Path, files: Vec<u32>) -> Result<Install> {
        let mut install = Install::plain(manifest, manifest_id, root, files, true);
        install.targets = install.all_targets();
        install.order = order_of(&install.manifest, &install.files, &install.targets);
        install.total = install.target_bytes();
        std::fs::create_dir_all(root)?;
        let saved = read_progress(root, &install.manifest_id, &install.files, install.manifest.chunks.len());
        let mut done = vec![false; install.manifest.chunks.len()];
        let mut lost: HashSet<u32> = HashSet::new();
        if let Some((bits, _)) = &saved {
            done.copy_from_slice(bits);
        }
        for &fi in &install.files {
            let f = &install.manifest.files[fi as usize];
            let path = join(root, &f.path);
            let fine = saved.is_some() && std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == f.size);
            if !fine {
                lost.insert(fi);
            }
        }
        // A chunk is done only while every file it goes into is.
        if !lost.is_empty() {
            for (&c, places) in &install.targets {
                if places.iter().any(|(fi, _)| lost.contains(fi)) {
                    done[c as usize] = false;
                }
            }
        }
        if saved.as_ref().is_some_and(|(_, same_boot)| !same_boot) {
            install.doubt_small_files(&mut done);
        }
        // Recorded before a lost file is made again at its full size: killed in
        // between, it would look whole next time with nothing in it.
        install.save_progress(&done)?;
        for &fi in install.files.iter().filter(|fi| lost.contains(fi)) {
            let f = &install.manifest.files[fi as usize];
            let path = join(root, &f.path);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let file = std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&path)?;
            reserve(&file, f.size).map_err(|e| Error::other(format!("{}: {e}", f.path)))?;
        }
        for d in &install.manifest.dirs {
            std::fs::create_dir_all(join(root, d))?;
        }
        let written: u64 = install.targets.iter().filter(|(c, _)| done[**c as usize]).map(|(c, p)| u64::from(install.manifest.chunks[*c as usize].size) * p.len() as u64).sum();
        install.written.store(written, Ordering::SeqCst);
        *install.done.lock().unwrap_or_else(|p| p.into_inner()) = done;
        Ok(install)
    }

    /// Put back only the chunks `bad` names, `(file index, chunk position in
    /// that file)`, in a game already in `root` ("Verify integrity of game files").
    pub fn repair(manifest: Arc<Manifest>, manifest_id: &str, root: &Path, bad: &[(u32, Vec<usize>)]) -> Result<Install> {
        let files: Vec<u32> = bad.iter().map(|(f, _)| *f).collect();
        let mut install = Install::plain(manifest, manifest_id, root, files, false);
        let mut targets: HashMap<u32, Vec<(u32, u64)>> = HashMap::new();
        for (fi, positions) in bad {
            let f = &install.manifest.files[*fi as usize];
            if !crate::local::no_links_below(root, &f.path) {
                return Err(Error::other(format!("{}: a link inside the game's folder points elsewhere, so it is not written through", f.path)));
            }
            let path = join(root, &f.path);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // A file marked read-only is still the release's to put back.
            #[cfg(windows)]
            if let Ok(meta) = std::fs::metadata(&path) {
                let mut p = meta.permissions();
                if p.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    p.set_readonly(false);
                    let _ = std::fs::set_permissions(&path, p);
                }
            }
            let file = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&path).map_err(|e| Error::other(format!("{}: {e}", f.path)))?;
            if file.metadata()?.len() != f.size {
                file.set_len(f.size)?;
            }
            let wanted: HashSet<usize> = positions.iter().copied().collect();
            for (n, (c, offset)) in install.manifest.placements(f).enumerate() {
                if wanted.contains(&n) {
                    targets.entry(c).or_default().push((*fi, offset));
                }
            }
        }
        install.targets = targets;
        install.order = order_of(&install.manifest, &install.files, &install.targets);
        install.total = install.target_bytes();
        let done = (0..install.manifest.chunks.len() as u32).map(|c| !install.targets.contains_key(&c)).collect();
        *install.done.lock().unwrap_or_else(|p| p.into_inner()) = done;
        Ok(install)
    }

    /// The PC went down since the progress was saved: chunks in files too
    /// small to have been flushed count only if they are really there.
    fn doubt_small_files(&self, done: &mut [bool]) {
        for (&c, places) in &self.targets {
            if !done[c as usize] {
                continue;
            }
            let chunk = &self.manifest.chunks[c as usize];
            done[c as usize] = places.iter().all(|&(fi, offset)| {
                let f = &self.manifest.files[fi as usize];
                f.size >= FLUSHED || crate::local::read_chunk(&join(&self.root, &f.path), offset, &chunk.id, chunk.size).is_some()
            });
        }
    }

    fn plain(manifest: Arc<Manifest>, manifest_id: &str, root: &Path, mut files: Vec<u32>, keep_progress: bool) -> Install {
        files.sort_unstable();
        files.dedup();
        Install {
            manifest,
            manifest_id: manifest_id.to_string(),
            root: root.to_path_buf(),
            files,
            targets: HashMap::new(),
            order: Vec::new(),
            done: Mutex::new(Vec::new()),
            touched: Mutex::new(HashSet::new()),
            checkpointing: Mutex::new(()),
            handles: Mutex::new(Vec::new()),
            keep_progress,
            written: AtomicU64::new(0),
            total: 0,
        }
    }

    fn all_targets(&self) -> HashMap<u32, Vec<(u32, u64)>> {
        let mut targets: HashMap<u32, Vec<(u32, u64)>> = HashMap::new();
        for &fi in &self.files {
            let f = &self.manifest.files[fi as usize];
            for (c, offset) in self.manifest.placements(f) {
                targets.entry(c).or_default().push((fi, offset));
            }
        }
        targets
    }

    fn target_bytes(&self) -> u64 {
        self.targets.iter().map(|(c, p)| u64::from(self.manifest.chunks[*c as usize].size) * p.len() as u64).sum()
    }

    pub fn manifest(&self) -> &Arc<Manifest> {
        &self.manifest
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn files(&self) -> &[u32] {
        &self.files
    }

    /// Plain bytes written into the files so far, and in all.
    pub fn progress(&self) -> (u64, u64) {
        (self.written.load(Ordering::SeqCst), self.total)
    }

    fn done_now(&self) -> Vec<bool> {
        self.done.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The chunks still to write, in the order the files want them.
    pub fn remaining(&self) -> Vec<u32> {
        let done = self.done.lock().unwrap_or_else(|p| p.into_inner());
        self.order.iter().copied().filter(|c| !done[*c as usize]).collect()
    }

    /// Whether chunk `index` is written (a retry asks again only for the rest).
    pub fn is_done(&self, index: u32) -> bool {
        self.done.lock().unwrap_or_else(|p| p.into_inner()).get(index as usize).copied().unwrap_or(false)
    }

    pub fn is_complete(&self) -> bool {
        self.remaining().is_empty()
    }

    /// Sealed bytes still to download.
    pub fn to_download(&self) -> u64 {
        self.remaining().iter().map(|c| u64::from(self.manifest.chunks[*c as usize].sealed)).sum()
    }

    /// Write every missing chunk that `local` has (an installed build, a
    /// Preload), checked against its id as it is read. Read in file order, one
    /// at a time: a hard disk reads one place at a time best. Returns the
    /// plain bytes written this way.
    pub fn fill_from(&self, local: &LocalChunks, stop: Option<&AtomicBool>, progress: &dyn Fn(u64)) -> Result<u64> {
        let mut filled = 0u64;
        for c in self.remaining() {
            if stop.is_some_and(|s| s.load(Ordering::SeqCst)) {
                return Err(Error::Stopped);
            }
            let id = self.manifest.chunks[c as usize].id;
            if !local.has(&id) {
                continue;
            }
            if let Some(plain) = local.read(&id) {
                filled += self.write_plain(c, &plain)?;
                progress(filled);
            }
        }
        Ok(filled)
    }

    /// What to fetch for the chunks still missing: ranges of packs, with
    /// neighbours joined into one request while the gap between them is at
    /// most `max_gap` bytes (downloaded and thrown away) and the request at
    /// most `max_span`; a chunk stored as its own object is a request of its
    /// own. In the order the files want them.
    pub fn plan(&self, max_span: u64, max_gap: u64) -> Vec<Fetch> {
        let remaining = self.remaining();
        let rank: HashMap<u32, usize> = remaining.iter().enumerate().map(|(i, c)| (*c, i)).collect();
        let mut by_key: BTreeMap<String, Vec<(u64, u32, u32)>> = BTreeMap::new();
        for &c in &remaining {
            let chunk = &self.manifest.chunks[c as usize];
            let at = location(&self.manifest, chunk);
            by_key.entry(at.key).or_default().push((at.offset, c, at.len));
        }
        let mut out: Vec<(usize, Fetch)> = Vec::new();
        for (key, mut list) in by_key {
            list.sort_unstable();
            list.dedup_by_key(|e| e.0);
            let mut current: Option<Fetch> = None;
            for (offset, c, len) in list {
                let end = offset + u64::from(len);
                if let Some(f) = current.as_mut() {
                    let f_end = f.offset + f.len;
                    if offset >= f_end && offset - f_end <= max_gap && end - f.offset <= max_span {
                        f.chunks.push((c, offset - f.offset, len));
                        f.len = end - f.offset;
                        continue;
                    }
                    let first = f.chunks.iter().map(|(c, _, _)| rank[c]).min().unwrap_or(0);
                    out.push((first, current.take().expect("checked")));
                }
                current = Some(Fetch { key: key.clone(), offset, len: u64::from(len), chunks: vec![(c, 0, len)] });
            }
            if let Some(f) = current {
                let first = f.chunks.iter().map(|(c, _, _)| rank[c]).min().unwrap_or(0);
                out.push((first, f));
            }
        }
        out.sort_by_key(|(first, _)| *first);
        out.into_iter().map(|(_, f)| f).collect()
    }

    /// One chunk's sealed bytes arrived: open them, check them, write them to
    /// every place they go. Returns the plain bytes written. A chunk that does
    /// not open or match is refused and stays missing.
    pub fn accept(&self, index: u32, sealed: &[u8]) -> Result<u64> {
        let chunk = self.manifest.chunks.get(index as usize).ok_or_else(|| Error::other("no such chunk"))?;
        let plain = crate::seal::open(&chunk.id, sealed, chunk.size)?;
        self.write_plain(index, &plain)
    }

    /// The bytes of a whole fetched range (or as much of it as arrived): each
    /// chunk inside that is complete is accepted. Returns the chunks that
    /// were damaged; those that did not arrive simply stay missing.
    pub fn accept_range(&self, fetch: &Fetch, bytes: &[u8]) -> Result<Vec<u32>> {
        let mut damaged = Vec::new();
        for &(c, at, len) in &fetch.chunks {
            let (at, end) = (at as usize, at as usize + len as usize);
            if end > bytes.len() {
                break;
            }
            match self.accept(c, &bytes[at..end]) {
                Ok(_) => {}
                Err(Error::BadChunk(_)) => damaged.push(c),
                Err(e) => return Err(e),
            }
        }
        Ok(damaged)
    }

    fn write_plain(&self, index: u32, plain: &[u8]) -> Result<u64> {
        let Some(places) = self.targets.get(&index) else { return Ok(0) };
        if self.done.lock().unwrap_or_else(|p| p.into_inner())[index as usize] {
            return Ok(0);
        }
        let mut wrote = 0u64;
        for &(fi, offset) in places {
            let file = self.handle(fi)?;
            let f = &self.manifest.files[fi as usize];
            write_at(&file, plain, offset).map_err(|e| Error::other(format!("writing {}: {e}", f.path)))?;
            if f.size >= FLUSHED {
                self.touched.lock().unwrap_or_else(|p| p.into_inner()).insert(fi);
            }
            wrote += plain.len() as u64;
        }
        // Done only once it is written, so a checkpoint never records a chunk
        // whose file it did not sync.
        let mut done = self.done.lock().unwrap_or_else(|p| p.into_inner());
        if done[index as usize] {
            return Ok(0);
        }
        done[index as usize] = true;
        drop(done);
        self.written.fetch_add(wrote, Ordering::SeqCst);
        Ok(wrote)
    }

    fn handle(&self, fi: u32) -> Result<Arc<std::fs::File>> {
        let mut handles = self.handles.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(pos) = handles.iter().position(|(f, _)| *f == fi) {
            let entry = handles.remove(pos);
            let file = entry.1.clone();
            handles.push(entry);
            return Ok(file);
        }
        let path = join(&self.root, &self.manifest.files[fi as usize].path);
        let file = Arc::new(std::fs::OpenOptions::new().write(true).open(&path).map_err(|e| Error::other(format!("{}: {e}", path.display())))?);
        if handles.len() >= OPEN_FILES {
            handles.remove(0);
        }
        handles.push((fi, file.clone()));
        Ok(file)
    }

    /// Put what was written on the disk itself, then record it as done.
    pub fn checkpoint(&self) -> Result<()> {
        let _one = self.checkpointing.lock().unwrap_or_else(|p| p.into_inner());
        let done = self.done_now();
        let mut touched: Vec<u32> = self.touched.lock().unwrap_or_else(|p| p.into_inner()).drain().collect();
        while let Some(fi) = touched.pop() {
            if let Err(e) = self.handle(fi).and_then(|f| Ok(f.sync_data()?)) {
                // Still to flush: the next checkpoint must not take them as done.
                let mut left = self.touched.lock().unwrap_or_else(|p| p.into_inner());
                left.insert(fi);
                left.extend(touched);
                return Err(e);
            }
        }
        self.save_progress(&done)
    }

    /// Every chunk is in: sync, mark executables and check every size. The
    /// progress file stays until the files are where they belong
    /// ([`forget_progress`]), so a finished download waiting to be moved into
    /// place is not fetched again.
    pub fn finish(&self) -> Result<()> {
        let left = self.remaining().len();
        if left > 0 {
            return Err(Error::other(format!("{left} chunks are still missing")));
        }
        self.checkpoint()?;
        self.handles.lock().unwrap_or_else(|p| p.into_inner()).clear();
        for &fi in &self.files {
            let f = &self.manifest.files[fi as usize];
            let path = join(&self.root, &f.path);
            let len = std::fs::metadata(&path)?.len();
            if len != f.size {
                return Err(Error::other(format!("{} is {len} bytes, not {}", f.path, f.size)));
            }
            #[cfg(unix)]
            if f.exe {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&path)?.permissions().mode();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode | 0o755))?;
            }
        }
        Ok(())
    }

    fn save_progress(&self, done: &[bool]) -> Result<()> {
        if !self.keep_progress {
            return Ok(());
        }
        let mut raw = vec![0u8; done.len().div_ceil(8)];
        for (i, d) in done.iter().enumerate() {
            if *d {
                raw[i / 8] |= 1 << (i % 8);
            }
        }
        let saved = Saved { manifest: self.manifest_id.clone(), files: self.files.clone(), done: hex::encode(raw), boot: boot_id() };
        let json = serde_json::to_vec(&saved).map_err(|e| Error::other(e.to_string()))?;
        let path = self.root.join(PROGRESS_FILE);
        let tmp = self.root.join(format!("{PROGRESS_FILE}.tmp"));
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
        }
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    /// A plain driver: fetch everything missing from `source` on `threads`
    /// threads, checkpointing as it goes. A damaged chunk is fetched again,
    /// up to three rounds, then the install fails naming it.
    pub fn run(&self, source: &dyn Source, threads: usize, stop: Option<&AtomicBool>) -> Result<()> {
        let mut last_bad: Vec<u32> = Vec::new();
        for _round in 0..3 {
            let fetches = self.plan(32 << 20, 256 << 10);
            if fetches.is_empty() {
                break;
            }
            let bad = Mutex::new(Vec::new());
            crate::parallel(threads, fetches.len(), |i| {
                if stop.is_some_and(|s| s.load(Ordering::SeqCst)) {
                    return Err(Error::Stopped);
                }
                let f = &fetches[i];
                let bytes = source.get(&f.key, f.offset, f.len)?;
                let damaged = self.accept_range(f, &bytes)?;
                bad.lock().unwrap_or_else(|p| p.into_inner()).extend(damaged);
                Ok(())
            })?;
            self.checkpoint()?;
            last_bad = bad.into_inner().unwrap_or_else(|p| p.into_inner());
        }
        if let Some(c) = last_bad.first().filter(|_| !self.is_complete()) {
            return Err(Error::BadChunk(self.manifest.chunks[*c as usize].id.hex()));
        }
        if !self.is_complete() {
            return Err(Error::other(format!("{} chunks could not be fetched", self.remaining().len())));
        }
        self.finish()?;
        forget_progress(&self.root);
        Ok(())
    }
}

/// The files are in place: the progress file has done its work. What it held is
/// for [`put_progress_back`], when they could not go where they belong after all.
pub fn forget_progress(root: &Path) -> Option<Vec<u8>> {
    let file = root.join(PROGRESS_FILE);
    let held = std::fs::read(&file).ok();
    let _ = std::fs::remove_file(file);
    held
}

/// The files stay in `root` for another try, so what is written there counts
/// again. One gone from there meanwhile is fetched again ([`Install::begin`]).
pub fn put_progress_back(root: &Path, held: Option<&[u8]>) {
    if let Some(held) = held {
        let _ = std::fs::write(root.join(PROGRESS_FILE), held);
    }
}

/// The chunks a progress file in `root` says are written, and whether the PC
/// has stayed up since. None when there is none for this manifest and these files.
fn read_progress(root: &Path, manifest_id: &str, files: &[u32], chunks: usize) -> Option<(Vec<bool>, bool)> {
    let saved: Saved = serde_json::from_slice(&std::fs::read(root.join(PROGRESS_FILE)).ok()?).ok()?;
    if saved.manifest != manifest_id || saved.files != files {
        return None;
    }
    let raw = hex::decode(saved.done).ok()?;
    let done = (0..chunks).map(|i| raw.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0)).collect();
    Some((done, same_boot(boot_id(), saved.boot)))
}

/// Ids are equal; start times are, give or take the clock being set right
/// (set further, the small files are read back for nothing, which is harmless).
fn same_boot(now: Option<String>, then: Option<String>) -> bool {
    match (now, then) {
        (Some(a), Some(b)) => match (a.parse::<i64>(), b.parse::<i64>()) {
            (Ok(a), Ok(b)) => a.abs_diff(b) <= 10,
            _ => a == b,
        },
        _ => false,
    }
}

/// This start of the PC, the same until it goes down. None when it cannot be
/// told, which only means small files are read back on every resume.
#[cfg(target_os = "linux")]
fn boot_id() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok().map(|t| t.trim().to_string())
}

/// Windows has no such id that is always kept (the prefetcher's counter stops
/// when its service is off): the second it started, by the clock.
#[cfg(windows)]
fn boot_id() -> Option<String> {
    // SAFETY: takes nothing and only returns a count.
    let up = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(now.saturating_sub(up).to_string())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn boot_id() -> Option<String> {
    None
}

/// Make `file` `size` bytes long with the room really taken. Windows does that
/// for a plain `set_len`; on Linux that makes a hole that fills the disk up
/// halfway through the download, so the blocks are asked for (a file system
/// that cannot, like some network ones, gets the hole).
fn reserve(file: &std::fs::File, size: u64) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    if size > 0 {
        use std::os::fd::AsRawFd;
        // SAFETY: a plain call on a file that is open for writing.
        let code = unsafe { libc::fallocate64(file.as_raw_fd(), 0, 0, size as i64) };
        if code != 0 {
            let e = std::io::Error::last_os_error();
            if !matches!(e.raw_os_error(), Some(libc::EOPNOTSUPP | libc::ENOSYS | libc::EINVAL)) {
                return Err(e);
            }
        }
    }
    file.set_len(size)
}

/// Each chunk once, in the order of the first file and offset it goes to.
fn order_of(manifest: &Manifest, files: &[u32], targets: &HashMap<u32, Vec<(u32, u64)>>) -> Vec<u32> {
    let wanted: HashSet<(u32, u64)> = targets.values().flatten().copied().collect();
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(targets.len());
    for &fi in files {
        for (c, offset) in manifest.placements(&manifest.files[fi as usize]) {
            if wanted.contains(&(fi, offset)) && seen.insert(c) {
                out.push(c);
            }
        }
    }
    out
}

/// All of `buf` at `offset`, without moving a shared cursor: chunks of one
/// file are written from several threads at once.
fn write_at(file: &std::fs::File, mut buf: &[u8], mut offset: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_write(file, buf, offset)?;
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::write_at(file, buf, offset)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::WriteZero, "the disk took nothing"));
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}
