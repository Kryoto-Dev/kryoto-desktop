//! A release's manifest: every file, its chunks, and where each chunk is stored.
//!
//! On the wire it is an envelope: sealed with the game's key, signed by kryo.to.
//!
//! ```text
//! "KDNM" | version 1 | key id (8) | Ed25519 signature (64) | payload
//! payload = seal(game key, zstd(JSON))
//! ```
//!
//! The signature covers `"KDNM" | version | key id | payload` and is checked
//! first: nothing is decrypted, unpacked or parsed before it is known to be
//! ours. The manifest's id is the SHA-256 of the payload. JSON so kryo.to
//! (TypeScript) reads the same file without a parser of its own; zstd takes
//! the hex back down to about the size of binary.

use crate::chunker::Params;
use crate::id::{sha256, ChunkId};
use crate::seal::GameKey;
use crate::{Error, Result};
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Read;

pub const FORMAT: u32 = 1;
const MAGIC: &[u8; 4] = b"KDNM";
const VERSION: u8 = 1;
const HEADER: usize = 4 + 1 + 8 + 64;
/// The biggest envelope taken at all. STALKER 2 (171 GB) is about 175,000
/// chunks, some 15 MB; the reader of the network stops here too.
pub const MAX_ENVELOPE: usize = 128 << 20;
/// The most a manifest may unpack to: a bomb stops here.
const MAX_JSON: usize = 512 << 20;
/// No stored object is bigger than this, so no offset is either.
const MAX_OBJECT: u64 = 1 << 40;
/// Longest path, and longest single name (what NTFS and ext4 allow).
const MAX_PATH: usize = 1024;
const MAX_NAME: usize = 255;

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

    /// The files installed with these parts ticked, as indexes into `files`.
    pub fn files_of(&self, parts: &[String]) -> Vec<u32> {
        (0..self.files.len() as u32).filter(|&i| Manifest::wanted(&self.files[i as usize], parts)).collect()
    }

    /// The parts ticked by default.
    pub fn default_parts(&self) -> Vec<String> {
        self.parts.iter().filter(|p| p.default).map(|p| p.id.clone()).collect()
    }

    /// The game without any part: `(installed bytes, sealed bytes to download)`.
    pub fn base_sizes(&self) -> (u64, u64) {
        let mut seen = HashSet::new();
        let base = self.files.iter().filter(|f| f.part.is_none());
        base.fold((0, 0), |(size, download), f| {
            let fresh: u64 = f.chunks.iter().filter(|&&c| seen.insert(c)).map(|&c| u64::from(self.chunks[c as usize].sealed)).sum();
            (size + f.size, download + fresh)
        })
    }

    /// What each part adds to the base game: `(part id, installed bytes,
    /// sealed bytes to download)`, in the order they are listed. The download
    /// leaves out chunks the base game brings anyway; a chunk two parts share
    /// counts for both, since either may be picked alone.
    pub fn part_sizes(&self) -> Vec<(String, u64, u64)> {
        let mut base = vec![false; self.chunks.len()];
        for f in self.files.iter().filter(|f| f.part.is_none()) {
            for &c in &f.chunks {
                base[c as usize] = true;
            }
        }
        self.parts
            .iter()
            .map(|p| {
                let mut seen = HashSet::new();
                let (mut size, mut download) = (0u64, 0u64);
                for f in self.files.iter().filter(|f| f.part.as_deref() == Some(p.id.as_str())) {
                    size += f.size;
                    for &c in &f.chunks {
                        if !base[c as usize] && seen.insert(c) {
                            download += u64::from(self.chunks[c as usize].sealed);
                        }
                    }
                }
                (p.id.clone(), size, download)
            })
            .collect()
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
        // Names become part of a storage address, so nothing but a hash.
        for (i, p) in self.packs.iter().enumerate() {
            if !is_hash(p) {
                return bad(format!("pack {i} has no proper name"));
            }
        }
        let max = self.chunking.max_len();
        let mut ids = HashSet::with_capacity(self.chunks.len());
        let mut places = HashSet::new();
        for (i, c) in self.chunks.iter().enumerate() {
            if c.size == 0 || c.size > max || (c.sealed as usize) < crate::seal::OVERHEAD || c.sealed as usize > c.size as usize + crate::seal::OVERHEAD {
                return bad(format!("chunk {i} has impossible sizes"));
            }
            if !ids.insert(c.id) {
                return bad(format!("chunk {i} is listed twice"));
            }
            if let Some((pack, offset)) = c.pack {
                if pack as usize >= self.packs.len() {
                    return bad(format!("chunk {i} is in a pack that is not listed"));
                }
                if offset >= MAX_OBJECT || !places.insert((pack, offset)) {
                    return bad(format!("chunk {i} has an impossible place"));
                }
            }
        }
        let mut parts = HashSet::new();
        for p in &self.parts {
            if p.id.is_empty() || !parts.insert(p.id.as_str()) {
                return bad(format!("part {:?} is listed twice or has no id", p.id));
            }
        }
        let mut seen = HashSet::with_capacity(self.files.len());
        for f in &self.files {
            check_path(&f.path)?;
            if !seen.insert(f.path.to_lowercase()) {
                return bad(format!("{} is listed twice", f.path));
            }
            if !is_hash(&f.sha256) {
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
            if f.part.as_ref().is_some_and(|p| !parts.contains(p.as_str())) {
                return bad(format!("{} is in a part that is not listed", f.path));
            }
        }
        for d in &self.dirs {
            check_path(d)?;
            if seen.contains(&d.to_lowercase()) {
                return bad(format!("{d} is both a file and a folder"));
            }
        }
        // Nothing sits inside something that is a file.
        for path in self.files.iter().map(|f| &f.path).chain(&self.dirs) {
            let lower = path.to_lowercase();
            if lower.match_indices('/').any(|(at, _)| seen.contains(&lower[..at])) {
                return bad(format!("{path} is inside a file"));
            }
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(self).map_err(|e| Error::other(e.to_string()))
    }

    /// The payload: what Forge hands kryo.to to sign.
    pub fn payload(&self, game: &GameKey) -> Result<Vec<u8>> {
        self.validate()?;
        game.seal(&zstd::bulk::compress(&self.to_json()?, 9)?)
    }

    /// The signed envelope.
    pub fn sign(&self, game: &GameKey, key: &Signer) -> Result<Vec<u8>> {
        Ok(key.envelope(&self.payload(game)?))
    }

    /// Check an envelope's signature against the keys this app trusts, then
    /// decrypt, unpack and validate it. Returns the manifest and its id.
    pub fn open(envelope: &[u8], trusted: &[[u8; 32]], game: &GameKey) -> Result<(Manifest, String)> {
        let payload = checked_payload(envelope, trusted)?;
        let packed = game.open(payload).ok_or(Error::WrongKey)?;
        let mut json = Vec::new();
        zstd::stream::read::Decoder::new(packed.as_slice())
            .and_then(|d| d.take(MAX_JSON as u64 + 1).read_to_end(&mut json))
            .map_err(|e| Error::BadManifest(e.to_string()))?;
        if json.len() > MAX_JSON {
            return Err(Error::BadManifest("too big".into()));
        }
        let manifest: Manifest = serde_json::from_slice(&json).map_err(|e| Error::BadManifest(e.to_string()))?;
        manifest.validate()?;
        Ok((manifest, hex::encode(sha256(payload))))
    }
}

/// The payload of an envelope one of `trusted` signed.
fn checked_payload<'a>(envelope: &'a [u8], trusted: &[[u8; 32]]) -> Result<&'a [u8]> {
    if envelope.len() < HEADER || envelope.len() > MAX_ENVELOPE || &envelope[..4] != MAGIC || envelope[4] != VERSION {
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
    Ok(payload)
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A path inside the game's folder, and nothing else: relative, no `..`, no
/// drive, no character or name Windows keeps for itself (`NUL.txt` is a
/// device there, not a file), and not a file the install itself uses.
pub fn check_path(path: &str) -> Result<()> {
    let bad = || Err(Error::BadManifest(format!("unsafe path {path:?}")));
    if path.is_empty() || path.len() > MAX_PATH {
        return bad();
    }
    for (depth, name) in path.split('/').enumerate() {
        // "." and ".." end in a dot; "" is a leading, trailing or double slash.
        if name.is_empty() || name.len() > MAX_NAME || name.ends_with(' ') || name.ends_with('.') || is_device(name) {
            return bad();
        }
        if name.chars().any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*' | ':' | '\\') || c.is_control()) {
            return bad();
        }
        if depth == 0 && name.to_lowercase().starts_with(crate::install::PROGRESS_FILE) {
            return bad();
        }
    }
    Ok(())
}

/// The names Windows opens as devices, with or without an extension.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let mut chars = stem.chars();
    let port: String = chars.by_ref().take(3).collect();
    let (digit, rest) = (chars.next(), chars.next());
    matches!(port.as_str(), "COM" | "LPT") && rest.is_none() && digit.is_some_and(|d| matches!(d, '0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'))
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

    /// Sign a manifest's payload ([`Manifest::payload`]).
    pub fn envelope(&self, payload: &[u8]) -> Vec<u8> {
        let mut signed = Vec::with_capacity(13 + payload.len());
        signed.extend_from_slice(MAGIC);
        signed.push(VERSION);
        signed.extend_from_slice(&self.key_id());
        signed.extend_from_slice(payload);
        let signature = self.pair.sign(&signed);
        let mut out = Vec::with_capacity(HEADER + payload.len());
        out.extend_from_slice(&signed[..13]);
        out.extend_from_slice(signature.as_ref());
        out.extend_from_slice(payload);
        out
    }
}

/// The development key: what the local stand-in store and the tests sign with,
/// and what only debug builds of the apps accept. Never kryo.to's.
pub const DEV_SEED: [u8; 32] = *b"kryoto-kdn-development-key-only!";
/// The game key the stand-in and the tests use.
pub const DEV_GAME_KEY: GameKey = GameKey(*b"kryoto-kdn-development-game-key!");

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Manifest {
        let mut m = Manifest::new(crate::chunker::KDN);
        let id = ChunkId::of(b"hello");
        m.chunks.push(Chunk { id, size: 5, sealed: 34, pack: None });
        m.files.push(File { path: "bin/game.exe".into(), size: 10, sha256: "ab".repeat(32), exe: true, part: None, chunks: vec![0, 0] });
        m
    }

    #[test]
    fn signs_and_opens() {
        let key = Signer::from_seed(&DEV_SEED).unwrap();
        let env = sample().sign(&DEV_GAME_KEY, &key).unwrap();
        let (back, id) = Manifest::open(&env, &[key.public_key()], &DEV_GAME_KEY).unwrap();
        assert_eq!(back, sample());
        assert_eq!(id.len(), 64);
    }

    #[test]
    fn another_key_or_a_changed_byte_is_refused() {
        let key = Signer::from_seed(&DEV_SEED).unwrap();
        let other = Signer::from_seed(&[7u8; 32]).unwrap();
        let env = sample().sign(&DEV_GAME_KEY, &key).unwrap();
        assert!(matches!(Manifest::open(&env, &[other.public_key()], &DEV_GAME_KEY), Err(Error::BadSignature)));
        let mut changed = env.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert!(matches!(Manifest::open(&changed, &[key.public_key()], &DEV_GAME_KEY), Err(Error::BadSignature)));
        assert!(Manifest::open(&env[..40], &[key.public_key()], &DEV_GAME_KEY).is_err());
    }

    #[test]
    fn another_games_key_does_not_open_it() {
        let key = Signer::from_seed(&DEV_SEED).unwrap();
        let env = sample().sign(&DEV_GAME_KEY, &key).unwrap();
        assert!(matches!(Manifest::open(&env, &[key.public_key()], &GameKey([1; 32])), Err(Error::WrongKey)));
        assert!(!env.windows(8).any(|w| w == b"game.exe"), "nothing readable in what is stored");
    }

    #[test]
    fn a_forged_manifest_is_refused_whoever_it_claims_to_be_from() {
        let ours = Signer::from_seed(&DEV_SEED).unwrap();
        let forger = Signer::from_seed(&[7u8; 32]).unwrap();
        let payload = sample().payload(&DEV_GAME_KEY).unwrap();
        // Signed by the forger, with our key id written over theirs.
        let mut env = forger.envelope(&payload);
        env[5..13].copy_from_slice(&ours.key_id());
        assert!(matches!(Manifest::open(&env, &[ours.public_key()], &DEV_GAME_KEY), Err(Error::BadSignature)));
        // Our signature, over another payload.
        let mut other = sample();
        other.files[0].path = "bin/evil.exe".into();
        let mut env = ours.envelope(&payload)[..HEADER].to_vec();
        env.extend_from_slice(&other.payload(&DEV_GAME_KEY).unwrap());
        assert!(matches!(Manifest::open(&env, &[ours.public_key()], &DEV_GAME_KEY), Err(Error::BadSignature)));
        // No keys trusted at all (a release build before kryo.to has its key).
        assert!(matches!(Manifest::open(&ours.envelope(&payload), &[], &DEV_GAME_KEY), Err(Error::BadSignature)));
    }

    #[test]
    fn a_signed_manifest_with_a_hostile_path_is_still_refused() {
        let key = Signer::from_seed(&DEV_SEED).unwrap();
        let mut m = sample();
        m.files[0].path = "../../Startup/evil.exe".into();
        assert!(m.sign(&DEV_GAME_KEY, &key).is_err(), "never signed by our own code");
        // Signed all the same (a bug or a break-in on our side).
        let json = zstd::bulk::compress(&m.to_json().unwrap(), 1).unwrap();
        let env = key.envelope(&DEV_GAME_KEY.seal(&json).unwrap());
        assert!(matches!(Manifest::open(&env, &[key.public_key()], &DEV_GAME_KEY), Err(Error::BadManifest(_))));
    }

    #[test]
    fn a_bomb_stops_at_the_limit() {
        let key = Signer::from_seed(&DEV_SEED).unwrap();
        let mut enc = zstd::stream::write::Encoder::new(Vec::new(), 1).unwrap();
        let zeros = vec![0u8; 1 << 20];
        for _ in 0..(MAX_JSON >> 20) + 8 {
            std::io::Write::write_all(&mut enc, &zeros).unwrap();
        }
        let bomb = enc.finish().unwrap();
        assert!(bomb.len() < 1 << 20);
        let env = key.envelope(&DEV_GAME_KEY.seal(&bomb).unwrap());
        assert!(matches!(Manifest::open(&env, &[key.public_key()], &DEV_GAME_KEY), Err(Error::BadManifest(_))));
    }

    #[test]
    fn unsafe_paths_are_refused() {
        for p in ["NUL", "con.txt", "Data/aux", "data/LPT1.dat", "com\u{b9}.cfg", "nul .txt", ".kdn-progress", ".KDN-progress.tmp", "a\u{1}b", "./a", "a/.", "C:", "x:stream", "tab\there"] {
            assert!(check_path(p).is_err(), "{p}");
        }
        assert!(check_path(&"a".repeat(256)).is_err());
        assert!(check_path(&"abc/".repeat(300)).is_err());
        for p in ["console.exe", "Data/auxiliary.pak", "com10.dat", "COM.dll", "lpt.txt", "Data/.kdn-progress"] {
            check_path(p).unwrap();
        }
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
        let mut m = sample();
        m.files.push(m.files[0].clone());
        m.files[1].path = "bin/GAME.exe/inner.dll".into();
        assert!(m.validate().is_err(), "a file inside a file");
        let mut m = sample();
        m.dirs.push("Bin/game.exe".into());
        assert!(m.validate().is_err(), "a folder where a file is");
        let mut m = sample();
        m.chunks.push(m.chunks[0]);
        assert!(m.validate().is_err(), "one chunk listed twice");
    }

    #[test]
    fn a_pack_name_is_a_hash_and_nothing_else() {
        for name in ["../../manifests/x", "", "http://evil/x", &"g".repeat(64), &"A".repeat(64)] {
            let mut m = sample();
            m.packs.push(name.to_string());
            m.chunks[0].pack = Some((0, 0));
            assert!(m.validate().is_err(), "{name}");
        }
        let mut m = sample();
        m.packs.push("0".repeat(64));
        m.chunks[0].pack = Some((0, 0));
        m.validate().unwrap();
        m.chunks[0].pack = Some((0, u64::MAX - 3));
        assert!(m.validate().is_err(), "an offset that would overflow");
    }
}
