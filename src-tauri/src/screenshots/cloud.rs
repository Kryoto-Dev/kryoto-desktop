//! Screenshots on the account: a supporter perk (kryo.to `lib/cloud-shots.ts`,
//! behind the `cloud_screenshots` flag). The pictures this PC takes from the
//! moment the perk is first seen here go up to the account, and the ones
//! taken on the player's other PCs show on the Screenshots page.
//!
//! - **Uploading** reuses what cloud saves do (saves/api.rs): kryo.to signs a
//!   PUT for each file's exact MD5 and length (the picture and the thumbnail
//!   this PC already made for it), this PC sends the bytes straight to
//!   storage, and claim checks what landed. A picture kryo.to already keeps
//!   (the same bytes) is not sent again.
//! - **Nothing is ever pruned to make room.** A full account keeps what it
//!   has; new pictures stay on this PC until the player removes some.
//! - **Deleting is at once and everywhere.** Deleting a picture this PC sent
//!   also deletes the account's copy; deleting on kryo.to or another PC drops
//!   this PC's cached copy at the next look, and the original here is never
//!   sent again. The original file on the PC that took it is never touched
//!   by a sync: only the player deletes their files.
//! - **Showing** another PC's pictures goes through the `kimg` scheme like
//!   local ones (`kryoto-shot://full/cloud:<id>`): the window's rules allow no
//!   other image address. They are fetched once through the short-lived links
//!   kryo.to signs and kept in the app's cache.
//!
//! State is `cloud-shots.json` in the app's data folder: which account it is
//! for, since when pictures go up, which of this PC's pictures are on the
//! account, and which are not to be sent again.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::saves::api::{account_http, storage_client, web_address, ApiError};

const STATE_FILE: &str = "cloud-shots.json";
const CACHE_DIR: &str = "cloud-shots";
/// The most one pass sends, so a pass never runs for long.
const PER_PASS: usize = 40;
/// The most pictures one request removes (kryo.to takes up to 500).
const DELETE_AT_ONCE: usize = 200;
/// The largest picture this PC fetches from the account (Sponsor's cap is 60 MB).
const MAX_FETCH: u64 = 64 * 1024 * 1024;
/// A token that names a picture on the account rather than a file here.
pub const CLOUD_TOKEN: &str = "cloud:";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct Kept {
    id: String,
    sha256: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct State {
    /// The kryo.to account this is about. Signing in as another starts over.
    account: String,
    /// Unix seconds: pictures taken from then on go up. 0 until the perk is
    /// first seen on this PC; pictures from before stay on this PC.
    since: u64,
    /// This PC's pictures on the account, by token.
    uploaded: BTreeMap<String, Kept>,
    /// Pictures (by SHA-256) never to send: removed from the account
    /// elsewhere, or larger than the rank allows for one.
    skip: BTreeSet<String>,
    /// This PC's pictures `skip` is about, by token: passed over by name, so
    /// a pass does not read and hash them all from the disk again.
    held: BTreeSet<String>,
}

impl State {
    /// A picture is not on the account and is not to be sent again.
    fn hold(&mut self, token: &str, sha256: String) {
        self.uploaded.remove(token);
        self.held.insert(token.to_string());
        self.skip.insert(sha256);
    }

    /// Forget the pictures the account no longer has. Only those known
    /// `before` the list was asked for: one sent while the answer was on its
    /// way is not in it, and is not gone.
    fn drop_gone(&mut self, before: &BTreeSet<String>, listed: &BTreeSet<&str>) {
        let gone: Vec<(String, String)> = self
            .uploaded
            .iter()
            .filter(|(_, k)| before.contains(&k.id) && !listed.contains(k.id.as_str()))
            .map(|(t, k)| (t.clone(), k.sha256.clone()))
            .collect();
        for (token, sha256) in gone {
            self.hold(&token, sha256);
        }
    }
}

static STATE_LOCK: Mutex<()> = Mutex::new(());
static PASSING: AtomicBool = AtomicBool::new(false);
/// A picture was taken while a pass ran: run another when it ends.
static AGAIN: AtomicBool = AtomicBool::new(false);
/// Where each listed picture can be fetched, from the last list: id -> links.
static LINKS: Mutex<BTreeMap<String, Links>> = Mutex::new(BTreeMap::new());

#[derive(Debug, Clone)]
struct Links {
    thumb: Option<String>,
    full: Option<String>,
    sha256: String,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn state_path<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    Some(app.path().app_data_dir().ok()?.join(STATE_FILE))
}

fn load<R: Runtime>(app: &AppHandle<R>) -> State {
    state_path(app).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn store<R: Runtime>(app: &AppHandle<R>, state: &State) {
    let Some(path) = state_path(app) else { return };
    let tmp = path.with_extension("json.tmp");
    let ok = path.parent().map(std::fs::create_dir_all).transpose().is_ok()
        && serde_json::to_vec_pretty(state).ok().is_some_and(|b| std::fs::write(&tmp, b).is_ok());
    if ok {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Change the state under the lock: read, change, write.
fn update<R: Runtime, T>(app: &AppHandle<R>, f: impl FnOnce(&mut State) -> T) -> T {
    let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = load(app);
    let out = f(&mut state);
    store(app, &state);
    out
}

fn cache_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    Some(app.path().app_cache_dir().ok()?.join(CACHE_DIR))
}

/// An id kryo.to gave: digits only, so it is safe in a file name.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 19 && id.bytes().all(|b| b.is_ascii_digit())
}

/* ── what a picture is ─────────────────────────────────────────────── */

/// A PNG's or a JPEG's width and height, from its header. Pure, for the tests.
pub fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some((w, h));
    }
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    // JPEG: walk the segments to the first frame header (SOF0-SOF15, not DHT, JPG or DAC).
    let mut i = 2;
    while i + 9 < bytes.len() {
        if bytes[i] != 0xFF {
            return None;
        }
        let marker = bytes[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
            let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
            return Some((w, h));
        }
        if len < 2 {
            return None;
        }
        i += 2 + len;
    }
    None
}

fn format_of(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some("png")
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("jpeg")
    } else {
        None
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn md5_base64(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    base64::engine::general_purpose::STANDARD.encode(Md5::digest(bytes))
}

/* ── kryo.to ───────────────────────────────────────────────────────── */

struct Client {
    http: reqwest::Client,
    base: String,
    cookie: String,
}

impl Client {
    fn new<R: Runtime>(app: &AppHandle<R>) -> Result<Client, ApiError> {
        // Screenshots go to kryo.to only: a Patchbay server or a folder on this PC keeps saves, not these.
        let (http, base, cookie) = account_http(app)?;
        Ok(Client { http, base, cookie })
    }

    /// The answer's status and body.
    async fn send(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<(u16, Value), ApiError> {
        let mut req = self.http.request(method, format!("{}{path}", self.base)).header("cookie", &self.cookie);
        if let Some(body) = body {
            req = req.json(&body);
        }
        let res = req.send().await.map_err(|e| ApiError::Other(format!("Could not reach kryo.to: {e}")))?;
        let status = res.status().as_u16();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        match status {
            200..=299 => Ok((status, body)),
            401 => Err(ApiError::SignedOut),
            404 => Err(ApiError::Off),
            403 if body.get("perk").and_then(Value::as_bool) == Some(false) => Err(ApiError::NoPerk),
            429 => Err(ApiError::Limited),
            _ => Ok((status, body)),
        }
    }
}

fn message(body: &Value) -> String {
    body.get("error").and_then(Value::as_str).unwrap_or("kryo.to could not do that.").to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Allowance {
    pub total_bytes: u64,
    pub max_shot_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Usage {
    pub bytes: u64,
    pub shots: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Listed {
    id: String,
    slug: Option<String>,
    title: String,
    taken_at: u64,
    width: u32,
    height: u32,
    bytes: u64,
    sha256: String,
    machine: String,
    on_profile: bool,
    thumb_url: Option<String>,
    full_url: Option<String>,
    nsfw: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct List {
    account: String,
    perk: bool,
    allowance: Allowance,
    usage: Usage,
    shots: Vec<Listed>,
}

/// One picture on the account, as the Screenshots page shows it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudShot {
    pub id: String,
    /// Names it to the `kimg` scheme and to `screenshot_delete`.
    pub token: String,
    pub title: String,
    pub slug: Option<String>,
    pub taken: u64,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub machine: String,
    pub on_profile: bool,
    pub nsfw: bool,
    /// It is one of this PC's own pictures (its token here), so the page shows it once.
    pub local: Option<String>,
}

/// What the Screenshots page knows about the account.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudView {
    /// The feature is on for this account (signed in, flag on).
    pub on: bool,
    pub signed_in: bool,
    pub perk: bool,
    pub allowance: Allowance,
    pub usage: Usage,
    /// Where the player chooses which go on their profile.
    pub manage_url: String,
    pub shots: Vec<CloudShot>,
}

/// Read the account's list, and bring this PC's state in line with it:
/// pictures removed elsewhere are forgotten here (and their cache dropped),
/// another account starts over, and the perk starts the clock.
async fn refresh<R: Runtime>(app: &AppHandle<R>, c: &Client) -> Result<List, ApiError> {
    let before: BTreeSet<String> = load(app).uploaded.values().map(|k| k.id.clone()).collect();
    let (status, body) = c.send(reqwest::Method::GET, "/api/shots", None).await?;
    if status != 200 {
        return Err(ApiError::Other(message(&body)));
    }
    let list: List = serde_json::from_value(body).map_err(|e| ApiError::Other(e.to_string()))?;
    let listed: BTreeSet<&str> = list.shots.iter().map(|s| s.id.as_str()).collect();
    update(app, |state| {
        if state.account != list.account {
            *state = State { account: list.account.clone(), ..State::default() };
        }
        if list.perk && state.since == 0 {
            state.since = now();
        }
        state.drop_gone(&before, &listed);
    });
    if let Some(dir) = cache_dir(app) {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let id = name.split('.').next().unwrap_or_default();
                if !listed.contains(id) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
    let mut links = LINKS.lock().unwrap_or_else(|e| e.into_inner());
    *links = list.shots.iter().map(|s| (s.id.clone(), Links { thumb: s.thumb_url.clone(), full: s.full_url.clone(), sha256: s.sha256.clone() })).collect();
    Ok(list)
}

/* ── sending this PC's pictures ────────────────────────────────────── */

enum Sent {
    Kept,
    /// Larger than the rank allows for one picture: never sent.
    TooLarge,
    /// The account is full: stop for now.
    Full,
}

async fn put(url: &str, headers: &Value, bytes: Vec<u8>, content_type: &str) -> Result<(), String> {
    let client = storage_client();
    let mut last = String::new();
    for attempt in 0..3u64 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(2 * attempt)).await;
        }
        let mut req = client.put(url).body(bytes.clone()).header("content-type", content_type);
        if let Some(map) = headers.as_object() {
            for (k, v) in map {
                if let Some(v) = v.as_str() {
                    req = req.header(k.as_str(), v);
                }
            }
        }
        match req.send().await {
            Ok(r) if r.status().is_success() => return Ok(()),
            Ok(r) => last = format!("storage answered {}", r.status()),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("The screenshot could not be sent ({last})."))
}

async fn send_one<R: Runtime>(app: &AppHandle<R>, c: &Client, token: &str, game: &crate::library::LibraryGame) -> Result<Sent, ApiError> {
    let path = super::path_of(app, token).map_err(ApiError::Other)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let format = format_of(&name).ok_or_else(|| ApiError::Other("Only PNG and JPEG screenshots go to the account.".into()))?;
    let full = tokio::fs::read(&path).await.map_err(|e| ApiError::Other(e.to_string()))?;
    let sha256 = sha256_hex(&full);
    if load(app).skip.contains(&sha256) {
        update(app, |s| s.hold(token, sha256));
        return Ok(Sent::TooLarge);
    }
    let (width, height) = picture_size(&full).ok_or_else(|| ApiError::Other("The screenshot could not be read.".into()))?;
    // The thumbnail this PC made when it took the picture (480 wide, JPEG).
    let thumb = super::thumbs_dir(app)
        .and_then(|d| std::fs::read(d.join(format!("{}.jpg", super::thumb_key(token)))).ok())
        .ok_or_else(|| ApiError::Other("The screenshot has no thumbnail here.".into()))?;
    let taken = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or_else(now);
    let ident = crate::saves::identity(game);
    let body = json!({
        "gameKey": ident.key,
        "slug": game.slug,
        "title": game.title,
        "takenAt": taken,
        "width": width,
        "height": height,
        "format": format,
        "sha256": sha256,
        "machine": crate::saves::machine(),
        "full": { "size": full.len(), "md5": md5_base64(&full) },
        "thumb": { "size": thumb.len(), "md5": md5_base64(&thumb) },
    });
    let (status, answer) = c.send(reqwest::Method::POST, "/api/shots/prepare", Some(body)).await?;
    if status == 413 {
        let max = answer.pointer("/allowance/maxShotBytes").and_then(Value::as_u64).unwrap_or(u64::MAX);
        if full.len() as u64 > max {
            update(app, |s| s.hold(token, sha256));
            return Ok(Sent::TooLarge);
        }
        return Ok(Sent::Full);
    }
    if status != 200 {
        return Err(ApiError::Other(message(&answer)));
    }
    let id = if let Some(existing) = answer.get("existing") {
        existing.get("id").and_then(Value::as_str).unwrap_or_default().to_string()
    } else {
        let upload = answer.get("uploadId").and_then(Value::as_str).unwrap_or_default().to_string();
        let full_url = answer.pointer("/full/url").and_then(Value::as_str).unwrap_or_default();
        let thumb_url = answer.pointer("/thumb/url").and_then(Value::as_str).unwrap_or_default();
        web_address(full_url, "kryo.to")?;
        web_address(thumb_url, "kryo.to")?;
        let content_type = if format == "png" { "image/png" } else { "image/jpeg" };
        put(full_url, answer.pointer("/full/headers").unwrap_or(&Value::Null), full, content_type).await.map_err(ApiError::Other)?;
        put(thumb_url, answer.pointer("/thumb/headers").unwrap_or(&Value::Null), thumb, "image/jpeg").await.map_err(ApiError::Other)?;
        let (status, claimed) = c.send(reqwest::Method::POST, "/api/shots/claim", Some(json!({ "uploadId": upload }))).await?;
        if status != 200 {
            return Err(ApiError::Other(message(&claimed)));
        }
        claimed.pointer("/shot/id").and_then(Value::as_str).unwrap_or_default().to_string()
    };
    if !is_id(&id) {
        return Err(ApiError::Other("kryo.to answered without the screenshot.".into()));
    }
    update(app, |s| s.uploaded.insert(token.to_string(), Kept { id, sha256 }));
    Ok(Sent::Kept)
}

/// This PC's pictures that should be on the account and are not: taken
/// since the perk was first seen here, of a game in the Library, newest first.
fn waiting<R: Runtime>(app: &AppHandle<R>, state: &State) -> Vec<(String, u64, crate::library::LibraryGame)> {
    if state.since == 0 {
        return Vec::new();
    }
    let root = super::root(&crate::settings::load(app));
    let library = crate::library::load(app).unwrap_or_else(|_| std::sync::Arc::new(Vec::new()));
    let mut out = Vec::new();
    for (id, folder) in super::load_folders(app) {
        let Some(game) = library.iter().find(|g| g.id == id) else { continue };
        for shot in super::list_folder(&root, &folder) {
            if shot.taken >= state.since && !state.uploaded.contains_key(&shot.token) && !state.held.contains(&shot.token) && format_of(&shot.name).is_some() {
                out.push((shot.token, shot.taken, game.clone()));
            }
        }
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.1));
    out
}

/// One pass: read the list, send what is waiting (a few dozen at most), and
/// tell the window when anything changed. Runs one at a time; quiet when the
/// player is signed out, the feature is off or the perk is not theirs.
async fn pass<R: Runtime>(app: AppHandle<R>) {
    if PASSING.swap(true, Ordering::SeqCst) {
        AGAIN.store(true, Ordering::SeqCst);
        return;
    }
    AGAIN.store(false, Ordering::SeqCst);
    let result = async {
        let c = Client::new(&app)?;
        let list = refresh(&app, &c).await?;
        if !list.perk {
            return Ok::<usize, ApiError>(0);
        }
        let mut sent = 0;
        for (token, _, game) in waiting(&app, &load(&app)).into_iter().take(PER_PASS) {
            match send_one(&app, &c, &token, &game).await {
                Ok(Sent::Kept) => sent += 1,
                Ok(Sent::TooLarge) => {}
                Ok(Sent::Full) | Err(ApiError::Limited) | Err(ApiError::NoPerk) => break,
                Err(e) => eprintln!("[cloud-shots] {token} not sent: {e}"),
            }
        }
        Ok(sent)
    }
    .await;
    PASSING.store(false, Ordering::SeqCst);
    match result {
        Ok(n) if n > 0 => {
            let _ = app.emit_to("main", "cloud-shots-changed", n);
        }
        Ok(_) | Err(ApiError::SignedOut) | Err(ApiError::Off) | Err(ApiError::NoPerk) => {}
        Err(e) => eprintln!("[cloud-shots] {e}"),
    }
    if AGAIN.swap(false, Ordering::SeqCst) {
        kick(&app);
    }
}

/// Start a pass in the background: after a picture is taken, and when the
/// Screenshots page looks.
pub(crate) fn kick<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(pass(app));
}

/* ── deleting ──────────────────────────────────────────────────────── */

async fn delete_on_account<R: Runtime>(app: &AppHandle<R>, ids: &[String]) -> Result<(), ApiError> {
    let c = Client::new(app)?;
    for some in ids.chunks(DELETE_AT_ONCE) {
        let (status, body) = c.send(reqwest::Method::DELETE, "/api/shots", Some(json!({ "ids": some }))).await?;
        if status != 200 {
            return Err(ApiError::Other(message(&body)));
        }
        update(app, |s| {
            let gone: Vec<(String, String)> = s.uploaded.iter().filter(|(_, k)| some.contains(&k.id)).map(|(t, k)| (t.clone(), k.sha256.clone())).collect();
            for (token, sha256) in gone {
                s.hold(&token, sha256);
            }
        });
        for id in some {
            drop_cached(app, id);
        }
    }
    Ok(())
}

fn drop_cached<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if let Some(dir) = cache_dir(app) {
        let _ = std::fs::remove_file(dir.join(format!("{id}.thumb")));
        let _ = std::fs::remove_file(dir.join(format!("{id}.full")));
    }
}

/// Some of this PC's pictures went to the Recycle Bin: their copies on the
/// account go too, at once. When kryo.to cannot be reached a copy shows on
/// the page as one from the account (its file here is gone), where the
/// player can remove it.
pub(crate) fn deleted_here<R: Runtime>(app: &AppHandle<R>, tokens: &[String]) {
    let state = load(app);
    let ids: Vec<String> = tokens.iter().filter_map(|t| state.uploaded.get(t)).map(|k| k.id.clone()).collect();
    if ids.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = delete_on_account(&app, &ids).await {
            eprintln!("[cloud-shots] the account's copies of deleted screenshots stayed: {e}");
        }
        let _ = app.emit_to("main", "cloud-shots-changed", 0);
    });
}

/* ── showing the account's pictures ────────────────────────────────── */

fn cloud_id(token: &str) -> Option<&str> {
    token.strip_prefix(CLOUD_TOKEN).filter(|id| is_id(id))
}

fn cached_file<R: Runtime>(app: &AppHandle<R>, kind: &str, id: &str) -> Option<PathBuf> {
    Some(cache_dir(app)?.join(format!("{id}.{}", if kind == "thumb" { "thumb" } else { "full" })))
}

/// Where the last list said a picture can be fetched, checked to be a web address.
fn link_for(kind: &str, id: &str) -> Option<(String, String)> {
    let links = LINKS.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned()?;
    let url = if kind == "thumb" { links.thumb? } else { links.full? };
    web_address(&url, "kryo.to").ok()?;
    Some((url, links.sha256))
}

/// Keep what was fetched, when it is what the account lists (a thumbnail has
/// no checksum to hold it to).
fn keep(file: &Path, kind: &str, sha256: &str, bytes: Vec<u8>) -> Option<Vec<u8>> {
    if kind != "thumb" && sha256_hex(&bytes) != sha256 {
        return None;
    }
    let _ = file.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(file, &bytes);
    Some(bytes)
}

/// The bytes for `kryoto-shot://<thumb|full>/cloud:<id>`: from the cache, or
/// fetched once through the link the last list carried. Runs on a blocking
/// worker thread (art.rs), never inside the async runtime.
pub(crate) fn serve<R: Runtime>(app: &AppHandle<R>, kind: &str, token: &str) -> Option<Vec<u8>> {
    let id = cloud_id(token)?;
    let file = cached_file(app, kind, id)?;
    if let Ok(bytes) = std::fs::read(&file) {
        return Some(bytes);
    }
    let (url, sha256) = link_for(kind, id)?;
    let bytes = tauri::async_runtime::block_on(fetch(&url)).ok()?;
    keep(&file, kind, &sha256, bytes)
}

async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let res = storage_client().get(url).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("storage answered {}", res.status()));
    }
    if res.content_length().unwrap_or(0) > MAX_FETCH {
        return Err("too large".into());
    }
    let bytes = res.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FETCH {
        return Err("too large".into());
    }
    Ok(bytes.to_vec())
}


/* ── commands ──────────────────────────────────────────────────────── */

/// The account's screenshots for the Screenshots page, then a pass in the
/// background to send what is waiting. Answers "off" rather than failing
/// when the player is signed out or the feature is not theirs.
#[tauri::command]
pub async fn cloud_shots(app: AppHandle) -> Result<CloudView, String> {
    let c = match Client::new(&app) {
        Ok(c) => c,
        Err(ApiError::SignedOut) => return Ok(CloudView::default()),
        Err(e) => return Err(e.to_string()),
    };
    let list = match refresh(&app, &c).await {
        Ok(list) => list,
        Err(ApiError::Off) => return Ok(CloudView { signed_in: true, ..CloudView::default() }),
        Err(ApiError::SignedOut) => return Ok(CloudView::default()),
        Err(e) => return Err(e.to_string()),
    };
    let state = load(&app);
    let mine: HashMap<&str, &str> = state.uploaded.iter().map(|(t, k)| (k.id.as_str(), t.as_str())).collect();
    let shots = list
        .shots
        .iter()
        .map(|s| CloudShot {
            id: s.id.clone(),
            token: format!("{CLOUD_TOKEN}{}", s.id),
            title: s.title.clone(),
            slug: s.slug.clone(),
            taken: s.taken_at,
            bytes: s.bytes,
            width: s.width,
            height: s.height,
            machine: s.machine.clone(),
            on_profile: s.on_profile,
            nsfw: s.nsfw,
            local: mine.get(s.id.as_str()).filter(|t| super::path_of(&app, t).is_ok()).map(|t| t.to_string()),
        })
        .collect();
    kick(&app);
    Ok(CloudView {
        on: true,
        signed_in: true,
        perk: list.perk,
        allowance: list.allowance,
        usage: list.usage,
        manage_url: format!("{}/perks#screenshots", c.base.trim_end_matches('/')),
        shots,
    })
}

/// Remove a picture from the account: gone from the account, every PC and
/// the profile at once.
#[tauri::command]
pub async fn cloud_shot_delete(app: AppHandle, token: String) -> Result<(), String> {
    let id = cloud_id(&token).ok_or("That is not one of your screenshots.")?.to_string();
    delete_on_account(&app, &[id]).await.map_err(|e| e.to_string())
}

/// Open a picture from the account in the system's picture viewer: fetched
/// into the cache first, under a name the viewer knows.
#[tauri::command]
pub async fn cloud_shot_open(app: AppHandle, token: String) -> Result<(), String> {
    let id = cloud_id(&token).ok_or("That is not one of your screenshots.")?.to_string();
    let file = cached_file(&app, "full", &id).ok_or("No cache folder.")?;
    let bytes = match tokio::fs::read(&file).await {
        Ok(bytes) => bytes,
        Err(_) => {
            let (url, sha256) = link_for("full", &id).ok_or("Open the Screenshots page again, then try.")?;
            let got = fetch(&url).await?;
            keep(&file, "full", &sha256, got).ok_or("The picture that came was not the one on your account.")?
        }
    };
    let ext = if bytes.starts_with(b"\x89PNG") { "png" } else { "jpg" };
    let named = file.with_file_name(format!("{id}.open.{ext}"));
    if !named.is_file() {
        tokio::fs::write(&named, &bytes).await.map_err(|e| e.to_string())?;
    }
    crate::open_with_system(&named.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_and_jpeg_sizes_are_read_from_their_headers() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1920u32.to_be_bytes());
        png.extend_from_slice(&1080u32.to_be_bytes());
        assert_eq!(picture_size(&png), Some((1920, 1080)));

        // SOI, an APP0 of 16 bytes, then SOF0 with 1080 x 2560.
        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        jpg.extend_from_slice(&[0u8; 14]);
        jpg.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x04, 0x38, 0x0A, 0x00, 0x03, 0, 0, 0, 0, 0, 0]);
        assert_eq!(picture_size(&jpg), Some((2560, 1080)));

        // A Huffman table (C4) is not a frame header.
        let mut dht = vec![0xFF, 0xD8, 0xFF, 0xC4, 0x00, 0x04, 0, 0];
        dht.extend_from_slice(&[0xFF, 0xC2, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x20, 0x03, 0, 0]);
        assert_eq!(picture_size(&dht), Some((32, 16)));

        assert_eq!(picture_size(b"GIF89a....."), None);
        assert_eq!(picture_size(&[0xFF, 0xD8, 0x00]), None);
    }

    #[test]
    fn a_picture_sent_while_the_list_was_read_is_not_taken_for_removed() {
        let kept = |id: &str| Kept { id: id.into(), sha256: format!("sha-{id}") };
        let mut s = State::default();
        s.uploaded.insert("removed".into(), kept("1"));
        s.uploaded.insert("there".into(), kept("2"));
        let before: BTreeSet<String> = s.uploaded.values().map(|k| k.id.clone()).collect();
        s.uploaded.insert("just sent".into(), kept("3"));
        s.drop_gone(&before, &BTreeSet::from(["2"]));
        assert_eq!(s.uploaded.keys().collect::<Vec<_>>(), ["just sent", "there"]);
        assert!(s.held.contains("removed") && s.skip.contains("sha-1"));
        assert!(!s.held.contains("just sent"));
    }

    #[test]
    fn only_digit_ids_name_cached_files() {
        assert!(is_id("123456789"));
        assert!(!is_id("../x"));
        assert!(!is_id(""));
        assert!(!is_id("12345678901234567890"));
    }

    #[test]
    fn hashes_are_what_kryo_to_checks() {
        assert_eq!(md5_base64(b""), "1B2M2Y8AsgTpgAmY7PhCfg==");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(format_of("A 2026-01-01.PNG"), Some("png"));
        assert_eq!(format_of("x.jpeg"), Some("jpeg"));
        assert_eq!(format_of("x.webp"), None);
    }
}
