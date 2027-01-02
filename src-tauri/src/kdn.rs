//! KDN installs: a release kryo.to publishes as chunks (`format: "depot"`)
//! is installed while it downloads, Steam's way (crates/kryoto-depot).
//!
//! The archive engine in downloads.rs stays for releases that are archives
//! (mirrors, old releases until they are moved); which engine runs is picked
//! per release by the format kryo.to lists for it (`release_of_row`).
//!
//! What happens, in the queue's turn like any download:
//! 1. The signed manifest is fetched and checked against the keys this app
//!    trusts (`trusted_keys`), and kept in `<app data>/kdn/` for updates and
//!    "Verify integrity of game files".
//! 2. Fresh install: every file is created at full size in the hidden
//!    `.<Title>.installing` folder beside where the game goes. Update: only
//!    the files that changed, with every chunk the installed build already has
//!    copied from it, so the game stays playable until the swap. A game
//!    installed from an archive before is read once and taken over the same way.
//! 3. The missing chunks come on several connections, each checked and
//!    written in place as it arrives (`fetch_missing`), at the speed and in
//!    the hours download_rules.rs allows; Pause, a crash or a restart lose
//!    only what the disk did not confirm.
//! 4. The staged files are moved into the game's folder once the game is not
//!    running (the update backup journal and Undo work as for archives), files
//!    the release no longer has are removed, and the game is listed.

use crate::download_rules::Hold;
use crate::downloads::{self, Limiter, Status, RUN};
use crate::library::LibraryGame;
use futures_util::StreamExt;
use kryoto_depot::install::{Fetch, Install};
use kryoto_depot::local::LocalChunks;
use kryoto_depot::{GameKey, Manifest};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Where a KDN release is, as kryo.to's listing gives it for one build:
/// `releases[].kdn` (the stand-in, `scripts/kdn-standin.mjs`, answers the
/// same). The listing also names the manifest's id among the build's
/// `hashes`, as it does an archive's: an install keeps it as its `build_sha`,
/// so "is this the build kryo.to has now" is asked one way for both formats.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KdnRelease {
    /// kryo.to's id for the release, which a damaged-piece report names.
    pub release: String,
    /// The signed manifest's address. On Mocha a link that ends, so not kept.
    #[serde(skip_serializing)]
    pub manifest: String,
    /// Its id (SHA-256 of its payload), checked once it is fetched.
    pub manifest_id: String,
    /// The game's key, which opens the manifest. Never in the row the page is
    /// sent or `downloads.json`: the kept manifest has its own copy
    /// (`kdn/<id>.key`), and a fresh one comes with every access.
    #[serde(skip_serializing)]
    pub game_key: String,
    /// Base address chunks and packs are fetched from by key: only a store read
    /// by prefix has one (the local stand-in). Empty: each object has a link of
    /// its own, asked for at `objects`.
    #[serde(deserialize_with = "or_default")]
    pub store: String,
    /// The path on kryo.to that signs links to the release's objects.
    #[serde(deserialize_with = "or_default")]
    pub objects: String,
    /// The most objects one ask may name.
    #[serde(deserialize_with = "or_default")]
    pub batch: usize,
    /// A short-lived token for the store, bound to this network like today's
    /// links. Kept in memory only, as the game's key.
    #[serde(skip_serializing)]
    pub token: Option<String>,
    /// Stands for the proof of work `/kdn` asked, sent with every ask for
    /// links; without it a new account proves work for each. In memory only.
    #[serde(skip_serializing)]
    pub grant: Option<String>,
    /// The most connections kryo.to allows this account (Faster KDN, a
    /// supporter perk, allows more); none: the app's own choice.
    pub connections: Option<u32>,
}

/// `null` as nothing, where kryo.to says it has none.
fn or_default<'de, D: serde::Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Option::<T>::deserialize(d).map(Option::unwrap_or_default)
}

/// Requests are joined up to this much.
const MAX_SPAN: u64 = 16 << 20;
/// Bytes between two needed chunks of a pack that are fetched and thrown away
/// rather than starting a second request.
const MAX_GAP: u64 = 512 << 10;
/// How often what was written is made durable and recorded, at the least; a
/// disk that takes long over it is asked less often (KB-0117: flushing every
/// few seconds into a hard disk stopped the download each time).
const CHECKPOINT_EVERY: Duration = Duration::from_secs(20);
/// Rounds of fetching a chunk that arrives damaged before giving up on it.
const DAMAGED_ROUNDS: u32 = 3;
/// Fresh tokens asked for in a row without a byte arriving in between.
const MAX_REFRESHES: u32 = 3;

/// kryo.to's manifest keys (Ed25519 public keys, not secret). kryo.to signs
/// with the seed in its `KDN_SIGNING_SEED` (lib/kdn/keys.ts); debug builds also
/// take the development key the stand-in signs with. A new key is added here
/// and released before kryo.to signs with it.
const KRYO_KEYS: &[[u8; 32]] = &[key_of("e020a8964d208208b9d37fd5620ae992e2a6b0807c94dcf6ab14c2ac8bfe1290")];

/// 64 hex digits as a key; anything else does not compile.
const fn key_of(hex: &str) -> [u8; 32] {
    const fn digit(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("not a hex digit"),
        }
    }
    let hex = hex.as_bytes();
    assert!(hex.len() == 64, "a key is 64 hex digits");
    let mut key = [0; 32];
    let mut i = 0;
    while i < 32 {
        key[i] = digit(hex[i * 2]) << 4 | digit(hex[i * 2 + 1]);
        i += 1;
    }
    key
}

pub fn trusted_keys() -> Vec<[u8; 32]> {
    #[allow(unused_mut)]
    let mut keys = KRYO_KEYS.to_vec();
    #[cfg(any(debug_assertions, test))]
    if let Ok(signer) = kryoto_depot::manifest::Signer::from_seed(&kryoto_depot::manifest::DEV_SEED) {
        keys.push(signer.public_key());
    }
    // A second local kryo.to with a key of its own (scripts/kdn-full-tests.mjs).
    #[cfg(test)]
    if let Some(key) = std::env::var("KDN_FULL_TRUST").ok().filter(|k| is_hash(k)) {
        keys.push(key_of(&key));
    }
    keys
}

/// A KDN build as kryo.to's public listing names it (`format: "depot"`): its
/// release and its manifest's id. The listing is public and cached, so the
/// rest (the game's key, the store, a token) is asked for with `access`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub release: String,
    pub manifest_id: String,
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The KDN build in a game's listing, if it is one: the release asked for
/// (`release`, a version), else the current one.
pub fn listed_in(listing: &serde_json::Value, release: Option<&str>) -> Option<Listed> {
    depot_of(downloads::listed_build(listing, release)?)
}

fn depot_of(picked: &serde_json::Value) -> Option<Listed> {
    if picked["format"].as_str() != Some("depot") || picked["archived"].as_bool() == Some(true) {
        return None;
    }
    let manifest_id = picked["kdn"]["manifestId"].as_str().filter(|id| is_hash(id))?.to_string();
    let release = match &picked["id"] {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => return None,
    };
    Some(Listed { release, manifest_id })
}

/// An add-on's KDN build in a game's listing (`addons`, each with the same
/// `format` and `kdn` as a release), the first one `wanted` says yes to.
pub fn listed_addon(listing: &serde_json::Value, wanted: impl Fn(&Listed) -> bool) -> Option<Listed> {
    listing["addons"].as_array()?.iter().filter_map(depot_of).find(|l| wanted(l))
}

/// kryo.to's answer to `POST /api/games/<slug>/kdn`, checked: it is the build
/// the listing named, and every part of it is usable.
pub fn granted(listed: &Listed, body: &serde_json::Value) -> Option<KdnRelease> {
    let mut kdn: KdnRelease = serde_json::from_value(body.clone()).ok()?;
    kdn.release = listed.release.clone();
    (kdn.manifest_id == listed.manifest_id && !kdn.manifest.is_empty() && (!kdn.store.is_empty() || kdn.objects.starts_with("/api/")) && GameKey::from_hex(&kdn.game_key).is_some()).then_some(kdn)
}

/// What becomes of a KDN build for this app now.
pub enum Access {
    Granted(KdnRelease),
    /// KDN is not for this account, release or server now: the archive engine
    /// and the mirrors, by the player's choice when kryo.to has something to say.
    Refused(Option<downloads::Locked>),
}

/// The manifest's key, the store and a fresh token for a listed build.
pub async fn access<R: Runtime>(app: &AppHandle<R>, slug: &str, listed: &Listed) -> Result<Access, String> {
    match crate::phone::kdn_access(app, &downloads::listing_base(app), slug, &listed.release).await? {
        crate::phone::KdnAccess::Granted(body) => granted(listed, &body).map(Access::Granted).ok_or_else(|| "kryo.to sent a KDN release that does not match its listing.".to_string()),
        crate::phone::KdnAccess::Refused(why, locked) => {
            crate::logging::info("kdn", &format!("{slug}: KDN refused ({why}), the archive instead"));
            Ok(Access::Refused(locked))
        }
    }
}

/// How a row's release comes to this PC.
pub enum Way {
    Kdn(KdnRelease),
    /// It is on KDN, but not for this account now (`Access::Refused`).
    Refused(Option<downloads::Locked>),
    /// It is on KDN, and kryo.to or the storage behind it is in trouble for
    /// now: what it said. Worth asking again.
    Busy(String),
    /// Not a KDN release, as far as this app can tell.
    Archive,
}

/// `way_of_row`, when only KDN will do.
pub async fn release_of_row<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, row: &downloads::Download) -> Option<KdnRelease> {
    match way_of_row(app, client, row).await {
        Way::Kdn(kdn) => Some(kdn),
        Way::Refused(_) | Way::Busy(_) | Way::Archive => None,
    }
}

/// Wait before kryo.to is asked again for a release that is only on KDN
/// (`Way::Busy`), telling the player. Err: asked often enough, or stopped.
pub async fn wait_while_busy<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &AtomicU8, failures: u32, trouble: &str) -> Result<(), String> {
    let trouble = trouble.trim_end_matches('.');
    if failures >= downloads::MAX_FAILURES {
        return Err(format!("Kryoto's storage could not be reached ({trouble}). What arrived is kept: press Retry to carry on."));
    }
    let wait = downloads::backoff(failures);
    downloads::edit_row(app, id, |d| d.notice = Some(format!("Connection trouble ({trouble}). Trying again in {wait} s.")));
    downloads::emit_pub(app, true);
    for _ in 0..wait * 4 {
        if flag.load(Ordering::SeqCst) != RUN {
            return Err(downloads::STOPPED.into());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    downloads::edit_row(app, id, |d| d.notice = None);
    Ok(())
}

/// The KDN release a row downloads: as kryo.to lists it and hands it out now
/// (its token is short-lived), else, when kryo.to cannot be asked, what it
/// was told before.
pub async fn way_of_row<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, row: &downloads::Download) -> Way {
    match way_now(app, client, row).await {
        Way::Kdn(kdn) => Way::Kdn(kdn),
        // Cut off halfway into the game: it is finished with what is here,
        // whatever kryo.to hands out now.
        other => match row.kdn.clone().filter(|k| half_in(app, row, k)) {
            Some(kdn) => Way::Kdn(kdn),
            None => other,
        },
    }
}

/// Whether the row's own build is the one half in its game, with the rest of it
/// in the staging folder still.
fn half_in<R: Runtime>(app: &AppHandle<R>, row: &downloads::Download, kdn: &KdnRelease) -> bool {
    let (Some(staging), true) = (row.staging.as_deref(), row.addon_release.is_none() && row.slug.is_some()) else { return false };
    let marked = |g: &LibraryGame| g.slug == row.slug && g.going_in.as_deref().and_then(|n| n.split(' ').next()) == Some(kdn.manifest_id.as_str());
    crate::library::load(app).is_ok_and(|games| games.iter().any(marked))
        && kept_manifest(app, &kdn.manifest_id).is_some_and(|m| Install::begun(&m, &kdn.manifest_id, Path::new(staging)).is_some())
}

async fn way_now<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, row: &downloads::Download) -> Way {
    let before = |kdn: Option<KdnRelease>| kdn.map_or(Way::Archive, Way::Kdn);
    // No key to trust, nothing to install: kryo.to is not even asked.
    let Some(slug) = row.slug.as_deref().filter(|_| !trusted_keys().is_empty()) else { return Way::Archive };
    let listing = match downloads::game_listing(app, client, slug).await {
        Some(l) => l,
        // kryo.to does not answer: a fresh install can still come from the
        // nodes, with the listing from the catalog's copy.
        None => match crate::nodes::mirror::listing(app, slug).await.filter(|_| row.kdn.is_none()) {
            Some(l) => l,
            None => return before(row.kdn.clone()),
        },
    };
    let listed = match &row.addon_release {
        Some(id) => listed_addon(&listing, |l| l.release == *id),
        None => listed_in(&listing, row.release.as_deref()),
    };
    let Some(listed) = listed else { return Way::Archive };
    match access(app, slug, &listed).await {
        Ok(Access::Granted(kdn)) => {
            // Kept for a day kryo.to is down (nodes/vault.rs).
            let (s, k) = (slug.to_string(), kdn.game_key.clone());
            tauri::async_runtime::spawn_blocking(move || crate::nodes::vault::keep_game_key(&s, &k));
            Way::Kdn(kdn)
        }
        Ok(Access::Refused(locked)) => Way::Refused(locked),
        // Passing trouble: a KDN install already under way carries on with
        // what it had (its token is asked for again when it runs out).
        Err(e) => {
            crate::logging::warn("kdn", &format!("{slug}: {e}"));
            match row.kdn.clone().filter(|k| k.manifest_id == listed.manifest_id) {
                Some(kdn) => Way::Kdn(kdn),
                None => match from_nodes_alone(app, slug, &listed).await {
                    Some(kdn) => Way::Kdn(kdn),
                    None => Way::Busy(e),
                },
            }
        }
    }
}

/// A release kryo.to cannot hand out now (it does not answer), from the nodes
/// alone: the game's key kept on this PC or in the key bundle (nodes/pass.rs),
/// the manifest and every object from the nodes that hold them.
async fn from_nodes_alone<R: Runtime>(app: &AppHandle<R>, slug: &str, listed: &Listed) -> Option<KdnRelease> {
    // Nodes to fetch from, or at least dl.kryo.to to sign Mocha links.
    if crate::nodes::source::NodeSource::for_download(app).is_none() && crate::nodes::signers(app).is_empty() {
        return None;
    }
    let key = crate::nodes::pass::game_key(app, slug).await?;
    crate::logging::info("kdn", &format!("{slug}: kryo.to does not answer; from Kryoto Nodes, then Mocha through the directory's signers"));
    Some(KdnRelease { release: listed.release.clone(), manifest_id: listed.manifest_id.clone(), game_key: key.hex(), ..KdnRelease::default() })
}

/// Start `release` (its id or version on kryo.to; none: the current one) when
/// it is on KDN: a build of the game, or one of its add-ons for the installed
/// game. No link is needed for it, and none is on kryo.to once its archive is
/// only on mirrors. Its title; None: not a KDN release.
pub async fn start<R: Runtime>(app: &AppHandle<R>, slug: &str, release: Option<&str>) -> Result<Option<String>, String> {
    start_listed(app, slug, release, false).await
}

/// `start` for a press on kryo.to's own page (its Download and its Update, one
/// address): an installed game is updated where it is, and one that already has
/// this very build is left alone. The page may not know yet that it is current.
pub async fn start_from_page<R: Runtime>(app: &AppHandle<R>, slug: &str, release: Option<&str>) -> Result<Option<String>, String> {
    start_listed(app, slug, release, true).await
}

/// Whether the game is on this PC as exactly this build, its folder included.
fn has_build(game: &LibraryGame, listed: &Listed) -> bool {
    game.kdn_manifest.as_deref() == Some(listed.manifest_id.as_str()) && game.going_in.is_none() && Path::new(&game.install_dir).is_dir()
}

async fn start_listed<R: Runtime>(app: &AppHandle<R>, slug: &str, release: Option<&str>, page: bool) -> Result<Option<String>, String> {
    if trusted_keys().is_empty() || slug.is_empty() || !slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return Ok(None);
    }
    let client = downloads::client_builder().build().map_err(|e| e.to_string())?;
    let Some(listing) = downloads::game_listing(app, &client, slug).await else { return Ok(None) };
    let title = listing["title"].as_str().unwrap_or(slug).to_string();
    match startable(&listing, release) {
        Some(Start::Game(version)) => {
            let listed = listed_in(&listing, version.as_deref()).filter(|_| page);
            if listed.is_some_and(|l| crate::library::load(app).is_ok_and(|games| games.iter().any(|g| g.slug.as_deref() == Some(slug) && has_build(g, &l)))) {
                let _ = app.emit("notify", downloads::Notice::new("Already up to date", &format!("{title} has this build. To check its files, use Verify files in its Properties."), None));
                return Ok(Some(title));
            }
            downloads::enqueue_release(app, slug, Some(title.clone()), version, false)?;
            Ok(Some(title))
        }
        Some(Start::Addon(id)) => {
            let game = crate::library::load(app)?.iter().find(|g| g.slug.as_deref() == Some(slug)).cloned().ok_or_else(|| format!("Install {title} first, then add this to it."))?;
            crate::addons::enqueue(app, &game, &listing, &[id])?;
            Ok(Some(title))
        }
        None => Ok(None),
    }
}

#[derive(Debug, PartialEq)]
enum Start {
    /// A build of the game: its version, none for the current one.
    Game(Option<String>),
    /// An add-on, by its release's id.
    Addon(String),
}

/// What `release` is in a game's listing, when it installs from KDN.
fn startable(listing: &serde_json::Value, release: Option<&str>) -> Option<Start> {
    let Some(want) = release else { return listed_in(listing, None).map(|_| Start::Game(None)) };
    let id_of = |r: &serde_json::Value| r["id"].as_str().map(str::to_string).or_else(|| r["id"].as_u64().map(|n| n.to_string()));
    if let Some(r) = listing["releases"].as_array().into_iter().flatten().find(|r| id_of(r).as_deref() == Some(want) || r["version"].as_str() == Some(want)) {
        depot_of(r)?;
        return Some(Start::Game(r["version"].as_str().filter(|_| r["primary"].as_bool() != Some(true)).map(str::to_string)));
    }
    listed_addon(listing, |l| l.release == want).map(|l| Start::Addon(l.release))
}

/// A KDN install is a download on kryo.to's game page and in "most
/// downloaded" (no resolver sees it, so this is its one count). Best effort,
/// never waited on.
fn count_download(client: &reqwest::Client, settings: &crate::settings::Settings, slug: Option<String>) {
    let Some(slug) = slug.filter(|s| s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')) else { return };
    let url = format!("{}/api/games/{slug}/download-hit?o=kdn", crate::settings::catalog_endpoint(settings));
    let client = client.clone();
    tauri::async_runtime::spawn(async move {
        let _ = client.post(url).timeout(std::time::Duration::from_secs(15)).send().await;
    });
}

fn manifests_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("kdn"))
}

/// A manifest this PC kept, checked again (it is the app's own file, but a
/// damaged one must not steer an update or a repair).
pub fn kept_manifest<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<Manifest> {
    let dir = manifests_dir(app)?;
    let key = GameKey::from_hex(std::fs::read_to_string(dir.join(format!("{id}.key"))).ok()?.trim())?;
    let bytes = std::fs::read(dir.join(format!("{id}.kdnm"))).ok()?;
    let (m, got) = Manifest::open(&bytes, &trusted_keys(), &key).ok()?;
    (got == id).then_some(m)
}

/// The game's key a kept manifest was opened with (64 hex), for the nodes'
/// vault (nodes/vault.rs): the game installs again with kryo.to down.
pub fn kept_key<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<String> {
    let text = std::fs::read_to_string(manifests_dir(app)?.join(format!("{id}.key"))).ok()?;
    GameKey::from_hex(text.trim()).map(|k| k.hex())
}

/// Kept manifests no installed game, no update that can be undone and no
/// download needs any more.
fn prune_manifests<R: Runtime>(app: &AppHandle<R>) {
    let (Some(dir), Ok(games)) = (manifests_dir(app), crate::library::load(app)) else { return };
    let data = crate::game_update::data_dir(app);
    let mut wanted: std::collections::HashSet<String> = games.iter().filter_map(|g| g.kdn_manifest.clone()).collect();
    wanted.extend(games.iter().filter_map(|g| crate::game_update::latest(&data, g.slug.as_deref()?)?.from_manifest));
    wanted.extend(games.iter().flat_map(|g| &g.addons).filter_map(|a| a.kdn_manifest.clone()));
    wanted.extend(app.state::<downloads::Downloads>().manifests_in_use());
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.file_stem().is_some_and(|s| !wanted.contains(s.to_string_lossy().as_ref())) {
            let _ = std::fs::remove_file(path);
        }
    }
}

async fn fetch_manifest<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, kdn: &KdnRelease) -> Result<Manifest, String> {
    {
        let (app, id) = (app.clone(), kdn.manifest_id.clone());
        if let Some(m) = blocking(move || kept_manifest(&app, &id)).await? {
            return Ok(m);
        }
    }
    // What a row remembers has no address: that one ends, so kryo.to is asked
    // each time, and the nodes when it has none or it fails.
    let mut failures = 0;
    let mut trouble = "no answer".to_string();
    let from_store = if kdn.manifest.is_empty() {
        None
    } else {
        loop {
            match manifest_bytes(client, kdn).await {
                Ok(b) => break Some(b),
                Err(Trouble::Network(e)) if failures < 4 => {
                    failures += 1;
                    crate::logging::warn("kdn", &format!("the file list did not arrive ({e}); trying again"));
                    tokio::time::sleep(Duration::from_secs(downloads::backoff(failures))).await;
                }
                Err(e) => {
                    trouble = e.to_string();
                    break None;
                }
            }
        }
    };
    let bytes = match from_store {
        Some(b) => b,
        None => match manifest_from_nodes(app, kdn).await {
            Some(b) => b,
            None => match manifest_from_signer(app, client, kdn).await {
                Some(b) => b,
                None => return Err(format!("Could not fetch the release's file list: {trouble}.")),
            },
        },
    };
    let (app, kdn) = (app.clone(), kdn.clone());
    blocking(move || {
        let key = GameKey::from_hex(&kdn.game_key).ok_or("kryo.to sent no key for this game.")?;
        let (manifest, id) = Manifest::open(&bytes, &trusted_keys(), &key).map_err(|e| format!("The release's file list was refused: {e}."))?;
        if id != kdn.manifest_id {
            return Err("The release's file list is not the one kryo.to named.".into());
        }
        // Without it kept, an update could not tell what changed and nothing could be verified.
        let dir = manifests_dir(&app).ok_or("Kryoto's own folder cannot be found.")?;
        std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(dir.join(format!("{id}.key")), key.hex()))
            .and_then(|()| std::fs::write(dir.join(format!("{id}.kdnm")), &bytes))
            .map_err(|e| downloads::explain_os_error(format!("Could not keep the release's file list: {e}")))?;
        Ok(manifest)
    })
    .await?
}

/// The signed manifest from the nodes that hold `manifests/<id>.kdnm`, best
/// first; taken only once it opens with kryo.to's keys and is the one named.
async fn manifest_from_nodes<R: Runtime>(app: &AppHandle<R>, kdn: &KdnRelease) -> Option<Vec<u8>> {
    let nodes = crate::nodes::source::NodeSource::for_download(app)?;
    let key = format!("manifests/{}.kdnm", kdn.manifest_id);
    let game_key = GameKey::from_hex(&kdn.game_key)?;
    while let Some(hit) = nodes.pick(&key).await {
        let mut req = hit.client.get(&hit.url);
        if let Some(pass) = &hit.pass {
            req = req.header(reqwest::header::AUTHORIZATION, pass);
        }
        let node = hit.node.clone();
        let got = manifest_body(req).await;
        drop(hit);
        match got {
            Ok(bytes) => {
                let (b, id, k) = (bytes.clone(), kdn.manifest_id.clone(), game_key.clone());
                if blocking(move || Manifest::open(&b, &trusted_keys(), &k).is_ok_and(|(_, got)| got == id)).await.unwrap_or(false) {
                    nodes.served(&node, &key, bytes.len() as u64);
                    nodes.finish(app);
                    return Some(bytes);
                }
                nodes.damaged(&node, &key);
                nodes.pass_over(&node, &key, None);
            }
            Err(Trouble::Missing) => nodes.pass_over(&node, &key, None),
            Err(e) => nodes.pass_over(&node, &key, Some(&e.to_string())),
        }
    }
    nodes.finish(app);
    None
}

/// The signed manifest from Mocha through the directory's signers
/// (CONTRACT.md 23, 24), for a release kryo.to could not hand out (no address
/// of its own) and no node sent.
async fn manifest_from_signer<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, kdn: &KdnRelease) -> Option<Vec<u8>> {
    if !kdn.manifest.is_empty() || !kdn.objects.is_empty() {
        return None;
    }
    let key = format!("manifests/{}.kdnm", kdn.manifest_id);
    let url = match crate::nodes::sign_links(app, std::slice::from_ref(&key)).await {
        Ok(mut links) => links.remove(&key)?,
        Err(e) => {
            crate::logging::warn("kdn", &format!("the file list from Mocha: {e:?}"));
            return None;
        }
    };
    let bytes = manifest_body(client.get(url)).await.ok()?;
    let (b, id, k) = (bytes.clone(), kdn.manifest_id.clone(), GameKey::from_hex(&kdn.game_key)?);
    blocking(move || Manifest::open(&b, &trusted_keys(), &k).is_ok_and(|(_, got)| got == id)).await.unwrap_or(false).then_some(bytes)
}

/// The manifest's bytes, never more than a manifest can be.
async fn manifest_bytes(client: &reqwest::Client, kdn: &KdnRelease) -> Result<Vec<u8>, Trouble> {
    let mut req = client.get(&kdn.manifest);
    if let Some(t) = &kdn.token {
        req = req.bearer_auth(t);
    }
    manifest_body(req).await
}

async fn manifest_body(req: reqwest::RequestBuilder) -> Result<Vec<u8>, Trouble> {
    let mut res = answered(req).await?;
    if res.status().as_u16() != 200 {
        return Err(Trouble::of_status(res.status().as_u16()));
    }
    let mut out = Vec::new();
    loop {
        match tokio::time::timeout(downloads::STALL_TIMEOUT, res.chunk()).await {
            Err(_) => return Err(Trouble::Network("no data".into())),
            Ok(Err(e)) => return Err(Trouble::Network(why(&e))),
            Ok(Ok(None)) => return Ok(out),
            Ok(Ok(Some(piece))) => out.extend_from_slice(&piece),
        }
        if out.len() > kryoto_depot::manifest::MAX_ENVELOPE {
            return Err(Trouble::Refused("it is too big to be one".into()));
        }
    }
}

/// Work on files, off the async threads.
async fn blocking<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(job).await.map_err(|e| e.to_string())
}

/* ── the network side, without the app (tested below) ───────── */

/// Why fetching stopped: what to do about it differs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// Pause or Cancel.
    Stopped,
    /// Dropped, slow or busy: tried again by itself.
    Network(String),
    /// The store does not take the token (any more): a fresh one is asked for.
    Expired,
    /// The object is not there (404 or 410).
    Missing,
    /// Trying again would change nothing.
    Refused(String),
    /// This PC's side: a full or failing disk, a file held by something.
    Disk(String),
}

impl Trouble {
    fn of_status(code: u16) -> Self {
        match code {
            401 | 403 => Trouble::Expired,
            404 | 410 => Trouble::Missing,
            _ => Trouble::Network(format!("HTTP {code}")),
        }
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Trouble::Stopped => downloads::STOPPED,
            Trouble::Missing => "a piece of this release is missing from Kryoto's storage",
            Trouble::Expired => "Kryoto's storage did not accept this download's pass",
            Trouble::Network(e) | Trouble::Refused(e) | Trouble::Disk(e) => e,
        })
    }
}

/// A request's error without its address, which says nothing and fills the row.
fn why(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return "no answer".into();
    }
    let mut source: &dyn std::error::Error = e;
    while let Some(next) = source.source() {
        source = next;
    }
    source.to_string()
}

async fn answered(req: reqwest::RequestBuilder) -> Result<reqwest::Response, Trouble> {
    match tokio::time::timeout(downloads::STALL_TIMEOUT, req.send()).await {
        Err(_) => Err(Trouble::Network("no answer".into())),
        Ok(Err(e)) => Err(Trouble::Network(why(&e))),
        Ok(Ok(res)) => Ok(res),
    }
}

/// What `fetch_missing` reports as it goes.
#[derive(Default)]
pub struct Counters {
    /// Sealed bytes of the chunks that are in.
    pub received: AtomicU64,
    /// Every byte that came over the line, for the speed.
    pub line: AtomicU64,
    /// Requests sent to the store, those that failed too.
    pub requests: AtomicU64,
    /// What it is waiting on right now, for the row ("Connection lost...").
    pub notice: Mutex<Option<String>>,
    /// Stored pieces that kept arriving damaged, or are not there: told to
    /// kryo.to when the install gives up (`report`).
    pub problems: Mutex<Vec<Problem>>,
    /// Sealed bytes that came from Kryoto Nodes and were checked.
    pub from_nodes: AtomicU64,
}

/// One stored piece Kryoto's storage could not deliver, as kryo.to's
/// `POST /api/games/<slug>/kdn/report` takes it. The chunk's id is left out:
/// its key is made from it, so it stays out of requests and logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// The object's key in the store: `packs/<hash>` or `chunks/<2 hex>/<hash>`.
    pub object: String,
    /// The piece's sealed bytes inside it.
    pub offset: u64,
    pub length: u64,
    /// `damaged` (failed its hash every round) or `missing` (404 or 410).
    pub kind: &'static str,
}

/// The most one report names; kryo.to reads each object again itself.
const MAX_PROBLEMS: usize = 50;

impl Counters {
    fn problem(&self, p: Problem) {
        let mut all = self.problems.lock().unwrap_or_else(|p| p.into_inner());
        if all.len() < MAX_PROBLEMS && !all.contains(&p) {
            all.push(p);
        }
    }

    fn take_problems(&self) -> Vec<Problem> {
        std::mem::take(&mut *self.problems.lock().unwrap_or_else(|p| p.into_inner()))
    }

    fn say(&self, notice: Option<String>) {
        *self.notice.lock().unwrap_or_else(|p| p.into_inner()) = notice;
    }
}

/// Links to a release's objects, one each: Mocha has no shared address and no
/// token (kdn-store-contract). kryo.to signs up to `batch` in one ask.
pub struct Links {
    ask: Ask,
    batch: usize,
    /// One ask at a time: the others find their links in its answer.
    asking: tokio::sync::Mutex<()>,
    have: Mutex<HashMap<String, Link>>,
    /// The objects still to fetch, in order: asked for ahead of their turn.
    wanted: Mutex<Vec<String>>,
    /// Asks sent to kryo.to.
    asks: AtomicU64,
}

/// Asks kryo.to to sign links to these objects.
type Ask = Box<dyn Fn(Vec<String>) -> futures_util::future::BoxFuture<'static, Result<HashMap<String, String>, Trouble>> + Send + Sync>;

#[derive(Clone)]
struct Link {
    url: String,
    asked: Instant,
}

/// Links last about 6 hours. Told by this PC's own count, as its clock can be
/// wrong; one that ended sooner is refused by the store and asked for again.
const LINK_LIFE: Duration = Duration::from_secs(5 * 3600);
/// The most objects kryo.to signs at once.
const MOST_LINKS: usize = 200;

impl Links {
    pub fn new(batch: usize, ask: Ask) -> Arc<Self> {
        let batch = if batch == 0 { MOST_LINKS } else { batch.min(MOST_LINKS) };
        Arc::new(Links { ask, batch, asking: Default::default(), have: Default::default(), wanted: Default::default(), asks: AtomicU64::new(0) })
    }

    fn held(&self, key: &str) -> Option<Link> {
        self.have.lock().unwrap_or_else(|p| p.into_inner()).get(key).filter(|l| l.asked.elapsed() < LINK_LIFE).cloned()
    }

    fn want(&self, plan: &[Fetch]) {
        let mut keys: Vec<String> = plan.iter().map(|f| f.key.clone()).collect();
        let mut seen = std::collections::HashSet::new();
        keys.retain(|k| seen.insert(k.clone()));
        *self.wanted.lock().unwrap_or_else(|p| p.into_inner()) = keys;
    }

    /// The object's link, asked for with those of the objects after it.
    async fn link(&self, key: &str) -> Result<Link, Trouble> {
        if let Some(l) = self.held(key) {
            return Ok(l);
        }
        let _one = self.asking.lock().await;
        if let Some(l) = self.held(key) {
            return Ok(l);
        }
        let mut keys = vec![key.to_string()];
        {
            let wanted = self.wanted.lock().unwrap_or_else(|p| p.into_inner());
            let after = wanted.iter().position(|k| k == key).map_or(wanted.len(), |i| i + 1);
            keys.extend(wanted[after..].iter().filter(|k| self.held(k).is_none()).take(self.batch - 1).cloned());
        }
        self.asks.fetch_add(1, Ordering::SeqCst);
        let urls = (self.ask)(keys).await?;
        let asked = Instant::now();
        let mut have = self.have.lock().unwrap_or_else(|p| p.into_inner());
        have.extend(urls.into_iter().map(|(k, url)| (k, Link { url, asked })));
        have.get(key).filter(|l| l.asked == asked).cloned().ok_or_else(|| no_link("an object it was asked for has none"))
    }

    /// The store refused this link: it goes, with every one as old.
    fn forget(&self, link: &Link) {
        self.have.lock().unwrap_or_else(|p| p.into_inner()).retain(|_, l| l.asked > link.asked);
    }
}

/// An object kryo.to gives no usable link to: for the player, a missing piece.
fn no_link(why: &str) -> Trouble {
    crate::logging::warn("kdn", &format!("links to the release's objects: {why}"));
    Trouble::Refused(Trouble::Missing.to_string())
}

/// kryo.to's answer to an ask for links: every address by its object.
fn links_in(status: u16, body: &serde_json::Value) -> Result<HashMap<String, String>, Trouble> {
    match status {
        200..=299 => {
            let urls: HashMap<String, String> = serde_json::from_value(body["urls"].clone()).map_err(|_| Trouble::Network("no answer".into()))?;
            // What arrives is checked against its hash; the way there is HTTPS all the same.
            let fine = |u: &str| url::Url::parse(u).is_ok_and(|u| u.scheme() == "https" || (u.scheme() == "http" && matches!(u.host_str(), Some("127.0.0.1" | "localhost"))));
            if urls.values().all(|u| fine(u)) { Ok(urls) } else { Err(no_link("one is not an https address")) }
        }
        400 => Err(no_link(body["error"].as_str().unwrap_or("refused"))),
        // Not for this account, or this release or build (409 `manifest_changed`), any more: asked for afresh (`access`), which says why.
        401 | 403 | 404 | 409 => Err(Trouble::Expired),
        code => Err(Trouble::Network(format!("kryo.to answered {code}"))),
    }
}

/// What an `objects` route takes, whichever one the release named.
fn objects_body(kdn: &KdnRelease, keys: &[String]) -> serde_json::Value {
    serde_json::json!({ "release": kdn.release, "manifestId": kdn.manifest_id, "grant": kdn.grant, "keys": keys })
}

/// How a release's objects are found when it has no `store` of its own.
fn links_of<R: Runtime>(app: &AppHandle<R>, kdn: &KdnRelease) -> Option<Arc<Links>> {
    if !kdn.store.is_empty() {
        return None;
    }
    // No route on kryo.to to sign links (a release taken from the catalog's
    // copy while kryo.to is down): the nodes first, then the directory's
    // signers for what they did not send.
    let site = !kdn.objects.is_empty();
    if !site && crate::nodes::signers(app).is_empty() {
        return None;
    }
    let (app, url, kdn) = (app.clone(), format!("{}{}", downloads::listing_base(app), kdn.objects), kdn.clone());
    Some(Links::new(
        if site { kdn.batch } else { crate::nodes::SIGN_BATCH },
        Box::new(move |keys| {
            let (app, url, body) = (app.clone(), url.clone(), objects_body(&kdn, &keys));
            Box::pin(async move {
                if !site {
                    return from_signers(&app, &keys, "no answer".into()).await;
                }
                match crate::phone::kdn_objects(&app, &url, &body).await {
                    Ok(Some((status, body))) => match links_in(status, &body) {
                        // kryo.to is down or cannot sign now: the signers.
                        Err(Trouble::Network(e)) => from_signers(&app, &keys, e).await,
                        other => other,
                    },
                    Ok(None) => Err(Trouble::Expired),
                    Err(e) => from_signers(&app, &keys, e).await,
                }
            })
        }),
    ))
}

/// kryo.to could not sign links: the directory's signers (dl.kryo.to, the
/// directory Worker), in order, with the pass. `why` is kryo.to's trouble,
/// said when no signer answers either (none listed: as before).
async fn from_signers<R: Runtime>(app: &AppHandle<R>, keys: &[String], why: String) -> Result<HashMap<String, String>, Trouble> {
    from_signers_at(&crate::nodes::signers(app), crate::nodes::pass::header().as_deref(), keys, why).await
}

async fn from_signers_at(signers: &[String], pass: Option<&str>, keys: &[String], why: String) -> Result<HashMap<String, String>, Trouble> {
    if signers.is_empty() {
        return Err(Trouble::Network(why));
    }
    match crate::nodes::sign_links_at(signers, pass, keys).await {
        Ok(links) => {
            crate::logging::info("kdn", &format!("{} links from the directory's signers", links.len()));
            Ok(links)
        }
        Err(crate::nodes::SignTrouble::Unreachable(e)) => {
            crate::logging::info("kdn", &format!("the signers: {e}"));
            Err(Trouble::Network(why))
        }
        Err(crate::nodes::SignTrouble::Refused(e)) => Err(no_link(&e)),
    }
}

/// One go at a store: where, how many connections, how fast.
#[derive(Clone)]
pub struct Line {
    pub client: reqwest::Client,
    pub store: String,
    pub token: Option<String>,
    /// Set when each object has its own link, and `store` is not used.
    pub links: Option<Arc<Links>>,
    pub connections: usize,
    pub limiter: Arc<Limiter>,
    pub stop: Arc<AtomicU8>,
    pub counters: Arc<Counters>,
    /// Kryoto Nodes that hold the release's objects, asked before Mocha
    /// (nodes/source.rs); none when they are off or the directory names none.
    pub nodes: Option<Arc<crate::nodes::source::NodeSource>>,
    /// While sharing with other players (nodes/share.rs): where each checked
    /// pack range goes, after its chunk check and never before.
    pub keeper: Option<Arc<crate::nodes::share::Keeper>>,
}

impl Line {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst) != RUN
    }

    /// The object's own link, when it needs one. Pause does not wait for kryo.to.
    async fn link(&self, key: &str) -> Result<Option<Link>, Trouble> {
        let Some(links) = &self.links else { return Ok(None) };
        let paused = async {
            while !self.stopped() {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        };
        tokio::select! {
            l = links.link(key) => l.map(Some),
            () = paused => Err(Trouble::Stopped),
        }
    }
}

/// Fetch every chunk `install` still misses, writing each as it arrives, with
/// a checkpoint now and then and one at the end however it ends.
pub async fn fetch_missing(install: Arc<Install>, line: &Line) -> Result<(), Trouble> {
    let checkpointer = {
        let install = install.clone();
        tokio::spawn(async move {
            let mut wait = CHECKPOINT_EVERY;
            loop {
                tokio::time::sleep(wait).await;
                let i = install.clone();
                let started = Instant::now();
                // One that failed only means the next covers this stretch too.
                let _ = tokio::task::spawn_blocking(move || i.checkpoint()).await;
                wait = CHECKPOINT_EVERY.max(started.elapsed() * 10);
            }
        })
    };
    let started = Instant::now();
    let asks = || line.links.as_ref().map_or(0, |l| l.asks.load(Ordering::SeqCst));
    let before = (line.counters.line.load(Ordering::SeqCst), line.counters.requests.load(Ordering::SeqCst), asks());
    let result = fetch_rounds(&install, line).await;
    checkpointer.abort();
    // How the storage did, for a slow download someone reports.
    crate::logging::info(
        "kdn",
        &format!(
            "{} bytes in {:.1} s: {} requests on {} connections, {} asks for links{}",
            line.counters.line.load(Ordering::SeqCst) - before.0,
            started.elapsed().as_secs_f64(),
            line.counters.requests.load(Ordering::SeqCst) - before.1,
            line.connections,
            asks() - before.2,
            if result.is_ok() { "" } else { " (not finished)" },
        ),
    );
    let synced = blocking(move || install.checkpoint()).await.map_err(Trouble::Disk)?;
    result?;
    synced.map_err(|e| Trouble::Disk(format!("Could not save the progress: {e}")))
}

async fn fetch_rounds(install: &Arc<Install>, line: &Line) -> Result<(), Trouble> {
    for round in 1..=DAMAGED_ROUNDS {
        let i = install.clone();
        let plan = blocking(move || i.plan(MAX_SPAN, MAX_GAP)).await.map_err(Trouble::Disk)?;
        if plan.is_empty() {
            return Ok(());
        }
        if let Some(links) = &line.links {
            links.want(&plan);
        }
        let queue = Arc::new(Mutex::new(VecDeque::from(plan)));
        let damaged = Arc::new(AtomicU64::new(0));
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..line.connections.max(1) {
            let (queue, install, line, damaged) = (queue.clone(), install.clone(), line.clone(), damaged.clone());
            tasks.spawn(async move {
                loop {
                    let next = queue.lock().unwrap_or_else(|p| p.into_inner()).pop_front();
                    let Some(fetch) = next else { return Ok(()) };
                    fetch_with_retries(&install, &line, fetch, &damaged).await?;
                }
            });
        }
        while let Some(done) = tasks.join_next().await {
            let failed = match done {
                Ok(Ok(())) => continue,
                Ok(Err(e)) => e,
                Err(e) => Trouble::Disk(e.to_string()),
            };
            // One connection that failed for good: the others stop too, rather
            // than carrying on with a download that will fail anyway. What
            // they wrote is kept (a chunk is marked done only once written).
            tasks.shutdown().await;
            return Err(failed);
        }
        if damaged.load(Ordering::SeqCst) > 0 {
            crate::logging::warn("kdn", &format!("{} chunks arrived damaged (round {round} of {DAMAGED_ROUNDS})", damaged.load(Ordering::SeqCst)));
        }
    }
    if install.is_complete() {
        return Ok(());
    }
    let m = install.manifest();
    for c in install.remaining() {
        let at = kryoto_depot::store::location(m, &m.chunks[c as usize]);
        line.counters.problem(Problem { object: at.key, offset: at.offset, length: u64::from(at.len), kind: "damaged" });
    }
    Err(Trouble::Refused(format!(
        "{} pieces of the game kept arriving damaged. Something on your connection (an antivirus scanning downloads, a proxy) may be changing them; press Retry to try again.",
        install.remaining().len()
    )))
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

async fn fetch_with_retries(install: &Arc<Install>, line: &Line, mut fetch: Fetch, damaged: &AtomicU64) -> Result<(), Trouble> {
    // The nodes that hold this object first; Mocha for whatever they did not send.
    if let Some(nodes) = &line.nodes {
        match from_nodes(install, line, nodes, fetch).await? {
            Some(rest) => fetch = rest,
            None => return Ok(()),
        }
        // Then the players sharing the release.
        match from_sharers(install, line, nodes, fetch).await? {
            Some(rest) => fetch = rest,
            None => return Ok(()),
        }
    }
    // No Mocha for this download (kryo.to cannot be reached): the nodes were all there was.
    if line.store.is_empty() && line.links.is_none() {
        return Err(Trouble::Refused("kryo.to cannot be reached and no Kryoto Node that answered has this piece of the game. What arrived is kept: press Retry to carry on.".into()));
    }
    let mut failures = 0u32;
    // This object's link was asked for again, and nothing has come since.
    let mut renewed = false;
    loop {
        if line.stopped() {
            return Err(Trouble::Stopped);
        }
        let before = fetch.chunks.len();
        let link = line.link(&fetch.key).await;
        let got = match &link {
            Ok(l) => fetch_one(install, line, l.as_ref(), &fetch, damaged).await,
            Err(e) => Err(e.clone()),
        };
        if let (Err(Trouble::Expired | Trouble::Missing), Ok(Some(old)), Some(links), false) = (&got, &link, &line.links, renewed) {
            links.forget(old);
            renewed = true;
            continue;
        }
        let trouble = match got {
            Ok(()) => {
                line.counters.say(None);
                return Ok(());
            }
            Err(Trouble::Network(e)) => e,
            Err(Trouble::Missing) => {
                for &(_, start, len) in &fetch.chunks {
                    line.counters.problem(Problem { object: fetch.key.clone(), offset: fetch.offset + start, length: u64::from(len), kind: "missing" });
                }
                return Err(Trouble::Refused(Trouble::Missing.to_string()));
            }
            Err(other) => return Err(other),
        };
        match still_needed(install, fetch) {
            Some(f) => fetch = f,
            None => return Ok(()),
        }
        // Something arrived: the line works, so the count starts again.
        let arrived = fetch.chunks.len() < before;
        failures = if arrived { 1 } else { failures + 1 };
        renewed &= !arrived;
        if failures >= downloads::MAX_FAILURES {
            return Err(Trouble::Refused(format!("Kryoto's storage could not be reached ({trouble}). What arrived is kept: press Retry to carry on.")));
        }
        let wait = downloads::backoff(failures);
        line.counters.say(Some(format!("Connection trouble ({trouble}). Trying again in {wait} s.")));
        for _ in 0..wait * 4 {
            if line.stopped() {
                return Err(Trouble::Stopped);
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

/// One ranged GET; each chunk is opened, checked and written as soon as its
/// bytes are in, and only the chunk still arriving is held in memory.
async fn fetch_one(install: &Arc<Install>, line: &Line, link: Option<&Link>, fetch: &Fetch, damaged: &AtomicU64) -> Result<(), Trouble> {
    let mut req = line
        .client
        .get(link.map_or_else(|| format!("{}{}", line.store, fetch.key), |l| l.url.clone()))
        .header(reqwest::header::RANGE, format!("bytes={}-{}", fetch.offset, fetch.offset + fetch.len - 1));
    // A signed link is the whole pass: a token beside it would be refused.
    if let Some(t) = line.token.as_ref().filter(|_| link.is_none()) {
        req = req.bearer_auth(t);
    }
    line.counters.requests.fetch_add(1, Ordering::SeqCst);
    let res = answered(req).await?;
    receive(install, line, res, fetch, damaged).await.map(|_| ())
}

/// The chunks in a ranged answer, each opened, checked and written as soon as
/// its bytes are in. The sealed bytes taken.
async fn receive(install: &Arc<Install>, line: &Line, res: reqwest::Response, fetch: &Fetch, damaged: &AtomicU64) -> Result<u64, Trouble> {
    let code = res.status().as_u16();
    // 200 is the whole object: right only when that is what was asked for.
    let whole = code == 200 && fetch.offset == 0 && res.content_length() == Some(fetch.len);
    if code == 200 && !whole {
        return Err(Trouble::Refused("Kryoto's storage sent a whole file for a piece of it".into()));
    }
    if code != 206 && !whole {
        return Err(Trouble::of_status(code));
    }
    let mut taken = 0u64;
    let mut stream = res.bytes_stream();
    // `buf` starts `at` bytes into the range.
    let (mut buf, mut at) = (Vec::<u8>::new(), 0u64);
    let mut chunks = fetch.chunks.iter().peekable();
    let mut last_data = Instant::now();
    // Checked bytes kept to share (nodes/share.rs): one run of touching chunks at a time.
    let mut kept = Kept::default();
    while chunks.peek().is_some() {
        if line.stopped() {
            return Err(Trouble::Stopped);
        }
        let piece = match tokio::time::timeout(Duration::from_millis(250), stream.next()).await {
            Err(_) if last_data.elapsed() >= downloads::STALL_TIMEOUT => return Err(Trouble::Network("no data".into())),
            Err(_) => continue,
            Ok(None) => return Err(Trouble::Network("the connection closed early".into())),
            Ok(Some(Err(e))) => return Err(Trouble::Network(why(&e))),
            Ok(Some(Ok(p))) => p,
        };
        line.counters.line.fetch_add(piece.len() as u64, Ordering::SeqCst);
        buf.extend_from_slice(&piece);
        while let Some(&&(c, start, len)) = chunks.peek() {
            let end = start + u64::from(len);
            if at + (buf.len() as u64) < end {
                break;
            }
            let sealed = buf[(start - at) as usize..(end - at) as usize].to_vec();
            buf.drain(..(end - at) as usize);
            at = end;
            chunks.next();
            let i = install.clone();
            let copy = line.keeper.as_ref().map(|_| sealed.clone());
            match blocking(move || i.accept(c, &sealed)).await.map_err(Trouble::Disk)? {
                Ok(_) => {
                    line.counters.received.fetch_add(u64::from(len), Ordering::SeqCst);
                    taken += u64::from(len);
                    // Checked: only now may it be shared.
                    if let (Some(k), Some(bytes)) = (&line.keeper, copy) {
                        kept.add(k, &fetch.key, fetch.offset + start, bytes).await;
                    }
                }
                Err(kryoto_depot::Error::BadChunk(_)) => {
                    damaged.fetch_add(1, Ordering::SeqCst);
                }
                Err(e) => return Err(Trouble::Disk(downloads::explain_os_error(format!("Writing the game's files failed: {e}")))),
            }
        }
        line.limiter.take(piece.len() as u64).await;
        // Time spent held back by the speed limit is not a silent server.
        last_data = Instant::now();
    }
    if let Some(k) = &line.keeper {
        kept.flush(k, &fetch.key).await;
    }
    Ok(taken)
}

/// Checked chunks that touch, gathered into one range before they are kept
/// to share: one file per run instead of one per chunk.
#[derive(Default)]
struct Kept {
    /// Where the run starts in its object, and its bytes.
    run: Option<(u64, Vec<u8>)>,
}

/// A run is kept once it is this big.
const KEPT_RUN: usize = 32 << 20;

impl Kept {
    async fn add(&mut self, k: &Arc<crate::nodes::share::Keeper>, key: &str, offset: u64, bytes: Vec<u8>) {
        match &mut self.run {
            Some((start, run)) if *start + run.len() as u64 == offset && run.len() < KEPT_RUN => run.extend_from_slice(&bytes),
            _ => {
                self.flush(k, key).await;
                self.run = Some((offset, bytes));
            }
        }
    }

    async fn flush(&mut self, k: &Arc<crate::nodes::share::Keeper>, key: &str) {
        let Some((offset, bytes)) = self.run.take() else { return };
        let (k, key) = (k.clone(), key.to_string());
        let _ = blocking(move || k.keep(&key, offset, &bytes)).await;
    }
}

/// `fetch` cut where its chunks do not touch: a sharer holds only the bytes
/// of chunks it checked, never a gap's (CONTRACT.md decision 33).
fn without_gaps(fetch: &Fetch) -> Vec<Fetch> {
    let mut out: Vec<Fetch> = Vec::new();
    for &(c, start, len) in &fetch.chunks {
        let abs = fetch.offset + start;
        match out.last_mut() {
            Some(f) if f.offset + f.len == abs => {
                f.chunks.push((c, abs - f.offset, len));
                f.len += u64::from(len);
            }
            _ => out.push(Fetch { key: fetch.key.clone(), offset: abs, len: u64::from(len), chunks: vec![(c, 0, len)] }),
        }
    }
    out
}

/// `fetch` from the players sharing its release, one at a time: ranges with
/// no gaps, every chunk checked as always. A sharer that answers badly (an
/// error, a 404 for a release it said it holds, a damaged chunk) is left out
/// for the rest of the run; what it did not send goes on to the next, then Mocha.
async fn from_sharers(install: &Arc<Install>, line: &Line, nodes: &crate::nodes::source::NodeSource, mut fetch: Fetch) -> Result<Option<Fetch>, Trouble> {
    loop {
        if line.stopped() {
            return Err(Trouble::Stopped);
        }
        if !nodes.has_sharer(&fetch.key) {
            return Ok(Some(fetch));
        }
        let Some(hit) = nodes.pick_sharer(&fetch.key).await else { return Ok(Some(fetch)) };
        let node = hit.node.clone();
        let mut trouble: Option<String> = None;
        for part in without_gaps(&fetch) {
            let mut req = hit.client.get(&hit.url).header(reqwest::header::RANGE, format!("bytes={}-{}", part.offset, part.offset + part.len - 1));
            if let Some(pass) = &hit.pass {
                req = req.header(reqwest::header::AUTHORIZATION, pass);
            }
            line.counters.requests.fetch_add(1, Ordering::SeqCst);
            let bad = AtomicU64::new(0);
            let got = match answered(req).await {
                Ok(res) => receive(install, line, res, &part, &bad).await,
                Err(e) => Err(e),
            };
            match got {
                Ok(taken) => {
                    nodes.served(&node, &part.key, taken);
                    line.counters.from_nodes.fetch_add(taken, Ordering::SeqCst);
                }
                Err(Trouble::Stopped) => return Err(Trouble::Stopped),
                Err(Trouble::Disk(e)) => return Err(Trouble::Disk(e)),
                Err(e) => trouble = Some(e.to_string()),
            }
            if bad.load(Ordering::SeqCst) > 0 {
                nodes.damaged(&node, &fetch.key);
                trouble = Some("sent damaged data".into());
            }
            if trouble.is_some() {
                break;
            }
        }
        drop(hit);
        match trouble {
            Some(why) => nodes.sharer_failed(&node, &fetch.key, &why),
            // It sent all it was asked: nothing more to ask it for this object.
            None => nodes.pass_over(&node, &fetch.key, None),
        }
        match still_needed(install, fetch) {
            Some(f) => fetch = f,
            None => return Ok(None),
        }
    }
}

/// `fetch` from the nodes that hold its object, best first: a 404 or a
/// failure passes on to the next holder, a damaged chunk passes the node over
/// (and is told to kryo.to). What is still missing when none is left, for
/// Mocha; None when it all came.
async fn from_nodes(install: &Arc<Install>, line: &Line, nodes: &crate::nodes::source::NodeSource, mut fetch: Fetch) -> Result<Option<Fetch>, Trouble> {
    loop {
        if line.stopped() {
            return Err(Trouble::Stopped);
        }
        if !nodes.has_holder(&fetch.key) {
            return Ok(Some(fetch));
        }
        let hit = tokio::select! {
            hit = nodes.pick(&fetch.key) => hit,
            () = async { while !line.stopped() { tokio::time::sleep(Duration::from_millis(250)).await } } => return Err(Trouble::Stopped),
        };
        let Some(hit) = hit else { return Ok(Some(fetch)) };
        let mut req = hit.client.get(&hit.url).header(reqwest::header::RANGE, format!("bytes={}-{}", fetch.offset, fetch.offset + fetch.len - 1));
        if let Some(pass) = &hit.pass {
            req = req.header(reqwest::header::AUTHORIZATION, pass);
        }
        line.counters.requests.fetch_add(1, Ordering::SeqCst);
        let bad = AtomicU64::new(0);
        let got = match answered(req).await {
            Ok(res) => receive(install, line, res, &fetch, &bad).await,
            Err(e) => Err(e),
        };
        let node = hit.node.clone();
        drop(hit);
        match &got {
            Ok(taken) => {
                nodes.served(&node, &fetch.key, *taken);
                line.counters.from_nodes.fetch_add(*taken, Ordering::SeqCst);
            }
            Err(Trouble::Stopped) => return Err(Trouble::Stopped),
            Err(Trouble::Disk(e)) => return Err(Trouble::Disk(e.clone())),
            Err(Trouble::Missing) => nodes.pass_over(&node, &fetch.key, None),
            Err(e) => nodes.pass_over(&node, &fetch.key, Some(&e.to_string())),
        }
        if bad.load(Ordering::SeqCst) > 0 {
            nodes.damaged(&node, &fetch.key);
            nodes.pass_over(&node, &fetch.key, None);
        }
        match still_needed(install, fetch) {
            Some(f) => fetch = f,
            None => return Ok(None),
        }
        // A node that sent part of it and then stopped: the next holder for the rest.
        if got.is_ok() {
            nodes.pass_over(&node, &fetch.key, None);
        }
    }
}

/* ── the download row ───────────────────────────────────────── */

/// Connections for a KDN install: the player's setting (Settings > Downloads),
/// up to 16, and at most 4 on a hard disk, where many writes at once in
/// different places are slow (D: on the owner's PC).
pub fn connections_for(setting: u32, hard_disk: bool) -> usize {
    // Debug builds only: another number, to time them against each other.
    #[cfg(debug_assertions)]
    if let Some(n) = std::env::var("KRYOTO_DEV_KDN_CONNECTIONS").ok().and_then(|n| n.parse().ok()) {
        return n;
    }
    let most = if hard_disk { 4 } else { 16 };
    setting.clamp(1, most) as usize
}

/// The same, within what kryo.to allows this account (`KdnRelease::connections`).
pub fn connections_within(setting: u32, hard_disk: bool, allowed: Option<u32>) -> usize {
    connections_for(allowed.map_or(setting, |most| setting.min(most.max(1))), hard_disk)
}

/// The folder a KDN game's manifest paths start from: `install_dir`, or above
/// it when the game's program is deeper in (`kdn_inside`). None when the
/// folder no longer looks like that.
fn base_of(game: &LibraryGame) -> Option<PathBuf> {
    let mut dir = Path::new(&game.install_dir);
    for part in game.kdn_inside.split('/').rev().filter(|p| !p.is_empty()) {
        if !dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(part)) {
            return None;
        }
        dir = dir.parent()?;
    }
    Some(dir.to_path_buf())
}

/// What there is to do: which files to write, which to delete, and where
/// chunks may already be on this PC.
#[derive(Default)]
struct Work {
    files: Vec<u32>,
    removed: Vec<String>,
    local: LocalChunks,
}

/// An update: what differs from the installed build's manifest. A file that is
/// meant to be there and is not (deleted, or cut short) is written anew, so
/// installing again over an emptied folder brings the game back. A part no
/// longer ticked is files the new selection does not have: removed.
///
/// `theirs`: a path an add-on has its own version of. One the build did not
/// change is the add-on's still, however long it is now.
fn work_for_update(old: &Manifest, old_parts: &[String], new: &Manifest, dir: &Path, parts: &[String], theirs: &dyn Fn(&str) -> bool) -> Work {
    let d = kryoto_depot::diff::diff(old, old_parts, new, parts);
    let mut files = d.to_write();
    files.extend(d.unchanged.iter().filter(|&&i| {
        let f = &new.files[i as usize];
        !theirs(&f.path) && !std::fs::metadata(kryoto_depot::local::join(dir, &f.path)).is_ok_and(|m| m.is_file() && m.len() == f.size)
    }));
    files.sort_unstable();
    let mut removed = d.removed;
    let names = |m: &Manifest, parts: &[String]| -> Vec<String> { m.files_of(parts).iter().map(|&f| m.files[f as usize].path.clone()).collect() };
    let (before, now) = (names(old, old_parts), names(new, parts));
    removed.extend(kryoto_depot::diff::recased(dir, before.iter().map(String::as_str), now.iter().map(String::as_str)));
    Work { files, removed, local: LocalChunks::from_manifest(old, dir) }
}

/// This very build was cut off going in (`half`, the game's mark): the rest of
/// it is in the staging folder still, and what went in is copied back from the
/// game, each piece checked, so only what a power cut lost is fetched.
fn rest_of_half(half: &str, m: &Manifest, mid: &str, parts: &[String], staging: &Path, dest: &Path, before: &mut Option<Work>) -> Option<Work> {
    let files = Some(half).filter(|h| *h == put_in_name(mid, parts)).and_then(|_| Install::begun(m, mid, staging))?;
    let mut work = before.take().unwrap_or_default();
    work.files = files;
    work.local.merge(LocalChunks::from_manifest(m, dest));
    Some(work)
}

/// A folder no manifest speaks for: installed from an archive before KDN, left
/// behind, or with another build cut off going in. Read once and taken over,
/// only what differs is fetched. `before`: what an update of the installed build
/// would have been. Its list no longer says what each file is, only which go.
fn work_over_folder(m: &Manifest, dest: &Path, had: &[String], parts: &[String], before: Option<Work>, stop: Option<&AtomicBool>, progress: &dyn Fn(u64)) -> kryoto_depot::Result<Work> {
    let all = m.files_of(parts);
    let found = kryoto_depot::local::adopt(m, dest, &all, stop, progress)?;
    let same: std::collections::HashSet<u32> = found.same.into_iter().collect();
    let files = all.into_iter().filter(|f| !same.contains(f)).collect();
    let mut local = found.chunks;
    if let Some(before) = before {
        local.merge(before.local);
        return Ok(Work { files, removed: before.removed, local });
    }
    // The installed build's own list is lost: what an unticked part put here is
    // known from this one's.
    let dropped = |p: &String| had.contains(p) && !parts.contains(p);
    let removed = m.files.iter().filter(|f| f.part.as_ref().is_some_and(dropped)).map(|f| f.path.clone()).collect();
    Ok(Work { files, removed, local })
}

/// The install in `staging`: the one begun there before, else a new one with
/// all its room taken now. `room` says whether so many bytes fit, asked once
/// anything left there is gone.
fn start_or_resume(m: Arc<Manifest>, mid: &str, staging: &Path, files: Vec<u32>, room: impl FnOnce(u64) -> Result<(), String>) -> Result<Install, String> {
    let resumes = Install::resumes(&m, mid, staging, &files);
    if !resumes {
        // Another build's, or an archive's, half-finished install: none of it
        // may end up in the game's folder.
        clear_staging(staging)?;
        room(files.iter().map(|&f| m.files[f as usize].size).sum())?;
    }
    Install::begin(m, mid, staging, files).map_err(|e| {
        if !resumes {
            // Nothing in it yet: the room it took goes back.
            let _ = clear_staging(staging);
        }
        downloads::explain_os_error(format!("Could not make room for the game: {e}"))
    })
}

/// Deletes a half-finished install, here and now rather than behind the
/// caller's back (`downloads::throw_away`), so its room is free for the next.
fn clear_staging(staging: &Path) -> Result<(), String> {
    if !staging.exists() {
        return Ok(());
    }
    if !downloads::is_staging(staging) {
        return Err(format!("{} is not an install's own folder.", staging.display()));
    }
    std::fs::remove_dir_all(staging).map_err(|e| format!("What an earlier install left in {} could not be deleted: {e}", staging.display()))
}

/// Rows whose last KDN attempt failed on Kryoto's storage (out of reach,
/// refusing, or sending damaged pieces), not on this PC: downloads.rs then
/// takes the release's archive from the mirrors instead.
static STORAGE_FAILED: Mutex<Vec<(String, StorageFailure)>> = Mutex::new(Vec::new());

/// How Kryoto's storage failed a row, for what the row says next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageFailure {
    /// Out of reach, or refusing.
    Unreachable,
    /// Pieces kept arriving damaged, or are missing.
    Damaged,
}

fn storage_failed(id: &str, how: StorageFailure) {
    if let Ok(mut s) = STORAGE_FAILED.lock() {
        s.retain(|(r, _)| r != id);
        s.push((id.to_string(), how));
    }
}

/// The same without clearing it.
pub fn storage_failure(id: &str) -> Option<StorageFailure> {
    STORAGE_FAILED.lock().ok()?.iter().find(|(r, _)| r == id).map(|(_, how)| *how)
}

/// How row `id`'s KDN install failed on the storage side, if it did; asking clears it.
pub fn take_storage_failure(id: &str) -> Option<StorageFailure> {
    let mut s = STORAGE_FAILED.lock().ok()?;
    let at = s.iter().position(|(r, _)| r == id)?;
    Some(s.remove(at).1)
}

/// The report's body, as agreed with kryo.to.
fn report_body(kdn: &KdnRelease, problems: &[Problem]) -> serde_json::Value {
    serde_json::json!({
        "release": kdn.release,
        "manifestId": kdn.manifest_id,
        "app": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "problems": problems,
    })
}

/// Tell kryo.to about the pieces that did not come whole. Once per failed
/// attempt, in the background and best effort: what the player gets next (the
/// mirrors, a Retry) never waits for it or depends on its answer.
fn report<R: Runtime>(app: &AppHandle<R>, slug: Option<&str>, kdn: &KdnRelease, problems: Vec<Problem>) {
    let Some(slug) = slug.filter(|s| !problems.is_empty() && !kdn.release.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')) else { return };
    let (app, slug, body, count) = (app.clone(), slug.to_string(), report_body(kdn, &problems), problems.len());
    tauri::async_runtime::spawn(async move {
        let answer = crate::phone::kdn_report(&app, &downloads::listing_base(&app), &slug, &body).await;
        let said = match answer {
            Ok(Some(status)) => format!("kryo.to answered {status}"),
            Ok(None) => "not sent: signed out".into(),
            Err(e) => e,
        };
        crate::logging::warn("kdn", &format!("{slug}: {count} pieces damaged or missing in Kryoto's storage, reported ({said})"));
    });
}

/* ── DLC and languages ──────────────────────────────────────── */

/// One DLC or language of a release, as the pickers show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartChoice {
    /// `dlc:<steam appid>` or `lang:<Steam language>`.
    pub id: String,
    pub name: String,
    /// Installed, or ticked to begin with.
    pub ticked: bool,
    pub install_size: u64,
    /// What it adds to the download.
    pub download_size: u64,
}

/// What a new install can choose, and what the game takes without any of it.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowParts {
    pub parts: Vec<PartChoice>,
    pub install_size: u64,
    pub download_size: u64,
}

fn choices(m: &Manifest, ticked: &[String]) -> Vec<PartChoice> {
    m.parts
        .iter()
        .zip(m.part_sizes())
        .map(|(p, (_, install_size, download_size))| PartChoice { id: p.id.clone(), name: p.name.clone(), ticked: ticked.contains(&p.id), install_size, download_size })
        .collect()
}

/// The parts to install: what the player picked; else, for an update, what is
/// installed plus any new part Steam would add by itself (a default one the
/// old build did not have); else the defaults and the player's language.
fn parts_for(m: &Manifest, picked: Option<&[String]>, installed: Option<(&[String], Option<&Manifest>)>, language: &str) -> Vec<String> {
    let language = format!("lang:{language}");
    m.parts
        .iter()
        .filter(|p| match (picked, installed) {
            (Some(picked), _) => picked.contains(&p.id),
            (None, Some((have, old))) => have.contains(&p.id) || (p.default && old.is_some_and(|o| !o.parts.iter().any(|q| q.id == p.id))),
            (None, None) => p.default || p.id == language,
        })
        .map(|p| p.id.clone())
        .collect()
}

/// Parts a folder already holds whole (an archive had every DLC in it): a
/// game taken over from an archive keeps them, rather than leaving their files
/// behind as if the player had added them.
fn parts_in_folder(m: &Manifest, dir: &Path) -> Vec<String> {
    m.parts
        .iter()
        .filter(|p| {
            let mut files = m.files.iter().filter(|f| f.part.as_deref() == Some(p.id.as_str())).peekable();
            files.peek().is_some() && files.all(|f| std::fs::metadata(kryoto_depot::local::join(dir, &f.path)).is_ok_and(|meta| meta.is_file() && meta.len() == f.size))
        })
        .map(|p| p.id.clone())
        .collect()
}

/// The DLC and languages a waiting download can choose between, with their
/// sizes from the release's manifest. Empty: nothing to choose (an archive, a
/// release with one part, or KDN not for this account).
pub async fn choices_of_row<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, row: &downloads::Download) -> Result<RowParts, String> {
    if row.mirror.is_some() || row.addon_release.is_some() || row.from_file {
        return Ok(RowParts::default());
    }
    // Asked of the public listing first: most releases have no parts, and
    // those must not cost an access and a manifest before their turn.
    let Some(slug) = row.slug.as_deref().filter(|_| !trusted_keys().is_empty()) else { return Ok(RowParts::default()) };
    let has_parts = match downloads::game_listing(app, client, slug).await {
        Some(listing) => listed_in(&listing, row.release.as_deref()).is_some() && downloads::listed_build(&listing, row.release.as_deref()).is_some_and(|b| b["kdn"]["parts"].as_array().is_some_and(|p| !p.is_empty())),
        None => false,
    };
    if !has_parts {
        return Ok(RowParts::default());
    }
    let Some(kdn) = release_of_row(app, client, row).await else { return Ok(RowParts::default()) };
    let manifest = fetch_manifest(app, client, &kdn).await?;
    let language = crate::settings::load(app).game_language;
    let (install_size, download_size) = manifest.base_sizes();
    Ok(RowParts { parts: choices(&manifest, &parts_for(&manifest, None, None, &language)), install_size, download_size })
}

/// The same for a waiting row, asked by the install prompt.
#[tauri::command(async)]
pub async fn kdn_row_parts(app: AppHandle, id: String) -> Result<RowParts, String> {
    let row = downloads::snapshot(&app, &id).ok_or("That download is gone.")?;
    let client = downloads::client_builder().build().map_err(|e| e.to_string())?;
    choices_of_row(&app, &client, &row).await
}

/// The DLC and languages of an installed KDN game, from the manifest this PC
/// kept (nothing is asked of kryo.to). Empty for any other game.
#[tauri::command(async)]
pub fn kdn_game_parts(app: AppHandle, game_id: String) -> Result<Vec<PartChoice>, String> {
    let game = crate::library::load(&app)?.iter().find(|g| g.id == game_id).cloned().ok_or("That game is not in the library.")?;
    Ok(game.kdn_manifest.as_deref().and_then(|id| kept_manifest(&app, id)).map(|m| choices(&m, &game.kdn_parts)).unwrap_or_default())
}

/// Install exactly these DLC and languages for a KDN game: a download that
/// fetches the newly ticked ones and removes the unticked ones' files, through
/// the update path (the game stays playable until the end, Undo works).
#[tauri::command(async)]
pub fn kdn_set_parts<R: Runtime>(app: AppHandle<R>, game_id: String, parts: Vec<String>) -> Result<String, String> {
    let game = crate::library::load(&app)?.iter().find(|g| g.id == game_id).cloned().ok_or("That game is not in the library.")?;
    let slug = game.slug.clone().ok_or("This game is not linked to kryo.to.")?;
    if game.keep_files {
        return Err("Keep my files is on for this game. Turn it off in Properties to change its DLC and languages.".into());
    }
    let manifest = game.kdn_manifest.as_deref().and_then(|id| kept_manifest(&app, id)).ok_or("This game's file list is missing. Install the game again over its folder: only what is damaged downloads.")?;
    let picked = parts_for(&manifest, Some(&parts), None, "");
    if picked == parts_for(&manifest, Some(&game.kdn_parts), None, "") {
        return Err("Those are the ones installed now.".into());
    }
    downloads::enqueue_parts(&app, slug, &game, picked)
}

/// Install (or update) the game of row `id` from its KDN release.
pub async fn run<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &Arc<AtomicU8>,
    settings: &crate::settings::Settings,
    mut kdn: KdnRelease,
    turn: downloads::Turn<R>,
) -> Result<(), String> {
    let mut turn = Some(turn);
    let stopped = || flag.load(Ordering::SeqCst) != RUN;
    let client = downloads::client_builder().build().map_err(|e| e.to_string())?;
    // This row's first KDN run, not a resume: counted once on kryo.to below.
    let first = downloads::snapshot(app, id).is_some_and(|d| d.kdn.is_none());
    downloads::edit_row(app, id, |d| {
        d.kdn = Some(kdn.clone());
        d.started_at = Some(downloads::now());
        d.unpack_started_at = None;
    });
    downloads::set_status_pub(app, id, Status::Resolving, None);
    let manifest = Arc::new(fetch_manifest(app, &client, &kdn).await.inspect_err(|_| storage_failed(id, StorageFailure::Unreachable))?);
    // Other DLC or languages for the build already here is not another download of the game.
    let same_build = downloads::snapshot(app, id).and_then(|d| d.slug).is_some_and(|slug| {
        crate::library::load(app).is_ok_and(|games| games.iter().any(|g| g.slug.as_deref() == Some(slug.as_str()) && g.kdn_manifest.as_deref() == Some(kdn.manifest_id.as_str())))
    });
    if first && !same_build {
        count_download(&client, settings, downloads::snapshot(app, id).and_then(|d| d.slug));
    }
    if stopped() {
        return Err(downloads::STOPPED.into());
    }
    let item = downloads::snapshot(app, id).ok_or("The download is gone.")?;
    let title = if item.meta.title.trim().is_empty() { item.slug.clone().unwrap_or_default() } else { item.meta.title.clone() };
    // A library that cannot be read now is not an empty one: the update of an
    // installed game would be put down as a new game.
    let games = crate::library::load(app)?;
    let installed = |games: &[LibraryGame]| item.slug.as_ref().and_then(|s| games.iter().find(|g| g.slug.as_deref() == Some(s.as_str())).cloned()).filter(|g| !g.install_dir.is_empty());
    // An installed game stays where it is, a new one goes to the library folder.
    let place = |games: &[LibraryGame], game: Option<&LibraryGame>| game.filter(|g| g.kdn_manifest.is_some()).and_then(base_of).unwrap_or_else(|| downloads::install_dest(games, settings, &item, &title));
    let existing = installed(&games);
    let mut dest = place(&games, existing.as_ref());
    let parent = dest.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(&settings.library_dir));
    let staging = parent.join(format!(".{}.installing", downloads::plain_name(&title, item.slug.as_deref())));
    // A preload of this game (preload.rs): its Steam files become the folder adopted below.
    if existing.as_ref().and_then(|g| g.kdn_manifest.as_ref()).is_none() {
        if let Some(slug) = item.slug.clone() {
            let (app, dest) = (app.clone(), dest.clone());
            blocking(move || crate::preload::take_folder(&app, &slug, &dest)).await?;
        }
    }
    // The build installed now and the parts it has, against the parts wanted.
    let kdn_game = existing.as_ref().filter(|g| g.kdn_manifest.is_some());
    let old_parts = kdn_game.map(|g| g.kdn_parts.clone()).unwrap_or_default();
    let (old, parts) = {
        let (app, m, dest, language) = (app.clone(), manifest.clone(), dest.clone(), settings.game_language.clone());
        let (picked, old_id, had) = (item.parts.clone(), kdn_game.and_then(|g| g.kdn_manifest.clone()), old_parts.clone());
        blocking(move || {
            let old = old_id.as_deref().and_then(|o| kept_manifest(&app, o));
            let mut parts = parts_for(&m, picked.as_deref(), old_id.is_some().then_some((had.as_slice(), old.as_ref())), &language);
            if picked.is_none() && old_id.is_none() && dest.is_dir() {
                let there = parts_in_folder(&m, &dest);
                parts = m.parts.iter().map(|p| p.id.clone()).filter(|p| parts.contains(p) || there.contains(p)).collect();
            }
            (old, parts)
        })
        .await?
    };
    downloads::edit_row(app, id, |d| {
        d.staging = Some(staging.to_string_lossy().into_owned());
        d.install_dir = Some(dest.to_string_lossy().into_owned());
    });
    downloads::set_status_pub(app, id, Status::Downloading, None);

    // What to write: everything, or only what this PC does not have. The game
    // stays as it is, and playable, until the end.
    let was_there = dest.exists();
    let work = {
        let (app, id, flag, m, dest, parts, had) = (app.clone(), id.to_string(), flag.clone(), manifest.clone(), dest.clone(), parts.clone(), old_parts.clone());
        // What the game's add-ons put there: theirs, and more chunks to copy from.
        let game = existing.clone();
        let (staging, mid) = (staging.clone(), kdn.manifest_id.clone());
        blocking(move || -> Result<Work, String> {
            let half = game.as_ref().and_then(|g| g.going_in.clone());
            let mut before = None;
            if let Some(old) = old {
                let (theirs, addon_places) = game
                    .map(|g| {
                        let root = crate::addons::game_root(&app, &g);
                        (addon_files(&g, &root, &dest), addon_chunks(&app, &g, &root))
                    })
                    .unwrap_or_default();
                let mut work = work_for_update(&old, &had, &m, &dest, &parts, &|p| theirs.contains(&crate::release_files::key(p)));
                work.local.merge(addon_places);
                if half.is_none() {
                    return Ok(work);
                }
                before = Some(work);
            }
            if let Some(work) = half.and_then(|h| rest_of_half(&h, &m, &mid, &parts, &staging, &dest, &mut before)) {
                return Ok(work);
            }
            if !dest.is_dir() {
                return Ok(Work { files: m.files_of(&parts), removed: Vec::new(), local: LocalChunks::default() });
            }
            let total: u64 = m.files_of(&parts).iter().map(|&f| m.files[f as usize].size).sum();
            let halt = Halt::of(&flag);
            let work = work_over_folder(&m, &dest, &had, &parts, before, Some(&halt.now), &|n| {
                halt.look();
                downloads::edit_row(&app, &id, |d| {
                    d.extracted = n.min(total);
                    d.extract_total = Some(total);
                    d.notice = Some("Looking at the files you already have.".into());
                });
                downloads::emit_pub(&app, false);
            })
            .map_err(|e| e.to_string())?;
            downloads::edit_row(&app, &id, |d| d.notice = None);
            Ok(work)
        })
        .await??
    };
    if stopped() {
        return Err(downloads::STOPPED.into());
    }
    let Work { files, removed, local } = work;

    // Room for everything written, taken at the start (Q22).
    let install = {
        let (m, mid, staging, parent, files, title) = (manifest.clone(), kdn.manifest_id.clone(), staging.clone(), parent.clone(), files.clone(), title.clone());
        blocking(move || start_or_resume(m, &mid, &staging, files, |bytes| crate::storage::check_room(&parent, bytes, &title))).await??
    };
    fetch_into(app, id, flag, settings, &client, &item, &mut kdn, install, local, &parent).await?;
    let busy = match &existing {
        Some(game) => Some(hold_closed(app, id, flag, game, &mut turn).await?),
        None => None,
    };
    // The game as it is now, held: while this downloaded it may have been moved,
    // renamed, uninstalled, put back a build, or given an add-on.
    let games = crate::library::load(app)?;
    let game = installed(&games);
    match goes_into(existing.as_ref(), game.as_ref(), &dest, place(&games, game.as_ref())) {
        Ok(now) => dest = now,
        Err(Changed::Folder) => {
            // What arrived lies beside where the game was, maybe on another drive.
            downloads::throw_away(staging);
            downloads::edit_row(app, id, |d| d.staging = None);
            return Err(format!("{title} was moved to another folder while this downloaded. Press Retry to update it there."));
        }
        Err(Changed::Game) => return Err(format!("{title} was changed while this downloaded, so nothing was put in. Press Retry: what still fits is kept.")),
    }
    if was_there && !dest.exists() {
        // Only what that folder did not have was fetched: not a game by itself.
        return Err(format!("{} is not there any more, so nothing was put in. Press Retry.", dest.display()));
    }
    let existing = game;
    if let Some(game) = &existing {
        crate::addons::finish_cut_off(app, game)?;
    }

    // Into place.
    downloads::edit_row(app, id, |d| {
        d.extracted = d.extract_total.unwrap_or(d.extracted);
        d.unpack_started_at = Some(downloads::now());
    });
    downloads::set_status_pub(app, id, Status::Extracting, None);
    let (repair_lock, achievements_back) = downloads::set_repair_aside(app, &dest, existing.as_ref())?;
    let addons = existing.as_ref().filter(|g| !g.addons.is_empty()).map(|g| (crate::addons::game_root(app, g), g.addons.clone()));
    let gone = removed.clone();
    let mark = crate::put_in::Mark::on(app, existing.as_ref(), put_in_name(&kdn.manifest_id, &parts));
    if let Some(slug) = item.slug.as_deref().filter(|_| mark.stood()) {
        crate::game_update::forget_unfinished(&crate::game_update::data_dir(app), slug);
    }
    let swap = Swap {
        staging: staging.clone(),
        dest: dest.clone(),
        gone,
        // Never a file an add-on or Kryoto itself has put its own version of.
        removed: match existing.as_ref() {
            Some(g) => {
                let root = PathBuf::from(&g.install_dir);
                let (ours, _) = crate::release_files::kryoto_changes(g, &root);
                removed.into_iter().filter(|rel| downloads::from_root(&dest, &root, rel).is_none_or(|r| !ours.contains(&crate::release_files::key(&r)))).collect()
            }
            None => removed,
        },
        // Half put in already: a copy of that mix is nothing to go back to.
        backup: existing.as_ref().filter(|_| !settings.update_backup_dir.trim().is_empty() && !mark.stood()).map(|g| Backup {
            root: PathBuf::from(settings.update_backup_dir.trim()),
            data: crate::game_update::data_dir(app),
            slug: item.slug.clone().unwrap_or_default(),
            title: title.clone(),
            from_version: g.version.clone(),
            to_version: item.meta.version.clone(),
            from_manifest: g.kdn_manifest.clone(),
            before: Some(crate::game_update::Before::of(g, &dest)),
            from_parts: (g.kdn_manifest.is_some() && g.kdn_parts != parts).then(|| g.kdn_parts.clone()),
        }),
        addons: addons.clone(),
        mark,
        was: None,
    };
    let was = existing.as_ref().and_then(|g| g.kdn_manifest.clone());
    let handle = app.clone();
    let (journal, over_addons, layered) = blocking(move || Swap { was: was.and_then(|id| kept_manifest(&handle, &id)), ..swap }.run()).await??;

    let (root, executable) = downloads::locate(&dest, &item.meta.executable);
    let mut entry = downloads::installed_entry(&item, &title, &root, executable);
    entry.kdn_manifest = Some(kdn.manifest_id.clone());
    entry.build_sha = Some(kdn.manifest_id.clone());
    entry.kdn_parts = parts.clone();
    entry.kdn_inside = root.strip_prefix(&dest).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    let game = crate::library::upsert_installed(app, entry)?;
    // Only now: until the library says so, a crash is carried on from there.
    let _ = tokio::task::spawn_blocking(move || std::fs::remove_dir_all(staging)).await;
    if existing.is_none() {
        crate::shortcuts::after_install(app, &game);
    }
    if addons.is_some() {
        let _ = crate::library::update(app, |games| {
            if let Some(g) = games.iter_mut().find(|g| g.id == game.id) {
                for a in &mut g.addons {
                    if let Some(now) = layered.iter().find(|l| l.file == a.file) {
                        a.replaced = now.replaced.clone();
                    }
                }
                crate::addons::let_go(&mut g.addons, &over_addons, journal.as_ref().map(|j| j.dir.as_str()));
            }
            Ok(())
        });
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
        d.regardless = false;
    });
    downloads::set_status_pub(app, id, Status::Installed, None);
    // All the release's files, changed or not: what an uninstall may remove.
    let release: Vec<String> = manifest.files_of(&parts).iter().filter_map(|&f| downloads::from_root(&dest, &root, &manifest.files[f as usize].path)).collect();
    crate::community_offer::record_release(&game, &release, &[]);
    crate::antivirus::after_install(app, &game.id, &title, &root, &[], item.added_at);
    if let Some(slug) = &game.slug {
        crate::antivirus::restored(slug);
    }
    prune_manifests(app);
    let _ = app.emit("library-changed", ());
    drop(repair_lock);
    drop(busy);
    drop(turn);
    if achievements_back {
        tauri::async_runtime::spawn(crate::achievements::turn_back_on(app.clone(), game.id.clone()));
    }
    if settings.notify_downloads {
        let title = crate::library::title_with_branch(&title, item.meta.steam_branch.as_deref());
        let body = if existing.is_some() { "Updated: only what changed was downloaded." } else { "Installed and added to your library." };
        let _ = app.emit("notify", downloads::Notice::new(&format!("{title} is ready to play"), body, Some(game.id)).sound("ready"));
    }
    Ok(())
}

/// The install's files filled: the chunks already on this PC (`local`) first,
/// the rest from KDN, with the row kept up to date. Every file whole at the end.
#[allow(clippy::too_many_arguments)]
async fn fetch_into<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &Arc<AtomicU8>,
    settings: &crate::settings::Settings,
    client: &reqwest::Client,
    item: &downloads::Download,
    kdn: &mut KdnRelease,
    install: Install,
    local: LocalChunks,
    parent: &Path,
) -> Result<(), String> {
    let stopped = || flag.load(Ordering::SeqCst) != RUN;
    let install = Arc::new(install);
    let (written, total) = install.progress();
    downloads::edit_row(app, id, |d| {
        d.extracted = written;
        d.extract_total = Some(total);
        d.total = Some(install.to_download());
        d.received = 0;
    });
    downloads::emit_pub(app, true);

    // Chunks already on this PC first.
    if !local.is_empty() {
        let (i, handle, row, flag) = (install.clone(), app.clone(), id.to_string(), flag.clone());
        blocking(move || -> Result<(), String> {
            let (app, id) = (handle, row);
            let halt = Halt::of(&flag);
            let mut disk = downloads::SpeedMeterPub::new();
            let speed = Mutex::new((&mut disk, 0u64));
            i.fill_from(&local, Some(&halt.now), &|n| {
                halt.look();
                let mut s = speed.lock().unwrap_or_else(|p| p.into_inner());
                s.1 = s.0.add(n);
                downloads::edit_row(&app, &id, |d| {
                    d.extracted = written + n;
                    d.disk_speed = s.1;
                });
                downloads::emit_pub(&app, false);
            })
            .and_then(|_| i.checkpoint())
            .map_err(|e| downloads::explain_os_error(e.to_string()))
        })
        .await??;
        downloads::edit_row(app, id, |d| d.total = Some(install.to_download()));
    }

    // The rest from KDN, with the row kept up to date.
    let connections = {
        let (parent, setting, allowed) = (parent.to_path_buf(), settings.connections, kdn.connections);
        let (hard_disk, connections) = blocking(move || {
            let hard_disk = crate::storage::is_hard_disk(&parent);
            (hard_disk, connections_within(setting, hard_disk, allowed))
        })
        .await?;
        downloads::edit_row(app, id, |d| d.hard_disk = hard_disk);
        connections
    };
    {
        let (limiter, _governor) = crate::download_rules::govern(app, id, flag);
        let counters = Arc::new(Counters::default());
        let _reporter = Reporter::start(app, id, &install, &counters);
        let nodes = crate::nodes::source::NodeSource::for_download(app);
        // The players sharing this release, looked up while the nodes start.
        if let Some(n) = nodes.clone() {
            let (app, release) = (app.clone(), kdn.manifest_id.clone());
            tauri::async_runtime::spawn(async move {
                let found = crate::nodes::source::sharers_of_release(&app, n.held(), &release).await;
                n.set_sharers(found);
            });
        }
        // Receipts for what the nodes sent, however this ends.
        let _receipts = NodesDone(nodes.clone(), app.clone());
        // Sharing with other players: what this install checks is kept to share.
        let keeper = {
            let (release, manifest) = (kdn.manifest_id.clone(), install.manifest().clone());
            blocking(move || crate::nodes::share::keeper_for(&release, &manifest).map(Arc::new)).await.ok().flatten()
        };
        let _shared = KeeperDone(keeper.clone());
        let mut line = Line { client: client.clone(), store: kdn.store.clone(), token: kdn.token.clone(), links: links_of(app, kdn), connections, limiter, stop: flag.clone(), counters, nodes, keeper };
        let mut refreshes = 0;
        loop {
            let before = line.counters.received.load(Ordering::SeqCst);
            match fetch_missing(install.clone(), &line).await {
                Ok(()) => break,
                Err(_) if stopped() => return Err(downloads::STOPPED.into()),
                Err(Trouble::Expired) => {
                    refreshes = if line.counters.received.load(Ordering::SeqCst) > before { 1 } else { refreshes + 1 };
                    let fresh = if refreshes > MAX_REFRESHES { None } else { release_of_row(app, client, item).await };
                    // Another build came out meanwhile: this one may be gone.
                    let Some(fresh) = fresh.filter(|f| f.manifest_id == kdn.manifest_id) else {
                        storage_failed(id, StorageFailure::Unreachable);
                        return Err("Kryoto's storage no longer accepts this download. Press Retry to ask kryo.to for it again: what arrived is kept.".into());
                    };
                    (line.store, line.token, line.links) = (fresh.store.clone(), fresh.token.clone(), links_of(app, &fresh));
                    *kdn = fresh;
                    downloads::edit_row(app, id, |d| d.kdn = Some(kdn.clone()));
                }
                Err(e) => {
                    let problems = line.counters.take_problems();
                    if !matches!(e, Trouble::Disk(_)) {
                        storage_failed(id, if problems.is_empty() { StorageFailure::Unreachable } else { StorageFailure::Damaged });
                        report(app, item.slug.as_deref(), kdn, problems);
                    }
                    return Err(e.to_string());
                }
            }
        }
    }
    {
        let i = install.clone();
        blocking(move || i.finish()).await?.map_err(|e| downloads::explain_os_error(e.to_string()))?;
    }
    Ok(())
}

/// After an install that kept bytes to share, however it ended: kryo.to is
/// told soon when the release became held.
struct KeeperDone(Option<Arc<crate::nodes::share::Keeper>>);

impl Drop for KeeperDone {
    fn drop(&mut self) {
        if let Some(k) = &self.0 {
            k.done();
        }
    }
}

/// After a download from nodes, however it ended: the receipts and the
/// damaged-data reports go to kryo.to (nodes/source.rs `finish`).
struct NodesDone<R: Runtime>(Option<Arc<crate::nodes::source::NodeSource>>, AppHandle<R>);

impl<R: Runtime> Drop for NodesDone<R> {
    fn drop(&mut self) {
        if let Some(n) = &self.0 {
            n.finish(&self.1);
        }
    }
}

/// Downloaded while the game plays: it goes in once the game closes, and the
/// next download has its turn meanwhile (Q23).
async fn wait_until_closed<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &Arc<AtomicU8>, game: &LibraryGame, turn: &mut Option<downloads::Turn<R>>) -> Result<(), String> {
    let stopped = || flag.load(Ordering::SeqCst) != RUN;
    // Its turn can take long to come again, and the game may be played meanwhile.
    while crate::library::is_running(app, &game.id) {
        downloads::set_status_pub(app, id, Status::Queued, None);
        downloads::edit_row(app, id, |d| d.hold = Some(Hold::Close { title: game.title.clone() }));
        downloads::emit_pub(app, true);
        drop(turn.take());
        while crate::library::is_running(app, &game.id) && !stopped() {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        downloads::edit_row(app, id, |d| d.hold = None);
        *turn = downloads::wait_for_turn(app, id, flag).await;
        if turn.is_none() {
            return Err(downloads::STOPPED.into());
        }
    }
    Ok(())
}

/// [`wait_until_closed`], then the game held for the update. Looked at once more
/// with it held: Play looks whether it is held once it has marked it as running,
/// so the two never miss each other.
async fn hold_closed<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &Arc<AtomicU8>, game: &LibraryGame, turn: &mut Option<downloads::Turn<R>>) -> Result<crate::busy::Busy, String> {
    loop {
        wait_until_closed(app, id, flag, game, turn).await?;
        let busy = crate::busy::enter(&game.id, "being updated")?;
        if !crate::library::is_running(app, &game.id) {
            return Ok(busy);
        }
    }
}

/// What became of the game while its update downloaded.
#[derive(Debug, PartialEq, Eq)]
enum Changed {
    /// Another build, other parts, or no longer (or only now) in the library.
    Game,
    /// The same game, in another folder than the one the update lies beside.
    Folder,
}

/// Where a finished download goes: `is_in`, the game's folder now, as long as
/// the game is the one it was made for. An update holds only the files that
/// build did not have. Put beside another build it makes a mix of the two, and
/// put where a moved or uninstalled game was, a game with most of it missing.
fn goes_into(then: Option<&LibraryGame>, now: Option<&LibraryGame>, was_in: &Path, is_in: PathBuf) -> Result<PathBuf, Changed> {
    match (then, now) {
        (None, None) => Ok(was_in.to_path_buf()),
        (Some(a), Some(b)) if a.id == b.id && a.kdn_manifest == b.kdn_manifest && a.kdn_parts == b.kdn_parts && a.build_sha == b.build_sha && a.version == b.version => {
            if is_in.parent() == was_in.parent() { Ok(is_in) } else { Err(Changed::Folder) }
        }
        _ => Err(Changed::Game),
    }
}

/* ── Add-ons ────────────────────────────────────────────────── */

/// The folder an add-on's manifest is relative to: the game's own, or the one
/// above it when the add-on brings the game's folder with it (as an archive
/// may, addons.rs). None when its files cannot be told apart from others.
fn addon_base(root: &Path, m: &Manifest, addon: &crate::addons::InstalledAddon) -> Option<PathBuf> {
    if m.files.iter().any(|f| addon.files.contains(&f.path)) {
        return Some(root.to_path_buf());
    }
    let inside = format!("{}/", root.file_name()?.to_string_lossy());
    (!m.files.is_empty() && m.files.iter().all(|f| f.path.starts_with(&inside))).then(|| root.parent().map(Path::to_path_buf))?
}

/// Every path the game's add-ons wrote (`root` is what they are recorded
/// from), as the manifest installed in `dest` names it.
fn addon_files(game: &LibraryGame, root: &Path, dest: &Path) -> std::collections::BTreeSet<String> {
    game.addons.iter().flat_map(|a| &a.files).filter_map(|rel| downloads::from_root(root, dest, rel)).map(|p| crate::release_files::key(&p)).collect()
}

/// Where the chunks of a game's KDN add-ons lie in its folder. An add-on often
/// shares chunks with its game (a file it changes a little, a common library)
/// or with its own last build. Each is checked when read, so a file another
/// add-on wrote over is only no help.
fn addon_chunks<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, root: &Path) -> LocalChunks {
    let mut all = LocalChunks::default();
    for a in &game.addons {
        let Some(m) = a.kdn_manifest.as_deref().and_then(|id| kept_manifest(app, id)) else { continue };
        if let Some(base) = addon_base(root, &m, a) {
            all.merge(LocalChunks::from_manifest(&m, &base));
        }
    }
    all
}

/// Install (or update) an add-on's KDN release: a DLC, a language pack, a fix.
/// Its files are made whole beside the game, from chunks the game has already
/// and the rest from KDN, then go in as an archive's would (addons.rs `apply`),
/// so Remove puts the game's own files back the same way.
pub async fn run_addon<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &Arc<AtomicU8>,
    settings: &crate::settings::Settings,
    mut kdn: KdnRelease,
    turn: downloads::Turn<R>,
) -> Result<(), String> {
    let mut turn = Some(turn);
    let stopped = || flag.load(Ordering::SeqCst) != RUN;
    let client = downloads::client_builder().build().map_err(|e| e.to_string())?;
    downloads::edit_row(app, id, |d| {
        d.kdn = Some(kdn.clone());
        d.started_at = Some(downloads::now());
        d.unpack_started_at = None;
    });
    downloads::set_status_pub(app, id, Status::Resolving, None);
    let item = downloads::snapshot(app, id).ok_or("The download is gone.")?;
    let game = crate::addons::game_of(app, &item)?;
    let manifest = Arc::new(fetch_manifest(app, &client, &kdn).await.inspect_err(|_| storage_failed(id, StorageFailure::Unreachable))?);
    if stopped() {
        return Err(downloads::STOPPED.into());
    }
    let root = crate::addons::game_root(app, &game);
    let parent = root.parent().map(Path::to_path_buf).ok_or("The game's folder cannot be found.")?;
    // Its release in the name: another add-on of this game may be half done too.
    let staging = parent.join(format!(".{}.{}.installing", downloads::safe_name(&game.title), kdn.release));
    downloads::edit_row(app, id, |d| d.staging = Some(staging.to_string_lossy().into_owned()));
    downloads::set_status_pub(app, id, Status::Downloading, None);
    let (install, local) = {
        let (app, m, mid, staging, parent, root, game, title) = (app.clone(), manifest.clone(), kdn.manifest_id.clone(), staging.clone(), parent.clone(), root.clone(), game.clone(), item.meta.title.clone());
        blocking(move || -> Result<_, String> {
            let mut local = addon_chunks(&app, &game, &root);
            if let (Some(base), Some(dir)) = (game.kdn_manifest.as_deref().and_then(|id| kept_manifest(&app, id)), base_of(&game)) {
                local.merge(LocalChunks::from_manifest(&base, &dir));
            }
            // Asked for by itself, so all of it.
            let parts: Vec<String> = m.parts.iter().map(|p| p.id.clone()).collect();
            let files = m.files_of(&parts);
            Ok((start_or_resume(m, &mid, &staging, files, |bytes| crate::storage::check_room(&parent, bytes, &title))?, local))
        })
        .await??
    };
    fetch_into(app, id, flag, settings, &client, &item, &mut kdn, install, local, &parent).await?;
    wait_until_closed(app, id, flag, &game, &mut turn).await?;
    crate::addons::apply(app, id, settings, crate::addons::Files::Kdn { staging: staging.clone(), manifest_id: kdn.manifest_id.clone() }).await?;
    downloads::edit_row(app, id, |d| d.staging = None);
    prune_manifests(app);
    drop(turn);
    Ok(())
}

/// Pause and Cancel (an `AtomicU8`) for the crate's file work (an `AtomicBool`).
struct Halt<'a> {
    flag: &'a AtomicU8,
    now: AtomicBool,
}

impl<'a> Halt<'a> {
    fn of(flag: &'a AtomicU8) -> Self {
        Halt { flag, now: AtomicBool::new(flag.load(Ordering::SeqCst) != RUN) }
    }

    fn look(&self) {
        if self.flag.load(Ordering::SeqCst) != RUN {
            self.now.store(true, Ordering::SeqCst);
        }
    }
}

/// Keeps the row's figures current twice a second until it is dropped.
struct Reporter(tokio::task::JoinHandle<()>);

impl Reporter {
    fn start<R: Runtime>(app: &AppHandle<R>, id: &str, install: &Arc<Install>, counters: &Arc<Counters>) -> Self {
        let (app, id, install, counters) = (app.clone(), id.to_string(), install.clone(), counters.clone());
        Reporter(tokio::spawn(async move {
            let (mut net, mut disk) = (downloads::SpeedMeterPub::new(), downloads::SpeedMeterPub::new());
            let at_start = install.progress().0;
            loop {
                let (written, _) = install.progress();
                let notice = counters.notice.lock().unwrap_or_else(|p| p.into_inner()).clone();
                let (speed, disk_speed) = (net.add(counters.line.load(Ordering::SeqCst)), disk.add(written - at_start));
                downloads::edit_row(&app, &id, |d| {
                    d.received = counters.received.load(Ordering::SeqCst);
                    d.speed = speed;
                    d.disk_speed = disk_speed;
                    d.extracted = written;
                    d.notice = notice;
                    d.from_nodes = counters.from_nodes.load(Ordering::SeqCst);
                });
                downloads::emit_pub(&app, false);
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }))
    }
}

impl Drop for Reporter {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Rename a folder that was just written. Windows refuses while anything has a
/// file in it open, and an antivirus or the search indexer looks at new files
/// for a moment: asked again for a few seconds before it is a failure.
fn rename_fresh(from: &Path, to: &Path) -> std::io::Result<()> {
    let started = Instant::now();
    loop {
        match std::fs::rename(from, to) {
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) && started.elapsed() < Duration::from_secs(10) => std::thread::sleep(Duration::from_millis(200)),
            done => return done,
        }
    }
}

/// The finished files going into the game's folder.
struct Swap {
    staging: PathBuf,
    dest: PathBuf,
    /// Files the release no longer has; the player's own are never in here.
    removed: Vec<String>,
    /// All of them, with those an add-on has its own version of.
    gone: Vec<String>,
    backup: Option<Backup>,
    addons: Option<(PathBuf, Vec<crate::addons::InstalledAddon>)>,
    mark: crate::put_in::Mark,
    /// The installed build's own list: a file that is not as it says was
    /// changed by the player.
    was: Option<Manifest>,
}

/// The files of `rels` the player changed: not as `was`, the build that put
/// them there, has them. One over a gigabyte is only looked at by its size.
fn changed_here(was: &Manifest, dest: &Path, rels: &[String]) -> std::collections::HashSet<String> {
    let of: HashMap<&str, u32> = was.files.iter().enumerate().map(|(i, f)| (f.path.as_str(), i as u32)).collect();
    let as_released = |rel: &String, i: u32| {
        let size = was.files[i as usize].size;
        let there = std::fs::metadata(kryoto_depot::local::join(dest, rel)).map(|m| m.len());
        there.is_err() || (there.is_ok_and(|n| n == size) && (size > 1 << 30 || kryoto_depot::local::adopt(was, dest, &[i], None, &|_| {}).is_ok_and(|a| !a.same.is_empty())))
    };
    rels.iter().filter(|rel| of.get(rel.as_str()).is_some_and(|&i| !as_released(rel, i))).cloned().collect()
}

/// A build with its parts, as the mark on a game names what is going in.
fn put_in_name(manifest_id: &str, parts: &[String]) -> String {
    let mut name = vec![manifest_id.to_string()];
    name.extend(parts.iter().cloned().collect::<std::collections::BTreeSet<_>>());
    name.join(" ")
}

struct Backup {
    root: PathBuf,
    data: PathBuf,
    slug: String,
    title: String,
    from_version: Option<String>,
    to_version: Option<String>,
    from_manifest: Option<String>,
    before: Option<crate::game_update::Before>,
    /// The parts it had, when this changes them.
    from_parts: Option<Vec<String>>,
}

/// The update's journal, the add-on files it wrote over, and the add-ons with
/// what each keeps of the game now.
type Swapped = (Option<crate::game_update::Journal>, Vec<String>, Vec<crate::addons::InstalledAddon>);

impl Swap {
    fn run(self) -> Result<Swapped, String> {
        let Swap { staging, dest, removed, gone, backup, addons, mark, was } = self;
        if !dest.exists() {
            // A new game: one rename, all of it there or none of it.
            rename_fresh(&staging, &dest).map_err(|e| downloads::explain_os_error(format!("Installing into {} failed: {e}", dest.display())))?;
            kryoto_depot::install::forget_progress(&dest);
            return Ok((None, Vec::new(), Vec::new()));
        }
        // The record of what is in the staging folder stays there until the
        // library is updated: Retry, or the next start after a crash, goes on
        // from it, and need not download it all again.
        // What an add-on lies over goes under it, so it is out of the merge.
        let (root, mut list) = addons.unwrap_or_else(|| (dest.clone(), Vec::new()));
        let under = crate::addons::Under::plan(&list, &root, &staging, &dest, &gone)?;
        let journal = match backup {
            Some(b) => {
                let mut j = crate::game_update::prepare_with(
                    crate::game_update::Prepare { slug: &b.slug, title: &b.title, staging: &staging, dest: &dest, backup_root: &b.root, from_version: b.from_version, to_version: b.to_version },
                    &removed,
                    b.from_manifest,
                )?;
                j.before = b.before;
                j.from_parts = b.from_parts;
                under.back_up(&list, &root, &mut j)?;
                j.previous = crate::game_update::remember(&b.data, &j);
                let _ = j.save();
                Some((j, b.data))
            }
            None => None,
        };
        let over_addons = crate::addons::shipped(&list, &root, &staging, &dest);
        // With a backup, what the player changed is in it.
        let mine = was.filter(|_| journal.is_none()).map(|w| changed_here(&w, &dest, &removed)).unwrap_or_default();
        let drop_files = |rels: &[String]| crate::put_in::drop_files(&dest, rels, &|rel| mine.contains(rel), &crate::safe_delete::trash);
        // A file the new build has a folder for, or the reverse, goes first.
        let (in_the_way, removed): (Vec<String>, Vec<String>) = removed.into_iter().partition(|rel| {
            let new = kryoto_depot::local::join(&staging, rel);
            new.is_dir() || new.ancestors().skip(1).take_while(|p| *p != staging).any(Path::is_file)
        });
        let mut went_in = Ok(());
        if !in_the_way.is_empty() {
            went_in = mark.begin();
            if went_in.is_ok() {
                drop_files(&in_the_way);
            }
        }
        if let Err(e) = went_in.and_then(|()| crate::put_in::merge(&mark, &staging, &dest)) {
            under.discard();
            return Err(match journal {
                Some((mut j, data)) => match crate::game_update::restore(&mut j) {
                    Ok(()) => {
                        mark.back();
                        crate::game_update::step_back(&data, &j);
                        format!("The update could not be applied ({e}), so the previous build was put back.")
                    }
                    Err(r) => format!("The update could not be applied ({e}), and putting the previous build back failed: {r}"),
                },
                None => {
                    // Files are gone already, whatever the merge got to.
                    if !in_the_way.is_empty() {
                        let _ = mark.begin();
                    }
                    downloads::explain_os_error(format!("Installing into {} failed: {e}", dest.display()))
                }
            });
        }
        // The game itself is in: Verify brings back what could not be kept.
        if let Err(e) = under.apply(&mut list, &root) {
            crate::logging::warn("addons", &e);
        }
        drop_files(&removed);
        Ok((journal.map(|(j, _)| j), over_addons, list))
    }
}

/* ── Verify integrity of game files ─────────────────────────── */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyProgress {
    pub game_id: String,
    /// `checking`, `repairing`, `done`, `cancelled`, `gone` (this build is no
    /// longer on kryo.to) or `failed`.
    pub stage: &'static str,
    /// Bytes read, or chunks' bytes put back while repairing.
    pub done: u64,
    pub total: u64,
    /// Files found damaged or missing.
    pub damaged: usize,
    pub error: Option<String>,
}

static VERIFYING: Mutex<Vec<(String, Arc<AtomicU8>)>> = Mutex::new(Vec::new());

#[tauri::command]
pub fn kdn_verify_cancel(game_id: String) {
    for (_, stop) in VERIFYING.lock().unwrap_or_else(|p| p.into_inner()).iter().filter(|(id, _)| *id == game_id) {
        stop.store(downloads::CANCEL, Ordering::SeqCst);
    }
}

/// Steam's "Verify integrity of game files" for a KDN game: every release file
/// hashed against the manifest, and only the broken chunks fetched again. The
/// player's own files are never looked at, nor files Kryoto changed itself (an
/// add-on, a switched emulator). Progress on `kdn-verify`.
#[tauri::command(async)]
pub async fn kdn_verify<R: Runtime>(app: AppHandle<R>, game_id: String) -> Result<VerifyProgress, String> {
    let game = crate::library::load(&app)?.iter().find(|g| g.id == game_id).cloned().ok_or("That game is not in the library.")?;
    let _busy = crate::busy::enter(&game.id, "being verified")?;
    if crate::library::is_running(&app, &game.id) {
        return Err(downloads::close_first(&game.title));
    }
    let stop = Arc::new(AtomicU8::new(RUN));
    VERIFYING.lock().unwrap_or_else(|p| p.into_inner()).push((game_id.clone(), stop.clone()));
    let done = verify(&app, &game, &stop).await;
    VERIFYING.lock().unwrap_or_else(|p| p.into_inner()).retain(|(id, _)| *id != game_id);
    if stop.load(Ordering::SeqCst) != RUN {
        return Ok(VerifyProgress { game_id, stage: "cancelled", done: 0, total: 0, damaged: 0, error: None });
    }
    // Every file is the installed build's again, whatever was going in before.
    if game.going_in.is_some() && done.as_ref().is_ok_and(|p| p.stage == "done") {
        crate::put_in::put(&app, &game.id, None)?;
        let _ = app.emit("library-changed", ());
    }
    done
}

async fn verify<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, stop: &Arc<AtomicU8>) -> Result<VerifyProgress, String> {
    if game.kdn_manifest.is_none() {
        return Err("This game was not installed with KDN.".into());
    }
    let report = |stage, done, total, damaged, error| VerifyProgress { game_id: game.id.clone(), stage, done, total, damaged, error };
    let emit = {
        let app = app.clone();
        let last = Mutex::new(Instant::now() - Duration::from_secs(1));
        move |p: VerifyProgress| {
            let mut l = last.lock().unwrap_or_else(|p| p.into_inner());
            if l.elapsed() >= Duration::from_millis(250) {
                *l = Instant::now();
                let _ = app.emit("kdn-verify", p);
            }
        }
    };
    let (found, total) = {
        let (app, game, stop) = (app.clone(), game.clone(), stop.clone());
        blocking(move || -> Result<_, String> {
            let checks = checks_of(&app, &game)?;
            let total: u64 = checks.iter().map(Check::bytes).sum();
            let halt = Halt::of(&stop);
            let (mut found, mut before) = (Vec::new(), 0);
            for c in checks {
                let report = kryoto_depot::verify::check(&c.manifest, &c.dir, &c.files, Some(&halt.now), &|n| {
                    halt.look();
                    emit(VerifyProgress { game_id: game.id.clone(), stage: "checking", done: before + n, total, damaged: 0, error: None });
                })
                .map_err(|e| downloads::explain_os_error(e.to_string()))?;
                before += c.bytes();
                if !report.damaged.is_empty() {
                    found.push((c, report));
                }
            }
            Ok((found, total))
        })
        .await??
    };
    let damaged: usize = found.iter().map(|(_, r)| r.damaged.len()).sum();
    if damaged == 0 {
        return Ok(report("done", total, total, 0, None));
    }
    let names: Vec<&str> = found.iter().flat_map(|(c, r)| r.damaged.iter().map(|d| c.manifest.files[d.file as usize].path.as_str())).take(6).collect();
    crate::logging::warn("kdn", &format!("{}: {damaged} files to repair: {}", game.title, names.join(", ")));
    let to_fetch: u64 = found.iter().map(|(c, r)| r.damaged_bytes(&c.manifest)).sum();
    let _ = app.emit("kdn-verify", report("repairing", 0, to_fetch, damaged, None));

    let slug = game.slug.clone().ok_or("This game is not linked to kryo.to.")?;
    let client = downloads::client_builder().build().map_err(|e| e.to_string())?;
    let listing = downloads::game_listing(app, &client, &slug).await.ok_or("kryo.to could not be reached, so nothing was changed. Try again in a moment.")?;
    let settings = crate::settings::load(app);
    let (mut gone, mut before) = (0, 0);
    for (c, r) in found {
        let bytes = r.damaged_bytes(&c.manifest);
        // The game's current build, or the one it was installed as; an add-on's own.
        let listed = if c.addon {
            listed_addon(&listing, |k| k.manifest_id == c.manifest_id)
        } else {
            [None, game.pinned_version.as_deref(), game.version.as_deref()].into_iter().filter_map(|v| listed_in(&listing, v)).find(|k| k.manifest_id == c.manifest_id)
        };
        let Some(listed) = listed else {
            gone += r.damaged.len();
            continue;
        };
        let kdn = match access(app, &slug, &listed).await? {
            Access::Granted(kdn) => kdn,
            Access::Refused(_) => return Err("kryo.to does not hand out this game's files to this account now, so nothing was changed.".into()),
        };
        let (install, connections) = {
            let (bad, allowed, wanted) = (r.to_repair(), kdn.connections, settings.connections);
            blocking(move || {
                let connections = connections_within(wanted, crate::storage::is_hard_disk(&c.dir), allowed);
                Install::repair(Arc::new(c.manifest), &c.manifest_id, &c.dir, &bad).map(|i| (Arc::new(i), connections))
            })
            .await?
            .map_err(|e| downloads::explain_os_error(e.to_string()))?
        };
        let line = Line {
            client: client.clone(),
            store: kdn.store.clone(),
            token: kdn.token.clone(),
            links: links_of(app, &kdn),
            connections,
            limiter: Arc::new(Limiter::new(settings.speed_limit_mb)),
            stop: stop.clone(),
            counters: Arc::new(Counters::default()),
            nodes: crate::nodes::source::NodeSource::for_download(app),
            keeper: None,
        };
        let _receipts = NodesDone(line.nodes.clone(), app.clone());
        let watch = {
            let (app, install, id) = (app.clone(), install.clone(), game.id.clone());
            AbortOnDrop(tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    let _ = app.emit("kdn-verify", VerifyProgress { game_id: id.clone(), stage: "repairing", done: before + install.progress().0, total: to_fetch, damaged, error: None });
                }
            }))
        };
        let fetched = fetch_missing(install.clone(), &line).await;
        drop(watch);
        if let Err(e) = fetched {
            if !matches!(e, Trouble::Disk(_) | Trouble::Stopped) {
                self::report(app, Some(&slug), &kdn, line.counters.take_problems());
            }
            return Ok(report("failed", 0, 0, damaged, Some(e.to_string())));
        }
        blocking(move || install.finish()).await?.map_err(|e| downloads::explain_os_error(e.to_string()))?;
        before += bytes;
    }
    if gone > 0 {
        return Ok(report("gone", 0, 0, gone, None));
    }
    crate::logging::info("kdn", &format!("{}: {damaged} files repaired", game.title));
    Ok(report("done", total, total, damaged, None))
}

/// One build to hash against its manifest: the game's, or one of its add-ons'.
struct Check {
    manifest: Manifest,
    manifest_id: String,
    dir: PathBuf,
    files: Vec<u32>,
    addon: bool,
}

impl Check {
    fn bytes(&self) -> u64 {
        self.files.iter().map(|&f| self.manifest.files[f as usize].size).sum()
    }
}

/// The game and its KDN add-ons, each with the files that are its own: never
/// one the player's mods or Kryoto itself changed since, nor a file an add-on
/// put its version of over it (that one is checked as the add-on's).
fn checks_of<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Result<Vec<Check>, String> {
    let id = game.kdn_manifest.clone().unwrap_or_default();
    let dir = base_of(game).filter(|d| d.is_dir()).ok_or("The game's folder cannot be found.")?;
    let manifest = kept_manifest(app, &id).ok_or("This game's file list is missing. Install the game again over its folder: only what is damaged downloads.")?;
    let root = PathBuf::from(&game.install_dir);
    let (ours, _) = crate::release_files::kryoto_changes(game, &root);
    let files = manifest.files_of(&game.kdn_parts).into_iter().filter(|&f| downloads::from_root(&dir, &root, &manifest.files[f as usize].path).is_none_or(|r| !ours.contains(&crate::release_files::key(&r)))).collect();
    let mut out = vec![Check { manifest, manifest_id: id, dir, files, addon: false }];
    // The same without the add-ons: a switched emulator, Kryoto Online.
    let (ours, _) = crate::release_files::kryoto_changes(&LibraryGame { addons: Vec::new(), ..game.clone() }, &root);
    let root = crate::addons::game_root(app, game);
    for (i, a) in game.addons.iter().enumerate() {
        let Some((id, m)) = a.kdn_manifest.as_ref().and_then(|id| Some((id.clone(), kept_manifest(app, id)?))) else { continue };
        let Some(dir) = addon_base(&root, &m, a) else { continue };
        let files = addon_checks(&m, &dir, &root, a, &game.addons[i + 1..], &ours);
        out.push(Check { manifest: m, manifest_id: id, dir, files, addon: true });
    }
    Ok(out)
}

/// An add-on's files that are still its own in the game: on its list (an
/// update of the game may have taken some), with no later add-on's over them.
fn addon_checks(m: &Manifest, dir: &Path, root: &Path, addon: &crate::addons::InstalledAddon, later: &[crate::addons::InstalledAddon], ours: &std::collections::BTreeSet<String>) -> Vec<u32> {
    let parts: Vec<String> = m.parts.iter().map(|p| p.id.clone()).collect();
    m.files_of(&parts)
        .into_iter()
        .filter(|&f| {
            downloads::from_root(dir, root, &m.files[f as usize].path)
                .is_some_and(|r| addon.files.contains(&r) && !later.iter().any(|l| l.files.contains(&r)) && !ours.contains(&crate::release_files::key(&r)))
        })
        .collect()
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Get, Update and Versions in the Library: `true` when the release is on KDN
/// and in the queue now. `false`: its download sheet in the Store, as before.
#[tauri::command(async)]
pub async fn kdn_install(app: AppHandle, slug: String, release: Option<String>) -> Result<bool, String> {
    Ok(start(&app, &slug, release.as_deref()).await?.is_some())
}

#[cfg(test)]
#[path = "kdn_bench.rs"]
mod bench;

#[cfg(test)]
#[path = "kdn_e2e.rs"]
mod e2e;

#[cfg(test)]
#[path = "kdn_full.rs"]
mod full;

#[cfg(test)]
mod tests {
    use super::*;
    use kryoto_depot::build::{build, Options};
    use kryoto_depot::manifest::{Signer, DEV_SEED};
    use kryoto_depot::store::{FolderStore, Index};

    #[test]
    fn a_page_press_leaves_the_build_that_is_installed_alone() {
        let here = std::env::temp_dir().to_string_lossy().into_owned();
        let game = |dir: &str, id: Option<String>| LibraryGame { install_dir: dir.into(), kdn_manifest: id, ..Default::default() };
        let listed = Listed { release: "8".into(), manifest_id: "a".repeat(64) };
        assert!(has_build(&game(&here, Some("a".repeat(64))), &listed));
        assert!(!has_build(&game(&here, Some("b".repeat(64))), &listed), "an older build is updated");
        assert!(!has_build(&game(&here, None), &listed), "a copy from an archive moves to KDN");
        assert!(!has_build(&game("Z:/no/such/folder", Some("a".repeat(64))), &listed), "its folder is gone: installed again");
    }

    #[test]
    fn a_depot_release_is_picked_by_its_format() {
        let listing = |id: &str| {
            serde_json::json!({ "releases": [
                { "id": "7", "version": "1.0", "primary": false, "format": "archive" },
                { "id": 8, "version": "1.1", "primary": true, "format": "depot", "kdn": { "manifestId": id } }
            ]})
        };
        let good = listing(&"a".repeat(64));
        assert_eq!(listed_in(&good, None), Some(Listed { release: "8".into(), manifest_id: "a".repeat(64) }));
        assert!(listed_in(&good, Some("1.0")).is_none(), "an archive release keeps the archive engine");
        assert!(listed_in(&serde_json::json!({ "releases": [] }), None).is_none());
        // The id becomes a file name: only a hash will do.
        assert!(listed_in(&listing("../../evil"), None).is_none());
        // An archived release is on its mirrors only.
        let mut archived = good.clone();
        archived["releases"][1]["archived"] = true.into();
        assert!(listed_in(&archived, None).is_none());

        let listed = listed_in(&good, None).unwrap();
        let answer = |id: &str, key: &str| serde_json::json!({ "manifest": "http://x/m", "manifestId": id, "gameKey": key, "store": "http://x/kdn/", "token": "t" });
        assert_eq!(granted(&listed, &answer(&"a".repeat(64), &"b".repeat(64))).unwrap().store, "http://x/kdn/");
        assert!(granted(&listed, &answer(&"c".repeat(64), &"b".repeat(64))).is_none(), "another build than the listing named");
        assert!(granted(&listed, &answer(&"a".repeat(64), "short")).is_none());
        // Mocha: no store and no token, but where to ask for links.
        let mut mocha = answer(&"a".repeat(64), &"b".repeat(64));
        (mocha["store"], mocha["token"]) = (serde_json::Value::Null, serde_json::Value::Null);
        assert!(granted(&listed, &mocha).is_none(), "nowhere to fetch from");
        (mocha["objects"], mocha["batch"]) = ("https://evil.example/".into(), 200.into());
        assert!(granted(&listed, &mocha).is_none(), "asked of kryo.to only");
        (mocha["objects"], mocha["grant"]) = ("/api/games/g/kdn/objects".into(), "signed.grant".into());
        let kdn = granted(&listed, &mocha).unwrap();
        assert_eq!((kdn.store.as_str(), kdn.token.as_deref(), kdn.batch), ("", None, 200));
        let ask = objects_body(&kdn, &["packs/a".to_string()]);
        assert_eq!(ask, serde_json::json!({ "release": "8", "manifestId": "a".repeat(64), "grant": "signed.grant", "keys": ["packs/a"] }));
        // Neither its key nor a link is written to the queue's file; the next start reads it all the same.
        let kept = serde_json::to_string(&kdn).unwrap();
        assert!(!kept.contains("http://x/m") && !kept.contains("signed.grant") && !kept.contains(&"b".repeat(64)), "{kept}");
        assert_eq!(serde_json::from_str::<KdnRelease>(&kept).unwrap().objects, kdn.objects);
    }

    #[test]
    fn fewer_connections_on_a_hard_disk() {
        assert_eq!(connections_for(4, false), 4);
        assert_eq!(connections_for(16, true), 4);
        assert_eq!(connections_for(1, false), 1);
        assert_eq!(connections_for(64, false), 16);
        assert_eq!(connections_for(0, true), 1);
        // kryo.to's cap for the account (free players fewer than Faster KDN).
        assert_eq!(connections_within(16, false, Some(8)), 8);
        assert_eq!(connections_within(4, false, Some(8)), 4);
        assert_eq!(connections_within(16, true, Some(8)), 4);
        assert_eq!(connections_within(16, false, None), 16);
        assert_eq!(connections_within(16, false, Some(0)), 1);
    }

    #[test]
    fn the_manifest_starts_above_a_program_deeper_in() {
        let game = |dir: &str, inside: &str| LibraryGame { install_dir: dir.into(), kdn_inside: inside.into(), ..Default::default() };
        assert_eq!(base_of(&game("/lib/Game/Bin/Win64", "bin/win64")), Some(PathBuf::from("/lib/Game")));
        assert_eq!(base_of(&game("/lib/Game", "")), Some(PathBuf::from("/lib/Game")));
        assert_eq!(base_of(&game("/lib/Moved", "Bin")), None);
    }

    /// What the test store does wrong, and how often still.
    #[derive(Default)]
    struct Faults {
        cut: AtomicU64,
        corrupt: AtomicU64,
        busy: AtomicU64,
        /// The token it takes; empty takes any.
        token: Mutex<String>,
        /// The signature its links must carry, alone; empty: it has no links.
        signed: Mutex<String>,
        requests: AtomicU64,
    }

    /// Newer Rust calls it `try_update`; older Rust only has this name.
    #[allow(deprecated)]
    fn due(n: &AtomicU64) -> bool {
        n.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| v.checked_sub(1)).is_ok()
    }

    /// A store served over plain HTTP, so a cut is a real one: the headers
    /// promise the whole range and the socket closes half way.
    async fn serve(root: PathBuf, faults: Arc<Faults>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (root, faults) = (root.clone(), faults.clone());
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    while !head.ends_with(b"\r\n\r\n") {
                        match socket.read_u8().await {
                            Ok(b) => head.push(b),
                            Err(_) => return,
                        }
                    }
                    let head = String::from_utf8(head).unwrap();
                    faults.requests.fetch_add(1, Ordering::SeqCst);
                    let say = |status: &str| format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                    let header = |name: &str| head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_string()));
                    let token = faults.token.lock().unwrap().clone();
                    if !token.is_empty() && header("authorization") != Some(format!("Bearer {token}")) {
                        let _ = socket.write_all(say("403 Forbidden").as_bytes()).await;
                        return;
                    }
                    let (path, query) = head.split(' ').nth(1).map(|p| p.split_once('?').unwrap_or((p, ""))).unwrap();
                    let signed = faults.signed.lock().unwrap().clone();
                    if !signed.is_empty() && (query != format!("sig={signed}") || header("authorization").is_some()) {
                        let _ = socket.write_all(say("403 Forbidden").as_bytes()).await;
                        return;
                    }
                    if due(&faults.busy) {
                        let _ = socket.write_all(say("503 Busy").as_bytes()).await;
                        return;
                    }
                    let key = path.trim_start_matches("/kdn/").to_string();
                    let Ok(bytes) = std::fs::read(key.split('/').fold(root, |p, k| p.join(k))) else {
                        let _ = socket.write_all(say("404 Not Found").as_bytes()).await;
                        return;
                    };
                    let range = header("range").unwrap();
                    let (a, b) = range.trim_start_matches("bytes=").split_once('-').unwrap();
                    let (a, b) = (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap().min(bytes.len() - 1));
                    let mut body = bytes[a..=b].to_vec();
                    let head = format!("HTTP/1.1 206 Partial Content\r\ncontent-length: {}\r\ncontent-range: bytes {a}-{b}/{}\r\nconnection: close\r\n\r\n", body.len(), bytes.len());
                    if due(&faults.corrupt) {
                        let mid = body.len() / 2;
                        body[mid] ^= 0xff;
                    } else if due(&faults.cut) {
                        body.truncate(body.len() / 2);
                    }
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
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

    fn put(path: PathBuf, body: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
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
            .filter(|(rel, _)| !rel.starts_with(kryoto_depot::install::PROGRESS_FILE))
            .collect()
    }

    fn sample_game(src: &Path) {
        put(src.join("Game.exe"), &noise(6 << 20, 1));
        put(src.join("data/a.pak"), &noise(300 << 10, 2));
        put(src.join("data/empty.bin"), b"");
        put(src.join("data/b.pak"), &noise(2 << 20, 3));
        for i in 0..200 {
            put(src.join(format!("scripts/s{i}.txt")), format!("script {i} ").repeat(i + 1).as_bytes());
        }
    }

    fn publish(src: &Path, store: &FolderStore) -> (Arc<Manifest>, String) {
        let game = GameKey([7; 32]);
        let (m, _) = build(src, &Options { pack_target: Some(2 << 20), threads: 2, ..Options::default() }, &Index::default(), store).unwrap();
        let sealed = m.sign(&game, &Signer::from_seed(&DEV_SEED).unwrap()).unwrap();
        let (m, id) = Manifest::open(&sealed, &trusted_keys(), &game).unwrap();
        (Arc::new(m), id)
    }

    #[test]
    fn a_manifest_opens_only_with_a_key_kryoto_trusts() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let game = GameKey([7; 32]);
        let (m, _) = build(&src, &Options::default(), &Index::default(), &store).unwrap();
        let dev = Signer::from_seed(&DEV_SEED).unwrap();
        let sealed = m.sign(&game, &dev).unwrap();
        assert!(Manifest::open(&sealed, &trusted_keys(), &game).is_ok(), "a debug build trusts the development key");
        assert!(Manifest::open(&sealed, &[dev.public_key()], &game).is_ok());
        // What a release build trusts: kryo.to's own key, never the development one.
        assert!(!KRYO_KEYS.contains(&dev.public_key()));
        assert!(Manifest::open(&sealed, KRYO_KEYS, &game).is_err());
        let stranger = m.sign(&game, &Signer::from_seed(&[9; 32]).unwrap()).unwrap();
        assert!(Manifest::open(&stranger, &trusted_keys(), &game).is_err());
        assert_eq!(KRYO_KEYS.len(), 1);
        assert_eq!((KRYO_KEYS[0][0], KRYO_KEYS[0][1], KRYO_KEYS[0][31]), (0xe0, 0x20, 0x90));
    }

    #[test]
    fn a_sharer_is_asked_only_for_ranges_without_gaps() {
        // Chunks at 0..10 and 10..25 touch; 40..50 comes after a gap of 15 bytes.
        let fetch = Fetch { key: "packs/aa".into(), offset: 1000, len: 50, chunks: vec![(0, 0, 10), (1, 10, 15), (2, 40, 10)] };
        let parts = without_gaps(&fetch);
        assert_eq!(parts.len(), 2);
        assert_eq!((parts[0].offset, parts[0].len, parts[0].chunks.clone()), (1000, 25, vec![(0, 0, 10), (1, 10, 15)]));
        assert_eq!((parts[1].offset, parts[1].len, parts[1].chunks.clone()), (1040, 10, vec![(2, 0, 10)]));
        assert!(parts.iter().all(|p| p.key == "packs/aa"));
        // No gap: asked as it is.
        let whole = Fetch { key: "packs/bb".into(), offset: 0, len: 20, chunks: vec![(0, 0, 10), (1, 10, 10)] };
        assert_eq!(without_gaps(&whole).len(), 1);
    }

    fn line(store: &str, limit_mb: u32) -> Line {
        Line {
            client: reqwest::Client::new(),
            store: store.into(),
            token: None,
            links: None,
            connections: 4,
            limiter: Arc::new(Limiter::new(limit_mb)),
            stop: Arc::new(AtomicU8::new(RUN)),
            counters: Arc::new(Counters::default()),
            nodes: None,
            keeper: None,
        }
    }

    /// The stand-in store to a finished install over HTTP, with cut
    /// connections, a busy server and a damaged answer on the way, a pause and
    /// a resume, every file hashed at the end.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn installs_over_http_through_cuts_damage_and_a_pause() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (manifest, mid) = publish(&src, &store);
        let faults = Arc::new(Faults { cut: 2.into(), corrupt: 1.into(), busy: 1.into(), ..Default::default() });
        let base = serve(store.root().to_path_buf(), faults.clone()).await;
        let dest = tmp.path().join(".Game.installing");
        let files: Vec<u32> = (0..manifest.files.len() as u32).collect();

        // Paused part way: the limiter keeps it slow enough to stop in the middle.
        let install = Arc::new(Install::begin(manifest.clone(), &mid, &dest, files.clone()).unwrap());
        let slow = line(&base, 2);
        let stop = slow.stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            stop.store(downloads::PAUSE, Ordering::SeqCst);
        });
        assert_eq!(fetch_missing(install.clone(), &slow).await, Err(Trouble::Stopped));
        let left = install.remaining().len();
        assert!(left > 0, "paused before the end");
        drop(install);

        // Resumed: the progress file says what is done.
        assert!(Install::resumes(&manifest, &mid, &dest, &files));
        let install = Arc::new(Install::begin(manifest.clone(), &mid, &dest, files).unwrap());
        assert_eq!(install.remaining().len(), left);
        let rest = line(&base, 0);
        fetch_missing(install.clone(), &rest).await.unwrap();
        install.finish().unwrap();
        assert_eq!(hashes(&dest), hashes(&src));
        for (what, n) in [("cut", &faults.cut), ("damaged", &faults.corrupt), ("busy", &faults.busy)] {
            assert_eq!(n.load(Ordering::SeqCst), 0, "the {what} answers happened");
        }
        assert!(rest.counters.received.load(Ordering::SeqCst) < manifest.download_size(), "the resume fetched only what was missing");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn an_old_token_and_missing_or_damaged_pieces_are_told_apart() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (manifest, mid) = publish(&src, &store);
        let faults = Arc::new(Faults { token: Mutex::new("fresh".into()), ..Default::default() });
        let base = serve(store.root().to_path_buf(), faults.clone()).await;
        let files: Vec<u32> = (0..manifest.files.len() as u32).collect();
        let begin = |name: &str| Arc::new(Install::begin(manifest.clone(), &mid, &tmp.path().join(name), files.clone()).unwrap());

        // Refused at once, not after ten tries, and the fresh one carries on.
        let install = begin("token");
        let mut l = line(&base, 0);
        l.token = Some("old".into());
        assert_eq!(fetch_missing(install.clone(), &l).await, Err(Trouble::Expired));
        l.token = Some("fresh".into());
        fetch_missing(install.clone(), &l).await.unwrap();
        install.finish().unwrap();
        assert_eq!(hashes(&tmp.path().join("token")), hashes(&src));

        // A store that serves the wrong bytes every time: said so, nothing written as done.
        faults.corrupt.store(u64::MAX, Ordering::SeqCst);
        let install = begin("damaged");
        let e = fetch_missing(install.clone(), &l).await.unwrap_err();
        assert!(matches!(&e, Trouble::Refused(m) if m.contains("damaged")), "{e:?}");
        assert!(!install.is_complete());
        faults.corrupt.store(0, Ordering::SeqCst);
        // What kryo.to is told: exactly the stored pieces still missing here.
        let problems = l.counters.take_problems();
        assert_eq!(problems.len(), install.remaining().len().min(MAX_PROBLEMS));
        assert!(problems.iter().all(|p| p.kind == "damaged" && p.object.starts_with("packs/") && p.length > 0));
        let kdn = KdnRelease { release: "8".into(), manifest_id: mid.clone(), game_key: "secret".into(), token: Some("t".into()), ..Default::default() };
        let body = report_body(&kdn, &problems);
        assert_eq!((body["release"].as_str(), body["manifestId"].as_str()), (Some("8"), Some(mid.as_str())));
        assert_eq!(body["problems"][0]["kind"], "damaged");
        for c in install.remaining() {
            assert!(!body.to_string().contains(&manifest.chunks[c as usize].id.hex()), "a chunk's id never leaves this PC");
        }
        assert!(!body.to_string().contains("secret"));

        // A piece that is gone fails at once.
        std::fs::remove_dir_all(store.root()).unwrap();
        let before = faults.requests.load(Ordering::SeqCst);
        assert!(matches!(fetch_missing(begin("gone"), &l).await, Err(Trouble::Refused(_))));
        assert!(faults.requests.load(Ordering::SeqCst) - before <= l.connections as u64);
        let problems = l.counters.take_problems();
        assert!(!problems.is_empty() && problems.len() <= MAX_PROBLEMS && problems.iter().all(|p| p.kind == "missing"), "{problems:?}");
        assert!(l.counters.take_problems().is_empty(), "told once");
    }

    /// Links to `base`'s objects under the signature `faults` takes now, and
    /// how many objects each ask named.
    fn signing(base: &str, faults: &Arc<Faults>, batch: usize) -> (Arc<Links>, Arc<Mutex<Vec<usize>>>) {
        let asks = Arc::new(Mutex::new(Vec::new()));
        let (base, faults, seen) = (base.to_string(), faults.clone(), asks.clone());
        let ask: Ask = Box::new(move |keys| {
            seen.lock().unwrap().push(keys.len());
            let sig = faults.signed.lock().unwrap().clone();
            let urls: HashMap<String, String> = keys.into_iter().map(|k| (k.clone(), format!("{base}{k}?sig={sig}"))).collect();
            Box::pin(async move { links_in(200, &serde_json::json!({ "urls": urls })) })
        });
        (Links::new(batch, ask), asks)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn each_object_comes_by_its_own_link_and_an_ended_one_is_asked_for_again() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (manifest, mid) = publish(&src, &store);
        let faults = Arc::new(Faults { signed: Mutex::new("one".into()), cut: 1.into(), busy: 1.into(), ..Default::default() });
        let base = serve(store.root().to_path_buf(), faults.clone()).await;
        let files: Vec<u32> = (0..manifest.files.len() as u32).collect();
        let begin = |name: &str| Arc::new(Install::begin(manifest.clone(), &mid, &tmp.path().join(name), files.clone()).unwrap());
        let mut l = line("", 0);
        let objects = {
            let plan = begin("count").plan(MAX_SPAN, MAX_GAP);
            plan.iter().map(|f| f.key.clone()).collect::<std::collections::HashSet<_>>().len()
        };
        assert!(objects > 2, "{objects}");

        // Each is asked for once, those ahead together (any connection may be
        // the first to ask), and no token goes with a link.
        let (links, asks) = signing(&base, &faults, 200);
        (l.links, l.token) = (Some(links), Some("never sent".into()));
        let install = begin("linked");
        fetch_missing(install.clone(), &l).await.unwrap();
        install.finish().unwrap();
        assert_eq!(hashes(&tmp.path().join("linked")), hashes(&src));
        let first = asks.lock().unwrap().clone();
        assert!(first.iter().sum::<usize>() == objects && first.len() <= l.connections, "{first:?}");

        // The links end: the same go asks for them once more and carries on.
        *faults.signed.lock().unwrap() = "two".into();
        let install = begin("renewed");
        fetch_missing(install.clone(), &l).await.unwrap();
        install.finish().unwrap();
        assert_eq!(hashes(&tmp.path().join("renewed")), hashes(&src));
        assert!(asks.lock().unwrap().len() <= first.len() + l.connections, "{:?}", asks.lock().unwrap());

        // Never more in one ask than kryo.to takes.
        let (links, asks) = signing(&base, &faults, 2);
        l.links = Some(links);
        fetch_missing(begin("batched"), &l).await.unwrap();
        assert!(asks.lock().unwrap().iter().all(|n| *n <= 2) && asks.lock().unwrap().iter().sum::<usize>() == objects);

        // Gone from the store: a new link is tried once, then it is said and reported.
        std::fs::remove_dir_all(store.root()).unwrap();
        assert!(matches!(fetch_missing(begin("gone"), &l).await, Err(Trouble::Refused(e)) if e.contains("missing")));
        let problems = l.counters.take_problems();
        assert!(!problems.is_empty() && problems.iter().all(|p| p.kind == "missing" && !p.object.contains("sig=")), "{problems:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_refused_ask_goes_back_to_kryo_to_and_pause_does_not_wait_for_one() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (manifest, mid) = publish(&src, &store);
        let files: Vec<u32> = (0..manifest.files.len() as u32).collect();
        let install = Arc::new(Install::begin(manifest, &mid, &tmp.path().join("Game.installing"), files).unwrap());
        let mut l = line("", 0);
        l.links = Some(Links::new(0, Box::new(|_| Box::pin(async { links_in(403, &serde_json::json!({ "error": "supporters" })) }))));
        assert_eq!(fetch_missing(install.clone(), &l).await, Err(Trouble::Expired));

        l.links = Some(Links::new(0, Box::new(|_| Box::pin(std::future::pending()))));
        let stop = l.stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            stop.store(downloads::PAUSE, Ordering::SeqCst);
        });
        let ended = tokio::time::timeout(Duration::from_secs(5), fetch_missing(install, &l)).await;
        assert_eq!(ended.expect("pause waits for nothing"), Err(Trouble::Stopped));

        assert!(matches!(links_in(400, &serde_json::json!({ "error": "not_in_release" })), Err(Trouble::Refused(_))));
        assert_eq!(links_in(409, &serde_json::json!({ "error": "manifest_changed" })), Err(Trouble::Expired));
        assert!(matches!(links_in(429, &serde_json::json!({})), Err(Trouble::Network(_))));
        assert!(matches!(links_in(200, &serde_json::json!({})), Err(Trouble::Network(_))));
        for bad in ["http://store.example/x", "file:///c:/x", "nonsense"] {
            assert!(matches!(links_in(200, &serde_json::json!({ "urls": { "packs/a": bad } })), Err(Trouble::Refused(_))), "{bad}");
        }
    }

    #[test]
    fn a_kdn_release_starts_without_a_link() {
        let depot = |id: serde_json::Value, version: &str, primary: bool| serde_json::json!({ "id": id, "version": version, "primary": primary, "links": [], "format": "depot", "kdn": { "manifestId": "a".repeat(64) } });
        let listing = serde_json::json!({
            "releases": [depot("8".into(), "1.1", true), depot("7".into(), "1.0", false), { "id": "6", "version": "0.9", "format": "archive" }],
            "addons": [depot(10.into(), "1", false), { "id": 9, "format": "archive" }],
        });
        assert_eq!(startable(&listing, None), Some(Start::Game(None)));
        assert_eq!(startable(&listing, Some("8")), Some(Start::Game(None)), "the current one stays the current one");
        assert_eq!(startable(&listing, Some("7")), Some(Start::Game(Some("1.0".into()))));
        assert_eq!(startable(&listing, Some("1.0")), Some(Start::Game(Some("1.0".into()))));
        assert_eq!(startable(&listing, Some("10")), Some(Start::Addon("10".into())));
        assert!(startable(&listing, Some("6")).is_none() && startable(&listing, Some("9")).is_none() && startable(&listing, Some("5")).is_none());
    }

    #[test]
    fn an_addons_build_is_found_by_its_release() {
        let listing = serde_json::json!({ "releases": [{ "id": 8, "version": "1.1", "primary": true, "format": "archive" }], "addons": [
            { "id": 9, "label": "DLC: Old", "format": "archive" },
            { "id": 10, "label": "DLC: New", "format": "depot", "kdn": { "manifestId": "d".repeat(64) } }
        ]});
        let by = |id: &str| listed_addon(&listing, |l| l.release == id);
        assert_eq!(by("10").unwrap().manifest_id, "d".repeat(64));
        assert!(by("9").is_none() && by("8").is_none());
        assert!(listed_addon(&serde_json::json!({}), |_| true).is_none(), "an older answer");
    }

    /// A DLC release that shares most of its bytes with its game: only its own
    /// download, the game's updates leave its files alone, Verify checks each
    /// build's own files, and the add-on's repair never needs the game's.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_addon_shares_chunks_with_its_game() {
        use crate::addons::InstalledAddon;
        let tmp = tempfile::tempdir().unwrap();
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (src, dlc) = (tmp.path().join("src"), tmp.path().join("dlc"));
        sample_game(&src);
        let big = noise(3 << 20, 41);
        put(src.join("data/levels.pak"), &big);
        let (game, game_id) = publish(&src, &store);
        // Its own file, a copy of the game's, and the game's file with an end added.
        put(dlc.join("dlc/quest.pak"), &noise(600 << 10, 42));
        put(dlc.join("dlc/levels-copy.pak"), &big);
        put(dlc.join("data/levels.pak"), &[big.clone(), noise(200 << 10, 43)].concat());
        let (addon, addon_id) = publish(&dlc, &store);
        let shared: std::collections::HashSet<_> = game.chunks.iter().map(|c| c.id).collect();
        assert!(addon.chunks.iter().any(|c| shared.contains(&c.id)));

        let base = serve(store.root().to_path_buf(), Arc::default()).await;
        let l = line(&base, 0);
        let (dest, staging) = (tmp.path().join("Game"), tmp.path().join(".Game.10.installing"));
        let first = Arc::new(Install::begin(game.clone(), &game_id, &dest, game.files_of(&[])).unwrap());
        fetch_missing(first.clone(), &l).await.unwrap();
        first.finish().unwrap();
        kryoto_depot::install::forget_progress(&dest);
        let plain = hashes(&dest);

        l.counters.received.store(0, Ordering::SeqCst);
        assert!(downloads::is_staging(&staging), "a canceled one is cleared away");
        let install = Arc::new(start_or_resume(addon.clone(), &addon_id, &staging, addon.files_of(&[]), |_| Ok(())).unwrap());
        install.fill_from(&LocalChunks::from_manifest(&game, &dest), None, &|_| {}).unwrap();
        fetch_missing(install.clone(), &l).await.unwrap();
        install.finish().unwrap();
        drop(install);
        let got = l.counters.received.load(Ordering::SeqCst);
        // Exactly the pieces the game does not have, as stored.
        let of = |own: bool| addon.chunks.iter().filter(|c| own != shared.contains(&c.id)).map(|c| c.sealed as u64).sum::<u64>();
        assert!(of(false) > 2 << 20, "most of the copied file is shared");
        assert!(got.abs_diff(of(true)) < 4 << 10, "{got} bytes came, {} are its own", of(true));
        kryoto_depot::install::forget_progress(&staging);
        assert_eq!(hashes(&staging), hashes(&dlc));
        let landed = crate::addons::put_in_for_test(&staging, &dest, "DLC", &[]);
        assert_eq!(landed.replaced, ["data/levels.pak"]);

        // The game's next build: the DLC's version of the file is not "wrong",
        // and is what the new chunks of the same bytes are copied from.
        let mut lib = LibraryGame { install_dir: dest.to_string_lossy().into_owned(), kdn_manifest: Some(game_id.clone()), addons: vec![landed.clone()], ..Default::default() };
        let theirs = addon_files(&lib, &dest, &dest);
        let work = work_for_update(&game, &[], &game, &dest, &[], &|p| theirs.contains(&crate::release_files::key(p)));
        assert!(work.files.is_empty() && work.removed.is_empty(), "the same build again changes nothing");
        assert_eq!(work_for_update(&game, &[], &game, &dest, &[], &|_| false).files.len(), 1, "without that it would write over the DLC's");

        // Verify: the replaced file is the add-on's to check, the rest the game's.
        assert_eq!(addon_base(&dest, &addon, &landed).as_deref(), Some(dest.as_path()));
        let none = std::collections::BTreeSet::new();
        let own = addon_checks(&addon, &dest, &dest, &landed, &[], &none);
        assert_eq!(own.len(), addon.files.len());
        let later = InstalledAddon { files: vec!["dlc/quest.pak".into()], ..Default::default() };
        assert_eq!(addon_checks(&addon, &dest, &dest, &landed, std::slice::from_ref(&later), &none).len(), own.len() - 1, "a later add-on's file is not this one's");

        // Damaged, repaired from its own release with the game's untouched.
        let mut bytes = std::fs::read(dest.join("dlc/quest.pak")).unwrap();
        bytes[1000] ^= 1;
        std::fs::write(dest.join("dlc/quest.pak"), bytes).unwrap();
        let found = kryoto_depot::verify::check(&addon, &dest, &own, None, &|_| {}).unwrap();
        assert_eq!(found.damaged.len(), 1);
        let fix = Arc::new(Install::repair(addon.clone(), &addon_id, &dest, &found.to_repair()).unwrap());
        fetch_missing(fix.clone(), &l).await.unwrap();
        fix.finish().unwrap();
        kryoto_depot::install::forget_progress(&dest);
        assert!(kryoto_depot::verify::check(&addon, &dest, &own, None, &|_| {}).unwrap().damaged.is_empty());

        // Out again: the game is byte for byte its own build.
        lib.addons.clear();
        crate::addons::remove_for_test(&dest, landed);
        assert_eq!(hashes(&dest), plain);
    }

    /// The game with a DLC and two languages, as Forge would split it.
    fn publish_parts(src: &Path, store: &FolderStore) -> (Arc<Manifest>, String) {
        use kryoto_depot::manifest::Part;
        let part = |id: &str, name: &str, default| Part { id: id.into(), name: name.into(), default };
        let game = GameKey([7; 32]);
        let options = Options {
            pack_target: Some(2 << 20),
            threads: 2,
            parts: vec![part("dlc:10", "Expansion", true), part("lang:german", "German", false), part("lang:polish", "Polish", false)],
            part_of: &|p: &str| match p.split('/').next() {
                Some("dlc") => Some("dlc:10".into()),
                Some("german") => Some("lang:german".into()),
                Some("polish") => Some("lang:polish".into()),
                _ => None,
            },
            ..Options::default()
        };
        let (m, _) = build(src, &options, &Index::default(), store).unwrap();
        let (m, id) = Manifest::open(&m.sign(&game, &Signer::from_seed(&DEV_SEED).unwrap()).unwrap(), &trusted_keys(), &game).unwrap();
        (Arc::new(m), id)
    }

    fn with_parts(src: &Path) {
        sample_game(src);
        put(src.join("dlc/quest.pak"), &noise(700 << 10, 21));
        // A copy of something the base game has: ticking the DLC downloads it once.
        put(src.join("dlc/shared.pak"), &noise(300 << 10, 2));
        put(src.join("german/voice.pak"), &noise(500 << 10, 22));
        put(src.join("polish/voice.pak"), &noise(400 << 10, 23));
    }

    #[test]
    fn the_parts_installed_are_the_picked_ones_else_what_steam_would_take() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        with_parts(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (m, _) = publish_parts(&src, &store);
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // A fresh install: the defaults, and the player's language.
        assert_eq!(parts_for(&m, None, None, "polish"), ids(&["dlc:10", "lang:polish"]));
        assert_eq!(parts_for(&m, None, None, ""), ids(&["dlc:10"]));
        // The player's word, less anything the release does not have.
        assert_eq!(parts_for(&m, Some(&ids(&["lang:german", "dlc:99"])), None, "polish"), ids(&["lang:german"]));
        assert!(parts_for(&m, Some(&[]), None, "polish").is_empty());
        // An update keeps the choice: an unticked DLC stays out, a DLC the old build did not have comes in.
        let had = ids(&["lang:german"]);
        assert_eq!(parts_for(&m, None, Some((&had, Some(&m))), "polish"), had);
        let mut before = (*m).clone();
        before.parts.remove(0);
        assert_eq!(parts_for(&m, None, Some((&had, Some(&before))), ""), ids(&["dlc:10", "lang:german"]));
        // An archive had everything in it.
        assert_eq!(parts_in_folder(&m, &src), ids(&["dlc:10", "lang:german", "lang:polish"]));
        std::fs::remove_file(src.join("german/voice.pak")).unwrap();
        assert_eq!(parts_in_folder(&m, &src), ids(&["dlc:10", "lang:polish"]));

        let shown = choices(&m, &ids(&["dlc:10"]));
        assert_eq!(shown[0].install_size, (700 << 10) + (300 << 10));
        assert!(shown[0].download_size > 700 << 10 && shown[0].download_size < 720 << 10, "what the base game brings is not counted: {}", shown[0].download_size);
        // With everything ticked the sums are the whole release's.
        let (size, download) = m.base_sizes();
        assert_eq!(size + shown.iter().map(|c| c.install_size).sum::<u64>(), m.install_size());
        assert_eq!(download + shown.iter().map(|c| c.download_size).sum::<u64>(), m.chunks.iter().map(|c| u64::from(c.sealed)).sum::<u64>());
        assert_eq!(shown.iter().map(|c| c.ticked).collect::<Vec<_>>(), [true, false, false]);
    }

    /// A separate add-on release moved to KDN, in a game whose own DLC and
    /// languages are ticked parts: installed, kept through a change of parts,
    /// updated from KDN, and out again with the game and its parts whole.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_moved_addon_lives_beside_ticked_parts() {
        let tmp = tempfile::tempdir().unwrap();
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let src = tmp.path().join("src");
        with_parts(&src);
        let (m, id) = publish_parts(&src, &store);
        // Its own files, one of the game's changed, one in the DLC part's folder.
        let (one, two) = (tmp.path().join("addon1"), tmp.path().join("addon2"));
        let (b, pack) = (noise(2 << 20, 3), noise(900 << 10, 51));
        put(one.join("bonus/pack.pak"), &pack);
        put(one.join("bonus/old.pak"), &noise(200 << 10, 52));
        put(one.join("data/b.pak"), &[b.clone(), noise(100 << 10, 53)].concat());
        put(one.join("dlc/extra.pak"), &noise(150 << 10, 54));
        put(one.join("bonus/shared.pak"), &noise(300 << 10, 2));
        put(two.join("bonus/shared.pak"), &noise(300 << 10, 2));
        put(two.join("bonus/pack.pak"), &[pack, noise(120 << 10, 55)].concat());
        put(two.join("data/b.pak"), &[b, noise(100 << 10, 53)].concat());
        put(two.join("dlc/extra.pak"), &noise(150 << 10, 54));
        let ((a1, a1_id), (a2, a2_id)) = (publish(&one, &store), publish(&two, &store));

        let l = line(&serve(store.root().to_path_buf(), Arc::default()).await, 0);
        let (dest, staging, addon_staging) = (tmp.path().join("Game"), tmp.path().join(".Game.installing"), tmp.path().join(".Game.31.installing"));
        let get = |m: Arc<Manifest>, id: String, to: PathBuf, files: Vec<u32>, local: LocalChunks| {
            let l = &l;
            async move {
                l.counters.received.store(0, Ordering::SeqCst);
                let i = Arc::new(start_or_resume(m, &id, &to, files, |_| Ok(())).unwrap());
                i.fill_from(&local, None, &|_| {}).unwrap();
                fetch_missing(i.clone(), l).await.unwrap();
                i.finish().unwrap();
                drop(i);
                l.counters.received.load(Ordering::SeqCst)
            }
        };
        let change = |had: &[String], want: &[String], addons: &[crate::addons::InstalledAddon]| {
            let game = LibraryGame { install_dir: dest.to_string_lossy().into_owned(), addons: addons.to_vec(), ..Default::default() };
            let theirs = addon_files(&game, &dest, &dest);
            let mut work = work_for_update(&m, had, &m, &dest, want, &|p| theirs.contains(&crate::release_files::key(p)));
            work.removed.retain(|p| !theirs.contains(&crate::release_files::key(p)));
            work
        };
        let swap = |removed: Vec<String>, list: &[crate::addons::InstalledAddon]| Swap { staging: staging.clone(), dest: dest.clone(), gone: removed.clone(), removed, backup: None, addons: Some((dest.clone(), list.to_vec())), mark: crate::put_in::Mark::none(), was: None }.run().unwrap().1;

        let (dlc, german) = (vec!["dlc:10".to_string()], vec!["lang:german".to_string()]);
        get(m.clone(), id.clone(), staging.clone(), m.files_of(&dlc), LocalChunks::default()).await;
        swap(Vec::new(), &[]);

        // The stored size of `new`'s chunks that none of `have` has.
        let missing = |new: &Manifest, have: &[&Manifest]| {
            let had: std::collections::HashSet<_> = have.iter().flat_map(|m| &m.chunks).map(|c| c.id).collect();
            assert!(new.chunks.iter().any(|c| had.contains(&c.id)), "something to copy");
            new.chunks.iter().filter(|c| !had.contains(&c.id)).map(|c| u64::from(c.sealed)).sum::<u64>()
        };

        // In, with what the game has already copied from it.
        let got = get(a1.clone(), a1_id, addon_staging.clone(), a1.files_of(&[]), LocalChunks::from_manifest(&m, &dest)).await;
        assert!(got.abs_diff(missing(&a1, &[&m])) < 4 << 10, "{got} bytes: the game's own chunks are not downloaded again");
        kryoto_depot::install::forget_progress(&addon_staging);
        let mut list = vec![crate::addons::put_in_for_test(&addon_staging, &dest, "Bonus", &[])];
        assert_eq!(list[0].replaced, ["data/b.pak"]);
        let is_there = |from: &Path| hashes(from).iter().all(|(rel, sha)| hashes(&dest).get(rel) == Some(sha));
        assert!(is_there(&one));

        // The DLC unticked, German ticked: only those move.
        let work = change(&dlc, &german, &list);
        assert_eq!(work.files.iter().map(|&f| m.files[f as usize].path.as_str()).collect::<Vec<_>>(), ["german/voice.pak"]);
        assert_eq!(work.removed, ["dlc/quest.pak", "dlc/shared.pak"]);
        get(m.clone(), id.clone(), staging.clone(), work.files, work.local).await;
        assert!(swap(work.removed, &list).is_empty(), "nothing of the add-on's is written over");
        assert!(is_there(&one) && dest.join("german/voice.pak").is_file() && !dest.join("dlc/quest.pak").exists());

        // Its next build: the changed end only, and what it dropped goes.
        let mut local = LocalChunks::from_manifest(&a1, &dest);
        local.merge(LocalChunks::from_manifest(&m, &dest));
        let got = get(a2.clone(), a2_id, addon_staging.clone(), a2.files_of(&[]), local).await;
        assert!(got.abs_diff(missing(&a2, &[&a1, &m])) < 4 << 10, "{got} bytes for the update");
        kryoto_depot::install::forget_progress(&addon_staging);
        list = vec![crate::addons::put_in_for_test(&addon_staging, &dest, "Bonus", &list)];
        assert!(is_there(&two) && !dest.join("bonus/old.pak").exists());
        assert_eq!(list[0].replaced, ["data/b.pak"], "the game's original is still the one kept");
        assert!(dest.join("german/voice.pak").is_file());

        // The DLC back, then the add-on out: the game with both parts, byte for byte.
        let both = [dlc, german.clone()].concat();
        let work = change(&german, &both, &list);
        get(m.clone(), id, staging.clone(), work.files, work.local).await;
        assert!(swap(work.removed, &list).is_empty() && is_there(&two));
        crate::addons::remove_for_test(&dest, list.remove(0));
        let mut whole = hashes(&src);
        whole.retain(|rel, _| !rel.starts_with("polish/"));
        assert_eq!(hashes(&dest), whole);
    }

    /// A game update beneath add-ons that lie over it (an Online add-on, a DLC
    /// that replaces files): theirs stay in the game, the new build's are what
    /// Remove puts back, and Undo has the old build's there again.
    #[test]
    fn a_game_update_goes_under_its_addons() {
        type Files<'a> = &'a [(&'a str, &'a str)];
        let write = |root: &Path, files: Files| files.iter().for_each(|(rel, text)| put(root.join(rel), text.as_bytes()));
        for removed_first in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let (dest, staging) = (tmp.path().join("Game"), tmp.path().join(".Game.installing"));
            let read = |rel: &str| std::fs::read_to_string(dest.join(rel)).ok();
            let old: Files = &[("api.dll", "api 1"), ("a.pak", "a 1"), ("gone.pak", "gone 1"), ("plain.pak", "plain 1")];
            let new: Files = &[("api.dll", "api 2"), ("a.pak", "a 2"), ("fresh.pak", "fresh 2"), ("plain.pak", "plain 2")];
            write(&dest, old);
            let add = |label: &str, files: Files, list: &[crate::addons::InstalledAddon]| {
                let from = tmp.path().join(".Game.9.installing");
                write(&from, files);
                crate::addons::put_in_for_test(&from, &dest, label, list)
            };
            let mut list = vec![add("DLC", &[("a.pak", "a dlc"), ("api.dll", "api dlc"), ("gone.pak", "gone dlc"), ("fresh.pak", "fresh dlc")], &[])];
            list.push(add("Online", &[("api.dll", "api online")], &list));

            write(&staging, new);
            let backup = Backup {
                root: tmp.path().join("backups"),
                data: tmp.path().join("data"),
                slug: "game".into(),
                title: "Game".into(),
                from_version: None,
                to_version: None,
                from_manifest: None,
                before: None,
                from_parts: None,
            };
            let swap = Swap { staging: staging.clone(), dest: dest.clone(), removed: Vec::new(), gone: vec!["gone.pak".into()], backup: Some(backup), addons: Some((dest.clone(), list)), mark: crate::put_in::Mark::none(), was: None };
            let (journal, over, mut list) = swap.run().unwrap();
            assert!(over.is_empty() && !staging.with_extension("under").exists());
            std::fs::remove_dir_all(&staging).unwrap();
            let now = ["api.dll", "a.pak", "gone.pak", "fresh.pak", "plain.pak"].map(|f| read(f).unwrap());
            assert_eq!(now, ["api online", "a dlc", "gone dlc", "fresh dlc", "plain 2"]);
            assert_eq!(list[0].replaced, ["a.pak", "api.dll", "fresh.pak"]);
            let mut journal = crate::game_update::Journal::load(Path::new(&journal.unwrap().dir)).unwrap();

            let is = |files: Files| {
                let want: std::collections::BTreeMap<String, String> = files.iter().map(|(r, t)| (r.to_string(), hex::encode(kryoto_depot::id::sha256(t.as_bytes())))).collect();
                assert_eq!(hashes(&dest), want);
            };
            let undo = |list: &mut Vec<crate::addons::InstalledAddon>, journal: &mut crate::game_update::Journal| {
                crate::game_update::restore(journal).unwrap();
                crate::addons::put_back_under(list, &dest, journal);
            };
            if removed_first {
                // Both out: the new build whole. Then Undo: the old one.
                while let Some(top) = list.pop() {
                    crate::addons::remove_for_test(&dest, top);
                }
                is(new);
                undo(&mut list, &mut journal);
            } else {
                undo(&mut list, &mut journal);
                assert_eq!(["api.dll", "gone.pak", "fresh.pak", "plain.pak"].map(|f| read(f).unwrap()), ["api online", "gone dlc", "fresh dlc", "plain 1"]);
                while let Some(top) = list.pop() {
                    crate::addons::remove_for_test(&dest, top);
                }
            }
            is(old);
        }
    }

    /// Ticking a language and unticking a DLC on the same build: only the
    /// language comes over the line, only the DLC's files go, and Undo brings
    /// the DLC back.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn other_parts_fetch_and_remove_only_themselves() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        with_parts(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (m, id) = publish_parts(&src, &store);
        let base = serve(store.root().to_path_buf(), Arc::default()).await;
        let (dest, staging) = (tmp.path().join("Game"), tmp.path().join(".Game.installing"));
        let l = line(&base, 0);
        let had = vec!["dlc:10".to_string()];
        let first = Arc::new(Install::begin(m.clone(), &id, &staging, m.files_of(&had)).unwrap());
        fetch_missing(first.clone(), &l).await.unwrap();
        first.finish().unwrap();
        drop(first);
        let swap = |removed: Vec<String>, backup| Swap { staging: staging.clone(), dest: dest.clone(), gone: removed.clone(), removed, backup, addons: None, mark: crate::put_in::Mark::none(), was: None };
        swap(Vec::new(), None).run().unwrap();
        assert!(dest.join("dlc/quest.pak").is_file() && !dest.join("german").exists());
        put(dest.join("dlc/mine.txt"), b"mine");
        let before = hashes(&dest);

        let want = vec!["lang:german".to_string()];
        let work = work_for_update(&m, &had, &m, &dest, &want, &|_| false);
        assert_eq!(work.files.iter().map(|&f| m.files[f as usize].path.as_str()).collect::<Vec<_>>(), ["german/voice.pak"]);
        assert_eq!(work.removed, ["dlc/quest.pak", "dlc/shared.pak"]);
        l.counters.received.store(0, Ordering::SeqCst);
        let update = Arc::new(Install::begin(m.clone(), &id, &staging, work.files).unwrap());
        fetch_missing(update.clone(), &l).await.unwrap();
        update.finish().unwrap();
        drop(update);
        assert!(l.counters.received.load(Ordering::SeqCst) < 520 << 10, "only the language is downloaded");
        let backup = Backup {
            root: tmp.path().join("backups"),
            data: tmp.path().join("data"),
            slug: "game".into(),
            title: "Game".into(),
            from_version: Some("1".into()),
            to_version: Some("1".into()),
            from_manifest: Some(id.clone()),
            before: None,
            from_parts: Some(had.clone()),
        };
        let (journal, ..) = swap(work.removed, Some(backup)).run().unwrap();
        assert!(dest.join("german/voice.pak").is_file() && !dest.join("dlc/quest.pak").exists());
        assert!(dest.join("dlc/mine.txt").is_file(), "the player's own file stays");
        assert!(dest.join("data/a.pak").is_file(), "the base game keeps the bytes the DLC shared");
        let mut journal = crate::game_update::Journal::load(Path::new(&journal.unwrap().dir)).unwrap();
        assert_eq!(journal.from_parts.as_ref(), Some(&had));
        crate::game_update::restore(&mut journal).unwrap();
        assert_eq!(hashes(&dest), before);

        // Only unticking: nothing to fetch, and the folder is still right.
        let work = work_for_update(&m, &had, &m, &dest, &[], &|_| false);
        assert!(work.files.is_empty());
        let nothing = Arc::new(Install::begin(m.clone(), &id, &staging, work.files).unwrap());
        fetch_missing(nothing.clone(), &l).await.unwrap();
        nothing.finish().unwrap();
        drop(nothing);
        swap(work.removed, None).run().unwrap();
        assert!(!dest.join("dlc/quest.pak").exists() && downloads::staged_files(&staging).iter().all(|f| downloads::STAYS.contains(&f.as_str())));
    }

    /// The game was moved, put back a build or uninstalled while its update
    /// downloaded: the update, which is only part of a game, does not go there.
    #[test]
    fn an_update_goes_only_into_the_build_it_was_made_for() {
        let was = Path::new("lib/Game");
        let game = |manifest: &str, parts: &[&str]| LibraryGame { id: "game".into(), version: Some(manifest.into()), kdn_manifest: Some(manifest.into()), kdn_parts: parts.iter().map(|p| p.to_string()).collect(), ..Default::default() };
        let then = game("one", &["dlc:1"]);
        let into = |now: Option<&LibraryGame>, is_in: &str| goes_into(Some(&then), now, was, PathBuf::from(is_in));
        assert_eq!(into(Some(&then), "lib/Game"), Ok(was.to_path_buf()));
        // Rename folder: where it is now. An add-on since: no matter, it is read again.
        let addon = LibraryGame { addons: vec![Default::default()], ..then.clone() };
        assert_eq!(into(Some(&addon), "lib/Game Two"), Ok(PathBuf::from("lib/Game Two")));
        assert_eq!(into(Some(&then), "other/Game"), Err(Changed::Folder));
        for now in [None, Some(&game("two", &["dlc:1"])), Some(&game("one", &[]))] {
            assert_eq!(into(now, "lib/Game"), Err(Changed::Game));
        }
        // New to this PC, and still; or installed some other way meanwhile.
        assert_eq!(goes_into(None, None, was, PathBuf::from("lib/Game")), Ok(was.to_path_buf()));
        assert_eq!(goes_into(None, Some(&then), was, PathBuf::from("lib/Game")), Err(Changed::Game));
    }

    /// A backup that cannot be made stops the update before the game is
    /// touched, and Retry carries on with what was downloaded.
    #[test]
    fn a_backup_that_fails_keeps_the_download() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (m, id) = publish(&src, &store);
        let (dest, staging) = (tmp.path().join("Game"), tmp.path().join(".Game.installing"));
        put(dest.join("Game.exe"), b"the old build");
        drop(start_or_resume(m.clone(), &id, &staging, m.files_of(&[]), |_| Ok(())).unwrap());
        assert!(Install::resumes(&m, &id, &staging, &m.files_of(&[])));
        // A file where the backup folder should be.
        put(tmp.path().join("backups"), b"");
        let backup = Backup {
            root: tmp.path().join("backups"),
            data: tmp.path().join("data"),
            slug: "game".into(),
            title: "Game".into(),
            from_version: None,
            to_version: None,
            from_manifest: None,
            before: None,
            from_parts: None,
        };
        let swap = Swap { staging: staging.clone(), dest: dest.clone(), removed: Vec::new(), gone: Vec::new(), backup: Some(backup), addons: None, mark: crate::put_in::Mark::none(), was: None };
        assert!(swap.run().is_err());
        assert_eq!(std::fs::read(dest.join("Game.exe")).unwrap(), b"the old build");
        assert!(Install::resumes(&m, &id, &staging, &m.files_of(&[])), "the download is kept");
    }

    /// A full disk is told at the start and leaves nothing behind; what
    /// another build left half done does not count against the new one.
    #[test]
    fn a_full_disk_leaves_nothing_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (m, id) = publish(&src, &store);
        let staging = tmp.path().join(".Game.installing");
        let files = m.files_of(&[]);
        put(staging.join("old/half.bin"), b"another build's");
        let e = start_or_resume(m.clone(), &id, &staging, files.clone(), |bytes| {
            assert!(!staging.exists(), "the leftovers are gone before the room is counted");
            assert_eq!(bytes, m.install_size());
            Err("Not enough space".into())
        });
        assert_eq!(e.err().as_deref(), Some("Not enough space"));
        assert!(!staging.exists());
        // The disk itself says no: more than any disk here has.
        let mut huge = (*m).clone();
        huge.files[0].size = 12 << 40;
        assert!(start_or_resume(Arc::new(huge), &id, &staging, files.clone(), |_| Ok(())).is_err());
        assert!(!staging.exists(), "the room it had taken is given back");
        // Begun, then taken up again without asking for the room twice.
        drop(start_or_resume(m.clone(), &id, &staging, files.clone(), |_| Ok(())).unwrap());
        start_or_resume(m, &id, &staging, files, |_| panic!("its room is taken already")).unwrap();
    }

    /// An update over an installed game: only the changes come over the line,
    /// the player's files stay, dropped ones go, and Undo brings all of it back.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn an_update_fetches_the_changes_and_undo_takes_it_back() {
        let tmp = tempfile::tempdir().unwrap();
        let (v1, v2) = (tmp.path().join("v1"), tmp.path().join("v2"));
        sample_game(&v1);
        sample_game(&v2);
        let mut exe = noise(6 << 20, 1);
        exe[3 << 20..(3 << 20) + 100].fill(9);
        put(v2.join("Game.exe"), &exe);
        put(v2.join("data/new.pak"), &noise(1 << 20, 9));
        std::fs::remove_file(v2.join("data/b.pak")).unwrap();
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let ((old, old_id), (new, new_id)) = (publish(&v1, &store), publish(&v2, &store));
        let base = serve(store.root().to_path_buf(), Arc::default()).await;
        let l = line(&base, 0);
        let (dest, staging) = (tmp.path().join("Game"), tmp.path().join(".Game.installing"));

        let all: Vec<u32> = (0..old.files.len() as u32).collect();
        let first = Arc::new(Install::begin(old.clone(), &old_id, &staging, all).unwrap());
        fetch_missing(first.clone(), &l).await.unwrap();
        first.finish().unwrap();
        drop(first);
        let swap = |removed: Vec<String>, backup| Swap { staging: staging.clone(), dest: dest.clone(), gone: removed.clone(), removed, backup, addons: None, mark: crate::put_in::Mark::none(), was: None };
        swap(Vec::new(), None).run().unwrap();
        assert_eq!(hashes(&dest), hashes(&v1));
        put(dest.join("saves/mine.sav"), b"mine");
        // Lost since: comes back with the update although it did not change.
        std::fs::remove_file(dest.join("scripts/s7.txt")).unwrap();
        let before = hashes(&dest);

        let work = work_for_update(&old, &[], &new, &dest, &[], &|_| false);
        let mut paths: Vec<&str> = work.files.iter().map(|&f| new.files[f as usize].path.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(paths, ["Game.exe", "data/new.pak", "scripts/s7.txt"]);
        assert_eq!(work.removed, ["data/b.pak"]);
        let update = Arc::new(Install::begin(new.clone(), &new_id, &staging, work.files).unwrap());
        update.fill_from(&work.local, None, &|_| {}).unwrap();
        l.counters.received.store(0, Ordering::SeqCst);
        fetch_missing(update.clone(), &l).await.unwrap();
        update.finish().unwrap();
        drop(update);
        assert!(l.counters.received.load(Ordering::SeqCst) < 6 << 20, "a changed 100 bytes is not a whole new exe");
        assert_eq!(hashes(&dest), before, "the game is untouched until the swap");

        // The dropped file, as the old build has it, then changed by the player
        // (its size the same), then deleted by them.
        let mine = || changed_here(&old, &dest, &work.removed);
        let released = std::fs::read(dest.join("data/b.pak")).unwrap();
        assert!(mine().is_empty());
        let mut edited = released.clone();
        edited[7] ^= 1;
        put(dest.join("data/b.pak"), &edited);
        assert!(mine().contains("data/b.pak"));
        std::fs::remove_file(dest.join("data/b.pak")).unwrap();
        assert!(mine().is_empty());
        put(dest.join("data/b.pak"), &released);

        let backup = Backup {
            root: tmp.path().join("backups"),
            data: tmp.path().join("data"),
            slug: "game".into(),
            title: "Game".into(),
            from_version: Some("1".into()),
            to_version: Some("2".into()),
            from_manifest: Some(old_id.clone()),
            before: Some(crate::game_update::Before { build_sha: Some("archive-sha".into()), ..Default::default() }),
            from_parts: None,
        };
        let (journal, ..) = swap(work.removed, Some(backup)).run().unwrap();
        let mut want = hashes(&v2);
        want.insert("saves/mine.sav".into(), hex::encode(kryoto_depot::id::sha256(b"mine")));
        assert_eq!(hashes(&dest), want);
        assert!(!dest.join(kryoto_depot::install::PROGRESS_FILE).exists());
        // As the next start or Undo reads it.
        let mut journal = crate::game_update::Journal::load(Path::new(&journal.unwrap().dir)).unwrap();
        assert_eq!(journal.from_manifest.as_deref(), Some(old_id.as_str()));
        assert_eq!(journal.before.as_ref().and_then(|b| b.build_sha.as_deref()), Some("archive-sha"), "an archive's build is kept for Undo");
        crate::game_update::restore(&mut journal).unwrap();
        assert_eq!(hashes(&dest), before);
    }

    /// A path that was a file is a folder in the new build, and the reverse:
    /// what the build drops there makes room first, and Undo makes room back.
    #[test]
    fn a_file_becomes_a_folder_and_a_folder_a_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (dest, staging) = (tmp.path().join("Game"), tmp.path().join(".Game.installing"));
        put(dest.join("Game.exe"), b"one");
        put(dest.join("saves/mine.sav"), b"mine");
        put(dest.join("mods"), b"a file");
        put(dest.join("lang/deep/en.txt"), b"in a folder");
        let before = hashes(&dest);
        put(staging.join("Game.exe"), b"two");
        put(staging.join("mods/base/a.pak"), b"in a folder now");
        put(staging.join("lang"), b"a file now");
        let mut want = hashes(&staging);
        want.insert("saves/mine.sav".into(), hex::encode(kryoto_depot::id::sha256(b"mine")));
        let removed = vec!["lang/deep/en.txt".to_string(), "mods".to_string()];
        let backup = Backup {
            root: tmp.path().join("backups"),
            data: tmp.path().join("data"),
            slug: "game".into(),
            title: "Game".into(),
            from_version: None,
            to_version: None,
            from_manifest: None,
            before: None,
            from_parts: None,
        };
        let (journal, ..) = Swap { staging, dest: dest.clone(), gone: removed.clone(), removed, backup: Some(backup), addons: None, mark: crate::put_in::Mark::none(), was: None }.run().unwrap();
        assert_eq!(hashes(&dest), want);
        crate::game_update::restore(&mut journal.unwrap()).unwrap();
        assert_eq!(hashes(&dest), before);
    }

    /// An update cut off while its files went in, with no backup folder: the same
    /// build is finished from what is on this PC, another build comes out whole.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_update_cut_off_halfway_is_finished() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = |name: &str| tmp.path().join(name);
        for v in ["v1", "v2", "v3"] {
            sample_game(&dir(v));
        }
        let exe = |v: &str, seed| {
            let mut exe = noise(6 << 20, 1);
            exe[3 << 20..(3 << 20) + 100].fill(seed);
            put(dir(v).join("Game.exe"), &exe);
        };
        exe("v2", 9);
        put(dir("v2").join("data/new.pak"), &noise(1 << 20, 9));
        put(dir("v2").join("scripts/s7.txt"), b"changed in 2 only");
        std::fs::remove_file(dir("v2").join("data/b.pak")).unwrap();
        exe("v3", 5);
        let store = FolderStore::new(dir("store")).unwrap();
        let ((old, _), (new, new_id), (third, third_id)) = (publish(&dir("v1"), &store), publish(&dir("v2"), &store), publish(&dir("v3"), &store));
        let base = serve(store.root().to_path_buf(), Arc::default()).await;
        let l = line(&base, 0);
        let received = || l.counters.received.swap(0, Ordering::SeqCst);
        let (dest, staging) = (dir("Game"), dir(".Game.installing"));
        let marked = Arc::new(Mutex::new(Vec::<bool>::new()));
        let mark = |stood| {
            let marked = marked.clone();
            crate::put_in::Mark::told(stood, move |on| marked.lock().unwrap().push(on))
        };
        let swap = |removed: &[String], stood| Swap { staging: staging.clone(), dest: dest.clone(), gone: removed.to_vec(), removed: removed.to_vec(), backup: None, addons: None, mark: mark(stood), was: None };
        let fetch = |m: Arc<Manifest>, id: String, work: &Work| {
            let install = Arc::new(start_or_resume(m, &id, &staging, work.files.clone(), |_| Ok(())).unwrap());
            install.fill_from(&work.local, None, &|_| {}).unwrap();
            let l = &l;
            async move {
                fetch_missing(install.clone(), l).await.unwrap();
                install.finish().unwrap();
            }
        };
        // Half of build 2 in build 1: something holds the folder's last file.
        let cut_off = || {
            let _ = std::fs::remove_dir_all(&dest);
            let _ = std::fs::remove_dir_all(&staging);
            for f in walkdir::WalkDir::new(dir("v1")).into_iter().flatten().filter(|e| e.file_type().is_file()) {
                put(dest.join(f.path().strip_prefix(dir("v1")).unwrap()), &std::fs::read(f.path()).unwrap());
            }
            work_for_update(&old, &[], &new, &dest, &[], &|_| false)
        };
        let block = |on: bool| {
            let file = dest.join("scripts/s7.txt");
            if on {
                std::fs::remove_file(&file).unwrap();
                put(file.join("in-the-way"), b"");
            } else {
                std::fs::remove_dir_all(&file).unwrap();
            }
        };
        let half = put_in_name(&new_id, &[]);

        let work = cut_off();
        fetch(new.clone(), new_id.clone(), &work).await;
        block(true);
        assert!(swap(&work.removed, false).run().is_err());
        block(false);
        if cfg!(windows) {
            // In the order Windows lists a folder: data, Game.exe, then scripts.
            assert_eq!(*marked.lock().unwrap(), [true], "marked, and still marked");
            assert!(dest.join("data/new.pak").is_file() && !staging.join("Game.exe").exists() && dest.join("data/b.pak").is_file());
        }

        // The power cut also lost a piece of a file that had gone in.
        received();
        let mut lost = std::fs::read(dest.join("data/new.pak")).unwrap();
        lost[..4096].fill(0);
        std::fs::write(dest.join("data/new.pak"), lost).unwrap();
        let mut before = Some(work_for_update(&old, &[], &new, &dest, &[], &|_| false));
        let work = rest_of_half(&half, &new, &new_id, &[], &staging, &dest, &mut before).expect("the rest is still there");
        fetch(new.clone(), new_id.clone(), &work).await;
        let again = received();
        // One piece of 1 MB, and the few bytes it is wrapped in.
        assert!((1..=(1 << 20) + 1024).contains(&again), "only the lost piece is fetched again, not {again}");
        swap(&work.removed, true).run().unwrap();
        assert_eq!(hashes(&dest), hashes(&dir("v2")));

        // Cut off again, and kryo.to has build 3 by now: s7.txt is in 1 and 3
        // alike, so the installed build's list would have left build 2's there.
        let work = cut_off();
        fetch(new.clone(), new_id.clone(), &work).await;
        swap(&[], false).run().unwrap();
        std::fs::remove_dir_all(&staging).unwrap();
        let update = work_for_update(&old, &[], &third, &dest, &[], &|_| false);
        let s7 = third.files.iter().position(|f| f.path == "scripts/s7.txt").unwrap() as u32;
        let mut before = Some(update);
        assert!(rest_of_half(&half, &third, &third_id, &[], &staging, &dest, &mut before).is_none());
        let work = work_over_folder(&third, &dest, &[], &[], before, None, &|_| {}).unwrap();
        assert!(work.files.contains(&s7));
        fetch(third.clone(), third_id.clone(), &work).await;
        swap(&work.removed, true).run().unwrap();
        let mut now = hashes(&dest);
        // Not build 3's and maybe the player's: left alone.
        now.remove("data/new.pak");
        assert_eq!(now, hashes(&dir("v3")));
    }

    /* ── Kryoto Nodes: stand-in nodes over pinned TLS ─────────── */

    /// A self-signed P-256 certificate and its key, made with openssl for these
    /// tests only (`openssl req -x509 -newkey ec ...`); its SPKI SHA-256 is NODE_PIN.
    const NODE_CERT: &str = "MIIBcTCCARagAwIBAgIUCAZrbz0cIEm3GpZMnZ42K8juWrQwCgYIKoZIzj0EAwIwHjEcMBoGA1UEAwwTa3J5b3RvLW5vZGUtc3RhbmRpbjAeFw0yNjEyMjYyMzQ5MjRaFw0zNjEyMjMyMzQ5MjRaMB4xHDAaBgNVBAMME2tyeW90by1ub2RlLXN0YW5kaW4wWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAS7M8YP64HDgK+6v+1iwc/ihgvuJhx1tZRCYSofYHzfNi/lFYj92K8b4tUcuGFFpNJ31iAlGGb+W6p/3C07WQd+ozIwMDAdBgNVHQ4EFgQUeG/3DCR1e2Rp/DcbjAbrc/9lhHYwDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNJADBGAiEA6Hy6Zd3gQbB3ueddmnKy3LF7Uwkhl1BErbCBkqFcKH8CIQCeH3TJPfxWOpxkE6zzvGOwXY/FezpkfJYbN603YJahFg==";
    const NODE_KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg/Adzh6JDzcNldwgE7bWZPZbza2UuvQs8nBETy/n+f/ihRANCAAS7M8YP64HDgK+6v+1iwc/ihgvuJhx1tZRCYSofYHzfNi/lFYj92K8b4tUcuGFFpNJ31iAlGGb+W6p/3C07WQd+";
    const NODE_PIN: &str = "22dd05359f9b46db97f0044d1f2cee4624e98b22d9aaf58b5ea45facd94d9f10";

    #[derive(Clone, Copy, PartialEq)]
    enum NodeAct {
        /// Every object, rightly.
        Good,
        /// 404 for everything: its copy is missing.
        Missing,
        /// A byte of every answer flipped.
        Damaged,
    }

    /// A stand-in Kryoto Node: HTTPS with the self-signed certificate,
    /// `GET /o/<key>` with ranges from the store folder, a pass required.
    fn serve_node(root: PathBuf, act: NodeAct, asked: Arc<AtomicU64>) -> String {
        use base64::Engine as _;
        use std::io::{Read, Write};
        let b64 = base64::engine::general_purpose::STANDARD;
        let cert = rustls::pki_types::CertificateDer::from(b64.decode(NODE_CERT).unwrap());
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(b64.decode(NODE_KEY).unwrap().into());
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![cert], key)
                .unwrap(),
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for socket in listener.incoming().flatten() {
                let (config, root, asked) = (config.clone(), root.clone(), asked.clone());
                std::thread::spawn(move || {
                    let conn = rustls::ServerConnection::new(config).unwrap();
                    let mut tls = rustls::StreamOwned::new(conn, socket);
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        if tls.read(&mut byte).unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    asked.fetch_add(1, Ordering::SeqCst);
                    let head = String::from_utf8(head).unwrap();
                    let header = |name: &str| head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_string()));
                    let say = |status: &str| format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                    let path = head.split(' ').nth(1).unwrap_or("").to_string();
                    let pass_ok = header("authorization").and_then(|h| kryoto_depot::nodes::Pass::from_header(&h)).is_some();
                    let answer: Vec<u8> = match (path.strip_prefix("/o/"), pass_ok, act) {
                        (_, false, _) => say("401 Unauthorized").into_bytes(),
                        (Some(_), _, NodeAct::Missing) | (None, _, _) => say("404 Not Found").into_bytes(),
                        (Some(key), true, _) => match std::fs::read(key.split('/').fold(root, |p, k| p.join(k))) {
                            Err(_) => say("404 Not Found").into_bytes(),
                            Ok(bytes) => {
                                let range = header("range").unwrap();
                                let (a, b) = range.trim_start_matches("bytes=").split_once('-').unwrap();
                                let (a, b) = (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap().min(bytes.len() - 1));
                                let mut body = bytes[a..=b].to_vec();
                                if act == NodeAct::Damaged {
                                    let mid = body.len() / 2;
                                    body[mid] ^= 0xff;
                                }
                                let mut out = format!("HTTP/1.1 206 Partial Content\r\ncontent-length: {}\r\ncontent-range: bytes {a}-{b}/{}\r\nconnection: close\r\n\r\n", body.len(), bytes.len()).into_bytes();
                                out.extend_from_slice(&body);
                                out
                            }
                        },
                    };
                    let _ = tls.write_all(&answer);
                    let _ = tls.flush();
                    tls.conn.send_close_notify();
                    let _ = tls.flush();
                });
            }
        });
        format!("https://127.0.0.1:{}", addr.port())
    }

    /// A directory signed with the development keys naming these nodes
    /// (seed byte, address, pin), and the nodes as a download source.
    fn nodes_of(list: &[(u8, &str, [u8; 32])]) -> Arc<crate::nodes::source::NodeSource> {
        use kryoto_depot::nodes::{build as nb, public_key_of, SignedDirectory, DEV_DIRECTORY_SEED, DEV_ROOT_SEED};
        let now = crate::nodes::now();
        let certs = list.iter().map(|(n, url, pin)| nb::node_cert(&DEV_DIRECTORY_SEED, &public_key_of(&[*n; 32]).unwrap(), url, pin, 500.0, 8, now + 86_400)).collect();
        let signed = SignedDirectory {
            directory: nb::directory(&DEV_DIRECTORY_SEED, 1, now - 10, certs, vec![], None),
            delegation: nb::delegation(&DEV_ROOT_SEED, &public_key_of(&DEV_DIRECTORY_SEED).unwrap(), now - 100, now + 86_400),
            delegations: vec![],
        };
        let checked = signed.check(&crate::nodes::roots(), now).expect("a debug build takes the development root");
        assert_eq!(checked.nodes.len(), list.len());
        let pass = nb::pass(&DEV_DIRECTORY_SEED, &[3; 32], now + 3600);
        crate::nodes::source::NodeSource::new(Arc::new(crate::nodes::directory::Held { checked, from: "test".into() }), Some(kryoto_depot::nodes::Pass::header(&pass)))
    }

    fn node_id(n: u8) -> String {
        hex::encode(kryoto_depot::nodes::public_key_of(&[n; 32]).unwrap())
    }

    #[test]
    fn the_stand_in_certificate_is_pinned() {
        use base64::Engine as _;
        let der = rustls::pki_types::CertificateDer::from(base64::engine::general_purpose::STANDARD.decode(NODE_CERT).unwrap());
        assert_eq!(crate::nodes::tls::spki_sha256(&der).map(hex::encode).as_deref(), Some(NODE_PIN));
    }

    /// Kryo.to down: every object from the nodes alone. One holder's copy is
    /// missing (404), so the next holder sends it; every chunk checked.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn installs_from_nodes_alone_past_a_missing_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (manifest, mid) = publish(&src, &store);
        let pin = kryoto_depot::nodes::key_from_hex(NODE_PIN).unwrap();
        let (good_asked, missing_asked) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let good = serve_node(store.root().to_path_buf(), NodeAct::Good, good_asked.clone());
        let missing = serve_node(store.root().to_path_buf(), NodeAct::Missing, missing_asked.clone());
        let nodes = nodes_of(&[(201, &good, pin), (202, &missing, pin)]);
        let dest = tmp.path().join(".Game.installing");
        let install = Arc::new(Install::begin(manifest.clone(), &mid, &dest, (0..manifest.files.len() as u32).collect()).unwrap());
        // No Mocha at all: no store, no links.
        let mut l = line("", 0);
        l.nodes = Some(nodes.clone());
        fetch_missing(install.clone(), &l).await.unwrap();
        install.finish().unwrap();
        assert_eq!(hashes(&dest), hashes(&src));
        let served = nodes.served_by();
        assert_eq!(served.get(&node_id(201)).copied(), Some(manifest.download_size()), "the receipts name what the good node sent");
        assert!(!served.contains_key(&node_id(202)));
        assert!(good_asked.load(Ordering::SeqCst) > 0);
        assert!(nodes.damaged_by().is_empty());
    }

    /// A node that sends damaged data is passed over and reported; Mocha
    /// sends what no node did. A node whose TLS key is not its pin is never used.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn damaged_or_unpinned_nodes_fall_back_to_mocha() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (manifest, mid) = publish(&src, &store);
        let pin = kryoto_depot::nodes::key_from_hex(NODE_PIN).unwrap();
        let (bad_asked, other_asked) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let damaged = serve_node(store.root().to_path_buf(), NodeAct::Damaged, bad_asked.clone());
        // The right bytes, but a pin that is not its key: the handshake fails.
        let unpinned = serve_node(store.root().to_path_buf(), NodeAct::Good, other_asked.clone());
        let nodes = nodes_of(&[(211, &damaged, pin), (212, &unpinned, [5; 32])]);
        let faults = Arc::new(Faults::default());
        let base = serve(store.root().to_path_buf(), faults.clone()).await;
        let dest = tmp.path().join(".Game.installing");
        let install = Arc::new(Install::begin(manifest.clone(), &mid, &dest, (0..manifest.files.len() as u32).collect()).unwrap());
        let mut l = line(&base, 0);
        l.nodes = Some(nodes.clone());
        fetch_missing(install.clone(), &l).await.unwrap();
        install.finish().unwrap();
        assert_eq!(hashes(&dest), hashes(&src));
        assert!(nodes.damaged_by().contains(&node_id(211)), "the damaged node is reported");
        assert!(crate::nodes::source::is_dropped(&node_id(211)));
        assert_eq!(other_asked.load(Ordering::SeqCst), 0, "no request reached a node whose key is not its pin");
        assert!(faults.requests.load(Ordering::SeqCst) > 0, "Mocha sent the rest");
        // Nothing damaged was counted as served.
        assert!(nodes.served_by().get(&node_id(211)).copied().unwrap_or(0) < manifest.download_size());
    }

    /// What a stand-in signer was asked: the Authorization header and the keys.
    type SignerSeen = Arc<Mutex<Vec<(Option<String>, Vec<String>)>>>;

    /// A stand-in for `POST /nodes/sign` (dl.kryo.to's or the Worker's):
    /// answers `status`; on 200 links every key to `base` with `?sig=<sig>`,
    /// except those in `refuse`, which it names in `failed`.
    async fn serve_signer(status: u16, base: String, sig: String, refuse: Vec<String>, seen: SignerSeen) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (base, sig, refuse, seen) = (base.clone(), sig.clone(), refuse.clone(), seen.clone());
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    while !head.ends_with(b"\r\n\r\n") {
                        match socket.read_u8().await {
                            Ok(b) => head.push(b),
                            Err(_) => return,
                        }
                    }
                    let head = String::from_utf8(head).unwrap();
                    let header = |name: &str| head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_string()));
                    let mut body = vec![0u8; header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0)];
                    socket.read_exact(&mut body).await.unwrap();
                    let keys: Vec<String> = serde_json::from_slice::<serde_json::Value>(&body).ok().and_then(|v| serde_json::from_value(v["keys"].clone()).ok()).unwrap_or_default();
                    seen.lock().unwrap().push((header("authorization"), keys.clone()));
                    let answer = match status {
                        200 => {
                            let (failed, signed): (Vec<String>, Vec<String>) = keys.into_iter().partition(|k| refuse.contains(k));
                            let links: HashMap<String, String> = signed.into_iter().map(|k| (k.clone(), format!("{base}{k}?sig={sig}"))).collect();
                            serde_json::json!({ "links": links, "failed": failed })
                        }
                        403 => serde_json::json!({ "error": "pass", "message": "This pass is not taken here." }),
                        _ => serde_json::json!({ "error": "busy", "retry_after": 5 }),
                    }
                    .to_string();
                    let reason = match status {
                        200 => "OK",
                        403 => "Forbidden",
                        _ => "Service Unavailable",
                    };
                    let _ = socket.write_all(format!("HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}", answer.len()).as_bytes()).await;
                });
            }
        });
        format!("http://{addr}/nodes/sign")
    }

    /// kryo.to cannot sign and no node sends a piece: the directory's
    /// signers are asked in order with the pass, and Mocha sends the rest by
    /// their links (CONTRACT.md 23, 24).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn the_signers_link_mocha_after_every_node_failed() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        sample_game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let (manifest, mid) = publish(&src, &store);
        let faults = Arc::new(Faults { signed: Mutex::new("by-signer".into()), ..Default::default() });
        let base = serve(store.root().to_path_buf(), faults.clone()).await;
        // The only node sends damaged bytes.
        let asked = Arc::new(AtomicU64::new(0));
        let damaged = serve_node(store.root().to_path_buf(), NodeAct::Damaged, asked.clone());
        let nodes = nodes_of(&[(221, &damaged, kryoto_depot::nodes::key_from_hex(NODE_PIN).unwrap())]);
        // dl.kryo.to is busy; the Worker signs.
        let (busy_seen, worker_seen): (SignerSeen, SignerSeen) = Default::default();
        let busy = serve_signer(503, base.clone(), "by-signer".into(), vec![], busy_seen.clone()).await;
        let worker = serve_signer(200, base.clone(), "by-signer".into(), vec![], worker_seen.clone()).await;
        let pass = kryoto_depot::nodes::Pass::header(&kryoto_depot::nodes::build::pass(&kryoto_depot::nodes::DEV_DIRECTORY_SEED, &[3; 32], crate::nodes::now() + 3600));
        let signers = vec![busy.clone(), worker.clone()];
        let ask: Ask = {
            let (signers, pass) = (signers.clone(), pass.clone());
            Box::new(move |keys| {
                let (signers, pass) = (signers.clone(), pass.clone());
                Box::pin(async move { from_signers_at(&signers, Some(&pass), &keys, "kryo.to is down".into()).await })
            })
        };
        let dest = tmp.path().join(".Game.installing");
        let install = Arc::new(Install::begin(manifest.clone(), &mid, &dest, (0..manifest.files.len() as u32).collect()).unwrap());
        let mut l = line("", 0);
        (l.nodes, l.links) = (Some(nodes.clone()), Some(Links::new(crate::nodes::SIGN_BATCH, ask)));
        fetch_missing(install.clone(), &l).await.unwrap();
        install.finish().unwrap();
        assert_eq!(hashes(&dest), hashes(&src));
        assert!(asked.load(Ordering::SeqCst) > 0, "the node was asked first");
        assert!(faults.requests.load(Ordering::SeqCst) > 0, "Mocha sent the game");
        let (busy_seen, worker_seen) = (busy_seen.lock().unwrap().clone(), worker_seen.lock().unwrap().clone());
        assert!(!busy_seen.is_empty() && !worker_seen.is_empty(), "both asked, in order");
        assert_eq!(busy_seen.len(), worker_seen.len(), "the busy one first, every time");
        for (auth, keys) in busy_seen.iter().chain(&worker_seen) {
            assert_eq!(auth.as_deref(), Some(pass.as_str()), "the pass goes with every ask");
            assert!(!keys.is_empty() && keys.len() <= crate::nodes::SIGN_BATCH);
            assert!(keys.iter().all(|k| kryoto_depot::nodes::is_object_key(k)), "{keys:?}");
        }

        // A signer that refuses: the piece is missing, said at once.
        let refusing = serve_signer(403, base.clone(), String::new(), vec![], Default::default()).await;
        let keys = vec![worker_seen[0].1[0].clone()];
        assert!(matches!(from_signers_at(&[refusing], Some(&pass), &keys, "down".into()).await, Err(Trouble::Refused(_))));
        // None answers (or none is listed): kryo.to's own trouble, to retry.
        let gone = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/nodes/sign", l.local_addr().unwrap())
        };
        assert!(matches!(from_signers_at(&[gone], Some(&pass), &keys, "kryo.to is down".into()).await, Err(Trouble::Network(e)) if e == "kryo.to is down"));
        assert!(matches!(from_signers_at(&[], Some(&pass), &keys, "kryo.to is down".into()).await, Err(Trouble::Network(_))));
        // A key the signer could not sign is left out, never linked elsewhere.
        let partial = serve_signer(200, base.clone(), "by-signer".into(), keys.clone(), Default::default()).await;
        assert!(from_signers_at(&[partial], Some(&pass), &keys, "down".into()).await.unwrap().is_empty());
        // Only https, or http to this PC in a development build.
        assert!(crate::nodes::signer_ok("https://dl.kryo.to/nodes/sign") && crate::nodes::signer_ok(&busy));
        assert!(!crate::nodes::signer_ok("http://dl.kryo.to/nodes/sign") && !crate::nodes::signer_ok("ftp://x/y"));
    }
}
