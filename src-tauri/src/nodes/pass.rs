//! The player pass (NODES-SPEC.md, "Player pass"), the bundle keys that come
//! with it, and the game keys this PC can install with while kryo.to is down.
//!
//! - Desktop makes a session key (Ed25519) once and keeps it in the vault;
//!   kryo.to's `POST /api/nodes/pass` signs a pass for its public half. Nodes
//!   check the pass offline (`Authorization: Kryoto-Pass <envelope>`), and
//!   receipts are signed with the session key.
//! - Signed-in players also get the current and next bundle keys. With them
//!   the key bundle (`keys/<sha256>`, named by the catalog root) opens, and any
//!   published game installs from the nodes while kryo.to cannot be reached.
//! - The keys of games installed or started here are kept too, whatever the bundle.

use std::sync::Mutex;

use kryoto_depot::nodes::{self, BundleKey, Envelope, KeyBundle, Pass};
use kryoto_depot::GameKey;
use tauri::{AppHandle, Runtime};

use super::vault;

/// A pass is asked for again this long before it ends.
const RENEW_BEFORE: u64 = 2 * 86_400;

fn session_seed() -> Option<[u8; 32]> {
    if let Some(seed) = vault::read().session_seed.as_deref().and_then(nodes::key_from_hex) {
        return Some(seed);
    }
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).ok()?;
    vault::update(|v| v.session_seed = Some(hex::encode(seed))).ok()?;
    Some(seed)
}

/// The session key's public half, hex.
fn session_public(seed: &[u8; 32]) -> Option<String> {
    nodes::public_key_of(seed).ok().map(hex::encode)
}

/// The pass to send to nodes, while it holds.
pub fn header() -> Option<String> {
    let v = vault::read();
    let pass = v.pass.as_ref().filter(|_| v.pass_not_after > super::now())?;
    Some(Pass::header(pass))
}

/// Ask kryo.to for a pass when there is none or it is about to end. Best
/// effort: with kryo.to down the one held is used until it ends.
pub async fn renew<R: Runtime>(app: &AppHandle<R>) {
    let held = tauri::async_runtime::spawn_blocking(vault::read).await.unwrap_or_default();
    let fresh = held.pass.is_some() && held.pass_not_after > super::now() + RENEW_BEFORE;
    let signed_in = crate::phone::signed_in(app);
    // A signed-in player with a guest's pass (no bundle keys) asks again.
    if fresh && !(signed_in && held.bundle_keys.iter().all(|k| k.not_after <= super::now())) {
        return;
    }
    let Some(seed) = tauri::async_runtime::spawn_blocking(session_seed).await.ok().flatten() else { return };
    let Some(public) = session_public(&seed) else { return };
    let (status, body) = match crate::phone::nodes_post(app, "/api/nodes/pass", &serde_json::json!({ "session": public })).await {
        Ok(answer) => answer,
        Err(e) => return crate::logging::info("nodes", &format!("no new pass: {e}")),
    };
    if !(200..300).contains(&status) {
        return crate::logging::info("nodes", &format!("no new pass: kryo.to answered {status}"));
    }
    let Ok(pass) = serde_json::from_value::<Envelope>(body["pass"].clone()) else {
        return crate::logging::warn("nodes", "kryo.to's pass does not read");
    };
    // Checked when a directory is held (its keys); taken as it is otherwise,
    // since only nodes need to trust it and they check it themselves.
    let not_after = match super::directory::current() {
        Some(d) => match Pass::check(&pass, &d.checked.keys, super::now()) {
            Ok(p) if p.session == public => p.not_after,
            Ok(_) => return crate::logging::warn("nodes", "kryo.to's pass is for another session key"),
            Err(e) => return crate::logging::warn("nodes", &format!("kryo.to's pass was refused: {e}")),
        },
        None => body["notAfter"].as_u64().or_else(|| body["not_after"].as_u64()).unwrap_or(super::now() + 86_400),
    };
    let keys: Vec<BundleKey> = serde_json::from_value::<Vec<BundleKey>>(body["bundle_keys"].clone())
        .or_else(|_| serde_json::from_value::<Vec<BundleKey>>(body["bundleKeys"].clone()))
        .unwrap_or_default()
        .into_iter()
        .filter(|k| k.bytes().is_some())
        .collect();
    let now = super::now();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        vault::update(|v| {
            v.pass = Some(pass);
            v.pass_not_after = not_after;
            // New keys added; old ones kept until they end, so a bundle made
            // just before a key change still opens.
            for k in keys {
                if !v.bundle_keys.iter().any(|h| h.id == k.id) {
                    v.bundle_keys.push(k);
                }
            }
            v.bundle_keys.retain(|k| k.not_after > now);
        })
    })
    .await;
    *BUNDLE.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// Sign a receipt with the session key.
pub fn sign_receipt(node: &str, objects: Vec<nodes::ReceiptObject>) -> Option<Envelope> {
    let seed = vault::read().session_seed.as_deref().and_then(nodes::key_from_hex)?;
    nodes::Receipt::sign(node, objects, super::now(), &seed).ok()
}

/// The key bundle as last opened: (its object key, the games in it).
static BUNDLE: Mutex<Option<(String, std::collections::BTreeMap<String, String>)>> = Mutex::new(None);

/// A game's key: one this PC kept, or the key bundle's.
pub async fn game_key<R: Runtime>(app: &AppHandle<R>, slug: &str) -> Option<GameKey> {
    let kept = tauri::async_runtime::spawn_blocking(vault::read).await.unwrap_or_default();
    if let Some(key) = kept.games.get(slug).and_then(|k| GameKey::from_hex(k)) {
        return Some(key);
    }
    if kept.bundle_keys.is_empty() {
        return None;
    }
    let object = super::directory::current()?.checked.catalog.as_ref()?.keys.clone()?;
    {
        let held = BUNDLE.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((name, games)) = held.as_ref().filter(|(name, _)| *name == object) {
            let _ = name;
            return games.get(slug).and_then(|k| GameKey::from_hex(k));
        }
    }
    let bytes = super::mirror::object(app, &object).await.ok()?;
    let bundle = match KeyBundle::open(&bytes, &kept.bundle_keys) {
        Ok(b) => b,
        Err(e) => {
            crate::logging::warn("nodes", &format!("the key bundle: {e}"));
            return None;
        }
    };
    let key = bundle.games.get(slug).and_then(|k| GameKey::from_hex(k));
    *BUNDLE.lock().unwrap_or_else(|p| p.into_inner()) = Some((object, bundle.games));
    key
}
