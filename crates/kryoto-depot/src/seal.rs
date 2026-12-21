//! Sealing a chunk: compress it, then encrypt it under a key only its id gives.
//!
//! The key is derived from the chunk's id (convergent encryption), not from the
//! game: a per-game key would make the same bytes a different object in every
//! game, and the owner chose to store identical chunks once across all games.
//! The ids are only in manifests, which kryo.to hands to signed-in players, and
//! the stored name is a one-way function of the id ([`ChunkId::object_name`]),
//! so storage on its own is ciphertext nobody can open. As with Steam's depot
//! keys, anyone with the app and an account can still get at the files: this
//! stops scraping the storage, it is not DRM.
//!
//! A sealed chunk is `AES-256-GCM(key, nonce 0, [codec, payload...])`: one byte
//! for how the payload is packed, the payload, the 16-byte tag. A fixed nonce
//! is safe because a key only ever seals the one plaintext whose hash it came from.

use crate::id::ChunkId;
use crate::{Error, Result};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::hkdf::{Salt, HKDF_SHA256};
use std::cell::RefCell;

/// The payload is the plain bytes.
pub const RAW: u8 = 0;
/// The payload is zstd.
pub const ZSTD: u8 = 1;

/// KDN's zstd level, chosen by measurement (plan, "KDN format").
pub const LEVEL: i32 = 9;

/// The AEAD's tag and the codec byte: a sealed chunk is at most this much
/// bigger than its plain bytes.
pub const OVERHEAD: usize = 1 + 16;

const AAD: &[u8] = b"kryoto-kdn-chunk-v1";

fn chunk_key(id: &ChunkId) -> LessSafeKey {
    let prk = Salt::new(HKDF_SHA256, b"kryoto-kdn-v1").extract(&id.0);
    let okm = prk
        .expand(&[b"chunk key"], &AES_256_GCM)
        .expect("HKDF output length is AES-256's key length");
    LessSafeKey::new(UnboundKey::from(okm))
}

fn nonce() -> Nonce {
    Nonce::assume_unique_for_key([0u8; 12])
}

thread_local! {
    static COMPRESSOR: RefCell<Option<(i32, zstd::bulk::Compressor<'static>)>> = const { RefCell::new(None) };
    static DECOMPRESSOR: RefCell<Option<zstd::bulk::Decompressor<'static>>> = const { RefCell::new(None) };
}

/// zstd at `level`, with the context kept per thread (making one per chunk
/// costs more than compressing a small chunk).
pub fn compress(plain: &[u8], level: i32) -> Result<Vec<u8>> {
    COMPRESSOR.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.as_ref().is_none_or(|(l, _)| *l != level) {
            *cell = Some((level, zstd::bulk::Compressor::new(level)?));
        }
        let (_, c) = cell.as_mut().expect("just set");
        Ok(c.compress(plain)?)
    })
}

fn decompress(packed: &[u8], plain_len: usize) -> Result<Vec<u8>> {
    DECOMPRESSOR.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_none() {
            *cell = Some(zstd::bulk::Decompressor::new()?);
        }
        Ok(cell.as_mut().expect("just set").decompress(packed, plain_len)?)
    })
}

/// Seal `plain`, whose id is `id`, compressed at `level` (0: never compress).
/// Bytes that do not shrink by at least 2% are stored as they are: opening them
/// then costs nothing.
pub fn seal(id: &ChunkId, plain: &[u8], level: i32) -> Result<Vec<u8>> {
    let packed = if level != 0 { Some(compress(plain, level)?) } else { None };
    let mut buf = Vec::with_capacity(plain.len() + OVERHEAD);
    match packed.filter(|p| p.len() < plain.len() - plain.len() / 50) {
        Some(p) => {
            buf.push(ZSTD);
            buf.extend_from_slice(&p);
        }
        None => {
            buf.push(RAW);
            buf.extend_from_slice(plain);
        }
    }
    chunk_key(id)
        .seal_in_place_append_tag(nonce(), Aad::from(AAD), &mut buf)
        .map_err(|_| Error::other("sealing a chunk failed"))?;
    Ok(buf)
}

/// Open a sealed chunk: decrypt, unpack, and check the bytes are `id`'s.
/// `plain_len` is the size the manifest gives; anything else is damage.
pub fn open(id: &ChunkId, sealed: &[u8], plain_len: u32) -> Result<Vec<u8>> {
    let bad = || Error::BadChunk(id.hex());
    if sealed.len() < OVERHEAD {
        return Err(bad());
    }
    let mut buf = sealed.to_vec();
    let inner = chunk_key(id).open_in_place(nonce(), Aad::from(AAD), &mut buf).map_err(|_| bad())?;
    let (&codec, payload) = inner.split_first().ok_or_else(bad)?;
    let plain = match codec {
        RAW => payload.to_vec(),
        ZSTD => decompress(payload, plain_len as usize).map_err(|_| bad())?,
        _ => return Err(bad()),
    };
    if plain.len() != plain_len as usize || ChunkId::of(&plain) != *id {
        return Err(bad());
    }
    Ok(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_opens() {
        let plain = b"a game file, a game file, a game file, a game file".repeat(100);
        let id = ChunkId::of(&plain);
        let sealed = seal(&id, &plain, LEVEL).unwrap();
        assert!(sealed.len() < plain.len(), "repetitive bytes compress");
        assert_eq!(open(&id, &sealed, plain.len() as u32).unwrap(), plain);
    }

    #[test]
    fn incompressible_bytes_are_stored_raw() {
        let plain = crate::chunker::tests_noise(64 * 1024);
        let id = ChunkId::of(&plain);
        let sealed = seal(&id, &plain, LEVEL).unwrap();
        assert_eq!(sealed.len(), plain.len() + OVERHEAD);
        assert_eq!(open(&id, &sealed, plain.len() as u32).unwrap(), plain);
    }

    #[test]
    fn a_flipped_bit_is_caught() {
        let plain = b"some bytes".repeat(500);
        let id = ChunkId::of(&plain);
        let mut sealed = seal(&id, &plain, LEVEL).unwrap();
        sealed[7] ^= 1;
        assert!(matches!(open(&id, &sealed, plain.len() as u32), Err(Error::BadChunk(_))));
    }

    #[test]
    fn the_wrong_key_opens_nothing() {
        let plain = b"one chunk".repeat(300);
        let other = b"another chunk".repeat(300);
        let sealed = seal(&ChunkId::of(&plain), &plain, LEVEL).unwrap();
        // Another chunk's id is another key.
        assert!(open(&ChunkId::of(&other), &sealed, plain.len() as u32).is_err());
    }

    #[test]
    fn a_cut_or_wrong_sized_chunk_is_caught() {
        let plain = b"0123456789".repeat(1000);
        let id = ChunkId::of(&plain);
        let sealed = seal(&id, &plain, LEVEL).unwrap();
        assert!(open(&id, &sealed[..sealed.len() - 1], plain.len() as u32).is_err());
        assert!(open(&id, &sealed[..10], plain.len() as u32).is_err());
        assert!(open(&id, &sealed, plain.len() as u32 - 1).is_err());
    }

    #[test]
    fn sealing_is_deterministic() {
        // The same bytes from two games are the same object: stored once.
        let plain = b"d3dx9_43.dll".repeat(4000);
        let id = ChunkId::of(&plain);
        assert_eq!(seal(&id, &plain, LEVEL).unwrap(), seal(&id, &plain, LEVEL).unwrap());
    }
}
