//! A game folder to chunks and a manifest: what Forge does after a build, and
//! the move does for every release already on Backblaze.
//!
//! The folder is read one file at a time, in name order (a hard disk reads one
//! place at a time best), cut into chunks, and each chunk new to the store is
//! sealed on worker threads and stored in the order it was read, so packs hold
//! the game front to back. A chunk this release already has, or that the
//! store's index says another release uploaded ([`Known`]: the stand-in's
//! file, or kryo.to's table asked over the network by Forge), is only pointed at.

use crate::chunker::{chunk_stream, Params, Piece};
use crate::id::ChunkId;
use crate::manifest::{Chunk, File, Manifest, Part};
use crate::pack::Packer;
use crate::store::{chunk_key, Known, KnownAt, Sink};
use crate::{Error, Result};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Instant;

/// Pieces read before the store is asked which it has: about this many bytes
/// or pieces (a folder of small files), whichever comes first.
const WINDOW_BYTES: usize = 64 << 20;
const WINDOW_PIECES: usize = 4096;

pub struct Options<'a> {
    pub chunking: Params,
    /// zstd level (`seal::LEVEL`); 0 stores chunks uncompressed.
    pub level: i32,
    /// Put new chunks in packs of about this size; none: one object per chunk.
    pub pack_target: Option<usize>,
    /// Sealing threads.
    pub threads: usize,
    /// Files left out (Forge's `SKIP_IN_ARCHIVE`), by relative path.
    pub skip: &'a (dyn Fn(&str) -> bool + Sync),
    pub parts: Vec<Part>,
    /// Which part a file belongs to; none: the base game.
    pub part_of: &'a (dyn Fn(&str) -> Option<String> + Sync),
    pub stop: Option<&'a AtomicBool>,
    /// Plain bytes read so far, as they are read.
    pub progress: &'a (dyn Fn(u64) + Sync),
}

impl Default for Options<'_> {
    fn default() -> Self {
        Options {
            chunking: crate::chunker::KDN,
            level: crate::seal::LEVEL,
            pack_target: Some(crate::pack::TARGET),
            threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16),
            skip: &|_| false,
            parts: Vec::new(),
            part_of: &|_| None,
            stop: None,
            progress: &|_| {},
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Report {
    pub files: u64,
    pub skipped_links: u64,
    pub plain_bytes: u64,
    /// Chunk cuts in all files, repeats included.
    pub pieces: u64,
    /// Distinct chunks in the release.
    pub chunks: u64,
    /// Bytes saved because a chunk repeats within the release.
    pub repeat_bytes: u64,
    /// Chunks the store already had from other releases.
    pub known_chunks: u64,
    pub known_plain: u64,
    /// What this build stored.
    pub new_chunks: u64,
    pub new_plain: u64,
    pub new_sealed: u64,
    pub packs: u64,
    pub seconds: f64,
    /// Time spent compressing and sealing, summed over threads.
    pub seal_seconds: f64,
}

struct Job {
    seq: u64,
    index: u32,
    id: ChunkId,
    data: Vec<u8>,
}

struct Sealed {
    seq: u64,
    index: u32,
    id: ChunkId,
    bytes: Vec<u8>,
}

/// What `list` finds: the files (relative path, full path, size), the empty
/// folders, and how many links were left out.
pub type Listing = (Vec<(String, std::path::PathBuf, u64)>, Vec<String>, u64);

/// Every file under `dir`, relative and `/`-separated, in name order; and the
/// empty folders.
pub fn list(dir: &Path, skip: &dyn Fn(&str) -> bool) -> Result<Listing> {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut links = 0;
    let mut walk = walkdir::WalkDir::new(dir).sort_by_file_name().min_depth(1).into_iter();
    while let Some(entry) = walk.next() {
        let entry = entry.map_err(|e| Error::other(format!("reading {}: {e}", dir.display())))?;
        let rel = entry.path().strip_prefix(dir).map_err(|e| Error::other(e.to_string()))?;
        let names: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
        // A name that is not text cannot be put in a manifest and come back the same.
        let rel = names.ok_or_else(|| Error::other(format!("{} has a name that is not valid text", rel.display())))?.join("/");
        let kind = entry.file_type();
        if skip(&rel) {
            if kind.is_dir() {
                walk.skip_current_dir();
            }
            continue;
        }
        if kind.is_symlink() {
            links += 1;
        } else if kind.is_dir() {
            if std::fs::read_dir(entry.path())?.next().is_none() {
                dirs.push(rel);
            }
        } else {
            let size = entry.metadata().map_err(|e| Error::other(e.to_string()))?.len();
            files.push((rel, entry.path().to_path_buf(), size));
        }
    }
    Ok((files, dirs, links))
}

pub fn build(dir: &Path, options: &Options, known: &dyn Known, sink: &dyn Sink) -> Result<(Manifest, Report)> {
    let started = Instant::now();
    let (listed, dirs, links) = list(dir, options.skip)?;
    for (rel, _, _) in &listed {
        crate::manifest::check_path(rel)?;
    }
    let mut manifest = Manifest::new(options.chunking);
    manifest.dirs = dirs;
    manifest.parts = options.parts.clone();
    let mut report = Report { skipped_links: links, ..Default::default() };

    // The manifest's chunk table: filled in by the reader (ids, sizes) and the
    // storer (sealed sizes, packs).
    let chunks: Mutex<Vec<Chunk>> = Mutex::new(Vec::new());
    let packs: Mutex<(Vec<String>, HashMap<String, u32>)> = Mutex::new((Vec::new(), HashMap::new()));
    let pack_index = |name: &str| -> u32 {
        let mut p = packs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&i) = p.1.get(name) {
            return i;
        }
        let i = p.0.len() as u32;
        p.0.push(name.to_string());
        p.1.insert(name.to_string(), i);
        i
    };
    let failure: Mutex<Option<Error>> = Mutex::new(None);
    let failed = AtomicBool::new(false);
    let seal_nanos = AtomicU64::new(0);
    let fail = |e: Error| {
        failed.store(true, Ordering::SeqCst);
        failure.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert(e);
    };
    let threads = options.threads.max(1);
    let (job_tx, job_rx) = mpsc::sync_channel::<Job>(threads * 2);
    let job_rx = Mutex::new(job_rx);
    // Bounded too: an upload slower than the disk must hold the reading back,
    // not pile the sealed game up in memory.
    let (done_tx, done_rx) = mpsc::sync_channel::<Sealed>(threads * 2);
    let mut new_stats = (0u64, 0u64, 0u64, 0u64); // chunks, plain, sealed, packs

    std::thread::scope(|scope| {
        for _ in 0..threads {
            let done_tx = done_tx.clone();
            let (job_rx, fail, failed, seal_nanos) = (&job_rx, &fail, &failed, &seal_nanos);
            scope.spawn(move || loop {
                let job = match job_rx.lock().unwrap_or_else(|p| p.into_inner()).recv() {
                    Ok(job) => job,
                    Err(_) => return,
                };
                if failed.load(Ordering::SeqCst) {
                    continue;
                }
                let t = Instant::now();
                match crate::seal::seal(&job.id, &job.data, options.level) {
                    Ok(bytes) => {
                        seal_nanos.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
                        let _ = done_tx.send(Sealed { seq: job.seq, index: job.index, id: job.id, bytes });
                    }
                    Err(e) => fail(e),
                }
            });
        }
        drop(done_tx);

        // The storer: in read order, into packs or objects.
        let (chunks, pack_index, fail, failed) = (&chunks, &pack_index, &fail, &failed);
        let storer = scope.spawn(move || {
            let mut waiting: BTreeMap<u64, Sealed> = BTreeMap::new();
            let mut next = 0u64;
            let mut packer = options.pack_target.map(Packer::new);
            let mut in_pack: Vec<u32> = Vec::new();
            let mut stats = (0u64, 0u64, 0u64, 0u64);
            let store = |s: Sealed, packer: &mut Option<Packer>, in_pack: &mut Vec<u32>, stats: &mut (u64, u64, u64, u64)| -> Result<()> {
                {
                    let mut c = chunks.lock().unwrap_or_else(|p| p.into_inner());
                    c[s.index as usize].sealed = s.bytes.len() as u32;
                    stats.0 += 1;
                    stats.1 += u64::from(c[s.index as usize].size);
                    stats.2 += s.bytes.len() as u64;
                }
                match packer {
                    Some(p) => {
                        in_pack.push(s.index);
                        if let Some(closed) = p.add(s.id, &s.bytes, sink)? {
                            place(&closed, in_pack, chunks, &pack_index);
                            stats.3 += 1;
                        }
                    }
                    None => sink.put(&chunk_key(&s.id), &s.bytes)?,
                }
                Ok(())
            };
            for s in done_rx.iter() {
                waiting.insert(s.seq, s);
                while let Some(s) = waiting.remove(&next) {
                    next += 1;
                    if failed.load(Ordering::SeqCst) {
                        continue;
                    }
                    if let Err(e) = store(s, &mut packer, &mut in_pack, &mut stats) {
                        fail(e);
                    }
                }
            }
            if !failed.load(Ordering::SeqCst) {
                if let Some(p) = packer.as_mut() {
                    match p.close(sink) {
                        Ok(Some(closed)) => {
                            place(&closed, &mut in_pack, chunks, &pack_index);
                            stats.3 += 1;
                        }
                        Ok(None) => {}
                        Err(e) => fail(e),
                    }
                }
            }
            stats
        });

        // The reader, on this thread. Pieces wait in a window until the store
        // is asked about all of them at once (one question per window, not per
        // chunk: kryo.to's index is a request away), then each is pointed at
        // where it is stored or sent to be sealed, in the order it was read.
        let mut seen: HashMap<ChunkId, u32> = HashMap::new();
        let mut seq = 0u64;
        let mut read_total = 0u64;
        let mut lists: Vec<Vec<u32>> = Vec::with_capacity(listed.len());
        let mut window: Vec<(usize, Piece)> = Vec::new();
        let mut window_bytes = 0usize;
        let mut settle = |window: &mut Vec<(usize, Piece)>, lists: &mut Vec<Vec<u32>>, report: &mut Report| -> Result<()> {
            let mut ask: Vec<ChunkId> = Vec::new();
            let mut asked = std::collections::HashSet::new();
            for (_, p) in window.iter() {
                if !seen.contains_key(&p.id) && asked.insert(p.id) {
                    ask.push(p.id);
                }
            }
            let answers: HashMap<ChunkId, KnownAt> = if ask.is_empty() {
                HashMap::new()
            } else {
                let found = known.find(&ask)?;
                if found.len() != ask.len() {
                    return Err(Error::other("the store's index answered for the wrong number of chunks"));
                }
                ask.iter().zip(found).filter_map(|(id, at)| at.map(|at| (*id, at))).collect()
            };
            for (file, piece) in window.drain(..) {
                if let Some(&i) = seen.get(&piece.id) {
                    report.repeat_bytes += piece.data.len() as u64;
                    lists[file].push(i);
                    continue;
                }
                let stored = answers.get(&piece.id);
                let index = {
                    let mut c = chunks.lock().unwrap_or_else(|p| p.into_inner());
                    let index = c.len() as u32;
                    c.push(Chunk {
                        id: piece.id,
                        size: piece.data.len() as u32,
                        sealed: stored.map(|s| s.sealed).unwrap_or(0),
                        pack: stored.and_then(|s| s.pack.as_ref()).map(|(name, off)| (pack_index(name), *off)),
                    });
                    index
                };
                seen.insert(piece.id, index);
                lists[file].push(index);
                if stored.is_some() {
                    report.known_chunks += 1;
                    report.known_plain += piece.data.len() as u64;
                    continue;
                }
                job_tx.send(Job { seq, index, id: piece.id, data: piece.data }).map_err(|_| Error::Stopped)?;
                seq += 1;
            }
            Ok(())
        };
        for (file_no, (rel, path, _)) in listed.iter().enumerate() {
            if failed.load(Ordering::SeqCst) || options.stop.is_some_and(|s| s.load(Ordering::SeqCst)) {
                break;
            }
            lists.push(Vec::new());
            let file = match std::fs::File::open(path) {
                Ok(f) => std::io::BufReader::with_capacity(4 << 20, f),
                Err(e) => {
                    fail(Error::other(format!("reading {rel}: {e}")));
                    break;
                }
            };
            let result = chunk_stream(file, options.chunking, |piece| {
                if failed.load(Ordering::SeqCst) || options.stop.is_some_and(|s| s.load(Ordering::SeqCst)) {
                    return Err(Error::Stopped);
                }
                read_total += piece.data.len() as u64;
                (options.progress)(read_total);
                report.pieces += 1;
                window_bytes += piece.data.len();
                window.push((file_no, piece));
                if window_bytes >= WINDOW_BYTES || window.len() >= WINDOW_PIECES {
                    window_bytes = 0;
                    settle(&mut window, &mut lists, &mut report)?;
                }
                Ok(())
            });
            match result {
                Ok((hash, size)) => {
                    report.files += 1;
                    report.plain_bytes += size;
                    manifest.files.push(File {
                        path: rel.clone(),
                        size,
                        sha256: hex::encode(hash),
                        exe: is_executable(path),
                        part: (options.part_of)(rel),
                        chunks: Vec::new(),
                    });
                }
                Err(Error::Stopped) => break,
                Err(e) => {
                    fail(Error::other(format!("reading {rel}: {e}")));
                    break;
                }
            }
        }
        if !failed.load(Ordering::SeqCst) && !options.stop.is_some_and(|s| s.load(Ordering::SeqCst)) {
            if let Err(e) = settle(&mut window, &mut lists, &mut report) {
                fail(e);
            }
        }
        for (f, list) in manifest.files.iter_mut().zip(lists) {
            f.chunks = list;
        }
        drop(job_tx);
        new_stats = storer.join().unwrap_or_default();
    });

    if let Some(e) = failure.into_inner().unwrap_or_else(|p| p.into_inner()) {
        return Err(e);
    }
    if options.stop.is_some_and(|s| s.load(Ordering::SeqCst)) {
        return Err(Error::Stopped);
    }
    manifest.chunks = chunks.into_inner().unwrap_or_else(|p| p.into_inner());
    manifest.packs = packs.into_inner().unwrap_or_else(|p| p.into_inner()).0;
    report.chunks = manifest.chunks.len() as u64;
    (report.new_chunks, report.new_plain, report.new_sealed, report.packs) = new_stats;
    report.seconds = started.elapsed().as_secs_f64();
    report.seal_seconds = seal_nanos.load(Ordering::Relaxed) as f64 / 1e9;
    manifest.validate()?;
    Ok((manifest, report))
}

/// A closed pack's chunks get their places in the manifest.
fn place(closed: &crate::pack::Closed, in_pack: &mut Vec<u32>, chunks: &Mutex<Vec<Chunk>>, pack_index: &dyn Fn(&str) -> u32) {
    let p = pack_index(&closed.name);
    let mut c = chunks.lock().unwrap_or_else(|e| e.into_inner());
    for (index, (_, offset)) in in_pack.drain(..).zip(&closed.chunks) {
        c[index as usize].pack = Some((p, *offset));
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

/// On Windows there is no executable bit; Linux-native files a game ships
/// (no extension, ELF) are marked by their first bytes.
#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    use std::io::Read;
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    if matches!(ext.as_deref(), Some("sh" | "x86_64" | "x86")) {
        return true;
    }
    let mut head = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"\x7fELF"
}
