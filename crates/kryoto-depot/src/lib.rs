//! KDN, the Kryoto Delivery Network: a release as chunks, the way Steam's
//! SteamPipe does it.
//!
//! - Every file is cut into chunks by its content ([`chunker`]). A chunk's id is
//!   the SHA-256 of its plain bytes, so the same bytes are the same chunk in any
//!   file, release or game: stored once, downloaded once.
//! - Each chunk is compressed and sealed ([`seal`]): AES-256-GCM under a key
//!   derived from its id. Whoever has a release's manifest can open its chunks;
//!   storage alone holds only ciphertext under names that do not give the id away.
//! - A [`manifest`] lists every file, its SHA-256 and its chunks, and where each
//!   chunk is stored (its own object, or a range of a [`pack`]). It is sealed
//!   under its game's own key ([`seal::GameKey`]); kryo.to signs it (Ed25519)
//!   and the apps trust no other.
//! - [`build`] turns a folder into chunks and a manifest (Forge, the move).
//! - [`install`] writes a folder from a manifest: preallocated files, chunks
//!   written in place as they arrive, verified, resumable ([`install::Install`]).
//! - [`diff`] says what an update needs, [`local`] finds chunks already on the
//!   disk (an installed build, a Preload, a game installed from an archive) and
//!   [`verify`] checks an installed game and names the chunks to fetch again.
//!
//! - [`nodes`]: Kryoto Nodes, players keeping and serving KDN's objects:
//!   signed directories, passes and weighted rendezvous placement.
//!
//! Format decisions and the measurements behind them are in
//! `PLAN-CHUNKED-DOWNLOADS.md` (workspace root), section "KDN format".

pub mod build;
pub mod chunker;
pub mod diff;
pub mod id;
pub mod install;
pub mod local;
pub mod manifest;
pub mod nodes;
pub mod pack;
pub mod seal;
pub mod store;
pub mod verify;

pub use id::ChunkId;
pub use manifest::Manifest;
pub use seal::GameKey;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// A chunk that did not open or did not match its id: damaged on the way
    /// or in storage, or sealed under another key.
    #[error("chunk {0} is damaged")]
    BadChunk(String),
    #[error("the manifest is not signed by Kryoto")]
    BadSignature,
    #[error("the game's key does not open the manifest")]
    WrongKey,
    #[error("the manifest is damaged: {0}")]
    BadManifest(String),
    #[error("{0}")]
    Other(String),
    /// Paused or cancelled.
    #[error("stopped")]
    Stopped,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn other(text: impl Into<String>) -> Self {
        Error::Other(text.into())
    }
}

/// Runs `job(0..count)` on `threads` threads. The first error stops the rest and is returned.
///
/// Copied from Kryoto Permafrost (`kryoto-permafrost/crates/kryo/src/lib.rs`), a
/// separate repository; keep the two alike.
pub fn parallel<F>(threads: usize, count: usize, job: F) -> Result<()>
where
    F: Fn(usize) -> Result<()> + Sync,
{
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let error = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..threads.min(count).max(1) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::SeqCst);
                if index >= count || failed.load(Ordering::SeqCst) {
                    return;
                }
                if let Err(e) = job(index) {
                    failed.store(true, Ordering::SeqCst);
                    error.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert(e);
                    return;
                }
            });
        }
    });
    match error.into_inner().unwrap_or_else(|p| p.into_inner()) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Lets work run side by side only while it fits in a memory budget.
///
/// Copied from Kryoto Permafrost (`kryoto-permafrost/crates/kryo/src/lib.rs`).
pub struct MemoryGate {
    limit: u64,
    used: Mutex<u64>,
    freed: Condvar,
}

pub struct Held<'a> {
    gate: &'a MemoryGate,
    amount: u64,
}

impl MemoryGate {
    pub fn new(limit: u64) -> Self {
        MemoryGate { limit, used: Mutex::new(0), freed: Condvar::new() }
    }

    /// Waits for room. Something too big for the budget still runs, alone.
    pub fn hold(&self, amount: u64) -> Held<'_> {
        let amount = amount.min(self.limit);
        let mut used = self.used.lock().unwrap_or_else(|p| p.into_inner());
        while *used + amount > self.limit {
            used = self.freed.wait(used).unwrap_or_else(|p| p.into_inner());
        }
        *used += amount;
        Held { gate: self, amount }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        *self.gate.used.lock().unwrap_or_else(|p| p.into_inner()) -= self.amount;
        self.gate.freed.notify_all();
    }
}
