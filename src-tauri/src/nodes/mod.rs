//! Kryoto Nodes in Desktop (NODES-SPEC.md, CONTRACT.md in kryoto-node/docs):
//! players with the Node keeper role keep KDN's objects, the catalog and its
//! pictures on their PCs and serve them. Desktop:
//! - keeps the newest signed directory it can find (directory.rs),
//! - downloads a release's objects from the nodes that hold them first, and
//!   from Mocha when they fail (source.rs, kdn.rs), over TLS pinned to each
//!   node's signed key (tls.rs), with a pass (pass.rs) and receipts,
//! - keeps the bundle keys and the keys of games installed here in the OS
//!   secure store (vault.rs), so games install with kryo.to down,
//! - keeps a verified copy of the public catalog (mirror.rs) that the shell
//!   shows when kryo.to cannot be reached.
//!
//! Everything a node sends is checked: signatures by the root's delegated
//! key, objects by their hash. Settings > Downloads turns it off.

pub mod directory;
pub mod mirror;
pub mod pass;
pub mod source;
pub mod tls;
pub mod update;
pub mod vault;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Runtime};

/// The directory, the pass and the catalog are looked at this often.
const EVERY: Duration = Duration::from_secs(15 * 60);

/// Seconds since 1970 (UTC).
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The root keys this build trusts (the development root in debug builds only).
pub fn roots() -> Vec<[u8; 32]> {
    kryoto_depot::nodes::trusted_roots()
}

/// The player's switch (Settings > Downloads > Kryoto Nodes), on by default.
pub fn enabled<R: Runtime>(app: &AppHandle<R>) -> bool {
    crate::settings::load(app).use_nodes
}

static STARTED: AtomicBool = AtomicBool::new(false);
static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// At start: what was kept, then a look every [`EVERY`] while the app runs.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        {
            let app = app.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                directory::load_kept(&app);
                keep_installed_keys(&app);
            })
            .await;
        }
        // The window comes first.
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            if crate::system::EXITING.load(Ordering::SeqCst) {
                return;
            }
            if enabled(&app) {
                look(&app).await;
            }
            tokio::select! {
                () = tokio::time::sleep(EVERY) => {}
                () = WAKE.notified() => {}
            }
        }
    });
}

/// The directory, the pass, the catalog's copy.
async fn look<R: Runtime>(app: &AppHandle<R>) {
    directory::refresh(app).await;
    pass::renew(app).await;
    mirror::sync(app).await;
}

/// The switch or the directory's address changed in Settings.
pub fn settings_changed<R: Runtime>(_app: &AppHandle<R>) {
    source::forget_drops();
    WAKE.notify_one();
}

/// The keys of the games installed here (their kept manifests' keys), into
/// the vault: they install again from the nodes while kryo.to is down.
pub fn keep_installed_keys<R: Runtime>(app: &AppHandle<R>) {
    let Ok(games) = crate::library::load(app) else { return };
    for g in games {
        let (Some(slug), Some(id)) = (g.slug.as_deref(), g.kdn_manifest.as_deref()) else { continue };
        if let Some(key) = crate::kdn::kept_key(app, id) {
            vault::keep_game_key(slug, &key);
        }
    }
}

/* ── signers: Mocha links while kryo.to cannot sign them ───── */

/// The most keys one ask names (CONTRACT.md 23).
pub const SIGN_BATCH: usize = 200;

/// Whether a signer's address may be asked: https, or plain http to this PC
/// in a debug build (CONTRACT.md 12).
pub fn signer_ok(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    match u.scheme() {
        "https" => u.host_str().is_some(),
        "http" => cfg!(debug_assertions) && matches!(u.host_str(), Some("127.0.0.1" | "localhost")),
        _ => false,
    }
}

/// Asked when a directory names no signer that may be asked (an older one).
pub const DEFAULT_SIGNER: &str = "https://dl.kryo.to/nodes/sign";

/// The directory's signers, in its order, without repeats and at most four,
/// when nodes are on; dl.kryo.to when it names none that may be asked.
pub fn signers<R: Runtime>(app: &AppHandle<R>) -> Vec<String> {
    if !enabled(app) {
        return Vec::new();
    }
    directory::current().map(|h| signers_of(&h.checked.directory.signers)).unwrap_or_default()
}

fn signers_of(listed: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for u in listed.iter().filter(|u| signer_ok(u)) {
        if !out.contains(u) {
            out.push(u.clone());
        }
    }
    if out.is_empty() {
        out.push(DEFAULT_SIGNER.to_string());
    }
    out.truncate(4);
    out
}

/// Why the signers gave no links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignTrouble {
    /// None answered (or none is listed): worth asking again later.
    Unreachable(String),
    /// One answered and refused (the pass, a limit): what it said.
    Refused(String),
}

/// Links to `keys` from the first signer that answers (`POST <signer>
/// {keys}` with the pass): `{links:{key:url}, failed:[key]}`. Keys it could
/// not sign are left out of the map.
pub async fn sign_links_at(signers: &[String], pass: Option<&str>, keys: &[String]) -> Result<HashMap<String, String>, SignTrouble> {
    let mut last = SignTrouble::Unreachable("no signer is listed".into());
    let client = crate::net::builder().timeout(Duration::from_secs(30)).build().map_err(|e| SignTrouble::Unreachable(e.to_string()))?;
    for url in signers.iter().filter(|u| signer_ok(u)) {
        let mut req = client.post(url).json(&serde_json::json!({ "keys": keys }));
        if let Some(p) = pass {
            req = req.header(reqwest::header::AUTHORIZATION, p);
        }
        let res = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                last = SignTrouble::Unreachable(crate::logging::why(&e));
                continue;
            }
        };
        let status = res.status().as_u16();
        let body: serde_json::Value = res.json().await.unwrap_or_default();
        match status {
            200..=299 => {
                let links: HashMap<String, String> = serde_json::from_value(body["links"].clone()).unwrap_or_default();
                let fine = |u: &str| url::Url::parse(u).is_ok_and(|u| u.scheme() == "https" || (cfg!(debug_assertions) && u.scheme() == "http" && matches!(u.host_str(), Some("127.0.0.1" | "localhost"))));
                return Ok(links.into_iter().filter(|(k, u)| keys.contains(k) && fine(u)).collect());
            }
            // Busy or down: the next signer.
            408 | 429 | 500..=599 => last = SignTrouble::Unreachable(format!("{} answered {status}", url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default())),
            _ => last = SignTrouble::Refused(body["message"].as_str().or_else(|| body["error"].as_str()).unwrap_or("refused").to_string()),
        }
    }
    Err(last)
}

/// [`sign_links_at`] with this PC's signers and pass.
pub async fn sign_links<R: Runtime>(app: &AppHandle<R>, keys: &[String]) -> Result<HashMap<String, String>, SignTrouble> {
    let signers = signers(app);
    if signers.is_empty() {
        return Err(SignTrouble::Unreachable("no signer is listed".into()));
    }
    sign_links_at(&signers, pass::header().as_deref(), keys).await
}

/* ── for Settings ───────────────────────────────────────────── */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryStatus {
    pub seq: u64,
    pub issued: u64,
    pub expires: u64,
    pub stale: bool,
    pub from: String,
    pub nodes: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogStatus {
    pub seq: u64,
    pub issued: u64,
    /// Its index is on this PC.
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PassStatus {
    pub not_after: u64,
    pub guest: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dropped {
    pub node: String,
    pub why: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodesStatus {
    pub enabled: bool,
    pub directory: Option<DirectoryStatus>,
    pub catalog: Option<CatalogStatus>,
    pub pass: Option<PassStatus>,
    pub bundle_keys: usize,
    pub kept_game_keys: usize,
    pub dropped: Vec<Dropped>,
}

fn status<R: Runtime>(app: &AppHandle<R>) -> NodesStatus {
    let held = directory::current();
    let kept = vault::read();
    let now = now();
    NodesStatus {
        enabled: enabled(app),
        directory: held.as_ref().map(|h| DirectoryStatus {
            seq: h.checked.directory.seq,
            issued: h.checked.directory.issued,
            expires: h.checked.directory.expires,
            stale: h.stale(),
            from: h.from.clone(),
            nodes: h.checked.nodes.len(),
        }),
        catalog: held.as_ref().and_then(|h| h.checked.catalog.as_ref()).map(|c| CatalogStatus { seq: c.seq, issued: c.issued, cached: mirror::has_index(app, &c.index) }),
        pass: kept.pass.as_ref().filter(|_| kept.pass_not_after > now).map(|_| PassStatus { not_after: kept.pass_not_after, guest: kept.pass_guest }),
        bundle_keys: kept.bundle_keys.iter().filter(|k| k.not_after > now).count(),
        kept_game_keys: kept.games.len(),
        dropped: source::dropped().into_iter().map(|(node, why)| Dropped { node, why }).collect(),
    }
}

#[tauri::command(async)]
pub fn nodes_status(app: AppHandle) -> NodesStatus {
    status(&app)
}

/// Settings' "Check now": the directory, the pass and the catalog, at once.
#[tauri::command]
pub async fn nodes_refresh(app: AppHandle) -> Result<NodesStatus, String> {
    if enabled(&app) {
        source::forget_drops();
        look(&app).await;
    }
    tauri::async_runtime::spawn_blocking(move || status(&app)).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signers_are_https_in_order_with_dl_kryo_to_by_default() {
        assert_eq!(signers_of(&[]), vec![DEFAULT_SIGNER.to_string()]);
        let listed: Vec<String> = ["https://dl.kryo.to/nodes/sign", "http://evil.example/nodes/sign", "https://spare.example/nodes/sign", "https://dl.kryo.to/nodes/sign", "ftp://x/y", "https://a.example/s", "https://b.example/s", "https://c.example/s"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(signers_of(&listed), vec!["https://dl.kryo.to/nodes/sign", "https://spare.example/nodes/sign", "https://a.example/s", "https://b.example/s"]);
        assert_eq!(signers_of(&["http://evil.example/nodes/sign".to_string()]), vec![DEFAULT_SIGNER.to_string()]);
    }
}
