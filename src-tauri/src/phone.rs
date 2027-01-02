//! The phone companion (Kryoto Mobile): this PC as something a phone can see
//! the library of and start games on.
//!
//! Two ways in, both carrying the same `PhoneSnapshot`:
//! - On this network: a small HTTP server (`serve`), paired once with a
//!   6-digit code, then a bearer token the phone keeps. Only runs while
//!   Settings > Phone > "On this network" is on.
//!
//! The phone also manages this PC from here: `control_download` (pause, resume,
//! cancel, clear) and `remove_game` (uninstall, or only unlist) are shared by
//! both ways in. It never sees install paths, launch options or custom art:
//! only what `PhoneGame` and `PhoneDownload` hold.

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{Request, State as AxumState};
use axum::http::{header::{AUTHORIZATION, ORIGIN}, HeaderMap, StatusCode};
use axum::middleware::{from_fn, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, Runtime, State};

use crate::achievements::{game_achievements, GameAchievement};
use crate::downloads::{self, Downloads};
use crate::{library, logging, settings};

const FIRST_PORT: u16 = 47821;
const LAST_PORT: u16 = 47830;
const CODE_LIFETIME: Duration = Duration::from_secs(10 * 60);
/// Wrong codes in a row from one address before it has to wait.
const MAX_FAILURES: u8 = 5;
/// How long an address that got the code wrong too often waits.
const WAIT_AFTER_FAILURES: Duration = Duration::from_secs(60);
/// Wrong codes from every address together that burn the code, so several
/// devices guessing at once still get only a few tries at a million codes.
const MAX_FAILURES_IN_ALL: u8 = 20;
/// `lastSeen` is written at most this often per phone.
const TOUCH_EVERY: u64 = 60;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneGame {
    pub id: String,
    pub title: String,
    pub slug: Option<String>,
    pub cover: Option<String>,
    pub header: Option<String>,
    pub playtime_seconds: u64,
    pub last_played: Option<u64>,
    pub added_at: u64,
    pub nsfw: bool,
    /// In the Library's Hidden group: out of the main list on the phone too.
    pub hidden: bool,
}

/// One of the PC's downloads (the fields Downloads shows, plus
/// art and what it is waiting on).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneDownload {
    pub id: String,
    pub slug: Option<String>,
    pub title: String,
    pub status: String,
    pub received: u64,
    pub total: Option<u64>,
    pub speed: u64,
    pub extracted: u64,
    pub extract_total: Option<u64>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub queue_order: u64,
    pub added_at: u64,
    /// The library game this download became, once installed: what Play starts.
    pub game_id: Option<String>,
    pub cover: Option<String>,
    pub nsfw: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneSnapshot {
    pub protocol: u8,
    pub install_id: String,
    pub name: String,
    pub version: String,
    pub os: String,
    pub games: Vec<PhoneGame>,
    pub running: Vec<String>,
    pub downloads: Vec<PhoneDownload>,
    /// Who is signed in to kryo.to on this PC, for a phone that is not.
    pub profile: Option<PhoneProfile>,
    /// The look this PC is using now, which the phone follows.
    pub look: Option<PhoneLook>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneProfile {
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub supporter: bool,
    pub kryos: Option<i64>,
    /// How many games are on each of the account's kryo.to lists, by status.
    pub counts: BTreeMap<String, u32>,
}

/// The PC's resolved look: what Kryoto Desktop stamps on its own window.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneLook {
    pub theme: String,
    pub palette: String,
    pub radius: String,
    pub font: String,
    #[serde(default)]
    pub season: Option<String>,
    #[serde(default)]
    pub reduced_motion: bool,
    /// Classic line icons instead of Kryoto's pixel ones (kryo.to, Appearance > Icons).
    #[serde(default)]
    pub classic_icons: bool,
    /// `shelf` or `classic` (kryo.to, Appearance > Design). Absent from older PCs.
    #[serde(default)]
    pub design: Option<String>,
    /// Shelf's options, only when not the default: `compact`, `more`, `solid`.
    #[serde(default)]
    pub density: Option<String>,
    #[serde(default)]
    pub contrast: Option<String>,
    #[serde(default)]
    pub transparency: Option<String>,
}

static PROFILE: Mutex<Option<PhoneProfile>> = Mutex::new(None);
static LOOK: Mutex<Option<PhoneLook>> = Mutex::new(None);

/// A short name made of letters, digits and dashes, else nothing.
fn token(v: &str) -> Option<String> {
    (!v.is_empty() && v.len() <= 24 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then(|| v.to_string())
}

/// Kryoto Desktop's own page tells us who is signed in (lib.rs `report_catalog_state`).
/// The same account reporting again keeps the list counts it had.
pub fn set_account(account: Option<PhoneProfile>) {
    let Ok(mut slot) = PROFILE.lock() else { return };
    *slot = account.map(|mut next| {
        next.avatar_url = https_only(next.avatar_url);
        next.counts = slot.as_ref().filter(|p| p.username == next.username).map(|p| p.counts.clone()).unwrap_or_default();
        next
    });
}

/// The account's saved games (`{ entries: [{ status }] }`), counted by list.
pub fn set_saved(saved: &serde_json::Value) {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for entry in saved["entries"].as_array().into_iter().flatten() {
        if let Some(status) = entry["status"].as_str().and_then(token) {
            *counts.entry(status).or_default() += 1;
        }
    }
    if let Ok(mut slot) = PROFILE.lock() {
        if let Some(p) = slot.as_mut() {
            p.counts = counts;
        }
    }
}

/// The window reports its resolved look whenever it changes.
#[tauri::command(async)]
pub fn phone_report_look(look: PhoneLook) {
    let clean = PhoneLook {
        theme: token(&look.theme).unwrap_or_else(|| "dark".into()),
        palette: token(&look.palette).unwrap_or_else(|| "monochrome".into()),
        radius: token(&look.radius).unwrap_or_else(|| "pill".into()),
        font: token(&look.font).unwrap_or_else(|| "teletext".into()),
        season: look.season.as_deref().and_then(token),
        reduced_motion: look.reduced_motion,
        classic_icons: look.classic_icons,
        design: Some(if look.design.as_deref() == Some("classic") { "classic" } else { "shelf" }.into()),
        density: look.density.filter(|v| v == "compact"),
        contrast: look.contrast.filter(|v| v == "more"),
        transparency: look.transparency.filter(|v| v == "solid"),
    };
    if let Ok(mut slot) = LOOK.lock() {
        *slot = Some(clean);
    }
}

/// Art the phone can fetch itself. A local file or a custom picture is not.
fn https_only(url: Option<String>) -> Option<String> {
    url.filter(|u| u.starts_with("https://"))
}

fn to_phone(g: library::LibraryGame) -> PhoneGame {
    PhoneGame {
        id: g.id,
        title: g.title,
        slug: g.slug,
        cover: https_only(g.cover),
        header: https_only(g.header),
        playtime_seconds: g.playtime_seconds,
        last_played: g.last_played,
        added_at: g.added_at,
        nsfw: g.nsfw,
        hidden: g.hidden,
    }
}

/// The library as the phone sees it. With `cap`, the most recently played
/// (then most recently added) `cap` games.
pub fn games(app: &AppHandle, cap: Option<usize>) -> Vec<PhoneGame> {
    let mut list: Vec<PhoneGame> = match library::library_list(app.clone()) {
        Ok(list) => list.iter().cloned().map(to_phone).collect(),
        Err(e) => {
            logging::error("phone", &format!("library: {e}"));
            Vec::new()
        }
    };
    if let Some(n) = cap {
        // `None` sorts below any `Some`, so reversing puts never-played last.
        list.sort_by(|a, b| b.last_played.cmp(&a.last_played).then(b.added_at.cmp(&a.added_at)));
        list.truncate(n);
    }
    list
}

pub fn snapshot(app: &AppHandle, cap: Option<usize>) -> PhoneSnapshot {
    PhoneSnapshot {
        protocol: 1,
        install_id: logging::install_id(app),
        name: sysinfo::System::host_name().unwrap_or_else(|| "Kryoto Desktop".into()),
        version: app.package_info().version.to_string(),
        os: format!("{} {}", std::env::consts::OS, sysinfo::System::os_version().unwrap_or_default()).trim().to_string(),
        games: games(app, cap),
        running: library::game_running(app.state::<library::Running>()),
        downloads: phone_downloads(app),
        profile: PROFILE.lock().ok().and_then(|p| p.clone()),
        look: LOOK.lock().ok().and_then(|l| l.clone()),
    }
}

/// The downloads as the phone sees them: the same list Downloads shows on the
/// PC, finished ones included until they are cleared there or on the phone.
fn phone_downloads(app: &AppHandle) -> Vec<PhoneDownload> {
    downloads::downloads_list(app.state::<Downloads>())
        .into_iter()
        .take(60)
        .map(|d| PhoneDownload {
            title: if d.meta.title.is_empty() { downloads::title_from_file(&d.file_name) } else { d.meta.title.clone() },
            status: serde_json::to_value(d.status).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
            cover: https_only(d.meta.header.clone().or(d.meta.cover.clone())),
            id: d.id,
            slug: d.slug,
            received: d.received,
            total: d.total,
            speed: d.speed,
            extracted: d.extracted,
            extract_total: d.extract_total,
            error: d.error,
            notice: d.notice,
            queue_order: d.queue_order,
            added_at: d.added_at,
            game_id: d.game_id,
            nsfw: d.meta.nsfw,
        })
        .collect()
}

// ---------------------------------------------------------------- pairing

#[derive(Default)]
struct Inner {
    port: Option<u16>,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    code: Option<(String, Instant)>,
    /// Wrong codes for the live code, from every address.
    failures: u8,
    /// Wrong codes in a row from each address, and when the last one came:
    /// one device on the network cannot use up the phone's tries.
    misses: HashMap<IpAddr, (u8, Instant)>,
}

#[derive(Default)]
pub struct PhoneState(Mutex<Inner>);

#[derive(Debug, PartialEq, Eq)]
enum CodeError {
    Wrong,
    /// This address got it wrong too often; others can still pair.
    Wait,
    TooMany,
}

fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|_| "The system random source failed.".to_string())?;
    Ok(b)
}

/// Six decimal digits, every value equally likely.
fn random_code() -> Result<String, String> {
    const LIMIT: u32 = 4_294_000_000; // the largest multiple of 1_000_000 below 2^32
    loop {
        let n = u32::from_le_bytes(random_bytes::<4>()?);
        if n < LIMIT {
            return Ok(format!("{:06}", n % 1_000_000));
        }
    }
}

/// Equal-length strings compared without stopping at the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

impl Inner {
    fn issue_code(&mut self, now: Instant) -> Result<String, String> {
        let code = random_code()?;
        self.code = Some((code.clone(), now));
        self.forget_failures();
        Ok(code)
    }

    fn forget_failures(&mut self) {
        self.failures = 0;
        self.misses.clear();
    }

    /// The live code, if any; an expired one is dropped.
    fn live_code(&mut self, now: Instant) -> Option<(&str, u64)> {
        if self.code.as_ref().is_some_and(|(_, at)| now.saturating_duration_since(*at) >= CODE_LIFETIME) {
            self.code = None;
        }
        self.code.as_ref().map(|(c, at)| (c.as_str(), CODE_LIFETIME.saturating_sub(now.saturating_duration_since(*at)).as_secs()))
    }

    /// A right code works once. The fifth wrong try in a row from one address
    /// makes that address wait a minute; the twentieth from anyone burns the code.
    fn take_code(&mut self, given: &str, from: IpAddr, now: Instant) -> Result<(), CodeError> {
        if let Some((count, at)) = self.misses.get(&from).copied() {
            if count >= MAX_FAILURES {
                if now.saturating_duration_since(at) < WAIT_AFTER_FAILURES {
                    return Err(CodeError::Wait);
                }
                self.misses.remove(&from);
            }
        }
        let right = self.live_code(now).is_some_and(|(c, _)| same(c, given.trim()));
        if right {
            self.code = None;
            self.forget_failures();
            return Ok(());
        }
        if self.code.is_none() {
            return Err(CodeError::Wrong);
        }
        self.failures += 1;
        if self.failures >= MAX_FAILURES_IN_ALL {
            self.code = None;
            self.forget_failures();
            return Err(CodeError::TooMany);
        }
        let (count, at) = self.misses.entry(from).or_insert((0, now));
        *count += 1;
        *at = now;
        if *count >= MAX_FAILURES {
            return Err(CodeError::Wait);
        }
        Err(CodeError::Wrong)
    }
}

fn lock(state: &PhoneState) -> std::sync::MutexGuard<'_, Inner> {
    state.0.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------- devices

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    name: String,
    token_hash: String,
    paired_at: u64,
    last_seen: u64,
}

/// One writer at a time; the file is small and read whole.
static DEVICES: Mutex<()> = Mutex::new(());

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn devices_file(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("phone-devices.json"))
}

fn read_devices(file: &std::path::Path) -> Result<Vec<Device>, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("Paired phones could not be read: {}", crate::logging::why(&e))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Paired phones could not be read: {e}")),
    }
}

fn write_devices(file: &std::path::Path, devices: &[Device]) -> Result<(), String> {
    use std::io::Write;
    let tmp = file.with_extension("json.tmp");
    let mut output = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    output.write_all(&serde_json::to_vec(devices).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    output.sync_all().map_err(|e| e.to_string())?;
    drop(output);
    std::fs::rename(tmp, file).map_err(|e| e.to_string())
}

fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn token_matches(stored_hash: &str, token: &str) -> bool {
    same(stored_hash, &token_hash(token))
}

fn clean_name(raw: &str) -> String {
    let name: String = raw.chars().filter(|c| !c.is_control()).collect();
    let name: String = name.trim().chars().take(60).collect();
    if name.is_empty() { "Phone".into() } else { name }
}

// ---------------------------------------------------------------- server

type Reply = (StatusCode, Json<serde_json::Value>);

fn fail(status: StatusCode, message: &str) -> Reply {
    (status, Json(serde_json::json!({ "error": message })))
}

fn parse<T: for<'a> Deserialize<'a>>(body: &str) -> Result<T, Reply> {
    serde_json::from_str(body).map_err(|_| fail(StatusCode::BAD_REQUEST, "Bad request."))
}

/// A web page, not the phone app: browsers send `Origin` on every POST from a
/// page (`no-cors` too) and `Sec-Fetch-*` on nearly every request. Kryoto
/// Mobile sends neither, since it calls from its native side (`net_request`
/// and its notifications), not from its webview.
fn from_a_browser(headers: &HeaderMap) -> bool {
    headers.contains_key(ORIGIN) || headers.contains_key("sec-fetch-site") || headers.contains_key("sec-fetch-mode")
}

/// Web pages get nothing here, so a page open on the PC or on this network
/// cannot use up the pairing code with wrong tries.
async fn refuse_browsers(request: Request, next: Next) -> Response {
    if from_a_browser(request.headers()) {
        return fail(StatusCode::FORBIDDEN, "Only Kryoto Mobile can use this.").into_response();
    }
    next.run(request).await
}

/// Who is asking: the paired phone whose token this is. Refreshes `lastSeen`.
fn authorize(app: &AppHandle, headers: &HeaderMap) -> Result<(), Reply> {
    let denied = || fail(StatusCode::UNAUTHORIZED, "Pair this phone again.");
    let token = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).ok_or_else(denied)?;
    let _guard = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    let file = devices_file(app).map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, &e))?;
    let mut devices = read_devices(&file).map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, &e))?;
    let now = now_secs();
    let device = devices.iter_mut().find(|d| token_matches(&d.token_hash, token)).ok_or_else(denied)?;
    if now.saturating_sub(device.last_seen) >= TOUCH_EVERY {
        device.last_seen = now;
        if let Err(e) = write_devices(&file, &devices) {
            logging::error("phone", &e);
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairBody {
    code: String,
    #[serde(default)]
    device_name: String,
}

#[derive(Deserialize)]
struct GameBody {
    id: String,
}

async fn pair(AxumState(app): AxumState<AppHandle>, axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<SocketAddr>, body: String) -> Reply {
    let body: PairBody = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let state = app.state::<PhoneState>();
    match lock(&state).take_code(&body.code, peer.ip(), Instant::now()) {
        Ok(()) => {}
        Err(CodeError::Wrong) => return fail(StatusCode::UNAUTHORIZED, "Wrong code."),
        // Same status as a burnt code. An app that shows its own words for 429
        // says to make a new code, and a new code ends the wait too.
        Err(CodeError::Wait) => return fail(StatusCode::TOO_MANY_REQUESTS, "Too many wrong codes. Wait a minute and try again."),
        Err(CodeError::TooMany) => return fail(StatusCode::TOO_MANY_REQUESTS, "Too many tries. Make a new code on the PC."),
    }
    let made = (|| -> Result<(String, String), String> {
        Ok((hex::encode(random_bytes::<32>()?), hex::encode(random_bytes::<8>()?)))
    })();
    let Ok((token, id)) = made else { return fail(StatusCode::INTERNAL_SERVER_ERROR, "The system random source failed.") };
    let now = now_secs();
    let device = Device { id, name: clean_name(&body.device_name), token_hash: token_hash(&token), paired_at: now, last_seen: now };
    let saved = (|| -> Result<(), String> {
        let _guard = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
        let file = devices_file(&app)?;
        let mut devices = read_devices(&file)?;
        devices.push(device.clone());
        write_devices(&file, &devices)
    })();
    if let Err(e) = saved {
        logging::error("phone", &e);
        return fail(StatusCode::INTERNAL_SERVER_ERROR, "Could not save the pairing.");
    }
    logging::info("phone", &format!("paired: {}", device.name));
    let snap = snapshot_light(&app);
    (StatusCode::OK, Json(serde_json::json!({ "token": token, "installId": snap.0, "name": snap.1 })))
}

fn snapshot_light(app: &AppHandle) -> (String, String) {
    (logging::install_id(app), sysinfo::System::host_name().unwrap_or_else(|| "Kryoto Desktop".into()))
}

async fn get_snapshot(AxumState(app): AxumState<AppHandle>, headers: HeaderMap) -> Reply {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    let for_task = app.clone();
    match tauri::async_runtime::spawn_blocking(move || snapshot(&for_task, None)).await {
        Ok(s) => (StatusCode::OK, Json(serde_json::to_value(s).unwrap_or_default())),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

fn game_id(body: &str) -> Result<String, Reply> {
    let GameBody { id } = parse(body)?;
    if id.is_empty() || id.len() > 80 {
        return Err(fail(StatusCode::BAD_REQUEST, "Which game?"));
    }
    Ok(id)
}

async fn play(AxumState(app): AxumState<AppHandle>, headers: HeaderMap, body: String) -> Reply {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    let id = match game_id(&body) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let entry = library::default_entry(&app, &id);
    match library::game_launch(app.clone(), app.state::<library::Running>(), id, entry, None).await {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))),
        Err(e) => fail(StatusCode::CONFLICT, &e),
    }
}

async fn stop(AxumState(app): AxumState<AppHandle>, headers: HeaderMap, body: String) -> Reply {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    let id = match game_id(&body) {
        Ok(id) => id,
        Err(r) => return r,
    };
    match library::game_stop(app.state::<library::Running>(), id) {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))),
        Err(e) => fail(StatusCode::CONFLICT, &e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ControlBody {
    id: String,
    action: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoveBody {
    id: String,
    #[serde(default)]
    delete_files: bool,
}

/// Pause, resume, cancel or clear one of this PC's downloads. Shared by the
/// phone on this network and by `remote.rs` for a phone through kryo.to.
pub fn control_download(app: &AppHandle, id: &str, action: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 80 {
        return Err("Invalid download ID.".into());
    }
    let current = downloads::snapshot(app, id).ok_or("That download is no longer in the list.")?;
    let state = app.state::<Downloads>();
    match action {
        "pause" | "resume" | "cancel" if current.status == downloads::Status::Installed => {
            return Err("That download has already finished transferring.".into());
        }
        "pause" => {
            // The PC's own Pause: a row that is unpacking or merging an update
            // stays so until its worker stops, and a failed one stays failed.
            downloads::download_pause(app.clone(), state, id.to_string());
            downloads::persist_checked(app)?;
        }
        "resume" => {
            downloads::download_resume(app.clone(), id.to_string())?;
            downloads::persist_checked(app)?;
        }
        "cancel" => {
            downloads::download_cancel(app.clone(), state, id.to_string());
            downloads::remote_control(app, id, downloads::Status::Canceled)?;
        }
        // Only a row that is finished, failed or cancelled can be cleared; the list is not a way to lose a running one.
        "remove" if matches!(current.status, downloads::Status::Installed | downloads::Status::Failed | downloads::Status::Canceled) => {
            downloads::download_remove(app.clone(), state, id.to_string());
        }
        "remove" => return Err("Cancel it first.".into()),
        _ => return Err("Unknown remote action.".into()),
    }
    Ok(())
}

/// A game that can be taken out of the library right now: it is there, and not running.
pub fn check_removable(app: &AppHandle, id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 80 {
        return Err("Invalid game ID.".into());
    }
    if !library::load(app)?.iter().any(|g| g.id == id) {
        return Err("That game is no longer in the library.".into());
    }
    if library::game_running(app.state::<library::Running>()).iter().any(|r| r == id) {
        return Err("Stop the game first.".into());
    }
    Ok(())
}

/// Take a game out of the library; with `delete_files`, uninstall it too. Says
/// whether files were deleted (a game Kryoto did not install is only
/// unlisted). Never deletes for good: what the Recycle Bin cannot take is
/// refused here, and asked about in Kryoto on the PC (safe_delete.rs).
pub async fn remove_game(app: &AppHandle, id: &str, delete_files: bool) -> Result<bool, String> {
    check_removable(app, id)?;
    library::library_remove(app.clone(), id.to_string(), delete_files, None, None, None).await
}

async fn downloads_control(AxumState(app): AxumState<AppHandle>, headers: HeaderMap, body: String) -> Reply {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    let ControlBody { id, action } = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match control_download(&app, &id, &action) {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))),
        Err(e) => fail(StatusCode::CONFLICT, &e),
    }
}

async fn library_remove(AxumState(app): AxumState<AppHandle>, headers: HeaderMap, body: String) -> Reply {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    let RemoveBody { id, delete_files } = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match remove_game(&app, &id, delete_files).await {
        Ok(deleted) => (StatusCode::OK, Json(serde_json::json!({ "ok": true, "deleted": deleted }))),
        Err(e) => fail(StatusCode::CONFLICT, &e),
    }
}

/// One achievement as the phone shows it. Only what the PC knows; the locked
/// picture is Steam's grey one when it lists it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PhoneAchievement {
    id: String,
    name: String,
    description: String,
    icon: Option<String>,
    unlocked: bool,
    unlocked_at: Option<u64>,
    hidden: bool,
    percent: Option<f32>,
}

fn phone_achievement(a: GameAchievement) -> PhoneAchievement {
    let GameAchievement { achievement: g, unlocked, unlocked_at } = a;
    let icon = if unlocked { g.icon } else { g.icon_gray.or(g.icon) };
    PhoneAchievement {
        name: if g.display_name.is_empty() { g.name.clone() } else { g.display_name },
        id: g.name,
        description: g.description,
        icon: https_only(icon),
        unlocked,
        unlocked_at,
        hidden: g.hidden,
        percent: g.percent,
    }
}

async fn achievements(AxumState(app): AxumState<AppHandle>, headers: HeaderMap, body: String) -> Reply {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    let id = match game_id(&body) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let list = match tokio::time::timeout(Duration::from_secs(20), game_achievements(app.clone(), id)).await {
        Ok(Ok(list)) => list,
        Ok(Err(e)) => return fail(StatusCode::CONFLICT, &e),
        Err(_) => return fail(StatusCode::CONFLICT, "The PC took too long to load achievements."),
    };
    let (unlocked, total) = (list.unlocked, list.total);
    let achievements: Vec<PhoneAchievement> = list.list.into_iter().map(phone_achievement).collect();
    (StatusCode::OK, Json(serde_json::json!({ "achievements": achievements, "unlocked": unlocked, "total": total })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SlugBody {
    slug: String,
    /// kryo.to's Turnstile token, solved on the phone. Without one the PC can
    /// only send the player to the game's page.
    #[serde(default)]
    turnstile_token: Option<String>,
}

/// A kryo.to game slug: lowercase letters, digits and dashes.
pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty() && slug.len() <= 160 && slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn download(AxumState(app): AxumState<AppHandle>, headers: HeaderMap, body: String) -> Reply {
    if let Err(r) = authorize(&app, &headers) {
        return r;
    }
    let SlugBody { slug, turnstile_token } = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if !valid_slug(&slug) {
        return fail(StatusCode::BAD_REQUEST, "Which game?");
    }
    match start_download(&app, &slug, turnstile_token.as_deref().filter(|t| !t.is_empty() && t.len() <= 4096)).await {
        Ok(title) => (StatusCode::OK, Json(serde_json::json!({ "ok": true, "title": title }))),
        Err(e) => fail(StatusCode::CONFLICT, &e),
    }
}

/// What kryo.to hands this PC for a game's current release.
pub enum Minted {
    /// Our own file: a link minted for this PC's network.
    Link { url: String, title: String },
    /// Only on mirrors: the first page this app can download from.
    Mirror { page: String },
}

/// Why no link came back. `Challenge` is the check only a window can pass;
/// `SignedOut` is kryo.to not knowing this app's account (signed out in the
/// Store, or a sign-in that ran out), which kryo.to answers with the same
/// `challenge_failed` and which the app used to read as the window's check.
pub enum MintError {
    Challenge,
    SignedOut,
    Other(String),
}

/// What a download says when the app is not signed in to kryo.to.
pub const SIGNED_OUT: &str = "Sign in to kryo.to in Kryoto Desktop (the Store's top right): the download carries on by itself once you are signed in.";

impl From<String> for MintError {
    fn from(e: String) -> Self {
        MintError::Other(e)
    }
}

/// kryo.to as the account signed in to the Store: a client, the site's
/// address and the Store's cookie, so a request counts as this PC's app.
pub struct Session {
    pub client: reqwest::Client,
    pub endpoint: String,
    cookie: String,
    /// kryo.to's session itself, when signed in: sent as `Authorization:
    /// Bearer` on `/api/games/<slug>/downloads`, so kryo.to's API gate counts
    /// the call against this account's allowance rather than the network's.
    token: Option<String>,
    /// The Store holds kryo.to's session cookie: without it kryo.to cannot
    /// count a mint as this install's (a guest), and only the check can.
    signed_in: bool,
}

impl Session {
    /// kryo.to's session is in the Store: the app is signed in.
    pub fn signed_in(&self) -> bool {
        self.signed_in
    }

    pub fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.client.get(format!("{}{path}", self.endpoint)).header(reqwest::header::COOKIE, &self.cookie)
    }
}

/// kryo.to as the Store's account, or as a guest (`Session::signed_in`).
pub fn session<R: Runtime>(app: &AppHandle<R>) -> Result<Session, String> {
    session_over(app, None)
}

/// The same, connecting from `local` (`0.0.0.0` or `::`): a link minted over
/// one address family is bound to that family's network, so the download
/// that follows goes the same way (downloads.rs `family`, KB-0072).
pub fn session_over<R: Runtime>(app: &AppHandle<R>, local: Option<std::net::IpAddr>) -> Result<Session, String> {
    let endpoint = settings::catalog_endpoint(&settings::load(app));
    let base = url::Url::parse(&endpoint).map_err(|e| e.to_string())?;
    let found: Vec<(String, String, Option<i64>)> = crate::system::store_cookies(app, base.clone())
        .map(|jar| jar.iter().map(|c| (c.name().to_string(), c.value().to_string(), c.expires_datetime().map(|t| t.unix_timestamp()))).collect())
        .unwrap_or_default();
    // Only kryo.to's session signs the app in (`session_cookie`). A guest
    // still gets a session with the Store's other cookies: its mint waits for
    // a sign-in (`mint_release`) unless the page's own check came with it.
    let token = found.iter().filter(|(name, value, _)| name == SESSION_COOKIE && !value.trim().is_empty()).max_by_key(|(_, _, expires)| expires.unwrap_or(i64::MAX)).map(|(_, value, _)| value.clone());
    let (cookie, signed_in) = match session_cookie(&found) {
        Some(cookie) => (cookie, true),
        None => (found.iter().map(|(name, value, _)| format!("{name}={value}")).collect::<Vec<_>>().join("; "), false),
    };
    // Over the same handshake as the download that follows (net.rs
    // `kryoto_tls`): on a network that cuts kryo.to by name the mint went out
    // plain and failed, or left by another way than the download, and the
    // link it got was then refused as made for another network (KB-0072).
    let client = crate::net::kryoto_tls(&endpoint, crate::net::builder())
        .user_agent(app_user_agent())
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .local_address(local)
        .build()
        .map_err(|e| e.to_string())?;
    let token = token.filter(|_| signed_in);
    Ok(Session { client, endpoint, cookie, token, signed_in })
}

/// What a request from the phone that needs an account says.
pub const SIGN_IN_FIRST: &str = "Sign in to kryo.to in Kryoto Desktop first.";

/// Downloads that stopped for a sign-in, retried once there is one, and
/// whether Sign in has opened for them yet.
static WAITING_FOR_SIGN_IN: Mutex<(Vec<String>, bool)> = Mutex::new((Vec::new(), false));

/// Download `id` needs an account: it carries on by itself when kryo.to
/// reports one (`signed_in_again`), instead of sitting on an error. With
/// `open_sign_in` the shell opens Sign in too (once for a batch); an add-on
/// passes `false`, since its game's download window opens instead.
pub fn wait_for_sign_in<R: Runtime>(app: &AppHandle<R>, id: &str, open_sign_in: bool) {
    let open = {
        let Ok(mut waiting) = WAITING_FOR_SIGN_IN.lock() else { return };
        let (ids, opened) = &mut *waiting;
        if !ids.iter().any(|w| w == id) {
            ids.push(id.to_string());
        }
        let open = open_sign_in && !*opened;
        *opened |= open;
        open
    };
    if open {
        let _ = tauri::Emitter::emit_to(app, "main", "sign-in-for-download", ());
    }
}

/// Whether the Store's last report had an account (`account_reported`).
static REPORTED_SIGNED_IN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The Store's page said who is signed in, or that nobody is. On a sign-in
/// (nobody before, an account now) the downloads that waited for one go
/// again. Only then: a row whose session kryo.to does not take while the page
/// shows an account would otherwise be minted and refused on every report.
pub fn account_reported(app: &AppHandle, signed_in: bool) {
    let before = REPORTED_SIGNED_IN.swap(signed_in, std::sync::atomic::Ordering::SeqCst);
    if signed_in && !before {
        signed_in_again(app);
    }
}

/// kryo.to reports an account: the downloads that waited for one go again.
fn signed_in_again(app: &AppHandle) {
    let ids = WAITING_FOR_SIGN_IN.lock().map(|mut w| std::mem::take(&mut *w).0).unwrap_or_default();
    for id in ids {
        if let Err(e) = crate::downloads::download_resume(app.clone(), id.clone()) {
            logging::info("download", &format!("{id}: not retried after signing in: {e}"));
        }
    }
}

/// kryo.to's session from the Store, when signed in: the `Authorization:
/// Bearer` of a `/api/games/<slug>/downloads` call made without `Session`.
/// Reads the cookie directly without constructing a full `reqwest::Client`.
pub fn bearer<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let endpoint = settings::catalog_endpoint(&settings::load(app));
    let base = url::Url::parse(&endpoint).ok()?;
    let jar = crate::system::store_cookies(app, base)?;
    jar.iter()
        .filter(|c| c.name() == SESSION_COOKIE && !c.value().trim().is_empty())
        .max_by_key(|c| c.expires_datetime().map(|t| t.unix_timestamp()).unwrap_or(i64::MAX))
        .map(|c| c.value().to_string())
}

/// kryo.to's session cookie (kryo.to lib/session.ts `SESSION_COOKIE`).
const SESSION_COOKIE: &str = "kryo_session";

/// This app's user agent for kryo.to, with the system in it the way a
/// browser's has: kryo.to's download check logs and counts by it, and
/// `KryotoDesktop/x.y.z` alone read as "an unrecognised OS".
pub fn app_user_agent() -> String {
    let system = if cfg!(windows) {
        "Windows NT 10.0; Win64; x64"
    } else if cfg!(target_os = "linux") {
        "X11; Linux x86_64"
    } else {
        "Unknown"
    };
    format!("Mozilla/5.0 ({system}) KryotoDesktop/{}", env!("CARGO_PKG_VERSION"))
}

/// The `Cookie` header that signs this app in, or `None` with no session.
///
/// The Store's web view keeps other cookies for kryo.to too (Cloudflare's,
/// the page's own settings), and they stay there after signing out. Any
/// cookie at all used to count as signed in: a signed-out Store let the
/// add-on card queue its add-ons, kryo.to answered each mint
/// `challenge_failed` for want of a session, and the row stopped on "a check
/// only its download window can pass" (KB-0326; 2026-11-21: every such report
/// on 0.3.10 and 0.3.11 came from an install with nobody signed in). So the
/// session must be there. kryo.to reads the first `kryo_session` it is sent,
/// so with two (an old one left beside a new sign-in) only the one that lasts
/// longest, the newest, goes; the other cookies go as they are (the preview
/// pass, the adult-content choice).
pub(crate) fn session_cookie(cookies: &[(String, String, Option<i64>)]) -> Option<String> {
    let session = cookies
        .iter()
        .filter(|(name, value, _)| name == SESSION_COOKIE && !value.trim().is_empty())
        .max_by_key(|(_, _, expires)| expires.unwrap_or(i64::MAX))?;
    let rest = cookies.iter().filter(|(name, _, _)| name != SESSION_COOKIE);
    Some(std::iter::once(session).chain(rest).map(|(name, value, _)| format!("{name}={value}")).collect::<Vec<_>>().join("; "))
}

/// `/api/games/<slug>/downloads` as the signed-in app, which kryo.to answers
/// with the links (an anonymous caller may get the metadata only).
pub async fn listing(session: &Session, slug: &str) -> Result<serde_json::Value, String> {
    let mut req = session.get(&format!("/api/games/{slug}/downloads"));
    if let Some(token) = &session.token {
        req = req.bearer_auth(token);
    }
    req.send()
        .await
        .map_err(|e| format!("Could not reach kryo.to: {}", crate::logging::why(&e)))?
        .error_for_status()
        .map_err(|e| match e.status().map(|s| s.as_u16()) {
            Some(code) if crate::catalog_gone::says_gone(code) => NO_SUCH_GAME.to_string(),
            code => format!("kryo.to answered {}.", code.unwrap_or(0)),
        })?
        .json()
        .await
        .map_err(|e| e.to_string())
}

/// What `listing` says for a game kryo.to took off (404 or 410).
const NO_SUCH_GAME: &str = "kryo.to has no such game.";

/// A game's `/api/games/<slug>/downloads` for the shell (src/lib/library.ts
/// `fetchGameApi`), asked here so a signed-in call carries the account's
/// session as `Authorization: Bearer` without the page ever holding it.
/// Answers kryo.to's status and body as it gave them.
#[tauri::command(async)]
pub async fn catalog_downloads(app: AppHandle, slug: String) -> Result<(u16, String), String> {
    if slug.is_empty() || slug.len() > 160 || !slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err("Not a game.".into());
    }
    let s = session(&app)?;
    let mut req = s.get(&format!("/api/games/{slug}/downloads"));
    if let Some(token) = &s.token {
        req = req.bearer_auth(token);
    }
    let res = req.send().await.map_err(|e| format!("Could not reach kryo.to: {}", crate::logging::why(&e)))?;
    let status = res.status().as_u16();
    Ok((status, res.text().await.map_err(|e| e.to_string())?))
}

/// Whether `listing`'s error means the game is gone from kryo.to (catalog_gone.rs).
pub fn listing_says_gone(error: &str) -> bool {
    error == NO_SUCH_GAME
}

/// A link to one release of ours (a game's build or one of its add-ons),
/// minted for this PC's network: the same checks as a press in the Store.
pub async fn mint_release<R: Runtime>(app: &AppHandle<R>, session: &Session, release_id: &str, turnstile_token: Option<&str>) -> Result<String, MintError> {
    if release_id.is_empty() || !release_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("kryo.to sent a release without an ID.".to_string().into());
    }
    // Signed out (a guest): kryo.to mints for this app only for an account
    // (it answers 401 sign_in_required). Said without a request it would
    // refuse and log; the download waits for the sign-in (downloads.rs
    // `signed_out`, `wait_for_sign_in`).
    if !session.signed_in && turnstile_token.is_none() {
        return Err(MintError::SignedOut);
    }
    let install = logging::install_id(app);
    let (mut status, mut body) = post_mint(session, release_id, &install, turnstile_token, None).await?;
    // A new account (or one seen on many PCs) proves a moment of work before
    // it gets a link (kryo.to lib/download-gate.ts): done here, silently, and
    // asked again. A proof that was not taken (expired, used) gets one more
    // try. Without it every add-on of a day-old account stopped on "a check
    // only its download window can pass".
    for _ in 0..2 {
        if !crate::proof::asked_for(status, body["error"].as_str()) {
            break;
        }
        let proof = prove(session, &install).await?;
        (status, body) = post_mint(session, release_id, &install, turnstile_token, Some(&proof)).await?;
    }
    if !(200..300).contains(&status) {
        return Err(mint_refusal(status, &body));
    }
    let link = body["url"].as_str().and_then(|u| url::Url::parse(u).ok()).ok_or("kryo.to did not send a download link.".to_string())?;
    if !crate::downloads::is_ours(&link, &settings::load(app)) {
        return Err("That download does not come from Kryoto.".to_string().into());
    }
    Ok(link.to_string())
}

/// What kryo.to said to `POST /api/games/<slug>/kdn` (kdn.rs `access`).
pub enum KdnAccess {
    /// The release's manifest, key, and where its objects are.
    Granted(serde_json::Value),
    /// KDN is not for this account, this release or this server now (signed
    /// out, the `kdn` flag, no store, an archive release): the mirrors' archive
    /// instead. With kryo.to's own words when the player is to choose.
    Refused(String, Option<crate::downloads::Locked>),
}

/// Access to one KDN release for this PC's network, with the same attestation
/// as a download link (signed in, this install, a proof of work when asked).
/// `base` is where kryo.to is (debug builds: the local stand-in).
pub async fn kdn_access<R: Runtime>(app: &AppHandle<R>, base: &str, slug: &str, release_id: &str) -> Result<KdnAccess, String> {
    let Some((status, body)) = attested_post(app, &format!("{base}/api/games/{slug}/kdn"), &serde_json::json!({ "release": release_id })).await? else {
        return Ok(KdnAccess::Refused("sign_in".into(), None));
    };
    match status {
        200..=299 => Ok(KdnAccess::Granted(body)),
        401 | 403 | 404 | 409 => Ok(KdnAccess::Refused(body["error"].as_str().unwrap_or("refused").to_string(), crate::downloads::Locked::of(&body))),
        // kdn_off from a server without a store says so for good; anything else is passing.
        503 if body["error"].as_str() == Some("kdn_off") => Ok(KdnAccess::Refused("kdn_off".into(), None)),
        code => Err(format!("kryo.to answered {code}.")),
    }
}

/// Links to a KDN release's stored objects (`POST /api/games/<slug>/kdn/objects`,
/// kdn.rs `links_of`), asked for as the release itself is. None when signed out.
pub async fn kdn_objects<R: Runtime>(app: &AppHandle<R>, url: &str, body: &serde_json::Value) -> Result<Option<(u16, serde_json::Value)>, String> {
    attested_post(app, url, body).await
}

/// Tell kryo.to which stored pieces of a KDN release arrived damaged or were
/// missing (`POST /api/games/<slug>/kdn/report`, body in kdn.rs `report_body`).
/// kryo.to reads the objects again itself, so one PC's report proves nothing
/// by itself. The answer's status; none when signed out.
pub async fn kdn_report<R: Runtime>(app: &AppHandle<R>, base: &str, slug: &str, body: &serde_json::Value) -> Result<Option<u16>, String> {
    Ok(attested_post(app, &format!("{base}/api/games/{slug}/kdn/report"), body).await?.map(|(status, _)| status))
}

/// A POST to kryo.to's Kryoto Nodes routes (`/api/nodes/pass`,
/// `/api/nodes/receipts`, `/api/nodes/report`): as the signed-in account when
/// there is one, as a guest otherwise (a guest's pass has lower limits).
pub async fn nodes_post<R: Runtime>(app: &AppHandle<R>, path: &str, json: &serde_json::Value) -> Result<(u16, serde_json::Value), String> {
    let session = session(app)?;
    let mut req = session.client.post(format!("{}{path}", session.endpoint)).header("x-kryo-install", logging::install_id(app)).json(json);
    if !session.cookie.is_empty() {
        req = req.header(reqwest::header::COOKIE, &session.cookie);
    }
    if let Some(token) = &session.token {
        req = req.bearer_auth(token);
    }
    let res = req.send().await.map_err(|e| format!("Could not reach kryo.to: {}", crate::logging::why(&e)))?;
    Ok(answer_of(res).await)
}

/// A request to kryo.to's sharing routes (`/api/nodes/share/*`) as the
/// signed-in account, with `X-Kryoto-Node` when given (made by the caller over
/// exactly `body`, the bytes sent). Never as a guest: sharing needs an account.
pub async fn nodes_signed<R: Runtime>(app: &AppHandle<R>, method: reqwest::Method, path: &str, body: Vec<u8>, node_header: Option<String>) -> Result<(u16, serde_json::Value), String> {
    let session = session(app)?;
    if !session.signed_in {
        return Err("Sign in to Kryoto to share.".into());
    }
    let mut req = session
        .client
        .request(method, format!("{}{path}", session.endpoint))
        .header("x-kryo-install", logging::install_id(app))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header(reqwest::header::COOKIE, &session.cookie)
        .body(body);
    if let Some(token) = &session.token {
        req = req.bearer_auth(token);
    }
    if let Some(h) = node_header {
        req = req.header("x-kryoto-node", h);
    }
    let res = req.send().await.map_err(|e| format!("Could not reach kryo.to: {}", crate::logging::why(&e)))?;
    Ok(answer_of(res).await)
}

/// Whether the Store holds a signed-in session (no request made).
pub fn signed_in<R: Runtime>(app: &AppHandle<R>) -> bool {
    session(app).is_ok_and(|s| s.signed_in)
}

/// A POST kryo.to takes only from a signed-in app: this account, this
/// install, and a proof of work when it asks for one. None when signed out.
async fn attested_post<R: Runtime>(app: &AppHandle<R>, url: &str, json: &serde_json::Value) -> Result<Option<(u16, serde_json::Value)>, String> {
    let session = session(app)?;
    if !session.signed_in {
        return Ok(None);
    }
    let install = logging::install_id(app);
    let post = |proof: Option<String>| {
        let mut req = session
            .client
            .post(url)
            .header(reqwest::header::COOKIE, &session.cookie)
            .header("x-kryo-install", &install)
            .json(json);
        if let Some(token) = &session.token {
            req = req.bearer_auth(token);
        }
        if let Some(proof) = proof {
            req = req.header(crate::proof::HEADER, proof);
        }
        req
    };
    let send = |req: reqwest::RequestBuilder| async move {
        let res = req.send().await.map_err(|e| format!("Could not reach kryo.to: {}", crate::logging::why(&e)))?;
        Ok::<_, String>(answer_of(res).await)
    };
    let (mut status, mut body) = send(post(None)).await?;
    for _ in 0..2 {
        if !crate::proof::asked_for(status, body["error"].as_str()) {
            break;
        }
        let proof = prove(&session, &install).await.map_err(|e| match e {
            MintError::Other(text) => text,
            MintError::SignedOut => SIGNED_OUT.to_string(),
            MintError::Challenge => "kryo.to asked for its check.".to_string(),
        })?;
        (status, body) = send(post(Some(proof))).await?;
    }
    Ok(Some((status, body)))
}

/// One `POST /api/download/v/<release>`: its status and its JSON.
async fn post_mint(session: &Session, release_id: &str, install: &str, turnstile_token: Option<&str>, proof: Option<&str>) -> Result<(u16, serde_json::Value), String> {
    let mut req = session
        .client
        .post(format!("{}/api/download/v/{release_id}", session.endpoint))
        .header(reqwest::header::COOKIE, &session.cookie)
        .header("x-kryo-install", install)
        .json(&match turnstile_token {
            Some(token) => serde_json::json!({ "turnstileToken": token }),
            None => serde_json::json!({}),
        });
    if let Some(proof) = proof {
        req = req.header(crate::proof::HEADER, proof);
    }
    let response = req.send().await.map_err(|e| format!("Could not reach kryo.to: {}", crate::logging::why(&e)))?;
    Ok(answer_of(response).await)
}

/// A response's status and JSON. Cloudflare's own answers in front of
/// kryo.to are HTML, so they are named here: its challenge page
/// (`cf-mitigated: challenge`) as `cf_challenge`, any other page of its own
/// (a firewall block) as `edge_refused`.
async fn answer_of(response: reqwest::Response) -> (u16, serde_json::Value) {
    let status = response.status().as_u16();
    let challenged = response.headers().get("cf-mitigated").and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("challenge"));
    let body: serde_json::Value = response.json().await.unwrap_or_default();
    let body = match (challenged, body.is_object()) {
        (true, _) => serde_json::json!({ "error": "cf_challenge" }),
        (false, false) if !(200..300).contains(&status) => serde_json::json!({ "error": "edge_refused" }),
        _ => body,
    };
    (status, body)
}

/// What a refused mint means. Only Cloudflare's check (`challenge_failed`,
/// `challenge_required`, or Cloudflare's own challenge page) is the one only
/// a window can pass; the rest are said as they are.
///
/// Until 0.3.12 every other 403 was read as that check too. In the four days
/// to 2026-11-21 kryo.to logged 98 refused mints from this app's own
/// requests, every one `attested=no_session`: kryo.to did not know the
/// account (KB-0326), which a sign-in fixes and the window does not.
fn mint_refusal(status: u16, body: &serde_json::Value) -> MintError {
    match (status, body["error"].as_str()) {
        // Direct downloads turned off for everyone but supporters (an
        // owner switch while the servers are full): the site's own words,
        // and the game's mirrors are still there in Kryoto Desktop.
        (403, Some("supporter_required")) => MintError::Other(crate::downloads::SUPPORTER_REQUIRED.to_string()),
        (_, error) if crate::proof::asked_for(status, error) => MintError::Other("kryo.to did not take this PC's proof. Retry in a moment.".into()),
        // kryo.to would have let a signed-in app through without the check
        // (lib/download-gate.ts): it fell back to the check because it does
        // not know this app's session.
        (403, Some("challenge_failed")) if body["attested"].as_str() == Some("no_session") => MintError::SignedOut,
        (403, Some("challenge_failed" | "challenge_required" | "cf_challenge")) => MintError::Challenge,
        (403, Some("edge_refused")) => MintError::Other(
            "Cloudflare, which kryo.to sits behind, turned this PC's request away. Press Retry in a few minutes; a VPN or proxy can cause it.".into(),
        ),
        (403, error) => MintError::Other(
            body["message"].as_str().map(str::to_string).unwrap_or_else(|| format!("kryo.to refused the link ({}).", error.unwrap_or("no reason given"))),
        ),
        // `sign_in_required`: the same as a session kryo.to does not know.
        (401, _) => MintError::SignedOut,
        (429, _) => MintError::Other("Too many downloads started. Wait a moment.".into()),
        (404, _) => MintError::Other("That build is no longer on Kryoto's filehost.".into()),
        (code, Some("edge_refused")) => MintError::Other(format!("kryo.to answered {code}.")),
        (_, Some(text)) => MintError::Other(text.to_string()),
        (code, None) => MintError::Other(format!("kryo.to answered {code}.")),
    }
}

/// A proof of work for this account: a challenge from kryo.to, solved
/// (proof.rs), as the `x-kryo-pow` value.
async fn prove(session: &Session, install: &str) -> Result<String, MintError> {
    let res = session
        .get(crate::proof::CHALLENGE_PATH)
        .header("x-kryo-install", install)
        .send()
        .await
        .map_err(|e| format!("Could not reach kryo.to: {}", crate::logging::why(&e)))?;
    let (status, body) = answer_of(res).await;
    if !(200..300).contains(&status) {
        return Err(mint_refusal(status, &body));
    }
    Ok(crate::proof::answer(&body).await?)
}

/// Ask kryo.to for a game's current release with the account signed in here,
/// as this PC's install (the same checks as a press in the Store): the link
/// it mints for this PC, or a mirror when `mirrors` allows one. Links run
/// out, so a queue asks for each one when its turn comes (downloads.rs).
pub async fn mint<R: Runtime>(app: &AppHandle<R>, slug: &str, turnstile_token: Option<&str>, mirrors: bool) -> Result<Minted, MintError> {
    mint_with(app, &session(app)?, slug, turnstile_token, mirrors).await
}

/// `mint`, as `session` (over one address family, say).
pub async fn mint_with<R: Runtime>(app: &AppHandle<R>, session: &Session, slug: &str, turnstile_token: Option<&str>, mirrors: bool) -> Result<Minted, MintError> {
    mint_version(app, session, slug, None, turnstile_token, mirrors).await
}

/// `mint_with` for one build of the game (`version`, as kryo.to names it),
/// or the current one when `None`: a download of an older build picked on the
/// page gets a fresh link for that build, not for the newest.
pub async fn mint_version<R: Runtime>(
    app: &AppHandle<R>,
    session: &Session,
    slug: &str,
    version: Option<&str>,
    turnstile_token: Option<&str>,
    mirrors: bool,
) -> Result<Minted, MintError> {
    let listing = listing(session, slug).await?;
    let title = listing["title"].as_str().unwrap_or(slug).to_string();
    let release = pick_release(&listing, version).ok_or("This game has no release to download right now.".to_string())?;
    let links: Vec<&str> = release["links"].as_array().into_iter().flatten().filter_map(|l| l["url"].as_str()).collect();
    if !links.iter().any(|u| u.starts_with("/api/download/v/")) {
        if !mirrors {
            return Err("This game is only on mirrors. Download it in Kryoto Desktop itself.".to_string().into());
        }
        let page = links.iter().find(|u| crate::resolvers::classify(u).is_some()).ok_or("This game is only on mirrors Kryoto cannot download from by itself. Open its page in the Store.".to_string())?;
        return Ok(Minted::Mirror { page: page.to_string() });
    }
    let release_id = release["id"].as_str().unwrap_or_default();
    let url = mint_release(app, session, release_id, turnstile_token).await?;
    Ok(Minted::Link { url, title })
}

/// The release `version` in a `/api/games/<slug>/downloads` answer, else the
/// one players get now; never an archived one.
fn pick_release<'a>(listing: &'a serde_json::Value, version: Option<&str>) -> Option<&'a serde_json::Value> {
    let live = || listing["releases"].as_array().into_iter().flatten().filter(|r| r["archived"].as_bool() != Some(true));
    version
        .and_then(|v| live().find(|r| r["version"].as_str() == Some(v)))
        .or_else(|| live().find(|r| r["primary"].as_bool() == Some(true)))
}

/// What the phone's Download does: exactly what Download does in Kryoto
/// Desktop's own Store. Returns the game's title.
pub async fn start_download(app: &AppHandle, slug: &str, turnstile_token: Option<&str>) -> Result<String, String> {
    // A KDN release needs no link: its turn asks for it, or for a mirror.
    if let Some(title) = crate::kdn::start(app, slug, None).await? {
        logging::info("phone", &format!("download queued from a phone: {title}"));
        return Ok(title);
    }
    match mint(app, slug, turnstile_token, false).await {
        Ok(Minted::Link { url, title }) => {
            crate::downloads::enqueue_url(app, url, Some(slug.to_string()), Some(title.clone()))?;
            logging::info("phone", &format!("download queued from a phone: {title}"));
            Ok(title)
        }
        Ok(Minted::Mirror { .. }) => Err("This game is only on mirrors. Download it in Kryoto Desktop itself.".into()),
        Err(MintError::Other(e)) => Err(e),
        Err(MintError::SignedOut) => Err(SIGN_IN_FIRST.into()),
        Err(MintError::Challenge) => {
            // Only a browser that renders kryo.to's challenge can pass it, so
            // this PC cannot ask for the link itself. Put the game's page
            // in front of the player on the PC: its Download button solves
            // the check, and the Store's download is queued by the app.
            let opened = crate::navigate_catalog(app.clone(), format!("/game/{slug}")).is_ok();
            if opened {
                crate::system::show_main(app);
                Err("kryo.to wants a check only the PC's own window can pass. The game's page is open in Kryoto Desktop: press Download there.".into())
            } else {
                Err("kryo.to wants a check only the PC's own window can pass. Press Download on the game's page in Kryoto Desktop.".into())
            }
        }
    }
}

fn router(app: AppHandle) -> Router {
    Router::new()
        .route("/v1/info", get(|AxumState(app): AxumState<AppHandle>| async move {
            Json(serde_json::json!({ "protocol": 1, "installId": logging::install_id(&app) }))
        }))
        .route("/v1/pair", post(pair))
        .route("/v1/snapshot", get(get_snapshot))
        .route("/v1/play", post(play))
        .route("/v1/stop", post(stop))
        .route("/v1/download", post(download))
        .route("/v1/downloads", post(downloads_control))
        .route("/v1/library/remove", post(library_remove))
        .route("/v1/achievements", post(achievements))
        .layer(from_fn(refuse_browsers))
        .with_state(app)
        .layer(axum::middleware::from_fn(only_by_address))
}

/// What a request names as this PC: an IP address, as Settings > Phone shows,
/// or `localhost`, with or without a port. A web page that reached
/// this PC by pointing its own domain here (DNS rebinding) names that domain.
fn names_an_address(host: &str) -> bool {
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') || name.ends_with(']') => (name, Some(port)),
        _ => (host, None),
    };
    let name = name.strip_prefix('[').and_then(|n| n.strip_suffix(']')).unwrap_or(name);
    port.is_none_or(|p| p.parse::<u16>().is_ok()) && (name.eq_ignore_ascii_case("localhost") || name.parse::<IpAddr>().is_ok())
}

/// Requests that call this PC by a name get nothing. Browsers always say the
/// host; a request that names none is not from a web page and goes on.
async fn only_by_address(request: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    let host = request.headers().get(axum::http::header::HOST).map(|h| h.to_str().unwrap_or_default());
    if host.is_some_and(|h| !names_an_address(h)) {
        return axum::response::IntoResponse::into_response(fail(StatusCode::FORBIDDEN, "Use this PC's address, not a name."));
    }
    next.run(request).await
}

/// Listen on the first free port from 47821. Already running: the same port.
fn start(app: &AppHandle) -> Result<u16, String> {
    let state = app.state::<PhoneState>();
    let mut inner = lock(&state);
    if let Some(port) = inner.port {
        return Ok(port);
    }
    let mut bound = None;
    for port in FIRST_PORT..=LAST_PORT {
        match std::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)) {
            Ok(l) => {
                bound = Some((l, port));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => continue,
            Err(e) => return Err(format!("Could not listen for phones: {e}")),
        }
    }
    let (listener, port) = bound.ok_or("Ports 47821 to 47830 are all in use.")?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let listener = match tokio::net::TcpListener::from_std(listener) {
            Ok(l) => l,
            Err(e) => return logging::error("phone", &e.to_string()),
        };
        // Each request knows the address it came from: wrong codes count per device.
        let served = axum::serve(listener, router(app).into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(async move {
            let _ = rx.await;
        });
        if let Err(e) = served.await {
            logging::error("phone", &e.to_string());
        }
    });
    inner.port = Some(port);
    inner.shutdown = Some(tx);
    logging::info("phone", &format!("listening on port {port}"));
    Ok(port)
}

fn stop_server(app: &AppHandle) {
    let state = app.state::<PhoneState>();
    let mut inner = lock(&state);
    if let Some(tx) = inner.shutdown.take() {
        let _ = tx.send(());
    }
    inner.port = None;
    inner.code = None;
    inner.forget_failures();
}

/// At launch: listen again if the player left it on.
pub fn start_if_enabled(app: &AppHandle) {
    if settings::load(app).phone_lan {
        if let Err(e) = start(app) {
            logging::error("phone", &e);
        }
    }
}

// ---------------------------------------------------------------- commands

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedPhone {
    id: String,
    name: String,
    paired_at: u64,
    last_seen: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneStatus {
    lan: bool,
    addresses: Vec<String>,
    code: Option<String>,
    code_expires_in: Option<u64>,
    /// What the QR code on the PC holds: this PC's addresses and the live code.
    pair_uri: Option<String>,
    devices: Vec<PairedPhone>,
    /// When Kryoto Mobile last reached this PC through kryo.to (Unix ms), not
    /// over this network. None when no phone has, or kryo.to has not said.
    remote_seen_at: Option<u64>,
}

/// A private-network address (10/8, 172.16/12, 192.168/16): where a phone on
/// the same Wi-Fi can reach this PC. Loopback, link-local and public ones are not.
fn is_lan(ip: Ipv4Addr) -> bool {
    ip.is_private()
}

/// The address this PC would use to reach the internet: the real Wi-Fi or
/// Ethernet one, as opposed to a VirtualBox, VMware or WSL adapter that is
/// also private but that a phone cannot reach. Connecting a UDP socket only
/// picks a route; nothing is sent.
fn preferred_address() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if is_lan(v4) => Some(v4),
        _ => None,
    }
}

/// Every private address with `preferred` first, then the rest in order.
fn rank(mut found: Vec<Ipv4Addr>, preferred: Option<Ipv4Addr>, port: u16) -> Vec<String> {
    found.sort();
    found.dedup();
    if let Some(p) = preferred {
        if let Some(at) = found.iter().position(|a| *a == p) {
            let best = found.remove(at);
            found.insert(0, best);
        }
    }
    found.into_iter().map(|a| format!("{a}:{port}")).collect()
}

fn addresses(port: u16) -> Vec<String> {
    let networks = sysinfo::Networks::new_with_refreshed_list();
    let found = networks
        .values()
        .flat_map(|n| n.ip_networks().iter().map(|ip| ip.addr))
        .filter_map(|ip| match ip {
            IpAddr::V4(v4) if is_lan(v4) => Some(v4),
            _ => None,
        })
        .collect();
    rank(found, preferred_address(), port)
}

/// The QR carries a one-use LAN code, private addresses and this PC's identity
/// for authenticated account fallback when the phone cannot reach those addresses.
fn pair_uri(addresses: &[String], code: &str, install_id: &str) -> Option<String> {
    if code.is_empty() {
        return None;
    }
    let hosts: String = addresses.iter().map(|a| format!("&h={a}")).collect();
    Some(format!("kryoto://pair?c={code}{hosts}&i={install_id}"))
}

#[tauri::command(async)]
pub fn phone_status(app: AppHandle, state: State<'_, PhoneState>) -> Result<PhoneStatus, String> {
    let s = settings::load(&app);
    let (port, code) = {
        let mut inner = lock(&state);
        let code = inner.live_code(Instant::now()).map(|(c, left)| (c.to_string(), left));
        (inner.port, code)
    };
    let devices = {
        let _guard = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
        read_devices(&devices_file(&app)?)?
    };
    let addresses = port.map(addresses).unwrap_or_default();
    Ok(PhoneStatus {
        lan: s.phone_lan,
        pair_uri: code.as_ref().and_then(|(c, _)| pair_uri(&addresses, c, &logging::install_id(&app))),
        addresses,
        code_expires_in: code.as_ref().map(|(_, left)| *left),
        code: code.map(|(c, _)| c),
        devices: devices.into_iter().map(|d| PairedPhone { id: d.id, name: d.name, paired_at: d.paired_at, last_seen: d.last_seen }).collect(),
        remote_seen_at: *crate::remote::PHONE_SEEN.lock().unwrap_or_else(|e| e.into_inner()),
    })
}

fn persist(app: &AppHandle, change: impl FnOnce(&mut settings::Settings)) -> Result<(), String> {
    let mut s = settings::load(app);
    change(&mut s);
    settings::write(app, &s)
}

#[tauri::command(async)]
pub fn phone_set_lan(app: AppHandle, state: State<'_, PhoneState>, on: bool) -> Result<(), String> {
    if on {
        start(&app)?;
        if let Err(e) = persist(&app, |s| s.phone_lan = true) {
            stop_server(&app);
            return Err(e);
        }
        lock(&state).issue_code(Instant::now())?;
    } else {
        persist(&app, |s| s.phone_lan = false)?;
        stop_server(&app);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn phone_new_code(state: State<'_, PhoneState>) -> Result<String, String> {
    let mut inner = lock(&state);
    if inner.port.is_none() {
        return Err("Turn on \"On this network\" first.".into());
    }
    inner.issue_code(Instant::now())
}

#[tauri::command(async)]
pub fn phone_revoke(app: AppHandle, id: String) -> Result<(), String> {
    let _guard = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    let file = devices_file(&app)?;
    let mut devices = read_devices(&file)?;
    devices.retain(|d| d.id != id);
    write_devices(&file, &devices)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// kryo.to's download check tells the app and its system by the user agent
    /// (kryo.to lib/client.ts, osOf in the download route).
    #[test]
    fn the_app_says_what_it_runs_on() {
        let ua = app_user_agent();
        assert!(ua.contains(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION"))), "{ua}");
        if cfg!(windows) {
            assert!(ua.contains("Windows"), "{ua}");
        } else if cfg!(target_os = "linux") {
            assert!(ua.contains("Linux"), "{ua}");
        }
    }

    /// A fresh link for a download of an older build is for that build.
    #[test]
    fn a_picked_build_is_minted_again_as_itself() {
        let listing = serde_json::json!({ "releases": [
            { "id": "3", "version": "1.2", "primary": true },
            { "id": "2", "version": "1.1", "primary": false },
            { "id": "1", "version": "1.0", "primary": false, "archived": true },
        ] });
        let id = |v: Option<&str>| pick_release(&listing, v).and_then(|r| r["id"].as_str());
        assert_eq!(id(None), Some("3"));
        assert_eq!(id(Some("1.1")), Some("2"));
        // Archived (mirrors only) or gone: the current build.
        assert_eq!(id(Some("1.0")), Some("3"));
        assert_eq!(id(Some("0.9")), Some("3"));
    }

    /// Only Cloudflare's check is the one the window must pass; a proof of
    /// work or the supporters switch is said as what it is.
    #[test]
    fn only_the_cloudflare_check_wants_the_window() {
        let refusal = |status: u16, error: &str| mint_refusal(status, &serde_json::json!({ "error": error }));
        assert!(matches!(refusal(403, "challenge_failed"), MintError::Challenge));
        assert!(matches!(refusal(403, "challenge_required"), MintError::Challenge));
        assert!(matches!(refusal(403, "pow_required"), MintError::Other(_)));
        assert!(matches!(refusal(403, "pow_invalid"), MintError::Other(_)));
        assert!(matches!(refusal(403, "supporter_required"), MintError::Other(e) if e == crate::downloads::SUPPORTER_REQUIRED));
        assert!(matches!(refusal(401, "unauthorized"), MintError::SignedOut));
    }

    /// Only `listing`'s answer for a game taken off kryo.to (404 or 410) marks
    /// it gone (catalog_gone.rs); a site having trouble does not.
    #[test]
    fn only_a_missing_game_reads_as_gone_from_its_listing() {
        assert!(listing_says_gone(NO_SUCH_GAME));
        for other in ["kryo.to answered 500.", "kryo.to answered 403.", "Could not reach kryo.to: timed out"] {
            assert!(!listing_says_gone(other), "{other}");
        }
    }

    /// kryo.to's `challenge_failed` for an app it does not know the account
    /// of (`attested: no_session`, every such refusal logged in the four
    /// days to 2026-11-21) is a sign-in, not the window's check; Cloudflare's
    /// own challenge page is the check; anything else says what it is.
    #[test]
    fn a_refusal_for_want_of_a_session_asks_for_a_sign_in() {
        let refused = |body: serde_json::Value| mint_refusal(403, &body);
        assert!(matches!(refused(serde_json::json!({ "error": "challenge_failed", "codes": ["missing-input-response"], "attested": "no_session" })), MintError::SignedOut));
        assert!(matches!(refused(serde_json::json!({ "error": "challenge_failed", "attested": "turnstile_mode" })), MintError::Challenge));
        assert!(matches!(refused(serde_json::json!({ "error": "cf_challenge" })), MintError::Challenge));
        assert!(matches!(refused(serde_json::json!({ "error": "edge_refused" })), MintError::Other(e) if e.starts_with("Cloudflare")));
        assert!(matches!(refused(serde_json::json!({ "error": "banned", "message": "This account cannot download." })), MintError::Other(e) if e == "This account cannot download."));
        assert!(matches!(refused(serde_json::json!({})), MintError::Other(e) if e.contains("no reason given")));
        assert!(matches!(mint_refusal(502, &serde_json::json!({ "error": "edge_refused" })), MintError::Other(e) if e == "kryo.to answered 502."));
    }

    /// Signed out, the Store keeps kryo.to's other cookies: they are not a
    /// sign-in. With two sessions the newest goes first, and alone.
    #[test]
    fn only_a_session_cookie_signs_the_app_in() {
        let c = |n: &str, v: &str, e: Option<i64>| (n.to_string(), v.to_string(), e);
        assert_eq!(session_cookie(&[c("cf_clearance", "x", None), c("kryo_nsfw", "1", None)]), None);
        assert_eq!(session_cookie(&[c("kryo_session", " ", None)]), None);
        assert_eq!(
            session_cookie(&[c("kryo_nsfw", "1", None), c("kryo_session", "old", Some(100)), c("kryo_session", "new", Some(200))]).as_deref(),
            Some("kryo_session=new; kryo_nsfw=1")
        );
    }

    fn issued(now: Instant) -> (Inner, String) {
        let mut inner = Inner::default();
        let code = inner.issue_code(now).unwrap();
        (inner, code)
    }

    #[test]
    fn code_is_six_digits() {
        for _ in 0..200 {
            let code = random_code().unwrap();
            assert_eq!(code.len(), 6);
            assert!(code.bytes().all(|b| b.is_ascii_digit()), "{code}");
        }
    }

    const PHONE: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
    const OTHER: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 66));

    fn wrong_for(code: &str) -> &'static str {
        if code == "000000" { "000001" } else { "000000" }
    }

    #[test]
    fn right_code_works_once() {
        let now = Instant::now();
        let (mut inner, code) = issued(now);
        assert_eq!(inner.take_code(&code, PHONE, now), Ok(()));
        assert_eq!(inner.take_code(&code, PHONE, now), Err(CodeError::Wrong));
    }

    /// Another device on the network guessing makes only itself wait: the
    /// phone being paired still gets in with the right code.
    #[test]
    fn five_wrong_tries_make_only_that_address_wait() {
        let now = Instant::now();
        let (mut inner, code) = issued(now);
        let wrong = wrong_for(&code);
        for _ in 0..4 {
            assert_eq!(inner.take_code(wrong, OTHER, now), Err(CodeError::Wrong));
        }
        assert_eq!(inner.take_code(wrong, OTHER, now), Err(CodeError::Wait));
        // Waiting, even the right code is not tried for it.
        assert_eq!(inner.take_code(&code, OTHER, now + Duration::from_secs(30)), Err(CodeError::Wait));
        assert_eq!(inner.take_code(&code, PHONE, now + Duration::from_secs(30)), Ok(()));
    }

    #[test]
    fn the_wait_ends_after_a_minute() {
        let now = Instant::now();
        let (mut inner, code) = issued(now);
        let wrong = wrong_for(&code);
        for _ in 0..5 {
            let _ = inner.take_code(wrong, PHONE, now);
        }
        let later = now + WAIT_AFTER_FAILURES;
        // A fresh count: four more wrong tries before the next wait.
        for _ in 0..4 {
            assert_eq!(inner.take_code(wrong, PHONE, later), Err(CodeError::Wrong));
        }
        assert_eq!(inner.take_code(&code, PHONE, later), Ok(()));
    }

    /// However many addresses guess, the code takes twenty wrong tries in all.
    #[test]
    fn twenty_wrong_tries_from_anyone_burn_the_code() {
        let now = Instant::now();
        let (mut inner, code) = issued(now);
        let wrong = wrong_for(&code);
        for i in 1..20 {
            assert_eq!(inner.take_code(wrong, IpAddr::V4(Ipv4Addr::new(10, 0, 0, i)), now), Err(CodeError::Wrong));
        }
        assert_eq!(inner.take_code(wrong, OTHER, now), Err(CodeError::TooMany));
        // The right code no longer works either.
        assert_eq!(inner.take_code(&code, PHONE, now), Err(CodeError::Wrong));
        // One address, waiting a minute between rounds, gets there too.
        let (mut inner, code) = issued(now);
        let wrong = wrong_for(&code);
        let results: Vec<_> = (0..20u64).map(|i| inner.take_code(wrong, OTHER, now + WAIT_AFTER_FAILURES * (i / 5) as u32)).collect();
        assert_eq!(results.iter().filter(|r| **r == Err(CodeError::Wait)).count(), 3);
        assert_eq!(results.last(), Some(&Err(CodeError::TooMany)));
    }

    /// What a page's `fetch(..., { mode: 'no-cors', method: 'POST' })` sends is
    /// refused; what the phone app sends, with either content type, is not.
    #[test]
    fn requests_from_web_pages_are_told_apart() {
        let headers = |pairs: &[(&'static str, &'static str)]| {
            let mut h = HeaderMap::new();
            for (k, v) in pairs {
                h.insert(*k, v.parse().unwrap());
            }
            h
        };
        assert!(from_a_browser(&headers(&[("origin", "https://evil.example"), ("content-type", "text/plain;charset=UTF-8")])));
        assert!(from_a_browser(&headers(&[("origin", "null")])));
        assert!(from_a_browser(&headers(&[("sec-fetch-mode", "no-cors")])));
        assert!(from_a_browser(&headers(&[("sec-fetch-site", "cross-site")])));
        assert!(!from_a_browser(&headers(&[("content-type", "text/plain;charset=UTF-8")])));
        assert!(!from_a_browser(&headers(&[("content-type", "application/json"), ("authorization", "Bearer x")])));
        assert!(!from_a_browser(&HeaderMap::new()));
    }

    #[test]
    fn a_right_code_resets_the_count() {
        let now = Instant::now();
        let (mut inner, code) = issued(now);
        let wrong = wrong_for(&code);
        for _ in 0..4 {
            let _ = inner.take_code(wrong, PHONE, now);
        }
        let _ = inner.take_code(wrong, OTHER, now);
        assert_eq!(inner.take_code(&code, PHONE, now), Ok(()));
        assert_eq!(inner.failures, 0);
        assert!(inner.misses.is_empty());
    }

    #[test]
    fn a_new_code_forgets_who_got_the_last_one_wrong() {
        let now = Instant::now();
        let (mut inner, code) = issued(now);
        for _ in 0..5 {
            let _ = inner.take_code(wrong_for(&code), PHONE, now);
        }
        let code = inner.issue_code(now).unwrap();
        assert_eq!(inner.take_code(&code, PHONE, now), Ok(()));
    }

    #[test]
    fn expired_code_is_rejected() {
        let now = Instant::now();
        let (mut inner, code) = issued(now);
        let later = now + CODE_LIFETIME;
        assert_eq!(inner.take_code(&code, PHONE, later), Err(CodeError::Wrong));
        assert!(inner.live_code(later).is_none());
    }

    /// A page that pointed its own domain at this PC names that domain as the
    /// host; the phone names one of the addresses it was given.
    #[test]
    fn only_requests_naming_an_address_are_answered() {
        for ok in ["192.168.1.5:47821", "192.168.1.5", "127.0.0.1:47821", "localhost:47821", "LOCALHOST", "[::1]:47821", "[::1]"] {
            assert!(names_an_address(ok), "{ok}");
        }
        for no in ["evil.example:47821", "evil.example", "192.168.1.5.nip.io:47821", "localhost.evil.example", "my-pc.local:47821", "", "192.168.1.5:", "192.168.1.5:99999", "[::1]:x", "1.2.3.4:80:80"] {
            assert!(!names_an_address(no), "{no}");
        }
    }

    #[test]
    fn token_hash_accepts_the_token_and_rejects_others() {
        let stored = token_hash("a".repeat(64).as_str());
        assert!(token_matches(&stored, &"a".repeat(64)));
        assert!(!token_matches(&stored, &"b".repeat(64)));
        assert!(!token_matches(&stored, ""));
    }

    #[test]
    fn only_private_ranges_are_lan_addresses() {
        for ok in ["10.0.0.5", "172.16.0.1", "192.168.1.5"] {
            assert!(is_lan(ok.parse().unwrap()), "{ok}");
        }
        for no in ["127.0.0.1", "169.254.1.1", "8.8.8.8", "172.32.0.1"] {
            assert!(!is_lan(no.parse().unwrap()), "{no}");
        }
    }

    #[test]
    fn only_plain_slugs_reach_the_download_path() {
        assert!(valid_slug("stellar-blade"));
        assert!(valid_slug("2077"));
        for bad in ["", "Stellar-Blade", "a/b", "a b", "../x", "x?y=1", &"a".repeat(161)] {
            assert!(!valid_slug(bad), "{bad}");
        }
    }

    #[test]
    fn the_phone_gets_the_signed_in_account_with_list_counts_and_https_avatar_only() {
        let who = |avatar: &str, supporter: bool, kryos: Option<i64>| PhoneProfile { username: "sink".into(), display_name: Some("SIN.K//".into()), avatar_url: Some(avatar.into()), supporter, kryos, counts: BTreeMap::new() };
        set_account(Some(who("http://insecure/a.png", true, Some(12))));
        set_saved(&serde_json::json!({ "entries": [{ "status": "playing" }, { "status": "playing" }, { "status": "plan" }, { "status": "bad status!" }] }));
        let p = PROFILE.lock().unwrap().clone().unwrap();
        assert_eq!((p.username.as_str(), p.supporter, p.kryos), ("sink", true, Some(12)));
        assert_eq!(p.avatar_url, None);
        assert_eq!(p.counts.get("playing"), Some(&2));
        assert_eq!(p.counts.get("plan"), Some(&1));
        assert_eq!(p.counts.len(), 2);
        // The same account reporting again keeps its counts; signing out clears everything.
        set_account(Some(who("https://x/a.png", false, None)));
        assert_eq!(PROFILE.lock().unwrap().as_ref().unwrap().counts.get("playing"), Some(&2));
        set_account(None);
        assert!(PROFILE.lock().unwrap().is_none());
    }

    #[test]
    fn the_look_a_phone_follows_is_cleaned() {
        phone_report_look(PhoneLook { theme: "dark".into(), palette: "amber".into(), radius: "x\"><script>".into(), font: "".into(), season: Some("bad season".into()), reduced_motion: true, classic_icons: false, design: Some("x".into()), density: Some("compact".into()), contrast: Some("x\"><".into()), transparency: None });
        let look = LOOK.lock().unwrap().clone().unwrap();
        assert_eq!((look.palette.as_str(), look.radius.as_str(), look.font.as_str()), ("amber", "pill", "teletext"));
        assert_eq!(look.season, None);
        assert!(look.reduced_motion);
        assert_eq!(look.design.as_deref(), Some("shelf"));
        assert_eq!((look.density.as_deref(), look.contrast.as_deref(), look.transparency.as_deref()), (Some("compact"), None, None));
    }

    #[test]
    fn the_route_to_the_internet_comes_first_and_the_rest_follow_in_order() {
        let a = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        let found = vec![a("192.168.56.1"), a("192.168.1.166"), a("10.0.0.2"), a("192.168.1.166")];
        assert_eq!(rank(found.clone(), Some(a("192.168.1.166")), 47821), ["192.168.1.166:47821", "10.0.0.2:47821", "192.168.56.1:47821"]);
        // No known route, or one that is not among the addresses: plain order.
        assert_eq!(rank(found.clone(), None, 47821), ["10.0.0.2:47821", "192.168.1.166:47821", "192.168.56.1:47821"]);
        assert_eq!(rank(found, Some(a("172.16.0.9")), 47821)[0], "10.0.0.2:47821");
    }

    #[test]
    fn the_qr_text_carries_the_code_and_every_address() {
        let both = vec!["192.168.1.5:47821".to_string(), "10.0.0.2:47822".to_string()];
        assert_eq!(pair_uri(&both, "042517", "test-install").as_deref(), Some("kryoto://pair?c=042517&h=192.168.1.5:47821&h=10.0.0.2:47822&i=test-install"));
        // Account fallback still works without an address; a live code is required.
        assert_eq!(pair_uri(&[], "042517", "test-install").as_deref(), Some("kryoto://pair?c=042517&i=test-install"));
        assert_eq!(pair_uri(&both, "", "test-install"), None);
    }

    #[test]
    fn phone_names_are_tidied() {
        assert_eq!(clean_name("  Pixel\u{7}  9 "), "Pixel  9");
        assert_eq!(clean_name("\n\t "), "Phone");
        assert_eq!(clean_name(&"x".repeat(100)).len(), 60);
    }

    #[test]
    fn art_that_is_not_https_stays_on_the_pc() {
        assert_eq!(https_only(Some("https://kryo.to/a.jpg".into())), Some("https://kryo.to/a.jpg".into()));
        assert_eq!(https_only(Some("http://kryo.to/a.jpg".into())), None);
        assert_eq!(https_only(Some("kryoto-art://x".into())), None);
        assert_eq!(https_only(None), None);
    }

    #[test]
    fn achievement_maps_for_the_phone() {
        let steam = |icon: Option<&str>, gray: Option<&str>, display: &str| GameAchievement {
            achievement: kryoto_repair::achievements::Achievement {
                name: "ACH_ONE".into(),
                display_name: display.into(),
                description: "Do it.".into(),
                hidden: true,
                icon: icon.map(String::from),
                icon_gray: gray.map(String::from),
                percent: Some(12.5),
            },
            unlocked: false,
            unlocked_at: None,
        };
        let locked = phone_achievement(steam(Some("https://cdn/a.jpg"), Some("https://cdn/g.jpg"), ""));
        assert_eq!((locked.id.as_str(), locked.name.as_str()), ("ACH_ONE", "ACH_ONE"));
        assert_eq!(locked.icon.as_deref(), Some("https://cdn/g.jpg"));
        let mut done = steam(Some("https://cdn/a.jpg"), Some("https://cdn/g.jpg"), "One");
        done.unlocked = true;
        done.unlocked_at = Some(5);
        let done = phone_achievement(done);
        assert_eq!((done.name.as_str(), done.icon.as_deref(), done.unlocked_at), ("One", Some("https://cdn/a.jpg"), Some(5)));
        assert_eq!(phone_achievement(steam(Some("http://cdn/a.jpg"), None, "One")).icon, None);
    }
}
