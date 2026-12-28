//! What Kryoto Nodes need kept secret on this PC, in one sealed file
//! (`nodes/vault.sealed`, XChaCha20-Poly1305) whose key is in the OS secure
//! store the way chat's and Patchbay's secrets are:
//! - the player pass and the session key that signs its receipts,
//! - the bundle keys kryo.to gave with the pass (they open the key bundle),
//! - the keys of games this PC installed or started, so they install from the
//!   nodes while kryo.to cannot be reached.
//!
//! The file's key is one secure-store entry (a game key per entry would hit
//! Windows Credential Manager's size and count limits). A store that forgets
//! across restarts (KB-0368, `keyring_memory`) keeps it in the machine-sealed
//! file instead, like Patchbay's tokens.

use std::collections::BTreeMap;
use std::sync::Mutex;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use kryoto_depot::nodes::{BundleKey, Envelope};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

const SERVICE: &str = if cfg!(debug_assertions) {
    "to.kryo.desktop.dev.nodes"
} else if crate::channel::PREVIEW {
    "to.kryo.desktop.preview.nodes"
} else {
    "to.kryo.desktop.nodes"
};
const ENTRY: &str = "vault-key";
const AAD: &[u8] = b"KRYOTO-NODES-VAULT-V1";
/// The most game keys kept: far more than any library.
const MOST_GAMES: usize = 20_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vault {
    /// The pass's session key (an Ed25519 seed), hex.
    pub session_seed: Option<String>,
    pub pass: Option<Envelope>,
    pub pass_not_after: u64,
    /// The pass is a guest's (lower limits, no bundle keys).
    pub pass_guest: bool,
    pub bundle_keys: Vec<BundleKey>,
    /// Game keys (64 hex) by slug.
    pub games: BTreeMap<String, String>,
    /// Sharing with other players (share.rs): this PC's own node key, an
    /// Ed25519 seed, hex. Never a keeper's node key.
    pub sharer_seed: Option<String>,
}

static CACHE: Mutex<Option<Vault>> = Mutex::new(None);

fn path() -> Option<std::path::PathBuf> {
    crate::keyring_memory::dir().map(|d| d.join("nodes").join("vault.sealed"))
}

fn sealed_key_file() -> Option<crate::keyring_memory::MachineSealed> {
    crate::keyring_memory::dir().map(|d| crate::keyring_memory::MachineSealed::at(d.join("nodes-secrets.sealed")))
}

/// The vault's key: read, or made when `make` and there is none.
fn key(make: bool) -> Option<Zeroizing<[u8; 32]>> {
    let parse = |hex: &str| kryoto_depot::nodes::key_from_hex(hex.trim()).map(Zeroizing::new);
    let forgets = crate::keyring_memory::forgets();
    let entry = keyring::Entry::new(SERVICE, ENTRY).ok();
    let kept = if forgets {
        sealed_key_file().and_then(|f| f.read_all().remove(ENTRY)).and_then(|h| parse(&h))
    } else {
        entry.as_ref().and_then(|e| e.get_password().ok()).and_then(|h| parse(&h))
    };
    if kept.is_some() || !make {
        return kept;
    }
    let mut fresh = [0u8; 32];
    getrandom::fill(&mut fresh).ok()?;
    let hex = Zeroizing::new(hex::encode(fresh));
    let saved = if forgets {
        sealed_key_file().is_some_and(|f| {
            let mut all = f.read_all();
            all.insert(ENTRY.to_string(), hex.to_string());
            f.write_all(&all).is_ok()
        })
    } else {
        entry.is_some_and(|e| e.set_password(&hex).is_ok())
    };
    if !saved {
        crate::logging::warn("nodes", "this PC's secure store did not take the key for the nodes' secrets; game keys are not kept for when kryo.to is down");
        return None;
    }
    Some(Zeroizing::new(fresh))
}

fn load() -> Vault {
    let (Some(path), Some(key)) = (path(), key(false)) else { return Vault::default() };
    let Ok(bytes) = std::fs::read(&path) else { return Vault::default() };
    open(&bytes, &key).unwrap_or_default()
}

fn open(bytes: &[u8], key: &[u8; 32]) -> Option<Vault> {
    if bytes.len() < 24 + 16 {
        return None;
    }
    let mut nonce = [0u8; 24];
    nonce.copy_from_slice(&bytes[..24]);
    let plain = Zeroizing::new(XChaCha20Poly1305::new_from_slice(key).ok()?.decrypt(&XNonce::from(nonce), Payload { msg: &bytes[24..], aad: AAD }).ok()?);
    serde_json::from_slice(&plain).ok()
}

fn seal(vault: &Vault, key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let plain = Zeroizing::new(serde_json::to_vec(vault).map_err(|e| e.to_string())?);
    let body = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|e| e.to_string())?
        .encrypt(&XNonce::from(nonce), Payload { msg: &plain, aad: AAD })
        .map_err(|_| "Could not seal the nodes' secrets.".to_string())?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&body);
    Ok(out)
}

/// What is kept (read once a run). Talks to the secure store the first time:
/// not from the window's own thread.
pub fn read() -> Vault {
    let mut cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    cache.get_or_insert_with(load).clone()
}

/// Change what is kept, and write it.
pub fn update(change: impl FnOnce(&mut Vault)) -> Result<(), String> {
    let mut cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    let mut vault = cache.take().unwrap_or_else(load);
    let before = vault.clone();
    change(&mut vault);
    if vault.games.len() > MOST_GAMES {
        let extra = vault.games.len() - MOST_GAMES;
        let drop: Vec<String> = vault.games.keys().take(extra).cloned().collect();
        for k in drop {
            vault.games.remove(&k);
        }
    }
    let result = if vault == before {
        Ok(())
    } else {
        match (path(), key(true)) {
            (Some(path), Some(key)) => seal(&vault, &key).and_then(|bytes| write_private(&path, &bytes)),
            _ => Err("The nodes' secrets cannot be kept on this PC.".into()),
        }
    };
    *cache = Some(vault);
    result
}

fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    {
        use std::io::Write;
        let mut f = options.open(&tmp).map_err(|e| e.to_string())?;
        f.write_all(bytes).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Keep a game's key (from kryo.to's answer for an install, or a kept manifest).
pub fn keep_game_key(slug: &str, key_hex: &str) {
    if slug.is_empty() || kryoto_depot::nodes::key_from_hex(key_hex).is_none() {
        return;
    }
    if read().games.get(slug).map(String::as_str) == Some(key_hex) {
        return;
    }
    let (slug, key_hex) = (slug.to_string(), key_hex.to_string());
    if let Err(e) = update(|v| {
        v.games.insert(slug, key_hex);
    }) {
        crate::logging::warn("nodes", &format!("a game key was not kept: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_opens_only_with_its_key() {
        let mut v = Vault::default();
        v.games.insert("half-life".into(), "1".repeat(64));
        v.session_seed = Some("2".repeat(64));
        let sealed = seal(&v, &[3; 32]).unwrap();
        assert_eq!(open(&sealed, &[3; 32]), Some(v));
        assert_eq!(open(&sealed, &[4; 32]), None);
        // No game key in the clear on disk.
        assert!(!sealed.windows(8).any(|w| w == b"half-lif"));
    }
}
