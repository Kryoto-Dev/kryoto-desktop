//! Sealing: compress, then encrypt so storage on its own holds nothing usable.
//!
//! Two secrets, never mixed:
//!
//! - **A chunk** is sealed under keys derived from its own id (convergent
//!   encryption). A per-game chunk key would make the same bytes a different
//!   object in every game, and the owner chose to store identical chunks once
//!   across all games. The ids are only in manifests.
//! - **A manifest** is sealed under its game's key ([`GameKey`]), which kryo.to
//!   hands to signed-in players. So each game is locked by a key of its own:
//!   without it the manifest is noise, and without the manifest no chunk id is
//!   known and no chunk opens.
//!
//! The stored name of a chunk is a one-way function of its id
//! ([`ChunkId::object_name`]). As with Steam's depot keys, anyone with the app
//! and an account can still get at the files: this stops scraping the storage,
//! it is not DRM. Convergent encryption also lets somebody who already has a
//! file tell that the storage holds it, which for game files gives nothing away.
//!
//! What is stored is `nonce (12) | AES-256-GCM([codec, payload...]) | tag (16)`.
//! The nonce is an HMAC of what is being encrypted, under a key of its own
//! (as in SIV modes), not a counter and not zero: one chunk id does not mean one
//! payload, since another zstd level or version packs the same bytes
//! differently, and two payloads under one key and one nonce would leak both.
//! This way the same payload gives the same object, and another payload another nonce.

use crate::id::ChunkId;
use crate::{Error, Result};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::hkdf::{Salt, HKDF_SHA256};
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use std::cell::RefCell;

/// The payload is the plain bytes.
pub const RAW: u8 = 0;
/// The payload is zstd.
pub const ZSTD: u8 = 1;

/// KDN's zstd level, chosen by measurement (plan, "KDN format").
pub const LEVEL: i32 = 9;

const NONCE: usize = 12;
const TAG: usize = 16;

/// The nonce, the codec byte and the tag: a sealed chunk is at most this much
/// bigger than its plain bytes.
pub const OVERHEAD: usize = NONCE + 1 + TAG;

/// What a secret is used for. Each use derives keys of its own, so a chunk id
/// and a game key can never open each other's data, whatever their values.
struct Use {
    salt: &'static [u8],
    aad: &'static [u8],
}

const CHUNK: Use = Use { salt: b"kryoto-kdn-chunk-v1", aad: b"kryoto-kdn-chunk-v1" };
const MANIFEST: Use = Use { salt: b"kryoto-kdn-manifest-v1", aad: b"kryoto-kdn-manifest-v1" };

struct Keys {
    seal: LessSafeKey,
    nonce: hmac::Key,
}

impl Use {
    fn keys(&self, secret: &[u8; 32]) -> Keys {
        let prk = Salt::new(HKDF_SHA256, self.salt).extract(secret);
        let seal = prk.expand(&[b"encrypt"], &AES_256_GCM).expect("HKDF gives an AES-256 key's length");
        let nonce = prk.expand(&[b"nonce"], hmac::HMAC_SHA256).expect("HKDF gives an HMAC-SHA256 key's length");
        Keys { seal: LessSafeKey::new(UnboundKey::from(seal)), nonce: hmac::Key::from(nonce) }
    }

    /// `parts`, end to end, sealed.
    fn seal(&self, secret: &[u8; 32], parts: &[&[u8]]) -> Result<Vec<u8>> {
        let keys = self.keys(secret);
        let mut mac = hmac::Context::with_key(&keys.nonce);
        let mut out = Vec::with_capacity(NONCE + parts.iter().map(|p| p.len()).sum::<usize>() + TAG);
        out.extend_from_slice(&[0u8; NONCE]);
        for p in parts {
            mac.update(p);
            out.extend_from_slice(p);
        }
        let mut nonce = [0u8; NONCE];
        nonce.copy_from_slice(&mac.sign().as_ref()[..NONCE]);
        out[..NONCE].copy_from_slice(&nonce);
        let tag = keys
            .seal
            .seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(self.aad), &mut out[NONCE..])
            .map_err(|_| Error::other("sealing failed"))?;
        out.extend_from_slice(tag.as_ref());
        Ok(out)
    }

    /// The bytes inside, or none when they were changed or sealed under another key.
    fn open<'a>(&self, secret: &[u8; 32], sealed: &'a mut [u8]) -> Option<&'a [u8]> {
        if sealed.len() < NONCE + TAG {
            return None;
        }
        let (nonce, body) = sealed.split_at_mut(NONCE);
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        self.keys(secret).seal.open_in_place(nonce, Aad::from(self.aad), body).ok().map(|b| &*b)
    }
}

/// A game's key: seals its manifests. kryo.to makes one per game and gives it
/// to the app with a release; it is never stored beside the chunks.
#[derive(Clone, PartialEq, Eq)]
pub struct GameKey(pub [u8; 32]);

impl GameKey {
    pub fn random() -> Result<Self> {
        let mut key = [0u8; 32];
        SystemRandom::new().fill(&mut key).map_err(|_| Error::other("no randomness from the system"))?;
        Ok(GameKey(key))
    }

    pub fn hex(&self) -> String {
        hex::encode(self.0)
    }

    pub fn from_hex(text: &str) -> Option<Self> {
        let mut out = [0u8; 32];
        hex::decode_to_slice(text, &mut out).ok()?;
        Some(GameKey(out))
    }

    pub(crate) fn seal(&self, plain: &[u8]) -> Result<Vec<u8>> {
        MANIFEST.seal(&self.0, &[plain])
    }

    pub(crate) fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        let mut buf = sealed.to_vec();
        MANIFEST.open(&self.0, &mut buf).map(<[u8]>::to_vec)
    }
}

/// Never the key itself in a log line.
impl std::fmt::Debug for GameKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GameKey(..)")
    }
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
    match packed.filter(|p| p.len() < plain.len() - plain.len() / 50) {
        Some(p) => CHUNK.seal(&id.0, &[&[ZSTD], &p]),
        None => CHUNK.seal(&id.0, &[&[RAW], plain]),
    }
}

/// Open a sealed chunk: decrypt, unpack, and check the bytes are `id`'s.
/// `plain_len` is the size the manifest gives; anything else is damage.
pub fn open(id: &ChunkId, sealed: &[u8], plain_len: u32) -> Result<Vec<u8>> {
    let bad = || Error::BadChunk(id.hex());
    if sealed.len() < OVERHEAD || sealed.len() > plain_len as usize + OVERHEAD {
        return Err(bad());
    }
    let mut buf = sealed.to_vec();
    let inner = CHUNK.open(&id.0, &mut buf).ok_or_else(bad)?;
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

    #[test]
    fn another_packing_of_the_same_bytes_never_repeats_a_nonce() {
        // Another zstd level is another payload under the same chunk key: with
        // one fixed nonce the two would give each other away.
        let plain: Vec<u8> = (0..200_000u32).flat_map(|i| (i / 7 * 31).to_le_bytes()).collect();
        let id = ChunkId::of(&plain);
        let (a, b, raw) = (seal(&id, &plain, 1).unwrap(), seal(&id, &plain, 19).unwrap(), seal(&id, &plain, 0).unwrap());
        assert_ne!(a[NONCE..], b[NONCE..]);
        assert_ne!(a[..NONCE], b[..NONCE]);
        assert_ne!(a[..NONCE], raw[..NONCE]);
        for s in [&a, &b, &raw] {
            assert_eq!(open(&id, s, plain.len() as u32).unwrap(), plain);
        }
    }

    #[test]
    fn a_chunk_id_and_a_game_key_with_the_same_bytes_are_different_keys() {
        let secret = [5u8; 32];
        let mut chunk = CHUNK.seal(&secret, &[b"hello"]).unwrap();
        let mut manifest = MANIFEST.seal(&secret, &[b"hello"]).unwrap();
        assert_ne!(chunk, manifest);
        assert!(MANIFEST.open(&secret, &mut chunk.clone()).is_none());
        assert!(CHUNK.open(&secret, &mut manifest.clone()).is_none());
        assert_eq!(CHUNK.open(&secret, &mut chunk).unwrap(), b"hello");
        assert_eq!(MANIFEST.open(&secret, &mut manifest).unwrap(), b"hello");
        assert_eq!(format!("{:?}", GameKey(secret)), "GameKey(..)");
    }

    /// The format: a sealed chunk made today must be the one made next year.
    #[test]
    fn sealed_bytes_never_change() {
        let plain = b"kryoto";
        let sealed = seal(&ChunkId::of(plain), plain, 0).unwrap();
        assert_eq!(hex::encode(sealed), GOLDEN);
    }

    const GOLDEN: &str = "24e85912039053b4f906e83605555a52b5a9f7c0a07bb2ccef4f903841445be6669508";
}
