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
    pub fn scan(dir: &Path, params: Params, only: Option<&dyn Fn(&str, u64) -> bool>, stop: Option<&AtomicBool>) -> Result<Self> {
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
            chunk_stream(reader, params, |p| {
                found.push((p.id, p.offset, p.data.len() as u32));
                Ok(())
            })?;
            for (id, offset, len) in found {
                out.add(id, Place { path: path.clone(), offset, len });
            }
        }
        Ok(out)
    }

    /// The chunk's bytes from the first place that still holds them.
    pub fn read(&self, id: &ChunkId) -> Option<Vec<u8>> {
        for place in self.map.get(id)? {
            let Ok(mut f) = std::fs::File::open(&place.path) else { continue };
            if f.seek(SeekFrom::Start(place.offset)).is_err() {
                continue;
            }
            let mut buf = vec![0u8; place.len as usize];
            if f.read_exact(&mut buf).is_ok() && ChunkId::of(&buf) == *id {
                return Some(buf);
            }
        }
        None
    }
}

/// `dir` joined with a manifest path.
pub fn join(dir: &Path, rel: &str) -> PathBuf {
    let mut p = dir.to_path_buf();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}
