//! KDN installs: a release kryo.to publishes as chunks (`format: "depot"`)
//! is installed while it downloads, Steam's way (crates/kryoto-depot).
//!
//! The archive engine in downloads.rs stays for releases that are archives
//! (mirrors, old releases until they are moved); which engine runs is picked
//! per release by the format kryo.to lists for it (`release_for`).
//!
//! What happens, in the queue's turn like any download:
//! 1. The signed manifest is fetched and checked against the keys this app
//!    trusts (`trusted_keys`), and kept in `<app data>/kdn/` for updates and
//!    "Verify integrity of game files".
//! 2. Fresh install: every file is created at full size in the hidden
//!    `.<Title>.installing` folder beside where the game goes. Update: only
//!    the files that changed, with every chunk the installed build already has
//!    copied from it, so the game stays playable until the swap.
//! 3. The missing chunks come on several connections, each checked and
//!    written in place as it arrives (`fetch_missing`), with the player's
//!    speed limit, Pause and Cancel; a checkpoint every few seconds makes a
//!    resume after a crash fetch only what the disk did not confirm.
//! 4. The staged files are moved into the game's folder (the update backup
//!    journal and Undo work as for archives), files the release no longer has
//!    are removed, and the game is listed as installed.

use crate::downloads::{self, Limiter, Status, RUN};
use futures_util::StreamExt;
use kryoto_depot::install::{Fetch, Install};
use kryoto_depot::Manifest;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Where a KDN release is, as kryo.to's listing gives it for one build:
/// `releases[].kdn` (the stand-in, `scripts/kdn-standin.mjs`, answers the same).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KdnRelease {
    /// The signed manifest's address.
    pub manifest: String,
    /// Its id (SHA-256 of its payload), checked once it is fetched.
    pub manifest_id: String,
    /// Base address chunks, packs and manifests are fetched from by key.
    pub store: String,
    /// A short-lived token for the store, bound to this network like today's links.
    pub token: Option<String>,
}

/// Requests are joined up to this much.
const MAX_SPAN: u64 = 16 << 20;
/// Bytes between two needed chunks of a pack that are fetched and thrown away
/// rather than starting a second request.
const MAX_GAP: u64 = 512 << 10;
/// How often what was written is made durable and recorded.
const CHECKPOINT_EVERY: Duration = Duration::from_secs(10);
/// A connection quiet this long is dropped and opened again.
const STALL: Duration = Duration::from_secs(30);
/// A request that keeps failing fails the download after this many tries.
const TRIES: u32 = 8;
/// Rounds of fetching a chunk that arrives damaged before giving up on it.
const DAMAGED_ROUNDS: u32 = 3;

/// kryo.to's manifest keys. Empty until kryo.to has its signing key (next
/// step of the plan): until then only debug builds install KDN releases, with
/// the development key the stand-in signs with.
const KRYO_KEYS: &[[u8; 32]] = &[];

pub fn trusted_keys() -> Vec<[u8; 32]> {
    #[allow(unused_mut)]
    let mut keys = KRYO_KEYS.to_vec();
    #[cfg(debug_assertions)]
    if let Ok(signer) = kryoto_depot::manifest::Signer::from_seed(&kryoto_depot::manifest::DEV_SEED) {
        keys.push(signer.public_key());
    }
    keys
}

/// The KDN release for this build in a game's listing, if it is one: the
/// release asked for (`release`, a version), else the current one.
pub fn release_in(listing: &serde_json::Value, release: Option<&str>) -> Option<KdnRelease> {
    let picked = downloads::listed_build(listing, release)?;
    if picked["format"].as_str() != Some("depot") {
        return None;
    }
    let kdn: KdnRelease = serde_json::from_value(picked["kdn"].clone()).ok()?;
    (!kdn.manifest.is_empty() && !kdn.store.is_empty() && kdn.manifest_id.len() == 64).then_some(kdn)
}

/// Asks the game's listing whether this build is a KDN release.
pub async fn release_for<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, slug: &str, release: Option<&str>) -> Option<KdnRelease> {
    let listing = downloads::game_listing(app, client, slug).await?;
    release_in(&listing, release)
}

fn manifests_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("kdn"))
}

/// A manifest this PC kept, checked again (it is the app's own file, but a
/// damaged one must not steer an update or a repair).
pub fn kept_manifest<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<Manifest> {
    let bytes = std::fs::read(manifests_dir(app)?.join(format!("{id}.kdnm"))).ok()?;
    let (m, got) = Manifest::open(&bytes, &trusted_keys()).ok()?;
    (got == id).then_some(m)
}

async fn fetch_manifest<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, kdn: &KdnRelease) -> Result<Manifest, String> {
    if let Some(m) = kept_manifest(app, &kdn.manifest_id) {
        return Ok(m);
    }
    let mut req = client.get(&kdn.manifest);
    if let Some(t) = &kdn.token {
        req = req.bearer_auth(t);
    }
    let res = req.send().await.map_err(|e| format!("Could not fetch the release's file list: {e}"))?;
    if !res.status().is_success() {
        return Err(format!("Could not fetch the release's file list (HTTP {}).", res.status().as_u16()));
    }
    let bytes = res.bytes().await.map_err(|e| format!("Could not fetch the release's file list: {e}"))?;
    let (manifest, id) = Manifest::open(&bytes, &trusted_keys()).map_err(|e| format!("The release's file list was refused: {e}."))?;
    if id != kdn.manifest_id {
        return Err("The release's file list is not the one kryo.to named.".into());
    }
    if let Some(dir) = manifests_dir(app) {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(format!("{id}.kdnm")), &bytes);
    }
    Ok(manifest)
}

/* ── the network side, without the app (tested below) ───────── */

/// What `fetch_missing` reports as it goes.
#[derive(Default)]
pub struct Counters {
    /// Sealed bytes that arrived.
    pub received: AtomicU64,
    /// What it is waiting on right now, for the row ("Connection lost...").
    pub notice: Mutex<Option<String>>,
}

/// Fetch every chunk `install` still misses from `store`, on `connections`
/// connections, writing each as it arrives. Stops with `downloads::STOPPED`
/// when `stop` leaves RUN. The caller checkpoints the install as it likes; a
/// checkpoint runs here too every `CHECKPOINT_EVERY`.
pub async fn fetch_missing(
    install: Arc<Install>,
    client: reqwest::Client,
    store: String,
    token: Option<String>,
    connections: usize,
    limiter: Arc<Limiter>,
    stop: Arc<AtomicU8>,
    counters: Arc<Counters>,
) -> Result<(), String> {
    let checkpointer = {
        let (install, stop) = (install.clone(), stop.clone());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(CHECKPOINT_EVERY).await;
                let i = install.clone();
                let _ = tokio::task::spawn_blocking(move || i.checkpoint()).await;
                if stop.load(Ordering::SeqCst) != RUN {
                    return;
                }
            }
        })
    };
    let result = fetch_rounds(&install, &client, &store, token.as_deref(), connections, &limiter, &stop, &counters).await;
    checkpointer.abort();
    let i = install.clone();
    let synced = tokio::task::spawn_blocking(move || i.checkpoint()).await.map_err(|e| e.to_string())?;
    result?;
    synced.map_err(|e| format!("Could not save the progress: {e}"))
}

#[allow(clippy::too_many_arguments)]
async fn fetch_rounds(
    install: &Arc<Install>,
    client: &reqwest::Client,
    store: &str,
    token: Option<&str>,
    connections: usize,
    limiter: &Arc<Limiter>,
    stop: &Arc<AtomicU8>,
    counters: &Arc<Counters>,
) -> Result<(), String> {
    for round in 0..DAMAGED_ROUNDS {
        let plan = install.plan(MAX_SPAN, MAX_GAP);
        if plan.is_empty() {
            return Ok(());
        }
        let queue = Arc::new(Mutex::new(VecDeque::from(plan)));
        let damaged = Arc::new(AtomicU64::new(0));
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..connections.max(1) {
            let (queue, install, client, store, token) = (queue.clone(), install.clone(), client.clone(), store.to_string(), token.map(str::to_string));
            let (limiter, stop, counters, damaged) = (limiter.clone(), stop.clone(), counters.clone(), damaged.clone());
            tasks.spawn(async move {
                loop {
                    let Some(fetch) = queue.lock().unwrap_or_else(|p| p.into_inner()).pop_front() else { return Ok(()) };
                    fetch_with_retries(&install, &client, &store, token.as_deref(), fetch, &limiter, &stop, &counters, &damaged).await?;
                }
            });
        }
        while let Some(done) = tasks.join_next().await {
            let failed = match done {
                Ok(Ok(())) => continue,
                Ok(Err(e)) => e,
                Err(e) => e.to_string(),
            };
            // A connection that failed for good: the others stop too, rather
            // than carrying on with a download that will fail anyway. What
            // they wrote is kept (each chunk is marked done only once written).
            tasks.abort_all();
            while tasks.join_next().await.is_some() {}
            return Err(failed);
        }
        if stop.load(Ordering::SeqCst) != RUN {
            return Err(downloads::STOPPED.into());
        }
        if damaged.load(Ordering::SeqCst) == 0 {
            // Everything asked for arrived; anything still missing is a new round's.
            continue;
        }
        crate::logging::warn("kdn", &format!("{} chunks arrived damaged in round {}; fetching them again", damaged.load(Ordering::SeqCst), round + 1));
    }
    if install.is_complete() {
        Ok(())
    } else {
        Err(format!(
            "{} pieces of the game kept arriving damaged. Your connection or something on it (an antivirus scanning downloads, a proxy) changes them; press Retry to try again.",
            install.remaining().len()
        ))
    }
}

/// The chunks of `fetch` that are still missing, as a request of their own.
fn still_needed(install: &Install, mut fetch: Fetch) -> Option<Fetch> {
    fetch.chunks.retain(|(c, _, _)| !install.is_done(*c));
    let (first, last) = (fetch.chunks.first()?.1, fetch.chunks.last()?);
    let end = last.1 + u64::from(last.2);
    for c in &mut fetch.chunks {
        c.1 -= first;
    }
    fetch.offset += first;
    fetch.len = end - first;
    Some(fetch)
}

#[allow(clippy::too_many_arguments)]
async fn fetch_with_retries(
    install: &Arc<Install>,
    client: &reqwest::Client,
    store: &str,
    token: Option<&str>,
    fetch: Fetch,
    limiter: &Limiter,
    stop: &AtomicU8,
    counters: &Counters,
    damaged: &AtomicU64,
) -> Result<(), String> {
    let mut fetch = fetch;
    let mut failures = 0u32;
    loop {
        if stop.load(Ordering::SeqCst) != RUN {
            return Ok(());
        }
        match fetch_one(install, client, store, token, &fetch, limiter, stop, counters, damaged).await {
            Ok(()) => {
                *counters.notice.lock().unwrap_or_else(|p| p.into_inner()) = None;
                return Ok(());
            }
            Err(e) => {
                failures += 1;
                if failures >= TRIES {
                    return Err(format!("Kryoto's storage kept failing ({e}). Press Retry: what arrived is kept."));
                }
                let wait = (1u64 << failures.min(5)).min(30);
                *counters.notice.lock().unwrap_or_else(|p| p.into_inner()) = Some(format!("Connection trouble ({e}). Trying again in {wait} s."));
                for _ in 0..wait * 4 {
                    if stop.load(Ordering::SeqCst) != RUN {
                        return Ok(());
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                match still_needed(install, fetch) {
                    Some(f) => fetch = f,
                    None => return Ok(()),
                }
            }
        }
    }
}

/// One ranged GET; each chunk is accepted as soon as its bytes are in.
#[allow(clippy::too_many_arguments)]
async fn fetch_one(
    install: &Arc<Install>,
    client: &reqwest::Client,
    store: &str,
    token: Option<&str>,
    fetch: &Fetch,
    limiter: &Limiter,
    stop: &AtomicU8,
    counters: &Counters,
    damaged: &AtomicU64,
) -> Result<(), String> {
    let url = format!("{}{}", store, fetch.key);
    let mut req = client.get(&url).header(reqwest::header::RANGE, format!("bytes={}-{}", fetch.offset, fetch.offset + fetch.len - 1));
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let res = tokio::time::timeout(STALL, req.send()).await.map_err(|_| "no answer".to_string())?.map_err(|e| e.to_string())?;
    let code = res.status().as_u16();
    // 200 is the whole object: right only when that is what was asked for.
    let whole = code == 200 && fetch.offset == 0 && res.content_length() == Some(fetch.len);
    if code != 206 && !whole {
        return Err(format!("HTTP {code}"));
    }
    let mut stream = res.bytes_stream();
    let mut buf: Vec<u8> = Vec::with_capacity(fetch.len as usize);
    let mut next = 0usize;
    let mut last_data = Instant::now();
    loop {
        if stop.load(Ordering::SeqCst) != RUN {
            return Ok(());
        }
        let piece = match tokio::time::timeout(Duration::from_millis(250), stream.next()).await {
            Err(_) if last_data.elapsed() >= STALL => return Err(format!("no data for {} s", STALL.as_secs())),
            Err(_) => continue,
            Ok(None) => break,
            Ok(Some(Err(e))) => return Err(e.to_string()),
            Ok(Some(Ok(p))) => p,
        };
        last_data = Instant::now();
        let room = (fetch.len as usize).saturating_sub(buf.len());
        buf.extend_from_slice(&piece[..piece.len().min(room)]);
        counters.received.fetch_add(piece.len().min(room) as u64, Ordering::SeqCst);
        limiter.take(piece.len() as u64).await;
        while let Some(&(c, at, len)) = fetch.chunks.get(next) {
            let end = at as usize + len as usize;
            if end > buf.len() {
                break;
            }
            let sealed = buf[at as usize..end].to_vec();
            let i = install.clone();
            match tokio::task::spawn_blocking(move || i.accept(c, &sealed)).await.map_err(|e| e.to_string())? {
                Ok(_) => {}
                Err(kryoto_depot::Error::BadChunk(_)) => {
                    damaged.fetch_add(1, Ordering::SeqCst);
                }
                Err(e) => return Err(format!("Writing the game's files failed: {e}")),
            }
            next += 1;
        }
        if next == fetch.chunks.len() {
            return Ok(());
        }
    }
    if next < fetch.chunks.len() {
        return Err("the connection closed early".into());
    }
    Ok(())
}

/* ── the download row ───────────────────────────────────────── */

/// Connections for a KDN install: the player's setting, with fewer on a hard
/// disk, where many writes at once in different places are slow (D: on the
/// owner's PC). 8 by default, as Steam uses about that many.
pub fn connections_for(setting: u32, hard_disk: bool) -> usize {
    let wanted = if setting <= 1 { 8 } else { setting.clamp(2, 16) } as usize;
    if hard_disk {
        wanted.min(4)
    } else {
        wanted
    }
}

/// Install (or update) the game of row `id` from its KDN release.
pub async fn run<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &Arc<AtomicU8>, settings: &crate::settings::Settings, kdn: KdnRelease) -> Result<(), String> {
    let client = downloads::client_builder().build().map_err(|e| e.to_string())?;
    downloads::edit_row(app, id, |d| {
        d.kdn = Some(kdn.clone());
        d.started_at = Some(downloads::now());
        d.unpack_started_at = None;
    });
    downloads::set_status_pub(app, id, Status::Resolving, None);
    let manifest = Arc::new(fetch_manifest(app, &client, &kdn).await?);
    let item = downloads::snapshot(app, id).ok_or("The download is gone.")?;
    let title = if item.meta.title.trim().is_empty() { item.slug.clone().unwrap_or_default() } else { item.meta.title.clone() };
    let games = crate::library::load(app).unwrap_or_default();
    let existing = item.slug.as_ref().and_then(|s| games.iter().find(|g| g.slug.as_deref() == Some(s.as_str())).cloned()).filter(|g| !g.install_dir.is_empty());
    if let Some(game) = existing.as_ref().filter(|g| crate::library::is_running(app, &g.id)) {
        // Q23: the old build plays on while an update downloads; only the swap
        // waits. Fresh rows for a running game are refused as the archive path does.
        if game.kdn_manifest.is_none() {
            return Err(downloads::close_first(&game.title));
        }
    }
    let parts = existing.as_ref().filter(|g| g.kdn_manifest.is_some()).map(|g| g.kdn_parts.clone()).unwrap_or_else(|| manifest.default_parts());
    let dest = existing.as_ref().map(|g| PathBuf::from(&g.install_dir)).unwrap_or_else(|| downloads::install_dest(&games, settings, &item, &title));
    let parent = dest.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(&settings.library_dir));
    let staging = parent.join(format!(".{}.installing", downloads::plain_name(&title, item.slug.as_deref())));

    // What to write: everything, or for an update only what changed.
    let old = existing.as_ref().and_then(|g| g.kdn_manifest.as_deref()).and_then(|m| kept_manifest(app, m));
    let (files, removed, local_from): (Vec<u32>, Vec<String>, Option<Local>) = match &old {
        Some(old) => {
            let d = kryoto_depot::diff::diff(old, &parts, &manifest, &parts);
            (d.to_write(), d.removed.clone(), Some(Local::Manifest(old.clone(), dest.clone())))
        }
        None => {
            let all = (0..manifest.files.len() as u32).filter(|&i| Manifest::wanted(&manifest.files[i as usize], &parts)).collect();
            // A game installed before from an archive (Q26): adopted by its
            // files' chunk ids, read only where a release file has the same path.
            let adopt = existing.as_ref().map(|_| Local::Scan(dest.clone()));
            (all, Vec::new(), adopt)
        }
    };
    let write_bytes: u64 = files.iter().map(|&f| manifest.files[f as usize].size).sum();
    if files.is_empty() && removed.is_empty() && old.is_some() {
        downloads::set_status_pub(app, id, Status::Installed, None);
        return Ok(());
    }
    // Room for the files written, reserved at the start (Q22).
    let have_already = staging_size(&staging);
    crate::storage::check_room(&parent, write_bytes.saturating_sub(have_already), &title)?;
    downloads::edit_row(app, id, |d| {
        d.staging = Some(staging.to_string_lossy().into_owned());
        d.install_dir = Some(dest.to_string_lossy().into_owned());
    });

    downloads::set_status_pub(app, id, Status::Downloading, None);
    let manifest_id = kdn.manifest_id.clone();
    let (m, st, fl) = (manifest.clone(), staging.clone(), files.clone());
    let install = tokio::task::spawn_blocking(move || Install::begin(m, &manifest_id, &st, fl))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| downloads::explain_os_error(format!("Could not make room for the game: {e}")))?;
    let install = Arc::new(install);
    let (written0, total) = install.progress();
    downloads::edit_row(app, id, |d| {
        d.extracted = written0;
        d.extract_total = Some(total);
        d.total = Some(install.to_download());
        d.received = 0;
    });
    downloads::emit_pub(app, true);

    // Chunks already on this PC first.
    if let Some(local) = local_from {
        let (i, stop) = (install.clone(), flag.clone());
        let (app2, id2) = (app.clone(), id.to_string());
        let names: std::collections::HashSet<String> = files.iter().map(|&f| manifest.files[f as usize].path.to_lowercase()).collect();
        let params = manifest.chunking;
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let halt = std::sync::atomic::AtomicBool::new(false);
            let watch = || {
                if stop.load(Ordering::SeqCst) != RUN {
                    halt.store(true, Ordering::SeqCst);
                }
            };
            let chunks = match local {
                Local::Manifest(old, dir) => kryoto_depot::local::LocalChunks::from_manifest(&old, &dir),
                Local::Scan(dir) => {
                    let keep = |rel: &str, _size: u64| names.contains(&rel.to_lowercase());
                    kryoto_depot::local::LocalChunks::scan(&dir, params, Some(&keep as &dyn Fn(&str, u64) -> bool), None).unwrap_or_default()
                }
            };
            let base = i.progress().0;
            i.fill_from(&chunks, Some(&halt), &|n| {
                watch();
                downloads::edit_row(&app2, &id2, |d| d.extracted = base + n);
                downloads::emit_pub(&app2, false);
            })
            .map(|_| ())
            .map_err(|e| e.to_string())?;
            i.checkpoint().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
        .or_else(|e| if flag.load(Ordering::SeqCst) != RUN { Err(downloads::STOPPED.to_string()) } else { Err(e) })?;
        downloads::edit_row(app, id, |d| d.total = Some(install.to_download()));
    }

    // The rest from KDN, with the row kept up to date.
    let hard_disk = crate::storage::is_hard_disk(&parent);
    let connections = connections_for(settings.connections, hard_disk);
    let limiter = Arc::new(Limiter::new(settings.speed_limit_mb));
    let counters = Arc::new(Counters::default());
    let reporter = {
        let (app, id, install, counters, flag) = (app.clone(), id.to_string(), install.clone(), counters.clone(), flag.clone());
        tokio::spawn(async move {
            let mut net = downloads::SpeedMeterPub::new();
            let mut disk = downloads::SpeedMeterPub::new();
            while flag.load(Ordering::SeqCst) == RUN {
                let got = counters.received.load(Ordering::SeqCst);
                let (written, _) = install.progress();
                let notice = counters.notice.lock().unwrap_or_else(|p| p.into_inner()).clone();
                let (s, w) = (net.add(got), disk.add(written));
                downloads::edit_row(&app, &id, |d| {
                    d.received = got;
                    d.speed = s;
                    d.disk_speed = w;
                    d.extracted = written;
                    d.notice = notice;
                });
                downloads::emit_pub(&app, false);
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        })
    };
    let _full_speed = downloads::full_speed();
    let fetched = fetch_missing(install.clone(), client, kdn.store.clone(), kdn.token.clone(), connections, limiter, flag.clone(), counters).await;
    reporter.abort();
    if flag.load(Ordering::SeqCst) != RUN {
        return Err(downloads::STOPPED.into());
    }
    fetched?;
    let i = install.clone();
    tokio::task::spawn_blocking(move || i.finish()).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;

    // Into place.
    downloads::edit_row(app, id, |d| {
        d.extracted = d.extract_total.unwrap_or(d.extracted);
        d.unpack_started_at = Some(downloads::now());
    });
    downloads::set_status_pub(app, id, Status::Extracting, None);
    if let Some(game) = existing.as_ref().filter(|g| crate::library::is_running(app, &g.id)) {
        // Downloaded while the old build played: the swap waits for it to close.
        downloads::edit_row(app, id, |d| d.notice = Some(format!("Ready. The update goes in when you close {}.", game.title)));
        downloads::emit_pub(app, true);
        while crate::library::is_running(app, &game.id) {
            if flag.load(Ordering::SeqCst) != RUN {
                return Err(downloads::STOPPED.into());
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
    let busy = existing.as_ref().map(|g| crate::busy::enter(&g.id, "being updated")).transpose()?;
    let update_backup = existing
        .as_ref()
        .filter(|_| !settings.update_backup_dir.trim().is_empty())
        .map(|_| (PathBuf::from(settings.update_backup_dir.trim()), crate::game_update::data_dir(app)));
    let (slug, from_version, to_version) = (item.slug.clone().unwrap_or_default(), existing.as_ref().and_then(|g| g.version.clone()), item.meta.version.clone());
    let (st, de, t2) = (staging.clone(), dest.clone(), title.clone());
    let removed2 = removed.clone();
    let journal = tokio::task::spawn_blocking(move || -> Result<Option<crate::game_update::Journal>, String> {
        let journal = match &update_backup {
            Some((root, data)) => {
                let mut j = crate::game_update::prepare(crate::game_update::Prepare {
                    slug: &slug,
                    title: &t2,
                    staging: &st,
                    dest: &de,
                    backup_root: root,
                    from_version,
                    to_version,
                })?;
                j.previous = crate::game_update::remember(data, &j);
                Some(j)
            }
            None => None,
        };
        if let Err(e) = downloads::move_tree(&st, &de) {
            return Err(match journal {
                Some(mut j) => match crate::game_update::restore(&mut j) {
                    Ok(()) => format!("The update could not be applied ({e}), so the previous build was put back."),
                    Err(r) => format!("The update could not be applied ({e}), and putting the previous build back failed: {r}"),
                },
                None => format!("Installing into {} failed: {e}", de.display()),
            });
        }
        let _ = std::fs::remove_dir_all(&st);
        // Files the new release no longer has: only release files, never the
        // player's own (Q24/Q25).
        for rel in &removed2 {
            let _ = std::fs::remove_file(kryoto_depot::local::join(&de, rel));
        }
        Ok(journal)
    })
    .await
    .map_err(|e| e.to_string())??;

    let (root, executable) = downloads::locate(&dest, &item.meta.executable);
    let mut entry = downloads::installed_entry(&item, &title, &root, executable);
    entry.kdn_manifest = Some(kdn.manifest_id.clone());
    entry.kdn_parts = parts.clone();
    let first_install = existing.is_none();
    let game = crate::library::upsert_installed(app, entry)?;
    if first_install {
        crate::shortcuts::after_install(app, &game);
    }
    crate::library::fill_icons(app);
    if let Some(mut j) = journal {
        j.state = crate::game_update::State::Applied;
        let _ = j.save();
        crate::game_update::drop_previous(&j);
    }
    crate::art::prefetch(app, [&game.cover, &game.hero, &game.logo, &game.header].into_iter().flatten().cloned().collect());
    downloads::edit_row(app, id, |d| {
        d.install_dir = Some(game.install_dir.clone());
        d.game_id = Some(game.id.clone());
        d.staging = None;
    });
    downloads::set_status_pub(app, id, Status::Installed, None);
    let staged: Vec<String> = files.iter().map(|&f| manifest.files[f as usize].path.clone()).collect();
    crate::community_offer::record_release(&game, &staged, &[]);
    crate::antivirus::after_install(app, &game.id, &title, &root, &[], item.added_at);
    if let Some(slug) = &game.slug {
        crate::antivirus::restored(slug);
    }
    let _ = app.emit("library-changed", ());
    drop(busy);
    if settings.notify_downloads {
        let title = crate::library::title_with_branch(&title, item.meta.steam_branch.as_deref());
        let body = if old.is_some() { "Updated: only what changed was downloaded." } else { "Installed and added to your library." };
        let _ = app.emit("notify", downloads::Notice::new(&format!("{title} is ready to play"), body, Some(game.id)).sound("ready"));
    }
    Ok(())
}

enum Local {
    Manifest(Manifest, PathBuf),
    Scan(PathBuf),
}

fn staging_size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

/* ── Verify integrity of game files ─────────────────────────── */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyProgress {
    pub game_id: String,
    /// `checking`, `repairing`, `done`, `failed`.
    pub stage: &'static str,
    pub done: u64,
    pub total: u64,
    /// Files found damaged or missing.
    pub damaged: usize,
    pub error: Option<String>,
}

/// Steam's "Verify integrity of game files" for a KDN game: every release file
/// hashed against the manifest, and only the broken chunks fetched again.
/// The player's own files are never looked at. Progress on `kdn-verify`.
#[tauri::command(async)]
pub async fn kdn_verify(app: AppHandle, game_id: String) -> Result<VerifyProgress, String> {
    let game = crate::library::load(&app)?.into_iter().find(|g| g.id == game_id).ok_or("That game is not in the library.")?;
    let manifest_id = game.kdn_manifest.clone().ok_or("This game was not installed with KDN.")?;
    if crate::library::is_running(&app, &game.id) {
        return Err(downloads::close_first(&game.title));
    }
    let manifest = Arc::new(kept_manifest(&app, &manifest_id).ok_or("The game's file list is missing; reinstall it.")?);
    let dir = PathBuf::from(&game.install_dir);
    let parts = game.kdn_parts.clone();
    let total = manifest.files.iter().filter(|f| Manifest::wanted(f, &parts)).map(|f| f.size).sum();
    let say = |stage, done, damaged, error: Option<String>| {
        let p = VerifyProgress { game_id: game_id.clone(), stage, done, total, damaged, error };
        let _ = app.emit("kdn-verify", p.clone());
        p
    };
    let _busy = crate::busy::enter(&game.id, "being verified")?;
    let (m, d, pp, app2, gid) = (manifest.clone(), dir.clone(), parts.clone(), app.clone(), game_id.clone());
    let report = tokio::task::spawn_blocking(move || {
        let last = Mutex::new(Instant::now());
        kryoto_depot::verify::check(&m, &d, &pp, None, &|n| {
            let mut l = last.lock().unwrap_or_else(|p| p.into_inner());
            if l.elapsed() > Duration::from_millis(250) {
                *l = Instant::now();
                let _ = app2.emit("kdn-verify", VerifyProgress { game_id: gid.clone(), stage: "checking", done: n, total, damaged: 0, error: None });
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    if report.damaged.is_empty() {
        return Ok(say("done", total, 0, None));
    }
    let damaged = report.damaged.len();
    crate::logging::warn("kdn", &format!("{}: {damaged} files to repair", game.title));
    say("repairing", 0, damaged, None);
    let slug = game.slug.clone().ok_or("This game is not linked to kryo.to.")?;
    let client = downloads::client_builder().build().map_err(|e| e.to_string())?;
    let kdn = release_for(&app, &client, &slug, game.pinned_version.as_deref()).await.filter(|k| k.manifest_id == manifest_id);
    let Some(kdn) = kdn else {
        return Ok(say("failed", 0, damaged, Some("This build is no longer on kryo.to; update the game to repair it.".into())));
    };
    let (m, d, bad) = (manifest.clone(), dir.clone(), report.to_repair());
    let install = tokio::task::spawn_blocking(move || Install::repair(m, &manifest_id, &d, &bad)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let install = Arc::new(install);
    let settings = crate::settings::load(&app);
    let stop = Arc::new(AtomicU8::new(RUN));
    let result = fetch_missing(
        install.clone(),
        client,
        kdn.store,
        kdn.token,
        connections_for(settings.connections, crate::storage::is_hard_disk(&dir)),
        Arc::new(Limiter::new(settings.speed_limit_mb)),
        stop,
        Arc::new(Counters::default()),
    )
    .await;
    if let Err(e) = result {
        return Ok(say("failed", 0, damaged, Some(e)));
    }
    let i = install.clone();
    tokio::task::spawn_blocking(move || i.finish()).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    Ok(say("done", total, damaged, None))
}

/// Queue a game's KDN release by its slug (debug builds, for the stand-in;
/// the Store's Download button reaches the same path through its link).
#[tauri::command(async)]
pub fn kdn_install(app: AppHandle, slug: String, title: Option<String>) -> Result<(), String> {
    downloads::enqueue_url(&app, format!("kdn:{slug}"), Some(slug), title)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kryoto_depot::build::{build, Options};
    use kryoto_depot::manifest::{Signer, DEV_SEED};
    use kryoto_depot::store::{FolderStore, Index};

    #[test]
    fn a_depot_release_is_picked_by_its_format() {
        let listing = serde_json::json!({ "releases": [
            { "version": "1.0", "primary": false, "format": "archive" },
            { "version": "1.1", "primary": true, "format": "depot",
              "kdn": { "manifest": "http://x/m", "manifestId": "a".repeat(64), "store": "http://x/kdn/" } }
        ]});
        assert_eq!(release_in(&listing, None).unwrap().store, "http://x/kdn/");
        assert!(release_in(&listing, Some("1.0")).is_none(), "an archive release keeps the archive engine");
        assert!(release_in(&serde_json::json!({ "releases": [] }), None).is_none());
    }

    #[test]
    fn fewer_connections_on_a_hard_disk() {
        assert_eq!(connections_for(4, false), 4);
        assert_eq!(connections_for(16, true), 4);
        assert_eq!(connections_for(1, false), 8);
    }

    /// A store served over HTTP by axum, with hooks that cut or damage answers.
    async fn serve(root: PathBuf, cut: Arc<AtomicU64>, corrupt: Arc<AtomicU64>, requests: Arc<AtomicU64>) -> String {
        use axum::extract::{Path as UrlPath, State};
        use axum::http::{HeaderMap, StatusCode};
        use axum::response::IntoResponse;
        #[derive(Clone)]
        struct S(PathBuf, Arc<AtomicU64>, Arc<AtomicU64>, Arc<AtomicU64>);
        async fn get(State(s): State<S>, UrlPath(key): UrlPath<String>, headers: HeaderMap) -> axum::response::Response {
            let path = key.split('/').fold(s.0.clone(), |p, k| p.join(k));
            let Ok(bytes) = std::fs::read(&path) else { return StatusCode::NOT_FOUND.into_response() };
            s.3.fetch_add(1, Ordering::SeqCst);
            let range = headers.get("range").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("bytes=")).and_then(|v| v.split_once('-'));
            let (a, b) = range.map(|(a, b)| (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap().min(bytes.len() - 1))).unwrap_or((0, bytes.len() - 1));
            let mut body = bytes[a..=b].to_vec();
            if s.2.load(Ordering::SeqCst) > 0 {
                s.2.fetch_sub(1, Ordering::SeqCst);
                let mid = body.len() / 2;
                body[mid] ^= 0xff;
            }
            if s.1.load(Ordering::SeqCst) > 0 {
                s.1.fetch_sub(1, Ordering::SeqCst);
                // Says it sends it all, sends half: the connection closes early.
                let len = body.len();
                body.truncate(len / 2);
                return (StatusCode::PARTIAL_CONTENT, [("content-range", format!("bytes {a}-{b}/{}", bytes.len()))], body).into_response();
            }
            (StatusCode::PARTIAL_CONTENT, [("content-range", format!("bytes {a}-{b}/{}", bytes.len()))], body).into_response()
        }
        let app = axum::Router::new().route("/kdn/{*key}", axum::routing::get(get)).with_state(S(root, cut, corrupt, requests));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}/kdn/")
    }

    fn noise(len: usize, seed: u64) -> Vec<u8> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    }

    fn hashes(root: &Path) -> std::collections::BTreeMap<String, String> {
        walkdir::WalkDir::new(root)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
            .map(|e| {
                let rel = e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                (rel, hex::encode(kryoto_depot::id::sha256(&std::fs::read(e.path()).unwrap())))
            })
            .filter(|(rel, _)| rel != kryoto_depot::install::PROGRESS_FILE)
            .collect()
    }

    /// The stand-in store to a finished install over HTTP, with a cut
    /// connection and a damaged answer on the way, a pause and a resume, every
    /// file hashed at the end.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn installs_over_http_through_cuts_damage_and_a_pause() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        for (i, size) in [(0, 6 << 20), (1, 300 << 10), (2, 0), (3, 2 << 20)].into_iter().enumerate() {
            let p = src.join(format!("dir{}/file{}.bin", i % 2, size.0));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, noise(size.1, i as u64 + 1)).unwrap();
        }
        for i in 0..200 {
            let p = src.join(format!("scripts/s{i}.txt"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, format!("script {i} ").repeat(i + 1)).unwrap();
        }
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (manifest, _) = build(&src, &Options { pack_target: Some(2 << 20), threads: 2, ..Options::default() }, &Index::default(), &store).unwrap();
        let key = Signer::from_seed(&DEV_SEED).unwrap();
        let (manifest, mid) = Manifest::open(&manifest.sign(&key).unwrap(), &trusted_keys()).unwrap();
        let manifest = Arc::new(manifest);
        let (cut, corrupt, requests) = (Arc::new(AtomicU64::new(2)), Arc::new(AtomicU64::new(1)), Arc::new(AtomicU64::new(0)));
        let base = serve(store.root().to_path_buf(), cut.clone(), corrupt.clone(), requests.clone()).await;
        let dest = tmp.path().join(".Game.installing");
        let files: Vec<u32> = (0..manifest.files.len() as u32).collect();
        let client = reqwest::Client::new();

        // Paused part way: the limiter keeps it slow enough to stop in the middle.
        let install = Arc::new(Install::begin(manifest.clone(), &mid, &dest, files.clone()).unwrap());
        let stop = Arc::new(AtomicU8::new(RUN));
        let s2 = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            s2.store(downloads::PAUSE, Ordering::SeqCst);
        });
        let first = fetch_missing(install.clone(), client.clone(), base.clone(), None, 4, Arc::new(Limiter::new(2)), stop, Arc::new(Counters::default())).await;
        assert!(first.is_ok() || first.as_deref() == Err(downloads::STOPPED), "{first:?}");
        let left = install.remaining().len();
        assert!(left > 0, "paused before the end");
        drop(install);

        // Resumed: the progress file says what is done.
        let install = Arc::new(Install::begin(manifest.clone(), &mid, &dest, files).unwrap());
        assert_eq!(install.remaining().len(), left);
        let counters = Arc::new(Counters::default());
        fetch_missing(install.clone(), client, base, None, 4, Arc::new(Limiter::new(0)), Arc::new(AtomicU8::new(RUN)), counters.clone()).await.unwrap();
        install.finish().unwrap();
        assert_eq!(hashes(&dest), hashes(&src));
        assert_eq!(cut.load(Ordering::SeqCst), 0, "the cut connections happened");
        assert_eq!(corrupt.load(Ordering::SeqCst), 0, "the damaged answer happened");
        assert!(counters.received.load(Ordering::SeqCst) < manifest.download_size(), "the resume fetched only what was missing");
    }
}
