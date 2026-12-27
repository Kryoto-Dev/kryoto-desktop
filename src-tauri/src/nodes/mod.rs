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
pub mod sign;
pub mod source;
pub mod tls;
pub mod vault;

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
