//! Downloads: from a kryo.to Download button to a game in the Library.
//!
//! The store page asks kryo.to for a signed link and navigates to it, which
//! the Store web view reports as a download. That download is cancelled there
//! and taken over here, so it gets what a browser download cannot: a queue,
//! pause and resume, speed, and - when it lands - extraction into the library
//! folder and a Library entry that already knows how the game starts.
//!
//! Links are signed for an hour and bound to this network, and dl.kryo.to
//! honours `Range` on the same link past its hour (a resume grace), so pausing
//! and resuming is a ranged GET against the URL the page handed over.
//!
//! One download at a time, like Steam: a second one queues.

use crate::launch::LaunchEntry;
use crate::library::{self, LibraryGame};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Queued,
    /// Asking a mirror for its file (see `resolvers`).
    Resolving,
    Downloading,
    Paused,
    /// Checking the archive against the SHA-256 kryo.to lists for it.
    Verifying,
    Extracting,
    Installed,
    Failed,
    Canceled,
}

/// What kryo.to says about the release, fetched when the download starts so
/// the install can finish offline and the list can show art straight away.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogMeta {
    pub title: String,
    pub cover: Option<String>,
    pub hero: Option<String>,
    /// The transparent title logo, when Steam has one.
    pub logo: Option<String>,
    /// The wide store header (460x215), for rows and cards.
    pub header: Option<String>,
    pub executable: String,
    pub default_args: String,
    pub entries: Vec<LaunchEntry>,
    pub source: Option<String>,
    pub version: Option<String>,
    pub short: Option<String>,
    pub developer: Option<String>,
    pub size_bytes: Option<u64>,
    /// The installed game's size as kryo.to lists it (`size`, "150 GB"), for the
    /// room a download needs: a game unpacks bigger than its archive.
    pub install_bytes: Option<u64>,
    pub nsfw: bool,
    /// The Steam branch the listing builds from: `public`, or a beta listed as
    /// a game of its own (GoreBox27 is GoreBox's `gb27`). None from a site
    /// that does not say.
    pub steam_branch: Option<String>,
    /// kryo.to's VR flag (`vr_supported`, `vr_only`), from Steam's
    /// categories. None for a flat game, or a site that does not say.
    pub vr: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Download {
    pub id: String,
    pub slug: Option<String>,
    pub url: String,
    pub file_name: String,
    pub archive_path: String,
    pub total: Option<u64>,
    pub received: u64,
    /// Bytes a second, averaged over the last couple of seconds.
    pub speed: u64,
    /// Extraction progress, in uncompressed bytes.
    pub extracted: u64,
    pub extract_total: Option<u64>,
    pub status: Status,
    pub error: Option<String>,
    pub install_dir: Option<String>,
    pub game_id: Option<String>,
    pub added_at: u64,
    pub finished_at: Option<u64>,
    /// When its turn last began (a resume starts it again), and when the
    /// unpack began, for the Downloads page: how long each part took is what
    /// a slow install is looked into by (KB-0306).
    pub started_at: Option<u64>,
    pub unpack_started_at: Option<u64>,
    pub meta: CatalogMeta,
    /// The byte ranges being fetched in parallel, and how far each has got.
    pub segments: Vec<Segment>,
    /// dl.kryo.to's resume pass for this link (`name=value`), kept with the
    /// download. It lets a range be fetched from another network than the
    /// one the link was made on (a phone's 5G reconnecting, wifi to hotspot);
    /// held only in memory, it was lost on Pause or a restart and the resume
    /// was refused as "made for another network" (KB-0337).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_pass: Option<String>,
    /// The archive's expected SHA-256, when kryo.to lists one.
    pub sha256: Option<String>,
    /// The archive matched it.
    pub verified: bool,
    /// The archive did not match the hash. It is kept, so the player can press
    /// Install anyway (`download_install_anyway`);
    /// Retry throws it away and downloads it again.
    pub hash_mismatch: bool,
    /// Set when the file is one of the game's add-ons (a language pack, the
    /// Online add-on): its name, e.g. "Japanese language pack".
    pub addon: Option<String>,
    /// The add-on is a repair fix (kind `repair` on kryo.to, Online-Fix's
    /// generic fix): applied under the repair journal so Undo puts back what it
    /// replaced (`addons::install_fix`).
    pub repair: bool,
    /// Installed, but the unpacker reported damaged files (a CRC mismatch
    /// inside the archive). Games often run anyway; this says which files.
    pub warning: Option<String>,
    /// Set when this comes from a mirror rather than kryo.to's own copy: the
    /// mirror's page, resolved again whenever the file's address runs out.
    pub mirror: Option<Mirror>,
    /// The release picked under a game's Versions, when it is not the
    /// current one: its version string, recorded on the installed game.
    pub release: Option<String>,
    /// Added from a game's Add-ons & DLC card (addons.rs `addons_get`): the
    /// add-on's release id on kryo.to. Its link is minted for that release at
    /// its turn, and it is an add-on of `game_id` whatever its file is called.
    pub addon_release: Option<String>,
    /// `4` or `6`: the address family the link was last minted over, by this
    /// app or found to pass dl.kryo.to's network check. The download connects
    /// over the same one, so the two never disagree (KB-0072).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<u8>,
    /// HatchZip ran out of memory on this archive after eating part of it
    /// (KB-0264): the next copy is unpacked with 7-Zip.
    pub unpack_whole: bool,
    /// Place in the queue: the lowest waiting one goes next. Changed by
    /// moving it up or down, or "Download now" (`download_move`).
    pub queue_order: u64,
    /// The file's ETag when the download started. A resume checks every
    /// range against it, so a file replaced on the server is started over
    /// instead of having its bytes stitched onto the old one's.
    pub etag: Option<String>,
    /// What it is waiting on right now, for the Downloads page ("Connection
    /// lost. Trying again in 8 s."). Cleared once bytes move again.
    pub notice: Option<String>,
    /// The library folder the player picked for this one (suggestion #59);
    /// none is the default folder.
    pub library_dir: Option<String>,
    /// Waiting for the player to pick a folder: queued, with no task until
    /// they answer (`download_pick_folder`), so the queue goes past it.
    pub ask_folder: bool,
    /// KDN: the DLC and languages the player picked for this one, before the
    /// install or later (kdn.rs `kdn_set_parts`); none: what kdn.rs `parts_for` takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<String>>,
    /// Someone is at this PC to pick them: a new install asks when its release
    /// has any (`ask_for_parts`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub may_ask_parts: bool,
    /// The answer to "Updates" in the install dialog: it updates by itself, or
    /// asks. None: as Settings says (`library::upsert_installed`).
    pub auto_update: Option<bool>,
    /// An update Kryoto started, not a press: it never opens a window.
    pub by_itself: bool,
    /// Waiting for that answer (`download_pick_parts`); the queue goes past it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ask_parts: bool,
    /// KDN is not open to this account now, in kryo.to's words: the row stops
    /// and the player picks a mirror (`download_take_mirror`), or donates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<Locked>,
    /// Queued as part of a collection (collections.rs): it has no link yet.
    /// Links run out and a long queue outlives them, so kryo.to is asked for
    /// this one when its turn comes, and again on each Retry or Resume.
    pub mint_at_turn: bool,
    /// The hidden folder this row is unpacking into, until the game is in
    /// place. A Cancel after a failed unpack, or after a restart, is what
    /// takes it away: it can hold a whole game.
    pub staging: Option<String>,
    /// One stream (a host with no ranges): how much of the archive is known
    /// to be on the disk itself, not only in the system's write cache. A
    /// resume after a crash or power cut starts here rather than at the
    /// file's length, which can count bytes that never reached the disk (the
    /// ranged path has `checkpoint` for the same). None: an older row, which
    /// goes by the length as before.
    pub synced: Option<u64>,
    /// The archive is the player's own file, installed from where it is
    /// (from_file.rs): never moved, deleted or unpacked in place, and Retry
    /// checks it again instead of downloading anything.
    pub from_file: bool,
    /// That file's SHA-256 once read, so another game picked for it is
    /// matched without reading it a second time.
    pub file_sha: Option<String>,
    /// That file's length and when it was written, as it was read
    /// (`file_stamp`). A file that differs is read anew; None, an older
    /// row, is read anew too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_stamp: Option<(u64, u64)>,
    /// That file passed 7-Zip's own test of the archive.
    pub tested: bool,
    /// The player chose to install it although it matches no file kryo.to
    /// lists: it goes in marked "not verified against Kryoto's copy".
    pub not_verified: bool,
    /// The sources this row already failed at: a mirror handed on from by
    /// the player's download order (`hand_on`), or our own copy a mirror
    /// took over from (`take_over_from_mirror`). Never gone back to, so a
    /// row cannot go round them for ever. A Retry clears it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tried_sources: Vec<String>,
    /// The file's real size as kryo.to knows it (its file facts, `exact_size`),
    /// read when a mirror row starts: a mirror offering fewer bytes has a copy
    /// cut short and is skipped before anything is downloaded (KB-0367).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub true_size: Option<u64>,
    /// Installed at the player's word although the archive failed kryo.to's
    /// checksum (`download_install_anyway`). Never `verified`: what is said
    /// about the install afterwards must not call the download intact.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub installed_unmatched: bool,
    /// A KDN release (kdn.rs): installed chunk by chunk while it downloads.
    /// `total`/`received` are then the sealed bytes to download and downloaded,
    /// `extract_total`/`extracted` the game's bytes to write and written, and
    /// the bar follows the second (one bar, the real figure).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kdn: Option<crate::kdn::KdnRelease>,
    /// Bytes a second written to the disk (KDN rows), shown beside the network speed.
    pub disk_speed: u64,
    /// It installs to a hard disk (KDN rows): fewer connections, and the
    /// Downloads page says once that installs are slower there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hard_disk: bool,
    /// Sealed bytes of this download that Kryoto Nodes sent and that were
    /// checked (KDN rows): the details say "from Kryoto Nodes · checked".
    #[serde(skip_serializing_if = "is_zero")]
    pub from_nodes: u64,
    /// Why it waits or goes slowly (download_rules.rs); none when nothing holds it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<crate::download_rules::Hold>,
    /// "Download now" was pressed while it was held: the hours and a running
    /// game do not hold this one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub regardless: bool,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// The archive this row may delete: one the app downloaded. A player's own
/// file (`from_file`) is theirs and stays where it is.
pub(crate) fn own_archive(d: &Download) -> Option<String> {
    (!d.from_file && !d.archive_path.is_empty()).then(|| d.archive_path.clone())
}

/// `own_archive`, unless another row holds the same file (two rows saved
/// before each claimed a path of its own): deleting it would take theirs.
pub(crate) fn unshared_archive<R: Runtime>(app: &AppHandle<R>, d: &Download) -> Option<String> {
    own_archive(d).filter(|p| !held_elsewhere(app, &d.id, p))
}

/// What kryo.to says to an account KDN is not open to now (its `kdn` route's
/// `supporter_required`): the sentence, in the reader's language, and the page
/// of kryo.to that explains it (`/faq#kdn`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Locked {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learn_more: Option<String>,
}

impl Locked {
    pub fn of(body: &serde_json::Value) -> Option<Self> {
        if body["error"].as_str() != Some("supporter_required") {
            return None;
        }
        let message = body["message"].as_str().map(str::trim).filter(|m| !m.is_empty()).unwrap_or(SUPPORTER_REQUIRED);
        // A page of kryo.to and nothing else: it is opened from here.
        let page = |p: &&str| p.starts_with('/') && !p.starts_with("//") && !p.contains(['\\', ':']) && p.len() <= 200;
        Some(Locked { message: message.chars().take(600).collect(), learn_more: body["learnMore"].as_str().filter(page).map(str::to_string) })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mirror {
    /// The mirror's own link, as kryo.to lists it.
    pub page: String,
    /// The host's name, for the list ("Pixeldrain").
    pub host: String,
}

/// One byte range of a download, on a connection of its own.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Segment {
    pub start: u64,
    /// Inclusive.
    pub end: u64,
    pub done: u64,
}

impl Segment {
    fn len(&self) -> u64 {
        self.end - self.start + 1
    }
}

/// Split `total` bytes into ranges for `n` connections to work through: four
/// per connection, of at least 16 MB. More ranges than connections is what
/// keeps every connection busy to the end: one that finishes early takes the
/// next range instead of sitting idle while the slowest one crawls home.
pub fn split(total: u64, n: u32) -> Vec<Segment> {
    if total == 0 {
        return Vec::new();
    }
    let min = 16 * 1024 * 1024;
    let n = (u64::from(n.max(1)) * RANGES_PER_CONNECTION).min((total / min).max(1));
    let size = total.div_ceil(n);
    (0..n)
        .map(|i| Segment { start: i * size, end: ((i + 1) * size).min(total) - 1, done: 0 })
        .filter(|s| s.start < total)
        .collect()
}

const RANGES_PER_CONNECTION: u64 = 4;

/// The pieces dl.kryo.to keeps a big file in at the edge (its `SLICE_BYTES`,
/// slices.ts): a file over the cache's 512 MB limit is fetched from Backblaze
/// one 128 MiB slice at a time, and every range asked for is stitched from
/// the slices it covers.
const OWN_SLICE: u64 = 128 * 1024 * 1024;

/// Files up to this size dl.kryo.to caches whole, so how they are cut up does
/// not matter to it.
const OWN_CACHED_WHOLE: u64 = 4 * OWN_SLICE;

/// Connections (HTTP/2 streams) to our own host at most, whatever the
/// player's setting: 16 at once, each with four ranges, is what came back
/// from Backblaze's throttling as 16 busy answers at once (KB-0374). The
/// setting still holds for mirrors, and a lower one holds here too.
const OWN_CONNECTIONS: u32 = 4;

/// The connections a download from our own host uses (`OWN_CONNECTIONS`).
fn own_connections(setting: u32) -> u32 {
    setting.clamp(1, OWN_CONNECTIONS)
}

/// `split` for our own host: a file it serves in slices is cut on whole
/// slices (`OWN_SLICE`), so each range costs it the fewest Backblaze
/// requests and no slice is fetched for two connections at once. Up to
/// `RANGES_PER_CONNECTION` ranges per connection, as `split`.
pub fn split_own(total: u64, n: u32) -> Vec<Segment> {
    if total <= OWN_CACHED_WHOLE {
        return split(total, n);
    }
    let slices = total.div_ceil(OWN_SLICE);
    let per_range = slices.div_ceil(u64::from(n.max(1)) * RANGES_PER_CONNECTION).max(1);
    let size = per_range * OWN_SLICE;
    (0..total.div_ceil(size)).map(|i| Segment { start: i * size, end: ((i + 1) * size).min(total) - 1, done: 0 }).collect()
}

/// Bytes a connection gathers before writing them out. Writing each network
/// chunk (a few KB) on its own went through the blocking pool once per chunk,
/// which capped a download near 30 MB/s however fast the line was.
const WRITE_BUFFER: usize = 4 * 1024 * 1024;

/// A shared speed cap: every connection draws from the same budget.
///
/// A budget that cannot be saved up. This used to measure everything sent
/// against the time since the download started, so every slow stretch (a
/// busy disk, a dropped connection) banked allowance that was then spent at
/// full line speed: a 25 MB/s cap ran at 100 MB/s, flooded a hard disk faster
/// than it could write, crawled at a few KB/s while the disk caught up -
/// banking more - and went round again.
pub struct Limiter {
    /// Bytes a second; 0 is no cap, `HELD` is nothing at all for now.
    bytes_per_sec: AtomicU64,
    /// Kept below the line's own speed by the rules (download_rules.rs), so
    /// going slowly is no sign of a connection in trouble.
    held_back: std::sync::atomic::AtomicBool,
    /// When the bytes taken so far will have been paid for.
    paid_until: Mutex<Instant>,
}

const HELD: u64 = u64::MAX;

/// How far ahead of the cap a burst may run: a second's worth.
const LIMIT_BURST: std::time::Duration = std::time::Duration::from_secs(1);

impl Limiter {
    pub fn new(mb_per_sec: u32) -> Self {
        Self { bytes_per_sec: AtomicU64::new(u64::from(mb_per_sec) * 1024 * 1024), held_back: Default::default(), paid_until: Mutex::new(Instant::now()) }
    }

    /// Another cap from now on, in MB/s (0 is none); `None` lets nothing through.
    pub(crate) fn set(&self, mb_per_sec: Option<u32>) {
        self.bytes_per_sec.store(mb_per_sec.map_or(HELD, |mb| u64::from(mb) * 1024 * 1024), Ordering::SeqCst);
    }

    pub(crate) fn hold_back(&self, on: bool) {
        self.held_back.store(on, Ordering::SeqCst);
    }

    pub(crate) fn is_held_back(&self) -> bool {
        self.held_back.load(Ordering::SeqCst)
    }

    pub(crate) async fn take(&self, n: u64) {
        let mut rate = self.bytes_per_sec.load(Ordering::SeqCst);
        // Pause and Cancel lift the hold (`download_rules::govern`).
        while rate == HELD {
            tokio::time::sleep(STOP_POLL).await;
            rate = self.bytes_per_sec.load(Ordering::SeqCst);
        }
        if rate == 0 {
            return;
        }
        let wait = {
            let mut paid = self.paid_until.lock().unwrap_or_else(|p| p.into_inner());
            limit_wait(&mut paid, Instant::now(), n, rate)
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

/// How long to wait after taking `n` bytes at `rate`. Time nobody used is not
/// carried forward: the bill starts again from now.
fn limit_wait(paid_until: &mut Instant, now: Instant, n: u64, rate: u64) -> std::time::Duration {
    let cost = std::time::Duration::from_secs_f64(n as f64 / rate as f64);
    *paid_until = (*paid_until).max(now) + cost;
    paid_until.saturating_duration_since(now).saturating_sub(LIMIT_BURST)
}

/// The longest a transfer waits for data before it looks at Pause and Cancel.
const STOP_POLL: std::time::Duration = std::time::Duration::from_millis(250);

/// How long a connection may go without a byte before it is dropped and
/// opened again. Without it a connection that went quiet without closing (a
/// router dropping state, a server restarting behind a proxy) waited forever:
/// the download sat at 0 B/s until the player paused and resumed it by hand.
pub(crate) const STALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// A download whose connections slow to a crawl without stopping: many hosts
/// throttle a connection the longer it runs, and only a Pause and Resume (new
/// connections, and for a mirror a fresh link) brought the speed back. This
/// does that by itself when the speed stays under an eighth of its best for
/// 40 s, on a download that was fast (a megabyte a second or more) and has
/// more than 64 MB to go. A slow line all along is never touched, and it gives
/// up after `SLOW_REFRESHES` tries in one run, so a host that is simply slow
/// now is not asked again and again.
struct SlowWatch {
    started: Instant,
    best: u64,
    slow_since: Option<Instant>,
}

const SLOW_WARMUP: std::time::Duration = std::time::Duration::from_secs(20);
const SLOW_FOR: std::time::Duration = std::time::Duration::from_secs(40);
const SLOW_FRACTION: u64 = 8;
const SLOW_MIN_BEST: u64 = 1024 * 1024;
const SLOW_MIN_LEFT: u64 = 64 * 1024 * 1024;
const SLOW_REFRESHES: u32 = 3;

impl SlowWatch {
    fn new(now: Instant) -> Self {
        SlowWatch { started: now, best: 0, slow_since: None }
    }

    /// One reading of the averaged speed and what is left: true when it is
    /// time for new connections.
    fn note(&mut self, now: Instant, speed: u64, left: u64) -> bool {
        if now.duration_since(self.started) < SLOW_WARMUP {
            return false;
        }
        self.best = self.best.max(speed);
        if self.best < SLOW_MIN_BEST || left < SLOW_MIN_LEFT || speed.saturating_mul(SLOW_FRACTION) >= self.best {
            self.slow_since = None;
            return false;
        }
        let since = *self.slow_since.get_or_insert(now);
        now.duration_since(since) >= SLOW_FOR
    }
}

/// How long a server has to start answering a request.
const ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Tries in a row, without a byte arriving, before a download gives up and
/// waits for the player. Spaced out (`backoff`), they ride out a few minutes
/// of lost connection; any progress starts the count again.
pub(crate) const MAX_FAILURES: u32 = 10;

/// Tries for one range on its own connection before the whole transfer
/// steps back and starts again from where every range got to.
const RANGE_RETRIES: u32 = 3;

/// Seconds to wait before try `n` (from 1): 2, 4, 8, 16, 30, then a minute.
pub(crate) fn backoff(n: u32) -> u64 {
    match n {
        0 | 1 => 2,
        2 => 4,
        3 => 8,
        4 => 16,
        5 => 30,
        _ => 60,
    }
}

/// The HTTP client every download of ours starts from.
///
/// HTTP/2 where the server offers it, as dl.kryo.to does (KB-0289): the ranges
/// go as parallel streams on one connection - one handshake instead of one per
/// connection, the shape a browser's download has - and still come in as fast
/// as separate connections did (measured 2026-11-13 from Europe on a real
/// link: 16 streams on one HTTP/2 connection 110 MB/s, 16 HTTP/1.1
/// connections 112 MB/s, one stream 28-36 MB/s). The flow-control window
/// follows the line (`http2_adaptive_window`), so a fast or far line is not
/// held to the 64 KB default. Pings find a connection that died quietly
/// within 20 s, before the 30 s stall check, so every range on it is not left
/// waiting on it. Servers without HTTP/2 keep HTTP/1.1, with each connection
/// kept for the next range.
pub(crate) fn client_builder() -> reqwest::ClientBuilder {
    crate::net::builder()
        .user_agent(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION")))
        .tcp_nodelay(true)
        .tcp_keepalive(std::time::Duration::from_secs(30))
        .connect_timeout(std::time::Duration::from_secs(15))
        .pool_max_idle_per_host(64)
        .pool_idle_timeout(std::time::Duration::from_secs(90))
        .http2_adaptive_window(true)
        .http2_keep_alive_interval(std::time::Duration::from_secs(10))
        .http2_keep_alive_timeout(std::time::Duration::from_secs(10))
        .http2_keep_alive_while_idle(true)
}

/// The client for our own link: over the address family the link was bound
/// to, keeping the resume pass dl.kryo.to hands out with the first range in
/// `jar`, so a range retried from another network after a drop is not
/// refused. Built again for new connections (a crawl, a dropped line): over
/// HTTP/2 every range shares one, which the old client would hand out again.
///
/// With dl.kryo.to's name encrypted where that works, as Edge and the Store do
/// on a network that cuts downloads by the site's name (net.rs `kryoto_tls`,
/// KB-0347).
fn own_client<R: Runtime>(app: &AppHandle<R>, id: &str, jar: &Arc<reqwest::cookie::Jar>) -> Option<reqwest::Client> {
    let download = edit(app, id, |_| {})?;
    let family = download.family.map(family_addr).or_else(|| link_family(&download.url));
    let mut builder = crate::net::kryoto_tls(&download.url, client_builder()).cookie_provider(jar.clone());
    if let Some(local) = family {
        builder = builder.local_address(local);
    }
    builder.build().ok()
}

/// Keep dl.kryo.to's resume pass with the download (`Download::resume_pass`),
/// so a Pause, a restart or a new client does not lose it.
fn keep_resume_pass<R: Runtime>(app: &AppHandle<R>, id: &str, jar: &reqwest::cookie::Jar) {
    use reqwest::cookie::CookieStore;
    let Some(url) = edit(app, id, |_| {}).and_then(|d| url::Url::parse(&d.url).ok()) else { return };
    let Some(header) = jar.cookies(&url) else { return };
    let Some(pass) = header.to_str().ok().and_then(|h| h.split(';').map(str::trim).find(|c| c.starts_with("kr_resume=")).map(str::to_string)) else { return };
    if edit(app, id, |_| {}).is_some_and(|d| d.resume_pass.as_deref() == Some(pass.as_str())) {
        return;
    }
    edit(app, id, |d| d.resume_pass = Some(pass));
    persist(app);
}

/// Wait for `work`, or for the download to be paused or cancelled, whichever is
/// first. None when it was stopped: a server that takes its time to answer
/// never holds up Pause.
async fn unless_stopped<T>(flag: &AtomicU8, work: impl std::future::Future<Output = T>) -> Option<T> {
    tokio::pin!(work);
    loop {
        match tokio::time::timeout(STOP_POLL, &mut work).await {
            Ok(done) => return Some(done),
            Err(_) if flag.load(Ordering::SeqCst) != RUN => return None,
            Err(_) => {}
        }
    }
}

/// How long the speed shown is averaged over. Long enough that the number and
/// the time left stop jumping with every burst from a connection, short enough
/// to follow a real change.
const SPEED_WINDOW: std::time::Duration = std::time::Duration::from_secs(8);

/// Bytes a second over the last `SPEED_WINDOW`, from running totals.
struct SpeedMeter {
    samples: std::collections::VecDeque<(Instant, u64)>,
}

impl SpeedMeter {
    fn new(at: Instant, total: u64) -> Self {
        Self { samples: std::collections::VecDeque::from([(at, total)]) }
    }

    /// Note where the count is now and say the speed over the window.
    fn add(&mut self, at: Instant, total: u64) -> u64 {
        self.samples.push_back((at, total));
        // One sample stays at or past the window's edge, so the span covers it.
        while self.samples.len() > 2 && self.samples.get(1).is_some_and(|(t, _)| at.duration_since(*t) >= SPEED_WINDOW) {
            self.samples.pop_front();
        }
        let (start, from) = self.samples[0];
        let secs = at.duration_since(start).as_secs_f64();
        if secs < 0.1 {
            return 0;
        }
        (total.saturating_sub(from) as f64 / secs) as u64
    }
}

/// Send, giving up when the server takes longer than `ANSWER_TIMEOUT` to answer.
async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, Transfer> {
    match tokio::time::timeout(ANSWER_TIMEOUT, request.send()).await {
        Ok(Ok(res)) => Ok(res),
        // Why, without the link: the address says nothing and fills the row.
        Ok(Err(e)) => Err(Transfer::Retry(crate::logging::why(&e.without_url()))),
        Err(_) => Err(Transfer::Retry("the server took too long to answer".into())),
    }
}

/// A `Content-Range` header: `bytes 100-199/1000`, or `bytes */1000` on a 416.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentRange {
    pub start: Option<u64>,
    pub end: Option<u64>,
    pub total: Option<u64>,
}

pub fn parse_content_range(value: &str) -> Option<ContentRange> {
    let rest = value.trim().strip_prefix("bytes")?.trim_start();
    let (span, total) = rest.split_once('/')?;
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    let (start, end) = match span.trim() {
        "*" => (None, None),
        s => {
            let (a, b) = s.split_once('-')?;
            (Some(a.trim().parse().ok()?), Some(b.trim().parse().ok()?))
        }
    };
    Some(ContentRange { start, end, total })
}

fn content_range_of(res: &reqwest::Response) -> Option<ContentRange> {
    res.headers().get(reqwest::header::CONTENT_RANGE).and_then(|v| v.to_str().ok()).and_then(parse_content_range)
}

/// The response's ETag, without a weak marker, for comparing two answers.
fn etag_of(res: &reqwest::Response) -> Option<String> {
    let v = res.headers().get(reqwest::header::ETAG)?.to_str().ok()?.trim();
    let v = v.strip_prefix("W/").unwrap_or(v).trim_matches('"');
    (!v.is_empty()).then(|| v.to_string())
}

/// Whether an answer is still the file the download started from. Only a
/// difference counts: a server that sends no ETag one time says nothing.
fn same_file(expected_etag: Option<&str>, expected_total: Option<u64>, etag: Option<&str>, total: Option<u64>) -> bool {
    let etag_ok = match (expected_etag, etag) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    let total_ok = match (expected_total, total) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    etag_ok && total_ok
}

/// Sleep for `secs`, waking early when the download is paused or cancelled.
/// False when it was.
async fn wait_unless_stopped(flag: &AtomicU8, secs: u64) -> bool {
    let until = Instant::now() + std::time::Duration::from_secs(secs);
    while Instant::now() < until {
        if flag.load(Ordering::SeqCst) != RUN {
            return false;
        }
        tokio::time::sleep(STOP_POLL).await;
    }
    flag.load(Ordering::SeqCst) == RUN
}

pub(crate) const RUN: u8 = 0;
pub(crate) const PAUSE: u8 = 1;
pub(crate) const CANCEL: u8 = 2;
/// Set by a connection that hit something the others cannot carry on past
/// (the file changed, the server refused): stop them all now.
const HALT: u8 = 3;

pub struct Downloads {
    list: Mutex<Vec<Download>>,
    controls: Mutex<HashMap<String, Arc<AtomicU8>>>,
    /// One transfer at a time: the one holding the turn. Not a FIFO
    /// semaphore, so the queue's order can change while games wait.
    active: Mutex<Option<String>>,
    /// Wakes the waiting downloads when the turn frees or the order changes.
    turn: tokio::sync::Notify,
    /// What the taskbar button last showed (`taskbar_state`).
    taskbar: Mutex<Option<(u8, u64)>>,
    last_emit: Mutex<Option<Instant>>,
    /// What each mirror download resolved to. Not saved: cookies and signed
    /// addresses go stale, so a download resumed after a restart asks again.
    resolved: Mutex<HashMap<String, crate::resolvers::Resolved>>,
}

impl Downloads {
    /// The KDN manifests unfinished rows are being installed from.
    pub(crate) fn manifests_in_use(&self) -> Vec<String> {
        let Ok(list) = self.list.lock() else { return Vec::new() };
        list.iter().filter(|d| !matches!(d.status, Status::Installed | Status::Canceled)).filter_map(|d| Some(d.kdn.as_ref()?.manifest_id.clone())).collect()
    }

    pub fn new() -> Self {
        Self {
            list: Mutex::new(Vec::new()),
            controls: Mutex::new(HashMap::new()),
            active: Mutex::new(None),
            turn: tokio::sync::Notify::new(),
            taskbar: Mutex::new(None),
            last_emit: Mutex::new(None),
            resolved: Mutex::new(HashMap::new()),
        }
    }
}

pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn state_file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("downloads.json"))
}

static PERSIST: Mutex<()> = Mutex::new(());

pub(crate) fn persist_checked<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    use std::io::Write;
    let _guard = PERSIST.lock().map_err(|_| "download persistence lock poisoned")?;
    let file = state_file(app).ok_or("Could not find the download state folder.")?;
    let list = app.state::<Downloads>().list.lock().map_err(|_| "download list lock poisoned")?.clone();
    // Progress ticks rewrite this file often; a compact snapshot is enough.
    let tmp = file.with_extension("json.tmp");
    let mut output = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    // Compact: only this file reads it back, and it is written on every change.
    output.write_all(&serde_json::to_vec(&list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    output.sync_all().map_err(|e| e.to_string())?;
    drop(output);
    std::fs::rename(tmp, file).map_err(|e| e.to_string())
}

fn persist<R: Runtime>(app: &AppHandle<R>) {
    if let Err(e) = persist_progress(app) { crate::logging::error("download-save", &e); }
}

/// Progress ticks: rewrite the list without waiting for the disk. A resume
/// starts from the file's length, so a lost last tick is not a lost download.
fn persist_progress<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    use std::io::Write;
    let _guard = PERSIST.lock().map_err(|_| "download persistence lock poisoned")?;
    let file = state_file(app).ok_or("Could not find the download state folder.")?;
    let list = app.state::<Downloads>().list.lock().map_err(|_| "download list lock poisoned")?.clone();
    let tmp = file.with_extension("json.tmp");
    let mut output = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    output.write_all(&serde_json::to_vec(&list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    drop(output);
    std::fs::rename(tmp, file).map_err(|e| e.to_string())
}

fn emit<R: Runtime>(app: &AppHandle<R>, force: bool) {
    let state = app.state::<Downloads>();
    if !force {
        if let Ok(mut last) = state.last_emit.lock() {
            if last.is_some_and(|t| t.elapsed().as_millis() < 250) {
                return;
            }
            *last = Some(Instant::now());
        }
    }
    let list = state.list.lock().map(|l| l.clone()).unwrap_or_default();
    show_on_taskbar(app, &list);
    let _ = app.emit("downloads", list);
}

/// What the taskbar button shows for the downloads: (status, percent).
/// 0 none, 1 normal, 2 waiting, 3 paused - as Steam does on its icon.
pub fn taskbar_state(list: &[Download]) -> (u8, u64) {
    let working = list.iter().find(|d| {
        matches!(d.status, Status::Resolving | Status::Downloading | Status::Verifying | Status::Extracting)
    });
    if let Some(d) = working {
        return (1, (overall_progress(d) * 100.0).round().clamp(0.0, 100.0) as u64);
    }
    if list.iter().any(|d| d.status == Status::Queued) {
        return (2, 0);
    }
    if let Some(d) = list.iter().find(|d| d.status == Status::Paused) {
        return (3, (overall_progress(d) * 100.0).round().clamp(0.0, 100.0) as u64);
    }
    (0, 0)
}

/// The same split the Downloads page draws: fetching to 85%, checking to 90%,
/// unpacking the rest.
fn overall_progress(d: &Download) -> f64 {
    let part = d.extract_total.filter(|t| *t > 0).map(|t| (d.extracted as f64 / t as f64).min(1.0)).unwrap_or(0.0);
    // KDN: written is installed, so one bar of the game's bytes in place.
    if d.kdn.is_some() {
        return match d.status {
            Status::Extracting => 0.99_f64.max(part),
            _ => part,
        };
    }
    match d.status {
        // The player's own file (from_file.rs): nothing to fetch, so checking
        // it is the first part of the bar and unpacking the rest.
        Status::Verifying if d.from_file => 0.4 * part,
        Status::Extracting if d.from_file => {
            if d.extract_total.is_some() {
                0.4 + 0.6 * part
            } else {
                0.7
            }
        }
        _ if d.from_file => 0.0,
        Status::Verifying => 0.85 + 0.05 * part,
        Status::Extracting => {
            if d.extract_total.is_some() {
                0.9 + 0.1 * part
            } else {
                0.95
            }
        }
        _ => d.total.filter(|t| *t > 0).map(|t| (d.received as f64 / t as f64).min(1.0) * 0.85).unwrap_or(0.0),
    }
}

/// Progress on the app's taskbar button, so a download can be watched with
/// the window minimised or behind a game. Only sent when it changes.
fn show_on_taskbar<R: Runtime>(app: &AppHandle<R>, list: &[Download]) {
    use tauri::window::{ProgressBarState, ProgressBarStatus};
    let next = taskbar_state(list);
    let state = app.state::<Downloads>();
    if let Ok(mut last) = state.taskbar.lock() {
        if *last == Some(next) {
            return;
        }
        *last = Some(next);
    }
    let Some(window) = app.get_window("main") else { return };
    let status = match next.0 {
        1 => ProgressBarStatus::Normal,
        2 => ProgressBarStatus::Indeterminate,
        3 => ProgressBarStatus::Paused,
        _ => ProgressBarStatus::None,
    };
    let progress = (next.0 == 1 || next.0 == 3).then_some(next.1);
    let _ = window.set_progress_bar(ProgressBarState { status: Some(status), progress });
}

/// `edit`, for kdn.rs.
pub(crate) fn edit_row<R: Runtime>(app: &AppHandle<R>, id: &str, f: impl FnOnce(&mut Download)) -> Option<Download> {
    edit(app, id, f)
}

/// `emit`, for kdn.rs.
pub(crate) fn emit_pub<R: Runtime>(app: &AppHandle<R>, force: bool) {
    emit(app, force)
}

/// `SpeedMeter` started now at zero, for kdn.rs.
pub(crate) struct SpeedMeterPub(SpeedMeter);

impl SpeedMeterPub {
    pub(crate) fn new() -> Self {
        SpeedMeterPub(SpeedMeter::new(Instant::now(), 0))
    }

    pub(crate) fn add(&mut self, total: u64) -> u64 {
        self.0.add(Instant::now(), total)
    }
}

fn edit<R: Runtime>(app: &AppHandle<R>, id: &str, f: impl FnOnce(&mut Download)) -> Option<Download> {
    let state = app.state::<Downloads>();
    let mut list = state.list.lock().ok()?;
    let item = list.iter_mut().find(|d| d.id == id)?;
    f(item);
    Some(item.clone())
}

/// The games a row in Downloads says Kryoto installed (and where): how an
/// uninstall tells an install from before 0.3.0, which wrote no record of its
/// files, from a game the player added by hand.
pub fn installed_rows<R: Runtime>(app: &AppHandle<R>) -> Vec<(String, String)> {
    let state = app.state::<Downloads>();
    let Ok(list) = state.list.lock() else { return Vec::new() };
    list.iter()
        .filter(|d| d.status == Status::Installed)
        .filter_map(|d| Some((d.game_id.clone()?, d.install_dir.clone().unwrap_or_default())))
        .collect()
}

/// The download as it stands (for the add-on installer).
/// The game's row in Downloads goes with the game: its Play and Open folder had
/// nothing to open any more.
pub fn forget_game<R: Runtime>(app: &AppHandle<R>, game_id: &str) {
    if let Ok(mut list) = app.state::<Downloads>().list.lock() {
        list.retain(|d| !(d.status == Status::Installed && d.game_id.as_deref() == Some(game_id)));
    }
    persist(app);
    emit(app, true);
}

const KEPT_FOR_RETRY: &str = "then press Retry. The download is kept.";

/// Refused for a game that is running: its files are in use.
pub(crate) fn close_first(title: &str) -> String {
    format!("Close {title} first, {KEPT_FOR_RETRY}")
}

/// This game's new files are being unpacked, or merged over the old ones.
pub fn unpacking<R: Runtime>(app: &AppHandle<R>, slug: &str) -> bool {
    let state = app.state::<Downloads>();
    let Ok(list) = state.list.lock() else { return false };
    list.iter().any(|d| d.slug.as_deref() == Some(slug) && d.addon.is_none() && d.status == Status::Extracting)
}

/// Whether a row of this game is in Downloads and not over: waiting, going,
/// paused, or failed with its Retry.
pub fn has_open_row<R: Runtime>(app: &AppHandle<R>, slug: &str) -> bool {
    let state = app.state::<Downloads>();
    let list = state.list.lock().unwrap_or_else(|e| e.into_inner());
    list.iter().any(|d| d.slug.as_deref() == Some(slug) && !matches!(d.status, Status::Installed | Status::Canceled))
}

/// Every row as it is now.
pub(crate) fn rows<R: Runtime>(app: &AppHandle<R>) -> Vec<Download> {
    app.state::<Downloads>().list.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
pub(crate) fn rows_for_test<R: Runtime>(app: &AppHandle<R>, rows: Vec<Download>) {
    *app.state::<Downloads>().list.lock().unwrap() = rows;
}

pub fn snapshot<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<Download> {
    edit(app, id, |_| {})
}

/// Every row's id, for the test that drives the queue (kdn_full.rs).
#[cfg(test)]
pub(crate) fn ids_for_test<R: Runtime>(app: &AppHandle<R>) -> Vec<String> {
    app.state::<Downloads>().list.lock().map(|l| l.iter().map(|d| d.id.clone()).collect()).unwrap_or_default()
}

/// `edit`, for the modules that watch a row (unpack_watch.rs).
pub fn edit_pub<R: Runtime>(app: &AppHandle<R>, id: &str, f: impl FnOnce(&mut Download)) {
    edit(app, id, f);
}

pub fn set_status_pub<R: Runtime>(app: &AppHandle<R>, id: &str, status: Status, error: Option<String>) {
    set_status(app, id, status, error)
}

pub fn extract_progress<R: Runtime>(app: &AppHandle<R>, id: &str, done: u64, total: Option<u64>) {
    edit(app, id, |d| {
        d.extracted = done;
        d.extract_total = total;
    });
    emit(app, false);
}

/// Mark a download installed, pointing at the game it went into.
pub fn finish_as<R: Runtime>(app: &AppHandle<R>, id: &str, game: &LibraryGame) {
    edit(app, id, |d| {
        d.install_dir = Some(game.install_dir.clone());
        d.game_id = Some(game.id.clone());
    });
    set_status(app, id, Status::Installed, None);
}

fn set_status<R: Runtime>(app: &AppHandle<R>, id: &str, status: Status, error: Option<String>) {
    edit(app, id, |d| {
        d.status = status;
        d.error = error;
        d.speed = 0;
        d.disk_speed = 0;
        if matches!(status, Status::Paused | Status::Failed | Status::Installed | Status::Canceled) {
            d.notice = None;
        }
        if matches!(status, Status::Installed | Status::Failed | Status::Canceled) {
            d.finished_at = Some(now());
        }
        forget_ranges(d);
    });
    persist(app);
    emit(app, true);
}

/// A row that is done with its archive (installed, or cancelled and its
/// archive deleted) has no use for its ranges. They were about 10 KB a row,
/// saved with every change and sent to the window with every update, so the
/// list grew heavier with the history. A failed row keeps them to resume.
/// A cancel only counts once it has been tidied up (`settle_stopped`, nothing
/// received): Cancel says so on the row at once, and a run that then fails
/// instead leaves an archive that only its ranges can resume.
fn forget_ranges(d: &mut Download) {
    if d.status == Status::Installed || (d.status == Status::Canceled && d.received == 0) {
        d.segments.clear();
    }
}

/// Load what was left from last time. Anything that was moving is paused -
/// the player resumes it, rather than the client silently using the network.
pub fn init<R: Runtime>(app: &AppHandle<R>) {
    let Some(file) = state_file(app) else { return };
    let _ = WHOLE_FILE.set(file.with_file_name("unpack-whole.json"));
    let mut list: Vec<Download> = std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    for d in &mut list {
        // Still waiting for its folder: asked again (src/downloads/InstallFolderPrompt.tsx).
        if d.ask_folder && d.status == Status::Queued {
            continue;
        }
        if matches!(d.status, Status::Queued | Status::Resolving | Status::Downloading | Status::Verifying | Status::Extracting) {
            d.status = Status::Paused;
            d.speed = 0;
        }
        d.notice = None;
        d.ask_parts = false;
        // Rows finished before their ranges were dropped (`forget_ranges`).
        forget_ranges(d);
        // The ranges are only ever saved once their bytes are on the disk;
        // `received` is the live count and can be ahead of them after a crash.
        if !d.segments.is_empty() {
            d.received = d.segments.iter().map(|s| s.done.min(s.len())).sum();
        }
    }
    if let Ok(mut l) = app.state::<Downloads>().list.lock() {
        *l = list;
    }
}

/// Whether a download from the Store should be taken over: only kryo.to's own
/// files. A mirror elsewhere downloads the way a browser would.
pub fn is_ours(url: &url::Url, settings: &crate::settings::Settings) -> bool {
    let host = url.host_str().unwrap_or("");
    if url.scheme() == "https" && (host == "kryo.to" || host.ends_with(".kryo.to")) {
        return true;
    }
    if crate::settings::is_catalog_origin(url, settings) {
        return true;
    }
    // Debug builds only: a local file server standing in for dl.kryo.to, so the
    // whole download-to-play path can be exercised without a real release.
    // Compiled out of release builds entirely.
    #[cfg(debug_assertions)]
    if let Ok(dev) = std::env::var("KRYOTO_DEV_DOWNLOAD_HOST") {
        let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
        return !dev.is_empty() && format!("{host}{port}") == dev;
    }
    false
}

/// The placeholder a download is called until something better is known.
const UNNAMED: &str = "Download";

/// Whether `title` is only a stand-in: empty, the placeholder, or the slug.
fn is_placeholder(title: &str, slug: Option<&str>) -> bool {
    let t = title.trim();
    t.is_empty() || t.eq_ignore_ascii_case(UNNAMED) || slug.is_some_and(|s| s.eq_ignore_ascii_case(t))
}

/// The name dl.kryo.to will save a link under, read from the link itself.
///
/// A `/d/<token>` link carries its file name in the token: the part before the
/// dot is base64url JSON (`{"k":…,"exp":…,"n":"Hades II - Kryoto.7z"}`). It is
/// signed, not secret, so it can be read for a label the moment the download
/// is handed over, before a byte has arrived. Only ever used as a name.
pub fn file_name_in_link(url: &str) -> Option<String> {
    let url: url::Url = url.parse().ok()?;
    let mut parts = url.path_segments()?;
    if parts.next()? != "d" {
        return None;
    }
    let body = parts.next()?.split('.').next()?;
    let json: serde_json::Value = serde_json::from_slice(&base64url(body)?).ok()?;
    json["n"].as_str().map(str::trim).filter(|n| !n.is_empty() && n.len() <= 255).map(String::from)
}

/// The address family a `/d/<token>` link is bound to, as a local address to
/// connect from: `0.0.0.0` for an IPv4 binding, `::` for IPv6.
///
/// dl.kryo.to binds a link to the network that asked for it (`/24` or `/64`),
/// and the page asked through the WebView. On a PC with both IPv4 and IPv6
/// the WebView and this downloader can each pick a different one, and the
/// link was then refused as "made for another network" (88 reports in 0.2.3).
/// Connecting over the same family as the binding makes the two agree.
pub fn link_family(url: &str) -> Option<std::net::IpAddr> {
    let ip = link_claims(url)?["ip"].as_str()?.to_string();
    Some(if ip.contains(':') {
        std::net::IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED)
    } else {
        std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED)
    })
}

/// The readable part of a `/d/<token>` link. `None` for any other address.
fn link_claims(url: &str) -> Option<serde_json::Value> {
    let url: url::Url = url.parse().ok()?;
    let mut parts = url.path_segments()?;
    if parts.next()? != "d" {
        return None;
    }
    let body = parts.next()?.split('.').next()?;
    serde_json::from_slice(&base64url(body)?).ok()
}

/// Whether a `/d/` link is bound to a network at all. Since 2026-10-27
/// (KB-0034) the binding is a keyed hash (`ih`) that says nothing about the
/// family, so `link_family` finds none in it and the family is found by
/// asking dl.kryo.to (KB-0072).
fn link_bound(url: &str) -> bool {
    link_claims(url).is_some_and(|c| c.get("ih").is_some_and(|v| !v.is_null()) || c.get("ip").is_some_and(|v| !v.is_null()))
}

/// The file a `/d/` link is for (`k`): two links for the same file can
/// replace each other in a row, two for different files never.
fn link_file(url: &str) -> Option<String> {
    link_claims(url)?["k"].as_str().map(String::from)
}

/// `4` or `6` as the local address to connect from.
fn family_addr(family: u8) -> std::net::IpAddr {
    if family == 6 {
        std::net::Ipv6Addr::UNSPECIFIED.into()
    } else {
        std::net::Ipv4Addr::UNSPECIFIED.into()
    }
}

/// The families this PC can reach the internet over, IPv6 first: a /64 stays
/// the same for a whole line, where a carrier's IPv4 can change between two
/// connections and land in another /24. Nothing is sent: a UDP socket
/// "connected" to a public address only asks the system for a route.
pub(crate) fn route_families() -> Vec<u8> {
    let routes = |bind: &str, to: &str| std::net::UdpSocket::bind(bind).and_then(|s| s.connect(to)).is_ok();
    let mut out = Vec::new();
    if routes("[::]:0", "[2606:4700:4700::1111]:53") {
        out.push(6);
    }
    if routes("0.0.0.0:0", "1.1.1.1:53") {
        out.push(4);
    }
    if out.is_empty() {
        out.push(4);
    }
    out
}

/// Decode unpadded base64url. `None` for anything that is not.
fn base64url(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        } as u32)
    };
    let text = text.trim_end_matches('=');
    if text.len() > 8192 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        acc = (acc << 6) | value(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Queue a download the Store handed over. `slug` is the game page it came from.
///
/// Never on the window's thread. It reads the library and writes the queue to
/// disk and waits for the write to land, behind any save a running download is
/// making: with games downloading and unpacking on the same drive that wait is
/// seconds, and on the window's thread the whole app stood still for it, so
/// "Where should it go?" came up later and later the busier the drive got
/// (KB-0330). One at a time, so two presses keep their order.
pub fn enqueue<R: Runtime>(app: &AppHandle<R>, url: String, slug: Option<String>, title: Option<String>) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = enqueue_item(app, url, slug, title, None, None, None) {
        let _ = app.emit("notify", Notice::new("Could not queue download", &e, None).sound("error"));
    }
}

pub fn enqueue_remote<R: Runtime>(app: &AppHandle<R>, command: &str, url: String, slug: Option<String>, title: Option<String>) -> Result<(), String> {
    enqueue_item(app, url, slug, title, None, None, Some(format!("remote-{command}")))
}

/// A release only on mirrors, sent from kryo.to (Remote, Kryoto Mobile): one of
/// its mirror pages, downloaded like a mirror picked in the Store.
pub fn enqueue_remote_mirror<R: Runtime>(
    app: &AppHandle<R>,
    command: &str,
    page: String,
    slug: Option<String>,
    title: Option<String>,
    release: Option<String>,
) -> Result<(), String> {
    let (_, host) = crate::resolvers::classify(&page).ok_or("Kryoto can't download from that host yet.")?;
    enqueue_item(app, page.clone(), slug, title, Some(Mirror { page, host: host.into() }), release, Some(format!("remote-{command}")))
}

/// Queue a download from a link kryo.to minted for this PC, as pressing
/// Download in the Store does: a game already downloading is not queued twice.
pub fn enqueue_url<R: Runtime>(app: &AppHandle<R>, url: String, slug: Option<String>, title: Option<String>) -> Result<(), String> {
    enqueue_item(app, url, slug, title, None, None, None)
}

pub fn remote_control<R: Runtime>(app: &AppHandle<R>, id: &str, status: Status) -> Result<(), String> {
    if edit(app, id, |d| d.status = status).is_none() { return Err("That download is no longer in the list.".into()); }
    persist_checked(app)?;
    emit(app, true);
    Ok(())
}

/// Queue a download from one of a game's mirrors, or any other link it lists:
/// resolved to its file when its turn comes (`resolvers`), then fetched and
/// installed like any other.
pub fn enqueue_mirror<R: Runtime>(
    app: &AppHandle<R>,
    page: String,
    slug: Option<String>,
    title: Option<String>,
    release: Option<String>,
) -> Result<(), String> {
    let (_, host) = crate::resolvers::classify_any(&page).ok_or("Kryoto can't download from that link. Open it in your browser instead.")?;
    enqueue_item(app, page.clone(), slug, title, Some(Mirror { page, host }), release, None)
}

/// Queue a KDN release of a game (kdn.rs `start`): `release` is its version
/// when it is not the current one. Like a press in the Store it asks where to
/// install and which DLC, and it goes to the mirrors when KDN is not to be had.
/// A row already there for it is the one that carries on, so the app's Update and
/// the Store page's Download or Update never put a second beside it. `by_itself`:
/// nobody pressed anything, so no window may open for it.
pub(crate) fn enqueue_release<R: Runtime>(app: &AppHandle<R>, slug: &str, title: Option<String>, release: Option<String>, by_itself: bool) -> Result<(), String> {
    // Looked for and added in one go: a double press on the page arrives as two.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let installed = library::load(app).is_ok_and(|games| games.iter().any(|g| g.slug.as_deref() == Some(slug)));
    let found = row_for_release(&app.state::<Downloads>().list.lock().map_err(|_| "download list lock poisoned")?, slug, release.as_deref(), installed);
    match found {
        Some((id, status)) => {
            // Before it runs: whether a window may open is read as it asks for its link.
            edit(app, &id, |d| d.by_itself = by_itself);
            let _ = app.emit("download-started", id.clone());
            if matches!(status, Status::Paused | Status::Failed) {
                requeue(app, &id)?;
            }
        }
        None => {
            enqueue_item(app, format!("{RELEASE_URL}{slug}"), Some(slug.to_string()), title, None, release, None)?;
            if let Ok(mut list) = app.state::<Downloads>().list.lock() {
                list.iter_mut().filter(|d| is_release_row(d, slug) && !matches!(d.status, Status::Installed | Status::Canceled)).for_each(|d| d.by_itself = by_itself);
            }
        }
    }
    persist(app);
    Ok(())
}

/// A download of the game itself: no add-on, and no change of its DLC.
fn is_release_row(d: &Download, slug: &str) -> bool {
    d.slug.as_deref() == Some(slug) && d.addon.is_none() && d.addon_release.is_none() && !d.url.starts_with("kdn:")
}

/// The row that already downloads this release of the game: one under way or
/// paused, else one that stopped part way, which carries on with what it has.
/// Not a mirror's leftovers for a game that is not installed: KDN was asked for.
fn row_for_release(list: &[Download], slug: &str, release: Option<&str>, installed: bool) -> Option<(String, Status)> {
    let ours = |d: &&Download| is_release_row(d, slug) && d.release.as_deref() == release;
    let going = |d: &&Download| matches!(d.status, Status::Queued | Status::Resolving | Status::Downloading | Status::Verifying | Status::Extracting | Status::Paused);
    let part_way = |d: &&Download| d.status == Status::Failed && (d.received > 0 || d.kdn.is_some()) && (installed || d.mirror.is_none() || d.url.starts_with(RELEASE_URL));
    list.iter().filter(ours).find(going).or_else(|| list.iter().filter(ours).find(part_way)).map(|d| (d.id.clone(), d.status))
}

/// Update on an installed game (its button, or by itself): kryo.to's current
/// build straight into the queue, from KDN or the archive's sources. No page
/// opens, unless kryo.to wants its check first (`mint_link`).
#[tauri::command(async)]
pub fn game_update(app: AppHandle, id: String, by_itself: bool) -> Result<(), String> {
    let game = library::load(&app)?.iter().find(|g| g.id == id).cloned().ok_or("That game is not in the library.")?;
    let slug = game.slug.ok_or("This game is not linked to kryo.to.")?;
    enqueue_release(&app, &slug, Some(game.title), None, by_itself)
}

/// "Updates" in the install dialog, for the game this row installs.
#[tauri::command(async)]
pub fn download_set_updates(app: AppHandle, id: String, auto: bool) -> Result<(), String> {
    edit(&app, &id, |d| d.auto_update = Some(auto)).ok_or("That download is gone.")?;
    persist(&app);
    Ok(())
}

/// The address of a row that is a release by its name alone: KDN or, failing
/// that, a mirror. (`kdn:` is KDN or nothing: a change of DLC, a preload.)
const RELEASE_URL: &str = "release:";

fn enqueue_item<R: Runtime>(
    app: &AppHandle<R>,
    url: String,
    slug: Option<String>,
    title: Option<String>,
    mirror: Option<Mirror>,
    release: Option<String>,
    remote_id: Option<String>,
) -> Result<(), String> {
    let started = Instant::now();
    // A version kryo.to no longer allows (required.rs) starts nothing new.
    crate::required::refuse()?;
    // A Download pressed for the game means kryo.to has it (again): its
    // "gone" mark goes, so its row asks about it (catalog_gone.rs).
    if let Some(slug) = slug.as_deref() {
        crate::catalog_gone::set(app, slug, false);
    }
    let state = app.state::<Downloads>();
    if let Some(id) = &remote_id {
        if state.list.lock().map_err(|_| "download list lock poisoned")?.iter().any(|d| &d.id == id) {
            return persist_checked(app);
        }
    }
    // Download pressed again for a file whose download stopped part way (its
    // link ran out, or it failed): carry that one on with the fresh link
    // instead of starting a second from zero. Every range is checked against
    // the file it started from, so a different build under the same name
    // simply starts over.
    if mirror.is_none() && remote_id.is_none() {
        if let Some(found) = unfinished_copy(&state, &url, slug.as_deref()) {
            edit(app, &found, |d| {
                d.url = url.clone();
                // Minted by the Store, over whichever family it took.
                d.family = None;
                d.error = None;
                take_request(d, release.clone());
            });
            persist(app);
            let _ = app.emit("notify", Notice::new("Picking up where it left off", "That download carries on from where it stopped.", None));
            let _ = app.emit("download-started", found.clone());
            let _ = requeue(app, &found);
            return Ok(());
        }
    }
    // An add-on from the game's card that waited on the download window's
    // check: the link its Download minted carries that row on, so it applies
    // to the game it was asked for and no second row stands beside it.
    if mirror.is_none() && remote_id.is_none() {
        let waiting = state.list.lock().ok().and_then(|list| waiting_addon(&list, &url, slug.as_deref()));
        if let Some(found) = waiting {
            edit(app, &found, |d| {
                d.url = url.clone();
                // Minted by the Store, over whichever family it took.
                d.family = None;
                d.error = None;
                d.mint_at_turn = false;
            });
            persist(app);
            let _ = app.emit("download-started", found.clone());
            let _ = requeue(app, &found);
            return Ok(());
        }
    }
    // Download pressed again for a game whose download failed with nothing
    // kept (a damaged archive is deleted): that row starts over with the fresh
    // link, rather than a second row of the same game failing beside it.
    if mirror.is_none() && remote_id.is_none() {
        if let Some(found) = failed_copy(&state, slug.as_deref()).filter(|_| !is_dlc_link(&url)) {
            edit(app, &found, |d| {
                d.url = url.clone();
                // Minted by the Store, over whichever family it took.
                d.family = None;
                d.error = None;
                d.sha256 = None;
                d.verified = false;
                d.installed_unmatched = false;
                take_request(d, release.clone());
            });
            persist(app);
            let _ = app.emit("download-started", found.clone());
            let _ = requeue(app, &found);
            return Ok(());
        }
    }
    // The same game asked for twice while the first is still going, here or
    // from kryo.to's "Download in Kryoto Desktop".
    if let Ok(list) = state.list.lock() {
        if list.iter().any(|d| {
            d.slug.is_some()
                && d.slug == slug
                && same_request(d, &url, mirror.is_some())
                && matches!(d.status, Status::Queued | Status::Resolving | Status::Downloading | Status::Verifying | Status::Extracting)
        }) {
            let _ = app.emit("notify", Notice::new("Already downloading", "That game is already in Downloads.", None));
            return Ok(());
        }
    }
    let from_here = remote_id.is_none();
    let id = remote_id.unwrap_or_else(|| format!("dl-{}", SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)));
    // The page's title first; then the name the link itself carries, so a
    // download that arrives with nothing else is still called after its game
    // from the first frame rather than "Download".
    let named = title
        .filter(|t| !is_placeholder(t, slug.as_deref()))
        .or_else(|| file_name_in_link(&url).and_then(|n| title_in_file_name(&n)));
    // At the back of the queue.
    let queue_order = state.list.lock().map(|l| l.iter().map(|d| d.queue_order).max().unwrap_or(0) + 1).unwrap_or(1);
    // Two library folders or more: the player is asked which one, unless it
    // came from another device (nobody may be at this PC) or the game is
    // already installed (an update goes where it is).
    let installed = slug.as_ref().is_some_and(|s| library::load(app).is_ok_and(|games| games.iter().any(|g| g.slug.as_ref() == Some(s))));
    // A finished preload's release (preload.rs) goes in by itself, where the
    // preload is: nobody pressed anything, so nothing is asked.
    let asks = from_here && !url.starts_with("kdn:");
    let ask_folder = asks && asks_for_folder(&crate::settings::load(app), installed);
    let item = Download {
        ask_folder,
        may_ask_parts: asks && !installed && mirror.is_none(),
        id: id.clone(),
        queue_order,
        meta: CatalogMeta {
            title: named.or_else(|| slug.clone()).unwrap_or_else(|| UNNAMED.into()),
            ..Default::default()
        },
        slug,
        url,
        added_at: now(),
        mirror,
        release,
        ..Default::default()
    };
    state.list.lock().map_err(|_| "download list lock poisoned")?.insert(0, item);
    // Shown first, saved second: the row (and the folder question) must not
    // wait for a busy disk.
    emit(app, true);
    // How long the row took to show, beside how many rows there are: the
    // folder question was said to come slower as the history grew (plan 05).
    let rows = state.list.lock().map(|l| l.len()).unwrap_or(0);
    crate::logging::info("download", &format!("queued {id} in {} ms ({rows} rows, ask_folder {ask_folder})", started.elapsed().as_millis()));
    // The whole list written and flushed to the disk: the likeliest slow step.
    let saving = Instant::now();
    let saved = persist_checked(app);
    if saving.elapsed() > SLOW_SAVE {
        crate::logging::warn("download", &format!("saving the queue for {id} took {} ms ({rows} rows)", saving.elapsed().as_millis()));
    }
    if let Err(e) = saved {
        if let Ok(mut list) = state.list.lock() { list.retain(|d| d.id != id); }
        emit(app, true);
        return Err(format!("Could not save the download queue: {e}"));
    }
    let _ = app.emit("download-started", id.clone());
    if !ask_folder {
        start(app.clone(), id);
    }
    Ok(())
}

/// Saving the queue for longer than this is said in the log (plan 05).
const SLOW_SAVE: std::time::Duration = std::time::Duration::from_millis(100);

/// Queue the games of a collection, in order, into `library_dir` (none is the
/// default folder). Each takes its place like any download and gets its link
/// at its turn. One already on its way is left as it is. How many were queued.
pub fn enqueue_collection<R: Runtime>(app: &AppHandle<R>, games: &[crate::collections::Game], library_dir: Option<String>) -> Result<usize, String> {
    // A version kryo.to no longer allows (required.rs) starts nothing new.
    crate::required::refuse()?;
    let state = app.state::<Downloads>();
    let mut added: Vec<String> = Vec::new();
    {
        let mut list = state.list.lock().map_err(|_| "download list lock poisoned")?;
        let mut order = list.iter().map(|d| d.queue_order).max().unwrap_or(0);
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        for (n, g) in games.iter().enumerate() {
            let going = |d: &Download| d.slug.as_deref() == Some(g.slug.as_str()) && matches!(d.status, Status::Queued | Status::Resolving | Status::Downloading | Status::Verifying | Status::Extracting | Status::Paused);
            if list.iter().any(going) {
                continue;
            }
            order += 1;
            let id = format!("dl-{stamp}-{n}");
            added.push(id.clone());
            list.insert(0, Download {
                id,
                queue_order: order,
                slug: Some(g.slug.clone()),
                added_at: now(),
                total: g.size_bytes,
                library_dir: library_dir.clone(),
                mint_at_turn: true,
                meta: CatalogMeta { title: g.title.clone(), cover: g.cover.clone(), nsfw: g.nsfw, ..Default::default() },
                ..Default::default()
            });
        }
    }
    if let Err(e) = persist_checked(app) {
        if let Ok(mut list) = state.list.lock() {
            list.retain(|d| !added.contains(&d.id));
        }
        return Err(format!("Could not save the download queue: {e}"));
    }
    emit(app, true);
    for id in &added {
        start(app.clone(), id.clone());
    }
    Ok(added.len())
}

/// What a row added from a game's Add-ons & DLC card says when kryo.to wants
/// Cloudflare's check, which only its page can pass. The game's download
/// window opens with it; Download there carries this row on (`waiting_addon`).
pub const ADDON_CHALLENGE: &str = "kryo.to wants a check only its download window can pass. Press Download on it there and it carries on here.";

/// The download window opens once for a game's add-ons refused together
/// ("Add all DLC"), not once per add-on.
fn open_window_once(slug: &str) -> bool {
    static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    let Ok(mut last) = LAST.lock() else { return true };
    if last.as_ref().is_some_and(|(s, at)| s == slug && at.elapsed() < std::time::Duration::from_secs(60)) {
        return false;
    }
    *last = Some((slug.to_string(), Instant::now()));
    true
}

/// An add-on queued from a game's card that stopped on Cloudflare's check
/// (`ADDON_CHALLENGE`), which the link `url` from that game's download window
/// is for: a DLC by its name in the file. That row carries on with the link.
fn waiting_addon(list: &[Download], url: &str, slug: Option<&str>) -> Option<String> {
    let label = dlc_label(&file_name_in_link(url)?)?;
    list.iter()
        .filter(|d| d.status == Status::Failed && d.addon_release.is_some() && d.mirror.is_none() && d.received == 0)
        // This text, or the one before it (0.3.1 to 0.3.8): both name the window.
        .filter(|d| d.error.as_deref().is_some_and(|e| e.contains("download window")) && slug.is_some() && d.slug.as_deref() == slug)
        .find(|d| d.addon.as_deref().is_some_and(|a| a.trim().eq_ignore_ascii_case(label.trim())))
        .map(|d| d.id.clone())
}

/// One of a game's add-ons, as its Add-ons & DLC card asks for it.
pub struct AddonRequest {
    /// The add-on's release id on kryo.to.
    pub release: String,
    /// Its label there ("DLC: Firebird", "Japanese language pack").
    pub label: String,
    /// kind `repair`: applied under the repair journal (`addons::install_fix`).
    pub repair: bool,
    /// Only on mirrors: the page Kryoto downloads it from.
    pub mirror: Option<Mirror>,
    pub total: Option<u64>,
}

/// Queue an add-on for an installed game, straight from its card: no page,
/// no game to pick. Its link is minted at its turn, like a collection's games,
/// and it applies to `game` when it lands. Asked again while it is still
/// going (or after it failed), the same row carries on. Its download id.
pub fn enqueue_addon<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, req: AddonRequest) -> Result<String, String> {
    let state = app.state::<Downloads>();
    let slug = game.slug.clone().ok_or("This game is not from kryo.to.")?;
    let found = {
        let list = state.list.lock().map_err(|_| "download list lock poisoned")?;
        list.iter()
            .find(|d| d.slug.as_deref() == Some(slug.as_str()) && d.addon_release.as_deref() == Some(req.release.as_str()) && !matches!(d.status, Status::Installed | Status::Canceled))
            .map(|d| (d.id.clone(), d.status))
    };
    if let Some((id, status)) = found {
        if matches!(status, Status::Failed | Status::Paused) {
            requeue(app, &id)?;
        }
        return Ok(id);
    }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let id = format!("dl-{stamp}-addon-{}", req.release);
    let queue_order = state.list.lock().map(|l| l.iter().map(|d| d.queue_order).max().unwrap_or(0) + 1).unwrap_or(1);
    // Named as a DLC fetched from the Store is ("Forts DLC - Firebird"), so a
    // row in Downloads and the side rail says which add-on it is, not only
    // whose: seven DLC queued at once read as seven rows of the game itself.
    let title = match req.label.strip_prefix("DLC:").or_else(|| req.label.strip_prefix("dlc:")) {
        Some(name) => format!("{} DLC - {}", game.title, name.trim()),
        None => format!("{} - {}", game.title, req.label),
    };
    let item = Download {
        id: id.clone(),
        queue_order,
        slug: Some(slug),
        game_id: Some(game.id.clone()),
        added_at: now(),
        total: req.total,
        addon: Some(req.label),
        repair: req.repair,
        addon_release: Some(req.release),
        mint_at_turn: req.mirror.is_none(),
        url: req.mirror.as_ref().map(|m| m.page.clone()).unwrap_or_default(),
        mirror: req.mirror,
        // The game's own details: a version here means kryo.to is not asked
        // for the game's page (fill_meta), whose size is not this file's.
        meta: CatalogMeta {
            title,
            cover: game.cover.clone(),
            hero: game.hero.clone(),
            version: Some(game.version.clone().unwrap_or_default()),
            nsfw: game.nsfw,
            ..Default::default()
        },
        ..Default::default()
    };
    state.list.lock().map_err(|_| "download list lock poisoned")?.insert(0, item);
    if let Err(e) = persist_checked(app) {
        if let Ok(mut list) = state.list.lock() {
            list.retain(|d| d.id != id);
        }
        return Err(format!("Could not save the download queue: {e}"));
    }
    emit(app, true);
    start(app.clone(), id.clone());
    Ok(id)
}

/// Queue other DLC and languages for an installed KDN game (kdn.rs
/// `kdn_set_parts`). It is a KDN row or nothing: the mirrors' archive cannot
/// leave a part out. A kept build stays the one it is.
pub(crate) fn enqueue_parts<R: Runtime>(app: &AppHandle<R>, slug: String, game: &LibraryGame, parts: Vec<String>) -> Result<String, String> {
    crate::required::refuse()?;
    let state = app.state::<Downloads>();
    let url = format!("kdn:{slug}");
    let id = format!("dl-{}-parts", SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    {
        let mut list = state.list.lock().map_err(|_| "download list lock poisoned")?;
        if list.iter().any(|d| d.slug.as_deref() == Some(slug.as_str()) && d.addon.is_none() && matches!(d.status, Status::Queued | Status::Resolving | Status::Downloading | Status::Verifying | Status::Extracting)) {
            return Err("This game is in Downloads already. Change its DLC and languages once that is done.".into());
        }
        // An earlier change that stopped part way: this one says it all.
        list.retain(|d| !(d.url == url && d.slug.as_deref() == Some(slug.as_str()) && d.parts.is_some() && matches!(d.status, Status::Paused | Status::Failed)));
        let queue_order = list.iter().map(|d| d.queue_order).max().unwrap_or(0) + 1;
        list.insert(
            0,
            Download {
                id: id.clone(),
                queue_order,
                url,
                release: game.pinned_version.clone(),
                parts: Some(parts),
                added_at: now(),
                meta: CatalogMeta { title: game.title.clone(), cover: game.cover.clone(), ..Default::default() },
                slug: Some(slug),
                ..Default::default()
            },
        );
    }
    emit(app, true);
    if let Err(e) = persist_checked(app) {
        if let Ok(mut list) = state.list.lock() {
            list.retain(|d| d.id != id);
        }
        emit(app, true);
        return Err(format!("Could not save the download queue: {e}"));
    }
    let _ = app.emit("download-started", id.clone());
    start(app.clone(), id.clone());
    Ok(id)
}

/// The answer to "which DLC and languages?" for a waiting download; none: the
/// usual ones.
#[tauri::command(async)]
pub fn download_pick_parts<R: Runtime>(app: AppHandle<R>, id: String, parts: Option<Vec<String>>) -> Result<(), String> {
    edit(&app, &id, |d| {
        d.parts = parts;
        d.may_ask_parts = false;
        d.ask_parts = false;
    })
    .ok_or("That download is gone.")?;
    persist(&app);
    emit(&app, true);
    Ok(())
}

/// Before a new install takes its place in the queue: which DLC and languages,
/// when its release has any. Waits for the answer, with the queue going past
/// it. False: paused or cancelled meanwhile.
async fn ask_for_parts<R: Runtime>(app: &AppHandle<R>, id: &str, client: &reqwest::Client, flag: &AtomicU8) -> bool {
    let Some(item) = edit(app, id, |_| {}).filter(|d| d.may_ask_parts && d.parts.is_none()) else { return true };
    match crate::kdn::choices_of_row(app, client, &item).await {
        Ok(choices) if !choices.parts.is_empty() => {}
        Ok(_) => return true,
        // The install asks kryo.to again itself, and says what is wrong if it still is.
        Err(e) => {
            crate::logging::warn("kdn", &format!("{id}: its DLC and languages could not be read ({e}); the usual ones"));
            return true;
        }
    }
    edit(app, id, |d| d.ask_parts = d.parts.is_none());
    emit(app, true);
    while edit(app, id, |_| {}).is_some_and(|d| d.ask_parts) {
        if flag.load(Ordering::SeqCst) != RUN {
            edit(app, id, |d| d.ask_parts = false);
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    flag.load(Ordering::SeqCst) == RUN
}

/// Whether a new download asks where to install. Pure, for the tests.
pub fn asks_for_folder(settings: &crate::settings::Settings, installed: bool) -> bool {
    settings.ask_install_folder && !installed && crate::settings::all_folders(settings).len() > 1
}

/// The answer to "where should it go?": `folder` is one of the library
/// folders. `always_default` stops the question for good (Settings > Storage
/// can turn it back on). Then the download takes its place in the queue.
// `async`: off the window's thread, as it saves the settings and the queue.
#[tauri::command(async)]
pub fn download_pick_folder(app: AppHandle, id: String, folder: String, always_default: bool) -> Result<(), String> {
    // The answer starts the download: not on a version kryo.to no longer
    // allows (required.rs). The question stays for after the update.
    crate::required::refuse()?;
    let mut settings = crate::settings::load(&app);
    let folders = crate::settings::all_folders(&settings);
    let folder = folders.iter().find(|f| crate::settings::same_path(f, &folder)).cloned().ok_or("That is not one of your library folders.")?;
    if always_default && settings.ask_install_folder {
        settings.ask_install_folder = false;
        crate::settings::write(&app, &settings)?;
    }
    let chosen = (!crate::settings::same_path(&folder, &settings.library_dir)).then_some(folder.clone());
    // If the player picked a different folder while a HatchZip in-place unpack
    // had already started in the old folder (or left a staging folder behind),
    // clean up the old staging folder and partially-eaten archive so tens of GB
    // are never orphaned on the old drive.
    let old = edit(&app, &id, |_| {}).ok_or("That download is gone.")?;
    let folder_changed = old.library_dir.as_deref() != chosen.as_deref();
    if folder_changed {
        let old_staging = old.staging.clone();
        let mid_hatchzip = !old.archive_path.is_empty() && crate::hatchzip::resumes(Path::new(&old.archive_path));
        if let Some(dir) = old_staging {
            throw_away(PathBuf::from(dir));
        }
        if mid_hatchzip {
            discard(&app, &id);
        }
        edit(&app, &id, |d| d.staging = None);
    }
    edit(&app, &id, |d| {
        d.library_dir = chosen;
        d.ask_folder = false;
    })
    .ok_or("That download is gone.")?;
    persist(&app);
    emit(&app, true);
    match edit(&app, &id, |_| {}).map(|d| d.status) {
        Some(Status::Queued) => start(app.clone(), id),
        // "Choose another folder" under a download that stopped for room
        // (src/downloads/DownloadsPage.tsx): it carries on in the new one.
        Some(Status::Failed | Status::Paused) => requeue(&app, &id)?,
        _ => {}
    }
    Ok(())
}

/// The library folder of one download's run: the one the player picked for it,
/// made again when only the folder is gone, else the default. A picked folder
/// that cannot be reached (its drive is not there) stops the download: it went
/// to the default folder without a word, so 110 GB meant for D: landed on C:
/// (KB-0381).
fn folder_for(picked: Option<&str>, default: &str) -> Result<String, String> {
    let Some(dir) = picked else { return Ok(default.to_string()) };
    if Path::new(dir).is_dir() || std::fs::create_dir_all(dir).is_ok() {
        return Ok(dir.to_string());
    }
    crate::logging::warn("download", "the folder picked for a download cannot be reached; it stopped instead of using the default folder");
    Err(format!("The folder picked for this game, {dir}, cannot be reached. Connect its drive and press Retry, or choose another folder."))
}

/// The library game this not-yet-started download would install again: the
/// same kryo.to page at the same build, still on disk.
fn installed_build<R: Runtime>(app: &AppHandle<R>, d: &Download) -> Option<LibraryGame> {
    if d.received > 0 || !d.archive_path.is_empty() {
        return None;
    }
    let games = crate::library::load(app).ok()?;
    let game = installed_build_in(&games, d)?;
    Path::new(&game.install_dir).is_dir().then(|| game.clone())
}

/// The library entry that already holds the very build this download asks
/// for. The build asked for is the release picked (`release`), else what
/// kryo.to said the current build is (`meta.version`, fetched for this
/// request). A row reused after a failed try starts with neither (see
/// `take_request`), so an old answer never speaks for a new request: that is
/// how an update was once thrown away as "already installed".
fn installed_build_in<'a>(games: &'a [LibraryGame], d: &Download) -> Option<&'a LibraryGame> {
    let slug = d.slug.as_deref()?;
    let version = d.release.as_deref().or(d.meta.version.as_deref())?;
    // A file whose hash is known and is not the one installed is another
    // upload of that build (replaced on kryo.to): an update, not the same one.
    // A game from the player's own file matched nothing kryo.to lists, so
    // whatever its name said, kryo.to's file is never the one installed: its
    // Update was thrown away here as "already installed".
    let same_file = |g: &LibraryGame| match (g.build_sha.as_deref(), d.sha256.as_deref()) {
        _ if g.unverified => false,
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => true,
    };
    // Half of one build and half of another is neither.
    games.iter().find(|g| g.slug.as_deref() == Some(slug) && g.going_in.is_none() && g.version.as_deref() == Some(version) && same_file(g))
}

/// A row reused for a new Download press takes the new request whole: the
/// release asked for now (none means the current build), and none of what
/// kryo.to said about the old request. `run` asks kryo.to again when
/// `meta.version` is unset, so the row is named and sized for the build it
/// is now fetching.
fn take_request(d: &mut Download, release: Option<String>) {
    d.release = release;
    let title = std::mem::take(&mut d.meta.title);
    d.meta = CatalogMeta { title, ..Default::default() };
    // A row with bytes on disk keeps its size: every range of a resume is
    // checked against it (`same_file`). One with nothing kept starts fresh.
    if d.received == 0 && d.archive_path.is_empty() {
        d.total = None;
    }
}

/// A paused or failed download of the same file as `url` (our own, from the
/// same game page), with bytes on disk worth keeping.
fn unfinished_copy(state: &Downloads, url: &str, slug: Option<&str>) -> Option<String> {
    let name = safe_name(&file_name_in_link(url)?);
    let running = state.controls.lock().ok()?.keys().cloned().collect::<Vec<_>>();
    let list = state.list.lock().ok()?;
    list.iter()
        .filter(|d| matches!(d.status, Status::Paused | Status::Failed) && !running.contains(&d.id))
        .filter(|d| d.mirror.is_none() && d.received > 0 && !d.archive_path.is_empty())
        .filter(|d| slug.is_none() || d.slug.as_deref() == slug)
        .find(|d| d.file_name.eq_ignore_ascii_case(&name))
        .map(|d| d.id.clone())
}

/// A failed download of this game with nothing on disk to carry on from.
fn failed_copy(state: &Downloads, slug: Option<&str>) -> Option<String> {
    let slug = slug?;
    let running = state.controls.lock().ok()?.keys().cloned().collect::<Vec<_>>();
    let list = state.list.lock().ok()?;
    list.iter()
        .filter(|d| d.status == Status::Failed && !running.contains(&d.id))
        .filter(|d| d.mirror.is_none() && d.received == 0 && d.archive_path.is_empty() && !is_dlc_link(&d.url))
        .find(|d| d.slug.as_deref() == Some(slug))
        .map(|d| d.id.clone())
}

fn start<R: Runtime>(app: AppHandle<R>, id: String) {
    let flag = Arc::new(AtomicU8::new(RUN));
    if let Ok(mut c) = app.state::<Downloads>().controls.lock() {
        c.insert(id.clone(), flag.clone());
    }
    tauri::async_runtime::spawn(async move {
        let result = run(&app, &id, &flag).await;
        if let Ok(mut c) = app.state::<Downloads>().controls.lock() {
            c.remove(&id);
        }
        match result {
            Ok(()) => {}
            Err(e) => {
                let e = explain_os_error(e);
                // A full disk is the player's to fix and the message says how:
                // in this PC's log, not in the reports to kryo.to, where it was
                // a third of everything sent. So is a game still running, and
                // so is a row waiting for a sign-in, which carries on by itself.
                if e.starts_with("Not enough space") || e.ends_with(KEPT_FOR_RETRY) || waits_for_sign_in(&e) {
                    crate::logging::warn("download", &format!("{id}: {e}"));
                } else {
                    crate::logging::error("download", &format!("{id}: {e}"));
                }
                set_status(&app, &id, Status::Failed, Some(e))
            }
        }
        queue_ended(&app, &id);
    });
}

/* ── when the downloads finish (suggestion #81) ────────────── */

/// What the PC does once the queue is done: picked on the Downloads page for
/// this queue only (never saved, so it cannot surprise anyone next time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AfterAll {
    /// Start the game whose install ended the queue.
    Start,
    Sleep,
    Shutdown,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhenDone {
    pub action: Option<AfterAll>,
    /// While counting down: when it happens (seconds since 1970).
    pub at: Option<u64>,
    /// While counting down to `Start`: the library game it starts.
    pub game_id: Option<String>,
    /// Bumped on every change, so a countdown that was cancelled never acts.
    #[serde(skip)]
    round: u64,
}

static WHEN_DONE: Mutex<WhenDone> = Mutex::new(WhenDone { action: None, at: None, game_id: None, round: 0 });

/// Seconds between the last download finishing and the PC going to sleep or
/// shutting down: time to see it and press Cancel.
const WHEN_DONE_WAIT: u64 = 60;
/// Before a game starts by itself: nothing is lost if it does, so less.
const START_WAIT: u64 = 10;

fn when_done_now() -> WhenDone {
    WHEN_DONE.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn set_when_done<R: Runtime>(app: &AppHandle<R>, f: impl FnOnce(&mut WhenDone)) -> WhenDone {
    let state = {
        let mut w = WHEN_DONE.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut w);
        w.round += 1;
        w.clone()
    };
    let _ = app.emit("downloads-when-done", &state);
    state
}

/// Whether anything in the list is still to do: running, or queued with a task.
fn work_left<R: Runtime>(app: &AppHandle<R>) -> bool {
    let state = app.state::<Downloads>();
    let alive: Vec<String> = state.controls.lock().map(|c| c.keys().cloned().collect()).unwrap_or_default();
    let Ok(list) = state.list.lock() else { return true };
    list.iter().any(|d| {
        matches!(d.status, Status::Resolving | Status::Downloading | Status::Verifying | Status::Extracting)
            || (d.status == Status::Queued && alive.contains(&d.id))
    })
}

/// A download's task ended. When it finished (installed, or failed for good),
/// nothing else is left to do and the player asked for it, the countdown to
/// sleep or shut down starts. A pause or a cancel never starts it.
fn queue_ended<R: Runtime>(app: &AppHandle<R>, id: &str) {
    let Some(action) = when_done_now().action else { return };
    if when_done_now().at.is_some() || work_left(app) {
        return;
    }
    let Some(ended) = edit(app, id, |_| {}).filter(|d| ends_the_queue(action, d)) else { return };
    let wait = if action == AfterAll::Start { START_WAIT } else { WHEN_DONE_WAIT };
    let game_id = ended.game_id.clone().filter(|_| action == AfterAll::Start);
    let starting = format!("starting {}", ended.meta.title);
    let what = match action {
        AfterAll::Start => starting.as_str(),
        AfterAll::Sleep => "going to sleep",
        AfterAll::Shutdown => "shutting down",
    };
    // A game being played is never cut off: the choice is dropped instead.
    let playing = app.try_state::<library::Running>().is_some_and(|r| r.0.lock().map(|m| !m.is_empty()).unwrap_or(false));
    if playing {
        set_when_done(app, |w| *w = WhenDone::default());
        let _ = app.emit("notify", Notice::new("Downloads finished", &format!("Not {what}: a game is running."), None));
        return;
    }
    let state = set_when_done(app, |w| {
        w.at = Some(now() + wait);
        w.game_id = game_id.clone();
    });
    crate::logging::info("download", &format!("queue finished; {what} in {wait} s unless cancelled"));
    let _ = app.emit(
        "notify",
        Notice::new(&format!("Downloads finished: {what} in {wait} s"), "Cancel it on the Downloads page.", None),
    );
    // In front, on the Downloads page, where Cancel is.
    crate::system::show_main(app);
    let _ = app.emit_to("main", "tray-go", "downloads");
    let (app, what) = (app.clone(), what.to_string());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        let now_state = when_done_now();
        if now_state.round != state.round || now_state.action != Some(action) {
            return;
        }
        // Something new started meanwhile: it waits for that one instead.
        if work_left(&app) {
            set_when_done(&app, |w| {
                w.at = None;
                w.game_id = None;
            });
            return;
        }
        set_when_done(&app, |w| *w = WhenDone::default());
        crate::logging::info("download", &format!("queue finished: {what}"));
        // Through the window's own Play, so everything it asks first still is.
        if let Some(game_id) = game_id {
            let _ = app.emit_to("main", "store-play", game_id);
            return;
        }
        if let Err(e) = power_off(action) {
            crate::logging::error("download", &format!("{what} failed: {e}"));
            let _ = app.emit("notify", Notice::new(&format!("Could not finish {what}"), &e, None));
        }
    });
}

/// Whether a download that ended in this state sets the choice off. A pause or
/// a cancel never does; a game only starts when it is really there.
fn ends_the_queue(action: AfterAll, d: &Download) -> bool {
    match d.status {
        Status::Installed => action != AfterAll::Start || d.game_id.is_some(),
        Status::Failed => action != AfterAll::Start,
        _ => false,
    }
}

/// Sleep or shut the PC down, the way the system's own menu does: programs
/// get to close themselves, nothing is forced.
fn power_off(action: AfterAll) -> Result<(), String> {
    #[cfg(windows)]
    {
        match action {
            AfterAll::Start => Ok(()),
            AfterAll::Shutdown => {
                use std::os::windows::process::CommandExt;
                let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
                let status = std::process::Command::new(PathBuf::from(system).join(r"System32\shutdown.exe"))
                    .args(["/s", "/t", "0"])
                    .creation_flags(0x0800_0000)
                    .status()
                    .map_err(|e| e.to_string())?;
                if status.success() { Ok(()) } else { Err(format!("shutdown.exe answered {status}")) }
            }
            AfterAll::Sleep => {
                // Every account holds the right to sleep the PC, switched off
                // until a program switches it on.
                enable_shutdown_privilege();
                // SAFETY: plain flags; sleep (not hibernate), wake events left as they are.
                let ok = unsafe { windows_sys::Win32::System::Power::SetSuspendState(0, 0, 0) };
                if ok != 0 { Ok(()) } else { Err(std::io::Error::last_os_error().to_string()) }
            }
        }
    }
    #[cfg(not(windows))]
    {
        // logind, through systemd or elogind: what a desktop's own menu asks.
        let verb = match action {
            AfterAll::Start => return Ok(()),
            AfterAll::Sleep => "suspend",
            AfterAll::Shutdown => "poweroff",
        };
        let mut last = String::from("no systemctl or loginctl");
        for tool in ["systemctl", "loginctl"] {
            let mut cmd = std::process::Command::new(tool);
            cmd.arg(verb);
            #[cfg(target_os = "linux")]
            crate::linux_open::clean(&mut cmd);
            match cmd.output() {
                Ok(out) if out.status.success() => return Ok(()),
                Ok(out) => last = format!("{tool} {verb}: {}", String::from_utf8_lossy(&out.stderr).trim()),
                Err(e) => last = format!("{tool}: {e}"),
            }
        }
        Err(last)
    }
}

/// Switch on this process's SeShutdownPrivilege, which `SetSuspendState` needs.
#[cfg(windows)]
fn enable_shutdown_privilege() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LUID};
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
        TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: the token is opened, used and closed here; every pointer is to a local.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut luid = LUID { LowPart: 0, HighPart: 0 };
        let ok = LookupPrivilegeValueW(std::ptr::null(), SE_SHUTDOWN_NAME, &mut luid) != 0 && {
            let wanted = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
            AdjustTokenPrivileges(token, 0, &wanted, 0, std::ptr::null_mut(), std::ptr::null_mut()) != 0
        };
        CloseHandle(token);
        ok
    }
}

/// The Downloads page's "When downloads finish" choice: `None` is do nothing,
/// and also cancels a countdown that has started.
#[tauri::command]
pub fn downloads_when_done(app: AppHandle, action: Option<AfterAll>) -> WhenDone {
    set_when_done(&app, |w| {
        w.action = action;
        w.at = None;
        w.game_id = None;
    })
}

#[tauri::command]
pub fn downloads_when_done_get() -> WhenDone {
    when_done_now()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    title: String,
    body: String,
    game_id: Option<String>,
    /// Which of the app's sounds goes with it (`src/lib/sound-recipes.ts`);
    /// none means the plain notification one.
    #[serde(skip_serializing_if = "Option::is_none")]
    sound: Option<&'static str>,
    /// What a click on it over a game opens (overlay_notices.rs `about`): an
    /// achievement's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    about: Option<String>,
}

impl Notice {
    pub fn new(title: &str, body: &str, game_id: Option<String>) -> Self {
        Self { title: title.into(), body: body.into(), game_id, sound: None, about: None }
    }

    pub fn sound(mut self, sound: &'static str) -> Self {
        self.sound = Some(sound);
        self
    }

    pub fn about(mut self, about: &str) -> Self {
        self.about = Some(about.into());
        self
    }
}

/// The kryo.to game whose title is exactly `name` (letters and digits
/// compared, case aside), from the site's search. Only an exact match: a
/// download filed under the wrong game would install as it.
pub(crate) async fn find_slug(client: &reqwest::Client, endpoint: &str, name: &str) -> Option<String> {
    let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let wanted = squash(name);
    if wanted.is_empty() {
        return None;
    }
    let q: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
    let res = client.get(format!("{endpoint}/api/games/search?q={q}&limit=8")).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let json: serde_json::Value = res.json().await.ok()?;
    json["results"]
        .as_array()?
        .iter()
        .find(|g| g["title"].as_str().is_some_and(|t| squash(t) == wanted))
        .and_then(|g| g["slug"].as_str())
        .filter(|s| !s.is_empty() && s.len() <= 160 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .map(str::to_ascii_lowercase)
}

/// `GET <base>/api/games/<slug><rest>` for a download row's game, through the
/// app's memory of games taken off kryo.to (catalog_gone.rs): a game that
/// answered 404 or 410 in the last day is not asked again, and a new such
/// answer is remembered. `None` for a removed game or an unreachable site.
async fn ask_about_game<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, base: &str, slug: &str, rest: &str) -> Option<reqwest::Response> {
    if crate::catalog_gone::is_gone(app, slug) {
        return None;
    }
    let url = format!("{base}/api/games/{slug}{rest}");
    let ech_client = crate::net::ech_for(&url)
        .and_then(|_| crate::net::kryoto_tls(&url, client_builder()).build().ok());
    let mut req = ech_client.as_ref().unwrap_or(client).get(&url);
    if let Some(token) = crate::phone::bearer(app) {
        req = req.bearer_auth(token);
    }
    let res = req.send().await.ok()?;
    if crate::catalog_gone::says_gone(res.status().as_u16()) {
        crate::catalog_gone::set(app, slug, true);
        return None;
    }
    Some(res)
}

pub(crate) async fn fetch_meta(client: &reqwest::Client, endpoint: &str, slug: &str) -> Option<CatalogMeta> {
    let res = client.get(format!("{endpoint}/api/games/{slug}")).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let json: serde_json::Value = res.json().await.ok()?;
    Some(meta_from_api(&json))
}

/// A `/api/games/<slug>` answer: the game, with its `art` (real, resolved
/// URLs from kryo.to) over anything guessed from the game row.
pub fn meta_from_api(json: &serde_json::Value) -> CatalogMeta {
    let mut meta = meta_from_json(&json["game"]);
    let art = |k: &str| json["art"][k].as_str().map(str::trim).filter(|v| !v.is_empty()).map(String::from);
    if json["art"].is_object() {
        meta.hero = art("hero").or(meta.hero);
        meta.logo = art("logo");
        meta.header = art("header").or(meta.header);
        meta.cover = art("capsule").or(meta.cover);
    }
    meta
}

pub fn meta_from_json(g: &serde_json::Value) -> CatalogMeta {
    let s = |k: &str| g[k].as_str().map(str::trim).filter(|v| !v.is_empty()).map(String::from);
    // A Steam branch listed as its own game carries a suffix ("2027330x");
    // Steam's art is under the number alone.
    let appid = s("steam_appid").map(|a| a.chars().take_while(char::is_ascii_digit).collect::<String>()).filter(|a| !a.is_empty());
    let entries: Vec<LaunchEntry> = serde_json::from_value(g["game_launch_options"]["available"].clone())
        .unwrap_or_default();
    CatalogMeta {
        title: s("title").unwrap_or_default(),
        cover: s("cover_vertical").or_else(|| s("cover")),
        // The legacy Steam path is only a guess (it 404s for every app with
        // hashed art); `meta_from_api` replaces it with the real one.
        hero: s("hero_image_override")
            .or_else(|| g["screenshots"][0].as_str().map(String::from))
            .or_else(|| appid.map(|a| format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{a}/library_hero.jpg"))),
        logo: None,
        header: s("cover_horizontal").or_else(|| s("cover")),
        executable: s("game_executable_path").unwrap_or_default(),
        default_args: s("game_executable_args").unwrap_or_default(),
        entries: entries.into_iter().filter(LaunchEntry::is_windows).collect(),
        source: s("source"),
        version: s("version"),
        short: s("short"),
        developer: s("developer"),
        nsfw: g["nsfw"].as_bool().unwrap_or(false),
        steam_branch: s("steam_branch"),
        size_bytes: g["download_size_bytes"].as_u64(),
        install_bytes: g["size"].as_str().and_then(crate::addons::size_bytes),
        vr: crate::vr::kind_of(&g["vr"]),
    }
}

/// `attachment; filename*=UTF-8''Captain%20Hardcore%20-%20Kryoto.7z`, or the
/// plain `filename="..."` form.
pub fn filename_from_disposition(value: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    if let Some(at) = lower.find("filename*=") {
        let raw = value[at + 10..].split(';').next()?.trim();
        let encoded = raw.rsplit("''").next()?.trim_matches('"');
        let decoded: String = url::form_urlencoded::parse(format!("x={}", encoded.replace('+', "%2B")).as_bytes())
            .next()
            .map(|(_, v)| v.into_owned())?;
        return Some(decoded);
    }
    if let Some(at) = lower.find("filename=") {
        let raw = value[at + 9..].split(';').next()?.trim().trim_matches('"');
        if !raw.is_empty() {
            return Some(raw.to_string());
        }
    }
    None
}

/// A game's name from its archive's: `Captain Hardcore - Kryoto.7z` is
/// "Captain Hardcore" - the extension and the `- Kryoto` signature every
/// release file carries come off.
/// A download that started with no game to name it after (no page, no
/// catalog answer yet) reads "Download" in the list and its notices. Once the
/// file's own name is known, that is a better name than none.
fn name_from_file(d: &mut Download) {
    if is_placeholder(&d.meta.title, d.slug.as_deref()) {
        if let Some(title) = title_in_file_name(&d.file_name) {
            d.meta.title = title;
        }
    }
}

pub fn title_from_file(name: &str) -> String {
    title_in_file_name(name).unwrap_or_else(|| "Game".into())
}

/// The game's name in a release file's name, or `None` when the name says
/// nothing: a server that sent no file name leaves the last piece of the
/// address - `download`, `file`, a signed token - and none of those is a game.
pub fn title_in_file_name(name: &str) -> Option<String> {
    let name = name.trim();
    // Only a short, known archive extension is an extension: a token's dot
    // splits it into two long runs, and "Portal 2.5" is not "Portal 2".
    let stem = match name.rsplit_once('.') {
        Some((stem, ext)) if (1..=4).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) => stem,
        _ => name,
    }
    .trim();
    let lower = stem.to_ascii_lowercase();
    let stem = if lower.ends_with("- kryoto") { stem[..stem.len() - "- kryoto".len()].trim() } else { stem };
    const GENERIC: [&str; 9] = ["download", "downloads", "file", "files", "game", "archive", "release", "d", "attachment"];
    if stem.is_empty() || GENERIC.iter().any(|g| stem.eq_ignore_ascii_case(g)) {
        return None;
    }
    // A token or a hash: one long word of letters, digits, `-`, `_` and dots.
    let tokenish = stem.len() >= 24 && stem.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if tokenish {
        return None;
    }
    Some(stem.to_string())
}

/// A name that is safe as a single path component on every OS.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .collect();
    // Words that are only dots are `.`/`..` in disguise.
    let cleaned = cleaned
        .split_whitespace()
        .filter(|w| !w.chars().all(|c| c == '.'))
        .collect::<Vec<_>>()
        .join(" ");
    let cleaned = cleaned.trim_matches('.').trim().to_string();
    if cleaned.is_empty() { "Game".into() } else { cleaned.chars().take(120).collect() }
}

/// A game folder's name in plain letters: `Baldur’s Gate`, `Ōkami` and
/// `Pokémon™` become `Baldur's Gate`, `Okami` and `Pokemon`. Some games (and
/// the runtimes and anti-tamper they ship) fail to start from a path with a
/// curly quote or an accent in it, so a new install never gets one. What has
/// no plain spelling (a Japanese title) is left out; when nothing is left,
/// `fallback` (the kryo.to slug) names it.
pub fn plain_name(name: &str, fallback: Option<&str>) -> String {
    let out = latin(name);
    let named = out.chars().any(|c| c.is_ascii_alphanumeric());
    match fallback.filter(|_| !named) {
        Some(slug) => safe_name(slug),
        None => safe_name(&out),
    }
}

/// `name` in plain Latin letters (`Ōkami` is `Okami`, `Baldur’s` is
/// `Baldur's`), leaving out what has no plain spelling: a folder's name, and
/// what online-fix.me's Latin-only search can find a title by.
pub fn latin(name: &str) -> String {
    latin_with(name, |_| "")
}

/// `latin`, with `other` saying what a character with no plain spelling
/// becomes.
pub fn latin_with(name: &str, other: impl Fn(char) -> &'static str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii() {
            out.push(c);
            continue;
        }
        let plain = match c {
            '\u{2018}' | '\u{2019}' | '\u{201B}' | '\u{02BC}' | '\u{00B4}' | '\u{2032}' => "'",
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{00AB}' | '\u{00BB}' => "",
            '\u{2010}'..='\u{2015}' | '\u{2212}' => "-",
            '\u{2026}' => "...",
            '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{3000}' => " ",
            '\u{00D7}' => "x",
            '\u{00B2}' => "2",
            '\u{00B3}' => "3",
            '\u{00B9}' => "1",
            'À'..='Å' | 'Ā' | 'Ă' | 'Ą' => "A",
            'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
            'Æ' => "AE",
            'æ' => "ae",
            'Ç' | 'Ć' | 'Ĉ' | 'Ċ' | 'Č' => "C",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'Ď' | 'Đ' | 'Ð' => "D",
            'ď' | 'đ' | 'ð' => "d",
            'È'..='Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => "E",
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'Ĝ' | 'Ğ' | 'Ġ' | 'Ģ' => "G",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'Ĥ' | 'Ħ' => "H",
            'ĥ' | 'ħ' => "h",
            'Ì'..='Ï' | 'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' => "I",
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
            'Ĵ' => "J",
            'ĵ' => "j",
            'Ķ' => "K",
            'ķ' => "k",
            'Ĺ' | 'Ļ' | 'Ľ' | 'Ŀ' | 'Ł' => "L",
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
            'Ñ' | 'Ń' | 'Ņ' | 'Ň' => "N",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'Ò'..='Ö' | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' | 'Ơ' => "O",
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ơ' => "o",
            'Œ' => "OE",
            'œ' => "oe",
            'Ŕ' | 'Ŗ' | 'Ř' => "R",
            'ŕ' | 'ŗ' | 'ř' => "r",
            'Ś' | 'Ŝ' | 'Š' | 'Ş' | 'Ș' => "S",
            'ś' | 'ŝ' | 'š' | 'ş' | 'ș' => "s",
            'ß' => "ss",
            'Ţ' | 'Ť' | 'Ŧ' | 'Ț' => "T",
            'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
            'Þ' => "Th",
            'þ' => "th",
            'Ù'..='Ü' | 'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' | 'Ư' => "U",
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ư' => "u",
            'Ŵ' => "W",
            'ŵ' => "w",
            'Ý' | 'Ÿ' | 'Ŷ' => "Y",
            'ý' | 'ÿ' | 'ŷ' => "y",
            'Ź' | 'Ż' | 'Ž' => "Z",
            'ź' | 'ż' | 'ž' => "z",
            // ™, ®, ©, symbols and scripts with no plain spelling.
            _ => other(c),
        };
        out.push_str(plain);
    }
    out
}


/// The game's details from kryo.to, when the row has none yet.
async fn fill_meta<R: Runtime>(app: &AppHandle<R>, id: &str, client: &reqwest::Client, endpoint: &str) {
    let Some(item) = edit(app, id, |_| {}) else { return };
    if !item.meta.executable.is_empty() || item.meta.version.is_some() {
        return;
    }
    let Some(slug) = &item.slug else { return };
    let Some(res) = ask_about_game(app, client, endpoint, slug, "").await.filter(|r| r.status().is_success()) else { return };
    if let Some(meta) = res.json::<serde_json::Value>().await.ok().map(|json| meta_from_api(&json)) {
        edit(app, id, |d| {
            // The current release's size says nothing about another's.
            if d.release.is_none() {
                d.total = d.total.or(meta.size_bytes);
            }
            let named = std::mem::take(&mut d.meta.title);
            d.meta = meta;
            if d.meta.title.trim().is_empty() {
                d.meta.title = named;
            }
            if let Some(v) = d.release.clone() {
                d.meta.version = Some(v);
                d.meta.size_bytes = None;
            }
        });
        emit(app, true);
    }
}

/// Download pressed for the very build already in the library: point at the
/// game instead of fetching it a second time, and take the row away. A newer
/// build is an update and goes ahead.
async fn already_installed<R: Runtime>(app: &AppHandle<R>, id: &str, client: &reqwest::Client, endpoint: &str) -> bool {
    let Some(d) = edit(app, id, |_| {}) else { return false };
    // Other DLC and languages for the build that is here (`enqueue_parts`).
    if d.parts.is_some() && d.url.starts_with("kdn:") {
        return false;
    }
    let installed = installed_build(app, &d);
    // kryo.to is only asked when its answer changes what happens: a mirror page
    // names no file, so even a game not installed may be a second press.
    if installed.is_none() && d.mirror.is_none() {
        return false;
    }
    let json = downloads_json(app, client, endpoint, &d).await;
    // The same build number, but kryo.to's file is another one now (replaced,
    // or a new upload that has no number): that is an update, not a second press.
    let installed = installed.filter(|g| !json.as_ref().is_some_and(|j| replaced(j, g.build_sha.as_deref(), d.release.as_deref())));
    // "Get the files back" on the game's page: the same build again, over its folder.
    let installed = installed.filter(|g| !g.slug.as_deref().is_some_and(crate::antivirus::restoring));
    match row_kind(&d, json.as_ref()) {
        // An add-on shares its game's page and build, so a DLC for an up-to-date
        // game read as the game itself, and its row was thrown away unapplied.
        FileKind::Addon(label) => {
            if !label.is_empty() {
                edit(app, id, |d| d.addon = Some(label));
            }
            return false;
        }
        // A mirror kryo.to says nothing about: settled once it is fetched
        // (`already_had`), when its name is known.
        FileKind::Unknown if d.mirror.is_some() => return false,
        _ => {}
    }
    if let Some(game) = installed {
        let body = format!("{} is already in your Library, on this build.", game.title);
        drop_row(app, id);
        let _ = app.emit("notify", Notice::new("Already installed", &body, Some(game.id)));
        return true;
    }
    if d.mirror.is_some() && game_already_going(app, &d) {
        drop_row(app, id);
        let _ = app.emit("notify", Notice::new("Already downloading", "That game is already in Downloads.", None));
        return true;
    }
    false
}

fn drop_row<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if let Ok(mut list) = app.state::<Downloads>().list.lock() {
        list.retain(|d| d.id != id);
    }
    persist(app);
    emit(app, true);
}

/// Another row is already fetching this row's game, not one of its add-ons.
fn game_already_going<R: Runtime>(app: &AppHandle<R>, d: &Download) -> bool {
    let state = app.state::<Downloads>();
    let Ok(list) = state.list.lock() else { return false };
    list.iter().any(|o| {
        o.id != d.id
            && o.slug == d.slug
            && o.addon.is_none()
            && !is_dlc_link(&o.url)
            && !is_dlc_file(&o.file_name)
            && matches!(o.status, Status::Queued | Status::Resolving | Status::Downloading | Status::Verifying | Status::Extracting)
    })
}

/// A mirror row that could not be placed before it was fetched, now that its
/// file is here: the game itself, at the build already installed, goes no further.
fn already_had<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    let Some(d) = edit(app, id, |_| {}) else { return false };
    // "Get the files back" (antivirus.rs): the same build, wanted over the folder.
    if d.mirror.is_none() || d.addon.is_some() || d.slug.as_deref().is_some_and(crate::antivirus::restoring) {
        return false;
    }
    let Ok(games) = crate::library::load(app) else { return false };
    let Some(game) = installed_build_in(&games, &d).filter(|g| Path::new(&g.install_dir).is_dir()) else { return false };
    let body = format!("{} is already in your Library, on this build.", game.title);
    let _ = app.emit("notify", Notice::new("Already installed", &body, Some(game.id.clone())));
    if let Some(path) = unshared_archive(app, &d) {
        let _ = std::fs::remove_file(path);
    }
    drop_row(app, id);
    true
}

/// A DLC's game and name, from its file's name or a row named after it. Two
/// namings are out there: Forge's `<game> DLC - <name> - Kryoto.7z`, and since
/// kryo.to 0.17.0 the name every download of a DLC is saved as,
/// `<game> - DLC <name> - kryoto.7z` (kryo.to `lib/dlc-addons.ts`). Knowing only
/// the first, Desktop 0.3.x took every newer DLC for its game: "Already
/// downloading" while the game was going, "Already installed" once it was in
/// (KB-0287).
pub fn dlc_parts(name: &str) -> Option<(String, String)> {
    let name = name.trim();
    let lower = name.to_ascii_lowercase();
    let (game, rest) = if let Some(at) = lower.find(" - dlc ") {
        (&name[..at], &name[at + " - dlc ".len()..])
    } else {
        let at = lower.find(" dlc - ")?;
        (&name[..at], &name[at + " dlc - ".len()..])
    };
    let rest = match rest.rsplit_once('.') {
        Some((stem, ext)) if (1..=4).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) => stem,
        _ => rest,
    };
    let rest = rest.trim();
    let dlc = if rest.to_ascii_lowercase().ends_with("- kryoto") { rest[..rest.len() - "- kryoto".len()].trim() } else { rest };
    let (game, dlc) = (game.trim(), dlc.trim());
    (!game.is_empty() && !dlc.is_empty()).then(|| (game.to_string(), dlc.to_string()))
}

fn is_dlc_file(name: &str) -> bool {
    dlc_parts(name).is_some()
}

fn is_dlc_link(url: &str) -> bool {
    file_name_in_link(url).is_some_and(|name| is_dlc_file(&name))
}

/// The label kryo.to gives a DLC, from its file's name.
pub(crate) fn dlc_label(file: &str) -> Option<String> {
    dlc_parts(file).map(|(_, name)| format!("DLC: {name}"))
}

/// Whether a press for `new` asks for what the row `going` already fetches. A
/// game's DLC sit on its page, so they are told apart by file: "Download all
/// DLC" sends them one after another, and only the first used to get in. A
/// mirror page names no file, so only the same page counts here; the rest is
/// settled when its turn to ask kryo.to comes (`already_installed`).
fn same_request(going: &Download, new: &str, new_is_mirror: bool) -> bool {
    if new_is_mirror {
        return going.mirror.as_ref().is_some_and(|m| m.page == new);
    }
    let going_addon = going.addon.is_some() || is_dlc_link(&going.url) || is_dlc_file(&going.file_name);
    match (going_addon, is_dlc_link(new)) {
        (false, false) => true,
        (true, true) => file_name_in_link(&going.url) == file_name_in_link(new),
        _ => false,
    }
}

/// What kryo.to's `/downloads` answer makes of a file or a mirror page.
#[derive(Debug, PartialEq)]
enum FileKind {
    /// One of the game's add-ons, with its label (empty when only its name says so).
    Addon(String),
    Game,
    Unknown,
}

fn file_kind(json: &serde_json::Value, file: Option<&str>, page: Option<&str>) -> FileKind {
    let list = |v: &serde_json::Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
    let named = |l: &serde_json::Value| file.is_some_and(|f| l["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(f)));
    for addon in list(json, "addons") {
        let by_page = page.is_some_and(|p| list(&addon, "pages").iter().any(|u| u.as_str() == Some(p)));
        if by_page || list(&addon, "links").iter().chain(list(&addon, "hashes").iter()).any(named) {
            return FileKind::Addon(addon["label"].as_str().unwrap_or("Add-on").to_string());
        }
    }
    let lists_it = |l: &serde_json::Value| named(l) || page.is_some_and(|p| l["url"].as_str() == Some(p));
    let in_a_release = list(json, "releases").iter().any(|r| list(r, "links").iter().chain(list(r, "hashes").iter()).any(lists_it));
    if in_a_release || list(json, "links").iter().any(lists_it) {
        return FileKind::Game;
    }
    FileKind::Unknown
}

/// What this row fetches. A DLC's link says so; anything else is asked of kryo.to.
/// `/api/games/<slug>/downloads` for this row's game, when it names one.
async fn downloads_json<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, endpoint: &str, d: &Download) -> Option<serde_json::Value> {
    let slug = d.slug.as_deref()?;
    let res = ask_about_game(app, client, endpoint, slug, "/downloads").await?;
    res.json::<serde_json::Value>().await.ok()
}

/// The build installed from an archive whose SHA-256 was `installed` is not
/// the one kryo.to has now: the release asked for (`release`), else the
/// current one, lists hashes and none is that one. Nothing known, nothing
/// replaced: an install from before the hash was kept, or a release with no
/// hash of its own, compares by version as before.
pub fn replaced(json: &serde_json::Value, installed: Option<&str>, release: Option<&str>) -> bool {
    let Some(installed) = installed.filter(|s| s.len() == 64) else { return false };
    let releases = json["releases"].as_array().cloned().unwrap_or_default();
    let picked = match release {
        Some(v) => releases.iter().find(|r| r["version"].as_str() == Some(v)),
        None => releases.iter().find(|r| r["primary"].as_bool() == Some(true)),
    };
    let hashes = picked.map(|r| &r["hashes"]).unwrap_or(&json["hashes"]);
    let list: Vec<String> = hashes.as_array().into_iter().flatten().filter_map(|h| h["sha256"].as_str()).map(str::to_ascii_lowercase).collect();
    !list.is_empty() && !list.iter().any(|h| h.eq_ignore_ascii_case(installed))
}

fn row_kind(d: &Download, json: Option<&serde_json::Value>) -> FileKind {
    if d.addon_release.is_some() || is_dlc_link(&d.url) {
        return FileKind::Addon(String::new());
    }
    let file = file_name_in_link(&d.url);
    let page = d.mirror.as_ref().map(|m| m.page.as_str());
    match json {
        Some(json) if file.is_some() || page.is_some() => file_kind(json, file.as_deref(), page),
        _ => FileKind::Unknown,
    }
}

/// A collection's row has reached its turn: its link now, minted for this
/// PC, or the mirror page when the game is only on mirrors.
///
/// Minted over one address family at a time, and the row remembers which
/// (`family`): the link is bound to that family's network, and the download
/// then connects over the same one. Left to the system, the mint and the
/// download could each take a different family, and dl.kryo.to refused the
/// link as made for another network (KB-0072).
async fn mint_link<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<(), String> {
    let d = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    if d.mirror.is_some() {
        return Ok(());
    }
    let mut unreachable = None;
    for family in route_families() {
        let session = crate::phone::session_over(app, Some(family_addr(family)))?;
        // An add-on from a game's Add-ons & DLC card: that release's own link.
        let minted = if let Some(release) = &d.addon_release {
            crate::phone::mint_release(app, &session, release, None).await.map(|url| crate::phone::Minted::Link { url, title: String::new() })
        } else if let Some(slug) = &d.slug {
            // The build this row fetches: an older one picked on the page
            // gets its own link again, not the newest build's.
            crate::phone::mint_version(app, &session, slug, d.release.as_deref(), None, true).await
        } else {
            return Err("This download has no game to ask kryo.to about.".into());
        };
        match minted {
            Ok(crate::phone::Minted::Link { url, .. }) => {
                edit(app, id, |d| {
                    d.url = url;
                    d.family = Some(family);
                });
            }
            Ok(crate::phone::Minted::Mirror { page, .. }) => {
                let host = crate::resolvers::classify(&page).map(|(_, h)| h.to_string()).unwrap_or_default();
                edit(app, id, |d| {
                    d.url = page.clone();
                    d.mirror = Some(Mirror { page, host });
                    d.family = None;
                });
            }
            // This family does not reach kryo.to from here: the next one.
            Err(crate::phone::MintError::Other(e)) if e.starts_with("Could not reach kryo.to") => {
                unreachable = Some(e);
                continue;
            }
            Err(crate::phone::MintError::Other(e)) => return Err(e),
            Err(crate::phone::MintError::SignedOut) => return Err(signed_out(app, &d)),
            // Cloudflare's check, which only the game's download window can
            // pass: it opens, and the link its Download mints carries this
            // row on (`waiting_addon`), as a refused game's does.
            Err(crate::phone::MintError::Challenge) if d.addon_release.is_some() => {
                if let Some(slug) = d.slug.as_deref().filter(|s| open_window_once(s)) {
                    let _ = app.emit_to("main", "store-download-page", slug.to_string());
                }
                return Err(ADDON_CHALLENGE.into());
            }
            Err(crate::phone::MintError::Challenge) => {
                // Update was pressed: its sheet opens, and the link its Download
                // mints carries this row on (`failed_copy`).
                if d.url.starts_with(RELEASE_URL) && !d.by_itself {
                    if let Some(slug) = d.slug.as_deref().filter(|s| open_window_once(s)) {
                        let _ = app.emit_to("main", "store-download-page", slug.to_string());
                    }
                }
                return Err(format!("kryo.to wants a check only its page can pass. Press Download on {}'s page, or Retry later.", d.meta.title));
            }
        }
        persist(app);
        return Ok(());
    }
    Err(unreachable.unwrap_or_else(|| "Could not reach kryo.to.".into()))
}

/// kryo.to does not know this app's account (a guest, or a session it no
/// longer takes), so it mints nothing here. Either way the row waits for a
/// sign-in and goes again by itself once kryo.to reports one
/// (phone.rs `wait_for_sign_in`). A game opens Sign in. An add-on still has
/// its game's download window, where the page's own check lets a signed-out
/// player through: that opens instead, and the link its Download mints
/// carries the row on (`waiting_addon`, which looks for "download window" in
/// the text).
fn signed_out<R: Runtime>(app: &AppHandle<R>, d: &Download) -> String {
    let addon = d.addon_release.is_some();
    crate::phone::wait_for_sign_in(app, &d.id, !addon);
    if !addon {
        return crate::phone::SIGNED_OUT.into();
    }
    if let Some(slug) = d.slug.as_deref().filter(|s| open_window_once(s)) {
        let _ = app.emit_to("main", "store-download-page", slug.to_string());
    }
    ADDON_SIGNED_OUT.into()
}

/// A row stopped only to wait for a sign-in (`signed_out`): not an app error.
fn waits_for_sign_in(error: &str) -> bool {
    error == crate::phone::SIGNED_OUT || error == ADDON_SIGNED_OUT || error == REFUSED_SIGNED_OUT
}

/// An add-on row while nobody is signed in to kryo.to here (see `signed_out`).
pub const ADDON_SIGNED_OUT: &str =
    "You are signed out of kryo.to, so the app cannot fetch this add-on by itself. Sign in and it carries on, or press Download on it in the game's download window.";

/// Our own link refused with nobody signed in here (`refused_ours`): it waits
/// for a sign-in too. It says "once you are signed in", as the others do, so
/// the bottom bar counts it as waiting, not failed.
const REFUSED_SIGNED_OUT: &str = "kryo.to refused the link: it was made for another connection than the one this app downloads over (a VPN, a proxy, or a mobile or satellite line can do this). Sign in to kryo.to in Kryoto Desktop: the app then asks for the link over its own connection, and the download carries on by itself once you are signed in.";

/// Our own link refused (made for another network, or run out), and no
/// family passes: this app mints the same file again for this PC, so the
/// download carries on without the player. Only a link for the very same
/// file is taken (a game's newer build is a new download); `false` when
/// there is none, or kryo.to wants the check only its page can pass.
async fn remint_same_file<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    let Some(before) = edit(app, id, |_| {}) else { return false };
    let Some(file) = link_file(&before.url) else { return false };
    if let Err(e) = mint_link(app, id).await {
        // An error, so it reaches the reports: until 0.3.9 nothing said why
        // a refused link was never replaced (KB-0072). Nobody signed in is
        // only a wait for a sign-in.
        if waits_for_sign_in(&e) {
            crate::logging::warn("download", &format!("{id}: could not mint the link again: {e}"));
        } else {
            crate::logging::error("download", &format!("{id}: could not mint the link again: {e}"));
        }
        return false;
    }
    let after = edit(app, id, |_| {});
    if after.as_ref().and_then(|d| link_file(&d.url)).as_deref() == Some(file.as_str()) {
        return true;
    }
    // Something else came back (a newer build, a mirror): the row stays as it was.
    edit(app, id, |d| {
        d.url = before.url.clone();
        d.mirror = before.mirror.clone();
        d.family = before.family;
    });
    persist(app);
    false
}

/// The whole archive is on the disk, so Retry or Resume can skip fetching it.
/// One stream counts only what the disk confirmed (`synced`), not the live
/// count: after a failed last sync, Retry used to install what the disk never
/// confirmed (KB-0308).
fn fully_fetched(d: &Download) -> bool {
    !d.archive_path.is_empty()
        && d.total.is_some_and(|t| t > 0 && d.received >= t)
        && d.segments.iter().all(|s| s.done >= s.len())
        && (!d.segments.is_empty() || d.synced.is_none_or(|s| d.total.is_some_and(|t| s >= t)))
}

async fn run<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &Arc<AtomicU8>) -> Result<(), String> {
    let settings = crate::settings::load(app);
    let client = client_builder().build().map_err(|e| e.to_string())?;

    // Named before waiting for a free slot, so a queued download reads as its
    // game rather than as its slug until the ones ahead of it finish.
    let mut item = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    let endpoint = crate::settings::catalog_endpoint(&settings);
    // Nothing said which game this is (no page, no context the page could
    // pass on): look it up on kryo.to by the name the file downloads as, so
    // it still installs with its art, its exe and its place in the library.
    if item.slug.is_none() {
        let name = file_name_in_link(&item.url)
            .and_then(|n| title_in_file_name(&n))
            .or_else(|| (!is_placeholder(&item.meta.title, None)).then(|| item.meta.title.clone()));
        if let Some(name) = name {
            if let Some(slug) = find_slug(&client, &endpoint, &name).await {
                item = edit(app, id, |d| d.slug = Some(slug)).ok_or("The download is gone.")?;
                emit(app, true);
            }
        }
    }
    // A collection's rows wait with what the collection said about them; a
    // hundred of them must not all ask kryo.to at once. They ask at their turn.
    if !item.mint_at_turn {
        fill_meta(app, id, &client, &endpoint).await;
        if already_installed(app, id, &client, &endpoint).await {
            return Ok(());
        }
    }

    if !item.mint_at_turn && !ask_for_parts(app, id, &client, flag).await {
        return settle_stopped(app, id, flag);
    }

    // Not outside the download hours, nor while a game runs if so chosen; the
    // player's own file downloads nothing.
    if !item.from_file && !crate::download_rules::may_start(app, id, flag).await {
        return settle_stopped(app, id, flag);
    }
    let Some(turn) = wait_for_turn(app, id, flag).await else {
        return settle_stopped(app, id, flag);
    };
    // Settings as they are now, not as they were when it was queued.
    let mut settings = crate::settings::load(app);
    let picked = edit(app, id, |_| {}).and_then(|d| d.library_dir);
    settings.library_dir = folder_for(picked.as_deref(), &settings.library_dir)?;

    if item.mint_at_turn {
        set_status(app, id, Status::Resolving, None);
        fill_meta(app, id, &client, &endpoint).await;
        if already_installed(app, id, &client, &endpoint).await {
            return Ok(());
        }
    }

    // Cut off while it went in, with its archive used up unpacking it: what is
    // left of it lies beside the game, and nothing needs to be fetched.
    if half_in(app, id, &settings).is_some() {
        return match install(app, id, &settings, flag).await {
            Err(_) if flag.load(Ordering::SeqCst) != RUN => settle_stopped(app, id, flag),
            done => done,
        };
    }

    // The player's own archive: nothing to fetch. Checked where it is, then
    // installed exactly as a finished download is.
    if item.from_file {
        match check_own_file(app, id, flag, &client).await {
            Ok(()) => {}
            Err(_) if flag.load(Ordering::SeqCst) != RUN => return settle_stopped(app, id, flag),
            Err(e) => return Err(e),
        }
        edit(app, id, |d| d.notice = None);
        if edit(app, id, |_| {}).and_then(|d| d.addon).is_some() {
            return crate::addons::install(app, id, &settings).await;
        }
        return match install(app, id, &settings, flag).await {
            Err(_) if flag.load(Ordering::SeqCst) != RUN => settle_stopped(app, id, flag),
            done => done,
        };
    }

    // A KDN release (kryo.to lists its format as `depot`): installed chunk by
    // chunk while it downloads (kdn.rs), an add-on's into its game. Asked
    // before any link: such a release may have no archive of ours at all. An
    // archive release or a mirror goes on below as before.
    if item.mirror.is_none() && !is_dlc_link(&item.url) {
        let item = edit(app, id, |d| d.locked = None).ok_or("The download is gone.")?;
        let kdn_only = item.url.starts_with("kdn:");
        let mut busy = 0;
        loop {
            match crate::kdn::way_of_row(app, &client, &item).await {
                // In trouble for now: a mirror meanwhile, where there is one.
                crate::kdn::Way::Busy(trouble) => {
                    if !kdn_only && to_archive(app, id, &settings).await.is_ok() {
                        break;
                    }
                    busy += 1;
                    match crate::kdn::wait_while_busy(app, id, flag, busy, &trouble).await {
                        Err(_) if flag.load(Ordering::SeqCst) != RUN => return settle_stopped(app, id, flag),
                        waited => waited?,
                    }
                    continue;
                }
                crate::kdn::Way::Kdn(kdn) => {
                    let ran = match item.addon_release {
                        Some(_) => crate::kdn::run_addon(app, id, flag, &settings, kdn, turn).await,
                        None => crate::kdn::run(app, id, flag, &settings, kdn, turn).await,
                    };
                    return match ran {
                        Err(_) if flag.load(Ordering::SeqCst) != RUN => settle_stopped(app, id, flag),
                        // Kryoto's storage is out of reach or keeps failing: the
                        // release's archive from the mirrors instead, so KDN never
                        // stands alone (plan, Q39). What KDN had written is cleared:
                        // the archive unpacks into a folder of its own.
                        Err(why) if !kdn_only && crate::kdn::storage_failure(id).is_some() => {
                            let how = crate::kdn::take_storage_failure(id);
                            crate::logging::warn("kdn", &format!("{why}; falling back to the mirrors for {id}"));
                            if to_archive(app, id, &settings).await.is_err() {
                                return Err(why);
                            }
                            edit(app, id, |d| d.notice = Some(if how == Some(crate::kdn::StorageFailure::Damaged) { DAMAGE_FALLBACK } else { STORAGE_FALLBACK }.into()));
                            persist(app);
                            let Some(again) = wait_for_turn(app, id, flag).await else {
                                return settle_stopped(app, id, flag);
                            };
                            archive_from_sources(app, id, flag, &settings, client, again).await
                        }
                        done => {
                            if done.is_ok() {
                                if let Some(slug) = item.slug.as_deref().filter(|_| item.addon_release.is_none()) {
                                    crate::preload::installed(app, slug);
                                }
                            }
                            done
                        }
                    };
                }
                crate::kdn::Way::Refused(locked) if kdn_only => {
                    return Err(locked.map_or_else(|| NOT_HANDED_OUT.into(), |l| l.message));
                }
                // KDN is for supporters for now: the player's choice, not ours
                // (plan, Q48). The row offers the mirrors (DownloadsPage.tsx).
                crate::kdn::Way::Refused(Some(locked)) => {
                    let why = locked.message.clone();
                    edit(app, id, |d| d.locked = Some(locked));
                    return Err(why);
                }
                // A guest, or KDN is not open here: a mirror, without a word (Q63).
                crate::kdn::Way::Refused(None) => to_archive(app, id, &settings).await?,
                crate::kdn::Way::Archive if kdn_only => return Err(NOT_HANDED_OUT.into()),
                crate::kdn::Way::Archive if item.url.starts_with(RELEASE_URL) => to_archive(app, id, &settings).await?,
                crate::kdn::Way::Archive if item.mint_at_turn => mint_link(app, id).await?,
                crate::kdn::Way::Archive => {}
            }
            break;
        }
    }
    archive_from_sources(app, id, flag, &settings, client, turn).await
}

const NOT_HANDED_OUT: &str = "kryo.to does not hand out this game's files right now, so nothing was changed. Try again later.";
/// A release on KDN alone, for someone who cannot have it from there.
const NO_MIRROR_YET: &str = "This release is not on a mirror yet. Try again later.";

/// Where a KDN release's archive comes from instead.
#[derive(Debug, PartialEq)]
enum ArchiveAt {
    Ours,
    Mirror(Mirror),
}

/// The archive of the release `row` is for, in kryo.to's listing: our own copy
/// when it still has one that this account may have, else the first mirror in
/// the player's order that opens no page, else any the app can use.
fn archive_at(listing: &serde_json::Value, row: &Download, order: &[String], signed_in: bool) -> Option<ArchiveAt> {
    let (ours, pages) = match &row.addon_release {
        Some(id) => {
            let at = crate::addons::archive_source(listing, id)?;
            return Some(at.map_or(ArchiveAt::Ours, ArchiveAt::Mirror));
        }
        None => (has_own_copy(listing, row.release.as_deref()) && signed_in, mirror_pages(listing, row.release.as_deref())),
    };
    let quiet = hand_on_pages(pages.clone());
    let has: Vec<&str> = quiet.iter().map(|(h, _)| h.as_str()).collect();
    let order = if order.is_empty() { default_order(&has) } else { order.to_vec() };
    // An order that names none of them still leaves them.
    let next = next_source(&order, "", &has, ours, &[]).or_else(|| has.first().map(|h| h.to_string()));
    if next.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(OWN_SOURCE)) {
        return Some(ArchiveAt::Ours);
    }
    let mirror = |host: String, page: String| Some(ArchiveAt::Mirror(Mirror { page, host }));
    if let Some((host, page)) = next.and_then(|n| quiet.into_iter().find(|(h, _)| *h == n || h.eq_ignore_ascii_case(&n))) {
        return mirror(host, page);
    }
    pages.into_iter().find_map(|p| crate::resolvers::classify(&p).map(|(_, h)| (h.to_string(), p))).and_then(|(h, p)| mirror(h, p))
}

/// Point a KDN release's row at its archive (`archive_at`), with what KDN had
/// begun taken away. An error says why there is none, and changes nothing.
async fn to_archive<R: Runtime>(app: &AppHandle<R>, id: &str, settings: &crate::settings::Settings) -> Result<(), String> {
    let row = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    let slug = row.slug.as_deref().ok_or("This download has no game to ask kryo.to about.")?;
    // One our own copy's link is already on.
    let linked = row.url.starts_with("http");
    let at = match sources_listing(app, slug, settings).await {
        Ok(listing) => {
            // The Store's page already handed over our copy's link: it is used.
            if linked && row.addon_release.is_none() && has_own_copy(&listing, row.release.as_deref()) {
                ArchiveAt::Ours
            } else {
                let signed_in = crate::phone::session(app).is_ok_and(|s| s.signed_in());
                archive_at(&listing, &row, &settings.download_order, signed_in).ok_or(NO_MIRROR_YET)?
            }
        }
        Err(_) if linked => ArchiveAt::Ours,
        Err(e) => return Err(e),
    };
    if at == ArchiveAt::Ours && !linked {
        mint_link(app, id).await?;
    }
    // Its own folder only, told by KDN's record in it.
    if let Some(dir) = row.staging.map(PathBuf::from).filter(|p| p.join(kryoto_depot::install::PROGRESS_FILE).is_file()) {
        let _ = tokio::task::spawn_blocking(move || std::fs::remove_dir_all(dir)).await;
    }
    edit(app, id, |d| {
        d.staging = None;
        if d.kdn.take().is_some() {
            d.received = 0;
            d.total = None;
        }
        if let ArchiveAt::Mirror(mirror) = at {
            d.url = mirror.page.clone();
            d.mint_at_turn = false;
            d.family = None;
            d.total = None;
            d.mirror = Some(mirror);
        }
    });
    persist(app);
    Ok(())
}

/// "Use a mirror" on a row KDN is locked for (`Locked`): it carries on with
/// the release's archive, in its place in the queue.
#[tauri::command(async)]
pub async fn download_take_mirror(app: AppHandle, id: String) -> Result<(), String> {
    crate::required::refuse()?;
    if edit(&app, &id, |_| {}).ok_or("That download is gone.")?.locked.is_none() {
        return requeue(&app, &id);
    }
    to_archive(&app, &id, &crate::settings::load(&app)).await?;
    edit(&app, &id, |d| d.locked = None);
    requeue(&app, &id)
}

/// Said on a row whose KDN install failed and that now comes from the mirrors.
const STORAGE_FALLBACK: &str = "Kryoto's storage could not be reached, so this comes from the mirrors instead.";

/// The same when its pieces arrived but were damaged or missing there.
const DAMAGE_FALLBACK: &str = "Some pieces of this game are damaged in Kryoto's storage, so this comes from the mirrors instead. Kryoto has been told.";

/// An archive release, from the player's sources in their download order.
async fn archive_from_sources<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &Arc<AtomicU8>,
    settings: &crate::settings::Settings,
    client: reqwest::Client,
    _turn: Turn<R>,
) -> Result<(), String> {
    let settings = settings.clone();

    // A mirror that fails hands the row on to the next source in the
    // player's download order (`hand_on`), and it is fetched again from there.
    let client = loop {
        match fetch_source(app, id, flag, &settings, &client).await {
            Ok(Some(client)) => break client,
            Ok(None) => return settle_stopped(app, id, flag),
            Err((why, blame)) => match hand_on(app, id, flag, &settings, &why, blame).await {
                HandOn::Moved => {}
                HandOn::Stopped => return settle_stopped(app, id, flag),
                HandOn::Stands => return Err(why),
            },
        }
    };
    identify(app, id, &client).await;
    // A DLC kryo.to's answer did not place (it was out of reach, or leaves links
    // out for this caller) still says what it is in its name.
    edit(app, id, |d| {
        if d.addon.is_none() {
            d.addon = dlc_label(&d.file_name);
        }
    });
    if already_had(app, id) {
        return Ok(());
    }
    // A mismatch is never downloaded again by itself: a big archive twice is a
    // lot of bandwidth, and the player chooses between Install anyway and Retry.
    match verify(app, id, flag).await {
        Ok(()) => {}
        Err(_) if flag.load(Ordering::SeqCst) != RUN => return settle_stopped(app, id, flag),
        Err(e) => return Err(e),
    }
    edit(app, id, |d| d.notice = None);
    if edit(app, id, |_| {}).and_then(|d| d.addon).is_some() {
        return crate::addons::install(app, id, &settings).await;
    }
    match install(app, id, &settings, flag).await {
        Err(_) if flag.load(Ordering::SeqCst) != RUN => settle_stopped(app, id, flag),
        done => done,
    }
}

/// Fetch the archive from the row's source, our own link or its mirror.
/// `Ok(None)`: paused or cancelled. The error says whether the source is to
/// blame (its page could not be solved), which another source may get past.
async fn fetch_source<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &Arc<AtomicU8>,
    settings: &crate::settings::Settings,
    client: &reqwest::Client,
) -> Result<Option<reqwest::Client>, (String, bool)> {
    let is_mirror = edit(app, id, |_| {}).is_some_and(|d| d.mirror.is_some());
    // A mirror gets the player's count (and its host's own limit, in
    // `mirror_client`); our own host a few at most (`own_connections`).
    let (mut client, mut connections) = (client.clone(), if is_mirror { settings.connections } else { own_connections(settings.connections) });
    // Our own link: see `own_client`. The pass from an earlier run goes back in.
    let jar = Arc::new(reqwest::cookie::Jar::default());
    if !is_mirror {
        if let Some((pass, url)) = edit(app, id, |_| {}).and_then(|d| Some((d.resume_pass?, url::Url::parse(&d.url).ok()?))) {
            jar.add_cookie_str(&pass, &url);
        }
    }
    if !is_mirror {
        if let Some(ours) = own_client(app, id, &jar) {
            client = ours;
        }
    }
    // Two rows saved before each claimed its own archive can share one file:
    // this one starts over in a file of its own instead of writing into the
    // other's.
    if edit(app, id, |_| {}).is_some_and(|d| !d.from_file && held_elsewhere(app, id, &d.archive_path)) {
        crate::logging::warn("download", &format!("{id}: its archive is another download's too; starting over in its own file"));
        edit(app, id, |d| {
            d.archive_path.clear();
            d.received = 0;
            d.synced = None;
            d.segments.clear();
            d.verified = false;
            d.installed_unmatched = false;
        });
    }
    let already_complete = {
        let d = edit(app, id, |_| {}).ok_or(("The download is gone.".to_string(), false))?;
        let fetched = fully_fetched(&d);
        // Fetched once, but the file has gone since (an antivirus took it, or
        // somebody tidied the folder): Retry fetches it again. It used to fail
        // the same way for ever, "Could not read the archive to check it".
        // An unpack in place has eaten its archive on purpose.
        let path = Path::new(&d.archive_path);
        let there = path.is_file() || crate::hatchzip::resumes(path);
        if fetched && !there {
            crate::logging::warn("download", &format!("{id}: the finished archive is gone; fetching it again"));
            discard(app, id);
        }
        fetched && there
    };
    if !already_complete {
        if is_mirror {
            // A row handed on here, or carried on from our own server, was
            // not this host's by the player's pick: it is asked without its
            // page, which would pop up over whatever is in front (`hand_on`).
            let taken_over = edit(app, id, |_| {}).is_some_and(|d| !d.tried_sources.is_empty());
            match mirror_client(app, id, flag, false, taken_over, settings.connections).await {
                Ok(v) => (client, connections) = v,
                Err(_) if flag.load(Ordering::SeqCst) != RUN => return Ok(None),
                Err(e) => return Err((e, true)),
            }
            // Starting from nothing (including mirrors reached via `hand_on`):
            // a copy shorter than the real file is left before a byte of it
            // comes (KB-0367).
            if let Some(why) = mirror_too_short(app, id).await {
                return Err((why, false));
            }
        }
        set_status(app, id, Status::Downloading, None);
        let (limiter, _governor) = crate::download_rules::govern(app, id, flag);
        // filez.stream: ciphertext by the host's grants, opened chunk by chunk here.
        let filez = if is_mirror { edit(app, id, |_| {}).and_then(|d| crate::resolvers::filez::file_for(&d.url)) } else { None };
        let done = match filez {
            Some(file) => fetch_filez(app, id, flag, &mut client, settings, &limiter, file).await.map_err(|e| (e, false))?,
            None => {
                let fetched = fetch_all(app, id, flag, &mut client, &mut connections, settings, &limiter, is_mirror, &jar).await;
                if !is_mirror {
                    keep_resume_pass(app, id, &jar);
                }
                fetched.map_err(|e| (e, false))?
            }
        };
        if !done {
            return Ok(None);
        }
    }
    Ok(Some(client))
}

/// Fetch every byte of the archive, riding out dropped connections.
/// `Ok(true)` when it is all on disk, `Ok(false)` when paused or cancelled.
#[allow(clippy::too_many_arguments)]
/// Plaintext chunks per range of a filez.stream download: 16 MiB, so a
/// resume loses at most that, and the host's grants come in useful sizes.
const FILEZ_SEGMENT_CHUNKS: u64 = 16;
/// Connections to filez.stream at once (its Worker pipes every byte).
const FILEZ_CONNECTIONS: usize = 4;

/// The ranges of a filez download, on whole sealed chunks.
fn filez_segments(size: u64) -> Vec<Segment> {
    use crate::resolvers::filez::{chunk_count, CHUNK};
    let step = FILEZ_SEGMENT_CHUNKS * CHUNK;
    (0..chunk_count(size).div_ceil(FILEZ_SEGMENT_CHUNKS))
        .map(|i| Segment { start: i * step, end: ((i + 1) * step).min(size).max(1) - 1, done: 0 })
        .collect()
}

/// A filez.stream download (resolvers/filez.rs): the ciphertext of each 16 MiB
/// range fetched with the host's grant and its check's pass, every 1 MiB chunk
/// opened and checked here, and the plaintext written in its place in the
/// archive. A range counts once all of it is on the disk, so a resume picks up
/// at the first unfinished one. `Ok(false)`: paused or cancelled.
#[allow(clippy::too_many_arguments)]
async fn fetch_filez<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &Arc<AtomicU8>,
    client: &mut reqwest::Client,
    settings: &crate::settings::Settings,
    limiter: &Arc<Limiter>,
    mut file: crate::resolvers::filez::FilezFile,
) -> Result<bool, String> {
    let d = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    let reusable = !d.archive_path.is_empty()
        && std::fs::metadata(&d.archive_path).is_ok_and(|m| m.len() == file.size)
        && d.total == Some(file.size)
        && d.segments.len() == filez_segments(file.size).len();
    if !reusable {
        let dir = archive_dir(settings);
        crate::storage::check_download_room(&dir, &install_parent(app, &d, settings), file.size, file.size, install_size(&d), unpacks_in_place(&d), &d.meta.title)?;
        let name = safe_name(&file.name);
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot write to {}: {e}", dir.display()))?;
        let path = claim(app, id, &dir, &name);
        crate::hatchzip::forget(&path);
        let f = std::fs::File::create(&path).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        f.set_len(file.size).map_err(|e| format!("Cannot make room for {}: {e}", path.display()))?;
        drop(f);
        edit(app, id, |d| {
            d.file_name = name.clone();
            name_from_file(d);
            d.total = Some(file.size);
            d.received = 0;
            d.segments = filez_segments(file.size);
            d.etag = None;
            d.verified = false;
            d.installed_unmatched = false;
        });
        persist(app);
    }
    let mut asked_again = false;
    let mut failures = 0u32;
    // Refusals waited out with a real amount of the file here (KB-0411).
    let mut refusals = 0u32;
    loop {
        let before = edit(app, id, |_| {}).map(|d| d.received).unwrap_or(0);
        match filez_pass(app, id, flag, client, limiter, &file).await {
            Ok(done) => {
                edit(app, id, |d| d.notice = None);
                return Ok(done);
            }
            Err(Transfer::Fatal(e)) => return Err(e),
            // The host's pass ran out (a day), or was issued to this PC over
            // the other address family: pass its check again, once.
            Err(Transfer::Refused(_)) if !asked_again => {
                asked_again = true;
                match mirror_client(app, id, flag, true, false, FILEZ_CONNECTIONS as u32).await {
                    Ok((c, _)) => *client = c,
                    Err(_) if flag.load(Ordering::SeqCst) != RUN => return Ok(false),
                    Err(e) => return Err(e),
                }
                file = edit(app, id, |_| {}).and_then(|d| crate::resolvers::filez::file_for(&d.url)).unwrap_or(file);
                set_status(app, id, Status::Downloading, None);
            }
            // Refused again after a fresh check (KB-0411). Little or nothing
            // here yet: the row goes on to the next mirror (`hand_on`, for
            // everyone). A real amount here: kept, and filez asked again
            // after a growing wait, with a fresh check each time; only then
            // the choice is the player's.
            Err(Transfer::Refused(code)) => {
                let have = edit(app, id, |_| {}).map(|d| d.received).unwrap_or(0);
                match filez_refusal_step(have, refusals) {
                    FilezRefusal::HandOn => {
                        return Err(format!(
                            "filez.stream refused the download twice (it answered {code}). Its check is tied to the network that passed it: press Retry, or take another mirror."
                        ))
                    }
                    FilezRefusal::Wait(wait) => {
                        refusals += 1;
                        crate::logging::warn("download", &format!("{id}: filez refused again ({code}) with {have} bytes here; keeping them, asking again in {wait} s ({refusals} of {FILEZ_REFUSAL_RETRIES})"));
                        edit(app, id, |d| d.notice = Some(format!("filez.stream refused for now. What you have is kept; asking again in {wait} s.")));
                        emit(app, true);
                        if !wait_unless_stopped(flag, wait).await {
                            return Ok(false);
                        }
                        match mirror_client(app, id, flag, true, false, FILEZ_CONNECTIONS as u32).await {
                            Ok((c, _)) => *client = c,
                            Err(_) if flag.load(Ordering::SeqCst) != RUN => return Ok(false),
                            Err(e) => return Err(e),
                        }
                        file = edit(app, id, |_| {}).and_then(|d| crate::resolvers::filez::file_for(&d.url)).unwrap_or(file);
                        set_status(app, id, Status::Downloading, None);
                    }
                    FilezRefusal::Ask => {
                        return Err(format!(
                            "filez.stream keeps refusing this download (it answered {code}), {} times after a fresh check. What you have is kept: press Retry later to carry on, or take another mirror to start over there.",
                            refusals + 2
                        ))
                    }
                }
            }
            Err(Transfer::Restart(e)) | Err(Transfer::Retry(e)) => {
                let after = edit(app, id, |_| {}).map(|d| d.received).unwrap_or(0);
                if after > before {
                    failures = 0;
                }
                failures += 1;
                if failures > MAX_FAILURES {
                    return Err(format!("The connection to filez.stream kept dropping ({e}). Resume to try again."));
                }
                let wait = backoff(failures);
                crate::logging::warn("download", &format!("{id}: filez: {e}; trying again in {wait} s"));
                edit(app, id, |d| d.notice = Some(format!("Connection lost. Trying again in {wait} s.")));
                emit(app, true);
                if !wait_unless_stopped(flag, wait).await {
                    return Ok(false);
                }
            }
            Err(Transfer::NoRanges) => return Err("filez.stream did not send the part of the file that was asked for.".into()),
            // Only the ranged path watches for a crawl.
            Err(Transfer::Slow) => {}
            // Only our own host says it is busy; waited out all the same.
            Err(Transfer::Busy(secs)) => {
                if !wait_unless_stopped(flag, secs).await {
                    return Ok(false);
                }
            }
        }
    }
}

/// One pass over the unfinished ranges of a filez download, on a few
/// connections. See `fetch_filez`.
async fn filez_pass<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &Arc<AtomicU8>,
    client: &reqwest::Client,
    limiter: &Arc<Limiter>,
    file: &crate::resolvers::filez::FilezFile,
) -> Result<bool, Transfer> {
    let item = edit(app, id, |_| {}).ok_or(Transfer::Fatal("The download is gone.".into()))?;
    let path = PathBuf::from(&item.archive_path);
    let segments = Arc::new(item.segments.clone());
    let progress: Arc<Vec<AtomicU64>> = Arc::new(segments.iter().map(|s| AtomicU64::new(s.done.min(s.len()))).collect());
    // A range only counts as done once it is opened and on disk, 16 MiB at a
    // time; the speed and the bar follow what has arrived, as the ranged path does.
    let arrived: Arc<Vec<AtomicU64>> = Arc::new(segments.iter().map(|s| AtomicU64::new(s.done.min(s.len()))).collect());
    let queue: Arc<Vec<usize>> = Arc::new((0..segments.len()).filter(|&i| segments[i].done < segments[i].len()).collect());
    let next = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let stop = Arc::new(AtomicU8::new(RUN));
    let mut tasks = Vec::new();
    for _ in 0..FILEZ_CONNECTIONS.min(queue.len().max(1)) {
        let (client, path, progress, arrived, limiter, stop, segments, queue, next, file, flag) =
            (client.clone(), path.clone(), progress.clone(), arrived.clone(), limiter.clone(), stop.clone(), segments.clone(), queue.clone(), next.clone(), file.clone(), flag.clone());
        tasks.push(tokio::spawn(async move {
            loop {
                let Some(&i) = queue.get(next.fetch_add(1, Ordering::SeqCst)) else { return Ok(()) };
                let mut tries = 0;
                loop {
                    if stop.load(Ordering::SeqCst) != RUN || flag.load(Ordering::SeqCst) != RUN {
                        return Ok(());
                    }
                    match filez_range(&client, &file, &path, &segments[i], &arrived[i], &limiter, &|| stop.load(Ordering::SeqCst) != RUN || flag.load(Ordering::SeqCst) != RUN).await {
                        Ok(()) => {
                            progress[i].store(segments[i].len(), Ordering::SeqCst);
                            arrived[i].store(segments[i].len(), Ordering::SeqCst);
                            break;
                        }
                        Err(Transfer::Retry(e)) => {
                            tries += 1;
                            if tries > RANGE_RETRIES || !wait_unless_stopped(&stop, 1u64 << tries).await {
                                return Err(Transfer::Retry(e));
                            }
                        }
                        Err(other) => {
                            stop.store(HALT, Ordering::SeqCst);
                            return Err(other);
                        }
                    }
                }
            }
        }));
    }
    let mut last_sum: u64 = progress.iter().map(|p| p.load(Ordering::SeqCst)).sum();
    let mut meter = SpeedMeter::new(Instant::now(), last_sum);
    let mut last_checkpoint = Instant::now();
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        if flag.load(Ordering::SeqCst) != RUN {
            stop.store(flag.load(Ordering::SeqCst), Ordering::SeqCst);
        }
        if stop.load(Ordering::SeqCst) != RUN {
            let deadline = Instant::now() + std::time::Duration::from_millis(1200);
            while Instant::now() < deadline && !tasks.iter().all(|t| t.is_finished()) {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            for t in &tasks {
                t.abort();
            }
            break;
        }
        let sum: u64 = arrived.iter().map(|p| p.load(Ordering::SeqCst)).sum();
        let speed = meter.add(Instant::now(), sum);
        let moved = sum > last_sum;
        last_sum = sum;
        edit(app, id, |d| {
            d.received = sum;
            d.speed = speed;
            if moved {
                d.notice = None;
            }
        });
        emit(app, false);
        if last_checkpoint.elapsed() >= CHECKPOINT_EVERY {
            let _ = checkpoint(app, id, &path, &progress).await;
            last_checkpoint = Instant::now();
        }
        if tasks.iter().all(|t| t.is_finished()) {
            break;
        }
    }
    let mut outcome: Result<(), Transfer> = Ok(());
    for t in tasks {
        match t.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                // The most telling failure wins: fatal, then refused, then a retry.
                let rank = |e: &Transfer| match e {
                    Transfer::Fatal(_) => 3,
                    Transfer::Refused(_) => 2,
                    _ => 1,
                };
                if outcome.as_ref().err().is_none_or(|o| rank(&e) > rank(o)) {
                    outcome = Err(e);
                }
            }
            Err(e) if e.is_cancelled() => {}
            Err(e) => outcome = Err(Transfer::Retry(e.to_string())),
        }
    }
    if flag.load(Ordering::SeqCst) == CANCEL {
        return Ok(false);
    }
    let saved = checkpoint(app, id, &path, &progress).await;
    let sum: u64 = progress.iter().map(|p| p.load(Ordering::SeqCst)).sum();
    edit(app, id, |d| d.received = sum);
    outcome?;
    if flag.load(Ordering::SeqCst) != RUN {
        return Ok(false);
    }
    if progress.iter().zip(segments.iter()).any(|(p, s)| p.load(Ordering::SeqCst) < s.len()) {
        return Err(Transfer::Retry("a range was left unfinished".into()));
    }
    if let Err(e) = saved {
        return Err(Transfer::Fatal(disk_failed(&path, &e)));
    }
    Ok(true)
}

/// One range of a filez download: its grant, its ciphertext, each chunk
/// opened, the plaintext written at its offset and flushed.
async fn filez_range(
    client: &reqwest::Client,
    file: &crate::resolvers::filez::FilezFile,
    path: &Path,
    seg: &Segment,
    arrived: &AtomicU64,
    limiter: &Limiter,
    stopped: &(dyn Fn() -> bool + Sync),
) -> Result<(), Transfer> {
    use crate::resolvers::filez::{chunk_count, cipher_range, grant, open_chunk, CHUNK, ENC_CHUNK};
    arrived.store(0, Ordering::SeqCst);
    let (c0, c1) = (seg.start / CHUNK, seg.end / CHUNK);
    let (from, to) = cipher_range(file.cipher_size, c0, c1);
    grant(client, file, to - from + 1, stopped).await.map_err(|e| if e == STOPPED { Transfer::Retry(e) } else if e.contains("refused") { Transfer::Refused(403) } else { Transfer::Retry(e) })?;
    let res = send(client.get(format!("{}/api/files/{}/data", file.origin, file.id)).header(reqwest::header::RANGE, format!("bytes={from}-{to}"))).await?;
    match res.status().as_u16() {
        206 => {}
        200 if from == 0 => {}
        403 | 401 => return Err(Transfer::Refused(res.status().as_u16())),
        404 | 410 => return Err(Transfer::Fatal("The file is gone from filez.stream. Take another mirror.".into())),
        s if s == 429 || s >= 500 => return Err(Transfer::Retry(format!("filez.stream answered {s}"))),
        s => return Err(Transfer::Fatal(format!("filez.stream answered {s}."))),
    }
    let want = (to - from + 1) as usize;
    let mut sealed: Vec<u8> = Vec::with_capacity(want);
    let mut stream = res.bytes_stream();
    let mut last_data = Instant::now();
    while sealed.len() < want {
        if stopped() {
            return Err(Transfer::Retry(STOPPED.into()));
        }
        match tokio::time::timeout(STOP_POLL, stream.next()).await {
            Err(_) if last_data.elapsed() >= STALL_TIMEOUT => return Err(Transfer::Retry(format!("no data for {} s", STALL_TIMEOUT.as_secs()))),
            Err(_) => continue,
            Ok(None) => break,
            Ok(Some(Err(e))) => return Err(Transfer::Retry(crate::logging::why(&e.without_url()))),
            Ok(Some(Ok(bytes))) => {
                limiter.take(bytes.len() as u64).await;
                sealed.extend_from_slice(&bytes);
                // Ciphertext, a little longer than the range: the bar stops at its size.
                arrived.store((sealed.len() as u64).min(seg.len()), Ordering::SeqCst);
                last_data = Instant::now();
            }
        }
    }
    if sealed.len() < want {
        return Err(Transfer::Retry("the connection closed early".into()));
    }
    sealed.truncate(want);
    let total = chunk_count(file.size);
    let mut plain = Vec::with_capacity(seg.len() as usize);
    for (n, c) in (c0..=c1).enumerate() {
        let at = n * ENC_CHUNK as usize;
        let end = (at + ENC_CHUNK as usize).min(sealed.len());
        let opened = open_chunk(&file.content, c, c == total - 1, &sealed[at..end]).ok_or_else(|| {
            Transfer::Fatal("A part of the file from filez.stream did not decrypt: the file there is damaged, or the link's key is wrong. Take another mirror.".into())
        })?;
        plain.extend_from_slice(&opened);
    }
    if plain.len() as u64 != seg.len() {
        return Err(Transfer::Fatal(format!("filez.stream sent {} bytes where {} were expected.", plain.len(), seg.len())));
    }
    let mut out = tokio::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .await
        .map_err(|e| Transfer::Fatal(format!("Cannot write {}: {e}", path.display())))?;
    out.seek(std::io::SeekFrom::Start(seg.start)).await.map_err(|e| Transfer::Fatal(e.to_string()))?;
    out.write_all(&plain).await.map_err(|e| Transfer::Fatal(format!("Writing the download failed: {e}")))?;
    out.flush().await.map_err(|e| Transfer::Fatal(e.to_string()))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn fetch_all<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &AtomicU8,
    client: &mut reqwest::Client,
    connections: &mut u32,
    settings: &crate::settings::Settings,
    limiter: &Arc<Limiter>,
    is_mirror: bool,
    jar: &Arc<reqwest::cookie::Jar>,
) -> Result<bool, String> {
    let mut failures = 0u32;
    let mut restarts = 0u32;
    let mut asked_again = false;
    // What had arrived when our own link was last asked for again.
    let mut own_asked_at: Option<u64> = None;
    // Every dropped or stalled connection this run, progress or not, the
    // latest of them in a row (`cuts_lately`), and whether a mirror was asked
    // to take over.
    let mut cuts = 0u32;
    let mut cut_run = (0u32, None);
    let mut tried_mirrors = false;
    let mut is_mirror = is_mirror;
    let mut refreshed = 0u32;
    let mut busy_run = BusyRun::default();
    // Once a server has answered a range with the whole file, it gets one
    // stream for the rest of this run.
    let mut one_stream = false;
    loop {
        let before = edit(app, id, |_| {}).map(|d| d.received).unwrap_or(0);
        // Always the ranged path, whatever the connection count: a download
        // started on ranges must resume on them. Resuming one on a single
        // stream read the full-size file it had made as "already there" and
        // installed an archive with holes in it.
        let step = if one_stream {
            transfer(app, id, flag, client, settings, limiter).await
        } else {
            transfer_parallel(app, id, flag, client, settings, *connections, limiter, refreshed < SLOW_REFRESHES).await
        };
        // Our host asked for a pause (KB-0374): the whole download waits what
        // it said, give or take, and goes on. Not a failure, not a cut, so a
        // busy minute never adds up to a mirror takeover or a stop. Busy for
        // longer than `BUSY_PATIENCE` with nothing arriving, it counts again.
        let step = match step {
            Err(Transfer::Busy(secs)) if busy_run.pause(Instant::now(), received_now(app, id)) => {
                let wait = busy_wait(secs, jitter_seed());
                crate::logging::warn("download", &format!("{id}: Kryoto's file host is busy (it asked for {secs} s); waiting {wait} s"));
                edit(app, id, |d| {
                    d.speed = 0;
                    d.notice = Some(BUSY_NOTICE.into());
                });
                emit(app, true);
                if !wait_unless_stopped(flag, wait).await {
                    edit(app, id, |d| d.notice = None);
                    return Ok(false);
                }
                continue;
            }
            Err(Transfer::Busy(_)) => Err(Transfer::Retry(format!("{OWN_TROUBLE}was busy for {} minutes", BUSY_PATIENCE.as_secs() / 60))),
            other => other,
        };
        match step {
            Ok(true) => {
                edit(app, id, |d| d.notice = None);
                // Counted where the reports can see it: retries are warnings,
                // which never leave this PC, so nobody could tell how often
                // a host cuts downloads that still finish (KB-0117).
                if cuts >= 3 {
                    let from = edit(app, id, |_| {}).map(|d| source_of(d.mirror.as_ref().map_or(d.url.as_str(), |m| m.page.as_str()))).unwrap_or_default();
                    crate::logging::error("download", &format!("{id}: finished from {from} after {cuts} dropped or stalled connections"));
                }
                return Ok(true);
            }
            Ok(false) => {
                edit(app, id, |d| d.notice = None);
                return Ok(false);
            }
            Err(Transfer::Fatal(e)) => return Err(e),
            // A mirror's address ran out (they are signed, or tied to a
            // session): ask the mirror again, once per run. A mirror here
            // with `tried_mirrors` set is one that took over this run.
            Err(Transfer::Refused(_)) if is_mirror && !asked_again => {
                asked_again = true;
                match mirror_client(app, id, flag, true, tried_mirrors, settings.connections).await {
                    Ok(v) => (*client, *connections) = v,
                    Err(_) if flag.load(Ordering::SeqCst) != RUN => return Ok(false),
                    Err(e) => return Err(e),
                }
                set_status(app, id, Status::Downloading, None);
            }
            // Our own link refused as made for another network, or run
            // out: once a run, the family that passes is found, or the link
            // minted again for this PC (see `fresh_link`); only when that
            // fails does the game's page open so one press re-mints it.
            // Asked again once per stretch of progress, not once per run: a
            // link that passed and moved bytes can be refused later in the
            // same run (a reconnect that left from another network).
            Err(Transfer::Refused(code @ (403 | 410))) if !is_mirror && own_asked_at.is_none_or(|at| received_now(app, id) > at) => {
                own_asked_at = Some(received_now(app, id));
                match fresh_link(app, id, client, code, jar).await {
                    Some(other) => {
                        *client = other;
                        set_status(app, id, Status::Downloading, None);
                    }
                    None => return Err(refused_ours(app, id, code)),
                }
            }
            Err(Transfer::Refused(code)) if !is_mirror => return Err(refused_ours(app, id, code)),
            Err(Transfer::Refused(code)) => return Err(refused_text(code, is_mirror)),
            Err(Transfer::Restart(why)) => {
                restarts += 1;
                crate::logging::warn("download", &format!("{id}: starting over: {why}"));
                if restarts > 2 {
                    return Err(format!("The file kept changing while it downloaded ({why}). Press Retry to start it again."));
                }
                discard(app, id);
            }
            Err(Transfer::NoRanges) => {
                crate::logging::warn("download", &format!("{id}: the server stopped answering ranges; one stream from here"));
                one_stream = true;
                discard(app, id);
            }
            // What a Pause and Resume did by hand: new connections, and for a
            // mirror a fresh link, carrying on from where every range got to.
            Err(Transfer::Slow) => {
                refreshed += 1;
                crate::logging::warn("download", &format!("{id}: the speed fell to a crawl; new connections ({refreshed} of {SLOW_REFRESHES})"));
                edit(app, id, |d| d.notice = Some("The connection slowed down. Reconnecting.".into()));
                emit(app, true);
                if is_mirror {
                    match mirror_client(app, id, flag, true, tried_mirrors, settings.connections).await {
                        Ok(v) => (*client, *connections) = v,
                        Err(_) if flag.load(Ordering::SeqCst) != RUN => return Ok(false),
                        // The page cannot be asked again right now: the old link still works.
                        Err(e) => crate::logging::warn("download", &format!("{id}: no fresh link ({e}); same link, new connections")),
                    }
                    set_status(app, id, Status::Downloading, None);
                } else if let Some(fresh) = own_client(app, id, jar) {
                    // The old client would hand the same HTTP/2 connection out again.
                    *client = fresh;
                }
            }
            // Turned into a wait or a retry above.
            Err(Transfer::Busy(_)) => continue,
            Err(Transfer::Retry(e)) => {
                let after = edit(app, id, |_| {}).map(|d| d.received).unwrap_or(0);
                if after > before {
                    failures = 0;
                }
                failures += 1;
                cuts += 1;
                let lately = cuts_lately(&mut cut_run, Instant::now());
                // Our own server keeps cutting the download: the same archive
                // from one of the game's mirrors, for the bytes still missing
                // (KB-0117, 2026-11-22: 20 of 30 ranges cut in 50 s, players
                // on "Reconnecting." for half an hour).
                if !is_mirror && !tried_mirrors && lately >= OWN_CUTS_BEFORE_MIRROR {
                    tried_mirrors = true;
                    match take_over_from_mirror(app, id, flag, settings).await {
                        Ok((mirror_client, n, host)) => {
                            crate::logging::error("download", &format!("{id}: Kryoto's own server cut the download {cuts} times ({e}); carrying on from {host}"));
                            *client = mirror_client;
                            *connections = n;
                            is_mirror = true;
                            failures = 0;
                            edit(app, id, |d| d.notice = Some(format!("Our file host is having trouble; continuing from {host}.")));
                            emit(app, true);
                            continue;
                        }
                        // Paused while a mirror was asked: not a failure.
                        Err(_) if flag.load(Ordering::SeqCst) != RUN => {
                            edit(app, id, |d| d.notice = None);
                            return Ok(false);
                        }
                        Err(why) => {
                            crate::logging::error("download", &format!("{id}: Kryoto's own server cut the download {cuts} times ({e}); no mirror could take over: {why}"));
                        }
                    }
                }
                if failures > MAX_FAILURES {
                    return Err(kept_failing(&e));
                }
                let wait = backoff(failures);
                crate::logging::warn("download", &format!("{id}: {e}; trying again in {wait} s"));
                edit(app, id, |d| {
                    d.speed = 0;
                    d.notice = Some(retry_notice(&e, wait));
                });
                emit(app, true);
                if !wait_unless_stopped(flag, wait).await {
                    edit(app, id, |d| d.notice = None);
                    return Ok(false);
                }
                edit(app, id, |d| d.notice = Some("Reconnecting.".into()));
                emit(app, true);
                // Reconnecting means new connections, as it did over HTTP/1.1.
                if !is_mirror {
                    if let Some(fresh) = own_client(app, id, jar) {
                        *client = fresh;
                    }
                }
            }
        }
    }
}

/// Dropped or stalled connections to our own server in a row (`CUT_GAP`)
/// before a mirror is asked to carry on. With the back-off between them,
/// about a minute of trying; it used to retry for as long as each try moved
/// a byte.
const OWN_CUTS_BEFORE_MIRROR: u32 = 6;

/// A cut this long after the one before starts the count again. Cuts back to
/// back are one range stalling through all four tries (up to a minute each)
/// and the wait after: about five minutes apart on a server that answers late
/// and then sends nothing. A fixed window missed those once a try ran past
/// 40 s. Cuts spread over a long, healthy download on a mobile line (one an
/// hour) never add up, and used to move it to a mirror for good.
const CUT_GAP: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Busy answers from our own host (`Transfer::Busy`) since the last byte came
/// in: the first one's time and what was on disk then.
#[derive(Default)]
struct BusyRun {
    since: Option<(Instant, u64)>,
}

impl BusyRun {
    /// A busy answer at `now`, with `received` bytes of the file on disk: true
    /// while it is still a pause, false once the host has been busy for
    /// `BUSY_PATIENCE` with nothing coming in. Any progress starts it again.
    fn pause(&mut self, now: Instant, received: u64) -> bool {
        match self.since {
            Some((first, at)) if at == received => now.duration_since(first) < BUSY_PATIENCE,
            _ => {
                self.since = Some((now, received));
                true
            }
        }
    }
}

/// A cut at `now`: how many came in a row, each within `CUT_GAP` of the last.
fn cuts_lately(run: &mut (u32, Option<Instant>), now: Instant) -> u32 {
    let (count, last) = run;
    match last {
        Some(t) if now.duration_since(*t) <= CUT_GAP => *count += 1,
        _ => *count = 1,
    }
    *last = Some(now);
    *count
}

/// A game's `/downloads` listing on kryo.to: with the player's session when
/// there is one (it lists what this account may fetch), else as anyone.
async fn sources_listing<R: Runtime>(app: &AppHandle<R>, slug: &str, settings: &crate::settings::Settings) -> Result<serde_json::Value, String> {
    if let Ok(session) = crate::phone::session(app) {
        return crate::phone::listing(&session, slug).await;
    }
    let endpoint = crate::settings::catalog_endpoint(settings);
    client_builder()
        .build()
        .map_err(|e| e.to_string())?
        .get(format!("{endpoint}/api/games/{slug}/downloads"))
        .send()
        .await
        .map_err(|e| crate::logging::why(&e.without_url()))?
        .json()
        .await
        .map_err(|e| e.to_string())
}

/// The build a row downloads, in kryo.to's listing: the version picked, else the current one.
pub(crate) fn listed_build<'a>(listing: &'a serde_json::Value, release: Option<&str>) -> Option<&'a serde_json::Value> {
    let releases: Vec<&serde_json::Value> = listing["releases"].as_array().into_iter().flatten().collect();
    release
        .and_then(|v| releases.iter().find(|r| r["version"].as_str() == Some(v)))
        .or_else(|| releases.iter().find(|r| r["primary"].as_bool() == Some(true)))
        .copied()
}

/// The build has our own copy: a link of kryo.to's own, and not archived
/// (an archived build is on its mirrors only), as the Library reads it.
fn has_own_copy(listing: &serde_json::Value, release: Option<&str>) -> bool {
    listed_build(listing, release).is_some_and(|r| {
        r["archived"].as_bool() != Some(true)
            && r["links"].as_array().into_iter().flatten().filter_map(|l| l["url"].as_str()).any(|u| u.starts_with("/api/download/"))
    })
}

/// The mirror pages kryo.to lists for the build a row downloads, in its order.
fn mirror_pages(listing: &serde_json::Value, release: Option<&str>) -> Vec<String> {
    listed_build(listing, release)
        .map(|r| {
            r["links"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|l| l["url"].as_str())
                .filter(|u| crate::resolvers::classify(u).is_some())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The size kryo.to lists for the build's file (`listed_build`): the one of
/// this name, else its only one.
fn listed_size(listing: &serde_json::Value, release: Option<&str>, file: Option<&str>) -> Option<u64> {
    let sizes: Vec<(Option<&str>, u64)> = listed_build(listing, release)?["hashes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| Some((h["name"].as_str(), h["bytes"].as_u64()?)))
        .collect();
    let same = |n: &str| file.is_some_and(|f| safe_name(n).eq_ignore_ascii_case(&safe_name(f)));
    let named = sizes.iter().find(|(n, _)| n.is_some_and(same));
    named.or((sizes.len() == 1).then(|| &sizes[0])).map(|(_, b)| *b)
}

/// The size a mirror's copy must have to carry this download on: the one our
/// host said. When it failed on the very first request, nothing is on disk
/// and the size kryo.to lists for the build (`listed`) is the one, so the
/// mirror starts it from zero with this file and not another packaging of
/// the build (a `.rar` part, an older upload). Bytes on disk of a file whose
/// size is not known cannot be matched to anyone's copy.
fn takeover_size(total: Option<u64>, received: u64, listed: Option<u64>) -> Result<u64, &'static str> {
    match (total, listed) {
        (Some(t), _) => Ok(t),
        (None, _) if received > 0 => Err("the file's size is not known yet"),
        (None, Some(l)) => Ok(l),
        (None, None) => Err("kryo.to lists no size for the file to check a mirror's copy by"),
    }
}

/// Our own server keeps cutting this download: the same archive from one of
/// the game's mirrors carries it on, from where every range got to. A mirror
/// is only taken when its file is this one: the same size, and the same first
/// bytes as what is on disk (the 7z start header, which names the archive's
/// end). The checksum at the end still checks every byte. When nothing came
/// from our host at all, a copy of the size kryo.to lists starts it (`takeover_size`).
/// Mirrors are asked in the player's download order, and never one this row
/// already failed at; once one takes over, our copy counts as failed for this
/// row. The mirror's client, its connection count and its name.
async fn take_over_from_mirror<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &AtomicU8, settings: &crate::settings::Settings) -> Result<(reqwest::Client, u32, String), String> {
    let d = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    let slug = d.slug.clone().ok_or("no game to ask kryo.to about")?;
    if crate::catalog_gone::is_gone(app, &slug) {
        return Err("the game is no longer on kryo.to".into());
    }
    let listing = sources_listing(app, &slug, settings).await?;
    let pages = pages_in_order(mirror_pages(&listing, d.release.as_deref()), &settings.download_order, &d.tried_sources);
    if pages.is_empty() {
        return Err("the game has no mirror Kryoto downloads from".into());
    }
    let file = Some(d.file_name.clone()).filter(|n| !n.is_empty()).or_else(|| file_name_in_link(&d.url));
    let total = takeover_size(d.total, d.received, listed_size(&listing, d.release.as_deref(), file.as_deref()))?;
    // What is on disk of the start, to compare (zeros until range 0 has it).
    let ours: Vec<u8> = std::fs::File::open(&d.archive_path)
        .and_then(|mut f| {
            use std::io::Read;
            let mut b = [0u8; 32];
            f.read_exact(&mut b)?;
            Ok(b.to_vec())
        })
        .unwrap_or_default();
    let have_head = d.segments.first().is_some_and(|s| s.start == 0 && s.done >= 32) && ours.len() == 32;
    let mut why = Vec::new();
    for page in pages {
        if flag.load(Ordering::SeqCst) != RUN {
            return Err("stopped".into());
        }
        let host = crate::resolvers::classify(&page).map(|(_, h)| h.to_string()).unwrap_or_default();
        // filez.stream sends its file sealed, chunk by chunk (`fetch_filez`):
        // its bytes cannot fill the ranges of a plain download. Left out before
        // it is asked: resolving it opens its page for its own check.
        if crate::resolvers::filez::matches(&page) {
            why.push(format!("{host}: sealed, cannot carry on a plain download"));
            continue;
        }
        // Nobody asked for this mirror, and the player may be in a game: a
        // host that wants its page for a check is left out, as its window
        // would pop up and take the focus. Pause is heard while one is asked.
        if !crate::resolvers::opens_no_page(&page) {
            why.push(format!("{host}: opens its page for a check"));
            continue;
        }
        let Some(asked) = unless_stopped(flag, crate::resolvers::resolve_without_page(app, &page)).await else {
            return Err("stopped".into());
        };
        let resolved = match asked {
            Ok(r) => r,
            Err(e) => {
                why.push(format!("{host}: {e}"));
                continue;
            }
        };
        if let Some(size) = resolved.size.filter(|s| *s != total) {
            why.push(format!("{host}: another size ({size} bytes, ours {total})"));
            continue;
        }
        let (before_url, before_mirror, before_etag) = (d.url.clone(), d.mirror.clone(), d.etag.clone());
        let state = app.state::<Downloads>();
        if let Ok(mut map) = state.resolved.lock() {
            map.insert(id.to_string(), resolved);
        }
        edit(app, id, |row| {
            row.mirror = Some(Mirror { page: page.clone(), host: host.clone() });
            row.url = page.clone();
            // Another host's ETag: each range is checked by size from here.
            row.etag = None;
        });
        let taken = async {
            let (client, n) = mirror_client(app, id, flag, false, true, settings.connections).await?;
            let url = edit(app, id, |_| {}).map(|r| r.url).unwrap_or_default();
            let res = send(client.get(&url).header(reqwest::header::RANGE, "bytes=0-31")).await.map_err(|_| "no answer".to_string())?;
            let size = content_range_of(&res).and_then(|r| r.total);
            let fits = size == Some(total);
            if res.status().as_u16() != 206 || !fits || not_the_file(content_type(&res), &[]).is_some() {
                return Err(format!("answered {} for {} bytes", res.status().as_u16(), size.map_or("?".into(), |s| s.to_string())));
            }
            let head = res.bytes().await.map_err(|e| e.to_string())?;
            if have_head && head.as_ref() != ours.as_slice() {
                return Err("another file (its first bytes differ)".into());
            }
            if not_the_file(None, &head).is_some() {
                return Err(format!("sent {} instead of the file", looks_like(&head)));
            }
            Ok((client, n))
        }
        .await;
        match taken {
            Ok((client, n)) => {
                edit(app, id, |row| {
                    if !row.tried_sources.iter().any(|t| t == OWN_SOURCE) {
                        row.tried_sources.push(OWN_SOURCE.to_string());
                    }
                });
                persist(app);
                return Ok((client, n, host));
            }
            Err(e) => {
                why.push(format!("{host}: {e}"));
                if let Ok(mut map) = state.resolved.lock() {
                    map.remove(id);
                }
                edit(app, id, |row| {
                    row.url = before_url;
                    row.mirror = before_mirror;
                    row.etag = before_etag;
                });
            }
        }
    }
    persist(app);
    Err(why.join("; "))
}

/// How every "this host's copy is shorter than the file" text reads, so a
/// row that failed with one is handed on (`hand_on`).
const CUT_SHORT: &str = "'s copy of this file is cut short";

/// Below this much of a filez.stream file, a refusal hands the row on to
/// the next mirror (KB-0411: the refusals come at the very start); from it,
/// the bytes are kept and filez is asked again.
const FILEZ_LITTLE: u64 = 32 * 1024 * 1024;
/// How many more times filez is asked, with a fresh check, before the
/// player chooses.
const FILEZ_REFUSAL_RETRIES: u32 = 3;

#[derive(Debug, PartialEq)]
enum FilezRefusal {
    HandOn,
    /// Wait this many seconds, pass the check again, carry on.
    Wait(u64),
    Ask,
}

/// What a second filez refusal leads to, by how much of the file is here
/// and how many refusals were already waited out.
fn filez_refusal_step(have: u64, waited: u32) -> FilezRefusal {
    if have < FILEZ_LITTLE {
        FilezRefusal::HandOn
    } else if waited < FILEZ_REFUSAL_RETRIES {
        FilezRefusal::Wait(30u64 << waited)
    } else {
        FilezRefusal::Ask
    }
}

/// A mirror's copy offered at `offered` bytes where the file is `real`: its
/// text when the copy is shorter, which `hand_on` moves on from.
fn short_copy(host: &str, offered: u64, real: u64) -> Option<String> {
    (offered < real).then(|| {
        format!("{host}{CUT_SHORT}: {} of {}. {}", crate::storage::human_size(offered), crate::storage::human_size(real), another_source(host))
    })
}

/// A size kryo.to lists that is the file's own, not one read back from the
/// size shown on its page ("56.1 MB"): games migration 0030 filled the byte
/// column from that text in binary units, and mirror jobs once kept decimal
/// ones. Such a size is a whole number of tenths or hundredths of a MB, GB or
/// TB, and a good copy can be a little longer or shorter than it, so it is
/// never used to call a copy short. Under a megabyte nothing is checked.
fn exact_size(bytes: u64) -> Option<u64> {
    if bytes < 1024 * 1024 {
        return None;
    }
    for base in [1024f64, 1000f64] {
        for power in 2..=4 {
            let unit = base.powi(power);
            if (bytes as f64) < unit {
                continue;
            }
            for places in 0..=2 {
                let step = unit / 10f64.powi(places);
                if ((bytes as f64 / step).round() * step).round() as u64 == bytes {
                    return None;
                }
            }
        }
    }
    Some(bytes)
}

/// A mirror row starting from nothing, with its host just asked
/// (`mirror_client`): the file's real size from kryo.to's file facts, kept
/// on the row (`true_size`), and the reason to leave this host when what it
/// says it has is less. Nothing from the mirror is downloaded for this; the
/// size it gave when it was asked is used, and the first range checks again
/// (`transfer_parallel`). `None`: carry on.
async fn mirror_too_short<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<String> {
    let d = edit(app, id, |_| {})?;
    if d.received > 0 || !d.segments.is_empty() {
        return None;
    }
    let slug = d.slug.clone()?;
    let mirror = d.mirror.clone()?;
    // kryo.to's own client with ECH when available: never the mirror's cookies and referer.
    let base = listing_base(app);
    let kryo = crate::net::kryoto_tls(&base, client_builder()).build().ok()?;
    let listing = game_listing(app, &kryo, &slug).await?;
    let file = Some(d.file_name.clone()).filter(|n| !n.is_empty());
    let real = listed_size(&listing, d.release.as_deref(), file.as_deref()).and_then(exact_size);
    edit(app, id, |row| row.true_size = real);
    let real = real?;
    let offered = app.state::<Downloads>().resolved.lock().ok().and_then(|r| r.get(id).and_then(|r| r.size))?;
    let why = short_copy(&mirror.host, offered, real)?;
    crate::logging::error("download", &format!("{id}: {} offers {offered} bytes where kryo.to's file is {real}; skipped before downloading", mirror.host));
    Some(why)
}

/// Our own copy, by name in the player's download order (Settings >
/// Downloads); mirror hosts go by the name the resolvers give them.
pub const OWN_SOURCE: &str = "kryoto";

/// Where a source stands in the player's download order: its place, or
/// after every name the order has.
fn rank_in(order: &[String], name: &str) -> usize {
    order.iter().position(|o| o.eq_ignore_ascii_case(name)).unwrap_or(order.len())
}

/// The mirror pages our own server's row may carry on from, in the
/// player's download order (the hosts it ranks, by their place, then the
/// rest as kryo.to lists them), without the hosts this row already failed at.
fn pages_in_order(pages: Vec<String>, order: &[String], tried: &[String]) -> Vec<String> {
    let host = |p: &str| crate::resolvers::classify(p).map(|(_, h)| h).unwrap_or_default();
    let mut pages: Vec<String> = pages.into_iter().filter(|p| !tried.iter().any(|t| t.eq_ignore_ascii_case(host(p)))).collect();
    pages.sort_by_key(|p| rank_in(order, host(p)));
    pages
}

/// What every text says whose host's copy is gone or wrong for good: a 404
/// or 451, a web page or another file where the archive should be, a copy
/// cut short, a filez.stream file gone or damaged. Retry gets no further there.
const GONE_FROM_HOST: &str = "Take another mirror";

/// A mirror failure worth handing on: the host's copy is gone for good, or
/// none of the file is here yet and another source may get past what
/// stopped this one (its page could not be solved, `blame`, or it refused
/// the download twice). With part of the file here, a timeout or a refusal
/// stands, as before: Retry carries on from where it got. Not a full disk,
/// a write that failed or a dropped line, which follow the player anywhere.
fn worth_handing_on(why: &str, blame: bool, received: u64) -> bool {
    why.contains(GONE_FROM_HOST) || (received == 0 && (blame || why.to_ascii_lowercase().contains("another mirror"))) || refused_early(why, received)
}

/// filez.stream refusing at the start of a download (KB-0411): little of it
/// here, so starting over at the next mirror loses nothing worth keeping.
fn refused_early(why: &str, received: u64) -> bool {
    why.starts_with("filez.stream refused the download twice") && received < FILEZ_LITTLE
}

/// Where a failed mirror row goes next by the player's download order: the
/// first source after `failed` in it that the build has (`has`, and our own
/// copy when `ours`) and that has not failed yet, else our own copy. None:
/// no order set, or nothing left to try.
fn next_source(order: &[String], failed: &str, has: &[&str], ours: bool, tried: &[String]) -> Option<String> {
    if order.is_empty() {
        return None;
    }
    let open = |name: &str| {
        let on_build = if name.eq_ignore_ascii_case(OWN_SOURCE) { ours } else { has.iter().any(|h| h.eq_ignore_ascii_case(name)) };
        on_build && !name.eq_ignore_ascii_case(failed) && !tried.iter().any(|t| t.eq_ignore_ascii_case(name))
    };
    let from = order.iter().position(|o| o.eq_ignore_ascii_case(failed)).map_or(0, |i| i + 1);
    order[from..].iter().find(|o| open(o)).cloned().or_else(|| open(OWN_SOURCE).then(|| OWN_SOURCE.to_string()))
}

/// The order a row goes by when the player set none, as Settings describes
/// it: our own copy, then the mirrors as kryo.to lists them (`has`).
fn default_order(has: &[&str]) -> Vec<String> {
    std::iter::once(OWN_SOURCE).chain(has.iter().copied()).map(str::to_string).collect()
}

/// The mirrors a failed row may be handed on to, as (host, page): only those
/// that open no page (`resolvers::opens_no_page`), the rule a takeover from
/// our own server keeps too (`take_over_from_mirror`). Nobody picked the next
/// host and the player may be in a game: a page host's check window would
/// pop up and take the focus. The row is asked there without a page
/// (`fetch_source`), so a page host could only fail.
fn hand_on_pages(pages: Vec<String>) -> Vec<(String, String)> {
    pages
        .into_iter()
        .filter(|p| crate::resolvers::opens_no_page(p))
        .filter_map(|p| crate::resolvers::classify(&p).map(|(_, h)| (h.to_string(), p)))
        .collect()
}

/// What `hand_on` did with a failed row.
enum HandOn {
    /// It is on its next source, to be fetched from there.
    Moved,
    /// The player paused or cancelled it meanwhile.
    Stopped,
    /// The failure stands, as it was.
    Stands,
}

/// A mirror row failed (`why`), and the player set a download order: the row
/// moves to the next source in it that the build has, else our own copy, and
/// starts over there (another host's bytes are not stitched onto these). The
/// sources it failed at are kept, so it never goes back to one. Nothing is
/// thrown away until the next source is settled: our own link is asked for
/// first, and a link that does not come leaves the row as it was.
async fn hand_on<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &AtomicU8, settings: &crate::settings::Settings, why: &str, blame: bool) -> HandOn {
    let stopped = || flag.load(Ordering::SeqCst) != RUN;
    // A copy cut short moves on even with no order set (KB-0367): the next
    // mirror kryo.to lists after it, else our own copy.
    let short = why.contains(CUT_SHORT);
    let Some(d) = edit(app, id, |_| {}) else { return HandOn::Stands };
    // So does filez.stream refusing at the start (KB-0411).
    let alone = short || refused_early(why, d.received);
    if (settings.download_order.is_empty() && !alone) || stopped() {
        return HandOn::Stands;
    }
    let (Some(failed), Some(slug)) = (d.mirror.clone(), d.slug.clone()) else { return HandOn::Stands };
    if !worth_handing_on(why, blame, d.received) {
        return HandOn::Stands;
    }
    let listing = match sources_listing(app, &slug, settings).await {
        Ok(l) => l,
        Err(e) => {
            crate::logging::warn("download", &format!("{id}: {} failed ({why}); kryo.to's list of sources did not come ({e})", failed.host));
            return HandOn::Stands;
        }
    };
    if stopped() {
        return HandOn::Stopped;
    }
    let pages = hand_on_pages(mirror_pages(&listing, d.release.as_deref()));
    let has: Vec<&str> = pages.iter().map(|(h, _)| h.as_str()).collect();
    let mut tried = d.tried_sources.clone();
    tried.push(failed.host.clone());
    // Our link is minted for an account: asked for as a guest, it would open
    // Sign in and start the row again by itself later (`signed_out`).
    let ours = has_own_copy(&listing, d.release.as_deref()) && crate::phone::session(app).is_ok_and(|s| s.signed_in());
    let order = if settings.download_order.is_empty() { default_order(&has) } else { settings.download_order.clone() };
    let Some(next) = next_source(&order, &failed.host, &has, ours, &tried) else {
        crate::logging::warn("download", &format!("{id}: {} failed ({why}); no other source in the download order is left (tried {})", failed.host, tried.join(", ")));
        return HandOn::Stands;
    };
    let to_ours = next.eq_ignore_ascii_case(OWN_SOURCE);
    let to = if to_ours { "Kryoto's own copy".to_string() } else { next.clone() };
    crate::logging::warn("download", &format!("{id}: {} failed ({why}); trying {to}, next in the download order", failed.host));
    if to_ours {
        set_status(app, id, Status::Resolving, None);
        edit(app, id, |row| row.mirror = None);
        let minted = mint_link(app, id).await;
        if minted.is_err() || stopped() {
            if let Err(e) = &minted {
                crate::logging::error("download", &format!("{id}: Kryoto's own copy could not be asked for: {e}"));
            }
            edit(app, id, |row| {
                row.mirror = Some(failed.clone());
                row.url = d.url.clone();
                row.family = d.family;
            });
            persist(app);
            return if stopped() { HandOn::Stopped } else { HandOn::Stands };
        }
    }
    discard(app, id);
    if let Ok(mut map) = app.state::<Downloads>().resolved.lock() {
        map.remove(id);
    }
    let page = pages.iter().find(|(h, _)| h.eq_ignore_ascii_case(&next)).map(|(h, p)| Mirror { page: p.clone(), host: h.clone() });
    edit(app, id, |row| {
        row.tried_sources = tried.clone();
        // Another host's file: its size and name are its own, and it is saved
        // under that name (`identify` matches the file by it).
        row.total = None;
        row.archive_path.clear();
        row.file_name.clear();
        row.resume_pass = None;
        if !to_ours {
            row.family = None;
            row.mirror = page.clone();
            if let Some(m) = &page {
                row.url = m.page.clone();
            }
        }
        row.notice = Some(format!("{} failed. Trying {to}.", failed.host));
    });
    persist(app);
    emit(app, true);
    HandOn::Moved
}

// Bytes of the download on disk now.
fn received_now<R: Runtime>(app: &AppHandle<R>, id: &str) -> u64 {
    edit(app, id, |_| {}).map(|d| d.received).unwrap_or(0)
}

/// Throw away what was fetched so far, so the next try starts from zero.
fn discard<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if let Some(path) = edit(app, id, |_| {}).and_then(|d| unshared_archive(app, &d)) {
        let _ = std::fs::remove_file(&path);
        crate::hatchzip::forget(Path::new(&path));
    }
    edit(app, id, |d| {
        if !d.from_file {
            d.archive_path.clear();
        }
        d.received = 0;
        d.segments.clear();
        d.etag = None;
        d.verified = false;
        d.installed_unmatched = false;
        d.synced = None;
    });
    persist(app);
}

/// Where a game's `/downloads` listing is asked for its files' hashes.
pub(crate) fn listing_base<R: Runtime>(app: &AppHandle<R>) -> String {
    #[allow(unused_mut)]
    let mut base = crate::settings::catalog_endpoint(&crate::settings::load(app));
    // Debug builds only, beside KRYOTO_DEV_DOWNLOAD_HOST: the stand-in filehost
    // also answers this, so a local archive can be checked against its own hash.
    #[cfg(debug_assertions)]
    if let Ok(dev) = std::env::var("KRYOTO_DEV_DOWNLOAD_HOST") {
        if !dev.is_empty() {
            base = format!("http://{dev}");
        }
    }
    base
}

/// A game's `/api/games/<slug>/downloads` listing, read whatever the status:
/// signed out it still carries every file's hash (only links are withheld).
pub(crate) async fn game_listing<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, slug: &str) -> Option<serde_json::Value> {
    static LISTINGS: Mutex<Option<HashMap<String, (Instant, serde_json::Value)>>> = Mutex::new(None);
    if let Ok(cache) = LISTINGS.lock() {
        if let Some((at, json)) = cache.as_ref().and_then(|m| m.get(slug)) {
            if at.elapsed() < std::time::Duration::from_secs(30) {
                return Some(json.clone());
            }
        }
    }
    let res = ask_about_game(app, client, &listing_base(app), slug, "/downloads").await?;
    // An error page or a busy answer is no listing: "matches nothing" must
    // only ever be said from a real one.
    let json = res.json::<serde_json::Value>().await.ok().filter(|j| j["releases"].is_array() || j["hashes"].is_array())?;
    if let Ok(mut cache) = LISTINGS.lock() {
        cache.get_or_insert_with(HashMap::new).insert(slug.to_string(), (Instant::now(), json.clone()));
    }
    Some(json)
}

/// What kryo.to says about this exact file: its SHA-256, and whether it is
/// one of the game's add-ons. Matched by the name it downloads as.
async fn identify<R: Runtime>(app: &AppHandle<R>, id: &str, client: &reqwest::Client) {
    let Some(d) = edit(app, id, |_| {}) else { return };
    let Some(slug) = d.slug.clone() else { return };
    if d.file_name.is_empty() {
        return;
    }
    let Some(json) = game_listing(app, client, &slug).await else { return };
    let hint = FileHint {
        size: d.total,
        version: d.release.as_deref(),
        page: d.mirror.as_ref().map(|m| m.page.as_str()),
    };
    let found = match_file_with(&json, &d.file_name, &hint);
    edit(app, id, |d| {
        // kryo.to's answer now, whatever an earlier try was told: a hash that
        // was wrong for this file (another build's) must not outlive a Retry.
        d.sha256 = found.sha;
        // Added from its game's card, it is that add-on even when kryo.to's
        // answer does not name the file (links left out, renamed by a host).
        if found.addon.is_some() || d.addon_release.is_none() {
            d.addon = found.addon;
            d.repair = found.repair;
        }
        // A build other than the current one, whichever way it was picked:
        // it installs as that build.
        if let Some(v) = found.release {
            d.meta.version = Some(v.clone());
            d.release = Some(v);
        }
    });
}

/// The SHA-256 and (for an add-on) the name of `file` in a
/// `/api/games/<slug>/downloads` answer.
#[derive(Debug, Default, PartialEq)]
pub struct FileMatch {
    pub sha: Option<String>,
    /// The add-on's name, when the file is one.
    pub addon: Option<String>,
    /// The release's version, when the file is a release other than the current one.
    pub release: Option<String>,
    /// The add-on is a repair fix (`kind: "repair"`).
    pub repair: bool,
}

/// What the download itself knows about which build it is, beside its name.
///
/// THE NAME IS NOT ENOUGH. Every build of a game downloads as the same
/// "<Title> - Kryoto.7z", so matching by name alone gave an older build the
/// CURRENT build's hash, and every switch to an older build failed its check
/// (Happy Wheels 1.99 against 1.99.2, October 2026). Each listed hash carries
/// the file's size, which tells two builds apart without anything else; the
/// version picked under Versions and the mirror page it came from pin it down
/// where they are known.
#[derive(Debug, Default)]
pub struct FileHint<'a> {
    /// The archive's size, once the transfer has it.
    pub size: Option<u64>,
    /// The version picked under Versions, when it is not the current one.
    pub version: Option<&'a str>,
    /// The mirror page it came from.
    pub page: Option<&'a str>,
}

#[cfg(test)]
pub fn match_file(json: &serde_json::Value, file: &str) -> FileMatch {
    match_file_with(json, file, &FileHint::default())
}

pub fn match_file_with(json: &serde_json::Value, file: &str, hint: &FileHint) -> FileMatch {
    let same = |name: &str| safe_name(name).eq_ignore_ascii_case(file);
    let hashes = |v: &serde_json::Value| -> Vec<(String, Option<u64>, bool)> {
        v["hashes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|h| {
                let sha = h["sha256"].as_str().filter(|s| s.len() == 64)?.to_ascii_lowercase();
                let named = h["name"].as_str().is_some_and(same);
                Some((sha, h["bytes"].as_u64(), named))
            })
            .collect()
    };
    let fits = |bytes: Option<u64>| match (hint.size, bytes) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    };
    let releases: Vec<&serde_json::Value> = json["releases"].as_array().into_iter().flatten().collect();
    let found = |release: &serde_json::Value, sha: String| {
        let other = !release["primary"].as_bool().unwrap_or(false);
        FileMatch {
            sha: Some(sha),
            release: other.then(|| release["version"].as_str().map(str::to_string)).flatten(),
            ..Default::default()
        }
    };

    // 1. The build is known: the version picked, or the mirror page it came
    //    from. Its own hash, by name, or its only file when a mirror renamed it.
    let picked = releases.iter().find(|r| {
        hint.version.is_some_and(|v| r["version"].as_str() == Some(v))
            || hint.page.is_some_and(|p| {
                r["links"].as_array().into_iter().flatten().any(|l| l["url"].as_str() == Some(p))
            })
    });
    if let Some(r) = picked {
        let hs = hashes(r);
        let by_name = hs.iter().find(|(_, b, named)| *named && fits(*b));
        let only = (hs.len() == 1 && fits(hs[0].1) && hint.size.is_some()).then(|| &hs[0]);
        if let Some((sha, _, _)) = by_name.or(only) {
            return found(r, sha.clone());
        }
    }

    // 2. Every release's file of this name, and the one whose size is the
    //    archive's. With no size to go on, the current build, as before.
    let named: Vec<(&serde_json::Value, String, Option<u64>)> = releases
        .iter()
        .flat_map(|r| hashes(r).into_iter().filter(|(_, _, n)| *n).map(move |(sha, b, _)| (*r, sha, b)))
        .collect();
    if hint.size.is_some() {
        if let Some((r, sha, _)) = named.iter().find(|(_, _, b)| b.is_some() && fits(*b)) {
            return found(r, sha.clone());
        }
    }
    // A size that matches no build at all is still checked against the
    // current one: a broken transfer must fail, not skip the check.
    if let Some((sha, _, _)) = hashes(json).into_iter().find(|(_, _, n)| *n) {
        return FileMatch { sha: Some(sha), ..Default::default() };
    }
    // Only an older build has a file of this name. It is that build's file
    // only when nothing says otherwise: never when the size is another one,
    // and never while the current build's hash is still being worked out -
    // a new build under the usual name was checked against the build before
    // it and always failed (Schedule I, October 2026). No hash then, and the
    // transfer's own length check stands.
    let current_pending = releases
        .iter()
        .any(|r| r["primary"].as_bool().unwrap_or(false) && hashes(r).is_empty());
    if let Some((r, sha, b)) = named.first() {
        if !current_pending && (hint.size.is_none() || b.is_none() || fits(*b)) {
            return found(r, sha.clone());
        }
        return FileMatch::default();
    }

    for addon in json["addons"].as_array().into_iter().flatten() {
        let named = addon["links"].as_array().into_iter().flatten().any(|l| l["name"].as_str().is_some_and(same));
        let hash = hashes(addon).into_iter().find(|(_, _, n)| *n).map(|(sha, _, _)| sha);
        // Fetched from one of its mirrors: the host may have renamed the file.
        let mirrored = hint.page.is_some_and(|p| addon["pages"].as_array().into_iter().flatten().any(|u| u.as_str() == Some(p)));
        let hash = hash.or_else(|| mirrored.then(|| hashes(addon).into_iter().next().map(|(sha, _, _)| sha)).flatten());
        if named || mirrored || hash.is_some() {
            let label = addon["label"].as_str().filter(|l| !l.trim().is_empty()).unwrap_or("Add-on").to_string();
            return FileMatch { sha: hash, addon: Some(label), release: None, repair: addon["kind"].as_str() == Some("repair") };
        }
    }
    FileMatch::default()
}

/// The SHA-256 of this row's archive, read off the window's thread with the
/// row's progress (Checked x of y). `Err(STOPPED)` on Pause or Cancel.
async fn hash_archive<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &Arc<AtomicU8>) -> Result<String, String> {
    let d = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    let stop = flag.clone();
    let path = PathBuf::from(&d.archive_path);
    let total = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let progress_app = app.clone();
    let pid = id.to_string();
    let actual = tauri::async_runtime::spawn_blocking(move || -> std::io::Result<String> {
        use std::io::Read;
        let mut file = std::fs::File::open(&path)?;
        let mut hasher = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buf = vec![0u8; 4 * 1024 * 1024];
        let mut done = 0u64;
        let mut last = Instant::now();
        loop {
            // Hashing a big archive takes a while; Pause and Cancel answer
            // between reads instead of after the last one.
            if stop.load(Ordering::SeqCst) != RUN {
                return Ok(String::new());
            }
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            done += n as u64;
            if last.elapsed().as_millis() >= 250 {
                last = Instant::now();
                edit(&progress_app, &pid, |d| {
                    d.extracted = done;
                    d.extract_total = Some(total);
                });
                emit(&progress_app, false);
            }
        }
        edit(&progress_app, &pid, |d| {
            d.extracted = done;
            d.extract_total = Some(total);
        });
        emit(&progress_app, false);
        Ok(hex::encode(hasher.finish().as_ref()))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("Could not read the archive to check it: {}", crate::logging::why(&e)))?;
    if flag.load(Ordering::SeqCst) != RUN {
        return Err(STOPPED.into());
    }
    Ok(actual)
}

/// Check the archive against the SHA-256 kryo.to lists for it. A mismatch
/// keeps the archive and marks it (`hash_mismatch`): Install anyway uses it,
/// Retry deletes it and downloads it again.
async fn verify<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &Arc<AtomicU8>) -> Result<(), String> {
    let d = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    let Some(expected) = d.sha256.clone() else { return Ok(()) };
    // Partly unpacked in place, what is left of it can only fail the check.
    // Installed anyway: checked once, and the player chose.
    if d.verified || d.installed_unmatched || crate::hatchzip::resumes(Path::new(&d.archive_path)) {
        return Ok(());
    }
    if flag.load(Ordering::SeqCst) != RUN {
        return Err(STOPPED.into());
    }
    set_status(app, id, Status::Verifying, None);
    let total = std::fs::metadata(&d.archive_path).map(|m| m.len()).unwrap_or(0);
    let actual = hash_archive(app, id, flag).await?;
    if actual != expected {
        // Who served it and what it is, so the reports can tell a host's bad
        // copy from a torn transfer (KB-0367: the same wrong file on several
        // PCs, and nothing said from where). No address, no link.
        let source = source_of(d.mirror.as_ref().map_or(d.url.as_str(), |m| m.page.as_str()));
        let head = std::fs::File::open(&d.archive_path)
            .and_then(|mut f| {
                use std::io::Read;
                let mut b = [0u8; 32];
                let n = f.read(&mut b)?;
                Ok(b[..n].to_vec())
            })
            .unwrap_or_default();
        let declared = seven_z_length(&head).map(|n| format!(", its header says {n} bytes")).unwrap_or_default();
        crate::logging::error(
            "download",
            &format!("{id}: sha256 {actual} is not {expected} (from {source}, {total} bytes, starts as {}{declared})", looks_like(&head)),
        );
        // The archive stays: the player decides between installing it anyway
        // and downloading it again (Retry, which throws this copy away).
        edit(app, id, |d| {
            d.hash_mismatch = true;
            d.extracted = 0;
            d.extract_total = None;
        });
        // A mirror gives the same wrong copy every time: Retry from it is no use.
        if d.mirror.is_some() {
            return Err(format!("The archive from {source} doesn't match kryo.to's checksum: that copy is not the right file. Take another mirror or Kryoto's own copy, or Install it anyway."));
        }
        return Err(format!("The archive from {source} doesn't match kryo.to's checksum. Install it anyway, or Retry to download it again."));
    }
    edit(app, id, |d| {
        d.verified = true;
        d.extracted = 0;
        d.extract_total = None;
    });
    Ok(())
}

/// A file's length and when it was last written (ms since 1970): what says
/// the file at a path is still the one that was read.
fn file_stamp(meta: &std::fs::Metadata) -> (u64, u64) {
    let written = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
    (meta.len(), written)
}

/// Another file under the same name since it was read (a fresh download over
/// it): everything read or matched of the old one goes. Going by the size
/// alone, a good copy of the same size as a damaged one kept the damaged
/// one's hash, and every Retry said it was not kryo.to's copy.
fn read_anew(d: &mut Download, stamp: (u64, u64)) {
    d.file_sha = None;
    d.tested = false;
    d.verified = false;
    d.sha256 = None;
    d.addon = None;
    d.repair = false;
    d.total = Some(stamp.0);
    d.received = stamp.0;
    d.file_stamp = Some(stamp);
}

/// The player's own archive (from_file.rs), at its turn: still there, read
/// once for its SHA-256 (the same check a download gets), and that matched
/// against every file kryo.to lists for the game. A match is Kryoto's copy,
/// verified, of that build or add-on. No match: 7-Zip tests the archive
/// itself, and it installs only at the player's word, marked not verified.
async fn check_own_file<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &Arc<AtomicU8>, client: &reqwest::Client) -> Result<(), String> {
    let d = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    let path = PathBuf::from(&d.archive_path);
    let Some(meta) = std::fs::metadata(&path).ok().filter(|m| m.is_file()) else {
        return Err(format!("Your file is not at {} any more. Put it back and press Retry, or install it from where it is now.", path.display()));
    };
    let size = meta.len();
    let stamp = file_stamp(&meta);
    if d.file_stamp != Some(stamp) {
        edit(app, id, |d| read_anew(d, stamp));
    }
    let d = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    if d.verified {
        return Ok(());
    }
    if flag.load(Ordering::SeqCst) != RUN {
        return Err(STOPPED.into());
    }
    let sha = match d.file_sha.clone() {
        Some(sha) => sha,
        None => {
            set_status(app, id, Status::Verifying, None);
            let sha = hash_archive(app, id, flag).await?;
            edit(app, id, |d| d.file_sha = Some(sha.clone()));
            persist(app);
            sha
        }
    };
    let slug = d.slug.clone().ok_or("Pick the game this file is for first.")?;
    let listing = game_listing(app, client, &slug).await;
    if let Some(found) = listing.as_ref().and_then(|json| crate::from_file::match_sha(json, &sha)) {
        crate::logging::info("download", &format!("{id}: {} is kryo.to's file for {slug} {}", d.file_name, found.what()));
        edit(app, id, |d| {
            d.sha256 = Some(sha.clone());
            d.verified = true;
            d.hash_mismatch = false;
            d.not_verified = false;
            d.addon = found.addon.clone();
            d.repair = found.repair;
            // That build, not pinned: kryo.to's newer one is offered as an update.
            if found.addon.is_none() {
                d.meta.version = found.version.clone().or(d.meta.version.take());
            }
            d.extracted = 0;
            d.extract_total = None;
        });
        persist(app);
        return Ok(());
    }
    // Matched nothing: the archive answers for itself before anything is written.
    if !d.tested {
        set_status(app, id, Status::Verifying, None);
        edit(app, id, |d| d.notice = Some("Testing the archive".into()));
        emit(app, true);
        let (progress_app, pid, stop, archive) = (app.clone(), id.to_string(), flag.clone(), path.clone());
        #[cfg(windows)]
        ensure_7zr(app).await;
        let tested = tauri::async_runtime::spawn_blocking(move || {
            crate::from_file::test_archive(
                &archive,
                &|done, total| {
                    edit(&progress_app, &pid, |d| {
                        d.extracted = done;
                        d.extract_total = total;
                    });
                    emit(&progress_app, false);
                },
                &stop,
            )
        })
        .await
        .map_err(|e| e.to_string())?;
        edit(app, id, |d| {
            d.notice = None;
            d.extracted = 0;
            d.extract_total = None;
        });
        match tested {
            Err(_) if flag.load(Ordering::SeqCst) != RUN => return Err(STOPPED.into()),
            Err(e) => return Err(format!("{} is damaged: {e}. Nothing was installed, and your file stays where it is. Download it again.", d.file_name)),
            Ok(by_tool) => {
                if !by_tool {
                    crate::logging::warn("download", &format!("{id}: no 7-Zip to test {} with; its headers were checked", d.file_name));
                }
                edit(app, id, |d| d.tested = true);
                persist(app);
            }
        }
    }
    let d = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    if d.not_verified {
        crate::logging::warn("download", &format!("{id}: installing {} for {slug}, matching no file kryo.to lists, at the player's word", d.file_name));
        // The add-on the dialog named it, by kryo.to's name for its file or
        // its size too: else a language pack went over its game as the game.
        let addon = crate::from_file::addon_of(listing.as_ref(), &d.file_name, size);
        edit(app, id, |d| {
            d.sha256 = None;
            // Its own name's build, if it says one: never kryo.to's current one.
            d.meta.version = crate::from_file::version_in_name(&d.file_name);
            if d.addon.is_none() {
                d.addon = addon.clone();
            }
        });
        return Ok(());
    }
    edit(app, id, |d| d.hash_mismatch = true);
    persist(app);
    let title = if is_placeholder(&d.meta.title, d.slug.as_deref()) { title_from_file(&d.file_name) } else { d.meta.title.clone() };
    Err(match listing {
        None => format!("Could not reach kryo.to to check {} against its copy. Retry once you are online, or Install anyway: it goes in marked as not verified against Kryoto's copy.", d.file_name),
        Some(_) => format!(
            "{} is not a copy of any file kryo.to lists for {title}: an older build, a re-pack or a changed copy. Install anyway, marked as not verified against Kryoto's copy, or pick another game for it.",
            d.file_name
        ),
    })
}

/// Queue the player's own archive `path` for the game `slug`: checked and
/// installed from where it is, as a finished download is (`check_own_file`,
/// then `install`). `not_verified`: the player already agreed to install it
/// if it matches nothing on kryo.to. The same file added again takes over
/// its stopped row, and keeps what was read of it. Its download id.
pub fn enqueue_file<R: Runtime>(app: &AppHandle<R>, path: &Path, size: u64, slug: String, title: Option<String>, not_verified: bool) -> Result<String, String> {
    crate::required::refuse()?;
    let state = app.state::<Downloads>();
    let archive_path = path.to_string_lossy().into_owned();
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let running = state.controls.lock().map(|c| c.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
    let same = |d: &Download| d.from_file && crate::settings::same_path(&d.archive_path, &archive_path);
    let found = state.list.lock().ok().and_then(|list| {
        list.iter().find(|d| same(d) && !matches!(d.status, Status::Installed | Status::Canceled)).map(|d| (d.id.clone(), running.contains(&d.id)))
    });
    if let Some((id, true)) = found {
        let _ = app.emit("notify", Notice::new("Already installing", "That file is already in Downloads.", None));
        return Ok(id);
    }
    if let Some((id, false)) = found {
        // Another game picked for it, or the same one again: what was read of
        // the file stays (its hash, its test) while the file is the same one
        // (`check_own_file`), what was said of a game goes.
        let keep_title = title.filter(|t| !is_placeholder(t, Some(&slug)));
        edit(app, &id, |d| {
            if d.slug.as_deref() != Some(slug.as_str()) {
                d.meta = CatalogMeta { title: keep_title.clone().unwrap_or_else(|| title_from_file(&d.file_name)), ..Default::default() };
                d.addon = None;
                d.repair = false;
            }
            d.slug = Some(slug.clone());
            d.sha256 = None;
            d.verified = false;
            d.hash_mismatch = false;
            d.not_verified = not_verified;
            d.error = None;
        });
        persist(app);
        requeue(app, &id)?;
        return Ok(id);
    }
    let id = format!("dl-{}-file", SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    let queue_order = state.list.lock().map(|l| l.iter().map(|d| d.queue_order).max().unwrap_or(0) + 1).unwrap_or(1);
    let ask_folder = {
        let settings = crate::settings::load(app);
        let installed = library::load(app).is_ok_and(|games| games.iter().any(|g| g.slug.as_deref() == Some(slug.as_str())));
        asks_for_folder(&settings, installed)
    };
    let named = title.filter(|t| !is_placeholder(t, Some(&slug))).or_else(|| title_in_file_name(&file_name));
    let item = Download {
        id: id.clone(),
        queue_order,
        ask_folder,
        from_file: true,
        not_verified,
        slug: Some(slug.clone()),
        file_name,
        archive_path,
        total: Some(size),
        received: size,
        added_at: now(),
        meta: CatalogMeta { title: named.unwrap_or(slug), ..Default::default() },
        ..Default::default()
    };
    state.list.lock().map_err(|_| "download list lock poisoned")?.insert(0, item);
    emit(app, true);
    if let Err(e) = persist_checked(app) {
        if let Ok(mut list) = state.list.lock() {
            list.retain(|d| d.id != id);
        }
        emit(app, true);
        return Err(format!("Could not save the download queue: {e}"));
    }
    let _ = app.emit("download-started", id.clone());
    if !ask_folder {
        start(app.clone(), id.clone());
    }
    Ok(id)
}

/* ── full speed behind other windows (KB-0306) ─────────────── */

/// Windows 11 runs the work of an app whose window is not in front on
/// efficiency footing (EcoQoS): on a CPU with efficiency cores it moves there
/// and slows right down. An unpack left running behind a game or a minimised
/// Kryoto took hours instead of minutes, and sped up again as soon as the
/// window came back to the front. While anything here holds this (a download's
/// turn, an uninstall), Kryoto tells Windows it is work the player is waiting
/// on; once nothing does, Windows decides again. The unpackers it starts are
/// told the same (`full_speed_child`). Nothing changes on other systems.
pub(crate) struct FullSpeed(());

static FULL_SPEED_HOLDERS: Mutex<usize> = Mutex::new(0);

pub(crate) fn full_speed() -> FullSpeed {
    let mut holders = FULL_SPEED_HOLDERS.lock().unwrap_or_else(|p| p.into_inner());
    if *holders == 0 {
        own_process_full_speed(true);
    }
    *holders += 1;
    FullSpeed(())
}

impl Drop for FullSpeed {
    fn drop(&mut self) {
        let mut holders = FULL_SPEED_HOLDERS.lock().unwrap_or_else(|p| p.into_inner());
        *holders = holders.saturating_sub(1);
        if *holders == 0 {
            own_process_full_speed(false);
        }
    }
}

fn own_process_full_speed(on: bool) {
    #[cfg(windows)]
    {
        // SAFETY: the pseudo handle for this process needs no closing.
        let ok = power_throttling(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() }, on);
        if !ok {
            crate::logging::warn("download", "Windows would not take the full-speed request; work behind other windows may run slower");
        }
    }
    #[cfg(not(windows))]
    let _ = on;
}

/// An unpacker this app started: full speed too, whichever window is in front.
pub(crate) fn full_speed_child(child: &std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        power_throttling(child.as_raw_handle(), true);
    }
    #[cfg(not(windows))]
    let _ = child;
}

/// `on`: never throttled (high QoS). Off: Windows' own choice again.
#[cfg(windows)]
fn power_throttling(process: windows_sys::Win32::Foundation::HANDLE, on: bool) -> bool {
    use windows_sys::Win32::System::Threading::{
        ProcessPowerThrottling, SetProcessInformation, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE,
    };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        StateMask: 0,
    };
    // SAFETY: a valid process handle and a state of the size given.
    unsafe {
        SetProcessInformation(
            process,
            ProcessPowerThrottling,
            &state as *const PROCESS_POWER_THROTTLING_STATE as *const core::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        ) != 0
    }
}

/* ── the queue ─────────────────────────────────────────────── */

/// Holding the turn; giving it back wakes whoever is next. While it is held
/// the work runs at full speed behind other windows (`FullSpeed`).
pub(crate) struct Turn<R: Runtime> {
    app: AppHandle<R>,
    _speed: FullSpeed,
}

impl<R: Runtime> Drop for Turn<R> {
    fn drop(&mut self) {
        let state = self.app.state::<Downloads>();
        if let Ok(mut a) = state.active.lock() {
            *a = None;
        }
        state.turn.notify_waiters();
    }
}

/// Queue order, then age: the order every screen and the scheduler agree on.
fn queue_key(d: &Download) -> (u64, u64) {
    (if d.queue_order == 0 { u64::MAX / 2 + d.added_at } else { d.queue_order }, d.added_at)
}

/// The waiting download that goes next: queued, with a live task, first in order.
fn next_in_line<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let state = app.state::<Downloads>();
    let alive: Vec<String> = state.controls.lock().ok()?.keys().cloned().collect();
    let list = state.list.lock().ok()?;
    list.iter()
        // One that waits for its hours, for its game to close, or for the
        // player to pick its DLC, is not in the way.
        .filter(|d| d.status == Status::Queued && alive.contains(&d.id) && d.hold.is_none() && !d.ask_parts)
        .min_by_key(|d| queue_key(d))
        .map(|d| d.id.clone())
}

/// Wait until it is this download's turn. None when it was paused or
/// cancelled while it waited.
pub(crate) async fn wait_for_turn<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &AtomicU8) -> Option<Turn<R>> {
    let state = app.state::<Downloads>();
    loop {
        if flag.load(Ordering::SeqCst) != RUN {
            return None;
        }
        let next = next_in_line(app);
        let mine = match state.active.lock() {
            Ok(mut active) if active.is_none() && next.as_deref() == Some(id) => {
                *active = Some(id.to_string());
                true
            }
            Ok(_) => false,
            Err(_) => return None,
        };
        if mine {
            edit(app, id, |d| d.started_at = Some(now()));
            return Some(Turn { app: app.clone(), _speed: full_speed() });
        }
        // Woken on every change; the timeout is only a safety net.
        let _ = tokio::time::timeout(std::time::Duration::from_millis(500), state.turn.notified()).await;
    }
}

/// Renumber the queue: `order` first, then whatever else is unfinished.
fn renumber<R: Runtime>(app: &AppHandle<R>, order: &[String]) {
    let state = app.state::<Downloads>();
    if let Ok(mut list) = state.list.lock() {
        let mut rest: Vec<(u64, u64, String)> = list
            .iter()
            .filter(|d| !matches!(d.status, Status::Installed | Status::Canceled) && !order.contains(&d.id))
            .map(|d| {
                let (a, b) = queue_key(d);
                (a, b, d.id.clone())
            })
            .collect();
        rest.sort();
        let all: Vec<String> = order.iter().cloned().chain(rest.into_iter().map(|r| r.2)).collect();
        for d in list.iter_mut() {
            if let Some(i) = all.iter().position(|x| x == &d.id) {
                d.queue_order = i as u64 + 1;
            }
        }
    };
}

/// The unfinished downloads other than the one running, in queue order.
fn waiting_order<R: Runtime>(app: &AppHandle<R>, active: Option<&str>) -> Vec<String> {
    let state = app.state::<Downloads>();
    let Ok(list) = state.list.lock() else { return Vec::new() };
    let mut v: Vec<&Download> = list
        .iter()
        .filter(|d| !matches!(d.status, Status::Installed | Status::Canceled) && Some(d.id.as_str()) != active)
        .collect();
    v.sort_by_key(|d| queue_key(d));
    v.into_iter().map(|d| d.id.clone()).collect()
}

/// Mark a stopped download queued again and start its task.
pub(crate) fn requeue<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<(), String> {
    // Resume, Retry and Move to now, from here, the phone or Remote: a
    // version kryo.to no longer allows (required.rs) carries nothing on.
    crate::required::refuse()?;
    if let Some(flag) = app.state::<Downloads>().controls.lock().map_err(|_| "Download controls are unavailable.")?.get(id) {
        return if flag.load(Ordering::SeqCst) == 0 { Ok(()) } else { Err("Wait for the download to stop, then try again.".into()) };
    }
    // Retry on a copy that failed its check deletes it and downloads again:
    // not when kryo.to said the game is gone (KB-0606).
    if edit(app, id, |_| {}).is_some_and(|d| d.hash_mismatch && !d.from_file && d.slug.as_deref().is_some_and(|slug| crate::catalog_gone::is_gone(app, slug))) {
        return Err("This game has been taken off kryo.to, so it cannot be downloaded again. The copy you have did not match kryo.to's checksum: Install anyway uses it as it is.".into());
    }
    // Worked out before `edit`, which holds the list.
    let doomed = edit(app, id, |_| {}).and_then(|d| unshared_archive(app, &d));
    edit(app, id, |d| {
        // Retry on an archive that failed its check: that copy is thrown away
        // and the download starts over (Install anyway clears the flag first).
        // The player's own file is checked again where it is instead.
        if d.hash_mismatch && d.from_file {
            d.hash_mismatch = false;
        } else if d.hash_mismatch {
            if let Some(path) = &doomed {
                let _ = std::fs::remove_file(path);
            }
            d.hash_mismatch = false;
            d.received = 0;
            d.segments.clear();
            d.archive_path.clear();
            d.verified = false;
            d.installed_unmatched = false;
        }
        d.error = None;
        d.status = Status::Queued;
        // Resumed without an answer: the default folder.
        d.ask_folder = false;
        d.tried_sources.clear();
    })
    .ok_or("That download is gone.")?;
    emit(app, true);
    start(app.clone(), id.to_string());
    Ok(())
}

/// What a cancelled row leaves on the disk goes: the archive, and whatever an
/// unpack had got to. On its own thread: a many-gigabyte delete can take a while
/// (antivirus, a slow disk), and the row says Cancelled straight away regardless.
fn clear_leftovers(archive: Option<String>, staging: Option<String>) {
    if let Some(dir) = staging {
        throw_away(PathBuf::from(dir));
    }
    if let Some(path) = archive {
        std::thread::spawn(move || {
            // Retry briefly on Windows where AV or a just-killed HatchZip can
            // hold the archive handle open for a moment, so half-eaten archives
            // are not orphaned in `_downloads`.
            for wait_ms in [0u64, 200, 500, 1000, 2000] {
                if wait_ms > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(wait_ms));
                }
                match std::fs::remove_file(&path) {
                    Ok(()) => break,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    Err(_) => {}
                }
            }
            crate::hatchzip::forget(Path::new(&path));
        });
    }
}

/// Delete a folder without making anyone wait. It changes name first, so a
/// Retry pressed straight after unpacks into a folder of its own and not into
/// one being deleted under it.
///
/// Only ever an unpack's own staging folder (`.Title.installing`): the row's
/// `staging` is read back from a file, and a damaged one must never name a
/// player's folder (KB-0375).
pub(crate) fn throw_away(dir: PathBuf) {
    if !is_staging(&dir) {
        crate::logging::warn("download", &format!("not deleting {}: not an unpack's staging folder", dir.display()));
        return;
    }
    let gone = dir.with_extension(format!("gone-{}", now()));
    let target = if std::fs::rename(&dir, &gone).is_ok() { gone } else { dir };
    std::thread::spawn(move || {
        let _ = std::fs::remove_dir_all(target);
    });
}

/// An unpack's staging folder by its name: `.<name>.installing`.
pub(crate) fn is_staging(dir: &Path) -> bool {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).is_some_and(|n| n.starts_with('.') && n.ends_with(".installing") && n.len() > ".installing".len() + 1)
}

fn settle_stopped<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &AtomicU8) -> Result<(), String> {
    if flag.load(Ordering::SeqCst) == CANCEL {
        let row = edit(app, id, |d| {
            if !d.from_file {
                d.received = 0;
            }
        });
        let (archive, staging) = row.map(|d| (unshared_archive(app, &d), d.staging)).unwrap_or_default();
        edit(app, id, |d| d.staging = None);
        set_status(app, id, Status::Canceled, None);
        clear_leftovers(archive, staging);
    } else {
        set_status(app, id, Status::Paused, None);
    }
    Ok(())
}

/// Windows' error text, said in terms of what the player can do about it.
pub(crate) fn explain_os_error(e: String) -> String {
    if e.contains("os error 225") {
        return format!(
            "{e}\n\nWindows Security blocked a file in this game as a threat. Game cracks and emulators are often flagged. Allow it under Windows Security > Virus & threat protection > Protection history, or add the library folder as an exclusion, then press Retry."
        );
    }
    if e.contains("os error 5)") && e.starts_with("Installing into") {
        return format!(
            "{e}\n\nWindows would not let Kryoto write there. Usually it is antivirus holding a file it is scanning, or a folder that needs administrator rights. Wait a moment and press Retry, or pick another library folder in Settings > Storage."
        );
    }
    // Linux: a second drive mounted for another user or read-only, most often
    // one under /media or /run/media (an NTFS disk from Windows). Players saw
    // only "Permission denied" (KB-0338).
    if cfg!(target_os = "linux") && (e.contains("os error 13)") || e.contains("os error 30)")) {
        let readonly = e.contains("os error 30)");
        return format!(
            "{e}\n\n{} Pick a folder in your home folder under Settings > Storage, or {}",
            if readonly { "That drive is mounted read-only." } else { "Your account may not write to that folder." },
            if readonly {
                "mount the drive with write access (an NTFS drive Windows left in Fast Startup or hibernation opens read-only: shut Windows down fully, or turn Fast Startup off)."
            } else {
                "give your account that folder (for example `sudo chown -R $USER` on it), or mount the drive with your user as its owner."
            }
        );
    }
    e
}

enum Transfer {
    Retry(String),
    Fatal(String),
    /// The server turned the address down (403, 410): it expired, or is
    /// bound to something this request is not.
    Refused(u16),
    /// What arrived is not the file this download started from: another
    /// length, another ETag, or a range that does not start where it was
    /// asked to. Start over rather than stitch two files into one archive.
    Restart(String),
    /// The server answered a range with the whole file: carry on in one stream.
    NoRanges,
    /// The connections slowed to a crawl (`SlowWatch`): what arrived is kept,
    /// and the download carries on over new ones.
    Slow,
    /// Our own host said it is busy and when to come back (a 503 or 429 with
    /// `Retry-After`, KB-0374: Backblaze throttling behind dl.kryo.to): the
    /// whole download waits that long, and it is neither a failure nor a cut.
    Busy(u64),
}

/// The longest one "busy, come back in N s" is waited out, whatever it asks.
const BUSY_MAX_WAIT: u64 = 120;

/// How long a download keeps waiting on busy answers alone, with no byte
/// coming in, before the waits count as failures again (and so, after a few,
/// hand it to a mirror): a host busy for this long is not busy for a moment.
const BUSY_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// What the player reads while our host asks for a pause.
const BUSY_NOTICE: &str = "Kryoto's storage is busy, continuing in a moment.";

/// A `Retry-After` in seconds, kept between 1 s and `BUSY_MAX_WAIT`.
/// dl.kryo.to sends a number; an HTTP date (allowed, never sent by it) reads
/// as the Worker's usual 10 s.
fn retry_after_secs(value: &str) -> u64 {
    value.trim().parse::<u64>().unwrap_or(10).clamp(1, BUSY_MAX_WAIT)
}

/// An answer from our own host asking us to come back later: a 503 or 429
/// with a `Retry-After`. `None` for anything else, which stays a retry.
fn busy_answer(code: u16, retry_after: Option<&str>, source: &str) -> Option<u64> {
    if source != OWN_HOST || !matches!(code, 429 | 503) {
        return None;
    }
    retry_after.map(retry_after_secs)
}

/// The wait for a busy answer: what it asked plus up to half again (at least
/// a second), drawn from `seed`, so every PC told "10 s" at the same moment
/// does not come back in the same second.
fn busy_wait(asked: u64, seed: u64) -> u64 {
    let spread = (asked / 2).max(1);
    asked + seed % (spread + 1)
}

/// A random number for `busy_wait`.
fn jitter_seed() -> u64 {
    let mut b = [0u8; 8];
    if getrandom::fill(&mut b).is_err() {
        return SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::from(d.subsec_nanos()));
    }
    u64::from_le_bytes(b)
}

/// The site's words when direct downloads are for supporters only (an owner
/// switch while the servers are full). Kryoto's own text, so a phone, the
/// Downloads page and a notice all say the same.
pub const SUPPORTER_REQUIRED: &str =
    "Direct downloads are for supporters right now, our servers are full. Donate from $5 for 30 days, or take a mirror.";

/// dl.kryo.to's reason for refusing our link (`{"error":"foreign_ip"}`,
/// `link_expired`, `gone`), read from a tiny range request: the transfer only
/// kept the status code, and a 403 is also what an expired or wrong link gets.
async fn refusal_reason(client: &reqwest::Client, url: &str) -> Option<String> {
    let res = tokio::time::timeout(ANSWER_TIMEOUT, client.get(url).header(reqwest::header::RANGE, "bytes=0-0").send()).await.ok()?.ok()?;
    if res.status().is_success() {
        return None;
    }
    let body: serde_json::Value = res.json().await.ok()?;
    body["error"].as_str().map(str::to_string)
}

/// The network mismatch behind "made for another network" (KB-0072): the
/// link is bound to the network that asked for it (a /24 or a /64), and this
/// downloader connects over whichever address family the system picks, which
/// need not be the one the Store or the mint used. Links say nothing about
/// their family any more (`link_bound`), so each family is asked in turn with
/// a one-byte request, and the one dl.kryo.to lets through is kept for the
/// row. When neither passes (a carrier that hands out a new IPv4 per
/// connection, say), the app mints the same file again for this PC and asks
/// once more, a few times: a carrier that hands out addresses from a pool
/// can land the mint and the download in two /24s, and the next pair in
/// one. A link that ran out (410) is minted again straight away. `None`
/// when nothing gets through.
async fn fresh_link<R: Runtime>(app: &AppHandle<R>, id: &str, client: &reqwest::Client, code: u16, jar: &Arc<reqwest::cookie::Jar>) -> Option<reqwest::Client> {
    let d = edit(app, id, |_| {})?;
    let reason = refusal_reason(client, &d.url).await;
    if code != 410 && reason.as_deref() == Some("foreign_ip") && link_bound(&d.url) {
        if let Some(passing) = passing_family(app, id, jar).await {
            return Some(passing);
        }
    }
    crate::logging::warn("download", &format!("{id}: our link was refused ({code}, {}); minting it again", reason.as_deref().unwrap_or("no reason given")));
    for attempt in 0..REMINTS {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        }
        if !remint_same_file(app, id).await {
            return None;
        }
        if let Some(passing) = passing_family(app, id, jar).await {
            return Some(passing);
        }
    }
    // Why, for the reports: whether kryo.to and its download server see this
    // PC from one network at all. Only yes or no is logged, never an address.
    let seen = network_views(app, &d.url).await;
    crate::logging::error("download", &format!("{id}: a fresh link was refused {REMINTS} times over every address family ({seen})"));
    None
}

/// How many fresh links a refused download asks for before it stops.
const REMINTS: usize = 3;

/// New connections a link is tried on over one family before the next
/// family. Some carriers (satellite lines, mobile networks behind a shared
/// address) send each new connection out from another address of theirs,
/// sometimes in another /24: the mint and the download then each landed
/// somewhere else, and one try per family missed the connection that would
/// have passed. A one-byte request each; a link that passes once has
/// started its download, and dl.kryo.to lets that operator carry on from
/// its other addresses (dl.kryo.to resume.ts).
const PROBES_PER_FAMILY: usize = 3;

/// What one probe of our link said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    Passes,
    Refused,
    /// No answer over this family: it does not reach dl.kryo.to from here.
    Unreachable,
}

/// The probes to run for a family: until one passes, at most
/// `PROBES_PER_FAMILY`, and none more once the family cannot connect.
fn keep_probing(results: &[Probe]) -> bool {
    results.len() < PROBES_PER_FAMILY && !results.iter().any(|p| matches!(p, Probe::Passes | Probe::Unreachable))
}

/// Whether kryo.to and dl.kryo.to see this PC from the same network (the
/// /24 or /64 a link is bound to), over each family this PC routes, said
/// in words for the log. Never logs an address.
async fn network_views<R: Runtime>(app: &AppHandle<R>, link: &str) -> String {
    let site = crate::settings::catalog_endpoint(&crate::settings::load(app));
    let Some(dl) = url::Url::parse(link).ok().map(|u| u.origin().ascii_serialization()) else { return "no link".into() };
    let mut out = Vec::new();
    for family in route_families() {
        let seen = |base: String| async move {
            let url = format!("{}/cdn-cgi/trace", base.trim_end_matches('/'));
            let client = crate::net::kryoto_tls(&url, client_builder()).local_address(family_addr(family)).timeout(std::time::Duration::from_secs(10)).build().ok()?;
            let body = client.get(&url).send().await.ok()?.text().await.ok()?;
            body.lines().find_map(|l| l.strip_prefix("ip=")).and_then(|ip| ip.trim().parse::<std::net::IpAddr>().ok()).map(network_of)
        };
        let (a, b, c) = (seen(site.clone()).await, seen(site.clone()).await, seen(dl.clone()).await);
        out.push(format!("IPv{family}: {}", network_verdict(a, b, c)));
    }
    out.join("; ")
}

/// The network a link is bound to: the /24 of an IPv4 address, the /64 of
/// an IPv6 one (kryo.to lib/dl-token.ts `ipPrefix`).
fn network_of(ip: std::net::IpAddr) -> String {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            format!("{}.{}.{}.0/24", o[0], o[1], o[2])
        }
        std::net::IpAddr::V6(v6) => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
    }
}

/// `site` twice (two connections) and `dl` once, in words.
fn network_verdict(site: Option<String>, again: Option<String>, dl: Option<String>) -> &'static str {
    match (site, again, dl) {
        (Some(a), Some(b), _) if a != b => "the network changes between connections",
        (Some(a), _, Some(c)) if a != c => "kryo.to and its download server see different networks (a VPN, proxy or split tunnel?)",
        (Some(_), _, Some(_)) => "the same network",
        _ => "could not tell",
    }
}

/// The order families are asked in: the one on record first, then the
/// others this PC has a route for.
fn families_to_probe(recorded: Option<u8>, routes: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = recorded.into_iter().collect();
    for f in routes.iter().copied().chain([4, 6]) {
        if !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// A client over the first family dl.kryo.to accepts the row's link from,
/// recorded on the row.
///
/// Built as the download's own client is (`own_client`): the same encrypted
/// handshake, so a network that cuts dl.kryo.to by name does not cut the
/// probe and call a good link refused, and the run's cookie jar, so the
/// resume pass the passing probe brings is kept with the row
/// (`keep_resume_pass`) and a reconnect later in the run is not refused.
async fn passing_family<R: Runtime>(app: &AppHandle<R>, id: &str, jar: &Arc<reqwest::cookie::Jar>) -> Option<reqwest::Client> {
    let d = edit(app, id, |_| {})?;
    let recorded = d.family.or_else(|| link_family(&d.url).map(|a| if a.is_ipv6() { 6 } else { 4 }));
    let (family, tries, client) = probe_families(&d.url, &families_to_probe(recorded, &route_families()), jar).await?;
    crate::logging::info("download", &format!("{id}: the link passes over IPv{family} (try {tries})"));
    edit(app, id, |d| d.family = Some(family));
    persist(app);
    Some(client)
}

/// The first family, try and client `url` passes on (`PROBES_PER_FAMILY`).
async fn probe_families(url: &str, families: &[u8], jar: &Arc<reqwest::cookie::Jar>) -> Option<(u8, usize, reqwest::Client)> {
    for &family in families {
        let mut results = Vec::new();
        while keep_probing(&results) {
            // A new client is a new connection, maybe from another address.
            let Ok(client) = crate::net::kryoto_tls(url, client_builder()).cookie_provider(jar.clone()).local_address(family_addr(family)).build() else { break };
            let probe = client.get(url).header(reqwest::header::RANGE, "bytes=0-0").send();
            let result = match tokio::time::timeout(ANSWER_TIMEOUT, probe).await {
                Ok(Ok(res)) if res.status().is_success() => Probe::Passes,
                Ok(Ok(_)) => Probe::Refused,
                _ => Probe::Unreachable,
            };
            results.push(result);
            if result == Probe::Passes {
                return Some((family, results.len(), client));
            }
        }
    }
    None
}

/// Our own link refused for good: the player's words, and - for a link bound
/// to another network - the game's page in the Store, where one press on
/// Download mints a fresh link that this row then carries on with
/// (`unfinished_copy`). The page opening is the fix; the text explains it.
///
/// Until 0.3.12 a refused link always opened the page. On 0.3.11 (to
/// 2026-11-21) 22 of the 29 installs that hit it had nobody signed in: the
/// app could not mint a link of its own, the page minted one over the web
/// view's way out (a proxy, a VPN, Encrypted Client Hello: 11 of the 29 also
/// logged "kryo.to answers the Store but not this app's own requests"), the
/// downloader was refused again, and the page opened again. Now a signed-out
/// player is asked to sign in, which lets the app mint over its own
/// connection, and the row goes again by itself once signed in; a signed-in
/// one, whose app minted and was still refused three times, is told what
/// does it. Only an expired link opens the page.
fn refused_ours<R: Runtime>(app: &AppHandle<R>, id: &str, code: u16) -> String {
    let signed_in = crate::phone::session(app).is_ok_and(|s| s.signed_in());
    if !signed_in && code != 410 {
        crate::phone::wait_for_sign_in(app, id, true);
    }
    if code == 410 {
        if let Some(slug) = edit(app, id, |_| {}).and_then(|d| d.slug) {
            let _ = app.emit_to("main", "store-download-page", slug);
        }
    }
    refused_own_text(code, signed_in)
}

/// What a refused link of ours means, for the person.
fn refused_own_text(code: u16, signed_in: bool) -> String {
    match (code, signed_in) {
        (410, _) => refused_text(410, false),
        (_, false) => REFUSED_SIGNED_OUT.into(),
        (_, true) => "kryo.to refused the link three times: this PC reaches kryo.to and its download server from different networks (a VPN, a proxy, or a mobile or satellite line that changes address can do this). Press Retry, turn the VPN or proxy off for kryo.to, or download the game from a mirror on its page.".into(),
    }
}

/// What a refused address means, for the person.
fn refused_text(code: u16, mirror: bool) -> String {
    match (mirror, code) {
        (true, _) => format!("The mirror refused the download twice (it answered {code}). Try another mirror, or our own copy."),
        (false, 410) => {
            "The download link expired. Press Download on the game's Store page again: it carries on from where it stopped.".into()
        }
        (false, _) => "kryo.to refused the link. Press Retry, or Download on the game's page again: it carries on from where it stopped.".into(),
    }
}

/// Resolve a mirror download (again, with `fresh`) and build the client its
/// file wants: the mirror's cookies, user agent and referer on every request,
/// and no more connections than the host puts up with. A mirror that took
/// over from our own server (`taken_over`) is asked without its page, as
/// when it took over: nobody asked for it, and a game may be in front.
async fn mirror_client<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &AtomicU8,
    fresh: bool,
    taken_over: bool,
    connections: u32,
) -> Result<(reqwest::Client, u32), String> {
    let state = app.state::<Downloads>();
    let d = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    let mirror = d.mirror.clone().ok_or("Not a mirror download.")?;
    let known = if fresh { None } else { state.resolved.lock().ok().and_then(|r| r.get(id).cloned()) };
    let resolved = match known {
        Some(r) => r,
        None => {
            set_status(app, id, Status::Resolving, None);
            let r = if taken_over {
                crate::resolvers::resolve_without_page(app, &mirror.page).await?
            } else {
                crate::resolvers::resolve(app, &mirror.page).await?
            };
            if flag.load(Ordering::SeqCst) != RUN {
                return Err("Stopped while the mirror was being asked.".into());
            }
            if let Ok(mut map) = state.resolved.lock() {
                map.insert(id.to_string(), r.clone());
            }
            r
        }
    };
    edit(app, id, |d| {
        d.url = resolved.url.clone();
        // The name the mirror gives the file, for when its address has none
        // (a page host's `/download?ticket=` says nothing about the file).
        if d.archive_path.is_empty() {
            if let Some(name) = &resolved.file_name {
                d.file_name = safe_name(name);
            }
        }
        if d.total.is_none() {
            d.total = resolved.size;
        }
        // A resolved file of another size is another file: start it over.
        if let (Some(size), Some(total)) = (resolved.size, d.total) {
            if size != total && !d.segments.is_empty() {
                d.segments.clear();
                d.received = 0;
                d.total = Some(size);
                d.etag = None;
            }
        }
    });
    persist(app);
    let mut headers = reqwest::header::HeaderMap::new();
    for (k, v) in &resolved.headers {
        if let (Ok(k), Ok(v)) = (reqwest::header::HeaderName::from_bytes(k.as_bytes()), reqwest::header::HeaderValue::from_str(v)) {
            headers.insert(k, v);
        }
    }
    // HTTP/1.1, as before HTTP/2 came in for our own link: a host's limit on
    // connections is counted in connections, and how each host's HTTP/2 copes
    // with many streams at once is not known.
    let client = client_builder()
        .http1_only()
        .user_agent(crate::resolvers::UA)
        .default_headers(headers)
        .build()
        .map_err(|e| e.to_string())?;
    Ok((client, connections.min(resolved.connections.max(1))))
}

/// The size of a file whose answer did not say it: from a one-byte range past the
/// first (some hosts treat `bytes=0-0` as the whole file), or a HEAD.
async fn size_by_asking(client: &reqwest::Client, url: &str) -> Option<u64> {
    let wait = std::time::Duration::from_secs(10);
    let ranged = client.get(url).header(reqwest::header::RANGE, "bytes=1-1").timeout(wait).send().await.ok();
    if let Some(total) = ranged.as_ref().and_then(content_range_of).and_then(|r| r.total) {
        return Some(total);
    }
    drop(ranged);
    client.head(url).timeout(wait).send().await.ok().filter(|r| r.status().is_success()).and_then(|r| r.content_length()).filter(|n| *n > 0)
}

/// The first chunk of an answer, waited on the way `transfer` waits on every
/// one. `None` for an empty answer, or when the download was stopped (the
/// caller looks at the flag).
async fn first_chunk<S, B>(stream: &mut S, flag: &AtomicU8) -> Result<Option<B>, String>
where
    S: futures_util::Stream<Item = reqwest::Result<B>> + Unpin,
{
    let asked = Instant::now();
    loop {
        let next = tokio::time::timeout(STOP_POLL, stream.next()).await;
        if flag.load(Ordering::SeqCst) != RUN {
            return Ok(None);
        }
        match next {
            Err(_) if asked.elapsed() >= STALL_TIMEOUT => return Err(format!("no data for {} s", STALL_TIMEOUT.as_secs())),
            Err(_) => continue,
            Ok(None) => return Ok(None),
            Ok(Some(Ok(chunk))) => return Ok(Some(chunk)),
            Ok(Some(Err(e))) => return Err(e.to_string()),
        }
    }
}

/// Move bytes on one stream. `Ok(true)` finished, `Ok(false)` paused or cancelled.
async fn transfer<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &AtomicU8,
    client: &reqwest::Client,
    settings: &crate::settings::Settings,
    limiter: &Limiter,
) -> Result<bool, Transfer> {
    let item = edit(app, id, |_| {}).ok_or(Transfer::Fatal("The download is gone.".into()))?;
    let mut on_disk = if item.archive_path.is_empty() {
        0
    } else {
        std::fs::metadata(&item.archive_path).map(|m| m.len()).unwrap_or(0)
    };
    // Longer than the file can be is not a partial download of it.
    if item.total.is_some_and(|t| on_disk > t) {
        on_disk = 0;
    }
    // Only what is known to be on the disk counts (`synced`).
    if let Some(synced) = item.synced {
        on_disk = on_disk.min(synced);
    }
    let mut request = client.get(&item.url);
    if on_disk > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={on_disk}-"));
    }
    let Some(response) = unless_stopped(flag, send(request)).await else { return Ok(false) };
    let response = response?;
    let status = response.status();
    if status.as_u16() == 416 && on_disk > 0 {
        // Nothing left past what is here: done, if what is here is the whole
        // file. Taking any 416 as "done" is how a file the size of the
        // download, with nothing in it, was once installed.
        let total = content_range_of(&response).and_then(|r| r.total).or(item.total);
        if total == Some(on_disk) {
            return Ok(true);
        }
        return Err(Transfer::Restart(format!("the server has {total:?} bytes and {on_disk} are here")));
    }
    let source = source_of(item.mirror.as_ref().map_or(item.url.as_str(), |m| m.page.as_str()));
    let response = check_answer(response, &source).await?;
    // Never written as the archive: a page or a message where the file should
    // be. A host that answers ranges with a page falls back to this one stream first.
    let response = refuse_by_type(response, &source).await?;
    let resumed = status.as_u16() == 206;
    let range = content_range_of(&response);
    let etag = etag_of(&response);
    if resumed {
        // The bytes must pick up exactly where the file on disk ends, from
        // the same file. Anything else would be appended in the wrong place.
        if range.and_then(|r| r.start) != Some(on_disk) {
            return Err(Transfer::Restart(format!("asked to resume at {on_disk}, the server sent {range:?}")));
        }
        if !same_file(item.etag.as_deref(), item.total, etag.as_deref(), range.and_then(|r| r.total)) {
            return Err(Transfer::Restart("the file on the server changed".into()));
        }
    }
    let total = if resumed { range.and_then(|r| r.total) } else { response.content_length() };
    // A file streamed with no length has no percentage, and only a pause and a
    // resume used to bring one (a resume's range says the size).
    let total = match total {
        Some(t) => Some(t),
        None => size_by_asking(client, &item.url).await,
    };

    let mut path = PathBuf::from(&item.archive_path);
    if item.archive_path.is_empty() {
        let name = response
            .headers()
            .get(reqwest::header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .and_then(filename_from_disposition)
            .or_else(|| (!item.file_name.is_empty()).then(|| item.file_name.clone()))
            .or_else(|| file_name_in_link(&item.url))
            .or_else(|| {
                response.url().path_segments().and_then(|mut s| s.next_back()).map(String::from)
            })
            .map(|n| safe_name(&n))
            .unwrap_or_else(|| format!("{}.7z", safe_name(&item.meta.title)));
        let dir = archive_dir(settings);
        std::fs::create_dir_all(&dir).map_err(|e| Transfer::Fatal(format!("Cannot write to {}: {e}", dir.display())))?;
        path = claim(app, id, &dir, &name);
        edit(app, id, |d| {
            d.file_name = name.clone();
            name_from_file(d);
        });
    }

    let mut stream = response.bytes_stream();
    // The start of a fresh answer is looked at before the file on disk is
    // touched: a page or a JSON message sent with an archive's type (or none)
    // is never written as the archive, and must not cost a resume its bytes.
    let first = if resumed {
        None
    } else {
        match first_chunk(&mut stream, flag).await {
            Err(e) => return Err(Transfer::Retry(e)),
            Ok(_) if flag.load(Ordering::SeqCst) != RUN => return Ok(false),
            Ok(Some(chunk)) => {
                if let Some(what) = not_the_file(None, &chunk) {
                    crate::logging::error("download", &format!("{id}: {source} refused before writing: it starts as {}", looks_like(&chunk)));
                    return Err(refuse_answer(what, &source));
                }
                if let Some(t) = total {
                    let check_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| item.file_name.clone());
                    if let Err(why) = check_head(&check_name, &chunk, t, &source) {
                        crate::logging::error("download", &format!("{id}: {source} refused before writing: {why} ({t} bytes on offer, starts as {})", looks_like(&chunk)));
                        return Err(Transfer::Fatal(why));
                    }
                    if let Some(why) = item.mirror.as_ref().zip(item.true_size).and_then(|(m, real)| short_copy(&m.host, t, real)) {
                        crate::logging::error("download", &format!("{id}: {source} refused before writing: {t} bytes on offer, kryo.to's file is {} bytes", item.true_size.unwrap_or(0)));
                        return Err(Transfer::Fatal(why));
                    }
                }
                Some(chunk)
            }
            Ok(None) => None,
        }
    };

    let file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(!resumed)
        .open(&path)
        .await
        .map_err(|e| Transfer::Fatal(format!("Cannot write {}: {e}", path.display())))?;
    let mut file = tokio::io::BufWriter::with_capacity(WRITE_BUFFER, file);
    if resumed {
        // At the end of what was asked for, not at whatever the end is now.
        file.seek(std::io::SeekFrom::Start(on_disk)).await.map_err(|e| Transfer::Fatal(e.to_string()))?;
    }
    let mut received = if resumed { on_disk } else { 0 };
    // Room for the rest of the archive, and for about as much again unpacked.
    // The exact unpacked size is checked again before extracting.
    if let Some(t) = total {
        crate::storage::check_download_room(&path_dir(&path), &install_parent(app, &item, settings), t.saturating_sub(received), t, install_size(&item), unpacks_in_place(&item), &item.meta.title)
            .map_err(Transfer::Fatal)?;
    }
    edit(app, id, |d| {
        d.received = received;
        d.total = total.or(d.total);
        d.segments.clear();
        if !resumed {
            d.etag = etag.clone();
            d.verified = false;
            d.installed_unmatched = false;
            d.synced = Some(0);
        }
    });

    if let Some(chunk) = first {
        file.write_all(&chunk)
            .await
            .map_err(|e| Transfer::Fatal(format!("Writing the download failed: {e}")))?;
        received += chunk.len() as u64;
        limiter.take(chunk.len() as u64).await;
    }
    // The disk catching up in the background, on a second handle to the file,
    // so the stream never waits on it: how far it had got once it is done.
    let mut syncing: Option<tokio::task::JoinHandle<Option<u64>>> = None;
    let mut last_sync = Instant::now();
    let mut meter = SpeedMeter::new(Instant::now(), received);
    let mut last_report = Instant::now();
    let mut last_persist = Instant::now();
    let mut last_data = Instant::now();
    let mut failure = None;
    loop {
        // Waiting on the next chunk is bounded, so Pause and Cancel answer
        // within a moment even on a connection that has gone quiet.
        let next = tokio::time::timeout(STOP_POLL, stream.next()).await;
        if flag.load(Ordering::SeqCst) != RUN {
            break;
        }
        let chunk = match next {
            Err(_) if last_data.elapsed() >= STALL_TIMEOUT => {
                failure = Some(format!("no data for {} s", STALL_TIMEOUT.as_secs()));
                break;
            }
            Err(_) => continue,
            Ok(None) => break,
            Ok(Some(Ok(chunk))) => chunk,
            Ok(Some(Err(e))) => {
                failure = Some(e.to_string());
                break;
            }
        };
        last_data = Instant::now();
        file.write_all(&chunk)
            .await
            .map_err(|e| Transfer::Fatal(format!("Writing the download failed: {e}")))?;
        received += chunk.len() as u64;
        // The cap applies on one stream too; it used to be skipped here.
        limiter.take(chunk.len() as u64).await;
        if last_report.elapsed().as_secs_f64() >= 1.0 {
            last_report = Instant::now();
            let speed = meter.add(last_report, received);
            edit(app, id, |d| {
                d.received = received;
                d.speed = speed;
                d.notice = None;
            });
            emit(app, false);
        }
        if last_sync.elapsed() >= CHECKPOINT_EVERY && syncing.as_ref().is_none_or(|t| t.is_finished()) {
            if let Some(Ok(Some(n))) = match syncing.take() { Some(t) => Some(t.await), None => None } {
                edit(app, id, |d| d.synced = Some(n));
            }
            file.flush().await.map_err(|e| Transfer::Fatal(format!("Writing the download failed: {e}")))?;
            let mark = received;
            if let Ok(handle) = file.get_ref().try_clone().await {
                syncing = Some(tokio::spawn(async move { handle.sync_data().await.ok().map(|()| mark) }));
            }
            last_sync = Instant::now();
        }
        if last_persist.elapsed().as_secs() >= 5 {
            persist(app);
            last_persist = Instant::now();
        }
    }
    // Cancelled: it is about to be deleted, so it is not flushed first.
    if flag.load(Ordering::SeqCst) == CANCEL {
        return Ok(false);
    }
    // On disk before it is counted: a resume starts from the file's length.
    file.flush().await.map_err(|e| Transfer::Fatal(format!("Writing the download failed: {e}")))?;
    // Paused: the file's length already says how far it got, so the sync only
    // matters for a power cut. It may not hold Pause up for minutes on a hard disk.
    let (synced, sync_error) = if flag.load(Ordering::SeqCst) == RUN {
        match file.get_ref().sync_data().await {
            Ok(()) => (true, None),
            Err(e) => (false, Some(e)),
        }
    } else {
        (matches!(tokio::time::timeout(STOP_SAVE_WAIT, file.get_ref().sync_data()).await, Ok(Ok(()))), None)
    };
    // Not all on the disk yet: the last mark that was stands.
    let earlier = match syncing.take() {
        Some(t) if t.is_finished() => t.await.ok().flatten(),
        _ => None,
    };
    edit(app, id, |d| {
        d.received = received;
        d.total = Some(d.total.unwrap_or(received).max(received));
        if synced {
            d.synced = Some(received);
        } else if let Some(n) = earlier {
            d.synced = Some(n.max(d.synced.unwrap_or(0)));
        }
    });
    persist(app);
    if flag.load(Ordering::SeqCst) != RUN {
        return Ok(false);
    }
    if let Some(e) = failure {
        return Err(Transfer::Retry(e));
    }
    if total.is_some_and(|t| received < t) {
        return Err(Transfer::Retry("the connection closed early".into()));
    }
    // Everything arrived, but the disk would not confirm it holds it: unpacking
    // what may not be there is how a damaged game gets installed (KB-0308).
    if let Some(e) = sync_error {
        return Err(Transfer::Fatal(disk_failed(&path, &e.to_string())));
    }
    Ok(true)
}

/// The words for a disk that would not confirm the download is on it.
fn disk_failed(path: &Path, e: &str) -> String {
    format!("Saving the download to the disk failed ({e}). Check the drive {} is on, then press Retry.", path_dir(path).display())
}

/// What a 416 (Range Not Satisfiable) means for a range that starts at `from`.
#[derive(Debug, PartialEq, Eq)]
enum Unsatisfiable {
    /// Nothing is left past `from` in the file this download expects: the range is done.
    Done,
    /// The server's file is another size (`Content-Range: bytes */N`): another
    /// file, so the download starts over rather than mixing the two.
    Restart(String),
    /// The same file, and still refused: a passing fault, asked again.
    Retry(String),
}

/// Read a 416 by the size the server says it has (`bytes */N`, KB-0308).
fn range_not_satisfiable(from: u64, expected: Option<u64>, server: Option<u64>) -> Unsatisfiable {
    match (expected, server) {
        (Some(e), Some(n)) if e != n => Unsatisfiable::Restart(format!("the file on the server is {n} bytes now, not {e}")),
        (_, Some(n)) if from >= n => Unsatisfiable::Done,
        (_, Some(n)) => Unsatisfiable::Retry(format!("the server refused bytes from {from} of a {n}-byte file")),
        (_, None) => Unsatisfiable::Retry(format!("the server refused bytes from {from} without saying the file's size")),
    }
}

/// Who served `url`, for the player and the reports: a mirror's name, or
/// Kryoto's own server. Never the address itself (signed links).
fn source_of(url: &str) -> String {
    let parsed = url::Url::parse(url).ok();
    let host = parsed.as_ref().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).unwrap_or_default();
    if host == "kryo.to" || host.ends_with(".kryo.to") {
        return OWN_HOST.into();
    }
    // Debug builds only: the local stand-in for dl.kryo.to (`is_ours`).
    #[cfg(debug_assertions)]
    if let Ok(dev) = std::env::var("KRYOTO_DEV_DOWNLOAD_HOST") {
        let port = parsed.as_ref().and_then(|u| u.port()).map(|p| format!(":{p}")).unwrap_or_default();
        if !dev.is_empty() && format!("{host}{port}") == dev {
            return OWN_HOST.into();
        }
    }
    crate::resolvers::classify(url).map(|(_, name)| name.to_string()).unwrap_or(host)
}

/// A host answered with a web page where the file should be.
fn web_page_sent(source: &str) -> String {
    format!("{source} sent a web page instead of the file. {}", another_source(source))
}

/// What the player reads for our own file host (dl.kryo.to).
const OWN_HOST: &str = "Kryoto's file host (dl.kryo.to)";

/// What to do when `source` sent the wrong thing: our own host is worth a
/// retry and then a mirror; a mirror is not, and our own copy is the way.
fn another_source(source: &str) -> &'static str {
    if source == OWN_HOST {
        "Retry in a few minutes, or download it from one of the game's mirrors on its page."
    } else {
        "Take another mirror, or Kryoto's own copy."
    }
}

/// What came back where the file was asked for, when it cannot be the file.
#[derive(Debug, PartialEq)]
enum NotTheFile {
    /// A web page: a host's "file removed" or wait page, a network's block page.
    Page,
    /// A JSON message, with its `error` when it was read (dl.kryo.to's
    /// `{"error":"storage_timeout"}`).
    Json(Option<String>),
}

/// An answer's Content-Type, as sent.
fn content_type(res: &reqwest::Response) -> Option<&str> {
    res.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok())
}

/// Is a 2xx answer something other than the file? Told by its Content-Type,
/// and by its first bytes when they are the start of the file (`head`, empty
/// when they are not): a page or a JSON message was once written as the
/// archive, and only the checksum at the end caught it.
fn not_the_file(content_type: Option<&str>, head: &[u8]) -> Option<NotTheFile> {
    let kind = content_type.unwrap_or_default().trim_start().to_ascii_lowercase();
    let kind = kind.split(';').next().unwrap_or_default().trim();
    if kind == "text/html" {
        return Some(NotTheFile::Page);
    }
    if kind == "application/json" || kind.ends_with("+json") {
        return Some(NotTheFile::Json(json_error(head)));
    }
    match looks_like(head) {
        "a web page" => Some(NotTheFile::Page),
        "a JSON answer" => Some(NotTheFile::Json(json_error(head))),
        _ => None,
    }
}

/// The `error` of a JSON message (`{"error":"storage_timeout"}`).
fn json_error(body: &[u8]) -> Option<String> {
    let body: serde_json::Value = serde_json::from_slice(body).ok()?;
    body["error"].as_str().map(str::to_string)
}

/// The start of an answer that is not the file, read for its reason: a
/// message is small, and an archive sent with the wrong type is not read whole.
async fn small_body(mut res: reqwest::Response) -> Vec<u8> {
    let mut body = Vec::new();
    let read = async {
        while body.len() < 64 * 1024 {
            match res.chunk().await {
                Ok(Some(chunk)) => body.extend_from_slice(&chunk),
                _ => break,
            }
        }
    };
    let _ = tokio::time::timeout(ANSWER_TIMEOUT, read).await;
    body
}

/// `not_the_file` by the Content-Type alone, with a JSON message's reason
/// read from its body. `Ok` hands the answer back when it may be the file.
async fn refuse_by_type(res: reqwest::Response, source: &str) -> Result<reqwest::Response, Transfer> {
    match not_the_file(content_type(&res), &[]) {
        None => Ok(res),
        Some(NotTheFile::Json(None)) => Err(refuse_answer(NotTheFile::Json(json_error(&small_body(res).await)), source)),
        // Which page, and from where: a network's or a security program's
        // block page arrives as dl.kryo.to's answer, and "a web page" alone
        // left twelve failures with nothing to go on (2026-12-05).
        Some(NotTheFile::Page) => {
            let host = res.url().host_str().unwrap_or_default().to_string();
            let title = page_title(&small_body(res).await);
            Err(Transfer::Fatal(web_page_named(source, title.as_deref(), &host)))
        }
        Some(what) => Err(refuse_answer(what, source)),
    }
}

/// `web_page_sent`, saying which page it was (its title) and, when it is not
/// the host asked, who sent it.
fn web_page_named(source: &str, title: Option<&str>, host: &str) -> String {
    let base = web_page_sent(source);
    let asked = source_host_is(source, host);
    let what = match (title, asked) {
        (Some(t), true) => format!(" (\"{t}\")"),
        (Some(t), false) => format!(" (\"{t}\", from {host})"),
        (None, false) if !host.is_empty() => format!(" (from {host})"),
        _ => return base,
    };
    base.replacen(" instead of the file.", &format!(" instead of the file{what}."), 1)
}

/// Whether `host` is the host `source` names (our own is dl.kryo.to).
fn source_host_is(source: &str, host: &str) -> bool {
    if source == OWN_HOST {
        return host == "dl.kryo.to" || host.ends_with(".kryo.to") || host == "kryo.to";
    }
    // A mirror is named by its service; its pages come from its own hosts.
    !host.is_empty() && host.to_ascii_lowercase().contains(&source.to_ascii_lowercase().replace(' ', ""))
}

/// A page's `<title>`, as plain words (at most 80 characters), when it has one.
fn page_title(body: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(body);
    let lower = text.to_ascii_lowercase();
    let open = lower.find("<title")?;
    let start = open + lower[open..].find('>')? + 1;
    let end = start + lower[start..].find("</title")?;
    let raw = text[start..end]
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#039;", "'");
    let words: String = raw.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(80).collect();
    (!words.is_empty()).then_some(words)
}

/// What to do with an answer that is not the file. A message from our own
/// host is the host failing for now (its storage timing out), so it is tried
/// again like a 5xx, and its mirrors after that; a page, or a mirror's
/// message, is not the file and will not turn into it.
fn refuse_answer(what: NotTheFile, source: &str) -> Transfer {
    match what {
        NotTheFile::Page => Transfer::Fatal(web_page_sent(source)),
        NotTheFile::Json(reason) if source == OWN_HOST => Transfer::Retry(own_host_trouble(reason.as_deref().unwrap_or("no reason given"))),
        NotTheFile::Json(reason) => Transfer::Fatal(format!(
            "{source} sent a message instead of the file{}. {}",
            reason.map(|r| format!(" ({r})")).unwrap_or_default(),
            another_source(source)
        )),
    }
}

/// How the player is told our own host failed, by the reason it gave. Every
/// line starts the same (`OWN_TROUBLE`), so the retry notice can say so.
fn own_host_trouble(reason: &str) -> String {
    if reason.contains("timeout") {
        format!("{OWN_TROUBLE}timed out ({reason})")
    } else {
        format!("{OWN_TROUBLE}had a problem ({reason})")
    }
}

/// How `own_host_trouble` starts.
const OWN_TROUBLE: &str = "Kryoto's file host ";

/// `check_status`, and for a 5xx from our own host the reason its JSON body
/// gives (`{"error":"storage_timeout"}`): the log said only "the server
/// answered 503", and the player read "Connection lost".
async fn check_answer(res: reqwest::Response, source: &str) -> Result<reqwest::Response, Transfer> {
    let code = res.status().as_u16();
    // "Busy, come back in N s" (KB-0374): a pause, not a failure.
    let retry_after = res.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok());
    if let Some(secs) = busy_answer(code, retry_after, source) {
        return Err(Transfer::Busy(secs));
    }
    match check_status(code) {
        Ok(()) => Ok(res),
        Err(Transfer::Retry(e)) if code >= 500 && source == OWN_HOST => {
            Err(Transfer::Retry(json_error(&small_body(res).await).map_or(e, |reason| own_host_trouble(&reason))))
        }
        Err(e) => Err(e),
    }
}

/// The notice while a download waits to try again.
fn retry_notice(e: &str, wait: u64) -> String {
    if e.starts_with(OWN_TROUBLE) {
        format!("{e}. Trying again in {wait} s.")
    } else {
        format!("Connection lost. Trying again in {wait} s.")
    }
}

/// Why a download stopped after trying again and again.
fn kept_failing(e: &str) -> String {
    if e.starts_with(OWN_TROUBLE) {
        format!("{e} on every try. {}", another_source(OWN_HOST))
    } else {
        format!("The connection kept dropping ({e}). Resume to try again.")
    }
}

/// The 7z signature every 7z archive starts with.
pub(crate) const SEVEN_Z_MAGIC: [u8; 6] = [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C];

/// What the first bytes of a download are, in words, for a report.
pub(crate) fn looks_like(head: &[u8]) -> &'static str {
    let text = String::from_utf8_lossy(&head[..head.len().min(64)]).trim_start().to_ascii_lowercase();
    if head.starts_with(&SEVEN_Z_MAGIC) {
        "a 7z archive"
    } else if head.starts_with(b"PK\x03\x04") {
        "a zip archive"
    } else if head.starts_with(b"Rar!") {
        "a rar archive"
    } else if text.starts_with('<') || text.starts_with("<!doctype") {
        "a web page"
    } else if text.starts_with('{') {
        "a JSON answer"
    } else if head.iter().all(|b| *b == 0) {
        "zeros"
    } else {
        "something else"
    }
}

/// How long a 7z archive says it is, from its 32-byte start header: the
/// header, then everything up to and including its end header. `None` when
/// `head` is not a 7z start header.
pub(crate) fn seven_z_length(head: &[u8]) -> Option<u64> {
    if head.len() < 32 || !head.starts_with(&SEVEN_Z_MAGIC) {
        return None;
    }
    let u64_at = |at: usize| u64::from_le_bytes(head[at..at + 8].try_into().unwrap_or([0; 8]));
    32u64.checked_add(u64_at(12))?.checked_add(u64_at(20))
}

/// The first 32 bytes, as a probe got them, against the size the host says
/// its file is: is this the archive, whole? `Err` names what it is instead
/// (KB-0367: the same wrong file came down on several PCs, the reports did not
/// say from where, and 7-Zip then said "Cannot open the file as [7z] archive").
fn check_head(name: &str, head: &[u8], total: u64, source: &str) -> Result<(), String> {
    let is_7z = name.to_ascii_lowercase().ends_with(".7z");
    if !is_7z || head.len() < 32 {
        return Ok(());
    }
    match seven_z_length(head) {
        None => Err(format!("{source} sent {} instead of the game's archive. {}", looks_like(head), another_source(source))),
        Some(len) if len > total => Err(format!(
            "{source}{CUT_SHORT}: {} of {}. {}",
            crate::storage::human_size(total),
            crate::storage::human_size(len),
            another_source(source)
        )),
        Some(_) => Ok(()),
    }
}

/// What a status code means for a download.
fn check_status(code: u16) -> Result<(), Transfer> {
    match code {
        200 | 206 => Ok(()),
        401 | 403 | 410 => Err(Transfer::Refused(code)),
        408 | 429 => Err(Transfer::Retry(format!("the server answered {code}"))),
        // The host took the file down (a takedown, or blocked in this country).
        451 => Err(Transfer::Fatal("This host has taken the file down or blocks it in your country (it answered 451). Take another mirror, or Kryoto's own copy.".into())),
        404 => Err(Transfer::Fatal("The file is not on this host any more (it answered 404). Take another mirror, or Kryoto's own copy.".into())),
        s if s >= 500 => Err(Transfer::Retry(format!("the server answered {s}"))),
        s => Err(Transfer::Fatal(format!("The download failed: the server answered {s}."))),
    }
}

/// Fetch in parallel: the file is split into ranges, each on its own
/// connection, written straight to its place in a file made at full size. A
/// server that does not do ranges falls back to one stream.
#[allow(clippy::too_many_arguments)]
async fn transfer_parallel<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    flag: &AtomicU8,
    client: &reqwest::Client,
    settings: &crate::settings::Settings,
    connections: u32,
    limiter: &Arc<Limiter>,
    watch_slow: bool,
) -> Result<bool, Transfer> {
    let mut item = edit(app, id, |_| {}).ok_or(Transfer::Fatal("The download is gone.".into()))?;
    let on_disk = Path::new(&item.archive_path).is_file();
    // Started on one stream (the server had no ranges then): carry on there,
    // rather than throw away what is on disk.
    if item.segments.is_empty() && !item.archive_path.is_empty() && on_disk && item.received > 0 {
        return transfer(app, id, flag, client, settings, limiter).await;
    }
    let resumable = !item.segments.is_empty() && !item.archive_path.is_empty() && on_disk;
    if !resumable {
        // The first 32 bytes, not one: a 7z's start header says how long the
        // archive is, so a copy cut short or a page in its place is told
        // before a byte is written (`check_head`).
        let probe = send(client.get(&item.url).header(reqwest::header::RANGE, "bytes=0-31"));
        let Some(probe) = unless_stopped(flag, probe).await else { return Ok(false) };
        let probe = probe?;
        let source = source_of(item.mirror.as_ref().map_or(item.url.as_str(), |m| m.page.as_str()));
        let probe = check_answer(probe, &source).await?;
        // Before the one-stream fallback: a page answers a range with 200,
        // and was then downloaded as the archive (2026-11-22, a block page).
        let probe = refuse_by_type(probe, &source).await?;
        let total = (probe.status().as_u16() == 206).then(|| content_range_of(&probe).and_then(|r| r.total)).flatten();
        let Some(total) = total.filter(|t| *t > 0) else {
            drop(probe);
            return transfer(app, id, flag, client, settings, limiter).await;
        };
        let etag = etag_of(&probe);
        let name = probe
            .headers()
            .get(reqwest::header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .and_then(filename_from_disposition)
            .or_else(|| (!item.file_name.is_empty()).then(|| item.file_name.clone()))
            .or_else(|| file_name_in_link(&item.url))
            .or_else(|| probe.url().path_segments().and_then(|mut s| s.next_back()).map(String::from))
            .map(|n| safe_name(&n))
            .unwrap_or_else(|| format!("{}.7z", safe_name(&item.meta.title)));
        let head = tokio::time::timeout(ANSWER_TIMEOUT, probe.bytes()).await.ok().and_then(Result::ok).unwrap_or_default();
        // Any archive, not only a 7z: none starts as a page or a message.
        if let Some(what) = not_the_file(None, &head) {
            crate::logging::error("download", &format!("{id}: {source} refused before writing: it starts as {} ({total} bytes on offer)", looks_like(&head)));
            return Err(refuse_answer(what, &source));
        }
        if let Err(why) = check_head(&name, &head, total, &source) {
            crate::logging::error("download", &format!("{id}: {source} refused before writing: {} ({total} bytes on offer, starts as {})", why, looks_like(&head)));
            return Err(Transfer::Fatal(why));
        }
        // Shorter than the file kryo.to knows (KB-0367), whatever its header says.
        if let Some(why) = item.mirror.as_ref().zip(item.true_size).and_then(|(m, real)| short_copy(&m.host, total, real)) {
            crate::logging::error("download", &format!("{id}: {source} refused before writing: {total} bytes on offer, kryo.to's file is {} bytes", item.true_size.unwrap_or(0)));
            return Err(Transfer::Fatal(why));
        }
        let dir = archive_dir(settings);
        crate::storage::check_download_room(&dir, &install_parent(app, &item, settings), total, total, install_size(&item), unpacks_in_place(&item), &item.meta.title).map_err(Transfer::Fatal)?;
        std::fs::create_dir_all(&dir).map_err(|e| Transfer::Fatal(format!("Cannot write to {}: {e}", dir.display())))?;
        let path = claim(app, id, &dir, &name);
        crate::hatchzip::forget(&path);
        let file = std::fs::File::create(&path).map_err(|e| Transfer::Fatal(format!("Cannot write {}: {e}", path.display())))?;
        file.set_len(total).map_err(|e| Transfer::Fatal(format!("Cannot make room for {}: {e}", path.display())))?;
        drop(file);
        let segments = if source == OWN_HOST { split_own(total, connections) } else { split(total, connections) };
        edit(app, id, |d| {
            d.file_name = name.clone();
            name_from_file(d);
            d.total = Some(total);
            d.received = 0;
            d.segments = segments;
            d.etag = etag;
            d.verified = false;
            d.installed_unmatched = false;
        });
        persist(app);
        item = edit(app, id, |_| {}).ok_or(Transfer::Fatal("The download is gone.".into()))?;
    }

    let path = PathBuf::from(&item.archive_path);
    let segments = Arc::new(item.segments.clone());
    let progress: Arc<Vec<AtomicU64>> = Arc::new(segments.iter().map(|s| AtomicU64::new(s.done.min(s.len()))).collect());
    // What has come in, flushed or not, for the speed and the bar. `progress` only
    // moves every 8 MB a connection, all of them about together: on a line under
    // about 30 Mbit that is a 32 MB step every 8 s, and the speed read 0 in between.
    let arrived: Arc<Vec<AtomicU64>> = Arc::new(segments.iter().map(|s| AtomicU64::new(s.done.min(s.len()))).collect());
    let expect = Arc::new(Expected { etag: item.etag.clone(), total: item.total });
    let stop = Arc::new(AtomicU8::new(RUN));
    // The unfinished ranges, handed out one at a time to whichever connection
    // is free. A connection that drops tries its range again by itself a few
    // times; only one that keeps failing stops taking more, and the whole
    // thing is then retried from where each range got to.
    let queue: Arc<Vec<usize>> = Arc::new((0..segments.len()).filter(|&i| segments[i].done < segments[i].len()).collect());
    let next = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let workers = (connections.max(1) as usize).min(queue.len().max(1));
    let mut tasks = Vec::new();
    for _ in 0..workers {
        let (client, url, path, progress, arrived, limiter, stop, segments, queue, next, expect) = (
            client.clone(),
            item.url.clone(),
            path.clone(),
            progress.clone(),
            arrived.clone(),
            limiter.clone(),
            stop.clone(),
            segments.clone(),
            queue.clone(),
            next.clone(),
            expect.clone(),
        );
        tasks.push(tokio::spawn(async move {
            loop {
                let Some(&i) = queue.get(next.fetch_add(1, Ordering::SeqCst)) else { return Ok(()) };
                if stop.load(Ordering::SeqCst) != RUN {
                    return Ok(());
                }
                let mut tries = 0;
                loop {
                    let before = progress[i].load(Ordering::SeqCst);
                    match fetch_range(&client, &url, &path, i, segments[i].clone(), &progress, &arrived, &stop, &limiter, &expect).await {
                        Ok(()) => break,
                        Err(Transfer::Retry(e)) => {
                            if progress[i].load(Ordering::SeqCst) > before {
                                tries = 0;
                            }
                            tries += 1;
                            if tries > RANGE_RETRIES || !wait_unless_stopped(&stop, 1u64 << tries).await {
                                return Err(Transfer::Retry(e));
                            }
                        }
                        Err(other) => {
                            // Nothing the others fetch from here on can be used.
                            stop.store(HALT, Ordering::SeqCst);
                            return Err(other);
                        }
                    }
                }
            }
        }));
    }

    let mut last_sum: u64 = arrived.iter().map(|p| p.load(Ordering::SeqCst)).sum();
    let mut meter = SpeedMeter::new(Instant::now(), last_sum);
    let mut last_checkpoint = Instant::now();
    let mut saving: Option<tokio::task::JoinHandle<()>> = None;
    // How long the last save took, in ms (`checkpoint_gap`).
    let save_took = Arc::new(AtomicU64::new(0));
    let mut slow = SlowWatch::new(Instant::now());
    let mut crawled = false;
    let whole: u64 = segments.iter().map(Segment::len).sum::<u64>() + segments.first().map_or(0, |s| s.start);
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        // Pause and cancel reach the connections through `stop`.
        if flag.load(Ordering::SeqCst) != RUN {
            stop.store(flag.load(Ordering::SeqCst), Ordering::SeqCst);
        }
        if stop.load(Ordering::SeqCst) != RUN {
            // Give the connections a moment to stop on their own, then stop
            // the rest outright: one still waiting for a server to answer
            // used to hold Pause and Cancel for as long as the server took.
            // Safe, because progress only counts bytes already flushed.
            let deadline = Instant::now() + std::time::Duration::from_millis(1200);
            while Instant::now() < deadline && !tasks.iter().all(|t| t.is_finished()) {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            for t in &tasks {
                t.abort();
            }
            break;
        }
        let sum: u64 = arrived.iter().map(|p| p.load(Ordering::SeqCst)).sum();
        let speed = meter.add(Instant::now(), sum);
        // Throttled to a crawl: stop the connections (what they have is
        // counted as on a pause) and let `fetch_all` start new ones.
        // Slow because a game is running or it is not time yet: not a crawl.
        if limiter.is_held_back() {
            slow = SlowWatch::new(Instant::now());
        } else if watch_slow && slow.note(Instant::now(), speed, item.total.unwrap_or(whole).saturating_sub(sum)) {
            crawled = true;
            stop.store(HALT, Ordering::SeqCst);
            continue;
        }
        if sum > last_sum {
            edit(app, id, |d| d.notice = None);
        }
        last_sum = sum;
        edit(app, id, |d| {
            d.received = sum;
            d.speed = speed;
        });
        emit(app, false);
        // Saved in the background, so a slow disk never holds up the count.
        // Not every 5 s, as it was: each save flushes the whole archive to
        // disk while every connection is still writing into it, and on a hard
        // disk that flush held the writes up for seconds at a time. A crash
        // now costs at most this much downloading again.
        let took = std::time::Duration::from_millis(save_took.load(Ordering::SeqCst));
        if last_checkpoint.elapsed() >= checkpoint_gap(took) && saving.as_ref().is_none_or(|t| t.is_finished()) {
            let (app, id, path, progress, save_took) = (app.clone(), id.to_string(), path.clone(), progress.clone(), save_took.clone());
            // A failed one only means the next save covers this stretch too.
            saving = Some(tokio::spawn(async move {
                let started = Instant::now();
                let _ = checkpoint(&app, &id, &path, &progress).await;
                save_took.store(started.elapsed().as_millis() as u64, Ordering::SeqCst);
            }));
            last_checkpoint = Instant::now();
        }
        if tasks.iter().all(|t| t.is_finished()) {
            break;
        }
    }
    let mut retry = None;
    let mut fatal = None;
    let mut refused = None;
    let mut restart = None;
    let mut no_ranges = false;
    // The longest wait any connection was asked for: one busy answer stops
    // every connection (`HALT`), so the host is asked again once, not by each.
    let mut busy: Option<u64> = None;
    for t in tasks {
        match t.await {
            Ok(Ok(())) => {}
            Ok(Err(Transfer::Retry(e))) => retry = Some(e),
            Ok(Err(Transfer::Fatal(e))) => fatal = Some(e),
            Ok(Err(Transfer::Refused(code))) => refused = Some(code),
            Ok(Err(Transfer::Restart(e))) => restart = Some(e),
            Ok(Err(Transfer::NoRanges)) => no_ranges = true,
            Ok(Err(Transfer::Busy(secs))) => busy = busy.max(Some(secs)),
            Ok(Err(Transfer::Slow)) => {}
            Err(e) if e.is_cancelled() => {}
            Err(e) => retry = Some(e.to_string()),
        }
    }
    // Cancelled: the file is about to be deleted, so neither wait for the save
    // in flight nor flush it. Flushing gigabytes of a big download to disk
    // first is what kept Cancel spinning for minutes.
    if flag.load(Ordering::SeqCst) == CANCEL {
        if let Some(t) = saving {
            t.abort();
        }
        return Ok(false);
    }
    let sum: u64 = progress.iter().map(|p| p.load(Ordering::SeqCst)).sum();
    edit(app, id, |d| d.received = sum);
    if flag.load(Ordering::SeqCst) == PAUSE {
        // A pause does not wait for the disk. Syncing a big archive can take
        // minutes on a hard disk, and the row sat on Pausing all that while. The
        // save carries on by itself; a resume before it lands fetches again what
        // the last one had not reached, which is at most `CHECKPOINT_EVERY` of it.
        let (app, id, path, progress) = (app.clone(), id.to_string(), path.clone(), progress.clone());
        let mut last_save = tokio::spawn(async move {
            if let Some(t) = saving {
                let _ = t.await;
            }
            let _ = checkpoint(&app, &id, &path, &progress).await;
        });
        let _ = tokio::time::timeout(STOP_SAVE_WAIT, &mut last_save).await;
        return Ok(false);
    }
    if let Some(t) = saving {
        let _ = t.await;
    }
    let saved = checkpoint(app, id, &path, &progress).await;
    if let Some(e) = fatal {
        return Err(Transfer::Fatal(e));
    }
    if let Some(e) = restart {
        return Err(Transfer::Restart(e));
    }
    if no_ranges {
        return Err(Transfer::NoRanges);
    }
    if crawled && progress.iter().zip(segments.iter()).any(|(p, s)| p.load(Ordering::SeqCst) < s.len()) {
        return Err(Transfer::Slow);
    }
    if let Some(code) = refused {
        return Err(Transfer::Refused(code));
    }
    if flag.load(Ordering::SeqCst) != RUN {
        return Ok(false);
    }
    // Before a retry: the others were stopped by the busy one, not cut.
    if let Some(secs) = busy {
        return Err(Transfer::Busy(secs));
    }
    if let Some(e) = retry {
        return Err(Transfer::Retry(e));
    }
    if progress.iter().zip(segments.iter()).any(|(p, s)| p.load(Ordering::SeqCst) < s.len()) {
        return Err(Transfer::Retry("a range was left unfinished".into()));
    }
    // Every range arrived, but the disk would not confirm it holds them: the
    // archive is not unpacked on trust (KB-0308).
    if let Err(e) = saved {
        return Err(Transfer::Fatal(disk_failed(&path, &e)));
    }
    Ok(true)
}

/// How often a ranged download saves how far it has got (`checkpoint`).
const CHECKPOINT_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

/// The time from one save to the next: `CHECKPOINT_EVERY`, or ten times what
/// the last save took when that is longer.
///
/// A save puts everything the system still holds of the archive on the disk.
/// On a fast line into a hard disk that is gigabytes every 15 s, the flush
/// takes longer than the gap, the disk does nothing else meanwhile, every
/// connection waits on its writes, and the speed fell to 0 B/s and shot back
/// up again, round and round (KB-0117: "from 150 MB/s to 0 and back"). Spaced
/// by what the disk needs, a save holds the download up a tenth of the time
/// at most; a crash then costs a little more downloading again.
fn checkpoint_gap(last_took: std::time::Duration) -> std::time::Duration {
    CHECKPOINT_EVERY.max(last_took * 10)
}
/// The longest Pause waits for the disk before saying Paused.
const STOP_SAVE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Where an archive is written: the folder picked in Settings > Storage, else
/// `_downloads` in the library folder the game goes to.
fn archive_dir(settings: &crate::settings::Settings) -> PathBuf {
    match settings.download_dir.trim() {
        "" => Path::new(&settings.library_dir).join("_downloads"),
        own => PathBuf::from(own),
    }
}

/// Another row still needs the file at `path`: one not finished, the player's
/// own file, an installed game's kept archive (Get the files back reads it),
/// or a cancelled one whose task (`running`) has not let go of it yet. Two
/// mirrors of one release send the same file name, and a second row used to
/// write over the first's archive, and its Cancel deleted the other's.
fn archive_shared(list: &[Download], running: &[String], id: &str, path: &str) -> bool {
    !path.is_empty()
        && list.iter().any(|d| {
            d.id != id
                && crate::settings::same_path(&d.archive_path, path)
                && match d.status {
                    _ if d.from_file => true,
                    Status::Canceled => running.contains(&d.id),
                    Status::Installed => Path::new(&d.archive_path).is_file(),
                    _ => true,
                }
        })
}

/// The archives earlier installs of the game left, that row `id` (just
/// installed as `game_id`) replaces: another installed row of the game's own
/// (not an add-on) for the same file (`file_name`, the name before `claim`
/// numbered it), with an archive of Kryoto's that is not this row's and that
/// no other row still holds. An older build's archive under another name is
/// the player's to keep, as before. Pure, for the tests.
fn superseded_archives(list: &[Download], running: &[String], id: &str, game_id: &str) -> Vec<String> {
    let Some(this) = list.iter().find(|d| d.id == id && d.addon.is_none() && d.addon_release.is_none() && !d.file_name.is_empty()) else { return Vec::new() };
    let old = |d: &Download| {
        d.id != id
            && d.status == Status::Installed
            && d.game_id.as_deref() == Some(game_id)
            && d.addon.is_none()
            && d.addon_release.is_none()
            && !d.repair
            && d.file_name.eq_ignore_ascii_case(&this.file_name)
    };
    // Rows outside the replaced ones that could still hold a file.
    let others: Vec<Download> = list.iter().filter(|d| !old(d)).cloned().collect();
    let mut paths: Vec<String> = Vec::new();
    for path in list.iter().filter(|d| old(d)).filter_map(own_archive) {
        if !crate::settings::same_path(&path, &this.archive_path) && !archive_shared(&others, running, id, &path) && !paths.iter().any(|p| crate::settings::same_path(p, &path)) {
            paths.push(path);
        }
    }
    paths
}

/// The rows with a task behind them. Read before the list is locked, never
/// while it is.
fn running_ids<R: Runtime>(app: &AppHandle<R>) -> Vec<String> {
    app.state::<Downloads>().controls.lock().map(|c| c.keys().cloned().collect()).unwrap_or_default()
}

fn held_elsewhere<R: Runtime>(app: &AppHandle<R>, id: &str, path: &str) -> bool {
    let running = running_ids(app);
    app.state::<Downloads>().list.lock().is_ok_and(|list| archive_shared(&list, &running, id, path))
}

/// `name` with ` (n)` before its extension; a split archive's volume number
/// stays last (`Game (2).7z.001`).
fn numbered_name(name: &str, n: usize) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((rest, volume)) if !volume.is_empty() && volume.bytes().all(|b| b.is_ascii_digit()) => match rest.rsplit_once('.') {
            Some((stem, kind)) if !stem.is_empty() => (stem, format!(".{kind}.{volume}")),
            _ => (rest, format!(".{volume}")),
        },
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    format!("{stem} ({n}){ext}")
}

/// Where this row's archive goes: `name` in `dir`, else `name (2)`, `name (3)`
/// ... when another row holds it. A row keeps the numbered path it already
/// has, so starting over does not leave its old file behind.
fn claim_archive_path(list: &[Download], running: &[String], id: &str, dir: &Path, name: &str) -> PathBuf {
    let own = list.iter().find(|d| d.id == id).map(|d| d.archive_path.as_str()).unwrap_or_default();
    let mut free = None;
    for n in 1..=list.len() + 1 {
        let path = dir.join(if n == 1 { name.to_string() } else { numbered_name(name, n) });
        let text = path.to_string_lossy();
        if archive_shared(list, running, id, &text) {
            continue;
        }
        if crate::settings::same_path(own, &text) {
            return path;
        }
        free.get_or_insert(path);
    }
    free.unwrap_or_else(|| dir.join(name))
}

/// `claim_archive_path`, written to the row under the same lock, so two
/// downloads starting together never pick the same file.
fn claim<R: Runtime>(app: &AppHandle<R>, id: &str, dir: &Path, name: &str) -> PathBuf {
    let running = running_ids(app);
    let state = app.state::<Downloads>();
    let Ok(mut list) = state.list.lock() else { return dir.join(name) };
    let path = claim_archive_path(&list, &running, id, dir, name);
    if let Some(d) = list.iter_mut().find(|d| d.id == id) {
        d.archive_path = path.to_string_lossy().into_owned();
    }
    path
}

/// The folder a download installs into: an update goes where the game already
/// is (whichever library folder that is, under whatever its folder is called)
/// so saves stay with it, and so does one kept outside the library folders
/// (it used to land in the default folder as a second copy, with the old one
/// and its saves left behind); a new game into the library folder.
pub(crate) fn install_dest(games: &[LibraryGame], settings: &crate::settings::Settings, item: &Download, title: &str) -> PathBuf {
    let folders = crate::settings::all_folders(settings);
    item.slug
        .as_ref()
        .and_then(|slug| games.iter().find(|g| g.slug.as_deref() == Some(slug.as_str())))
        .filter(|g| g.launcher.is_none())
        .and_then(|g| crate::storage::game_folder(&folders, g).or_else(|| crate::storage::outside_root(games, &folders, g).ok()))
        // Those are canonical, \\?\D:\..., which a .bat cannot start from and
        // Properties would show.
        .map(|dir| dunce::simplified(&dir).to_path_buf())
        .unwrap_or_else(|| Path::new(&settings.library_dir).join(plain_name(title, item.slug.as_deref())))
}

#[cfg(test)]
pub(crate) fn install_dest_for_tests(games: &[LibraryGame], settings: &crate::settings::Settings, item: &Download, title: &str) -> PathBuf {
    install_dest(games, settings, item, title)
}

/// The folder whose drive the game lands on (`install_dest`'s parent), for
/// the room checks before a download. They measured the default library
/// folder, so the update of a game on a second drive (a laptop's D:) was
/// refused for room on C: it was never going to use (KB-0319).
fn install_parent<R: Runtime>(app: &AppHandle<R>, item: &Download, settings: &crate::settings::Settings) -> PathBuf {
    let games = library::load(app).unwrap_or_else(|_| std::sync::Arc::new(Vec::new()));
    install_dest(games.as_slice(), settings, item, &item.meta.title).parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(&settings.library_dir))
}

/// How big the game is once installed, when kryo.to lists it for the build
/// this row downloads (another build picked on the page may differ).
fn install_size(d: &Download) -> Option<u64> {
    d.release.is_none().then_some(d.meta.install_bytes).flatten()
}

/// Whether this download's archive can be unpacked in place (HatchZip), so the
/// drive needs room for the game, not for the game and its archive side by side.
/// Never the player's own file: unpacking in place eats the archive.
fn unpacks_in_place(d: &Download) -> bool {
    crate::hatchzip::supported() && !d.from_file && !d.unpack_whole && !d.slug.as_deref().is_some_and(unpacks_whole)
}

/// Games HatchZip could not unpack on this PC after it had eaten part of the
/// archive (out of memory, an entry it refuses). Kept beside the queue, so a
/// new download of the same game, not only a Retry of the same row, unpacks
/// the usual way: on 2026-11-20 one PC downloaded Red Dead Redemption 2
/// (117 GB) twice in two hours, and HatchZip ran out of memory both times.
static WHOLE: Mutex<Option<std::collections::BTreeSet<String>>> = Mutex::new(None);

fn whole_file() -> Option<PathBuf> {
    WHOLE_FILE.get().cloned()
}

static WHOLE_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The remembered games, read once from `unpack-whole.json`.
fn with_whole<T>(f: impl FnOnce(&mut std::collections::BTreeSet<String>) -> T) -> T {
    let mut held = WHOLE.lock().unwrap_or_else(|e| e.into_inner());
    let set = held.get_or_insert_with(|| {
        whole_file().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    });
    f(set)
}

/// Whether the game `slug` is unpacked the usual way on this PC.
fn unpacks_whole(slug: &str) -> bool {
    with_whole(|set| set.contains(slug))
}

/// Remember that the game `slug` is unpacked the usual way from now on.
fn remember_whole(slug: &str) {
    let json = with_whole(|set| set.insert(slug.to_string()).then(|| serde_json::to_vec(&*set).unwrap_or_default()));
    if let (Some(json), Some(file)) = (json, whole_file()) {
        let _ = std::fs::write(file, json);
    }
}

/// The folder a file is in.
fn path_dir(file: &Path) -> PathBuf {
    file.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// What every range must agree with to be part of this download.
struct Expected {
    etag: Option<String>,
    total: Option<u64>,
}

/// Save how far each range has got, counting only bytes that are on the disk.
///
/// The counts are read first, the file is synced, and only then are they
/// saved. Saving the live counts, as this used to, could record bytes that
/// were still in the system's write cache: a crash or power cut lost them,
/// the resume skipped them, and the archive came out with stretches of zeros
/// that only 7-Zip's checksum noticed.
///
/// Err when the disk would not confirm it: nothing is recorded then, so a
/// resume fetches again what it could not vouch for. The last one before
/// unpacking failing fails the download (KB-0308); it used to be ignored.
async fn checkpoint<R: Runtime>(app: &AppHandle<R>, id: &str, path: &Path, progress: &[AtomicU64]) -> Result<(), String> {
    let counts: Vec<u64> = progress.iter().map(|p| p.load(Ordering::SeqCst)).collect();
    let file = path.to_path_buf();
    tokio::task::spawn_blocking(move || sync_to_disk(&file))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    edit(app, id, |d| {
        for (s, n) in d.segments.iter_mut().zip(&counts) {
            s.done = (*n).min(s.len());
        }
    });
    persist(app);
    Ok(())
}

/// Have the system put what it holds of the archive on the disk itself.
fn sync_to_disk(path: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new().write(true).open(path)?.sync_data()
}

/// One range, on one connection, written at its own offset. Progress is only
/// counted for bytes that have been written.
#[allow(clippy::too_many_arguments)]
async fn fetch_range(
    client: &reqwest::Client,
    url: &str,
    path: &Path,
    index: usize,
    seg: Segment,
    progress: &[AtomicU64],
    arrived: &[AtomicU64],
    stop: &AtomicU8,
    limiter: &Limiter,
    expect: &Expected,
) -> Result<(), Transfer> {
    let done = progress[index].load(Ordering::SeqCst);
    // A retry starts from what is on the disk; what was only buffered comes again.
    arrived[index].store(done, Ordering::SeqCst);
    if done >= seg.len() {
        return Ok(());
    }
    let from = seg.start + done;
    let res = send(client.get(url).header(reqwest::header::RANGE, format!("bytes={from}-{}", seg.end))).await?;
    // Before `check_status`, which took every 416 as the end of the download
    // (KB-0308): the file on the server is another size now, so start over.
    if res.status().as_u16() == 416 {
        return match range_not_satisfiable(from, expect.total, content_range_of(&res).and_then(|r| r.total)) {
            Unsatisfiable::Done => {
                progress[index].store(seg.len(), Ordering::SeqCst);
                arrived[index].store(seg.len(), Ordering::SeqCst);
                Ok(())
            }
            Unsatisfiable::Restart(why) => Err(Transfer::Restart(why)),
            Unsatisfiable::Retry(why) => Err(Transfer::Retry(why)),
        };
    }
    let source = source_of(url);
    let res = check_answer(res, &source).await?;
    // Never written into the archive: a page or a message where the bytes
    // should be. By its type only: a range's first bytes can be anything.
    let res = refuse_by_type(res, &source).await?;
    if res.status().as_u16() != 206 {
        return Err(Transfer::NoRanges);
    }
    // Exactly the bytes asked for, of the same file. Writing whatever came
    // back at the offset that was asked for is how a range of one file, or
    // the wrong stretch of the right one, ended up inside an archive.
    let range = content_range_of(&res);
    if range.and_then(|r| r.start) != Some(from) || range.and_then(|r| r.end).is_some_and(|e| e > seg.end) {
        return Err(Transfer::Restart(format!("asked for {from}-{}, the server sent {range:?}", seg.end)));
    }
    if !same_file(expect.etag.as_deref(), expect.total, etag_of(&res).as_deref(), range.and_then(|r| r.total)) {
        return Err(Transfer::Restart("the file on the server changed".into()));
    }
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .await
        .map_err(|e| Transfer::Fatal(format!("Cannot write {}: {e}", path.display())))?;
    file.seek(std::io::SeekFrom::Start(from)).await.map_err(|e| Transfer::Fatal(e.to_string()))?;
    let mut file = tokio::io::BufWriter::with_capacity(WRITE_BUFFER, file);
    let mut written = done;
    let mut stream = res.bytes_stream();
    let mut failure = None;
    let mut last_data = Instant::now();
    loop {
        let next = tokio::time::timeout(STOP_POLL, stream.next()).await;
        if stop.load(Ordering::SeqCst) != RUN {
            break;
        }
        let chunk = match next {
            Err(_) if last_data.elapsed() >= STALL_TIMEOUT => {
                failure = Some(format!("no data for {} s", STALL_TIMEOUT.as_secs()));
                break;
            }
            Err(_) => continue,
            Ok(None) => break,
            Ok(Some(Ok(chunk))) => chunk,
            Ok(Some(Err(e))) => {
                failure = Some(e.to_string());
                break;
            }
        };
        let take = (chunk.len() as u64).min(seg.len() - written) as usize;
        if let Err(e) = file.write_all(&chunk[..take]).await {
            return Err(Transfer::Fatal(format!("Writing the download failed: {e}")));
        }
        written += take as u64;
        arrived[index].store(written, Ordering::SeqCst);
        limiter.take(take as u64).await;
        last_data = Instant::now();
        if written >= seg.len() {
            break;
        }
        // Counted once the bytes are flushed often enough to matter: every
        // 8 MB, and at the end.
        if written - progress[index].load(Ordering::SeqCst) >= 8 * 1024 * 1024 {
            file.flush().await.map_err(|e| Transfer::Fatal(e.to_string()))?;
            progress[index].store(written, Ordering::SeqCst);
        }
    }
    if written >= seg.len() && failure.is_none() {
        // The answer read to its end, so its connection goes back to the pool
        // and the next range is sent on it rather than on a new one (KB-0289).
        let _ = tokio::time::timeout(std::time::Duration::from_millis(500), stream.next()).await;
    }
    file.flush().await.map_err(|e| Transfer::Fatal(e.to_string()))?;
    progress[index].store(written, Ordering::SeqCst);
    if let Some(e) = failure {
        return Err(Transfer::Retry(e));
    }
    if written < seg.len() && stop.load(Ordering::SeqCst) == RUN {
        return Err(Transfer::Retry("the connection closed early".into()));
    }
    Ok(())
}

/// An archive over as many connections as `transfer_parallel` uses, each range
/// by `fetch_range`, without a row in the queue: for the measurement in
/// kdn_bench.rs. Nothing goes wrong on the stand-in's line, so no retries.
#[cfg(test)]
pub(crate) async fn bench_fetch(client: &reqwest::Client, url: &str, path: &Path, connections: u32) {
    let probe = client.get(url).header(reqwest::header::RANGE, "bytes=0-31").send().await.unwrap();
    let expect = Arc::new(Expected { etag: etag_of(&probe), total: content_range_of(&probe).and_then(|r| r.total) });
    let total = expect.total.unwrap();
    drop(probe);
    std::fs::File::create(path).unwrap().set_len(total).unwrap();
    let segments = Arc::new(split_own(total, connections));
    let counts = || Arc::new(segments.iter().map(|_| AtomicU64::new(0)).collect::<Vec<_>>());
    let (progress, arrived, next) = (counts(), counts(), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let mut tasks = Vec::new();
    for _ in 0..connections.max(1) {
        let (client, url, path, segments, progress, arrived, next, expect) =
            (client.clone(), url.to_string(), path.to_path_buf(), segments.clone(), progress.clone(), arrived.clone(), next.clone(), expect.clone());
        tasks.push(tokio::spawn(async move {
            let (stop, limiter) = (AtomicU8::new(RUN), Limiter::new(0));
            while let Some(i) = Some(next.fetch_add(1, Ordering::SeqCst)).filter(|i| *i < segments.len()) {
                assert!(fetch_range(&client, &url, &path, i, segments[i].clone(), &progress, &arrived, &stop, &limiter, &expect).await.is_ok(), "range {i} failed");
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    // As the app's last checkpoint does before it checks the archive.
    std::fs::OpenOptions::new().write(true).open(path).unwrap().sync_all().unwrap();
}

/// Before a release goes over an installed game: an old repair backup must
/// never restore files over a newer release. Holds the fixer's own lock,
/// which the caller keeps through installation and library saving. The
/// achievements switch is Kryoto's own, not a choice made in Repair: it comes
/// out here, the release goes in, and it goes back on after (`true`).
pub(crate) fn set_repair_aside<R: Runtime>(app: &AppHandle<R>, dest: &Path, existing: Option<&LibraryGame>) -> Result<(Option<kryoto_repair::journal::Lock>, bool), String> {
    let mut achievements_back = false;
    let repair_lock = if dest.join(".kryoto-repair").exists() {
        let guard = kryoto_repair::journal::lock(dest)?;
        if let Some(mut record) = kryoto_repair::journal::load(dest)?.filter(|r| r.state != "undone") {
            let switch = existing.and_then(|g| g.repair.as_ref()).is_some_and(|r| r.achievements);
            if !switch || record.state != "applied" {
                return Err("Undo the game's repair under Properties > Repair before installing another release.".into());
            }
            record.restore(dest)?;
            achievements_back = true;
            // As Undo leaves it, so a failed install still reads true.
            if let Some(before) = existing {
                let _ = library::update(app, |games| {
                    if let Some(g) = games.iter_mut().find(|g| g.id == before.id) {
                        if let Some(previous) = g.repair.take() {
                            g.online = previous.previous_online;
                            g.source = previous.previous_source;
                            g.apply_overrides = previous.previous_overrides;
                        }
                    }
                    Ok(())
                });
            }
        }
        Some(guard)
    } else {
        None
    };
    Ok((repair_lock, achievements_back))
}

/// What the installed release's record lists (community_offer.rs), as paths in
/// `dest` as they were then, without what an add-on or Kryoto itself put there.
fn old_files(game: &LibraryGame, dest: &Path) -> std::collections::BTreeMap<String, kryoto_repair::community::Stamp> {
    let root = Path::new(&game.install_dir);
    let Some(record) = crate::community_offer::read_json::<crate::community_offer::ReleaseRecord>(&root.join(crate::community_offer::RELEASE_RECORD)).filter(|r| r.unpacked) else {
        return Default::default();
    };
    let (ours, _) = crate::release_files::kryoto_changes(game, root);
    record.files.iter().filter(|(rel, _)| !ours.contains(&crate::release_files::key(rel))).filter_map(|(rel, s)| Some((from_root(root, dest, rel)?, *s))).collect()
}

/// What an archive put-in that was cut off goes on from (`put_in::Note`).
fn half_in<R: Runtime>(app: &AppHandle<R>, id: &str, settings: &crate::settings::Settings) -> Option<crate::put_in::Note> {
    let item = snapshot(app, id)?;
    let staging = PathBuf::from(item.staging.as_ref()?);
    let games = library::load(app).ok()?;
    let game = item.slug.as_ref().and_then(|slug| games.iter().find(|g| g.slug.as_deref() == Some(slug.as_str())));
    let title = if is_placeholder(&item.meta.title, item.slug.as_deref()) { title_from_file(&item.file_name) } else { item.meta.title.clone() };
    crate::put_in::Note::of(&item, &staging, &install_dest(&games, settings, &item, &title), game)
}

/// Unpack into the library folder, find the exe, and list the game.
async fn install<R: Runtime>(app: &AppHandle<R>, id: &str, settings: &crate::settings::Settings, flag: &Arc<AtomicU8>) -> Result<(), String> {
    if flag.load(Ordering::SeqCst) != RUN {
        return Err(STOPPED.into());
    }
    edit(app, id, |d| d.unpack_started_at = Some(now()));
    set_status(app, id, Status::Extracting, None);
    let item = edit(app, id, |_| {}).ok_or("The download is gone.")?;
    let half = half_in(app, id, settings);
    let archive = PathBuf::from(&item.archive_path);
    let title = if is_placeholder(&item.meta.title, item.slug.as_deref()) {
        title_from_file(&item.file_name)
    } else {
        item.meta.title.clone()
    };
    let games = library::load(app)?;
    let existing = item.slug.as_ref().and_then(|slug| games.iter().find(|g| g.slug.as_deref() == Some(slug.as_str())).cloned());
    // Over an installed game: nothing else changes its folder meanwhile, a
    // Move, Uninstall or add-on included, until it is saved (dropped below).
    let busy = existing.as_ref().map(|g| crate::busy::enter(&g.id, "being updated")).transpose()?;
    // A running game's files are in use: the merge would stop halfway through,
    // over a game with no way back. The archive stays, so Retry is quick.
    if let Some(game) = existing.as_ref().filter(|g| library::is_running(app, &g.id)) {
        return Err(close_first(&game.title));
    }
    // An update of an installed game, with the backup folder the player chose:
    // what it replaces is copied there first, so it can be undone
    // (game_update.rs). No folder chosen, no copies, as before.
    let from_version = existing.as_ref().and_then(|g| g.version.clone());
    let from_manifest = existing.as_ref().and_then(|g| g.kdn_manifest.clone());
    let mark = crate::put_in::Mark::on(app, existing.as_ref(), item.sha256.clone().or_else(|| item.meta.version.clone()).unwrap_or_default());
    let update_backup = existing
        .as_ref()
        // Half put in already: a copy of that mix is nothing to go back to.
        .filter(|_| !settings.update_backup_dir.trim().is_empty() && !mark.stood())
        .map(|_| (PathBuf::from(settings.update_backup_dir.trim()), crate::game_update::data_dir(app)));
    let dest = install_dest(&games, settings, &item, &title);
    if let Some(game) = &existing {
        crate::addons::finish_cut_off(app, game)?;
    }
    let (repair_lock, achievements_back) = set_repair_aside(app, &dest, existing.as_ref())?;
    let parent = dest.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(&settings.library_dir));
    let staging = parent.join(format!(".{}.installing", plain_name(&title, item.slug.as_deref())));
    // An unpack in place to carry on from, with what it unpacked gone: the
    // archive is partly eaten and HatchZip would say done with nothing there.
    if crate::hatchzip::resumes(&archive) && !staging.is_dir() {
        crate::logging::warn("download", &format!("{id}: an unpack in place lost its folder; fetching the game again"));
        discard(app, id);
        return Err("The files already unpacked are gone, so this has to be downloaded again. Press Retry.".into());
    }
    edit(app, id, |d| d.staging = Some(staging.to_string_lossy().into_owned()));
    persist(app);
    // A download that is the program itself goes in as it is, and is what Play starts.
    let program = is_program(&archive).then(|| item.file_name.clone());
    // Read the .7z header once for unpacked size, dictionary memory cap, and
    // file list (so antivirus loss detection still works after HatchZip eats the archive).
    let seven_z_info = if program.is_none() { crate::hatchzip::inspect_7z(&archive) } else { None };
    // Carrying on from a half-eaten archive its header is gone: the size the
    // first run read is still on the row, and the bar keeps its end.
    let unpacked = seven_z_info.as_ref().map(|i| i.unpacked).or(item.extract_total.filter(|_| crate::hatchzip::resumes(&archive)));
    let largest_dict = seven_z_info.as_ref().and_then(|i| i.largest_dictionary);
    let archive_entries = seven_z_info.map(|i| i.entries).or_else(|| half.as_ref().and_then(|n| n.listed.clone()));
    let archive_len = std::fs::metadata(&archive).map(|m| m.len()).unwrap_or(0);
    // Unpacking in place (hatchzip.rs): asked for in Settings > Storage, or
    // forced when the drive has room for the game only by eating the archive.
    // The archive is ALREADY on disk here, so 7-Zip needs `unpacked` bytes free
    // (NOT `unpacked + archive_len`): double-counting `archive_len` falsely
    // forced HatchZip and destroyed archives when `delete_archives` was off.
    let same_drive = crate::storage::same_drive(&path_dir(&archive), &parent);
    let short = is_short_for_7zip(same_drive, program.is_none(), unpacked, &parent, &title);
    let unpack_whole = edit(app, id, |_| {}).is_some_and(|d| !unpacks_in_place(&d));
    let in_place = same_drive && program.is_none() && !unpack_whole && (settings.extract_in_place || short) && (settings.delete_archives || short);
    let hatchzip = if in_place || crate::hatchzip::resumes(&archive) { crate::hatchzip::ensure(app).await } else { None };
    if hatchzip.is_none() {
        if let Some(size) = unpacked {
            crate::storage::check_room(&parent, size, &title)?;
        }
    }

    // Real 7-Zip on hand before unpacking a .7z: the built-in unpacker cannot
    // read every filter (the ARM64 one is "UnsupportedCompressionMethod([10])")
    // and Windows' own tar.exe has no LZMA at all.
    #[cfg(windows)]
    if archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("7z")) {
        ensure_7zr(app).await;
    }

    let progress_app = app.clone();
    let progress_id = id.to_string();
    let (dest_clone, staging_clone) = (dest.clone(), staging.clone());
    let stop = flag.clone();
    let lone = program.clone();
    // Archive is already on disk; 7-Zip needs `unpacked` bytes free beside it.
    let room_needed = unpacked.unwrap_or(archive_len);
    let orig_archive_size = item.total;
    let (title_clone, parent_clone) = (title.clone(), parent.clone());
    let (journal_slug, to_version) = (item.slug.clone().unwrap_or_default(), item.meta.version.clone());
    let before = existing.as_ref().map(|g| crate::game_update::Before::of(g, &dest));
    // The add-ons on the game, and the folder their files are relative to: an
    // update that ships one of those files makes it the new build's (below).
    let addons = existing.as_ref().filter(|g| !g.addons.is_empty()).map(|g| (crate::addons::game_root(app, g), g.addons.clone()));
    let addons_c = addons.clone();
    let shipped = move |staging: &Path, dest: &Path| addons_c.as_ref().map(|(root, list)| crate::addons::shipped(list, root, staging, dest)).unwrap_or_default();
    // What the unpack reported damaged, the update's journal, every file the
    // unpack wrote (relative to the folder it went into), and the add-on files
    // it wrote over.
    type Unpacked = (Vec<String>, Option<crate::game_update::Journal>, Vec<String>, Vec<String>);
    if half.is_none() {
        crate::unpack_watch::start(app, id, flag, archive.clone(), staging.clone());
    }
    if let Some(slug) = item.slug.as_deref().filter(|_| mark.stood()) {
        crate::game_update::forget_unfinished(&crate::game_update::data_dir(app), slug);
    }
    let (listed, row) = (archive_entries.clone(), id.to_string());
    // The files of the build before, for the ones whose name only changes case.
    let was = existing.as_ref().map(|g| old_files(g, &dest)).unwrap_or_default();
    let (gone_app, gone_item) = (app.clone(), item.clone());
    let damaged = tauri::async_runtime::spawn_blocking(move || -> Result<Unpacked, String> {
        let (title, parent) = (title_clone, parent_clone);
        // An unpack HatchZip left half done carries on from where it got to;
        // what it had already written is part of that.
        let resuming = hatchzip.is_some() && crate::hatchzip::resumes(&archive);
        if !resuming && half.is_none() && staging_clone.exists() {
            // If antivirus holds a leftover file in `.Title.installing`, move
            // the folder aside so HatchZip never fails with `already exists`.
            if std::fs::remove_dir_all(&staging_clone).is_err() && staging_clone.exists() {
                throw_away(staging_clone.clone());
            }
        }
        if let Some(name) = lone {
            std::fs::create_dir_all(&staging_clone).map_err(|e| e.to_string())?;
            let placed = staging_clone.join(safe_name(&name));
            std::fs::copy(&archive, &placed).map_err(|e| format!("Installing {name} failed: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&placed, std::fs::Permissions::from_mode(0o755));
            }
            let over_addons = shipped(&staging_clone, &dest_clone);
            crate::put_in::merge(&mark, &staging_clone, &dest_clone).map_err(|e| format!("Installing into {} failed: {e}", dest_clone.display()))?;
            return Ok((Vec::new(), None, vec![safe_name(&name)], over_addons));
        }
        let progress = |done: u64, total: Option<u64>| {
            edit(&progress_app, &progress_id, |d| {
                d.extracted = done;
                d.extract_total = total;
            });
            emit(&progress_app, false);
        };
        let gone = || tauri::async_runtime::block_on(taken_off_site(&gone_app, &gone_item));
        let unpacked = match hatchzip.as_deref() {
            _ if half.is_some() => Ok(half.iter().flat_map(|n| n.damaged.clone()).collect()),
            Some(tool) => match extract_in_place(tool, &archive, &staging_clone, &parent, &title, room_needed, unpacked, largest_dict, orig_archive_size, resuming, &gone, &progress, &stop) {
                // No gain (a solid 7z): 7-Zip, with the room check it skipped.
                Ok(None) => crate::storage::check_room_beside(&parent, unpacked.unwrap_or(archive_len), archive_len, &title)
                    .and_then(|()| extract_until(&archive, &staging_clone, &progress, &stop)),
                Ok(Some(())) => Ok(Vec::new()),
                Err(e) => Err(e),
            },
            None => extract_until(&archive, &staging_clone, &progress, &stop),
        };
        // An unpack in place has eaten that much of its archive: what it wrote
        // is the only copy, and Resume carries on from it.
        let carries_on = hatchzip.is_some() && crate::hatchzip::resumes(&archive) && stop.load(Ordering::SeqCst) != CANCEL;
        if unpacked.is_err() && !carries_on {
            // Half a game is no use to anyone; it goes, without holding up the
            // Pause or Cancel that asked for it. A failed unpack starts over too.
            throw_away(staging_clone.clone());
        }
        if unpacked.as_ref().is_err_and(|e| unpack_whole_after(e)) {
            edit(&progress_app, &progress_id, |d| d.unpack_whole = true);
            if !journal_slug.is_empty() {
                remember_whole(&journal_slug);
            }
        }
        if unpacked.as_ref().is_err_and(|e| e == STOPPED) {
            return Err(STOPPED.into());
        }
        let damaged = unpacked?;
        if half.is_none() {
            drop_links_out(&staging_clone)?;
        }
        // Cancelled as the last file came out: nothing has reached the game's
        // folder yet, so it stops here too.
        if stop.load(Ordering::SeqCst) == CANCEL {
            throw_away(staging_clone.clone());
            return Err(STOPPED.into());
        }
        // Unpacked beside the game rather than into it, then merged in: an
        // archive that wraps everything in one folder does not end up nested
        // a level down, and an update overwrites the files it ships while
        // leaving saves and settings the game wrote next to itself.
        let top = match &half {
            Some(n) => n.top_in(&staging_clone),
            None => single_child_dir(&staging_clone).unwrap_or_else(|| staging_clone.clone()),
        };
        let (staged, over_addons) = match &half {
            Some(n) => (n.files.iter().map(|(rel, _)| rel.clone()).collect(), n.over_addons.clone()),
            None => (staged_files(&top), shipped(&top, &dest_clone)),
        };
        let recased = kryoto_depot::diff::recased(&dest_clone, was.keys().map(String::as_str), staged.iter().map(String::as_str));
        let journal = match &update_backup {
            Some((root, data)) => {
                let p = crate::game_update::Prepare {
                    slug: &journal_slug,
                    title: &title,
                    staging: &top,
                    dest: &dest_clone,
                    backup_root: root,
                    from_version: from_version.clone(),
                    to_version: to_version.clone(),
                };
                let mut j = crate::game_update::prepare_with(p, &recased, from_manifest.clone())?;
                j.before = before;
                j.previous = crate::game_update::remember(data, &j);
                let _ = j.save();
                Some(j)
            }
            None => None,
        };
        // Unpacked in place, the archive is used up: these files are the only copy.
        if half.is_none() && !archive.is_file() {
            let size = |rel: &String| std::fs::metadata(top.join(rel)).map_or(0, |m| m.len());
            crate::put_in::Note {
                row,
                dest: dest_clone.clone(),
                top: top.strip_prefix(&staging_clone).map(|t| t.to_string_lossy().into_owned()).unwrap_or_default(),
                files: staged.iter().map(|rel| (rel.clone(), size(rel))).collect(),
                over_addons: over_addons.clone(),
                damaged: damaged.clone(),
                listed,
            }
            .write(&staging_clone)?;
        }
        if let Err(e) = crate::put_in::merge(&mark, &top, &dest_clone) {
            return Err(match journal {
                Some(mut j) => match crate::game_update::restore(&mut j) {
                    Ok(()) => {
                        mark.back();
                        if let Some((_, data)) = &update_backup {
                            crate::game_update::step_back(data, &j);
                        }
                        format!("The update could not be applied ({e}), so the previous build was put back.")
                    }
                    Err(r) => format!("The update could not be applied ({e}), and putting the previous build back failed: {r}"),
                },
                None => format!("Installing into {} failed: {e}", dest_clone.display()),
            });
        }
        let mine = |rel: &str| journal.is_none() && was.get(rel).is_some_and(|then| kryoto_repair::community::stamp(&dest_clone.join(rel)).is_some_and(|now| now != *then));
        crate::put_in::drop_files(&dest_clone, &recased, &mine, &crate::safe_delete::trash);
        Ok((damaged, journal, staged, over_addons))
    })
    .await
    .map_err(|e| e.to_string())??;
    let (damaged, journal, staged, over_addons) = damaged;
    let warning = damage_warning(&damaged, Checksum::of(&item));
    if let Some(w) = &warning {
        crate::logging::error("install", &format!("{title}: {w}"));
    }

    let (root, executable) = match program.as_deref() {
        Some(name) => (dest.clone(), safe_name(name)),
        None => locate(&dest, &item.meta.executable),
    };
    // Programs that were in the archive and are not in the folder: taken
    // while it unpacked (antivirus.rs), said now and kept in the release record
    // so the game's page can bring them back. Uses entries pre-read before
    // extraction so HatchZip (which eats the archive) still detects losses.
    let lost: Vec<(String, u64)> = match archive_entries {
        Some(entries) => crate::antivirus::unpack_losses_from_entries(&entries, &dest),
        None if Path::new(&item.archive_path).is_file() => crate::antivirus::unpack_losses(Path::new(&item.archive_path), &dest),
        None => Vec::new(),
    }
    .into_iter()
    .filter_map(|(rel, size)| Some((from_root(&dest, &root, &rel)?, size)))
    .collect();
    // What the unpack wrote, from the game's root: all the release record
    // lists, never what the folder already held (saves, mods, the player's own files).
    let staged: Vec<String> = staged.iter().filter_map(|rel| from_root(&dest, &root, rel)).collect();
    // Installed before (an update, a repair, a reinstall over it): no new shortcut.
    let first_install = library::load(app).map(|games| !games.iter().any(|g| g.slug.is_some() && g.slug == item.slug && !g.install_dir.is_empty())).unwrap_or(false);
    let game = library::upsert_installed(app, installed_entry(&item, &title, &root, executable))?;
    // Only now: until the library says so, a crash is carried on from there.
    let _ = tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(staging)).await;
    if first_install && journal.is_none() {
        crate::shortcuts::after_install(app, &game);
    }
    // Files the update wrote over an add-on's are the new build's: Undo must
    // neither delete them nor put the old build's originals back over them.
    // Said on every update, even of none of them, so Go back to the previous
    // build only gives back what this update took (`addons::take_back`).
    if addons.is_some() {
        let _ = library::update(app, |games| {
            if let Some(g) = games.iter_mut().find(|g| g.id == game.id) {
                crate::addons::let_go(&mut g.addons, &over_addons, journal.as_ref().map(|j| j.dir.as_str()));
            }
            Ok(())
        });
    }
    // kryo.to lists no icon: Steam's, for the Library's list.
    library::fill_icons(app);
    // Only now, with the library saying so, is the update done; until here a
    // crash leaves the journal at "applying" and the next start rolls it back.
    if let Some(mut j) = journal {
        j.state = crate::game_update::State::Applied;
        let _ = j.save();
        crate::game_update::drop_previous(&j);
    }
    if let Some(path) = unshared_archive(app, &item).filter(|_| settings.delete_archives) {
        let _ = std::fs::remove_file(path);
    }
    // The archive an earlier install of this game kept (archive deletion
    // off) is replaced by this one: a second download of the same file gets
    // a name of its own (`claim`), and the old one was left on the disk with
    // nothing to use it. Only once this install is in place.
    let running = running_ids(app);
    let replaced = app.state::<Downloads>().list.lock().map(|list| superseded_archives(&list, &running, id, &game.id)).unwrap_or_default();
    for path in replaced {
        crate::logging::info("install", &format!("{title}: removing the archive this install replaced, {path}"));
        let _ = std::fs::remove_file(&path);
        crate::hatchzip::forget(Path::new(&path));
    }
    // Its art on disk now, so the Library shows it with no connection.
    crate::art::prefetch(app, [&game.cover, &game.hero, &game.logo, &game.header].into_iter().flatten().cloned().collect());
    edit(app, id, |d| {
        d.install_dir = Some(game.install_dir.clone());
        d.game_id = Some(game.id.clone());
        d.warning = warning.clone();
        d.staging = None;
    });
    set_status(app, id, Status::Installed, None);
    // What Kryoto's release put here, so a later community update can tell
    // what its updater changed from what anything else did (community_offer.rs).
    crate::community_offer::record_release(&game, &staged, &lost);
    crate::antivirus::after_install(app, &game.id, &title, &root, &lost, item.added_at);
    if let Some(slug) = &game.slug {
        crate::antivirus::restored(slug);
    }
    let _ = app.emit("library-changed", ());
    // Installed and saved: the folder is free for Repair again.
    drop(repair_lock);
    drop(busy);
    if achievements_back {
        let (app, id) = (app.clone(), game.id.clone());
        tauri::async_runtime::spawn(crate::achievements::turn_back_on(app, id));
    }
    if settings.notify_downloads {
        let title = library::title_with_branch(&title, item.meta.steam_branch.as_deref());
        let _ = app.emit(
            "notify",
            match &warning {
                None if item.from_file => Notice::new(
                    &format!("{title} is ready to play"),
                    if item.verified { "Installed from your file, which matches Kryoto's copy. Your file stays where it is." } else { "Installed from your file, not verified against Kryoto's copy. Your file stays where it is." },
                    Some(game.id),
                )
                .sound("ready"),
                None => Notice::new(&format!("{title} is ready to play"), "Installed and added to your library.", Some(game.id)).sound("ready"),
                Some(_) if damaged.is_empty() => Notice::new(
                    &format!("{title} is installed, with a warning"),
                    "Its download did not match kryo.to's checksum, so it may be damaged. Open Downloads for details.",
                    Some(game.id),
                )
                .sound("ready"),
                Some(_) => Notice::new(
                    &format!("{title} is installed, with a warning"),
                    "7-Zip reported a damaged file. It may still run: open Downloads for details.",
                    Some(game.id),
                )
                .sound("ready"),
            },
        );
    }
    Ok(())
}

/// The library entry an install writes (and with it the folder's own record,
/// `.kryoto-game.json`): what the download was, which build, and whether it
/// is Kryoto's copy. Pure, for the tests.
pub(crate) fn installed_entry(item: &Download, title: &str, root: &Path, executable: String) -> LibraryGame {
    LibraryGame {
        title: title.to_string(),
        slug: item.slug.clone(),
        cover: item.meta.cover.clone(),
        hero: item.meta.hero.clone(),
        logo: item.meta.logo.clone(),
        header: item.meta.header.clone(),
        install_dir: root.to_string_lossy().into_owned(),
        executable,
        default_args: item.meta.default_args.clone(),
        entries: item.meta.entries.clone(),
        source: item.meta.source.clone(),
        version: item.meta.version.clone(),
        // What the archive was, so a replaced upload reads as an update.
        // Installed anyway, it is still that upload's copy: a fixed upload
        // (another hash) then reads as an update.
        build_sha: item.sha256.clone().filter(|_| item.verified || item.installed_unmatched),
        // The player's own file that matched nothing kryo.to lists.
        unverified: item.from_file && !item.verified,
        auto_update: item.auto_update,
        // An older build keeps itself; the current one follows updates.
        pinned_version: item.release.clone(),
        short: item.meta.short.clone(),
        developer: item.meta.developer.clone(),
        nsfw: item.meta.nsfw,
        steam_branch: item.meta.steam_branch.clone(),
        vr: item.meta.vr.clone(),
        ..Default::default()
    }
}

/// Whether the drive holding `parent` is short of space for 7-Zip at unpack
/// time (after the archive is already on disk, so only `unpacked` bytes free
/// are required beside it).
fn is_short_for_7zip(same_drive: bool, is_archive: bool, unpacked: Option<u64>, parent: &Path, title: &str) -> bool {
    same_drive && is_archive && unpacked.is_some_and(|size| crate::storage::check_room(parent, size, title).is_err())
}

/// Unpack in place with HatchZip (hatchzip.rs). `Ok(None)` when its check
/// says the archive gains nothing from it (a solid single-block 7z) and 7-Zip
/// should do the work; `Ok(Some(()))` when the game is in `staging` and the
/// archive is gone. `room_needed` is what 7-Zip would have needed, for the
/// message when not even in-place fits.
#[allow(clippy::too_many_arguments)]
fn extract_in_place(
    tool: &Path,
    archive: &Path,
    staging: &Path,
    parent: &Path,
    title: &str,
    room_needed: u64,
    unpacked: Option<u64>,
    largest_dict: Option<u64>,
    orig_archive_size: Option<u64>,
    resuming: bool,
    gone: &dyn Fn() -> bool,
    progress: &dyn Fn(u64, Option<u64>),
    stop: &AtomicU8,
) -> Result<Option<()>, String> {
    use crate::hatchzip::{self, Failure};
    // Every way out of here that deletes the archive so that Retry fetches it
    // again asks this first: a game taken off kryo.to cannot be fetched again,
    // and then what is on this PC is all there is (KB-0606).
    let kept = |text: &str| -> Option<String> {
        gone().then(|| {
            crate::logging::warn("hatchzip", &format!("{title}: {}; kept, kryo.to no longer has the game", first_line(text)));
            only_copy(title, archive, staging, first_line(text).trim_end_matches('.'))
        })
    };
    let explain = |f: Failure| -> String {
        match f {
            Failure::Stopped => STOPPED.into(),
            Failure::NoSpace => crate::storage::check_room(parent, room_needed, title).err().unwrap_or_else(|| {
                format!("Not enough space on the drive for {title}, even unpacking it in place. Free some up, or add a library folder on another drive in Settings > Storage.")
            }),
            Failure::Damaged(text) => {
                if let Some(said) = kept(&text) {
                    return said;
                }
                // Gone, so that Retry does what this says: kept, it would only
                // be read and refused again.
                let _ = std::fs::remove_file(archive);
                hatchzip::forget(archive);
                format!("The archive is damaged and could not be unpacked ({}). Retry downloads it again.", first_line(&text))
            }
            Failure::Password => "The archive wants a password, which Kryoto does not have. Report the release on its kryo.to page.".into(),
            // Every run that got further was carried on already (hatchzip.rs
            // `extract`): this one freed nothing, so the drive really is full.
            Failure::Other(text) if hatchzip::stopped_for_space(&text) => {
                format!("The drive filled up while unpacking {title} ({}). Free some space on it, then press Retry: it carries on from where it stopped.", first_line(&text).trim_start_matches("not enough disk space to continue:").trim().trim_end_matches('.'))
            }
            Failure::Other(text) => format!("HatchZip could not unpack it: {}. Press Retry to carry on from where it stopped.", first_line(&text)),
        }
    };
    // Unreadable as it stands: a fresh copy, unpacked with 7-Zip, which
    // carries on past a damaged file and says which (KB-0338).
    let unreadable = |text: &str| -> String {
        if let Some(said) = kept(text) {
            return said;
        }
        hatchzip::forget(archive);
        let _ = std::fs::remove_file(archive);
        let _ = std::fs::remove_dir_all(staging);
        crate::logging::warn("hatchzip", &format!("{title}: {}; the archive goes and the next try unpacks with 7-Zip", first_line(text)));
        HATCHZIP_UNREADABLE.into()
    };
    // A block too big for the memory free: 7-Zip, before anything is eaten
    // (hatchzip.rs "Memory").
    if !resuming && !hatchzip::fits_in_memory_dict(largest_dict) {
        return Ok(None);
    }
    if !resuming {
        let plan = match hatchzip::check(tool, archive, staging, hatchzip::KEEP_FREE) {
            Ok(plan) => plan,
            // HatchZip refuses an entry of this archive before changing
            // anything (e.g. Forza Horizon 6's `forzahorizon6.exe:4`, KB-0338,
            // or case collisions / hard links / unsupported 7z methods).
            // The archive is whole, so 7-Zip takes over now.
            Err(Failure::Other(text) | Failure::Damaged(text)) if hatchzip::refused(&text) || hatchzip::out_of_memory(&text) => {
                hatchzip::forget(archive);
                crate::logging::warn("hatchzip", &format!("{title}: {}; 7-Zip instead (archive whole: true)", first_line(&text)));
                return Ok(None);
            }
            // Truncated or unreadable .7z (`next header offset out of range`):
            // HatchZip exits 1 during `check`, not 4 — delete and re-download
            // instead of looping forever on "Press Retry" (KB-0338 / KB-0367).
            Err(Failure::Other(text)) if hatchzip::unreadable(&text) => return Err(unreadable(&text)),
            Err(f) => return Err(explain(f)),
        };
        if !plan.gains() {
            crate::logging::info("hatchzip", &format!("{title}: no gain unpacking in place (solid archive); 7-Zip instead"));
            return Ok(None);
        }
        crate::logging::info("hatchzip", &format!("{title}: unpacking in place, {} needed instead of {}", crate::storage::human_size(plan.required), crate::storage::human_size(plan.standard)));
    }
    std::fs::create_dir_all(staging).map_err(|e| format!("Cannot create {}: {e}", staging.display()))?;
    let whole = std::fs::metadata(archive).map(|m| m.len()).ok();
    match hatchzip::extract(tool, archive, staging, hatchzip::KEEP_FREE, unpacked, largest_dict, orig_archive_size, progress, stop, false) {
        Ok(()) => Ok(Some(())),
        // An unpack paused under an older HatchZip release whose progress file
        // is no longer accepted after an upgrade: clean up so Retry fetches a
        // fresh copy instead of looping on the same rejected resume record.
        Err(Failure::Other(text)) if resuming && hatchzip::stale_resume(&text) => {
            if let Some(said) = kept(&text) {
                return Err(said);
            }
            hatchzip::forget(archive);
            let _ = std::fs::remove_file(archive);
            let _ = std::fs::remove_dir_all(staging);
            crate::logging::warn("hatchzip", &format!("{title}: stale resume rejected ({}); clearing for fresh Retry", first_line(&text)));
            Err("This paused unpack was started by an older version of HatchZip and could not be resumed. Press Retry to download it again.".into())
        }
        // HatchZip could not get the memory a block's dictionary needs
        // (KB-0264, Baldur's Gate 3, or Linux SIGKILL OOM KB-0295). 7-Zip
        // unpacks one block at a time and can: it takes over while the archive
        // is still whole. Or it will not unpack an entry of this archive here
        // at all (KB-0338).
        Err(Failure::Other(text)) if hatchzip::out_of_memory(&text) || hatchzip::refused(&text) => {
            let untouched = !resuming && whole.is_some() && std::fs::metadata(archive).map(|m| m.len()).ok() == whole;
            // Out of memory with part of the archive eaten: what is left can
            // only be unpacked by HatchZip, and the other way is the whole
            // download again (117 GB for Red Dead Redemption 2, 2026-11-20).
            // The same command carries on from its saved place, now one
            // block at a time as 7-Zip would (hatchzip.rs "Memory"): one
            // dictionary in memory instead of one per core.
            if !untouched && hatchzip::out_of_memory(&text) && hatchzip::resumes(archive) && stop.load(Ordering::SeqCst) == RUN {
                crate::logging::warn("hatchzip", &format!("{title}: {}; carrying on one block at a time", first_line(&text)));
                match hatchzip::extract(tool, archive, staging, hatchzip::KEEP_FREE, unpacked, largest_dict, orig_archive_size, progress, stop, true) {
                    Ok(()) => return Ok(Some(())),
                    // Out of memory even so: only a fresh copy is left, below.
                    Err(Failure::Other(again)) if hatchzip::out_of_memory(&again) || hatchzip::refused(&again) => {}
                    Err(Failure::Other(again)) if hatchzip::unreadable(&again) => return Err(unreadable(&again)),
                    // Paused, quit, or the drive full: the archive, its place
                    // and what is unpacked all stay, so Resume or Retry
                    // carries on. Thrown away, the whole game was downloaded
                    // again (117 GB for Red Dead Redemption 2).
                    Err(f) => return Err(explain(f)),
                }
            }
            if let Some(said) = (!untouched).then(|| kept(&text)).flatten() {
                return Err(said);
            }
            hatchzip::forget(archive);
            crate::logging::warn("hatchzip", &format!("{title}: {}; 7-Zip instead (archive whole: {untouched})", first_line(&text)));
            if untouched {
                let _ = std::fs::remove_dir_all(staging);
                return Ok(None);
            }
            // Partly eaten already: only a fresh copy can be unpacked now.
            let _ = std::fs::remove_file(archive);
            Err(if hatchzip::refused(&text) { HATCHZIP_REFUSED } else { HATCHZIP_MEMORY }.into())
        }
        Err(Failure::Other(text)) if hatchzip::unreadable(&text) => {
            // If HatchZip failed with a CRC error before eating a single byte
            // of the archive, hand straight to 7-Zip (which extracts with CRC
            // warnings) instead of deleting an intact download!
            let untouched = !resuming && whole.is_some() && std::fs::metadata(archive).map(|m| m.len()).ok() == whole;
            let crc_only = text.to_ascii_lowercase().contains("checksumverificationfailed");
            if untouched && crc_only {
                hatchzip::forget(archive);
                let _ = std::fs::remove_dir_all(staging);
                crate::logging::warn("hatchzip", &format!("{title}: {}; archive still whole, falling back to 7-Zip", first_line(&text)));
                return Ok(None);
            }
            // Partly unpacked: the block is read from the drive once more,
            // one at a time, before the whole game is downloaded again. Bytes
            // that went wrong on the way to memory are right the second time.
            if crc_only && hatchzip::resumes(archive) && stop.load(Ordering::SeqCst) == RUN {
                crate::logging::warn("hatchzip", &format!("{title}: {}; reading that part again", first_line(&text)));
                match hatchzip::extract(tool, archive, staging, hatchzip::KEEP_FREE, unpacked, largest_dict, orig_archive_size, progress, stop, true) {
                    Ok(()) => return Ok(Some(())),
                    Err(Failure::Other(again)) if hatchzip::unreadable(&again) => {}
                    Err(f) => return Err(explain(f)),
                }
            }
            Err(unreadable(&text))
        }
        Err(f) => Err(explain(f)),
    }
}

/// An unpack in place that ran out of memory after it had eaten part of the
/// archive. The row then never unpacks in place again (`unpack_whole`).
///
/// "Memory" alone was read as disk space: a player with 500 GB free asked why
/// it said the laptop had no room, and what 7-Zip is (KB-0329, 2026-11-20).
/// So it says RAM, says it is not the disk, and says what 7-Zip is.
const HATCHZIP_MEMORY: &str = "Unpacking while freeing space as it goes ran out of RAM on this PC (working memory, not disk space) after it had used up part of the download. Retry downloads the game again and unpacks it the usual way, with 7-Zip (the standard unpacker), which needs room for the download and the game at the same time.";
/// The same for an archive HatchZip will not unpack here (`hatchzip::refused`).
const HATCHZIP_REFUSED: &str = "Unpacking while freeing space as it goes cannot handle a file in this game. Retry downloads the game again and unpacks it the usual way, with 7-Zip (the standard unpacker), which needs room for the download and the game at the same time.";
/// An archive that cannot be read as it is (`hatchzip::unreadable`).
const HATCHZIP_UNREADABLE: &str = "The download could not be read to the end, so it was deleted. Retry downloads it again and unpacks it with 7-Zip (the standard unpacker).";

/// A download that failed to unpack and cannot be fetched again.
fn only_copy(title: &str, archive: &Path, staging: &Path, why: &str) -> String {
    // Without a place to carry on from, what came out is cleared away as always.
    let out = if crate::hatchzip::resumes(archive) { format!(" and what came out of it is in {}", dunce::simplified(staging).display()) } else { String::new() };
    format!(
        "{title} could not be unpacked to the end ({why}), and it has been taken off kryo.to, so it cannot be downloaded again. Kryoto kept the download: it is {}{out}. Cancel deletes it.",
        dunce::simplified(archive).display()
    )
}

/// kryo.to answers that it no longer has what this row downloaded. Only ever
/// true on its word: out of reach is not gone.
async fn taken_off_site<R: Runtime>(app: &AppHandle<R>, d: &Download) -> bool {
    let Some(slug) = d.slug.as_deref().filter(|_| d.addon_release.is_none()) else { return false };
    match sources_listing(app, slug, &crate::settings::load(app)).await {
        Ok(listing) => listing_is_empty(&listing, d.release.as_deref()),
        Err(e) => crate::phone::listing_says_gone(&e),
    }
}

/// A listing with no copy of the build a row downloads, ours or a mirror's.
/// Anything that is not a listing (an error's JSON) says nothing.
fn listing_is_empty(listing: &serde_json::Value, release: Option<&str>) -> bool {
    listing["releases"].is_array() && !has_own_copy(listing, release) && mirror_pages(listing, release).is_empty()
}

/// The unpack failures after which this row unpacks with 7-Zip from then on.
fn unpack_whole_after(error: &str) -> bool {
    [HATCHZIP_MEMORY, HATCHZIP_REFUSED, HATCHZIP_UNREADABLE].contains(&error)
}

fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no details");
    line.trim_start_matches("error:").trim().chars().take(300).collect()
}

/// How a download stood against kryo.to's checksum when it was installed.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Checksum {
    /// It matched.
    Matched,
    /// It did not, and the player pressed Install anyway.
    Mismatched,
    /// Nothing to check it by (kryo.to lists no hash for the file).
    Unchecked,
}

impl Checksum {
    fn of(d: &Download) -> Self {
        if d.installed_unmatched {
            Checksum::Mismatched
        } else if d.verified {
            Checksum::Matched
        } else {
            Checksum::Unchecked
        }
    }
}

/// How a player reports a damaged release from the app: the game's page,
/// then "Problem with this game?", which opens kryo.to's help with the game
/// filled in.
const REPORT_HOW: &str = "Report it with Problem with this game? on the game's page";

/// What to tell the player when the unpacker reported damaged files, or (for
/// an archive installed although it failed the checksum) that the copy is
/// probably damaged where it came from. Never "intact" after a mismatch: an
/// install anyway used to count as checked, and the next line said the
/// download matched kryo.to's checksum right after it had not (KB-0367).
fn damage_warning(damaged: &[String], checksum: Checksum) -> Option<String> {
    let Some((first, rest)) = damaged.split_first() else {
        return (checksum == Checksum::Mismatched).then(|| {
            format!("Installed at your word although the download did not match kryo.to's checksum: this copy is probably damaged at its source. If the game crashes or looks wrong, try a mirror. {REPORT_HOW}, so the release can be fixed.")
        });
    };
    let files = match rest.len() {
        0 => first.clone(),
        n => format!("{first} and {n} more"),
    };
    let origin = match checksum {
        Checksum::Matched => "The download itself is intact (it matches kryo.to's checksum), so the damage is inside the archive as it was packed.",
        Checksum::Mismatched => "The download did not match kryo.to's checksum either, so this copy is probably damaged at its source.",
        Checksum::Unchecked => "The download may have been cut or corrupted on the way.",
    };
    let next = match checksum {
        Checksum::Mismatched => format!("If the game crashes or looks wrong, try a mirror. {REPORT_HOW}, so the release can be fixed."),
        _ => format!("If the game crashes or looks wrong, try a mirror. {REPORT_HOW}."),
    };
    Some(format!("7-Zip reported a checksum error in {files}. The files were unpacked anyway and many games run fine like this. {origin} {next}"))
}

/// A download that is a program rather than an archive of one: an installer,
/// a one-file game, an AppImage. 7-Zip opens most .exe files as archives of
/// their sections, so these are never handed to it.
fn is_program(file: &Path) -> bool {
    file.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|e| e == "exe" || e == "appimage")
}

/// What a .7z says it unpacks to, from its headers. `None` for other formats.
fn unpacked_size(archive: &Path) -> Option<u64> {
    let ext = archive.extension()?.to_string_lossy().to_ascii_lowercase();
    if ext != "7z" {
        return None;
    }
    let a = sevenz_rust::Archive::open(archive).ok()?;
    Some(a.files.iter().map(|f| f.size()).sum())
}

/// The one folder inside `dir`, when that is all there is.
pub(crate) fn single_child_dir(dir: &Path) -> Option<PathBuf> {
    let items: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
    match items.as_slice() {
        // Not a link to one: what is in there is not the archive's.
        [only] if only.file_type().is_ok_and(|t| t.is_dir()) => Some(only.path()),
        _ => None,
    }
}

/// Links (symbolic links, junctions) an archive brought that lead out of the
/// folder that goes into the game. No unpacker here writes through one, but
/// Windows' own tar.exe leaves it standing; in the game's folder, the next
/// update would write to wherever it leads. One inside the game stays: Linux
/// builds have them (`libfoo.so -> libfoo.so.1`).
pub(crate) fn drop_links_out(staging: &Path) -> Result<(), String> {
    let top = single_child_dir(staging).unwrap_or_else(|| staging.to_path_buf());
    let links: Vec<PathBuf> = walkdir::WalkDir::new(&top).min_depth(1).follow_links(false).into_iter().filter_map(Result::ok).filter(|e| e.path_is_symlink()).map(|e| e.into_path()).collect();
    for link in links.iter().filter(|l| !leads_inside(&top, l)) {
        crate::logging::warn("install", &format!("{} leads out of the game's folder and was left out", link.display()));
        // A link to a folder is a folder to Windows.
        std::fs::remove_file(link).or_else(|_| std::fs::remove_dir(link)).map_err(|e| format!("{} leads out of the game's folder and could not be removed: {e}", link.display()))?;
    }
    Ok(())
}

fn leads_inside(top: &Path, link: &Path) -> bool {
    let (Ok(to), Some(at)) = (std::fs::read_link(link), link.parent().and_then(|p| p.strip_prefix(top).ok())) else { return false };
    let (mut depth, mut went_down) = (at.components().count(), false);
    for c in to.components() {
        match c {
            Component::CurDir => {}
            Component::Normal(_) => (depth, went_down) = (depth + 1, true),
            // Back up from a folder that may be a link itself is anywhere.
            Component::ParentDir if depth > 0 && !went_down => depth -= 1,
            _ => return false,
        }
    }
    // As the disk follows it, when what it names is there.
    match (dunce::canonicalize(link), dunce::canonicalize(top)) {
        (Ok(to), Ok(top)) => to.starts_with(top),
        _ => true,
    }
}

/// Every file an unpack wrote under `top`, `/`-separated: what is merged into
/// the game's folder, and all of it the release record may list.
pub(crate) fn staged_files(top: &Path) -> Vec<String> {
    walkdir::WalkDir::new(top)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| Some(e.path().strip_prefix(top).ok()?.to_string_lossy().replace('\\', "/")))
        .collect()
}

/// `rel`, a path in the folder the install went into, as a path in the
/// game's root, `/`-separated; None when it is outside the root.
pub(crate) fn from_root(dest: &Path, root: &Path, rel: &str) -> Option<String> {
    Some(dest.join(rel).strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
pub fn move_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    move_tree_noting(from, to, &Cell::new(false))
}

/// Kryoto's own records at the top of a staging folder: they say what is in it
/// until the game's library entry does, so they never go into the game.
pub(crate) const STAYS: [&str; 2] = [kryoto_depot::install::PROGRESS_FILE, crate::put_in::NOTE];

/// Move everything under `from` into `to`, replacing files that are there and
/// keeping the ones that are not. `touched` is set as soon as anything in `to`
/// may be another file than it was: until then a failure has changed nothing.
pub(crate) fn move_tree_noting(from: &Path, to: &Path, touched: &Cell<bool>) -> std::io::Result<()> {
    move_all(from, to, touched, true)
}

fn move_all(from: &Path, to: &Path, touched: &Cell<bool>, top: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if top && entry.file_name().to_str().is_some_and(|n| STAYS.contains(&n)) {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            if target.is_dir() {
                move_all(&entry.path(), &target, touched, false)?;
            } else {
                if target.exists() {
                    std::fs::remove_file(&target)?;
                    touched.set(true);
                }
                match std::fs::rename(entry.path(), &target) {
                    Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => move_all(&entry.path(), &target, touched, false)?,
                    done => done?,
                }
                touched.set(true);
            }
        } else {
            move_over(&entry.path(), &target, touched)?;
        }
    }
    Ok(())
}

/// A file over the one that is there, in one step: deleted first, a crash or a
/// refusal in between left the game without either. Into a folder that is a link
/// to another drive it is copied, since nothing can be renamed there.
fn move_over(from: &Path, to: &Path, touched: &Cell<bool>) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => {
            touched.set(true);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            touched.set(true);
            // The link itself is replaced, as a rename does, never what it leads to.
            if std::fs::symlink_metadata(to).is_ok_and(|m| m.is_symlink()) {
                std::fs::remove_file(to)?;
            }
            std::fs::copy(from, to).and_then(|_| std::fs::remove_file(from))
        }
        Err(e) if !to.exists() => Err(e),
        Err(_) => {
            std::fs::remove_file(to)?;
            touched.set(true);
            std::fs::rename(from, to)
        }
    }
}

/// Reject archive entries that would land outside the install folder.
fn safe_join(dest: &Path, name: &str) -> Option<PathBuf> {
    let rel = Path::new(name);
    if rel.components().any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_))) {
        return None;
    }
    Some(dest.join(rel))
}

/// Unpack `archive` into `dest`, reporting uncompressed bytes as it goes.
///
/// Real 7-Zip does it when there is one (`seven_zip_tools`), with progress.
/// Without it, a .7z is read in-process, and when that refuses the system's
/// libarchive (`tar`) finishes the job without progress.
///
/// Returns the files the unpacker reported as damaged (a CRC mismatch inside
/// the archive). 7-Zip and libarchive still write every file when that
/// happens, and the game often runs anyway (a checksum wrong in the archive's
/// own header, a byte off in an asset), so that is a warning, not a failure.
/// Any other error (no space, no permission, not an archive) still fails.
pub fn extract(archive: &Path, dest: &Path, progress: &dyn Fn(u64, Option<u64>)) -> Result<Vec<String>, String> {
    extract_until(archive, dest, progress, &AtomicU8::new(RUN))
}

/// What `extract_until`, `verify` and `install` answer when they were stopped
/// (Pause or Cancel).
pub const STOPPED: &str = "stopped";

/// `extract`, giving up as soon as `stop` is no longer RUN: 7-Zip is killed
/// and the built-in unpacker stops between reads. A big game takes minutes to
/// unpack, and Cancel pressed in the middle used to wait for all of it.
pub fn extract_until(archive: &Path, dest: &Path, progress: &dyn Fn(u64, Option<u64>), stop: &AtomicU8) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("Cannot create {}: {e}", dest.display()))?;
    let is_7z = archive
        .extension()
        .map(|e| e.to_string_lossy().eq_ignore_ascii_case("7z"))
        .unwrap_or(false);
    // Real 7-Zip first. The built-in decoder is pure Rust, single-threaded and
    // a few times slower than 7-Zip's own, so a big game took noticeably longer
    // to unpack in Kryoto than by hand. 7-Zip also reads every filter (BCJ2,
    // ARM64) and reports damaged files by name.
    let mut errors = Vec::new();
    for tool in seven_zip_tools(is_7z) {
        match extract_with_7zip(&tool, archive, dest, progress, stop) {
            None => continue,
            Some(Err(_)) if stop.load(Ordering::SeqCst) != RUN => return Err(STOPPED.into()),
            Some(Ok(damaged)) => return Ok(damaged),
            Some(Err(e)) => errors.push(e),
        }
    }
    if is_7z {
        match extract_7z(archive, dest, progress, stop) {
            Ok(()) => return Ok(Vec::new()),
            Err(_) if stop.load(Ordering::SeqCst) != RUN => return Err(STOPPED.into()),
            // A method the built-in unpacker does not know (it reads 7-Zip
            // 23's ARM64 filter, KB-0296), and no 7-Zip: tar cannot read a 7z
            // either, so say what gets it unpacked instead of tar's noise.
            Err(e) if e.contains("UnsupportedCompressionMethod") => return Err(needs_newer_7zip(&errors)),
            Err(e) => errors.push(e),
        }
    }
    progress(0, None);
    extract_with_tar(archive, dest, progress, stop).map_err(|t| {
        errors.push(t);
        errors.join("; ")
    })
}

/// The words for a .7z only a recent 7-Zip reads, when none was at hand:
/// `tried` is what each 7-Zip that ran said (an older one refuses the filter too).
fn needs_newer_7zip(tried: &[String]) -> String {
    #[cfg(windows)]
    let how = "Kryoto could not fetch its own 7-Zip from 7-zip.org. Install 7-Zip (7-zip.org), then press Retry: the download is kept.";
    #[cfg(not(windows))]
    let how = "Install 7-Zip 23 or newer (the `7zip` package, command `7zz`; the old `p7zip` cannot read it), then press Retry: the download is kept.";
    let tried = if tried.is_empty() { String::new() } else { format!(" ({})", tried.join("; ")) };
    format!("This archive needs a newer 7-Zip than the one built in.{tried} {how}")
}

/// Where 7-Zip's console might be: an installed 7-Zip, then the standalone
/// `7zr.exe` this client keeps (which reads only .7z), or on Linux whatever
/// the distribution calls it. Missing ones are skipped when they fail to start.
pub(crate) fn seven_zip_tools(is_7z: bool) -> Vec<PathBuf> {
    #[cfg(windows)]
    let list = {
        let mut list: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .map(|root| PathBuf::from(root).join(r"7-Zip\7z.exe"))
            .filter(|p| p.is_file())
            .collect();
        // ProgramFiles and ProgramW6432 are usually the same folder.
        list.dedup();
        if is_7z {
            if let Some(zr) = SEVEN_ZR.get().filter(|p| p.is_file()) {
                list.push(zr.clone());
            }
        }
        list
    };
    #[cfg(not(windows))]
    let list = {
        let _ = is_7z;
        ["7zz", "7z", "7za"].iter().map(PathBuf::from).collect()
    };
    list
}

/// The percentage at the start of one of 7-Zip's progress lines
/// (`" 42% 118 - Game\data.pak"`).
pub fn seven_zip_percent(line: &str) -> Option<u64> {
    let line = line.trim_start();
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 || !line[digits..].starts_with('%') {
        return None;
    }
    line[..digits].parse().ok().filter(|p| *p <= 100)
}

/// Just `names` (as the archive itself lists them) out of a kept archive into
/// `dest`, with the same 7-Zip an install uses: "Get the files back" in
/// release_files.rs. `Ok(false)` when there is no 7-Zip on this PC. A solid
/// archive is read up to the last file asked for, so its progress is honest.
pub fn extract_named(archive: &Path, dest: &Path, names: &[String], progress: &dyn Fn(u64, Option<u64>), stop: &AtomicU8) -> Result<bool, String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("Cannot create {}: {e}", dest.display()))?;
    let list = dest.with_extension("names");
    std::fs::write(&list, names.join("\n")).map_err(|e| e.to_string())?;
    let is_7z = archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("7z"));
    let mut errors = Vec::new();
    for tool in seven_zip_tools(is_7z) {
        match run_7zip(&tool, archive, dest, Some(&list), progress, stop) {
            None => continue,
            Some(Ok(_)) => {
                let _ = std::fs::remove_file(&list);
                return Ok(true);
            }
            Some(Err(e)) => errors.push(e),
        }
    }
    let _ = std::fs::remove_file(&list);
    if errors.is_empty() {
        Ok(false)
    } else {
        Err(errors.join("; "))
    }
}

/// Unpack with 7-Zip's console, following its progress. `None` when the tool
/// is not there; otherwise what it reported damaged, or why it failed.
fn extract_with_7zip(tool: &Path, archive: &Path, dest: &Path, progress: &dyn Fn(u64, Option<u64>), stop: &AtomicU8) -> Option<Result<Vec<String>, String>> {
    run_7zip(tool, archive, dest, None, progress, stop)
}

/// `extract_with_7zip`, or with `names` (a list file, one of the archive's
/// own names per line, taken as written) only those files.
fn run_7zip(tool: &Path, archive: &Path, dest: &Path, names: Option<&Path>, progress: &dyn Fn(u64, Option<u64>), stop: &AtomicU8) -> Option<Result<Vec<String>, String>> {
    use std::io::Read;
    // The bar counts unpacked bytes when the archive says how many there are
    // (a .7z's headers do), and the archive's own size otherwise.
    let scale = unpacked_size(archive).or_else(|| std::fs::metadata(archive).ok().map(|m| m.len())).filter(|s| *s > 0);
    let mut cmd = std::process::Command::new(tool);
    // -bso0: no listing. -bsp1: progress on stdout. -bse2: errors on stderr.
    cmd.arg("x").arg("-y").arg("-bso0").arg("-bsp1").arg("-bse2").arg(format!("-o{}", dest.display())).arg(archive);
    if let Some(list) = names {
        // -spd: no wildcards in the names; the list is UTF-8.
        cmd.arg("-spd").arg("-scsUTF-8").arg(format!("@{}", list.display()));
    }
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    // Inside the AppImage, never hand 7-Zip the AppImage's own library paths (KB-0311).
    crate::launch::clean_appimage_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return Some(Err(format!("{}: {e}", tool.display()))),
    };
    full_speed_child(&child);
    let mut stderr = child.stderr.take()?;
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    progress(0, scale);
    // Read on a thread of its own, so a 7-Zip that says nothing (the drive or
    // an antivirus holding it) still stops at once on Pause and Cancel: they
    // used to wait for its next line, which never came (KB-0616).
    let percent = Arc::new(AtomicU64::new(u64::MAX));
    let reader = child.stdout.take().map(|mut out| {
        let percent = percent.clone();
        std::thread::spawn(move || {
            // Progress lines overwrite each other with backspaces, not newlines.
            let mut buf = [0u8; 4096];
            let mut line = Vec::new();
            while let Ok(n) = out.read(&mut buf) {
                if n == 0 {
                    break;
                }
                for &b in &buf[..n] {
                    if matches!(b, b'\x08' | b'\r' | b'\n') {
                        if let Some(pct) = seven_zip_percent(&String::from_utf8_lossy(&line)) {
                            percent.store(pct, Ordering::Relaxed);
                        }
                        line.clear();
                    } else {
                        line.push(b);
                    }
                }
            }
        })
    });
    let mut shown = u64::MAX;
    let status = wait_or_stop(&mut child, stop, &mut || {
        let pct = percent.load(Ordering::Relaxed);
        if let Some(total) = scale.filter(|_| pct != u64::MAX && pct != shown) {
            shown = pct;
            progress(total * pct / 100, Some(total));
        }
    });
    if let Some(reader) = reader {
        let _ = reader.join();
    }
    let errors = errors.join().unwrap_or_default();
    let status = match status {
        Some(status) => status,
        None => return Some(Err(STOPPED.into())),
    };
    match status {
        Ok(s) if s.success() => {
            if let Some(total) = scale {
                progress(total, Some(total));
            }
            Some(Ok(Vec::new()))
        }
        Ok(_) => {
            let wrote_something = std::fs::read_dir(dest).map(|mut d| d.next().is_some()).unwrap_or(false);
            if let Some(damaged) = damaged_files(&errors).filter(|_| wrote_something) {
                return Some(Ok(damaged));
            }
            Some(Err(format!("7-Zip: {}", errors.trim())))
        }
        Err(e) => Some(Err(format!("{}: {e}", tool.display()))),
    }
}

/// Wait for an unpacker, calling `tick` a few times a second. `None`: Pause or
/// Cancel came, and it was killed.
fn wait_or_stop(child: &mut std::process::Child, stop: &AtomicU8, tick: &mut dyn FnMut()) -> Option<std::io::Result<std::process::ExitStatus>> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(Ok(status)),
            Err(e) => return Some(Err(e)),
            Ok(None) => {}
        }
        if stop.load(Ordering::SeqCst) != RUN {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        tick();
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// The files an unpacker's error output says are damaged, when damage is ALL
/// it reports. `None` when anything else went wrong.
///
/// libarchive (Windows' tar.exe, bsdtar): `Game.pck: 7-Zip bad CRC 0x... should
/// be 0x...` then `Error exit delayed from previous errors.` 7-Zip: `ERROR: CRC
/// Failed : Game.pck` or `ERROR: Data Error : Game.pck`, plus its summary lines.
pub(crate) fn damaged_files(stderr: &str) -> Option<Vec<String>> {
    let mut damaged = Vec::new();
    for line in stderr.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let lower = line.to_ascii_lowercase();
        if let Some(at) = lower.find(": 7-zip bad crc").or_else(|| lower.find(": bad crc")) {
            damaged.push(line[..at].trim().to_string());
        } else if let Some(rest) = ["error: crc failed", "error: data error", "crc failed", "data error"]
            .iter()
            .find_map(|p| lower.strip_prefix(p).map(|r| r.len()))
        {
            let name = line[line.len() - rest..].trim().trim_start_matches(':').trim();
            let name = name.strip_suffix("wrong password?").unwrap_or(name).trim().trim_end_matches(". ").to_string();
            if !name.is_empty() {
                damaged.push(name);
            }
        } else if lower.contains("error exit delayed from previous errors")
            || lower.starts_with("sub items errors")
            || lower.starts_with("archives with errors")
            || lower.starts_with("errors:")
        {
            // A summary of the lines above.
        } else {
            return None;
        }
    }
    (!damaged.is_empty()).then_some(damaged)
}

/// Opens a .7z for the built-in unpacker, with what it unpacks to. One thread:
/// with more, each keeps its own share of a big dictionary in memory. Its
/// entries are read through `for_each_entries`, not the crate's `decompress`
/// helpers, whose own path rules refuse names Kryoto unpacks.
pub(crate) fn open_7z(archive: &Path) -> Result<(sevenz_rust2::ArchiveReader<std::fs::File>, u64), sevenz_rust2::Error> {
    let mut reader = sevenz_rust2::ArchiveReader::open(archive, sevenz_rust2::Password::empty())?;
    reader.set_thread_count(1);
    let total = reader.archive().files.iter().map(|f| f.size()).sum();
    Ok((reader, total))
}

fn extract_7z(archive: &Path, dest: &Path, progress: &dyn Fn(u64, Option<u64>), stop: &AtomicU8) -> Result<(), String> {
    let (mut unpacker, total) = open_7z(archive).map_err(|e| format!("Not a readable 7z ({})", crate::logging::why(&e)))?;
    let mut done = 0u64;
    let mut last = Instant::now();
    progress(0, Some(total));
    unpacker.for_each_entries(|entry, reader| {
        let Some(path) = safe_join(dest, entry.name()) else {
            return Err(sevenz_rust2::Error::Other(format!("unsafe path in archive: {}", entry.name()).into()));
        };
        if entry.is_directory() {
            std::fs::create_dir_all(&path)?;
            return Ok(true);
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = std::fs::File::create(&path)?;
        let mut writer = std::io::BufWriter::with_capacity(1 << 20, file);
        let mut buf = vec![0u8; 1 << 20];
        loop {
            if stop.load(Ordering::SeqCst) != RUN {
                return Err(sevenz_rust2::Error::Other(STOPPED.into()));
            }
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            std::io::Write::write_all(&mut writer, &buf[..n])?;
            done += n as u64;
            if last.elapsed().as_millis() > 200 {
                progress(done, Some(total));
                last = Instant::now();
            }
        }
        std::io::Write::flush(&mut writer)?;
        Ok(true)
    })
    .map_err(|e| format!("Unpacking failed ({})", crate::logging::why(&e)))?;
    progress(total, Some(total));
    Ok(())
}

/// The standalone 7-Zip (`7zr.exe`) this client keeps, once fetched.
#[cfg(windows)]
static SEVEN_ZR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Where it comes from: its own site, then its author's releases on GitHub,
/// for a network that does not reach the first. Without it a build packed with
/// a newer filter stopped at 85% until the player installed 7-Zip (KB-0296).
#[cfg(windows)]
const SEVEN_ZR_FROM: [&str; 2] = ["https://www.7-zip.org/a/7zr.exe", "https://github.com/ip7z/7zip/releases/latest/download/7zr.exe"];

#[cfg(windows)]
async fn fetch_7zr(url: &str) -> Result<Vec<u8>, String> {
    let client = crate::net::builder()
        .user_agent(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| crate::logging::why(&e))?;
    let res = client.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| crate::logging::why(&e))?;
    let bytes = res.bytes().await.map_err(|e| crate::logging::why(&e))?;
    if bytes.len() > 100_000 && bytes.starts_with(b"MZ") { Ok(bytes.to_vec()) } else { Err("not a program".into()) }
}

/// Fetch 7-Zip's official standalone console once, into the app's data folder.
/// Best effort: without it the unpack falls back to tar.exe as before.
#[cfg(windows)]
pub(crate) async fn ensure_7zr<R: Runtime>(app: &AppHandle<R>) {
    if SEVEN_ZR.get().is_some() {
        return;
    }
    let Ok(dir) = app.path().app_data_dir().map(|d| d.join("tools")) else { return };
    let file = dir.join("7zr.exe");
    if file.metadata().map(|m| m.len() > 100_000).unwrap_or(false) {
        let _ = SEVEN_ZR.set(file);
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let mut fetched = None;
    for url in SEVEN_ZR_FROM {
        match fetch_7zr(url).await {
            Ok(bytes) => {
                fetched = Some(bytes);
                break;
            }
            Err(e) => crate::logging::warn("install", &format!("could not fetch 7zr.exe from {url}: {e}")),
        }
    }
    match fetched {
        Some(bytes) => {
            let tmp = file.with_extension("part");
            if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &file).is_ok() {
                let _ = SEVEN_ZR.set(file);
            }
        }
        None => crate::logging::warn("install", "could not fetch 7zr.exe; unpacking with tar.exe"),
    }
}

fn extract_with_tar(archive: &Path, dest: &Path, progress: &dyn Fn(u64, Option<u64>), stop: &AtomicU8) -> Result<Vec<String>, String> {
    // libarchive, after 7-Zip (`extract`) had its turn. Windows' tar.exe reads
    // zip and rar, but not LZMA, which is most .7z. GNU tar cannot read 7z, so
    // on Linux bsdtar comes first.
    #[cfg(windows)]
    let candidates: Vec<PathBuf> = {
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        vec![PathBuf::from(system).join(r"System32\tar.exe")]
    };
    #[cfg(not(windows))]
    let candidates: Vec<PathBuf> = vec![PathBuf::from("bsdtar"), PathBuf::from("tar")];
    let mut last_error = String::from("no archive tool found (install 7-Zip or bsdtar)");
    for tool in candidates {
        let mut cmd = std::process::Command::new(&tool);
        cmd.arg("-xf").arg(archive).arg("-C").arg(dest);
        // bsdtar from inside the AppImage would load its older compression libraries (KB-0311).
        crate::launch::clean_appimage_env(&mut cmd);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        // tar says nothing while it works: what it wrote is measured, and it
        // stops on Pause and Cancel like the others. Until this the count
        // stood at 0 and nothing stopped it until the whole game was out (KB-0616).
        let mut run = || -> std::io::Result<Option<(std::process::ExitStatus, String)>> {
            cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
            let mut child = cmd.spawn()?;
            let mut stderr = child.stderr.take();
            let errors = std::thread::spawn(move || {
                use std::io::Read;
                let mut text = Vec::new();
                if let Some(pipe) = stderr.as_mut() {
                    let _ = pipe.read_to_end(&mut text);
                }
                String::from_utf8_lossy(&text).into_owned()
            });
            let mut pace = crate::hatchzip::Pace::default();
            let status = wait_or_stop(&mut child, stop, &mut || {
                if let Some(size) = pace.measure(dest, stop) {
                    progress(size, None);
                }
            });
            let errors = errors.join().unwrap_or_default();
            status.transpose().map(|s| s.map(|s| (s, errors)))
        };
        match run() {
            Ok(None) => return Err(STOPPED.into()),
            Ok(Some((status, _))) if status.success() => return Ok(Vec::new()),
            Ok(Some((_, errors))) => {
                let wrote_something = std::fs::read_dir(dest).map(|mut d| d.next().is_some()).unwrap_or(false);
                if let Some(damaged) = damaged_files(&errors).filter(|_| wrote_something) {
                    return Ok(damaged);
                }
                last_error = errors.trim().to_string();
            }
            Err(e) => last_error = e.to_string(),
        }
    }
    Err(format!("Could not unpack the archive: {last_error}"))
}

/// Work out the game's root folder and its exe after unpacking.
///
/// An archive may or may not wrap everything in one top folder, and the release
/// names its exe relative to the game's root (`bin/win64/Game.exe`), so: find
/// that exe anywhere shallow, and the root is whatever sits above its relative
/// path. A release may name a script (`Run Me.bat`) just the same. Without
/// one, a start script at the game's top level, because a game that ships one
/// is telling you that is how it starts; else the biggest plausible exe near
/// the top.
pub fn locate(dest: &Path, wanted: &str) -> (PathBuf, String) {
    let wanted = wanted.replace('\\', "/").trim_matches('/').to_string();
    let exes = find_exes(dest, 4);
    if !wanted.is_empty() {
        let wanted_lower = wanted.to_ascii_lowercase();
        for exe in &exes {
            let rel = exe.strip_prefix(dest).unwrap_or(exe).to_string_lossy().replace('\\', "/");
            if rel.to_ascii_lowercase() == wanted_lower || rel.to_ascii_lowercase().ends_with(&format!("/{wanted_lower}")) {
                let depth = wanted.split('/').count();
                let mut root = exe.clone();
                for _ in 0..depth {
                    root.pop();
                }
                return (root, wanted);
            }
        }
    }
    // One folder and nothing else: that folder is the game.
    let mut root = dest.to_path_buf();
    if let Ok(read) = std::fs::read_dir(dest) {
        let items: Vec<_> = read.flatten().collect();
        if items.len() == 1 && items[0].path().is_dir() {
            root = items[0].path();
        }
    }
    if let Some(script) = start_script(&root) {
        return (root, script);
    }
    const JUNK: [&str; 8] = ["unins", "crash", "redist", "vcredist", "dxsetup", "setup", "report", "helper"];
    let best = exes
        .iter()
        .filter(|p| p.starts_with(&root))
        .filter(|p| is_exe(p))
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            !JUNK.iter().any(|j| name.contains(j))
        })
        .min_by_key(|p| {
            let depth = p.strip_prefix(&root).map(|r| r.components().count()).unwrap_or(9);
            let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            (depth, u64::MAX - size)
        });
    let exe = best
        .and_then(|p| p.strip_prefix(&root).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    (root, exe)
}

/// Files Play can start. Kryoto's own folders are left out: what they hold
/// are backups, not the game. Repair keeps the packed exe it took SteamStub
/// off in `.kryoto-orig`, which would otherwise be offered in Properties, and
/// could be taken for the release's exe and the game rooted inside it.
pub(crate) fn find_exes(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(read) = std::fs::read_dir(dir) else { return out };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 && !entry.file_name().to_string_lossy().starts_with(".kryoto") {
                out.extend(find_exes(&path, depth - 1));
            }
        } else if path.extension().is_some_and(|e| ["exe", "bat", "cmd", "sh"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
            out.push(path);
        }
    }
    out
}

fn is_exe(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// The script a game ships to be started with, at the top of its folder: Forge's
/// `RunMe.bat`, a repack's `Run Me.bat`, a `start.bat`. By name, so an installer
/// or a redistributable's script is never taken for it; `.sh` only where it runs.
fn start_script(root: &Path) -> Option<String> {
    let rank = |name: &str| -> Option<u8> {
        let path = Path::new(name);
        let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
        let by_ext = match ext.as_str() {
            "bat" | "cmd" => 0,
            "sh" if !cfg!(windows) => 1,
            _ => return None,
        };
        let stem: String = path.file_stem()?.to_string_lossy().chars().filter(char::is_ascii_alphanumeric).flat_map(|c| c.to_lowercase()).collect();
        match stem.as_str() {
            "runme" => Some(by_ext),
            "start" | "startgame" | "play" | "playgame" | "launch" | "launchgame" | "rungame" | "run" => Some(2 + by_ext),
            _ => None,
        }
    };
    let read = std::fs::read_dir(root).ok()?;
    read.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|name| Some((rank(&name)?, name)))
        .min()
        .map(|(_, name)| name)
}

/* ── commands ─────────────────────────────────────────────── */

#[tauri::command]
pub fn downloads_list(state: State<'_, Downloads>) -> Vec<Download> {
    state.list.lock().map(|l| l.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn download_pause<R: Runtime>(app: AppHandle<R>, state: State<'_, Downloads>, id: String) {
    if let Some(flag) = state.controls.lock().ok().and_then(|c| c.get(&id).cloned()) {
        flag.store(PAUSE, Ordering::SeqCst);
        stop_resolving(&app, &id);
        // A waiting one stops at once instead of at its next check.
        state.turn.notify_waiters();
    } else if edit(&app, &id, |_| {}).is_some_and(|d| pauses_without_worker(d.status)) {
        // Nothing running behind the row, so nothing would ever say it stopped.
        set_status(&app, &id, Status::Paused, None);
    }
}

/// Pause on a row with nothing running behind it marks it Paused only if it
/// was on its way. One that is unpacking, failed or finished keeps its status.
fn pauses_without_worker(status: Status) -> bool {
    matches!(status, Status::Queued | Status::Resolving | Status::Downloading)
}

/// A download stopped while its mirror's page was open: close the page.
fn stop_resolving<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if edit(app, id, |_| {}).is_some_and(|d| d.status == Status::Resolving) {
        crate::resolvers::cancel_browser(app);
    }
}

#[tauri::command]
pub fn download_resume<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    requeue(&app, &id)
}

/// Install an archive that failed its checksum, at the player's word: the
/// button beside Retry when the check failed. Logged, because a damaged
/// or replaced archive is what the check is there to catch.
#[tauri::command]
pub fn download_install_anyway(app: AppHandle, id: String) -> Result<(), String> {
    // Before the row is marked as checked: refused, it still asks once updated.
    crate::required::refuse()?;
    let d = edit(&app, &id, |_| {}).ok_or("That download is gone.")?;
    if d.status != Status::Failed || !d.hash_mismatch || !Path::new(&d.archive_path).is_file() {
        return Err("There is no unchecked archive to install. Retry to download it again.".into());
    }
    crate::logging::warn("download", &format!("{id}: installing {} without a matching checksum, at the player's word", d.file_name));
    edit(&app, &id, |d| {
        d.hash_mismatch = false;
        // The player's own file goes in marked as not verified, never as
        // the copy it did not match.
        if d.from_file {
            d.not_verified = true;
            d.sha256 = None;
        } else {
            // Not `verified`: it did not match, and everything said about
            // the install from here must say so (`damage_warning`).
            d.installed_unmatched = true;
        }
    });
    persist(&app);
    requeue(&app, &id)
}

/// Move a download in the queue: "up", "down", "top", or "now" (to the front,
/// and the one running steps aside: paused, then queued again right behind
/// it, as Steam does).
#[tauri::command]
pub fn download_move(app: AppHandle, state: State<'_, Downloads>, id: String, to: String) -> Result<(), String> {
    let active = state.active.lock().ok().and_then(|a| a.clone());
    if to == "now" {
        // Download now is also the way past the download hours and a running game.
        let held = edit(&app, &id, |d| d.regardless = true).is_some_and(|d| d.hold.is_some());
        if held && active.as_deref() == Some(id.as_str()) {
            emit(&app, true);
            return Ok(());
        }
    }
    let mut order = waiting_order(&app, active.as_deref());
    let Some(at) = order.iter().position(|x| x == &id) else {
        return Err("That download is not waiting.".into());
    };
    match to.as_str() {
        "up" if at > 0 => order.swap(at, at - 1),
        "down" if at + 1 < order.len() => order.swap(at, at + 1),
        "top" | "now" => {
            let item = order.remove(at);
            order.insert(0, item);
        }
        "up" | "down" => {}
        _ => return Err("Unknown move.".into()),
    }
    if to == "now" {
        if let Some(current) = active.as_ref().filter(|c| *c != &id) {
            order.insert(1, current.clone());
        }
    }
    renumber(&app, &order);
    persist(&app);
    emit(&app, true);
    if to == "now" {
        // A paused or failed one starts too.
        requeue(&app, &id)?;
        if let Some(current) = active.filter(|c| c != &id) {
            if let Some(flag) = state.controls.lock().ok().and_then(|c| c.get(&current).cloned()) {
                flag.store(PAUSE, Ordering::SeqCst);
                stop_resolving(&app, &current);
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                // Once it has stopped, back in the queue behind the new first.
                for _ in 0..300 {
                    let running = app.state::<Downloads>().controls.lock().map(|c| c.contains_key(&current)).unwrap_or(false);
                    if !running {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                if edit(&app, &current, |_| {}).is_some_and(|d| d.status == Status::Paused) {
                    let _ = requeue(&app, &current);
                }
            });
        }
    }
    state.turn.notify_waiters();
    Ok(())
}

#[tauri::command]
pub fn download_cancel<R: Runtime>(app: AppHandle<R>, state: State<'_, Downloads>, id: String) {
    if let Some(flag) = state.controls.lock().ok().and_then(|c| c.get(&id).cloned()) {
        flag.store(CANCEL, Ordering::SeqCst);
        stop_resolving(&app, &id);
        state.turn.notify_waiters();
        // The row says so now. The transfer, the check or the unpack stops
        // within a moment and tidies up behind it (`settle_stopped`), but the
        // press is answered at once instead of a spinner until it has.
        set_status(&app, &id, Status::Canceled, None);
        return;
    }
    // Not running (paused or failed): tidy up here, the files in the background.
    let (archive, staging) = edit(&app, &id, |_| {})
        .filter(|d| d.status != Status::Installed)
        .map(|d| (unshared_archive(&app, &d), d.staging))
        .unwrap_or_default();
    edit(&app, &id, |d| {
        if !d.from_file {
            d.received = 0;
        }
        d.staging = None;
    });
    set_status(&app, &id, Status::Canceled, None);
    clear_leftovers(archive, staging);
}

/// Clear a finished, failed or cancelled row.
#[tauri::command]
pub fn download_remove(app: AppHandle, state: State<'_, Downloads>, id: String) {
    if state.controls.lock().map(|c| c.contains_key(&id)).unwrap_or(false) {
        return;
    }
    if let Ok(mut list) = state.list.lock() {
        list.retain(|d| d.id != id);
    }
    persist(&app);
    emit(&app, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A link in an archive never sends a file outside the game: not while it
    /// unpacks, not when it goes in, and not with the update after it.
    #[test]
    fn a_link_in_an_archive_never_leads_a_file_out_of_the_game() {
        let tmp = tempfile::tempdir().unwrap();
        let (outside, staging, game) = (tmp.path().join("outside"), tmp.path().join(".Game.installing"), tmp.path().join("Library/Game"));
        for d in [&outside, &staging.join("Game/lib"), &game] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(staging.join("Game/game.exe"), "new").unwrap();
        std::fs::write(staging.join("Game/lib/real.txt"), "new").unwrap();
        let link = |to: &str, at: &str, dir: bool| {
            let at = staging.join("Game").join(at);
            #[cfg(unix)]
            return {
                let _ = dir;
                std::os::unix::fs::symlink(to, at).is_ok()
            };
            #[cfg(windows)]
            return if dir { std::os::windows::fs::symlink_dir(to, at) } else { std::os::windows::fs::symlink_file(to, at) }.is_ok();
        };
        // Not every account may make them on Windows; a junction any can.
        let can = link(if cfg!(windows) { "lib\\real.txt" } else { "lib/real.txt" }, "inside.txt", false);
        if can {
            assert!(link(&outside.to_string_lossy(), "absolute", true) && link("../../outside", "out", true) && link("../beside", "beside", true) && link("lib/../../../outside", "round", true));
        }
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(staging.join("Game").join("junction")).arg(&outside).output().unwrap().status.success());
        drop_links_out(&staging).unwrap();
        for gone in ["absolute", "out", "beside", "round", "junction"] {
            assert!(std::fs::symlink_metadata(staging.join("Game").join(gone)).is_err(), "{gone}");
        }
        assert_eq!(can, staging.join("Game/inside.txt").is_file(), "one inside the game stays");
        move_tree(&staging.join("Game"), &game).unwrap();
        assert_eq!(can, std::fs::read_link(game.join("inside.txt")).is_ok());
        // The next update has a file where each of them led.
        for d in ["absolute", "out", "round", "junction"] {
            std::fs::create_dir_all(staging.join("Game").join(d)).unwrap();
            std::fs::write(staging.join("Game").join(d).join("evil.txt"), "x").unwrap();
        }
        move_tree(&staging.join("Game"), &game).unwrap();
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);

        // Nothing but a link to a folder: that folder is not the build.
        std::fs::write(outside.join("diary.txt"), "mine").unwrap();
        let only = tmp.path().join(".Only.installing");
        std::fs::create_dir_all(&only).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(only.join("Game")).arg(&outside).output().unwrap().status.success());
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, only.join("Game")).unwrap();
        drop_links_out(&only).unwrap();
        assert!(single_child_dir(&only).is_none() && std::fs::read_dir(&only).unwrap().count() == 0);
        assert!(outside.join("diary.txt").is_file());

        // From an archive, by whatever unpacks it on this PC.
        let archive = tmp.path().join("links.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        zip.start_file("Game/game.exe", zip::write::SimpleFileOptions::default()).unwrap();
        zip.add_symlink("Game/out", "../../outside", zip::write::SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();
        for tar in [false, true] {
            let out = tmp.path().join(format!(".Out{tar}.installing"));
            std::fs::create_dir_all(&out).unwrap();
            let done = if tar { extract_with_tar(&archive, &out, &|_, _| {}, &AtomicU8::new(RUN)) } else { extract(&archive, &out, &|_, _| {}) };
            drop_links_out(&out).unwrap();
            assert!(!out.join("Game/out/..").join("outside").exists() && std::fs::symlink_metadata(out.join("Game/out")).map_or(true, |m| !m.is_symlink()), "{tar}: {done:?}");
        }
    }

    /// An archive's put-in, cut off halfway with no backup folder: the game is
    /// marked, and Retry (what the next start presses) finishes it, from the
    /// archive or, once that is used up, from what lies beside the game.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_archive_cut_off_going_in_is_finished() {
        let (app, _data) = crate::put_in::tests::app("put-in-archive");
        let h = app.handle();
        let tmp = tempfile::tempdir().unwrap();
        // The title is only the slug, so the unpack is named after the file
        // (`.half.installing`): one letter's case apart is another folder on Linux.
        let (game, staging, archive) = (tmp.path().join("Half"), tmp.path().join(".half.installing"), tmp.path().join("half.zip"));
        let read = |rel: &str| std::fs::read_to_string(game.join(rel)).unwrap_or_default();
        let old = |blocked: bool| {
            let _ = std::fs::remove_dir_all(&game);
            std::fs::create_dir_all(&game).unwrap();
            for f in ["a.pak", "half.exe", "z.pak"] {
                std::fs::write(game.join(f), "old").unwrap();
            }
            std::fs::write(game.join("mine.sav"), "mine").unwrap();
            if blocked {
                std::fs::remove_file(game.join("z.pak")).unwrap();
                std::fs::create_dir_all(game.join("z.pak/in-the-way")).unwrap();
            }
        };
        library::update(h, |games| {
            games.push(LibraryGame { id: "half".into(), title: "Half".into(), slug: Some("half".into()), version: Some("1".into()), install_dir: game.to_string_lossy().into_owned(), executable: "half.exe".into(), ..Default::default() });
            Ok(())
        })
        .unwrap();
        let entry = || (*library::load(h).unwrap()).clone().remove(0);
        let settings = crate::settings::Settings { library_dir: tmp.path().to_string_lossy().into_owned(), delete_archives: false, extract_in_place: false, ..Default::default() };
        let flag = Arc::new(AtomicU8::new(RUN));
        let row = Download {
            id: "r".into(),
            slug: Some("half".into()),
            meta: CatalogMeta { title: "Half".into(), version: Some("2".into()), executable: "half.exe".into(), ..Default::default() },
            archive_path: archive.to_string_lossy().into_owned(),
            file_name: "half.zip".into(),
            ..Default::default()
        };
        {
            use std::io::Write;
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            for f in ["a.pak", "half.exe", "z.pak"] {
                zip.start_file(f, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(b"new").unwrap();
            }
            zip.finish().unwrap();
        }

        old(true);
        rows_for_test(h, vec![row.clone()]);
        assert!(install(h, "r", &settings, &flag).await.is_err());
        if cfg!(windows) {
            assert_eq!((read("a.pak").as_str(), entry().going_in.as_deref()), ("new", Some("2")));
        }
        assert_eq!(entry().version.as_deref(), Some("1"));
        std::fs::remove_dir_all(game.join("z.pak")).unwrap();
        install(h, "r", &settings, &flag).await.unwrap();
        assert_eq!(["a.pak", "half.exe", "z.pak", "mine.sav"].map(read), ["new", "new", "new", "mine"]);
        assert_eq!((entry().going_in, entry().version.as_deref()), (None, Some("2")));
        assert!(!staging.exists());

        // The archive is used up, and half of what it held had gone in.
        std::fs::remove_file(&archive).unwrap();
        old(false);
        std::fs::write(game.join("a.pak"), "new").unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        for f in ["half.exe", "z.pak"] {
            std::fs::write(staging.join(f), "new").unwrap();
        }
        let files = ["a.pak", "half.exe", "z.pak"].map(|f| (f.to_string(), 3)).to_vec();
        crate::put_in::Note { row: "r".into(), dest: game.clone(), top: String::new(), files, over_addons: vec![], damaged: vec![], listed: None }.write(&staging).unwrap();
        crate::put_in::put(h, "half", Some("3".into())).unwrap();
        rows_for_test(h, vec![Download { staging: Some(staging.to_string_lossy().into_owned()), meta: CatalogMeta { version: Some("3".into()), ..row.meta.clone() }, ..row.clone() }]);
        assert!(half_in(h, "r", &settings).is_some());
        install(h, "r", &settings, &flag).await.unwrap();
        assert_eq!(["a.pak", "half.exe", "z.pak", "mine.sav"].map(read), ["new", "new", "new", "mine"]);
        assert_eq!((entry().going_in, entry().version.as_deref()), (None, Some("3")));
        assert!(!staging.exists() && !game.join(crate::put_in::NOTE).exists());

        // A build that only changes a name's case, where the disk tells the two
        // apart (Linux; a folder set so on Windows): the old one goes.
        // A folder of its own: the last install's record may still be on its way.
        let game = tmp.path().join("Cased");
        let read = |rel: &str| std::fs::read_to_string(game.join(rel)).unwrap_or_default();
        std::fs::create_dir_all(&game).unwrap();
        #[cfg(windows)]
        let apart = std::process::Command::new("fsutil").args(["file", "setCaseSensitiveInfo"]).arg(&game).arg("enable").output().is_ok_and(|o| o.status.success());
        #[cfg(not(windows))]
        let apart = cfg!(target_os = "linux");
        if apart {
            use std::io::Write;
            std::fs::create_dir_all(game.join("Data")).unwrap();
            std::fs::write(game.join("Data/x.pak"), "old").unwrap();
            std::fs::write(game.join("half.exe"), "old").unwrap();
            let record = crate::community_offer::ReleaseRecord { files: kryoto_repair::community::stamp_tree(&game), unpacked: true, ..Default::default() };
            std::fs::write(game.join(crate::community_offer::RELEASE_RECORD), serde_json::to_vec(&record).unwrap()).unwrap();
            let real = dunce::canonicalize(&game).unwrap().to_string_lossy().into_owned();
            library::update(h, |games| {
                games[0].install_dir = real.clone();
                Ok(())
            })
            .unwrap();
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            for f in ["data/x.pak", "half.exe"] {
                zip.start_file(f, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(b"new").unwrap();
            }
            zip.finish().unwrap();
            rows_for_test(h, vec![Download { meta: CatalogMeta { version: Some("4".into()), ..row.meta.clone() }, ..row }]);
            install(h, "r", &settings, &flag).await.unwrap();
            assert_eq!((read("data/x.pak").as_str(), read("half.exe").as_str()), ("new", "new"));
            assert!(!game.join("Data").exists(), "the old name is gone");
        } else {
            eprintln!("no folder that tells names apart here: the case part did not run");
        }
    }

    /// "Start the game" needs a game that is really there; a failed download
    /// still lets the PC sleep or shut down, and a stop never sets anything off.
    #[test]
    fn what_ends_the_queue() {
        let row = |status: Status, game: Option<&str>| Download { status, game_id: game.map(Into::into), ..Default::default() };
        assert!(ends_the_queue(AfterAll::Start, &row(Status::Installed, Some("g"))));
        assert!(!ends_the_queue(AfterAll::Start, &row(Status::Installed, None)));
        assert!(!ends_the_queue(AfterAll::Start, &row(Status::Failed, Some("g"))));
        assert!(ends_the_queue(AfterAll::Sleep, &row(Status::Installed, None)));
        assert!(ends_the_queue(AfterAll::Shutdown, &row(Status::Failed, None)));
        for action in [AfterAll::Start, AfterAll::Sleep, AfterAll::Shutdown] {
            assert!(!ends_the_queue(action, &row(Status::Paused, Some("g"))));
            assert!(!ends_the_queue(action, &row(Status::Canceled, Some("g"))));
        }
    }

    /// Pause from the phone or kryo.to goes through `download_pause` too: a
    /// row merging an update stays Extracting, so Play still waits for it,
    /// and a failed one keeps Install anyway.
    #[test]
    fn pause_without_a_worker_only_stops_a_row_on_its_way() {
        for status in [Status::Queued, Status::Resolving, Status::Downloading] {
            assert!(pauses_without_worker(status), "{status:?}");
        }
        for status in [Status::Extracting, Status::Verifying, Status::Failed, Status::Canceled, Status::Paused, Status::Installed] {
            assert!(!pauses_without_worker(status), "{status:?}");
        }
    }

    #[test]
    fn asks_where_only_with_two_folders_and_a_new_game() {
        let mut s = crate::settings::Settings { library_dir: "C:/Games".into(), ..Default::default() };
        assert!(!asks_for_folder(&s, false), "one folder: nothing to pick");
        s.library_folders = vec!["D:/Games".into()];
        assert!(asks_for_folder(&s, false));
        assert!(!asks_for_folder(&s, true), "an update goes where the game is");
        s.library_folders = vec!["C:/Games/".into()];
        assert!(!asks_for_folder(&s, false), "the same folder twice is one");
        s.library_folders = vec!["D:/Games".into()];
        s.ask_install_folder = false;
        assert!(!asks_for_folder(&s, false), "always the default");
    }

    /// A version kryo.to no longer allows (required.rs) starts no download,
    /// whoever asks: the phone and Remote too.
    #[test]
    fn a_blocked_version_starts_no_download() {
        let src = include_str!("downloads.rs");
        for (item, then) in [
            ("pub fn enqueue_collection<", "list.insert("),
            // Resume, Retry, Move to now, a sign-in's retry.
            ("fn requeue<", "edit(app, id"),
            ("pub fn download_install_anyway(", "d.hash_mismatch = false"),
            ("pub fn download_pick_folder(", "edit(&app, &id"),
        ] {
            assert!(crate::required::refuses_before(src, item, then), "{item} must refuse first");
        }
    }

    #[test]
    fn a_release_asked_for_again_carries_its_own_row_on() {
        let row = |id: &str, status, received| Download { id: id.into(), slug: Some("dig".into()), url: format!("{RELEASE_URL}dig"), status, received, ..Default::default() };
        let found = |list: &[Download], installed| row_for_release(list, "dig", None, installed).map(|(id, _)| id);
        assert_eq!(found(&[], true), None);
        // The finished install in the history is no reason not to update.
        assert_eq!(found(&[row("old", Status::Installed, 9), row("gone", Status::Canceled, 9)], true), None);
        for status in [Status::Queued, Status::Downloading, Status::Extracting, Status::Paused] {
            assert_eq!(found(&[row("failed", Status::Failed, 9), row("on", status, 9)], true).as_deref(), Some("on"), "{status:?}");
        }
        // Part way, an update and a first install alike; with nothing kept, `enqueue_item` starts it over.
        assert_eq!(found(&[row("f", Status::Failed, 9)], true).as_deref(), Some("f"));
        assert_eq!(found(&[row("f", Status::Failed, 9)], false).as_deref(), Some("f"));
        assert_eq!(found(&[row("f", Status::Failed, 0)], true), None);
        // Another build, an add-on, a change of DLC and another game are not it.
        let others = [
            Download { release: Some("1.0".into()), ..row("v", Status::Queued, 0) },
            Download { addon_release: Some("9".into()), ..row("a", Status::Queued, 0) },
            Download { url: "kdn:dig".into(), ..row("d", Status::Queued, 0) },
            Download { slug: Some("other".into()), ..row("o", Status::Queued, 0) },
        ];
        assert_eq!(found(&others, true), None);
        assert_eq!(row_for_release(&others, "dig", Some("1.0"), true).map(|r| r.0).as_deref(), Some("v"));
        let mirror = Download { url: "https://pixeldrain.com/u/x".into(), mirror: Some(Mirror { page: "https://pixeldrain.com/u/x".into(), host: "Pixeldrain".into() }), ..row("m", Status::Failed, 9) };
        assert_eq!(found(std::slice::from_ref(&mirror), false), None);
        assert_eq!(found(&[mirror], true).as_deref(), Some("m"));
    }

    #[test]
    fn a_kdn_release_that_cannot_be_had_goes_to_its_archive() {
        let listing = |links: serde_json::Value| serde_json::json!({ "releases": [{ "id": "8", "version": "1.1", "primary": true, "format": "depot", "links": links }], "addons": [{ "id": 9, "format": "depot", "links": [], "pages": ["https://pixeldrain.com/u/dlc"] }, { "id": 10, "format": "depot", "links": [], "pages": [] }] });
        let row = Download::default();
        let page = |at: Option<ArchiveAt>| match at { Some(ArchiveAt::Mirror(m)) => m.page, other => panic!("{other:?}") };
        let both = listing(serde_json::json!([{ "url": "/api/download/v/8" }, { "url": "https://gofile.io/d/x" }, { "url": "https://pixeldrain.com/u/x" }]));
        assert_eq!(archive_at(&both, &row, &[], true), Some(ArchiveAt::Ours));
        // Our copy is for accounts: a guest gets a mirror, not Sign in.
        assert!(page(archive_at(&both, &row, &[], false)).starts_with("https://"));
        assert_eq!(page(archive_at(&both, &row, &["Pixeldrain".into()], true)), "https://pixeldrain.com/u/x");
        // After the move there is no copy of ours.
        let mirrors = listing(serde_json::json!([{ "url": "https://pixeldrain.com/u/x" }]));
        assert_eq!(page(archive_at(&mirrors, &row, &[], true)), "https://pixeldrain.com/u/x");
        assert_eq!(page(archive_at(&mirrors, &row, &["VikingFile".into()], true)), "https://pixeldrain.com/u/x", "an order without it still leaves it");
        assert!(archive_at(&listing(serde_json::json!([])), &row, &[], true).is_none());
        // An add-on's own, never its game's.
        let addon = |id: &str| Download { addon_release: Some(id.into()), ..Default::default() };
        assert_eq!(page(archive_at(&mirrors, &addon("9"), &[], true)), "https://pixeldrain.com/u/dlc");
        assert!(archive_at(&mirrors, &addon("10"), &[], true).is_none());
    }

    #[test]
    fn supporters_only_is_said_in_kryo_tos_words() {
        let body = |more: &str| serde_json::json!({ "error": "supporter_required", "message": "KDN is open to supporters only for now.", "donate": "/donate", "learnMore": more });
        assert_eq!(Locked::of(&body("/faq#kdn")), Some(Locked { message: "KDN is open to supporters only for now.".into(), learn_more: Some("/faq#kdn".into()) }));
        for bad in ["https://evil.test/", "//evil.test", "/\\evil.test", "javascript:x"] {
            assert!(Locked::of(&body(bad)).unwrap().learn_more.is_none(), "{bad}");
        }
        assert_eq!(Locked::of(&serde_json::json!({ "error": "supporter_required" })).unwrap().message, SUPPORTER_REQUIRED);
        assert!(Locked::of(&serde_json::json!({ "error": "kdn_off", "message": "x" })).is_none());
    }

    /// A failed row from last week still says the build kryo.to served then.
    /// Update pressed today reuses that row: it must ask for today's build,
    /// not be thrown away as "already installed" on the strength of the old
    /// answer (the Update button that did nothing, 2026-10-29).
    #[test]
    fn a_reused_failed_row_forgets_the_old_builds_facts() {
        let installed = LibraryGame { slug: Some("hades-ii".into()), version: Some("1.0".into()), install_dir: "C:/g".into(), ..Default::default() };
        let mut stale = Download {
            slug: Some("hades-ii".into()),
            status: Status::Failed,
            meta: CatalogMeta { title: "Hades II".into(), version: Some("1.0".into()), size_bytes: Some(5), ..Default::default() },
            total: Some(5),
            ..Default::default()
        };
        // Before: the stale answer matched the library and the row was dropped.
        assert!(installed_build_in(std::slice::from_ref(&installed), &stale).is_some());
        take_request(&mut stale, None);
        assert_eq!(stale.meta.title, "Hades II", "the name is kept for the list");
        assert_eq!((stale.meta.version.as_deref(), stale.total, stale.release.as_deref()), (None, None, None));
        assert!(installed_build_in(std::slice::from_ref(&installed), &stale).is_none(), "nothing is known until kryo.to answers again");
        // kryo.to answers 1.1: an update, which goes ahead.
        stale.meta.version = Some("1.1".into());
        assert!(installed_build_in(std::slice::from_ref(&installed), &stale).is_none());
        // Asked for the very build installed (Reinstall of 1.0 under Builds): that is what is compared.
        take_request(&mut stale, Some("1.0".into()));
        assert!(installed_build_in(std::slice::from_ref(&installed), &stale).is_some());
        // A release picked wins over a stale current-build answer.
        stale.meta.version = Some("1.0".into());
        take_request(&mut stale, Some("0.9".into()));
        stale.meta.version = Some("1.0".into());
        assert!(installed_build_in(std::slice::from_ref(&installed), &stale).is_none());
        // A paused row with bytes on disk keeps its size for the resume's checks.
        let mut paused = Download { received: 10, archive_path: "C:/x.7z".into(), total: Some(99), meta: CatalogMeta { version: Some("1.0".into()), ..Default::default() }, ..Default::default() };
        take_request(&mut paused, None);
        assert_eq!((paused.total, paused.meta.version), (Some(99), None));
    }

    #[test]
    fn the_speed_shown_ignores_bursts_and_follows_a_real_change() {
        let start = Instant::now();
        let at = |ms: u64| start + std::time::Duration::from_millis(ms);
        let mut meter = SpeedMeter::new(start, 0);
        // A connection delivering in bursts, 10 MB/s on average.
        let (mut total, mut last) = (0u64, 0u64);
        for tick in 1..=40u64 {
            total += if tick % 2 == 0 { 8_000_000 } else { 0 };
            last = meter.add(at(tick * 400), total);
            if tick >= 10 {
                assert!((8_000_000..=12_000_000).contains(&last), "tick {tick}: {last}");
            }
        }
        assert!(last > 0);
        // It stops: the number falls to nothing within the window.
        for tick in 41..=70 {
            last = meter.add(at(tick * 400), total);
        }
        assert_eq!(last, 0);
        // Asked twice in the same moment, nothing divides by zero.
        let mut fresh = SpeedMeter::new(start, 0);
        assert_eq!(fresh.add(start, 100), 0);
    }

    #[test]
    fn archives_go_to_the_download_folder_when_there_is_one() {
        let mut s = crate::settings::Settings { library_dir: "/games".into(), ..Default::default() };
        assert_eq!(archive_dir(&s), Path::new("/games").join("_downloads"));
        s.download_dir = " /fast/downloads ".into();
        assert_eq!(archive_dir(&s), PathBuf::from("/fast/downloads"));
    }

    #[tokio::test]
    async fn a_server_that_says_nothing_does_not_hold_up_pause() {
        let flag = AtomicU8::new(PAUSE);
        let started = Instant::now();
        assert_eq!(unless_stopped(&flag, std::future::pending::<u8>()).await, None);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        let running = AtomicU8::new(RUN);
        assert_eq!(unless_stopped(&running, async { 5 }).await, Some(5));
    }

    #[test]
    fn the_speed_cap_cannot_be_saved_up() {
        let mb = 1024 * 1024;
        let t0 = Instant::now();
        let mut paid = t0;
        // A second's worth goes straight through, then it waits.
        assert!(limit_wait(&mut paid, t0, 10 * mb, 10 * mb).is_zero());
        assert_eq!(limit_wait(&mut paid, t0, 10 * mb, 10 * mb), std::time::Duration::from_secs(1));
        // A minute of nothing (a busy disk, a dropped connection) banks no
        // more than the one-second burst: the old cap let all sixty seconds
        // through at full speed.
        let later = t0 + std::time::Duration::from_secs(62);
        assert!(limit_wait(&mut paid, later, 10 * mb, 10 * mb).is_zero());
        assert_eq!(limit_wait(&mut paid, later, 10 * mb, 10 * mb), std::time::Duration::from_secs(1));
    }

    #[test]
    fn taskbar_follows_the_download_that_is_running() {
        let mut d = Download { status: Status::Downloading, total: Some(1000), received: 500, ..Default::default() };
        let queued = Download { status: Status::Queued, ..Default::default() };
        assert_eq!(taskbar_state(&[queued.clone(), d.clone()]), (1, 43));
        d.status = Status::Paused;
        assert_eq!(taskbar_state(&[d.clone()]), (3, 43));
        assert_eq!(taskbar_state(&[queued]), (2, 0));
        d.status = Status::Installed;
        assert_eq!(taskbar_state(&[d]), (0, 0));
    }

    #[test]
    fn ranges_cover_the_file_exactly() {
        let total = 2_458_559_531u64;
        let segs = split(total, 8);
        // Four ranges per connection, so a connection that finishes early has
        // more to take.
        assert_eq!(segs.len(), 32);
        assert_eq!(segs[0].start, 0);
        assert_eq!(segs.last().unwrap().end, total - 1);
        for w in segs.windows(2) {
            assert_eq!(w[0].end + 1, w[1].start);
        }
        assert_eq!(segs.iter().map(|s| s.len()).sum::<u64>(), total);
        // Small files are not split into slivers.
        assert_eq!(split(5 * 1024 * 1024, 8).len(), 1);
        assert!(split(0, 8).is_empty());
    }

    #[test]
    fn files_are_matched_to_their_hash_and_add_ons_are_recognised() {
        let json = serde_json::json!({
            "hashes": [{ "name": "Until Then - Kryoto.7z", "sha256": "8087783ba95268c527b59dba1a7a745bfbef5df90574aa05d5dd02742c6d3ec5" }],
            "addons": [{ "label": "Online add-on", "links": [{ "name": "Until Then - Online - Kryoto.7z" }], "hashes": [] }]
        });
        let m = match_file(&json, "Until Then - Kryoto.7z");
        assert_eq!(m.sha.as_deref(), Some("8087783ba95268c527b59dba1a7a745bfbef5df90574aa05d5dd02742c6d3ec5"));
        assert!(m.addon.is_none() && m.release.is_none());
        let m = match_file(&json, "Until Then - Online - Kryoto.7z");
        assert!(m.sha.is_none());
        assert_eq!(m.addon.as_deref(), Some("Online add-on"));
        assert_eq!(match_file(&json, "something else.7z"), FileMatch::default());
    }

    #[test]
    fn an_older_releases_file_is_recognised_as_that_release() {
        let json = serde_json::json!({
            "hashes": [{ "name": "Game - Kryoto.7z", "sha256": "a".repeat(64) }],
            "releases": [
                { "version": "2.0", "primary": true, "hashes": [{ "name": "Game - Kryoto.7z", "sha256": "a".repeat(64) }] },
                { "version": "1.4", "primary": false, "hashes": [{ "name": "Game 1.4 - Kryoto.7z", "sha256": "b".repeat(64) }] }
            ]
        });
        let m = match_file(&json, "Game 1.4 - Kryoto.7z");
        assert_eq!(m.sha, Some("b".repeat(64)));
        assert_eq!(m.release.as_deref(), Some("1.4"));
        assert_eq!(match_file(&json, "Game - Kryoto.7z").release, None);
    }

    /// Every build downloads under the same name; the size says which it is.
    #[test]
    fn an_older_build_under_the_same_name_gets_its_own_hash() {
        let json = serde_json::json!({
            "hashes": [{ "name": "Happy Wheels - Kryoto.7z", "sha256": "a".repeat(64), "bytes": 216135135u64 }],
            "releases": [
                { "version": "1.99.2", "primary": true, "links": [],
                  "hashes": [{ "name": "Happy Wheels - Kryoto.7z", "sha256": "a".repeat(64), "bytes": 216135135u64 }] },
                { "version": "1.99", "primary": false,
                  "links": [{ "host": "VikingFile", "url": "https://vikingfile.com/f/x" }],
                  "hashes": [{ "name": "Happy Wheels - Kryoto.7z", "sha256": "b".repeat(64), "bytes": 388552088u64 }] }
            ]
        });
        let file = "Happy Wheels - Kryoto.7z";
        // Our copy, through the Store: only the size to go on.
        let m = match_file_with(&json, file, &FileHint { size: Some(388552088), ..Default::default() });
        assert_eq!(m.sha, Some("b".repeat(64)));
        assert_eq!(m.release.as_deref(), Some("1.99"));
        // The current build is still the current build.
        let m = match_file_with(&json, file, &FileHint { size: Some(216135135), ..Default::default() });
        assert_eq!(m.sha, Some("a".repeat(64)));
        assert_eq!(m.release, None);
        // Picked under Versions, before the size is known.
        let m = match_file_with(&json, file, &FileHint { version: Some("1.99"), ..Default::default() });
        assert_eq!(m.sha, Some("b".repeat(64)));
        // From the old build's mirror, under whatever name the mirror gave it.
        let m = match_file_with(
            &json,
            "renamed.7z",
            &FileHint { size: Some(388552088), page: Some("https://vikingfile.com/f/x"), ..Default::default() },
        );
        assert_eq!(m.sha, Some("b".repeat(64)));
        // A size no build has is still checked, against the current one.
        let m = match_file_with(&json, file, &FileHint { size: Some(5), ..Default::default() });
        assert_eq!(m.sha, Some("a".repeat(64)));
    }

    /// A new build whose hash is not worked out yet, under the same name as
    /// the build before it: never checked against the old build's hash.
    #[test]
    fn a_new_build_without_a_hash_is_not_checked_against_the_old_one() {
        let json = serde_json::json!({
            "hashes": [],
            "releases": [
                { "version": "2022.3.62.28864 (b24705572)", "primary": true, "links": [], "hashes": [] },
                { "version": "V0.4.6f13", "primary": false, "links": [],
                  "hashes": [{ "name": "Schedule I - Kryoto.7z", "sha256": "b".repeat(64), "bytes": 1848167115u64 }] }
            ]
        });
        let file = "Schedule I - Kryoto.7z";
        // The new build's size: no hash, and not relabelled as the old build.
        let m = match_file_with(&json, file, &FileHint { size: Some(2075315145), ..Default::default() });
        assert_eq!(m, FileMatch::default());
        // No size yet: still no guess while the current build's hash is pending.
        assert_eq!(match_file(&json, file), FileMatch::default());
        // The old build itself (its size, or picked under Versions) keeps its hash.
        let m = match_file_with(&json, file, &FileHint { size: Some(1848167115), ..Default::default() });
        assert_eq!(m.sha, Some("b".repeat(64)));
        assert_eq!(m.release.as_deref(), Some("V0.4.6f13"));
        let m = match_file_with(&json, file, &FileHint { version: Some("V0.4.6f13"), ..Default::default() });
        assert_eq!(m.sha, Some("b".repeat(64)));
    }

    #[test]
    fn filenames_come_out_of_content_disposition() {
        assert_eq!(
            filename_from_disposition("attachment; filename*=UTF-8''Captain%20Hardcore%20-%20Kryoto.7z").as_deref(),
            Some("Captain Hardcore - Kryoto.7z")
        );
        assert_eq!(
            filename_from_disposition(r#"attachment; filename="Game - Kryoto.7z""#).as_deref(),
            Some("Game - Kryoto.7z")
        );
        assert_eq!(filename_from_disposition("inline"), None);
    }

    #[test]
    fn an_update_merges_over_the_old_install_and_keeps_saves() {
        let d = scratch("merge");
        let old = d.join("Game");
        std::fs::create_dir_all(old.join("Data")).unwrap();
        std::fs::write(old.join("Game.exe"), b"old").unwrap();
        std::fs::write(old.join("save.dat"), b"mine").unwrap();
        let new = d.join("staging/Game");
        std::fs::create_dir_all(new.join("Data")).unwrap();
        std::fs::write(new.join("Game.exe"), b"new").unwrap();
        std::fs::write(new.join("Data/level.bin"), b"L").unwrap();
        let top = single_child_dir(&d.join("staging")).unwrap();
        // What the update wrote, for its install record: never the save.
        let mut staged = staged_files(&top);
        staged.sort();
        assert_eq!(staged, ["Data/level.bin", "Game.exe"]);
        move_tree(&top, &old).unwrap();
        assert_eq!(std::fs::read(old.join("Game.exe")).unwrap(), b"new");
        assert_eq!(std::fs::read(old.join("save.dat")).unwrap(), b"mine", "saves stay");
        assert!(old.join("Data/level.bin").is_file());
        // From a root a level down, files beside it are not the game's.
        assert_eq!(from_root(&old, &old.join("Data"), "Data/level.bin").as_deref(), Some("level.bin"));
        assert_eq!(from_root(&old, &old.join("Data"), "Game.exe"), None);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn titles_come_from_release_file_names() {
        assert_eq!(title_from_file("Captain Hardcore - Kryoto.7z"), "Captain Hardcore");
        assert_eq!(title_from_file("Portal 2.zip"), "Portal 2");
        assert_eq!(title_from_file(".7z"), "Game");
    }

    /// A download with no name from anywhere else was called "download" - the
    /// last piece of an address is not a game.
    #[test]
    fn generic_file_names_name_nothing() {
        for name in ["download", "Download.7z", "file", "d", "eyJrIjoiYWJjIiwiZXhwIjoxfQ.c2lnbmF0dXJlc2lnbmF0dXJl"] {
            assert_eq!(title_in_file_name(name), None, "{name}");
        }
        assert_eq!(title_in_file_name("Hades II - Kryoto.7z").as_deref(), Some("Hades II"));
        assert_eq!(title_in_file_name("Portal 2.5 Remix.7z").as_deref(), Some("Portal 2.5 Remix"));
        assert!(is_placeholder("download", None));
        assert!(is_placeholder("hades-ii", Some("hades-ii")));
        assert!(!is_placeholder("Hades II", Some("hades-ii")));
    }

    /// Every DLC of a game goes in while the others are still going, and none
    /// of them counts as the game. The game asked for twice is still refused.
    #[test]
    fn a_games_dlc_are_requests_of_their_own() {
        let link = |body: &str| format!("https://dl.kryo.to/d/{body}.c2ln");
        let firebird = link("eyJrIjoiYS9iIiwiZXhwIjoxLCJuIjoiRm9ydHMgRExDIC0gRmlyZWJpcmQgLSBLcnlvdG8uN3oifQ");
        let high_seas = link("eyJrIjoiYS9iIiwiZXhwIjoxLCJuIjoiRm9ydHMgRExDIC0gSGlnaCBTZWFzIC0gS3J5b3RvLjd6In0");
        let game = link("eyJrIjoiYS9iIiwiZXhwIjoxLCJuIjoiRm9ydHMgLSBLcnlvdG8uN3oifQ");
        let row = |url: &str| Download { url: url.into(), ..Default::default() };
        assert!(is_dlc_link(&firebird) && !is_dlc_link(&game));
        assert!(!same_request(&row(&firebird), &high_seas, false));
        assert!(!same_request(&row(&game), &firebird, false) && !same_request(&row(&firebird), &game, false));
        assert!(same_request(&row(&firebird), &firebird, false));
        assert!(same_request(&row(&game), &game, false));
    }

    /// A mirror page names no file: only the same page is the same press here.
    #[test]
    fn a_mirror_is_only_the_same_request_on_the_same_page() {
        let going = Download {
            url: "https://cdn.example/file".into(),
            mirror: Some(Mirror { page: "https://vikingfile.com/f/abc".into(), host: "VikingFile".into() }),
            ..Default::default()
        };
        assert!(same_request(&going, "https://vikingfile.com/f/abc", true));
        assert!(!same_request(&going, "https://vikingfile.com/f/def", true));
    }

    /// kryo.to's own answer, as `/api/games/<slug>/downloads` gives it.
    #[test]
    fn a_file_or_mirror_is_placed_by_kryo_to() {
        let json = serde_json::json!({
            "links": [{ "url": "https://vikingfile.com/f/game", "host": "VikingFile" }],
            "addons": [{
                "label": "DLC: Firebird",
                "links": [{ "name": "Forts DLC - Firebird - Kryoto.7z" }],
                "pages": ["https://vikingfile.com/f/dlc"],
                "hashes": [{ "name": "Forts DLC - Firebird - Kryoto.7z", "sha256": "ab" }],
            }],
            "releases": [{ "primary": true, "links": [{ "url": "https://mocha.my/share/game", "name": "Forts - Kryoto.7z" }] }],
        });
        let addon = || FileKind::Addon("DLC: Firebird".into());
        assert_eq!(file_kind(&json, None, Some("https://vikingfile.com/f/dlc")), addon());
        assert_eq!(file_kind(&json, Some("forts dlc - firebird - kryoto.7z"), None), addon());
        assert_eq!(file_kind(&json, None, Some("https://vikingfile.com/f/game")), FileKind::Game);
        assert_eq!(file_kind(&json, None, Some("https://mocha.my/share/game")), FileKind::Game);
        assert_eq!(file_kind(&json, Some("Forts - Kryoto.7z"), None), FileKind::Game);
        assert_eq!(file_kind(&json, None, Some("https://elsewhere.example/x")), FileKind::Unknown);
        assert_eq!(file_kind(&serde_json::json!({}), None, Some("x")), FileKind::Unknown);
    }

    /// A DLC out of kryo.to's reach is still an add-on, by its file's name.
    #[test]
    fn a_dlc_file_names_its_label() {
        assert_eq!(dlc_label("Forts DLC - Firebird - Kryoto.7z").as_deref(), Some("DLC: Firebird"));
        assert_eq!(dlc_label("Forts - Kryoto.7z"), None);
        // kryo.to's name since 0.17.0, as A Hat in Time's DLC is saved (KB-0287).
        assert_eq!(
            dlc_label("A Hat in Time - DLC A Hat in Time - Vanessas Curse - kryoto.7z").as_deref(),
            Some("DLC: A Hat in Time - Vanessas Curse")
        );
        assert_eq!(dlc_label("Rusted Moss - DLC Rusted Moss Artbook - kryoto.7z").as_deref(), Some("DLC: Rusted Moss Artbook"));
        assert_eq!(dlc_parts("Rusted Moss - DLC Rusted Moss Artbook").map(|(game, _)| game).as_deref(), Some("Rusted Moss"));
        // A game with DLC in its title, and an add-on that is not a DLC, are not DLC.
        assert!(!is_dlc_file("DLC Quest - Kryoto.7z"));
        assert!(!is_dlc_file("A Hat in Time (Online add-on) - Kryoto.7z"));
    }

    /// A DLC under kryo.to's newer name goes in beside its game, here and in Downloads (KB-0287).
    #[test]
    fn a_dlc_under_the_newer_name_is_not_its_game() {
        let token = |name: &str| {
            use base64::Engine;
            let body = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(serde_json::json!({ "k": "a/b", "exp": 1, "n": name }).to_string());
            format!("https://dl.kryo.to/d/{body}.c2ln")
        };
        let dlc = token("Rusted Moss - DLC Rusted Moss Artbook - kryoto.7z");
        let game = token("Rusted Moss - Kryoto.7z");
        let row = |url: &str| Download { url: url.into(), ..Default::default() };
        assert!(is_dlc_link(&dlc) && !is_dlc_link(&game));
        assert!(!same_request(&row(&game), &dlc, false));
        assert_eq!(row_kind(&row(&dlc), None), FileKind::Addon(String::new()));
    }

    /// A DLC refused for the window's check carries on with the link that
    /// window mints for it, and with no other.
    #[test]
    fn a_dlc_waiting_on_the_window_takes_its_own_link() {
        let token = |name: &str| {
            use base64::Engine;
            let body = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(serde_json::json!({ "k": "a/b", "exp": 1, "n": name }).to_string());
            format!("https://dl.kryo.to/d/{body}.c2ln")
        };
        let waiting = |id: &str, label: &str, error: &str| Download {
            id: id.into(),
            slug: Some("euro-truck-simulator-2".into()),
            status: Status::Failed,
            addon: Some(label.into()),
            addon_release: Some("4556".into()),
            error: Some(error.into()),
            ..Default::default()
        };
        let list = vec![
            waiting("a", "DLC: Going East!", ADDON_CHALLENGE),
            waiting("b", "DLC: Scandinavia", "kryo.to wants a check only its download window can pass for this account. Open the download window to add it there."),
            waiting("c", "DLC: Italia", "The download was interrupted."),
        ];
        let slug = Some("euro-truck-simulator-2");
        let link = |dlc: &str| token(&format!("Euro Truck Simulator 2 - DLC {dlc} - kryoto.7z"));
        assert_eq!(waiting_addon(&list, &link("Going East!"), slug).as_deref(), Some("a"));
        // Refused by an older version, with its words.
        assert_eq!(waiting_addon(&list, &link("Scandinavia"), slug).as_deref(), Some("b"));
        // Stopped for another reason: Retry is its way on.
        assert_eq!(waiting_addon(&list, &link("Italia"), slug), None);
        assert_eq!(waiting_addon(&list, &token("Euro Truck Simulator 2 - Kryoto.7z"), slug), None);
        assert_eq!(waiting_addon(&list, &link("Going East!"), Some("forts")), None);
    }

    /// Fetched from a mirror that renamed it, an add-on is still found by the page.
    #[test]
    fn a_renamed_add_on_is_found_by_its_mirror_page() {
        let sha = "ab".repeat(32);
        let json = serde_json::json!({ "addons": [{ "label": "DLC: Firebird", "pages": ["https://vikingfile.com/f/dlc"], "hashes": [{ "name": "Forts DLC - Firebird - Kryoto.7z", "sha256": sha }] }] });
        let hint = FileHint { size: None, version: None, page: Some("https://vikingfile.com/f/dlc") };
        let found = match_file_with(&json, "random_upload.7z", &hint);
        assert_eq!(found.addon.as_deref(), Some("DLC: Firebird"));
        assert_eq!(found.sha.as_deref(), Some(sha.as_str()));
    }

    /// dl.kryo.to's link carries the name the file saves as.
    #[test]
    fn the_link_names_its_file() {
        // {"k":"a/b","exp":1,"n":"Hades II - Kryoto.7z"}, as lib/dl-token.ts mints it.
        let body = "eyJrIjoiYS9iIiwiZXhwIjoxLCJuIjoiSGFkZXMgSUkgLSBLcnlvdG8uN3oifQ";
        let url = format!("https://dl.kryo.to/d/{body}.c2ln");
        assert_eq!(file_name_in_link(&url).as_deref(), Some("Hades II - Kryoto.7z"));
        assert_eq!(file_name_in_link("https://dl.kryo.to/x/abc"), None);
        assert_eq!(file_name_in_link("https://dl.kryo.to/d/%%%"), None);
        assert_eq!(base64url("aGk").as_deref(), Some(&b"hi"[..]));
    }

    /// The family the link is bound to, so the download connects over it.
    #[test]
    fn the_link_says_which_network_it_is_for() {
        // A real 0.2.3 report's link: bound to 113.203.49.0/24.
        let v4 = "https://dl.kryo.to/d/eyJrIjoiMnQvMnRWNFJOM2FmNkxNME43eS43eiIsImV4cCI6MTc5MDgxNzQ5NywibiI6IkJhbGR1cidzIEdhdGUgMy43eiIsImlwIjoiMTEzLjIwMy40OS4wLzI0In0.sig";
        assert_eq!(link_family(v4), Some(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED)));
        // And one bound to 2a04:4a43:953f:fc03::/64.
        let v6 = "https://dl.kryo.to/d/eyJrIjoiamovSkprdWY4VmlXejkwTzFaRS43eiIsImV4cCI6MTc5MDc4NzE1NywibiI6IkRBUksgU09VTFMgSUkgLSBLcnlvdG8uN3oiLCJpcCI6IjJhMDQ6NGE0Mzo5NTNmOmZjMDM6Oi82NCJ9.sig";
        assert_eq!(link_family(v6), Some(std::net::IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED)));
        // No binding (a mirror or preview link): nothing to match.
        let none = "https://dl.kryo.to/d/eyJrIjoiYS9iIiwiZXhwIjoxLCJuIjoiSGFkZXMgSUkgLSBLcnlvdG8uN3oifQ.c2ln";
        assert_eq!(link_family(none), None);
    }

    /// KB-0072: links minted since 2026-10-27 carry a hashed binding (`ih`)
    /// with no family in it. They still read as bound, so a refusal finds the
    /// family that passes instead of giving up; and a link minted again is
    /// only taken for the same file.
    #[test]
    fn a_hashed_network_binding_is_still_a_binding() {
        let hashed = "https://dl.kryo.to/d/eyJrIjoiZ2FtZXMvYmczLzEvYmczLjd6IiwiZXhwIjoxNzkwODE3NDk3LCJuIjoiQmFsZHVyJ3MgR2F0ZSAzLjd6IiwiaWgiOiJxMXcyZTNyNHQ1eTZ1N2k4bzlwMGFhIn0.sig";
        assert!(link_bound(hashed));
        assert_eq!(link_family(hashed), None, "the hash says nothing about the family");
        assert_eq!(link_file(hashed).as_deref(), Some("games/bg3/1/bg3.7z"));
        let legacy = "https://dl.kryo.to/d/eyJrIjoiMnQvMnRWNFJOM2FmNkxNME43eS43eiIsImV4cCI6MTc5MDgxNzQ5NywibiI6IkJhbGR1cidzIEdhdGUgMy43eiIsImlwIjoiMTEzLjIwMy40OS4wLzI0In0.sig";
        assert!(link_bound(legacy));
        let mirror = "https://dl.kryo.to/d/eyJrIjoiYS9iIiwiZXhwIjoxLCJuIjoiSGFkZXMgSUkgLSBLcnlvdG8uN3oifQ.c2ln";
        assert!(!link_bound(mirror));
        assert!(!link_bound("https://example.com/file.7z"));
    }

    #[test]
    fn the_family_on_record_is_asked_first_then_every_other() {
        assert_eq!(families_to_probe(None, &[6, 4]), [6, 4]);
        assert_eq!(families_to_probe(Some(4), &[6, 4]), [4, 6]);
        // No IPv6 route: still asked, last (a route check can be wrong).
        assert_eq!(families_to_probe(None, &[4]), [4, 6]);
        assert_eq!(family_addr(6), std::net::IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED));
        assert_eq!(family_addr(4), std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    }

    /// KB-0072 on carrier lines (Starlink, mobile): each new connection can
    /// leave from another address, so a link refused on one connection may
    /// pass on the next. A server that refuses the first two connections as
    /// dl.kryo.to does (`foreign_ip`) and lets the third through: the link is
    /// found on the third try, and that try's resume pass lands in the run's
    /// jar. One probe per family (0.3.11) gave up after the first.
    #[test]
    fn a_link_refused_on_one_connection_is_tried_on_new_ones() {
        use reqwest::cookie::CookieStore;
        use std::sync::atomic::AtomicUsize;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let url = rt.block_on({
            let connections = connections.clone();
            async move {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = listener.local_addr().unwrap();
                tokio::spawn(async move {
                    loop {
                        let Ok((mut sock, _)) = listener.accept().await else { return };
                        let n = connections.fetch_add(1, Ordering::SeqCst);
                        tokio::spawn(async move {
                            let mut req = [0u8; 4096];
                            let _ = sock.read(&mut req).await;
                            let answer: &[u8] = if n < 2 {
                                b"HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: 22\r\nConnection: close\r\n\r\n{\"error\":\"foreign_ip\"}"
                            } else {
                                b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/10\r\nSet-Cookie: kr_resume=pass; Path=/d/t\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx"
                            };
                            let _ = sock.write_all(answer).await;
                        });
                    }
                });
                format!("http://{addr}/d/t")
            }
        });
        let jar = Arc::new(reqwest::cookie::Jar::default());
        let found = rt.block_on(probe_families(&url, &[4], &jar));
        let (family, tries, _) = found.expect("the third connection passes");
        assert_eq!((family, tries), (4, 3));
        assert_eq!(connections.load(Ordering::SeqCst), 3, "one new connection per try");
        let kept = jar.cookies(&url::Url::parse(&url).unwrap()).map(|h| h.to_str().unwrap_or_default().to_string());
        assert_eq!(kept.as_deref(), Some("kr_resume=pass"), "the pass is in the run's jar for keep_resume_pass");
        // Refused on every connection: three tries, then the next family.
        assert!(keep_probing(&[Probe::Refused, Probe::Refused]));
        assert!(!keep_probing(&[Probe::Refused, Probe::Refused, Probe::Refused]));
        // No answer at all over a family: no more tries over it.
        assert!(!keep_probing(&[Probe::Unreachable]));
    }

    /// KB-0367: a page, or a copy cut short, is told from the first 32 bytes
    /// and the size on offer, before anything is written, and named by host.
    #[test]
    fn a_body_that_is_not_the_archive_is_refused_by_name() {
        // A 7z start header saying 32 + 100 + 20 bytes.
        let mut head = SEVEN_Z_MAGIC.to_vec();
        head.extend_from_slice(&[0, 4, 0, 0, 0, 0]);
        head.extend_from_slice(&100u64.to_le_bytes());
        head.extend_from_slice(&20u64.to_le_bytes());
        head.extend_from_slice(&[0; 4]);
        assert_eq!(seven_z_length(&head), Some(152));
        assert!(check_head("Game - Kryoto.7z", &head, 152, "Mocha").is_ok());
        let short = check_head("Game - Kryoto.7z", &head, 140, "Mocha").unwrap_err();
        assert!(short.starts_with("Mocha's copy of this file is cut short"), "{short}");
        let page = b"<!DOCTYPE html><html><head><title>File removed</title>".to_vec();
        let wrong = check_head("Game - Kryoto.7z", &page, 5_000, "VikingFile").unwrap_err();
        assert!(wrong.starts_with("VikingFile sent a web page"), "{wrong}");
        assert_eq!(looks_like(&[0u8; 32]), "zeros");
        // Not a 7z by name: nothing to read in its head.
        assert!(check_head("Game.zip", &page, 5_000, "Pixeldrain").is_ok());
        assert_eq!(source_of("https://dl.kryo.to/d/abc.sig"), OWN_HOST);
        // Our own host is named, and offered a retry and the mirrors; a
        // mirror is told to take another one, or our own copy.
        assert!(web_page_sent(OWN_HOST).starts_with("Kryoto's file host (dl.kryo.to) sent a web page"));
        assert!(web_page_sent(OWN_HOST).contains("one of the game's mirrors"));
        assert!(!web_page_sent(OWN_HOST).contains("Kryoto's own copy"));
        assert!(web_page_sent("VikingFile").ends_with("Take another mirror, or Kryoto's own copy."));
    }

    /// Which page came instead of the file, and from where (2026-12-05: twelve
    /// failures said only "a web page").
    #[test]
    fn a_page_in_place_of_the_file_is_named() {
        let page = b"<!doctype html><html><head><meta charset=utf-8><TITLE>\n  Access  denied &amp; blocked\n</TITLE></head>";
        assert_eq!(page_title(page).as_deref(), Some("Access denied & blocked"));
        assert_eq!(page_title(b"<html><body>no title</body></html>"), None);
        assert_eq!(page_title(b"<title></title>"), None);
        assert_eq!(page_title(format!("<title>{}</title>", "x".repeat(200)).as_bytes()).map(|t| t.len()), Some(80));
        assert_eq!(
            web_page_named(OWN_HOST, Some("Site blocked"), "block.isp.example"),
            "Kryoto's file host (dl.kryo.to) sent a web page instead of the file (\"Site blocked\", from block.isp.example). Retry in a few minutes, or download it from one of the game's mirrors on its page."
        );
        assert!(web_page_named(OWN_HOST, Some("This link was made for another network - Kryoto"), "dl.kryo.to")
            .contains("instead of the file (\"This link was made for another network - Kryoto\")."));
        assert!(web_page_named("FileDitch", None, "fileditch.com").starts_with("FileDitch sent a web page instead of the file. "));
        assert_eq!(web_page_named(OWN_HOST, None, "dl.kryo.to"), web_page_sent(OWN_HOST));
    }

    /// A page or a JSON message where the file should be is told by its type,
    /// or by its first bytes when it came with an archive's type or none.
    #[test]
    fn a_page_or_a_message_is_not_the_file() {
        let timeout = br#"{"error":"storage_timeout"}"#;
        let mut seven_z = SEVEN_Z_MAGIC.to_vec();
        seven_z.extend_from_slice(&[0; 26]);
        assert_eq!(not_the_file(Some("text/html; charset=utf-8"), &[]), Some(NotTheFile::Page));
        assert_eq!(not_the_file(Some(" Text/HTML"), &[]), Some(NotTheFile::Page));
        assert_eq!(not_the_file(Some("application/json"), &[]), Some(NotTheFile::Json(None)));
        assert_eq!(not_the_file(Some("application/problem+json; charset=utf-8"), timeout), Some(NotTheFile::Json(Some("storage_timeout".into()))));
        // A 200 sent as an archive, or with no type, that starts as a message.
        assert_eq!(not_the_file(Some("application/octet-stream"), timeout), Some(NotTheFile::Json(Some("storage_timeout".into()))));
        assert_eq!(not_the_file(None, b"  {\"oops\": 1}"), Some(NotTheFile::Json(None)));
        assert_eq!(not_the_file(None, b"<!DOCTYPE html><html>"), Some(NotTheFile::Page));
        // The file itself, and a range from the middle of it (no head to read).
        assert_eq!(not_the_file(Some("application/x-7z-compressed"), &seven_z), None);
        assert_eq!(not_the_file(Some("application/octet-stream"), b"PK\x03\x04rest"), None);
        assert_eq!(not_the_file(Some("application/octet-stream"), &[]), None);
        assert_eq!(not_the_file(None, &[]), None);
        assert_eq!(json_error(timeout).as_deref(), Some("storage_timeout"));
        assert_eq!(json_error(b"{\"error\":"), None);
    }

    /// dl.kryo.to's `{"error":"storage_timeout"}` (report 4): our own host
    /// failing is tried again, and then its mirrors, in words that say so;
    /// a mirror's message is final, as its page is.
    #[test]
    fn our_host_timing_out_is_said_and_tried_again() {
        let ours = refuse_answer(NotTheFile::Json(Some("storage_timeout".into())), OWN_HOST);
        assert!(matches!(&ours, Transfer::Retry(e) if e == "Kryoto's file host timed out (storage_timeout)"));
        assert!(matches!(refuse_answer(NotTheFile::Json(None), OWN_HOST), Transfer::Retry(e) if e == "Kryoto's file host had a problem (no reason given)"));
        let mirror = refuse_answer(NotTheFile::Json(Some("not_found".into())), "Pixeldrain");
        assert!(matches!(&mirror, Transfer::Fatal(e) if e == "Pixeldrain sent a message instead of the file (not_found). Take another mirror, or Kryoto's own copy."));
        assert!(matches!(refuse_answer(NotTheFile::Json(None), "Pixeldrain"), Transfer::Fatal(e) if e.starts_with("Pixeldrain sent a message instead of the file. ")));
        assert!(matches!(refuse_answer(NotTheFile::Page, OWN_HOST), Transfer::Fatal(e) if e == web_page_sent(OWN_HOST)));
        assert_eq!(own_host_trouble("internal"), "Kryoto's file host had a problem (internal)");

        let timed_out = own_host_trouble("storage_timeout");
        assert_eq!(retry_notice(&timed_out, 8), "Kryoto's file host timed out (storage_timeout). Trying again in 8 s.");
        assert_eq!(retry_notice("the server answered 503", 8), "Connection lost. Trying again in 8 s.");
        assert_eq!(
            kept_failing(&timed_out),
            "Kryoto's file host timed out (storage_timeout) on every try. Retry in a few minutes, or download it from one of the game's mirrors on its page."
        );
        assert_eq!(kept_failing("timed out"), "The connection kept dropping (timed out). Resume to try again.");
    }

    /// Plan 05: a finished or cancelled row drops its ranges; one that can
    /// still resume keeps them. Cancel pressed on a running row is not tidied
    /// up yet (bytes still counted): its ranges stay until it is.
    #[test]
    fn only_rows_that_can_resume_keep_their_ranges() {
        for (status, received, kept) in [
            (Status::Installed, 1 << 30, false),
            (Status::Canceled, 0, false),
            (Status::Canceled, 1 << 20, true),
            (Status::Failed, 1 << 20, true),
            (Status::Paused, 1 << 20, true),
            (Status::Downloading, 1 << 20, true),
        ] {
            let mut d = Download { status, received, segments: split(1 << 30, 4), ..Default::default() };
            forget_ranges(&mut d);
            assert_eq!(!d.segments.is_empty(), kept, "{status:?} with {received} received");
        }
    }

    /// Our host failing on its very first answer leaves no size and nothing
    /// on disk: a mirror can still start the download from zero, at the size
    /// kryo.to lists, never at whatever size the mirror has.
    #[test]
    fn a_mirror_takes_over_from_zero_when_nothing_came() {
        assert_eq!(takeover_size(Some(5_000), 1_000, Some(9)), Ok(5_000));
        assert_eq!(takeover_size(Some(5_000), 0, None), Ok(5_000));
        assert_eq!(takeover_size(None, 0, Some(4_000)), Ok(4_000));
        assert!(takeover_size(None, 0, None).is_err());
        assert!(takeover_size(None, 1_000, Some(4_000)).is_err());
    }

    /// The size a mirror must match from zero: the build's file of this name,
    /// else its only file. Two files and none of this name say nothing.
    #[test]
    fn the_listed_size_is_the_builds_file() {
        let listing = serde_json::json!({ "releases": [
            { "version": "1.1", "primary": true, "hashes": [
                { "name": "Game - Kryoto.7z", "sha256": "a".repeat(64), "bytes": 300u64 },
                { "name": "Game - Kryoto.part2.rar", "sha256": "b".repeat(64), "bytes": 100u64 },
            ] },
            { "version": "1.0", "hashes": [{ "name": "Old.7z", "sha256": "c".repeat(64), "bytes": 200u64 }] },
        ] });
        assert_eq!(listed_size(&listing, None, Some("Game - Kryoto.7z")), Some(300));
        assert_eq!(listed_size(&listing, None, Some("other.7z")), None);
        assert_eq!(listed_size(&listing, None, None), None);
        assert_eq!(listed_size(&listing, Some("1.0"), Some("renamed.7z")), Some(200));
        assert_eq!(listed_size(&serde_json::json!({}), None, Some("Game - Kryoto.7z")), None);
    }

    /// KB-0117: the mirrors that can carry on a download our server keeps
    /// cutting are the ones listed for its build, that Kryoto downloads from.
    #[test]
    fn the_mirrors_of_the_build_are_the_ones_asked_to_take_over() {
        let listing = serde_json::json!({ "releases": [
            { "version": "1.1", "primary": true, "links": [
                { "url": "/api/download/v/9" },
                { "url": "https://pixeldrain.com/u/abc" },
                { "url": "https://example.com/file" },
            ] },
            { "version": "1.0", "links": [{ "url": "https://pixeldrain.com/u/old" }] },
        ] });
        assert_eq!(mirror_pages(&listing, None), ["https://pixeldrain.com/u/abc"]);
        assert_eq!(mirror_pages(&listing, Some("1.0")), ["https://pixeldrain.com/u/old"]);
        assert!(mirror_pages(&serde_json::json!({}), None).is_empty());
    }

    /// Suggestion #110: our own copy is one of the sources a failed mirror can
    /// hand on to, unless the build has none (archived: mirrors only).
    #[test]
    fn the_build_has_our_copy_unless_it_is_archived() {
        let listing = serde_json::json!({ "releases": [
            { "version": "1.1", "primary": true, "links": [{ "url": "/api/download/v/9" }, { "url": "https://gofile.io/d/x" }] },
            { "version": "1.0", "archived": true, "links": [{ "url": "/api/download/v/8" }] },
            { "version": "0.9", "links": [{ "url": "https://pixeldrain.com/u/old" }] },
        ] });
        assert!(has_own_copy(&listing, None));
        assert!(!has_own_copy(&listing, Some("1.0")));
        assert!(!has_own_copy(&listing, Some("0.9")));
        assert!(!has_own_copy(&serde_json::json!({}), None));
    }

    /// Suggestion #110: a failed mirror goes on to the next source in the
    /// player's order that the build has, then our own copy; never back to
    /// one that failed, and nowhere when no order is set (as before).
    #[test]
    fn a_failed_mirror_hands_on_down_the_players_order() {
        let order: Vec<String> = ["Gofile", "Pixeldrain", "kryoto", "VikingFile"].map(String::from).into();
        let has = ["Pixeldrain", "Gofile", "VikingFile"];
        let next = |failed: &str, has: &[&str], ours: bool, tried: &[&str]| {
            let tried: Vec<String> = tried.iter().map(|t| t.to_string()).collect();
            next_source(&order, failed, has, ours, &tried)
        };
        assert_eq!(next("Gofile", &has, true, &["Gofile"]).as_deref(), Some("Pixeldrain"));
        assert_eq!(next("Pixeldrain", &has, true, &["Gofile", "Pixeldrain"]).as_deref(), Some("kryoto"));
        // A host the build lacks is passed over; the name's case does not matter.
        assert_eq!(next("gofile", &["Gofile", "VikingFile"], true, &[]).as_deref(), Some("kryoto"));
        // No copy of ours (an archived build): the mirror after it.
        assert_eq!(next("Pixeldrain", &has, false, &["Pixeldrain"]).as_deref(), Some("VikingFile"));
        // The last one in the order failed: our copy, as the fallback.
        assert_eq!(next("VikingFile", &has, true, &["Gofile", "VikingFile"]).as_deref(), Some("kryoto"));
        // A host picked by hand that the order leaves out: from the top.
        assert_eq!(next("Buzzheavier", &has, true, &[]).as_deref(), Some("Gofile"));
        // Our copy cut the download and a mirror took over (it counts as
        // failed then), and that mirror failed too: the next mirror, never
        // our copy again, so a row cannot go round the two for ever.
        assert_eq!(next("Gofile", &has, true, &["kryoto", "Gofile"]).as_deref(), Some("Pixeldrain"));
        assert_eq!(next("VikingFile", &has, true, &["kryoto", "Gofile", "Pixeldrain", "VikingFile"]), None);
        // Everything tried: the failure stands.
        assert_eq!(next("VikingFile", &has, false, &["VikingFile"]), None);
        assert_eq!(next_source(&[], "Gofile", &has, true, &[]), None);
    }

    /// A row handed on goes only to a mirror that opens no page: a page
    /// host's check window would pop up over whatever the player is doing.
    #[test]
    fn a_failed_mirror_is_handed_on_only_to_hosts_that_open_no_page() {
        let pages = ["https://1fichier.com/?abc", "https://pixeldrain.com/u/abcd1234", "https://mega.nz/file/abc", "https://filez.stream/Ab12Cd34#AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "https://gofile.io/d/dc1V9W"]
            .map(String::from)
            .to_vec();
        let hosts: Vec<String> = hand_on_pages(pages).into_iter().map(|(h, _)| h).collect();
        assert_eq!(hosts, ["Pixeldrain", "Gofile"]);
        let order: Vec<String> = ["1fichier", "Pixeldrain", "Gofile"].map(String::from).into();
        let has: Vec<&str> = hosts.iter().map(String::as_str).collect();
        // 1fichier is first in the order, but wants its page: never the next one.
        assert_eq!(next_source(&order, "Buzzheavier", &has, false, &[]).as_deref(), Some("Pixeldrain"));
    }

    /// Suggestion #110: when our own server keeps cutting a download, the
    /// mirrors are asked in the player's order, and never one that failed.
    #[test]
    fn our_copy_is_carried_on_from_mirrors_in_the_players_order() {
        let pages = || ["https://pixeldrain.com/u/a", "https://buzzheavier.com/b", "https://gofile.io/d/c"].map(String::from).to_vec();
        let order: Vec<String> = ["kryoto", "Gofile", "Pixeldrain"].map(String::from).into();
        assert_eq!(pages_in_order(pages(), &order, &[]), ["https://gofile.io/d/c", "https://pixeldrain.com/u/a", "https://buzzheavier.com/b"]);
        assert_eq!(pages_in_order(pages(), &order, &["gofile".into()]), ["https://pixeldrain.com/u/a", "https://buzzheavier.com/b"]);
        // No order: kryo.to's, as before.
        assert_eq!(pages_in_order(pages(), &[], &["kryoto".into()]), pages());
    }

    /// Suggestion #110: a mirror's failure is handed on when its copy is gone
    /// for good, or when none of the file is here yet. Part of a file is never
    /// thrown away for a timeout or a refusal that a Retry may get past.
    #[test]
    fn a_filez_refusal_at_the_start_moves_on_and_later_ones_keep_the_bytes() {
        // KB-0411: nothing or very little here: the next mirror, for everyone.
        assert_eq!(filez_refusal_step(0, 0), FilezRefusal::HandOn);
        assert_eq!(filez_refusal_step(FILEZ_LITTLE - 1, 0), FilezRefusal::HandOn);
        // A real amount here: kept, asked again after 30, 60, 120 s, then the player chooses.
        assert_eq!(filez_refusal_step(FILEZ_LITTLE, 0), FilezRefusal::Wait(30));
        assert_eq!(filez_refusal_step(5 << 30, 1), FilezRefusal::Wait(60));
        assert_eq!(filez_refusal_step(5 << 30, 2), FilezRefusal::Wait(120));
        assert_eq!(filez_refusal_step(5 << 30, 3), FilezRefusal::Ask);
        let refused = "filez.stream refused the download twice (it answered 403). Its check is tied to the network that passed it: press Retry, or take another mirror.";
        assert!(refused_early(refused, 4 << 20));
        assert!(!refused_early(refused, FILEZ_LITTLE));
        assert!(worth_handing_on(refused, false, 4 << 20));
    }

    #[test]
    fn only_a_failing_source_is_handed_on() {
        let fatal = |code| match check_status(code) {
            Err(Transfer::Fatal(e)) => e,
            _ => String::new(),
        };
        let filez_refused = "filez.stream refused the download twice (it answered 403). Its check is tied to the network that passed it: press Retry, or take another mirror.";
        for gone in [fatal(404), fatal(451), web_page_sent("VikingFile"), check_head("x.7z", &[0u8; 32], 10, "Gofile").unwrap_err(), "The file is gone from filez.stream. Take another mirror.".into()] {
            assert!(worth_handing_on(&gone, false, 30 << 30), "{gone}");
        }
        // KB-0412: Gofile refusing guests is for good, whatever is here.
        assert!(worth_handing_on(&format!("Gofile: {}", crate::resolvers::gofile::NOT_FOR_GUESTS), false, 0));
        // Gofile out of guest sessions for this network: moves on only with nothing here yet.
        assert!(worth_handing_on(&format!("Gofile: {}", crate::resolvers::gofile::NO_GUEST), false, 0));
        assert!(!worth_handing_on(&format!("Gofile: {}", crate::resolvers::gofile::NO_GUEST), false, 5 << 30));
        assert!(worth_handing_on("could not solve the page", true, 0));
        assert!(worth_handing_on(&refused_text(403, true), false, 0));
        assert!(worth_handing_on(filez_refused, false, 0));
        // 30 GB here: the error stands, and Retry carries on.
        assert!(!worth_handing_on("the page timed out", true, 30 << 30));
        assert!(!worth_handing_on(&refused_text(403, true), false, 30 << 30));
        assert!(!worth_handing_on(filez_refused, false, 30 << 30));
        assert!(!worth_handing_on("Writing the download failed: the disk is full", false, 0));
        assert!(!worth_handing_on("The connection kept dropping (the server answered 503). Resume to try again.", false, 0));
    }

    /// What the log says when a link never passes, without an address in it.
    #[test]
    fn the_log_says_how_the_networks_differ() {
        let v4 = |s: &str| Some(network_of(s.parse().unwrap()));
        assert_eq!(network_of("203.0.113.9".parse().unwrap()), "203.0.113.0/24");
        assert_eq!(network_of("2001:db8:0:1:2::3".parse().unwrap()), "2001:db8:0:1::/64");
        assert_eq!(network_verdict(v4("203.0.113.9"), v4("203.0.113.200"), v4("203.0.113.1")), "the same network");
        assert_eq!(network_verdict(v4("203.0.113.9"), v4("198.51.100.1"), v4("203.0.113.1")), "the network changes between connections");
        assert!(network_verdict(v4("203.0.113.9"), v4("203.0.113.9"), v4("198.51.100.1")).starts_with("kryo.to and its download server"));
        assert_eq!(network_verdict(None, None, None), "could not tell");
    }

    /// A refused link tells a signed-out player to sign in (the app can then
    /// mint over its own connection) instead of opening the page again.
    #[test]
    fn a_refused_link_says_what_gets_past_it() {
        assert!(refused_own_text(403, false).contains("Sign in"));
        assert!(!refused_own_text(403, true).contains("Sign in"));
        assert!(refused_own_text(403, true).contains("mirror"));
        assert!(refused_own_text(410, false).contains("expired"));
        assert!(!refused_own_text(403, false).contains("page is open"));
    }

    #[test]
    fn names_are_safe_folder_names() {
        assert_eq!(safe_name("Half-Life: Alyx?"), "Half-Life Alyx");
        assert_eq!(safe_name("..\\..\\x"), "x");
        assert_eq!(safe_name("   "), "Game");
    }

    /// A second mirror of one release sends the same file name. It used to
    /// truncate the first row's archive, and Cancel on the first deleted it.
    #[test]
    fn a_second_download_of_the_same_file_gets_its_own_archive() {
        // A folder that is not there, so no installed row's archive is found.
        let dir = &std::env::temp_dir().join(format!("kryoto-claim-none-{}", std::process::id()));
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let row = |id: &str, status: Status, path: &str| Download { id: id.into(), status, archive_path: path.into(), ..Default::default() };
        let new = row("b", Status::Queued, "");
        let idle: &[String] = &[];
        for status in [Status::Failed, Status::Paused, Status::Downloading] {
            let list = [row("a", status, &at("X.7z")), new.clone()];
            assert_eq!(claim_archive_path(&list, idle, "b", dir, "X.7z"), dir.join("X (2).7z"), "{status:?}");
            assert!(archive_shared(&list, idle, "b", &at("X.7z")));
        }
        // Finished with, or its archive already gone: free to take.
        for status in [Status::Installed, Status::Canceled] {
            let list = [row("a", status, &at("X.7z")), new.clone()];
            assert_eq!(claim_archive_path(&list, idle, "b", dir, "X.7z"), dir.join("X.7z"), "{status:?}");
            assert!(!archive_shared(&list, idle, "b", &at("X.7z")));
        }
        // Cancelled, but its task still has the file open until it stops.
        let list = [row("a", Status::Canceled, &at("X.7z")), new.clone()];
        assert_eq!(claim_archive_path(&list, &["a".to_string()], "b", dir, "X.7z"), dir.join("X (2).7z"));
        // The player's own file is theirs whatever its row says.
        let mut theirs = row("a", Status::Installed, &at("X.7z"));
        theirs.from_file = true;
        assert_eq!(claim_archive_path(&[theirs, new.clone()], idle, "b", dir, "X.7z"), dir.join("X (2).7z"));
        // Its own path is no other row's, and an empty path is nobody's.
        let list = [row("b", Status::Failed, &at("X.7z"))];
        assert_eq!(claim_archive_path(&list, idle, "b", dir, "X.7z"), dir.join("X.7z"));
        assert!(!archive_shared(&[row("a", Status::Failed, "")], idle, "b", ""));
        let list = [row("a", Status::Failed, &at("X.7z")), row("c", Status::Paused, &at("X (2).7z")), new.clone()];
        assert_eq!(claim_archive_path(&list, idle, "b", dir, "X.7z"), dir.join("X (3).7z"));
        assert_eq!(claim_archive_path(&[row("a", Status::Failed, &at("Game")), new.clone()], idle, "b", dir, "Game"), dir.join("Game (2)"));
        // A row that got `X (2).7z` keeps it when it starts over after the first is gone.
        let list = [row("b", Status::Downloading, &at("X (2).7z"))];
        assert_eq!(claim_archive_path(&list, idle, "b", dir, "X.7z"), dir.join("X (2).7z"));
    }

    #[test]
    fn a_numbered_archive_keeps_its_kind_and_volume() {
        assert_eq!(numbered_name("X.7z", 2), "X (2).7z");
        assert_eq!(numbered_name("Game.7z.001", 2), "Game (2).7z.001");
        assert_eq!(numbered_name("Game.001", 3), "Game (3).001");
        assert_eq!(numbered_name("Game v1.2.zip", 2), "Game v1.2 (2).zip");
        assert_eq!(numbered_name("Game", 2), "Game (2)");
        assert_eq!(numbered_name(".7z", 2), ".7z (2)");
    }

    /// An installed game's archive kept on disk is what Get the files back
    /// reads, so a new download of the same file does not write over it.
    #[test]
    fn a_kept_archive_of_an_installed_game_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("kryoto-claim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let kept = dir.join("X.7z");
        std::fs::write(&kept, b"7z").unwrap();
        let installed = Download { id: "a".into(), status: Status::Installed, archive_path: kept.to_string_lossy().into_owned(), ..Default::default() };
        let list = [installed, Download { id: "b".into(), status: Status::Queued, ..Default::default() }];
        assert_eq!(claim_archive_path(&list, &[], "b", &dir, "X.7z"), dir.join("X (2).7z"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With archive deletion off, a new download of a game gets `X (2).7z`
    /// beside the archive the last install kept: once it is installed, the
    /// old one is replaced and goes, never one an add-on, the player or
    /// another download still has.
    #[test]
    fn the_archive_an_install_replaces_goes_once_it_is_in_place() {
        let dir = std::env::temp_dir().join(format!("kryoto-superseded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |name: &str| {
            let p = dir.join(name);
            std::fs::write(&p, b"7z").unwrap();
            p.to_string_lossy().into_owned()
        };
        let installed = |id: &str, game: &str, path: &str| Download {
            id: id.into(),
            status: Status::Installed,
            game_id: Some(game.into()),
            file_name: "X.7z".into(),
            archive_path: path.into(),
            ..Default::default()
        };
        let (old, new) = (at("X.7z"), at("X (2).7z"));
        let list = [installed("a", "g", &old), installed("b", "g", &new)];
        assert_eq!(superseded_archives(&list, &[], "b", "g"), std::slice::from_ref(&old));
        // The same file again (deletion was on, or it was reused): nothing goes.
        assert!(superseded_archives(&[installed("a", "g", &new), installed("b", "g", &new)], &[], "b", "g").is_empty());
        // Another game's archive, an add-on's, the player's own file: kept.
        assert!(superseded_archives(&[installed("a", "h", &old), installed("b", "g", &new)], &[], "b", "g").is_empty());
        let mut addon = installed("a", "g", &old);
        addon.addon = Some("DLC: Firebird".into());
        assert!(superseded_archives(&[addon, installed("b", "g", &new)], &[], "b", "g").is_empty());
        let mut theirs = installed("a", "g", &old);
        theirs.from_file = true;
        assert!(superseded_archives(&[theirs, installed("b", "g", &new)], &[], "b", "g").is_empty());
        // A download going into that same file still needs it.
        let going = Download { id: "c".into(), status: Status::Downloading, archive_path: old.clone(), ..Default::default() };
        assert!(superseded_archives(&[installed("a", "g", &old), going, installed("b", "g", &new)], &[], "b", "g").is_empty());
        // An older build under another name: the player's to keep.
        let mut older = installed("a", "g", &at("X v1.0.7z"));
        older.file_name = "X v1.0.7z".into();
        assert!(superseded_archives(&[older, installed("b", "g", &new)], &[], "b", "g").is_empty());
        // Two older rows of the game on one file: it goes once.
        assert_eq!(superseded_archives(&[installed("a", "g", &old), installed("c", "g", &old), installed("b", "g", &new)], &[], "b", "g"), std::slice::from_ref(&old));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_crawling_download_gets_new_connections_and_a_slow_line_does_not() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + std::time::Duration::from_secs(s);
        let mb = 1024 * 1024;
        let left = 2_000 * mb;
        // Fast, then an eighth of that and less for 40 s: time for new ones.
        let mut w = SlowWatch::new(t0);
        assert!(!w.note(at(5), 20 * mb, left), "warming up");
        assert!(!w.note(at(25), 20 * mb, left));
        assert!(!w.note(at(30), mb, left));
        assert!(!w.note(at(60), mb, left));
        assert!(w.note(at(71), mb, left));
        // A dip that recovers starts the clock again.
        let mut w = SlowWatch::new(t0);
        w.note(at(25), 20 * mb, left);
        w.note(at(30), mb, left);
        w.note(at(50), 10 * mb, left);
        assert!(!w.note(at(75), mb, left));
        // A line that was never fast, and a download nearly done, are left alone.
        let mut w = SlowWatch::new(t0);
        w.note(at(25), 600 * 1024, left);
        assert!(!w.note(at(100), 50 * 1024, left));
        let mut w = SlowWatch::new(t0);
        w.note(at(25), 20 * mb, left);
        w.note(at(30), mb, 10 * mb);
        assert!(!w.note(at(100), mb, 10 * mb));
    }

    #[test]
    fn a_replaced_upload_of_the_same_build_is_an_update() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let json = serde_json::json!({
            "hashes": [{ "name": "Game - Kryoto.7z", "sha256": b }],
            "releases": [
                { "version": "1.0", "primary": true, "hashes": [{ "name": "Game - Kryoto.7z", "sha256": b }] },
                { "version": "0.9", "primary": false, "hashes": [{ "name": "Game - Kryoto.7z", "sha256": a }] }
            ]
        });
        assert!(replaced(&json, Some(&a), None), "the current file is another one");
        assert!(!replaced(&json, Some(&b), None), "the same file");
        assert!(!replaced(&json, Some(&a), Some("0.9")), "the older build asked for is that file");
        assert!(!replaced(&json, None, None), "an install from before hashes were kept");
        let none = serde_json::json!({ "releases": [{ "version": "", "primary": true, "hashes": [] }] });
        assert!(!replaced(&none, Some(&a), None), "no hash to compare with");
        let games = vec![LibraryGame { slug: Some("g".into()), version: Some("1.0".into()), build_sha: Some(a.clone()), ..Default::default() }];
        let mut d = Download { slug: Some("g".into()), meta: CatalogMeta { version: Some("1.0".into()), ..Default::default() }, ..Default::default() };
        assert!(installed_build_in(&games, &d).is_some());
        d.sha256 = Some(b.clone());
        assert!(installed_build_in(&games, &d).is_none(), "fetched, and it is another file");
        // "Game v1.0 - kryoto.7z" from the player's own file: no hash, and the
        // same number as kryo.to's build, which is still an update.
        let own = vec![LibraryGame { slug: Some("g".into()), version: Some("1.0".into()), unverified: true, ..Default::default() }];
        d.sha256 = None;
        assert!(installed_build_in(&own, &d).is_none(), "the player's own file is never kryo.to's");
    }

    #[test]
    fn new_install_folders_are_plain_letters() {
        assert_eq!(plain_name("Baldur’s Gate 3", None), "Baldur's Gate 3");
        assert_eq!(plain_name("Ōkami HD", None), "Okami HD");
        assert_eq!(plain_name("Pokémon™ Legends – Z-A", None), "Pokemon Legends - Z-A");
        assert_eq!(plain_name("Mörkö: Straße… 2", None), "Morko Strasse... 2");
        assert_eq!(plain_name("Ștefan și Țara", None), "Stefan si Tara");
        assert_eq!(plain_name("ドラゴンクエスト", Some("dragon-quest")), "dragon-quest");
        assert_eq!(plain_name("ドラゴンクエスト", None), "Game");
        assert_eq!(plain_name("Half-Life: Alyx?", None), "Half-Life Alyx");
    }

    /// A cancelled or failed unpack throws away only its own staging folder.
    #[test]
    fn only_a_staging_folder_is_thrown_away() {
        assert!(is_staging(Path::new("D:/Kryoto Games/.Hades.installing")));
        for not in ["D:/Kryoto Games", "D:/", "D:/Games/Hades", "D:/Games/.installing", "D:/Games/Hades.installing"] {
            assert!(!is_staging(Path::new(not)), "{not}");
        }
    }

    #[test]
    fn only_kryoto_downloads_are_taken_over() {
        let settings = crate::settings::Settings::default();
        assert!(is_ours(&"https://dl.kryo.to/d/abc".parse().unwrap(), &settings));
        assert!(is_ours(&"https://kryo.to/api/download/v/1".parse().unwrap(), &settings));
        assert!(!is_ours(&"https://evil-kryo.to/x".parse().unwrap(), &settings));
        assert!(!is_ours(&"http://dl.kryo.to/d/abc".parse().unwrap(), &settings));
        assert!(!is_ours(&"https://vikingfile.com/f/x".parse().unwrap(), &settings));
        let local = crate::settings::Settings { catalog_endpoint: "http://localhost:3000".into(), ..Default::default() };
        assert!(is_ours(&"http://localhost:3000/api/download/v/1".parse().unwrap(), &local));
        assert!(!is_ours(&"http://localhost:3001/api/download/v/1".parse().unwrap(), &local));
    }

    #[test]
    fn archive_entries_cannot_escape() {
        let d = Path::new("/lib/Game");
        assert!(safe_join(d, "../../evil.dll").is_none());
        assert!(safe_join(d, "bin/ok.dll").is_some());
    }

    #[test]
    fn meta_reads_the_game_api() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"title":"Captain Hardcore","steam_appid":"1190600","cover_vertical":"https://x/v.jpg",
               "game_executable_path":"Captain Hardcore.exe","game_executable_args":null,"source":"Steam (DRM-free)",
               "version":"b123","download_size_bytes":1234,
               "game_launch_options":{"available":[
                 {"type":"vr","oslist":"windows","arguments":"","executable":"Captain Hardcore.exe","workingdir":"","description":""},
                 {"type":"default","oslist":"windows","arguments":"-nohmd","executable":"Captain Hardcore.exe","workingdir":"","description":"Captain Hardcore Desktop Mode"},
                 {"oslist":"macos","arguments":"","executable":"x.app","workingdir":"","description":""}]}}"#,
        )
        .unwrap();
        let m = meta_from_json(&json);
        assert_eq!(m.entries.len(), 2, "the macOS entry is dropped");
        assert_eq!(m.entries[1].arguments, "-nohmd");
        assert_eq!(m.entries[0].kind, "vr");
        assert_eq!(m.size_bytes, Some(1234));
        assert!(m.hero.unwrap().contains("1190600/library_hero"));
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kryoto-desktop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A stand-in for the HatchZip command line that prints `said` on its
    /// error output and exits with `code`, whatever it is asked.
    fn fake_hatchzip(dir: &Path, said: &str, code: u8) -> PathBuf {
        #[cfg(windows)]
        {
            let tool = dir.join("hatchzip.cmd");
            std::fs::write(&tool, format!("@echo off\r\necho error: {said} 1>&2\r\nexit /b {code}\r\n")).unwrap();
            tool
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let tool = dir.join("hatchzip");
            std::fs::write(&tool, format!("#!/bin/sh\necho \"error: {said}\" >&2\nexit {code}\n")).unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
            tool
        }
    }

    /// KB-0338, Forza Horizon 6 on 0.3.11: HatchZip's `check` refuses the
    /// archive for `forzahorizon6.exe:4` (an NTFS stream) before anything
    /// changes. 7-Zip takes over with the archive whole; it used to stop on
    /// "HatchZip could not unpack it ... Press Retry", and Retry asked the
    /// same check again.
    #[test]
    fn an_archive_hatchzip_refuses_is_unpacked_with_7zip_instead() {
        let dir = scratch("hz-refused");
        let archive = dir.join("FH6 - Kryoto.7z");
        std::fs::write(&archive, b"0123456789").unwrap();
        let said = "'FH6/Forza Horizon 6/forzahorizon6.exe:4' would be written outside the destination folder; extraction refused";
        let stop = AtomicU8::new(RUN);
        for code in [1, 4] {
            let tool = fake_hatchzip(&dir, said, code);
            let got = extract_in_place(&tool, &archive, &dir.join("staging"), &dir, "Forza Horizon 6", 20, None, None, None, false, &|| false, &|_, _| {}, &stop);
            assert!(matches!(got, Ok(None)), "exit {code}: {got:?}");
            assert_eq!(std::fs::read(&archive).unwrap(), b"0123456789", "the archive is kept for 7-Zip");
        }
        // HatchZip v0.1.14 Windows refusal wording also falls back to 7-Zip with the archive kept.
        let win14 = "'forzahorizon6.exe:4' cannot be created at this location: it contains a character that Windows does not allow in names. The archive was not modified";
        let tool = fake_hatchzip(&dir, win14, 1);
        let got = extract_in_place(&tool, &archive, &dir.join("staging"), &dir, "Forza Horizon 6", 20, None, None, None, false, &|| false, &|_, _| {}, &stop);
        assert!(matches!(got, Ok(None)), "v0.1.14 refusal: {got:?}");
        assert_eq!(std::fs::read(&archive).unwrap(), b"0123456789");
        // Anything else from the check is still said as it is.
        let tool = fake_hatchzip(&dir, "something else went wrong", 1);
        let got = extract_in_place(&tool, &archive, &dir.join("staging"), &dir, "Forza Horizon 6", 20, None, None, None, false, &|| false, &|_, _| {}, &stop);
        assert!(got.as_ref().is_err_and(|e| e.starts_with("HatchZip could not unpack it")), "{got:?}");
        // Truncated .7z failing `check` with exit 1 (`not a readable 7z archive`)
        // deletes the corrupt archive and returns HATCHZIP_UNREADABLE instead of looping on Retry.
        let tool = fake_hatchzip(&dir, "not a readable 7z archive: Other(\"next header offset out of range\")", 1);
        let got = extract_in_place(&tool, &archive, &dir.join("staging"), &dir, "Forza Horizon 6", 20, None, None, None, false, &|| false, &|_, _| {}, &stop);
        assert_eq!(got.as_ref().err().map(String::as_str), Some(HATCHZIP_UNREADABLE));
        assert!(!archive.exists(), "truncated archive must be deleted so Retry re-downloads");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A stand-in for HatchZip that fails with `said` the first time, and
    /// exits with `then` every time after (the run one block at a time).
    fn fake_hatchzip_then(dir: &Path, said: &str, then: u8) -> PathBuf {
        #[cfg(windows)]
        {
            let tool = dir.join("hatchzip.cmd");
            std::fs::write(&tool, format!("@echo off\r\nif exist \"%~dp0ran\" exit /b {then}\r\necho.>\"%~dp0ran\"\r\necho error: {said} 1>&2\r\nexit /b 1\r\n")).unwrap();
            tool
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let tool = dir.join("hatchzip");
            std::fs::write(&tool, format!("#!/bin/sh\nhere=$(dirname \"$0\")\nif [ -f \"$here/ran\" ]; then exit {then}; fi\n: > \"$here/ran\"\necho \"error: {said}\" >&2\nexit 1\n")).unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
            tool
        }
    }

    /// Red Dead Redemption 2, 117 GB: out of memory part way, the unpack
    /// carries on one block at a time, which takes hours. A Pause, a quit or
    /// a full drive in that run used to throw away the archive, its place and
    /// what was unpacked, and the whole game was downloaded again.
    #[test]
    fn a_pause_while_carrying_on_one_block_at_a_time_keeps_everything() {
        let stop = AtomicU8::new(RUN);
        for (code, name) in [(130u8, "paused"), (3, "full")] {
            let dir = scratch(&format!("hz-retry-{name}"));
            let archive = dir.join("RDR2 - Kryoto.7z");
            std::fs::write(&archive, b"0123456789").unwrap();
            let place = dir.join("RDR2 - Kryoto.7z.hatchzip");
            std::fs::write(&place, b"x").unwrap();
            let staging = dir.join("staging");
            std::fs::create_dir_all(&staging).unwrap();
            std::fs::write(staging.join("unpacked.bin"), b"x").unwrap();
            let tool = fake_hatchzip_then(&dir, "dictionary allocation too large", code);
            let got = extract_in_place(&tool, &archive, &staging, &dir, "Red Dead Redemption 2", 20, None, None, None, true, &|| false, &|_, _| {}, &stop);
            assert!(dir.join("ran").is_file(), "{name}: the first run ran out of memory");
            assert!(got.as_ref().is_err_and(|e| e != HATCHZIP_MEMORY), "{name}: {got:?}");
            if code == 130 {
                assert_eq!(got.as_ref().err().map(String::as_str), Some(STOPPED), "a Pause stays a Pause");
            }
            assert!(archive.is_file() && place.is_file() && staging.join("unpacked.bin").is_file(), "{name}: everything stays to carry on from");
            let _ = std::fs::remove_dir_all(dir);
        }
        // Out of memory even one block at a time: only a fresh copy is left.
        let dir = scratch("hz-retry-memory");
        let archive = dir.join("RDR2 - Kryoto.7z");
        std::fs::write(&archive, b"0123456789").unwrap();
        std::fs::write(dir.join("RDR2 - Kryoto.7z.hatchzip"), b"x").unwrap();
        let tool = fake_hatchzip(&dir, "dictionary allocation too large", 1);
        let got = extract_in_place(&tool, &archive, &dir.join("staging"), &dir, "Red Dead Redemption 2", 20, None, None, None, true, &|| false, &|_, _| {}, &stop);
        assert_eq!(got.as_ref().err().map(String::as_str), Some(HATCHZIP_MEMORY));
        assert!(!archive.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// KB-0606, Dying Light 2: a part of the archive fails its checksum with
    /// 98 of 105 GB out. It is read once more; then, with the game taken off
    /// kryo.to, everything stays, and only a game that can be fetched again
    /// is deleted for Retry.
    #[test]
    fn a_damaged_download_that_cannot_be_fetched_again_is_kept() {
        let said = "extracting 'ph/work/sfx_br.aesp': ChecksumVerificationFailed";
        let stop = AtomicU8::new(RUN);
        for gone in [true, false] {
            let dir = scratch(&format!("hz-gone-{gone}"));
            let archive = dir.join("DL2 - Kryoto.7z");
            let place = dir.join("DL2 - Kryoto.7z.hatchzip");
            let staging = dir.join("staging");
            std::fs::create_dir_all(&staging).unwrap();
            for f in [&archive, &place, &staging.join("unpacked.bin")] {
                std::fs::write(f, b"x").unwrap();
            }
            let tool = fake_hatchzip(&dir, said, 1);
            let got = extract_in_place(&tool, &archive, &staging, &dir, "Dying Light 2", 20, None, None, None, true, &|| gone, &|_, _| {}, &stop);
            let error = got.unwrap_err();
            assert_eq!(archive.is_file() && place.is_file() && staging.join("unpacked.bin").is_file(), gone, "{error}");
            assert_eq!(error == HATCHZIP_UNREADABLE, !gone, "{error}");
            assert!(!gone || (error.contains("taken off kryo.to") && !unpack_whole_after(&error)), "{error}");
            let _ = std::fs::remove_dir_all(dir);
        }
        // Right the second time: the game goes on installing.
        let dir = scratch("hz-second");
        let archive = dir.join("DL2 - Kryoto.7z");
        std::fs::write(&archive, b"x").unwrap();
        std::fs::write(dir.join("DL2 - Kryoto.7z.hatchzip"), b"x").unwrap();
        let tool = fake_hatchzip_then(&dir, said, 0);
        let got = extract_in_place(&tool, &archive, &dir.join("staging"), &dir, "Dying Light 2", 20, None, None, None, true, &|| panic!("not asked"), &|_, _| {}, &stop);
        assert!(matches!(got, Ok(Some(()))), "{got:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_kryo_tos_word_makes_a_game_gone() {
        let own = serde_json::json!({ "releases": [{ "version": "1", "primary": true, "links": [{ "url": "/api/download/v/1" }] }] });
        assert!(!listing_is_empty(&own, None));
        assert!(listing_is_empty(&serde_json::json!({ "releases": [] }), None));
        assert!(!listing_is_empty(&serde_json::json!({ "error": "busy" }), None));
    }

    /// KB-0616: an unpacker that hangs without a word stops on Pause and Cancel.
    #[test]
    fn a_silent_unpacker_stops_when_told() {
        let mut cmd = if cfg!(windows) { std::process::Command::new("ping") } else { std::process::Command::new("sleep") };
        cmd.args(if cfg!(windows) { &["-n", "60", "127.0.0.1"][..] } else { &["60"][..] }).stdout(std::process::Stdio::null());
        let mut child = cmd.spawn().unwrap();
        let stop = AtomicU8::new(RUN);
        let started = Instant::now();
        let mut ticks = 0;
        let ended = wait_or_stop(&mut child, &stop, &mut || {
            ticks += 1;
            if ticks == 3 {
                stop.store(PAUSE, Ordering::SeqCst);
            }
        });
        assert!(ended.is_none() && started.elapsed().as_secs() < 10);
        assert!(child.try_wait().unwrap().is_some(), "it is gone, not left behind");
    }

    /// KB-0296: 7-Zip 23 and newer packs ARM64 programs through its ARM64
    /// filter, which the built-in unpacker refused at that file (Poly Bridge 2
    /// at 85%). The fixture is packed by 7-Zip 24.09: `Game.exe` with
    /// "ARM64 LZMA2", `readme.txt` with plain LZMA2.
    #[test]
    fn the_built_in_unpacker_reads_the_arm64_filter() {
        use sha2::Digest;
        let dir = scratch("7z-arm64");
        let archive = fixture_7z("arm64-filter.7z");
        let seen = std::cell::RefCell::new(Vec::new());
        extract_7z(&archive, &dir, &|done, total| seen.borrow_mut().push((done, total)), &AtomicU8::new(RUN)).unwrap();
        let exe = std::fs::read(dir.join("Game/Game.exe")).unwrap();
        assert_eq!(hex::encode(sha2::Sha256::digest(&exe)), "63eea7d519200eff796f18a515865e8c1e11233a905f5e1e6fffbd757d3b8319");
        assert_eq!(std::fs::read(dir.join("Game/bin/readme.txt")).unwrap(), "Kryoto test game\n".repeat(4).as_bytes());
        let seen = seen.into_inner();
        assert_eq!((seen[0], *seen.last().unwrap()), ((0, Some(25_156)), (25_156, Some(25_156))));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_built_in_unpacker_stops_when_asked() {
        let dir = scratch("7z-stop");
        let got = extract_7z(&fixture_7z("arm64-filter.7z"), &dir, &|_, _| {}, &AtomicU8::new(RUN + 1));
        assert!(got.is_err_and(|e| e.contains(STOPPED)));
        assert_eq!(std::fs::metadata(dir.join("Game/Game.exe")).map(|m| m.len()).unwrap_or(0), 0, "nothing more is written");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Nothing leaves the folder, whichever way a name tries to.
    #[test]
    fn the_built_in_unpacker_stays_in_its_folder() {
        for (i, name) in ["../out.txt", "Game/../../out.txt", "/out.txt"].into_iter().enumerate() {
            let dir = scratch(&format!("7z-escape-{i}"));
            let archive = dir.join("bad.7z");
            let mut w = sevenz_rust::SevenZWriter::create(&archive).unwrap();
            let mut entry = sevenz_rust::SevenZArchiveEntry::new();
            entry.name = name.into();
            w.push_archive_entry(entry, Some(&b"x"[..])).unwrap();
            w.finish().unwrap();
            let got = extract_7z(&archive, &dir.join("in"), &|_, _| {}, &AtomicU8::new(RUN));
            assert!(got.as_ref().is_err_and(|e| e.contains("unsafe path in archive")), "{name}: {got:?}");
            assert!(!dir.join("out.txt").exists() && !Path::new("/out.txt").exists(), "{name}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// kryo.to's archives have no password; one that does is refused, never
    /// unpacked into garbage.
    #[test]
    fn the_built_in_unpacker_refuses_a_password() {
        let dir = scratch("7z-password");
        let got = extract_7z(&fixture_7z("password.7z"), &dir, &|_, _| {}, &AtomicU8::new(RUN));
        assert!(got.as_ref().is_err_and(|e| e.contains("UnsupportedCompressionMethod")), "{got:?}");
        assert_eq!(std::fs::metadata(dir.join("Game/bin/readme.txt")).map(|m| m.len()).unwrap_or(0), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn fixture_7z(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/7z").join(name)
    }

    /// KB-0296: a site that answers with a page is not 7-Zip, and says why.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_page_is_not_taken_for_7_zip() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/7zr.exe", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for answer in ["200 OK", "403 Forbidden"] {
                let (mut s, _) = server.accept().unwrap();
                let _ = s.read(&mut [0u8; 4096]);
                let _ = write!(s, "HTTP/1.1 {answer}\r\nContent-Length: 6\r\nConnection: close\r\n\r\n<html>");
            }
        });
        assert_eq!(fetch_7zr(&url).await.unwrap_err(), "not a program");
        assert!(fetch_7zr(&url).await.unwrap_err().contains("403"));
    }

    /// KB-0381: picked for D:, downloaded to C:.
    #[test]
    fn a_picked_folder_is_never_swapped_for_the_default() {
        let dir = scratch("picked-folder");
        let default = "C:/Kryoto Games";
        assert_eq!(folder_for(None, default).unwrap(), default);
        let gone = dir.join("Games").to_string_lossy().into_owned();
        assert_eq!(folder_for(Some(&gone), default).unwrap(), gone);
        assert!(Path::new(&gone).is_dir(), "made again");
        // A file in the way stands for a drive that is not there.
        std::fs::write(dir.join("file"), b"x").unwrap();
        let unreachable = dir.join("file").join("Games").to_string_lossy().into_owned();
        assert!(folder_for(Some(&unreachable), default).unwrap_err().contains(&unreachable));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stale_resume_clears_archive_and_progress_files() {
        let dir = scratch("hz-stale-resume");
        let archive = dir.join("Game - Kryoto.7z");
        let place = dir.join("Game - Kryoto.7z.hatchzip");
        std::fs::write(&archive, b"0123456789").unwrap();
        std::fs::write(&place, b"old-progress").unwrap();
        let stop = AtomicU8::new(RUN);
        let tool = fake_hatchzip(&dir, "this extraction cannot be resumed because its progress file was not created by this computer", 1);
        let got = extract_in_place(&tool, &archive, &dir.join("staging"), &dir, "Game", 20, None, None, None, true, &|| false, &|_, _| {}, &stop);
        assert!(got.as_ref().is_err_and(|e| e.contains("older version of HatchZip")), "{got:?}");
        assert!(!archive.exists() && !place.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_exe_decides_the_root_whether_or_not_there_is_a_top_folder() {
        let d = scratch("locate");
        std::fs::create_dir_all(d.join("Captain Hardcore/bin")).unwrap();
        std::fs::write(d.join("Captain Hardcore/Captain Hardcore.exe"), b"x").unwrap();
        std::fs::write(d.join("Captain Hardcore/UnityCrashHandler64.exe"), b"xxxxxxxx").unwrap();
        let (root, exe) = locate(&d, "Captain Hardcore.exe");
        assert_eq!(root, d.join("Captain Hardcore"));
        assert_eq!(exe, "Captain Hardcore.exe");
        // Nothing named: the non-junk exe at the top of the single folder.
        let (root, exe) = locate(&d, "");
        assert_eq!(root, d.join("Captain Hardcore"));
        assert_eq!(exe, "Captain Hardcore.exe");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_backup_in_kryotos_own_folder_is_never_taken_for_the_game() {
        let d = scratch("locate-own");
        for f in [".kryoto-orig/Game.exe", ".kryoto-mods/originals/Game.exe", "Game.exe"] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), b"x").unwrap();
        }
        assert_eq!(find_exes(&d, 4), vec![d.join("Game.exe")]);
        assert_eq!(locate(&d, "Game.exe"), (d.clone(), "Game.exe".to_string()));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_game_that_ships_a_start_script_starts_from_it() {
        let d = scratch("runme");
        std::fs::create_dir_all(d.join("Game/bin")).unwrap();
        std::fs::write(d.join("Game/Biggest Tool.exe"), vec![0u8; 4096]).unwrap();
        std::fs::write(d.join("Game/bin/game.exe"), b"x").unwrap();
        std::fs::write(d.join("Game/Install.bat"), b"x").unwrap();
        // No start script: the biggest exe, and an installer's script is not one.
        assert_eq!(locate(&d, "").1, "Biggest Tool.exe");
        std::fs::write(d.join("Game/Run Me.bat"), b"x").unwrap();
        std::fs::write(d.join("Game/start.bat"), b"x").unwrap();
        let (root, exe) = locate(&d, "");
        assert_eq!(root, d.join("Game"));
        assert_eq!(exe, "Run Me.bat");
        // What the release names always wins, a script or an exe.
        assert_eq!(locate(&d, "bin/game.exe").1, "bin/game.exe");
        assert_eq!(locate(&d, "start.bat").1, "start.bat");
        let _ = std::fs::remove_dir_all(d);
    }

    /// A real 7-Zip archive, made by 7-Zip the way Forge makes them (`-mx1
    /// -mmt`), unpacked by `extract`. Skipped where 7-Zip is not installed.
    #[cfg(windows)]
    #[test]
    fn a_forge_style_archive_unpacks() {
        let seven = Path::new(r"C:\Program Files\7-Zip\7z.exe");
        if !seven.exists() {
            return;
        }
        let d = scratch("extract");
        let src = d.join("src/Captain Hardcore");
        std::fs::create_dir_all(src.join("Data")).unwrap();
        std::fs::copy(r"C:\Windows\System32\cmd.exe", src.join("Captain Hardcore.exe")).unwrap();
        std::fs::write(src.join("Data/level.bin"), vec![7u8; 300_000]).unwrap();
        let archive = d.join("Captain Hardcore - Kryoto.7z");
        let status = std::process::Command::new(seven)
            .arg("a")
            .arg(&archive)
            .arg(d.join("src").join("*"))
            .args(["-mx1", "-mmt", "-y"])
            .output()
            .unwrap();
        assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stdout));
        let out = d.join("out");
        let seen = std::cell::Cell::new(0u64);
        extract(&archive, &out, &|done, _| seen.set(done)).unwrap();
        let (root, exe) = locate(&out, "Captain Hardcore.exe");
        assert!(root.join(&exe).is_file());
        assert_eq!(std::fs::read(root.join("Data/level.bin")).unwrap().len(), 300_000);
        let _ = std::fs::remove_dir_all(d);
    }

    /// KB-0117: our own server cutting the download again and again hands it
    /// to a mirror. Cuts spread over hours of a healthy download never do.
    #[test]
    fn only_cuts_close_together_hand_a_download_to_a_mirror() {
        let start = Instant::now();
        let mut run = (0, None);
        let spread: Vec<u32> = (0..6).map(|h| cuts_lately(&mut run, start + std::time::Duration::from_secs(3600 * h))).collect();
        assert_eq!(spread, vec![1; 6], "one an hour over five hours");
        let later = start + std::time::Duration::from_secs(6 * 3600);
        let close: Vec<u32> = (0..6).map(|i| cuts_lately(&mut run, later + std::time::Duration::from_secs(20 * i))).collect();
        assert_eq!(close.last(), Some(&OWN_CUTS_BEFORE_MIRROR), "six in two minutes: {close:?}");
        // Six back to back, each a range stalling through all four tries of a
        // minute (an answer after 30 s, then 30 s of nothing) and the waits:
        // 25 minutes from the first to the sixth.
        let mut run = (0, None);
        let slow: Vec<u32> = (0..6).map(|i| cuts_lately(&mut run, later + std::time::Duration::from_secs(300 * i))).collect();
        assert_eq!(slow.last(), Some(&OWN_CUTS_BEFORE_MIRROR), "{slow:?}");
        // A quiet stretch after a few starts the count again.
        let after = later + std::time::Duration::from_secs(1500 + 11 * 60);
        assert_eq!(cuts_lately(&mut run, after), 1);
    }

    /// A mirror served a damaged copy of the right size; the player put
    /// kryo.to's good copy under the same name. Same size, so it used to keep
    /// the damaged one's hash, and every Retry said "not a copy of any file
    /// kryo.to lists".
    #[test]
    fn a_file_replaced_under_the_same_name_and_size_is_read_anew() {
        let dir = scratch("own-file-stamp");
        let file = dir.join("Captain Hardcore - kryoto.7z");
        std::fs::write(&file, b"damaged!").unwrap();
        let first = file_stamp(&std::fs::metadata(&file).unwrap());
        let mut row = Download { from_file: true, file_stamp: Some(first), file_sha: Some("d".repeat(64)), tested: true, verified: true, sha256: Some("d".repeat(64)), addon: Some("DLC: Firebird".into()), total: Some(8), received: 8, ..Default::default() };
        assert_eq!(file_stamp(&std::fs::metadata(&file).unwrap()), first, "read again, it is the same file");

        std::fs::write(&file, b"good one").unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)).unwrap();
        let now = file_stamp(&std::fs::metadata(&file).unwrap());
        assert_eq!(now.0, first.0, "the same size");
        assert_ne!(now, first, "but another file");
        read_anew(&mut row, now);
        assert!(row.file_sha.is_none() && !row.tested && !row.verified && row.sha256.is_none() && row.addon.is_none(), "{row:?}");
        assert_eq!((row.file_stamp, row.total, row.received), (Some(now), Some(8), 8));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A row that only waits for a sign-in carries on by itself: it stays in
    /// this PC's log as a warning and is never reported as an app error.
    #[test]
    fn a_wait_for_a_sign_in_is_not_an_app_error() {
        assert!(waits_for_sign_in(crate::phone::SIGNED_OUT));
        assert!(waits_for_sign_in(ADDON_SIGNED_OUT));
        // Our own link refused with nobody signed in: it waits for a sign-in too.
        let refused = refused_own_text(403, false);
        assert!(waits_for_sign_in(&refused), "{refused}");
        // The bottom bar counts it as waiting by these words (BottomBar.tsx).
        assert!(refused.contains("once you are signed in"), "{refused}");
        assert!(!waits_for_sign_in(&refused_own_text(403, true)));
        assert!(!waits_for_sign_in(&refused_own_text(410, false)), "a link run out does not wait");
        assert!(!waits_for_sign_in("The connection kept dropping (timed out). Resume to try again."));
        assert!(!waits_for_sign_in("kryo.to wants a check only its page can pass. Press Download on X's page, or Retry later."));
    }

    #[test]
    fn checksum_errors_alone_are_a_warning() {
        let tar = "UntilThen.pck: 7-Zip bad CRC 0xe05db56a should be 0x1fbc7295: Unknown error\ntar.exe: Error exit delayed from previous errors.";
        assert_eq!(damaged_files(tar), Some(vec!["UntilThen.pck".to_string()]));
        let seven = "ERROR: CRC Failed : data/UntilThen.pck\nSub items Errors: 1\nArchives with Errors: 1";
        assert_eq!(damaged_files(seven), Some(vec!["data/UntilThen.pck".to_string()]));
        // Anything else is a real failure.
        assert_eq!(damaged_files("Game.pck: Write failed: No space left on device\ntar.exe: Error exit delayed from previous errors."), None);
        assert_eq!(damaged_files("tar.exe: Error opening archive: Unrecognized archive format"), None);
        assert!(damage_warning(&["a.pck".into(), "b.pck".into()], Checksum::Matched).unwrap().contains("a.pck and 1 more"));
    }

    /// KB-0367: Install anyway after a mismatch is not a checked download.
    /// What is said after it never calls the download intact, says it did
    /// not match, and says how to report it; with no damaged files it still
    /// warns. A Retry's fresh copy is checked again.
    #[test]
    fn install_anyway_never_reads_as_intact() {
        let mut d = Download { sha256: Some("a".repeat(64)), hash_mismatch: true, ..Default::default() };
        assert_eq!(Checksum::of(&d), Checksum::Unchecked);
        // What download_install_anyway does to a downloaded row.
        d.hash_mismatch = false;
        d.installed_unmatched = true;
        assert!(!d.verified);
        assert_eq!(Checksum::of(&d), Checksum::Mismatched);
        let damaged = damage_warning(&["pakchunk56.pak".into()], Checksum::of(&d)).unwrap();
        assert!(!damaged.contains("intact"), "{damaged}");
        assert!(damaged.contains("did not match kryo.to's checksum"), "{damaged}");
        assert!(damaged.contains("Problem with this game?"), "{damaged}");
        let clean = damage_warning(&[], Checksum::Mismatched).unwrap();
        assert!(clean.contains("did not match") && clean.contains("damaged at its source"), "{clean}");
        assert_eq!(damage_warning(&[], Checksum::Matched), None);
        assert_eq!(damage_warning(&[], Checksum::Unchecked), None);
        assert!(damage_warning(&["a.pck".into()], Checksum::Matched).unwrap().contains("intact"));
        // Still that upload's copy, so a fixed upload reads as an update.
        let entry = installed_entry(&d, "X", Path::new("C:/g"), String::new());
        assert_eq!(entry.build_sha, d.sha256);
        // The source still says so: the command sets it, and never `verified`.
        let src = include_str!("downloads.rs");
        let body = &src[src.find("pub fn download_install_anyway(").unwrap()..];
        // A function ends at the first unindented brace (whatever the line endings).
        let body = &body[..body.find("\n}").unwrap()];
        assert!(body.contains("d.installed_unmatched = true") && !body.contains("d.verified = true"), "{body}");
        // A fresh copy (discard) is checked again.
        let discard = &src[src.find("fn discard<").unwrap()..];
        assert!(discard[..discard.find("\n}").unwrap()].contains("d.installed_unmatched = false"));
    }

    /// KB-0374: dl.kryo.to's "busy, come back in N s" is a pause. Only our
    /// own host's 503 or 429 with a Retry-After counts; the wait is what it
    /// asked plus up to half again; and only a long busy stretch with
    /// nothing arriving counts as failing again.
    #[test]
    fn a_busy_answer_from_our_host_is_a_pause_not_a_failure() {
        assert_eq!(busy_answer(503, Some("10"), OWN_HOST), Some(10));
        assert_eq!(busy_answer(429, Some(" 3 "), OWN_HOST), Some(3));
        assert_eq!(busy_answer(503, Some("9999"), OWN_HOST), Some(BUSY_MAX_WAIT));
        assert_eq!(busy_answer(503, Some("0"), OWN_HOST), Some(1));
        assert_eq!(busy_answer(503, Some("Wed, 21 Oct 2026 07:28:00 GMT"), OWN_HOST), Some(10));
        // No Retry-After, another code, or a mirror: a retry as before.
        assert_eq!(busy_answer(503, None, OWN_HOST), None);
        assert_eq!(busy_answer(502, Some("10"), OWN_HOST), None);
        assert_eq!(busy_answer(503, Some("10"), "Pixeldrain"), None);
        for seed in 0..50 {
            let w = busy_wait(10, seed);
            assert!((10..=15).contains(&w), "{w}");
        }
        assert!((0..50).map(|s| busy_wait(10, s)).collect::<std::collections::HashSet<_>>().len() > 1, "jittered");
        assert!((1..=2).contains(&busy_wait(1, 7)));
        let start = Instant::now();
        let mut run = BusyRun::default();
        // Waits do not add up while the host stays busy for a while...
        for s in [0, 15, 60, 300, 590] {
            assert!(run.pause(start + std::time::Duration::from_secs(s), 1000), "{s}");
        }
        // ...until it has been busy for BUSY_PATIENCE with nothing arriving.
        assert!(!run.pause(start + BUSY_PATIENCE, 1000));
        // Any byte in between starts it over.
        assert!(run.pause(start + BUSY_PATIENCE + std::time::Duration::from_secs(1), 2000));
        // The source counts nothing for it: no failure, no cut.
        let src = include_str!("downloads.rs");
        let arm = &src[src.find("Err(Transfer::Busy(secs)) if busy_run.pause(").unwrap()..];
        let arm = &arm[..arm.find("continue;").unwrap()];
        assert!(!arm.contains("failures") && !arm.contains("cuts"), "{arm}");
    }

    /// KB-0374: our own host gets a few connections, mirrors the player's
    /// setting; a big file of ours is cut on the Worker's 128 MiB slices.
    #[test]
    fn our_host_gets_few_connections_and_ranges_on_its_slices() {
        assert_eq!(own_connections(16), 4);
        assert_eq!(own_connections(2), 2);
        assert_eq!(own_connections(0), 1);
        let covers = |segs: &[Segment], total: u64| {
            segs.first().map(|s| s.start) == Some(0)
                && segs.last().map(|s| s.end) == Some(total - 1)
                && segs.windows(2).all(|w| w[1].start == w[0].end + 1)
        };
        // Cached whole: cut as before.
        let small = 300 * 1024 * 1024;
        assert_eq!(split_own(small, 4).len(), split(small, 4).len());
        // 1 GiB: eight ranges of exactly one slice each.
        let gib = 1024 * 1024 * 1024;
        let one = split_own(gib, 4);
        assert_eq!(one.len(), 8);
        assert!(one.iter().all(|s| s.start % OWN_SLICE == 0 && s.len() == OWN_SLICE));
        assert!(covers(&one, gib));
        // 30 GB and odd: whole slices, the last one short, at most 4 per connection.
        let big = 30_000_000_007u64;
        let segs = split_own(big, 4);
        assert!(segs.len() as u64 <= 4 * RANGES_PER_CONNECTION, "{}", segs.len());
        assert!(segs.iter().all(|s| s.start % OWN_SLICE == 0));
        assert!(segs[..segs.len() - 1].iter().all(|s| s.len() % OWN_SLICE == 0));
        assert!(covers(&segs, big));
        // Just over the cache limit.
        let over = OWN_CACHED_WHOLE + 1;
        let segs = split_own(over, 4);
        assert!(covers(&segs, over) && segs.iter().all(|s| s.start % OWN_SLICE == 0));
    }

    /// KB-0367: a mirror's copy shorter than kryo.to's real file is left
    /// before downloading, and handed on even with no download order; a size
    /// read back from the page's display text is never trusted for it.
    #[test]
    fn a_mirror_shorter_than_the_real_file_is_skipped() {
        let why = short_copy("Pixeldrain", 56_100_000, 58_809_968).unwrap();
        assert!(why.contains(CUT_SHORT) && why.contains(GONE_FROM_HOST), "{why}");
        assert!(worth_handing_on(&why, false, 0));
        assert_eq!(short_copy("Pixeldrain", 58_809_968, 58_809_968), None);
        assert_eq!(short_copy("Pixeldrain", 58_809_969, 58_809_968), None);
        // Real sizes are kept...
        assert_eq!(exact_size(58_809_968), Some(58_809_968));
        assert_eq!(exact_size(2_155_367_012), Some(2_155_367_012));
        assert_eq!(exact_size(1_364_990_605), Some(1_364_990_605));
        // ...sizes parsed from "56.1 MB" (binary, games 0030) or "2 GB" (decimal) are not.
        assert_eq!(exact_size((56.1f64 * 1048576.0).round() as u64), None);
        assert_eq!(exact_size(2_000_000_000), None);
        assert_eq!(exact_size((35.3f64 * 1073741824.0).round() as u64), None);
        assert_eq!(exact_size((4.25f64 * 1073741824.0).round() as u64), None);
        assert_eq!(exact_size(1000), None);
        // With no order set: the next mirror kryo.to lists, then our own copy.
        let order = default_order(&["Pixeldrain", "Gofile"]);
        assert_eq!(next_source(&order, "Pixeldrain", &["Pixeldrain", "Gofile"], true, &[]).as_deref(), Some("Gofile"));
        assert_eq!(next_source(&order, "Gofile", &["Pixeldrain", "Gofile"], true, &[]).as_deref(), Some(OWN_SOURCE));
        // The probe's check and hand_on's rule are in the code, not only here.
        let src = include_str!("downloads.rs");
        assert!(src.matches("item.mirror.as_ref().zip(item.true_size).and_then(|(m, real)| short_copy(&m.host, total, real))").count() >= 2);
        assert!(src.matches("let short = why.contains(CUT_SHORT);").count() >= 2);
    }

    #[test]
    fn seven_zip_progress_lines_are_read() {
        assert_eq!(seven_zip_percent("  42% 118 - Game\\data.pak"), Some(42));
        assert_eq!(seven_zip_percent("100%"), Some(100));
        assert_eq!(seven_zip_percent("  7%"), Some(7));
        assert_eq!(seven_zip_percent("Everything is Ok"), None);
        assert_eq!(seven_zip_percent("120%"), None);
        assert_eq!(seven_zip_percent(""), None);
    }

    /// Packs a small game with the system's 7-Zip and unpacks it through
    /// `extract`, which hands it to that same 7-Zip. Skipped where there is none.
    #[test]
    fn seven_zip_unpacks_with_progress() {
        let dir = scratch("7zip");
        let src = dir.join("src").join("Game");
        std::fs::create_dir_all(src.join("bin")).unwrap();
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        std::fs::write(src.join("bin").join("Game.exe"), &data).unwrap();
        std::fs::write(src.join("readme.txt"), b"hi").unwrap();
        let archive = dir.join("Game - Kryoto.7z");
        let Some(tool) = seven_zip_tools(true).into_iter().find(|t| {
            std::process::Command::new(t)
                .current_dir(dir.join("src"))
                .arg("a")
                .arg(&archive)
                .arg("Game")
                .output()
                .is_ok_and(|o| o.status.success())
        }) else {
            eprintln!("no 7-Zip here; skipped");
            return;
        };
        let out = dir.join("out");
        let seen = std::cell::RefCell::new(Vec::new());
        let damaged = extract_with_7zip(&tool, &archive, &out, &|done, total| seen.borrow_mut().push((done, total)), &AtomicU8::new(RUN)).unwrap().unwrap();
        assert!(damaged.is_empty());
        assert_eq!(std::fs::read(out.join("Game").join("bin").join("Game.exe")).unwrap(), data);
        let total = data.len() as u64 + 2;
        assert_eq!(seen.borrow().last(), Some(&(total, Some(total))));

        // A byte flipped in the packed data: named as damaged, not a failure.
        let mut bytes = std::fs::read(&archive).unwrap();
        let mid = bytes.len() / 3;
        bytes[mid] ^= 0xff;
        let broken = dir.join("broken.7z");
        std::fs::write(&broken, bytes).unwrap();
        let out = dir.join("out2");
        match extract_with_7zip(&tool, &broken, &out, &|_, _| {}, &AtomicU8::new(RUN)).unwrap() {
            Ok(damaged) => assert!(!damaged.is_empty()),
            Err(e) => assert!(e.contains("7-Zip"), "{e}"),
        }
    }

    #[test]
    fn content_ranges_are_read() {
        assert_eq!(
            parse_content_range("bytes 100-199/1000"),
            Some(ContentRange { start: Some(100), end: Some(199), total: Some(1000) })
        );
        assert_eq!(parse_content_range("bytes */1000"), Some(ContentRange { start: None, end: None, total: Some(1000) }));
        assert_eq!(parse_content_range("bytes 0-0/*"), Some(ContentRange { start: Some(0), end: Some(0), total: None }));
        assert_eq!(parse_content_range("items 1-2/3"), None);
        assert_eq!(parse_content_range("bytes x-2/3"), None);
    }

    #[test]
    fn only_a_difference_says_the_file_changed() {
        assert!(same_file(Some("a-3"), Some(10), Some("a-3"), Some(10)));
        assert!(same_file(Some("a-3"), Some(10), None, None));
        assert!(same_file(None, None, Some("b"), Some(11)));
        assert!(!same_file(Some("a-3"), Some(10), Some("b-3"), Some(10)));
        assert!(!same_file(Some("a-3"), Some(10), Some("a-3"), Some(11)));
    }

    /// KB-0117: a save that takes the hard disk 6 s is not run again 15 s
    /// later, which stalled every connection for 6 s in every 15; a quick
    /// one keeps the 15 s.
    #[test]
    fn saves_are_spaced_by_how_long_the_disk_takes() {
        let s = std::time::Duration::from_secs;
        assert_eq!(checkpoint_gap(s(0)), s(15));
        assert_eq!(checkpoint_gap(std::time::Duration::from_millis(800)), s(15));
        assert_eq!(checkpoint_gap(s(6)), s(60));
    }

    #[test]
    fn retries_back_off_to_a_minute() {
        assert_eq!((1..=7).map(backoff).collect::<Vec<_>>(), vec![2, 4, 8, 16, 30, 60, 60]);
    }

    /// A one-file HTTP server whose answer to `bytes=a-z` is up to `answer`.
    fn serve(rt: &tokio::runtime::Runtime, answer: fn(u64, u64) -> (String, Vec<u8>)) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                loop {
                    let Ok((mut sock, _)) = listener.accept().await else { return };
                    tokio::spawn(async move {
                        let mut req = Vec::new();
                        let mut b = [0u8; 1024];
                        while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                            let Ok(n) = sock.read(&mut b).await else { return };
                            if n == 0 {
                                return;
                            }
                            req.extend_from_slice(&b[..n]);
                        }
                        let text = String::from_utf8_lossy(&req).to_string();
                        let range = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(String::from)).unwrap();
                        let (a, z) = range.trim().split_once('-').unwrap();
                        let (head, body) = answer(a.parse().unwrap(), z.parse().unwrap());
                        let _ = sock.write_all(format!("{head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).await;
                        let _ = sock.write_all(&body).await;
                    });
                }
            });
            format!("http://{addr}/file")
        })
    }

    /// The test file: every byte is its own offset, so a byte in the wrong
    /// place shows.
    fn byte_at(i: u64) -> u8 {
        (i % 251) as u8
    }

    fn fetch_one(rt: &tokio::runtime::Runtime, url: &str, name: &str, seg: Segment, total: u64) -> (Result<(), Transfer>, Vec<u8>) {
        let path = scratch(name).join("file.bin");
        std::fs::File::create(&path).unwrap().set_len(total).unwrap();
        let (progress, arrived) = (vec![AtomicU64::new(0)], vec![AtomicU64::new(0)]);
        let (stop, limiter) = (AtomicU8::new(RUN), Limiter::new(0));
        let expect = Expected { etag: Some("v1".into()), total: Some(total) };
        let client = crate::net::builder().build().unwrap_or_default();
        let res = rt.block_on(fetch_range(&client, url, &path, 0, seg, &progress, &arrived, &stop, &limiter, &expect));
        (res, std::fs::read(&path).unwrap())
    }

    /// The speed reads `arrived`, which moves with every chunk; `progress` waits for
    /// the 8 MB flush, so a slow line would show nothing for seconds at a time.
    #[test]
    fn bytes_count_for_the_speed_as_they_arrive_and_for_resume_once_flushed() {
        use tokio::io::AsyncReadExt;
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let (url, release) = rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let (release, wait) = tokio::sync::oneshot::channel::<()>();
            tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut req = [0u8; 2048];
                let _ = sock.read(&mut req).await.unwrap();
                sock.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-999/1000\r\nETag: \"v1\"\r\nContent-Length: 1000\r\n\r\n").await.unwrap();
                sock.write_all(&[7u8; 400]).await.unwrap();
                sock.flush().await.unwrap();
                let _ = wait.await;
                let _ = sock.write_all(&[7u8; 600]).await;
            });
            (format!("http://{addr}/file"), release)
        });
        let path = scratch("arrived").join("file.bin");
        std::fs::File::create(&path).unwrap().set_len(1000).unwrap();
        let (progress, arrived) = (Arc::new(vec![AtomicU64::new(0)]), Arc::new(vec![AtomicU64::new(0)]));
        let task = {
            let (path, progress, arrived, url) = (path.clone(), progress.clone(), arrived.clone(), url.clone());
            rt.spawn(async move {
                let (stop, limiter) = (AtomicU8::new(RUN), Limiter::new(0));
                let expect = Expected { etag: Some("v1".into()), total: Some(1000) };
                fetch_range(&crate::net::builder().build().unwrap_or_default(), &url, &path, 0, Segment { start: 0, end: 999, done: 0 }, &progress, &arrived, &stop, &limiter, &expect).await.is_ok()
            })
        };
        let started = Instant::now();
        while arrived[0].load(Ordering::SeqCst) < 400 {
            assert!(started.elapsed() < std::time::Duration::from_secs(10), "the first bytes never counted");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // Come in, but not on the disk yet: a resume must not count them.
        assert_eq!(progress[0].load(Ordering::SeqCst), 0);
        release.send(()).unwrap();
        assert!(rt.block_on(task).unwrap());
        assert_eq!((arrived[0].load(Ordering::SeqCst), progress[0].load(Ordering::SeqCst)), (1000, 1000));
    }

    #[test]
    fn a_range_lands_at_its_own_offset() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let url = serve(&rt, |a, z| {
            (format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{z}/1000\r\nETag: \"v1\""), (a..=z).map(byte_at).collect())
        });
        let (res, file) = fetch_one(&rt, &url, "range-ok", Segment { start: 300, end: 599, done: 0 }, 1000);
        assert!(res.is_ok());
        assert!((300..600).all(|i| file[i] == byte_at(i as u64)));
        assert!(file[..300].iter().all(|b| *b == 0) && file[600..].iter().all(|b| *b == 0));
    }

    #[test]
    fn a_range_from_the_wrong_place_or_file_starts_over() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        // Answers every range from the start of the file.
        let shifted = serve(&rt, |a, z| {
            (format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{}/1000\r\nETag: \"v1\"", z - a), (0..=z - a).map(byte_at).collect())
        });
        let (res, file) = fetch_one(&rt, &shifted, "range-shifted", Segment { start: 300, end: 599, done: 0 }, 1000);
        assert!(matches!(res, Err(Transfer::Restart(_))));
        assert!(file.iter().all(|b| *b == 0), "nothing written");

        let replaced = serve(&rt, |a, z| {
            (format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{z}/1000\r\nETag: \"v2\""), (a..=z).map(byte_at).collect())
        });
        let (res, _) = fetch_one(&rt, &replaced, "range-replaced", Segment { start: 300, end: 599, done: 0 }, 1000);
        assert!(matches!(res, Err(Transfer::Restart(_))));

        let whole = serve(&rt, |_, _| ("HTTP/1.1 200 OK".into(), (0..1000).map(byte_at).collect()));
        let (res, _) = fetch_one(&rt, &whole, "range-whole", Segment { start: 300, end: 599, done: 0 }, 1000);
        assert!(matches!(res, Err(Transfer::NoRanges)));
    }

    /// Throughput of the range fetcher against a local server that sends as
    /// fast as it can: what the client itself costs, with no network in the
    /// way. `cargo test --release -- --ignored range_throughput --nocapture`
    #[test]
    #[ignore]
    fn range_throughput() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            const TOTAL: u64 = 1024 * 1024 * 1024;
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                loop {
                    let Ok((mut sock, _)) = listener.accept().await else { return };
                    tokio::spawn(async move {
                        loop {
                            let mut req = Vec::new();
                            let mut b = [0u8; 1024];
                            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                                let Ok(n) = sock.read(&mut b).await else { return };
                                if n == 0 {
                                    return;
                                }
                                req.extend_from_slice(&b[..n]);
                            }
                            let text = String::from_utf8_lossy(&req).to_string();
                            let range = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(String::from)).unwrap();
                            let (a, z) = range.trim().split_once('-').unwrap();
                            let (a, z): (u64, u64) = (a.parse().unwrap(), z.parse().unwrap());
                            let len = z - a + 1;
                            let head = format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {len}\r\nContent-Range: bytes {a}-{z}/{TOTAL}\r\n\r\n");
                            if sock.write_all(head.as_bytes()).await.is_err() {
                                return;
                            }
                            let block = vec![7u8; 256 * 1024];
                            let mut left = len;
                            while left > 0 {
                                let n = left.min(block.len() as u64) as usize;
                                if sock.write_all(&block[..n]).await.is_err() {
                                    return;
                                }
                                left -= n as u64;
                            }
                        }
                    });
                }
            });
            let path = scratch("bench").join("file.bin");
            std::fs::File::create(&path).unwrap().set_len(TOTAL).unwrap();
            let client = crate::net::builder().tcp_nodelay(true).build().unwrap();
            let url = format!("http://{addr}/file");
            for conns in [8u32, 16] {
                let segs = Arc::new(split(TOTAL, conns));
                let progress: Arc<Vec<AtomicU64>> = Arc::new(segs.iter().map(|_| AtomicU64::new(0)).collect());
                let arrived: Arc<Vec<AtomicU64>> = Arc::new(segs.iter().map(|_| AtomicU64::new(0)).collect());
                let (stop, limiter, next) = (Arc::new(AtomicU8::new(RUN)), Arc::new(Limiter::new(0)), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
                let t = Instant::now();
                let mut tasks = Vec::new();
                for _ in 0..conns {
                    let (client, url, path, progress, arrived, stop, limiter, segs, next) =
                        (client.clone(), url.clone(), path.clone(), progress.clone(), arrived.clone(), stop.clone(), limiter.clone(), segs.clone(), next.clone());
                    tasks.push(tokio::spawn(async move {
                        loop {
                            let i = next.fetch_add(1, Ordering::SeqCst);
                            let Some(seg) = segs.get(i) else { break };
                            let expect = Expected { etag: None, total: Some(TOTAL) };
                            assert!(fetch_range(&client, &url, &path, i, seg.clone(), &progress, &arrived, &stop, &limiter, &expect).await.is_ok());
                        }
                    }));
                }
                for t in tasks {
                    t.await.unwrap();
                }
                let secs = t.elapsed().as_secs_f64();
                let got: u64 = progress.iter().map(|p| p.load(Ordering::SeqCst)).sum();
                assert_eq!(got, TOTAL);
                println!("{conns} connections: {:.0} MB/s", TOTAL as f64 / 1048576.0 / secs);
            }
        });
    }

    #[test]
    fn a_refused_range_is_read_by_the_size_the_server_has() {
        // Another size: another file, start over (KB-0308).
        assert!(matches!(range_not_satisfiable(300, Some(1000), Some(2000)), Unsatisfiable::Restart(_)));
        assert!(matches!(range_not_satisfiable(300, Some(1000), Some(500)), Unsatisfiable::Restart(_)));
        // The same size, and nothing past where the range starts: done.
        assert_eq!(range_not_satisfiable(1000, Some(1000), Some(1000)), Unsatisfiable::Done);
        // The same size, and the bytes are there: a passing fault, never "done",
        // which is how a file full of zeros was once installed.
        assert!(matches!(range_not_satisfiable(300, Some(1000), Some(1000)), Unsatisfiable::Retry(_)));
        // Nothing said about the size: asked again.
        assert!(matches!(range_not_satisfiable(300, Some(1000), None), Unsatisfiable::Retry(_)));
    }

    #[test]
    fn a_416_restarts_a_file_that_changed_size_instead_of_failing() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let grown = serve(&rt, |_, _| ("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */2000".into(), Vec::new()));
        let (res, file) = fetch_one(&rt, &grown, "range-416-grown", Segment { start: 300, end: 599, done: 0 }, 1000);
        assert!(matches!(res, Err(Transfer::Restart(_))), "a 416 used to be Fatal here");
        assert!(file.iter().all(|b| *b == 0), "nothing written");

        let same = serve(&rt, |_, _| ("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */1000".into(), Vec::new()));
        let (res, _) = fetch_one(&rt, &same, "range-416-same", Segment { start: 300, end: 599, done: 0 }, 1000);
        assert!(matches!(res, Err(Transfer::Retry(_))));
    }

    #[test]
    fn a_disk_that_cannot_confirm_a_save_is_an_error() {
        let dir = scratch("sync");
        assert!(sync_to_disk(&dir.join("missing.bin")).is_err());
        let file = dir.join("there.bin");
        std::fs::write(&file, b"kryoto").unwrap();
        assert!(sync_to_disk(&file).is_ok());
        assert!(disk_failed(&file, "I/O error").contains("Retry"));
    }

    /// One stream whose last sync failed: all of it arrived, but the disk
    /// confirmed only part. Retry fetches the rest rather than install it.
    #[test]
    fn retry_skips_the_fetch_only_for_what_the_disk_confirmed() {
        let one = |synced| Download { archive_path: "C:/x.7z".into(), total: Some(100), received: 100, synced, ..Default::default() };
        assert!(!fully_fetched(&one(Some(40))), "the disk confirmed 40 of 100");
        assert!(fully_fetched(&one(Some(100))));
        assert!(fully_fetched(&one(None)), "an older row goes by its length as before");

        // Ranges go by their ranges, whatever `synced` says.
        let ranged = |done| Download { segments: vec![Segment { start: 0, end: 99, done }], ..one(Some(0)) };
        assert!(!fully_fetched(&ranged(60)));
        assert!(fully_fetched(&ranged(100)));

        assert!(!fully_fetched(&Download { archive_path: String::new(), ..one(Some(100)) }));
        assert!(!fully_fetched(&Download { total: Some(0), received: 0, ..one(None) }));
    }

    /// Ranges one after another on the same client go on the connection the
    /// last one used, not on a new one each (KB-0289).
    ///
    /// On one thread, so the order is fixed. Once an answer is read to its end,
    /// hyper puts the connection back in the pool from a task of its own. On
    /// worker threads the next range could ask for a connection before that
    /// task ran, find the pool empty and open a second one, which is what made
    /// this fail now and then on a busy CI runner.
    #[test]
    fn ranges_one_after_another_reuse_their_connection() {
        use std::sync::atomic::AtomicUsize;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let url = rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let count = connections.clone();
            tokio::spawn(async move {
                loop {
                    let Ok((mut sock, _)) = listener.accept().await else { return };
                    count.fetch_add(1, Ordering::SeqCst);
                    tokio::spawn(async move {
                        let mut req = Vec::new();
                        let mut b = [0u8; 1024];
                        loop {
                            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                                let Ok(n) = sock.read(&mut b).await else { return };
                                if n == 0 {
                                    return;
                                }
                                req.extend_from_slice(&b[..n]);
                            }
                            let end = req.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                            let text = String::from_utf8_lossy(&req[..end]).to_string();
                            req.drain(..end);
                            let range = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(String::from)).unwrap();
                            let (a, z) = range.trim().split_once('-').unwrap();
                            let (a, z): (u64, u64) = (a.parse().unwrap(), z.parse().unwrap());
                            let body: Vec<u8> = (a..=z).map(byte_at).collect();
                            let head = format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{z}/3000\r\nContent-Length: {}\r\n\r\n", body.len());
                            if sock.write_all(head.as_bytes()).await.is_err() || sock.write_all(&body).await.is_err() {
                                return;
                            }
                        }
                    });
                }
            });
            format!("http://{addr}/file")
        });
        let path = scratch("reuse").join("file.bin");
        std::fs::File::create(&path).unwrap().set_len(3000).unwrap();
        let segs = [Segment { start: 0, end: 999, done: 0 }, Segment { start: 1000, end: 1999, done: 0 }, Segment { start: 2000, end: 2999, done: 0 }];
        let progress: Vec<AtomicU64> = segs.iter().map(|_| AtomicU64::new(0)).collect();
        let arrived: Vec<AtomicU64> = segs.iter().map(|_| AtomicU64::new(0)).collect();
        let (stop, limiter) = (AtomicU8::new(RUN), Limiter::new(0));
        let expect = Expected { etag: None, total: Some(3000) };
        let client = client_builder().build().unwrap();
        rt.block_on(async {
            for (i, seg) in segs.iter().enumerate() {
                assert!(fetch_range(&client, &url, &path, i, seg.clone(), &progress, &arrived, &stop, &limiter, &expect).await.is_ok());
                // Reading the end of the answer woke that task; it runs here,
                // before the next range asks for a connection.
                tokio::task::yield_now().await;
            }
        });
        let file = std::fs::read(&path).unwrap();
        assert!((0..3000).all(|i| file[i] == byte_at(i as u64)));
        assert_eq!(connections.load(Ordering::SeqCst), 1, "each range opened a connection of its own");
    }

    #[test]
    fn full_speed_is_asked_for_while_held_and_given_back_after() {
        let first = full_speed();
        let second = full_speed();
        assert_eq!(*FULL_SPEED_HOLDERS.lock().unwrap(), 2);
        drop(first);
        assert_eq!(*FULL_SPEED_HOLDERS.lock().unwrap(), 1);
        drop(second);
        assert_eq!(*FULL_SPEED_HOLDERS.lock().unwrap(), 0);
        #[cfg(windows)]
        {
            // SAFETY: the pseudo handle for this process.
            let me = unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() };
            assert!(power_throttling(me, true), "Windows refused the full-speed request");
            assert!(power_throttling(me, false));
        }
    }

    /// The real filehost, both ways: `KRYOTO_SPEED_URL=<a dl.kryo.to link>
    /// cargo test --release -- --ignored live_link_speed --nocapture`. 16
    /// ranges for 20 s over HTTP/1.1 connections, then as HTTP/2 streams on
    /// one connection, with the client every download uses (KB-0289).
    #[test]
    #[ignore]
    fn live_link_speed() {
        let Ok(url) = std::env::var("KRYOTO_SPEED_URL") else { return };
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let clients = [("HTTP/1.1, 16 connections", client_builder().http1_only().build().unwrap()), ("HTTP/2, 16 streams", client_builder().build().unwrap())];
            for (name, client) in clients {
                let probe = client.get(&url).header(reqwest::header::RANGE, "bytes=0-0").send().await.unwrap();
                let version = probe.version();
                let total = content_range_of(&probe).and_then(|r| r.total).unwrap();
                drop(probe);
                let got = Arc::new(AtomicU64::new(0));
                let next = Arc::new(AtomicU64::new(0));
                let until = Instant::now() + std::time::Duration::from_secs(20);
                let mut tasks = Vec::new();
                for _ in 0..16 {
                    let (client, url, got, next) = (client.clone(), url.clone(), got.clone(), next.clone());
                    tasks.push(tokio::spawn(async move {
                        while Instant::now() < until {
                            let from = next.fetch_add(1, Ordering::SeqCst) * 64 * 1024 * 1024 % total;
                            let to = (from + 64 * 1024 * 1024).min(total) - 1;
                            let Ok(res) = client.get(&url).header(reqwest::header::RANGE, format!("bytes={from}-{to}")).send().await else { continue };
                            let mut stream = res.bytes_stream();
                            while let Some(Ok(chunk)) = stream.next().await {
                                got.fetch_add(chunk.len() as u64, Ordering::SeqCst);
                                if Instant::now() >= until {
                                    break;
                                }
                            }
                        }
                    }));
                }
                let t = Instant::now();
                for task in tasks {
                    let _ = task.await;
                }
                println!("{name} ({version:?}): {:.1} MB/s", got.load(Ordering::SeqCst) as f64 / 1e6 / t.elapsed().as_secs_f64());
            }
        });
    }

    #[test]
    fn short_for_7zip_does_not_double_count_archive_already_on_disk() {
        let dir = std::env::temp_dir();
        let Some((_, free)) = crate::storage::disk_space(&dir) else { return };
        if free < 1 << 20 {
            return;
        }
        // Free space right now is AFTER the archive is already on disk:
        // unpacking `3/4 * free` fits with 7-Zip without eating the archive.
        let unpacked = Some(free / 4 * 3);
        assert!(!is_short_for_7zip(true, true, unpacked, &dir, "Test Game"));
        // Bigger than free space: genuinely short -> HatchZip steps in.
        assert!(is_short_for_7zip(true, true, Some(free.saturating_add(1 << 20)), &dir, "Test Game"));
        // Different drives: never short for same-drive in-place.
        assert!(!is_short_for_7zip(false, true, Some(free.saturating_add(1 << 20)), &dir, "Test Game"));
    }

    #[test]
    fn ring_sha256_matches_expected_vector() {
        let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
        ctx.update(b"kryoto-hatchzip-sha256");
        let got = hex::encode(ctx.finish().as_ref());
        use sha2::{Digest, Sha256};
        let want: String = Sha256::digest(b"kryoto-hatchzip-sha256").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(got, want);
    }
}
