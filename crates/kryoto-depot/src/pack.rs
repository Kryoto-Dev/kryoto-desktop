//! Packs: sealed chunks end to end in one stored object, read back with
//! ranges. Millions of chunks become thousands of objects, and an install
//! reads long runs of neighbouring chunks in one request.
//!
//! A pack is named by the SHA-256 of its bytes, so it never changes once
//! stored. Chunks are added in the order the build reads the game, which is
//! the order an install writes it: a fresh install reads its packs front to back.

use crate::id::{sha256, ChunkId};
use crate::store::{pack_key, Sink};
use crate::Result;

/// KDN's pack size, chosen by measurement (plan, "KDN format"). A pack is
/// closed at the first chunk that takes it to this size or past it.
pub const TARGET: usize = 64 << 20;

/// What a closed pack holds.
pub struct Closed {
    pub name: String,
    /// Each chunk and its offset in the pack.
    pub chunks: Vec<(ChunkId, u64)>,
}

pub struct Packer {
    target: usize,
    bytes: Vec<u8>,
    chunks: Vec<(ChunkId, u64)>,
}

impl Packer {
    pub fn new(target: usize) -> Self {
        Packer { target, bytes: Vec::new(), chunks: Vec::new() }
    }

    /// Adds a sealed chunk; stores the pack and returns it when it is full.
    pub fn add(&mut self, id: ChunkId, sealed: &[u8], sink: &dyn Sink) -> Result<Option<Closed>> {
        if self.bytes.is_empty() {
            self.bytes.reserve(self.target + sealed.len());
        }
        self.chunks.push((id, self.bytes.len() as u64));
        self.bytes.extend_from_slice(sealed);
        if self.bytes.len() >= self.target {
            return self.close(sink);
        }
        Ok(None)
    }

    /// Stores what is left, if anything.
    pub fn close(&mut self, sink: &dyn Sink) -> Result<Option<Closed>> {
        if self.chunks.is_empty() {
            return Ok(None);
        }
        let name = hex::encode(sha256(&self.bytes));
        sink.put(&pack_key(&name), &self.bytes)?;
        self.bytes = Vec::new();
        Ok(Some(Closed { name, chunks: std::mem::take(&mut self.chunks) }))
    }
}
