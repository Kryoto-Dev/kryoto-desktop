//! Chunks already on this PC: the installed build an update starts from, a
//! Preload fetched from Steam, a game installed from an archive before KDN.
//!
//! Every byte read from here is checked against its chunk id before it is
//! used, so a file the player changed (a mod, a config) is simply not a match
//! and that chunk is downloaded instead.

use crate::chunker::{chunk_stream, Params};
use crate::id::ChunkId;
use crate::manifest::Manifest;
use crate::Result;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone)]
pub struct Place {
    pub path: PathBuf,
    pub offset: u64,
    pub len: u32,
}

/// Which files `LocalChunks::scan` reads, by relative path and size.
pub type Worth<'a> = &'a dyn Fn(&str, u64) -> bool;

#[derive(Debug, Default, Clone)]
pub struct LocalChunks {
    map: HashMap<ChunkId, Vec<Place>>,
}

impl LocalChunks {
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn has(&self, id: &ChunkId) -> bool {
        self.map.contains_key(id)
    }

    /// The places of `other` too, after this one's own.
    pub fn merge(&mut self, other: LocalChunks) {
        for (id, places) in other.map {
            self.map.entry(id).or_default().extend(places);
        }
    }

    pub fn add(&mut self, id: ChunkId, place: Place) {
        self.map.entry(id).or_default().push(place);
    }

    /// The chunks of a build installed in `dir` from `manifest`, where the
    /// manifest says they are. Nothing is read now; `read` checks each one.
    pub fn from_manifest(manifest: &Manifest, dir: &Path) -> Self {
        let mut out = LocalChunks::default();
        for f in &manifest.files {
            let path = join(dir, &f.path);
            for (c, offset) in manifest.placements(f) {
                let chunk = &manifest.chunks[c as usize];
                out.add(chunk.id, Place { path: path.clone(), offset, len: chunk.size });
            }
        }
        out
    }

    /// Cut every file under `dir` the way `params` says (a release's own
    /// chunking) and remember what is where: a Preload, or a game installed
    /// from an archive, then matches a manifest by chunk id. `only` limits it
    /// to the files worth reading (those with the same path as the release's,
    /// or any size the release has); none reads everything.
    pub fn scan(dir: &Path, params: Params, only: Option<Worth>, stop: Option<&AtomicBool>) -> Result<Self> {
        let (files, _, _) = crate::build::list(dir, &|_| false)?;
        let mut out = LocalChunks::default();
        for (rel, path, size) in files {
            if stop.is_some_and(|s| s.load(Ordering::SeqCst)) {
                return Err(crate::Error::Stopped);
            }
            if only.is_some_and(|keep| !keep(&rel, size)) {
                continue;
            }
            let Ok(file) = std::fs::File::open(&path) else { continue };
            let reader = std::io::BufReader::with_capacity(4 << 20, file);
            let mut found = Vec::new();
            // A file that stops being readable gives the chunks read so far.
            let _ = chunk_stream(reader, params, |p| {
                found.push((p.id, p.offset, p.data.len() as u32));
                Ok(())
            });
            for (id, offset, len) in found {
                out.add(id, Place { path: path.clone(), offset, len });
            }
        }
        Ok(out)
    }

    /// The chunk's bytes from the first place that still holds them.
    pub fn read(&self, id: &ChunkId) -> Option<Vec<u8>> {
        for place in self.map.get(id)? {
            if let Some(bytes) = read_chunk(&place.path, place.offset, id, place.len) {
                return Some(bytes);
            }
        }
        None
    }
}

/// `len` bytes of `path` at `offset`, if they are chunk `id`.
pub(crate) fn read_chunk(path: &Path, offset: u64, id: &ChunkId, len: u32) -> Option<Vec<u8>> {
    let mut f = std::fs::File::open(path).ok()?;
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; len as usize];
    f.read_exact(&mut buf).ok()?;
    (ChunkId::of(&buf) == *id).then_some(buf)
}

/// What a folder already has of a release: a Preload fetched from Steam, or a
/// game installed from an archive before KDN.
#[derive(Debug, Default, Clone)]
pub struct Adopted {
    /// Files (manifest indexes) that are the release's, byte for byte: left alone.
    pub same: Vec<u32>,
    /// The chunks found in the files that are not.
    pub chunks: LocalChunks,
}

/// Read each of `files` that is in `dir` under the release's path, once: cut
/// the release's way, it gives both the file's hash and its chunk ids.
/// `progress` gets the bytes read so far. A file that cannot be read is
/// simply not there.
pub fn adopt(manifest: &Manifest, dir: &Path, files: &[u32], stop: Option<&AtomicBool>, progress: &dyn Fn(u64)) -> Result<Adopted> {
    let stopped = || stop.is_some_and(|s| s.load(Ordering::SeqCst));
    let mut out = Adopted::default();
    let mut read = 0u64;
    for &fi in files {
        if stopped() {
            return Err(crate::Error::Stopped);
        }
        let f = &manifest.files[fi as usize];
        let path = join(dir, &f.path);
        if !std::fs::metadata(&path).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else { continue };
        let mut found = Vec::new();
        let cut = chunk_stream(std::io::BufReader::with_capacity(4 << 20, file), manifest.chunking, |p| {
            read += p.data.len() as u64;
            progress(read);
            found.push((p.id, p.offset, p.data.len() as u32));
            if stopped() {
                return Err(crate::Error::Stopped);
            }
            Ok(())
        });
        match cut {
            Ok((hash, size)) if size == f.size && hex::encode(hash) == f.sha256 => out.same.push(fi),
            Err(crate::Error::Stopped) => return Err(crate::Error::Stopped),
            // What was read before an error is still good: `read` checks it again.
            _ => found.into_iter().for_each(|(id, offset, len)| out.chunks.add(id, Place { path: path.clone(), offset, len })),
        }
    }
    Ok(out)
}

/// `dir` joined with a manifest path.
/// Whether `rel` can be written under `root` without passing through a
/// symbolic link or a junction inside it: a link left by an archive (7-Zip
/// makes them on Linux) or a mod would send the write outside the game.
/// The last part may not be a link either. `root` itself may be one.
pub fn no_links_below(root: &Path, rel: &str) -> bool {
    let mut at = root.to_path_buf();
    for part in rel.split('/') {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || is_reparse_point(&meta) {
                    return false;
                }
            }
            // Not there yet: nothing further down can be a link.
            Err(_) => return true,
        }
    }
    true
}

#[cfg(windows)]
fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_: &std::fs::Metadata) -> bool {
    false
}

pub fn join(dir: &Path, rel: &str) -> PathBuf {
    let mut p = dir.to_path_buf();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

#[cfg(test)]
mod link_tests {
    use super::*;

    #[test]
    fn a_link_inside_the_game_is_never_written_through() {
        let dir = std::env::temp_dir().join(format!("kdn-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("game/data")).unwrap();
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        assert!(no_links_below(&dir.join("game"), "data/a.pak"));
        assert!(no_links_below(&dir.join("game"), "new/dir/b.pak"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("outside"), dir.join("game/linked")).unwrap();
            assert!(!no_links_below(&dir.join("game"), "linked/c.pak"));
        }
        // Making a link on Windows needs a right not every account has.
        #[cfg(windows)]
        if std::os::windows::fs::symlink_dir(dir.join("outside"), dir.join("game/linked")).is_ok() {
            assert!(!no_links_below(&dir.join("game"), "linked/c.pak"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
