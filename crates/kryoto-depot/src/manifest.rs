//! A release's manifest: every file, its chunks, and where each chunk is stored.
//!
//! On the wire it is an envelope signed by kryo.to:
//!
//! ```text
//! "KDNM" | version 1 | key id (8) | Ed25519 signature (64) | zstd(JSON)
//! ```
//!
//! The signature covers `"KDNM" | version | key id | payload`, and is checked
//! before anything is unpacked. The manifest's id is the SHA-256 of the
//! payload. JSON so kryo.to (TypeScript) reads the same file without a parser
//! of its own; zstd takes the hex back down to about the size of binary.

use crate::chunker::Params;
use crate::id::{sha256, ChunkId};
use crate::{Error, Result};
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const FORMAT: u32 = 1;
const MAGIC: &[u8; 4] = b"KDNM";
const VERSION: u8 = 1;
const HEADER: usize = 4 + 1 + 8 + 64;
/// The most a manifest may unpack to: a bomb stops here.
const MAX_JSON: usize = 512 << 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: u32,
    pub chunking: Params,
    /// What it is, for people reading it; the apps go by the signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default)]
    pub created: u64,
    /// Every distinct chunk of the release, once.
    pub chunks: Vec<Chunk>,
    /// The packs chunks live in (`Chunk::pack`), by stored name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packs: Vec<String>,
    pub files: Vec<File>,
    /// Folders with nothing in them, which a game may still expect.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dirs: Vec<String>,
    /// The parts a player picks between, like Steam's DLC and language
    /// checkboxes. A file with no part is the base game, always installed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Chunk {
    pub id: ChunkId,
    /// Plain bytes.
    pub size: u32,
    /// Bytes as stored (compressed and sealed).
    pub sealed: u32,
    /// `[pack index, offset]` when it lives inside a pack; none: an object of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<(u32, u64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct File {
    /// Relative, `/`-separated.
    pub path: String,
    pub size: u64,
    /// SHA-256 of the whole file, hex: what `release_files` lists.
    pub sha256: String,
    /// Marked executable on Linux.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exe: bool,
    /// The part it belongs to (`Part::id`); none: the base game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// Its chunks in order, as indexes into `Manifest::chunks`. A file's bytes
    /// are these chunks end to end.
    pub chunks: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// `dlc:<steam appid>`, `lang:<code>`, or another stable id.
    pub id: String,
    pub name: String,
    /// Ticked unless the player unticks it.
    #[serde(default)]
    pub default: bool,
}

impl Manifest {
    pub fn new(chunking: Params) -> Self {
        Manifest {
            format: FORMAT,
            chunking,
            game: None,
            release: None,
            version: None,
            created: 0,
            chunks: Vec::new(),
            packs: Vec::new(),
            files: Vec::new(),
            dirs: Vec::new(),
            parts: Vec::new(),
        }
    }

    /// Plain bytes of every file: the installed size.
    pub fn install_size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// Bytes to download for a fresh install of everything: each distinct chunk once.
    pub fn download_size(&self) -> u64 {
        self.chunks.iter().map(|c| u64::from(c.sealed)).sum()
    }

    /// `(chunk index, offset in the file)` for each of a file's chunks.
    pub fn placements<'a>(&'a self, file: &'a File) -> impl Iterator<Item = (u32, u64)> + 'a {
        let mut at = 0u64;
        file.chunks.iter().map(move |&c| {
            let here = at;
            at += u64::from(self.chunks[c as usize].size);
            (c, here)
        })
    }

    /// Whether a file is installed with these parts ticked.
    pub fn wanted(file: &File, parts: &[String]) -> bool {
        file.part.as_ref().is_none_or(|p| parts.iter().any(|x| x == p))
    }

    /// The parts ticked by default.
    pub fn default_parts(&self) -> Vec<String> {
        self.parts.iter().filter(|p| p.default).map(|p| p.id.clone()).collect()
    }

    /// Everything a well-made manifest promises. A signed manifest is still
    /// checked: a mistake on our side must not write outside the game's folder.
    pub fn validate(&self) -> Result<()> {
        let bad = |why: String| Err(Error::BadManifest(why));
        if self.format != FORMAT {
            return bad(format!("format {} (this app reads {FORMAT})", self.format));
        }
        if !self.chunking.valid() {
            return bad("chunking settings out of range".into());
        }
        let max = self.chunking.max_len();
        for (i, c) in self.chunks.iter().enumerate() {
            if c.size == 0 || c.size > max || (c.sealed as usize) < crate::seal::OVERHEAD || c.sealed as usize > c.size as usize + crate::seal::OVERHEAD {
                return bad(format!("chunk {i} has impossible sizes"));
            }
            if let Some((pack, _)) = c.pack {
                if pack as usize >= self.packs.len() {
                    return bad(format!("chunk {i} is in a pack that is not listed"));
                }
            }
        }
        let mut seen = HashSet::new();
        for f in &self.files {
            check_path(&f.path)?;
            if !seen.insert(f.path.to_lowercase()) {
                return bad(format!("{} is listed twice", f.path));
            }
            if f.sha256.len() != 64 || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return bad(format!("{} has no SHA-256", f.path));
            }
            let mut sum = 0u64;
            for &c in &f.chunks {
                let chunk = self.chunks.get(c as usize).ok_or_else(|| Error::BadManifest(format!("{} names a missing chunk", f.path)))?;
                sum += u64::from(chunk.size);
            }
            if sum != f.size {
                return bad(format!("{}'s chunks do not add up to its size", f.path));
            }
            if let Some(part) = &f.part {
                if !self.parts.iter().any(|p| &p.id == part) {
                    return bad(format!("{} is in a part that is not listed", f.path));
                }
            }
        }
        for d in &self.dirs {
            check_path(d)?;
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(self).map_err(|e| Error::other(e.to_string()))
    }

    /// The signed envelope.
    pub fn sign(&self, key: &Signer) -> Result<Vec<u8>> {
        self.validate()?;
        let payload = zstd::bulk::compress(&self.to_json()?, 9)?;
        let key_id = key.key_id();
        let mut signed = Vec::with_capacity(5 + 8 + payload.len());
        signed.extend_from_slice(MAGIC);
        signed.push(VERSION);
        signed.extend_from_slice(&key_id);
        signed.extend_from_slice(&payload);
        let signature = key.pair.sign(&signed);
        let mut out = Vec::with_capacity(HEADER + payload.len());
        out.extend_from_slice(&signed[..13]);
        out.extend_from_slice(signature.as_ref());
        out.extend_from_slice(&payload);
        Ok(out)
    }

    /// Check an envelope's signature against the keys this app trusts, then
    /// unpack and validate it. Returns the manifest and its id.
    pub fn open(envelope: &[u8], trusted: &[[u8; 32]]) -> Result<(Manifest, String)> {
        if envelope.len() < HEADER || &envelope[..4] != MAGIC || envelope[4] != VERSION {
            return Err(Error::BadManifest("not a KDN manifest".into()));
        }
        let key_id = &envelope[5..13];
        let signature = &envelope[13..HEADER];
        let payload = &envelope[HEADER..];
        let key = trusted.iter().find(|k| key_id_of(&k[..]) == key_id).ok_or(Error::BadSignature)?;
        let mut signed = Vec::with_capacity(13 + payload.len());
        signed.extend_from_slice(&envelope[..13]);
        signed.extend_from_slice(payload);
        UnparsedPublicKey::new(&ED25519, key).verify(&signed, signature).map_err(|_| Error::BadSignature)?;
        let json = zstd::bulk::decompress(payload, MAX_JSON).map_err(|e| Error::BadManifest(e.to_string()))?;
        let manifest: Manifest = serde_json::from_slice(&json).map_err(|e| Error::BadManifest(e.to_string()))?;
        manifest.validate()?;
        Ok((manifest, hex::encode(sha256(payload))))
    }
}

/// A path inside the game's folder, and nothing else: relative, no `..`, no
/// drive, no characters Windows refuses in a name.
pub fn check_path(path: &str) -> Result<()> {
    let bad = || Err(Error::BadManifest(format!("unsafe path {path:?}")));
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\0') || path.contains(':') {
        return bad();
    }
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.ends_with(' ') || part.ends_with('.') {
            return bad();
        }
        if part.chars().any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*') || (c as u32) < 32) {
            return bad();
        }
    }
    Ok(())
}

fn key_id_of(public: &[u8]) -> [u8; 8] {
    let mut out = [0u8; 8];
    out.copy_from_slice(&sha256(public)[..8]);
    out
}

/// The private half: kryo.to's, or a test's.
pub struct Signer {
    pair: Ed25519KeyPair,
}

impl Signer {
    /// From a 32-byte Ed25519 seed (what Node's `crypto.generateKeyPairSync('ed25519')`
    /// exports as the last 32 bytes of its PKCS#8).
    pub fn from_seed(seed: &[u8; 32]) -> Result<Self> {
        Ed25519KeyPair::from_seed_unchecked(seed).map(|pair| Signer { pair }).map_err(|_| Error::other("not an Ed25519 seed"))
    }

    pub fn public_key(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        out.copy_from_slice(self.pair.public_key().as_ref());
        out
    }

    pub fn key_id(&self) -> [u8; 8] {
        key_id_of(self.pair.public_key().as_ref())
    }
}

/// The development key: what the local stand-in store and the tests sign with,
/// and what only debug builds of the apps accept. Never kryo.to's.
pub const DEV_SEED: [u8; 32] = *b"kryoto-kdn-development-key-only!";

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Manifest {
        let mut m = Manifest::new(crate::chunker::KDN);
        let id = ChunkId::of(b"hello");
        m.chunks.push(Chunk { id, size: 5, sealed: 22, pack: None });
        m.files.push(File { path: "bin/game.exe".into(), size: 10, sha256: "ab".repeat(32), exe: true, part: None, chunks: vec![0, 0] });
        m
    }

    #[test]
    fn signs_and_opens() {
        let key = Signer::from_seed(&DEV_SEED).unwrap();
        let env = sample().sign(&key).unwrap();
        let (back, id) = Manifest::open(&env, &[key.public_key()]).unwrap();
        assert_eq!(back, sample());
        assert_eq!(id.len(), 64);
    }

    #[test]
    fn another_key_or_a_changed_byte_is_refused() {
        let key = Signer::from_seed(&DEV_SEED).unwrap();
        let other = Signer::from_seed(&[7u8; 32]).unwrap();
        let env = sample().sign(&key).unwrap();
        assert!(matches!(Manifest::open(&env, &[other.public_key()]), Err(Error::BadSignature)));
        let mut changed = env.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert!(matches!(Manifest::open(&changed, &[key.public_key()]), Err(Error::BadSignature)));
        assert!(Manifest::open(&env[..40], &[key.public_key()]).is_err());
    }

    #[test]
    fn unsafe_paths_are_refused() {
        for p in ["../evil.dll", "/etc/passwd", "C:/Windows/x", "a/../../b", "a\\b", "", "a//b", "con.", "x/y "] {
            assert!(check_path(p).is_err(), "{p}");
        }
        for p in ["game.exe", "Data/Paks/pak0.pak", "bin/x64/Game Name.exe", ".kryoto/marker"] {
            check_path(p).unwrap();
        }
    }

    #[test]
    fn sizes_must_add_up() {
        let mut m = sample();
        m.files[0].size = 11;
        assert!(m.validate().is_err());
        let mut m = sample();
        m.files[0].chunks.push(9);
        assert!(m.validate().is_err());
        let mut m = sample();
        m.files.push(m.files[0].clone());
        m.files[1].path = "BIN/Game.exe".into();
        assert!(m.validate().is_err(), "two paths Windows sees as one");
    }
}
