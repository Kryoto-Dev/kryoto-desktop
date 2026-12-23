//! Where chunks, packs and manifests are kept, by key.
//!
//! The same keys on Mocha, on the local stand-in (`scripts/kdn-standin.mjs`
//! serves a [`FolderStore`] over HTTP) and in the tests:
//!
//! - `chunks/<2 hex>/<object name>`: one sealed chunk
//! - `packs/<name>`: sealed chunks end to end; the manifest gives each one's offset
//! - `manifests/<id>.kdnm`: a signed manifest

use crate::id::ChunkId;
use crate::manifest::{Chunk, Manifest};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub fn chunk_key(id: &ChunkId) -> String {
    let name = id.object_name();
    format!("chunks/{}/{}", &name[..2], name)
}

pub fn pack_key(name: &str) -> String {
    format!("packs/{name}")
}

pub fn manifest_key(id: &str) -> String {
    format!("manifests/{id}.kdnm")
}

/// Where one chunk's sealed bytes are: an object, and the range of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub key: String,
    pub offset: u64,
    pub len: u32,
}

pub fn location(manifest: &Manifest, chunk: &Chunk) -> Location {
    match chunk.pack {
        Some((pack, offset)) => Location { key: pack_key(&manifest.packs[pack as usize]), offset, len: chunk.sealed },
        None => Location { key: chunk_key(&chunk.id), offset: 0, len: chunk.sealed },
    }
}

/// Somewhere to put what a build makes.
pub trait Sink: Sync {
    fn put(&self, key: &str, data: &[u8]) -> Result<()>;
}

/// Somewhere to read stored bytes from.
pub trait Source: Sync {
    fn get(&self, key: &str, offset: u64, len: u64) -> Result<Vec<u8>>;
}

/// Takes everything and keeps nothing: for measuring.
pub struct NullSink;

impl Sink for NullSink {
    fn put(&self, _key: &str, _data: &[u8]) -> Result<()> {
        Ok(())
    }
}

/// Where a chunk already stored lives, as the store's index says: how a build
/// reuses chunks other releases (of any game) already uploaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stored {
    pub sealed: u32,
    /// `(pack name's index in `Index::packs`, offset)`, or none for its own object.
    pub pack: Option<(u32, u64)>,
}

/// Where a chunk is stored already, as a [`Known`] answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownAt {
    pub sealed: u32,
    /// The pack's name and the chunk's offset in it; none: an object of its own.
    pub pack: Option<(String, u64)>,
}

/// Which chunks a store has already, from any release of any game: a build
/// points at those instead of storing them again. Asked a window of ids at a
/// time (kryo.to's answer is a request away).
pub trait Known: Sync {
    /// One answer per id, in order.
    fn find(&self, ids: &[ChunkId]) -> Result<Vec<Option<KnownAt>>>;
}

impl Known for Index {
    fn find(&self, ids: &[ChunkId]) -> Result<Vec<Option<KnownAt>>> {
        Ok(ids
            .iter()
            .map(|id| {
                self.chunks.get(id).map(|s| KnownAt { sealed: s.sealed, pack: s.pack.map(|(p, off)| (self.packs[p as usize].clone(), off)) })
            })
            .collect())
    }
}

/// Every chunk a store holds. kryo.to keeps this as a table (with reference
/// counts, so a chunk goes only when no release uses it); the stand-in keeps
/// it in `index.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Index {
    pub packs: Vec<String>,
    pub chunks: HashMap<ChunkId, Stored>,
}

impl Index {
    /// What a manifest put where, added to the index.
    pub fn absorb(&mut self, manifest: &Manifest) {
        let mut pack_at = HashMap::new();
        for (i, name) in self.packs.iter().enumerate() {
            pack_at.insert(name.clone(), i as u32);
        }
        for c in &manifest.chunks {
            let pack = c.pack.map(|(p, off)| {
                let name = &manifest.packs[p as usize];
                let i = *pack_at.entry(name.clone()).or_insert_with(|| {
                    self.packs.push(name.clone());
                    (self.packs.len() - 1) as u32
                });
                (i, off)
            });
            self.chunks.entry(c.id).or_insert(Stored { sealed: c.sealed, pack });
        }
    }
}

/// A store in a folder: the tests' storage, and what the local stand-in serves.
pub struct FolderStore {
    root: PathBuf,
}

impl FolderStore {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        Ok(FolderStore { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path(&self, key: &str) -> PathBuf {
        let mut p = self.root.clone();
        for part in key.split('/') {
            p.push(part);
        }
        p
    }

    pub fn has(&self, key: &str) -> bool {
        self.path(key).is_file()
    }

    pub fn load_index(&self) -> Index {
        std::fs::read(self.root.join("index.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save_index(&self, index: &Index) -> Result<()> {
        let json = serde_json::to_vec(index).map_err(|e| Error::other(e.to_string()))?;
        self.put("index.json", &json)
    }
}

impl Sink for FolderStore {
    /// Written whole or not at all, so a crash never leaves half an object under its name.
    fn put(&self, key: &str, data: &[u8]) -> Result<()> {
        let path = self.path(key);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension(format!("tmp{}", std::process::id()));
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(data)?;
        }
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

impl Source for FolderStore {
    fn get(&self, key: &str, offset: u64, len: u64) -> Result<Vec<u8>> {
        let mut f = std::fs::File::open(self.path(key))?;
        f.seek(SeekFrom::Start(offset))?;
        let mut out = vec![0u8; len as usize];
        let got = crate::chunker::read_full(&mut f, &mut out)?;
        // Short, as a cut-off pack or a dropped connection is: the caller sees
        // the chunks that did arrive and fetches the rest again.
        out.truncate(got);
        Ok(out)
    }
}

/// Reads one chunk's sealed bytes and opens it.
pub fn fetch_chunk(source: &dyn Source, manifest: &Manifest, index: u32) -> Result<Vec<u8>> {
    let chunk = &manifest.chunks[index as usize];
    let at = location(manifest, chunk);
    let sealed = source.get(&at.key, at.offset, u64::from(at.len))?;
    crate::seal::open(&chunk.id, &sealed, chunk.size)
}

