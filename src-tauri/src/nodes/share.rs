//! Sharing with other players (kryoto-node docs/SHARING.md, CONTRACT.md
//! decision 33): this PC serves the sealed KDN bytes it downloaded to other
//! players, with no role, no Kryoto Node app and no Kryos.
//!
//! - **What is shared:** while sharing is on, a KDN install keeps each pack
//!   range it checked in `<library>/_sharing` ([`kryoto_serve::held`]); a
//!   release counts as held once all of its ranges are there. Installed game
//!   files are never served, and nothing is kept before its chunk check.
//! - **Serving:** the same code as Kryoto Node (`kryoto_serve`): `GET /health`
//!   and `GET /o/<key>` with one explicit range of kept bytes, over TLS with
//!   a self-signed certificate whose key kryo.to pins, under the same limits
//!   (a pass, a listed node, or the anonymous rate) and the player's upload cap.
//! - **Reaching it:** the router is asked to forward [`PORT`] (UPnP), then
//!   kryo.to is asked to enrol `https://<outside address>:PORT`
//!   (`POST /api/nodes/share/enroll`, `laws: true`), which first checks it
//!   can reach this PC. Renewed daily; the held list
//!   (`PUT /api/nodes/share/held`) goes when it changes and at most every 15
//!   minutes.
//! - **Only while Desktop runs, only under Automatic:** "Only Kryoto's
//!   servers" or the switch off stops it at once, as quitting does.
//!
//! The node key is this PC's own (in the nodes vault), never a keeper's.

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, Response, StatusCode};
use kryoto_depot::nodes::{public_key_of, NodeRequest};
use kryoto_serve::held::{ranges_of, HeldStore};
use kryoto_serve::http::{json, plain, NoProgress};
use kryoto_serve::limits::{IpTag, LimitConfig, Limits, Who};
use serde::Serialize;
use tauri::{AppHandle, Runtime};
use zeroize::Zeroizing;

/// The port this PC shares on (Kryoto Node uses 7443).
pub const PORT: u16 = 7444;
/// The held list goes at most this often when nothing changed.
const HELD_EVERY: Duration = Duration::from_secs(15 * 60);
/// The certificate is renewed this often (it runs 7 days).
const RENEW_EVERY: Duration = Duration::from_secs(24 * 3600);
/// The router's forwarding runs an hour; asked again before that.
const MAP_EVERY: Duration = Duration::from_secs(50 * 60);
/// After trouble (no router answer, kryo.to could not reach this PC): tried again.
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
/// Players at once, as kryo.to's default for a sharer.
const MAX_PLAYERS: u32 = 4;
/// What the router's page lists the forwarding as.
const ROUTER_NAME: &str = "Kryoto Desktop sharing";
/// Upload when nothing was measured: a modest home line's half.
const UNMEASURED_MBIT: u32 = 10;

/// What Settings shows.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareStatus {
    /// `off`, `starting`, `sharing` or `trouble`.
    pub state: String,
    /// What went wrong, in words, for `trouble`.
    pub problem: Option<String>,
    /// Bytes kept now, and the cap.
    pub used: u64,
    pub cap: u64,
    /// Releases held in full (shared with players).
    pub held: usize,
    /// Players being served now.
    pub players: u32,
    /// The upload cap in use, Mbit/s (0: none).
    pub upload_mbit: u32,
}

struct Running {
    store: Arc<HeldStore>,
    limits: Limits,
    seed: Zeroizing<[u8; 32]>,
    node_hex: String,
    stop: tokio::sync::watch::Sender<bool>,
    state: Mutex<(String, Option<String>)>,
    /// The held list changed since it was last sent.
    changed: tokio::sync::Notify,
}

static RUNNING: RwLock<Option<Arc<Running>>> = RwLock::new(None);
/// Starts and stops one at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn running() -> Option<Arc<Running>> {
    RUNNING.read().unwrap_or_else(|p| p.into_inner()).clone()
}

/// This PC's sharer key (hex) while it shares: its own downloads never ask it.
pub fn own_key() -> Option<String> {
    running().map(|r| r.node_hex.clone())
}

/// Whether the settings ask for sharing (the account is checked when it starts).
pub fn wanted(s: &crate::settings::Settings) -> bool {
    s.share && s.share_laws && s.connect.uses_nodes()
}

/// The upload cap in Mbit/s for these settings (0: none).
pub fn upload_mbit(s: &crate::settings::Settings) -> u32 {
    match s.share_upload_mbit {
        Some(n) => n,
        None if s.share_measured_up_mbit > 0 => (s.share_measured_up_mbit / 2).max(1),
        None => UNMEASURED_MBIT,
    }
}

fn limit_config(s: &crate::settings::Settings, anonymous_bytes_per_sec: u64) -> LimitConfig {
    let mbit = upload_mbit(s);
    LimitConfig {
        max_players: MAX_PLAYERS,
        upload_bytes_per_sec: if mbit == 0 { u64::MAX / 4 } else { u64::from(mbit) * 125_000 },
        anonymous_bytes_per_sec,
        ..LimitConfig::default()
    }
}

fn cap_bytes(s: &crate::settings::Settings) -> u64 {
    u64::from(s.share_cap_gb) * 1_000_000_000
}

/// Where the shared bytes are kept: beside the games, in the library folder.
fn store_dir(s: &crate::settings::Settings) -> std::path::PathBuf {
    std::path::Path::new(&s.library_dir).join("_sharing")
}

/// The sharer key, made once.
fn seed() -> Result<Zeroizing<[u8; 32]>, String> {
    if let Some(k) = super::vault::read().sharer_seed.as_deref().and_then(kryoto_depot::nodes::key_from_hex) {
        return Ok(Zeroizing::new(k));
    }
    let mut fresh = Zeroizing::new([0u8; 32]);
    getrandom::fill(fresh.as_mut_slice()).map_err(|_| "This PC gave no randomness for a key.".to_string())?;
    super::vault::update(|v| v.sharer_seed = Some(hex::encode(fresh.as_slice())))?;
    Ok(fresh)
}

/// `ts` for `X-Kryoto-Node`: each once, so never the same twice.
fn fresh_ts() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = super::now();
    let mut prev = LAST.load(Ordering::SeqCst);
    loop {
        let next = now.max(prev + 1);
        match LAST.compare_exchange(prev, next, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return next,
            Err(p) => prev = p,
        }
    }
}

/* ── the settings say ───────────────────────────────────────────── */

/// At start, after the nodes (nodes::start).
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    settings_changed(app);
}

/// The switch, the caps, the folder or How Kryoto connects changed: start,
/// stop or take the new limits.
pub fn settings_changed<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _turn = TURN.lock().await;
        let s = crate::settings::load(&app);
        let now = running();
        match (wanted(&s), now) {
            (false, Some(_)) => stop_now().await,
            (true, Some(r)) if r.store.root() != store_dir(&s) => {
                stop_now().await;
                begin(&app).await;
            }
            (true, Some(r)) => {
                r.limits.set_config(limit_config(&s, anonymous_rate()));
                let cap = cap_bytes(&s);
                let store = r.store.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || store.set_cap(cap)).await;
                r.changed.notify_one();
            }
            (true, None) => begin(&app).await,
            (false, None) => {}
        }
        crate::system::refresh_tray_tip(&app);
    });
}

/// Quitting: the server stops with the process; the router forgets the port.
pub fn stop_on_exit() {
    if let Some(r) = RUNNING.write().unwrap_or_else(|p| p.into_inner()).take() {
        // `send_replace`: kept even before `run` has subscribed (see `run`).
        r.stop.send_replace(true);
        r.store.flush();
        let _ = tauri::async_runtime::block_on(async { tokio::time::timeout(Duration::from_secs(2), kryoto_serve::upnp::unmap(PORT)).await });
    }
}

async fn stop_now() {
    let taken = RUNNING.write().unwrap_or_else(|p| p.into_inner()).take();
    if let Some(r) = taken {
        // `send` drops the value when nobody listens yet, as before `run` is
        // first polled; `send_replace` keeps it for `run` to see.
        r.stop.send_replace(true);
        let store = r.store.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || store.flush()).await;
        kryoto_serve::upnp::unmap(PORT).await;
        crate::logging::info("share", "sharing stopped");
    }
}

/// The directory's anonymous rate per address, read as Kryoto Node reads it
/// (`anonymous_rate_kbps` or `anonymous_rate`, kilobits a second).
fn anonymous_rate() -> u64 {
    let Some(h) = super::directory::current() else { return 2048 * 1000 / 8 };
    let v = &h.checked.directory.settings;
    v["anonymous_rate_kbps"].as_u64().or_else(|| v["anonymous_rate"].as_u64()).map_or(2048 * 1000 / 8, |k| k.clamp(8, 1_000_000) * 1000 / 8)
}

async fn begin<R: Runtime>(app: &AppHandle<R>) {
    let s = crate::settings::load(app);
    let dir = store_dir(&s);
    let cap = cap_bytes(&s);
    let opened = tauri::async_runtime::spawn_blocking(move || HeldStore::open(&dir, cap)).await;
    let store = match opened {
        Ok(Ok(st)) => Arc::new(st),
        Ok(Err(e)) => return crate::logging::warn("share", &format!("the sharing folder could not be opened: {e}")),
        Err(e) => return crate::logging::warn("share", &e.to_string()),
    };
    let seed = match tauri::async_runtime::spawn_blocking(seed).await.map_err(|e| e.to_string()).and_then(|r| r) {
        Ok(s) => s,
        Err(e) => return crate::logging::warn("share", &e),
    };
    let Ok(public) = public_key_of(&seed) else { return };
    let (stop, _) = tokio::sync::watch::channel(false);
    let r = Arc::new(Running {
        store,
        limits: Limits::new(limit_config(&s, anonymous_rate())),
        seed,
        node_hex: hex::encode(public),
        stop,
        state: Mutex::new(("starting".into(), None)),
        changed: tokio::sync::Notify::new(),
    });
    *RUNNING.write().unwrap_or_else(|p| p.into_inner()) = Some(r.clone());
    crate::logging::info("share", "sharing starts");
    let app = app.clone();
    tauri::async_runtime::spawn(async move { run(app, r).await });
}

fn say(r: &Running, state: &str, problem: Option<String>) {
    if let Some(p) = &problem {
        crate::logging::warn("share", p);
    }
    *r.state.lock().unwrap_or_else(|p| p.into_inner()) = (state.to_string(), problem);
}

fn is_current(r: &Arc<Running>) -> bool {
    running().is_some_and(|now| Arc::ptr_eq(&now, r))
}

/// Serve, open the port, enrol, then keep kryo.to told, until stopped.
async fn run<R: Runtime>(app: AppHandle<R>, r: Arc<Running>) {
    let mut stopped = r.stop.subscribe();
    // The TLS key is new each time sharing starts: kryo.to pins it at enrolment.
    let own = match kryoto_serve::tls::make_self_signed() {
        Ok(c) => c,
        Err(e) => return say(&r, "trouble", Some(format!("No certificate could be made: {e}"))),
    };
    let Some(spki) = kryoto_serve::tls::spki_sha256_hex(&own.cert_der) else { return say(&r, "trouble", Some("The certificate has no key.".into())) };
    let tls = match kryoto_serve::tls::server_config(&own) {
        Ok(c) => Arc::new(c),
        Err(e) => return say(&r, "trouble", Some(e)),
    };
    let listener = match tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], PORT))).await {
        Ok(l) => l,
        Err(e) => return say(&r, "trouble", Some(format!("Port {PORT} is in use on this PC ({e}). Close what uses it and turn sharing on again."))),
    };
    {
        let (r2, limits, stop) = (r.clone(), r.limits.clone(), r.stop.subscribe());
        // Turned off while this was starting: never serve. The receiver is
        // taken first, so a stop after this look still reaches the server.
        // (Pass 5 on Arch, 2026-12-28: a quick off left 7444 serving while
        // Settings said off.)
        if !is_current(&r) || *stop.borrow() {
            return;
        }
        tokio::spawn(async move { kryoto_serve::http::serve_on(limits, tls, listener, stop, move |tag, req| handle(r2.clone(), tag, req)).await });
    }
    let mut cert_at: Option<Instant> = None;
    let mut mapped_at: Option<Instant> = None;
    let mut url = String::new();
    let mut held_sent: Option<(Vec<String>, Instant)> = None;
    loop {
        if !is_current(&r) || *stopped.borrow() {
            return;
        }
        let mut wait = Duration::from_secs(60);
        if mapped_at.is_none_or(|t| t.elapsed() >= MAP_EVERY) {
            match kryoto_serve::upnp::map(PORT, ROUTER_NAME).await {
                Ok(m) => {
                    url = address_of(m.external_ip);
                    mapped_at = Some(Instant::now());
                }
                Err(e) => {
                    say(&r, "trouble", Some(format!("Your router did not open port {PORT} for sharing: {e} Turn on UPnP in the router's settings, or forward TCP port {PORT} to this PC.")));
                    mapped_at = None;
                    wait = RETRY_AFTER;
                }
            }
        }
        if mapped_at.is_some() && cert_at.is_none_or(|t| t.elapsed() >= RENEW_EVERY) {
            match enrol(&app, &r, &url, &spki).await {
                Ok(()) => {
                    cert_at = Some(Instant::now());
                    say(&r, "sharing", None);
                    held_sent = None;
                    crate::system::refresh_tray_tip(&app);
                }
                Err(e) => {
                    say(&r, "trouble", Some(e));
                    wait = RETRY_AFTER;
                }
            }
        }
        if cert_at.is_some() {
            let store = r.store.clone();
            let held = tauri::async_runtime::spawn_blocking(move || store.held_releases()).await.unwrap_or_default();
            let due = held_sent.as_ref().is_none_or(|(list, at)| *list != held || at.elapsed() >= HELD_EVERY);
            if due {
                match tell_held(&app, &r, &held).await {
                    Ok(()) => held_sent = Some((held, Instant::now())),
                    Err(e) => crate::logging::info("share", &format!("held list: {e}")),
                }
            }
        }
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = r.changed.notified() => {}
            _ = stopped.changed() => return,
        }
    }
}

fn address_of(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => format!("https://{v4}:{PORT}"),
        IpAddr::V6(v6) => format!("https://[{v6}]:{PORT}"),
    }
}

/// What kryo.to's sharing routes answered, in words for Settings.
fn site_words(status: u16, body: &serde_json::Value) -> String {
    let code = body["error"].as_str().unwrap_or_default();
    match (status, code) {
        (401, _) => "Sign in to Kryoto to share.".into(),
        (403, "laws_not_confirmed") => "kryo.to needs your answer about local laws first.".into(),
        (403, "revoked") => body["message"].as_str().unwrap_or("Sharing from this PC was turned off by Kryoto's staff.").to_string(),
        (422, "not_reachable") => format!("kryo.to could not reach this PC on port {PORT}. Your router or firewall may be blocking it."),
        (422, "too_many_sharers") => "Your account already shares from 3 PCs. Turn sharing off on one of them first.".into(),
        (429, _) => "kryo.to is busy. Sharing tries again in a few minutes.".into(),
        _ => body["message"].as_str().map_or_else(|| format!("kryo.to answered {status}."), str::to_string),
    }
}

async fn enrol<R: Runtime>(app: &AppHandle<R>, r: &Running, url: &str, spki: &str) -> Result<(), String> {
    let s = crate::settings::load(app);
    let body = serde_json::to_vec(&serde_json::json!({
        "node": r.node_hex,
        "url": url,
        "tls_spki_sha256": spki,
        "region": "",
        "upload_mbit": s.share_measured_up_mbit.max(1),
        "laws": s.share_laws,
        "max_players": MAX_PLAYERS,
    }))
    .map_err(|e| e.to_string())?;
    let path = "/api/nodes/share/enroll";
    let header = NodeRequest::header(&r.seed, "POST", path, fresh_ts(), &body).map_err(|e| e.0)?;
    let (status, answer) = crate::phone::nodes_signed(app, Method::POST, path, body, Some(header)).await?;
    if !(200..300).contains(&status) || answer["cert"].is_null() {
        return Err(site_words(status, &answer));
    }
    crate::logging::info("share", "kryo.to took this PC as a sharer");
    Ok(())
}

async fn tell_held<R: Runtime>(app: &AppHandle<R>, r: &Running, held: &[String]) -> Result<(), String> {
    let body = serde_json::to_vec(&serde_json::json!({ "releases": held })).map_err(|e| e.to_string())?;
    let path = "/api/nodes/share/held";
    let header = NodeRequest::header(&r.seed, "PUT", path, fresh_ts(), &body).map_err(|e| e.0)?;
    let (status, answer) = crate::phone::nodes_signed(app, Method::PUT, path, body, Some(header)).await?;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(site_words(status, &answer))
    }
}

/* ── serving ─────────────────────────────────────────────────────── */

/// Who asks: a pass, a node the directory lists, or nobody. `Err` for a
/// credential that is there and does not hold.
fn caller(r: &Running, req: &Request<Body>, path: &str) -> Result<Who, ()> {
    let Some(held) = super::directory::current() else { return Ok(Who::Anonymous) };
    let dir = &held.checked;
    let now = super::now();
    if let Some(h) = req.headers().get(axum::http::header::AUTHORIZATION) {
        let pass_days = dir.directory.settings["pass_days"].as_u64().unwrap_or(7).clamp(1, 60);
        let taken = kryoto_serve::pass::from_header(h.to_str().map_err(|_| ())?, &dir.keys, now, pass_days).map_err(|_| ())?;
        return Ok(Who::Pass { session: taken.session, guest: taken.guest });
    }
    if let Some(h) = req.headers().get("x-kryoto-node") {
        let key = kryoto_serve::http::node_request(|hex| dir.nodes.iter().any(|n| n.node == hex), &r.node_hex, h.to_str().map_err(|_| ())?, path, now).ok_or(())?;
        return Ok(Who::Node { key });
    }
    Ok(Who::Anonymous)
}

async fn handle(r: Arc<Running>, tag: IpTag, req: Request<Body>) -> Response<Body> {
    let path = req.uri().path().to_string();
    if req.uri().query().is_some() || req.method() != Method::GET {
        return plain(StatusCode::NOT_FOUND);
    }
    if path == "/health" {
        let seq = super::directory::current().map(|h| h.checked.directory.seq);
        return json(StatusCode::OK, &serde_json::json!({ "node": r.node_hex, "version": env!("CARGO_PKG_VERSION"), "seq": seq }), "no-store");
    }
    let Some(key) = path.strip_prefix("/o/").map(str::to_string) else { return plain(StatusCode::NOT_FOUND) };
    let who = match caller(&r, &req, &path) {
        Ok(w) => w,
        Err(()) => return plain(StatusCode::UNAUTHORIZED),
    };
    let range = req.headers().get(axum::http::header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_string);
    let store = r.store.clone();
    let plan = tokio::task::spawn_blocking(move || store.plan(&key, range.as_deref())).await.ok().flatten();
    let Some(plan) = plan else { return plain(StatusCode::NOT_FOUND) };
    let ticket = match r.limits.admit(who, tag) {
        Ok(t) => t,
        Err(refusal) => return kryoto_serve::http::refused(refusal),
    };
    plan.serve(ticket, NoProgress).await
}

/* ── what downloads keep ─────────────────────────────────────────── */

/// For a KDN install while sharing is on: the release (its manifest id) and
/// where its checked bytes go. None while not sharing.
pub fn keeper_for(release: &str, manifest: &kryoto_depot::Manifest) -> Option<Keeper> {
    let r = running()?;
    let ranges = ranges_of(manifest);
    if !r.store.want(release, ranges) {
        return None;
    }
    Some(Keeper { store: r.store.clone(), release: release.to_string(), held_before: r.store.held(release) })
}

/// Checked bytes of one install, into the sharing folder.
pub struct Keeper {
    store: Arc<HeldStore>,
    release: String,
    held_before: bool,
}

impl Keeper {
    /// `bytes` of `key` at `offset`, every chunk in them already checked.
    /// Blocking file work.
    pub fn keep(&self, key: &str, offset: u64, bytes: &[u8]) {
        match self.store.keep(&self.release, key, offset, bytes) {
            Ok(_) => {}
            Err(kryoto_serve::held::KeepError::Full) => {}
            Err(e) => crate::logging::info("share", &format!("not kept for sharing: {e}")),
        }
    }

    /// The install is over: tell kryo.to soon when the release became held.
    pub fn done(&self) {
        if !self.held_before && self.store.held(&self.release) {
            if let Some(r) = running() {
                r.changed.notify_one();
            }
        }
    }
}

/* ── for Settings ────────────────────────────────────────────────── */

pub fn status<R: Runtime>(app: &AppHandle<R>) -> ShareStatus {
    let s = crate::settings::load(app);
    let Some(r) = running() else {
        return ShareStatus { state: "off".into(), upload_mbit: upload_mbit(&s), cap: cap_bytes(&s), ..ShareStatus::default() };
    };
    let (state, problem) = r.state.lock().unwrap_or_else(|p| p.into_inner()).clone();
    ShareStatus { state, problem, used: r.store.used(), cap: r.store.cap(), held: r.store.held_releases().len(), players: r.limits.players(), upload_mbit: upload_mbit(&s) }
}

/// Whether the tray should say it shares.
pub fn sharing() -> bool {
    running().is_some_and(|r| r.state.lock().unwrap_or_else(|p| p.into_inner()).0 == "sharing")
}

#[tauri::command(async)]
pub fn share_status(app: AppHandle) -> ShareStatus {
    status(&app)
}

/// Measure this PC's upload: a few MB of random bytes sent to a speed test,
/// timed. Mbit/s, kept in the settings for the cap's default.
#[tauri::command]
pub async fn share_measure_upload(app: AppHandle) -> Result<u32, String> {
    let mbit = measure_upload().await?;
    let mut s = crate::settings::load(&app);
    s.share_measured_up_mbit = mbit;
    crate::settings::write(&app, &s)?;
    settings_changed(&app);
    Ok(mbit)
}

/// Where the upload is measured: Cloudflare's public speed test, which takes
/// a body and throws it away. Nothing of the player's goes there, only
/// random bytes.
const SPEED_TEST: &str = "https://speed.cloudflare.com/__up";
const MEASURE_BYTES: usize = 8_000_000;

async fn measure_upload() -> Result<u32, String> {
    let mut body = vec![0u8; MEASURE_BYTES];
    getrandom::fill(&mut body).map_err(|_| "No randomness.".to_string())?;
    let client = crate::net::builder().timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    // A small one first, so the connection is open before the clock starts.
    let _ = client.post(SPEED_TEST).body(vec![0u8; 1000]).send().await;
    let started = Instant::now();
    let res = client.post(SPEED_TEST).body(body).send().await.map_err(|e| format!("The upload could not be measured: {}", crate::logging::why(&e)))?;
    if !res.status().is_success() {
        return Err(format!("The upload could not be measured (the speed test answered {}).", res.status().as_u16()));
    }
    Ok(mbit_of(MEASURE_BYTES as u64, started.elapsed()))
}

fn mbit_of(bytes: u64, took: Duration) -> u32 {
    let secs = took.as_secs_f64().max(0.05);
    ((bytes as f64 * 8.0 / 1_000_000.0) / secs).round().clamp(1.0, 100_000.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use kryoto_depot::nodes::Connect;

    #[test]
    fn sharing_needs_the_switch_the_law_answer_and_automatic() {
        let on = Settings { share: true, share_laws: true, ..Default::default() };
        assert!(wanted(&on));
        assert!(!wanted(&Settings { share_laws: false, ..on.clone() }), "never without the local-law answer");
        assert!(!wanted(&Settings { connect: Connect::Kryoto, ..on.clone() }), "only Kryoto's servers means no player connects here");
        assert!(!wanted(&Settings::default()), "off by default");
    }

    #[test]
    fn the_upload_cap_is_half_the_measured_upload_unless_set() {
        let s = |cap: Option<u32>, measured: u32| Settings { share_upload_mbit: cap, share_measured_up_mbit: measured, ..Default::default() };
        assert_eq!(upload_mbit(&s(None, 80)), 40);
        assert_eq!(upload_mbit(&s(None, 0)), UNMEASURED_MBIT);
        assert_eq!(upload_mbit(&s(Some(0), 80)), 0, "no cap");
        assert_eq!(upload_mbit(&s(Some(70), 80)), 70, "raised");
        assert_eq!(limit_config(&s(None, 80), 1).upload_bytes_per_sec, 40 * 125_000);
        assert!(limit_config(&s(Some(0), 80), 1).upload_bytes_per_sec > 1_000_000_000_000);
        assert_eq!(Settings::default().share_cap_gb, 100);
    }

    #[test]
    fn the_measured_speed_is_in_megabits() {
        assert_eq!(mbit_of(8_000_000, Duration::from_secs(1)), 64);
        assert_eq!(mbit_of(8_000_000, Duration::from_secs(64)), 1);
    }

    #[test]
    fn each_signed_request_has_its_own_time() {
        let (a, b) = (fresh_ts(), fresh_ts());
        assert!(b > a);
    }

    #[test]
    fn the_address_sent_is_https_to_the_port() {
        assert_eq!(address_of("198.51.100.7".parse().unwrap()), "https://198.51.100.7:7444");
        assert_eq!(address_of("2001:db8::1".parse().unwrap()), "https://[2001:db8::1]:7444");
        assert!(kryoto_depot::nodes::node_url_ok(&address_of("198.51.100.7".parse().unwrap())));
    }

    #[test]
    fn kryo_to_refusals_are_said_plainly() {
        assert!(site_words(422, &serde_json::json!({"error": "not_reachable"})).contains("could not reach this PC"));
        assert!(site_words(403, &serde_json::json!({"error": "laws_not_confirmed"})).contains("local laws"));
        assert!(site_words(422, &serde_json::json!({"error": "too_many_sharers"})).contains("3 PCs"));
    }
}
