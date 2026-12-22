mod achievements;
mod adblock;
mod achievements_cloud;
mod appimage_tls;
mod addons;
mod art;
mod catalog_gone;
mod managed_art;
mod chat;
mod collections;
mod community_offer;
mod community_update;
mod compat;
mod antivirus;
mod defender;
mod custom_sounds;
mod display_env;
mod first_launch;
mod from_file;
mod game_logs;
mod game_update;
mod remote;
mod pet;
mod preload;
mod phone;
mod downloads;
mod download_rules;
mod handoff;
mod health;
mod idle_saver;
mod hatchzip;
mod kdn;
mod bridge;
mod busy;
mod channel;
mod discord_rpc;
mod discord_web;
mod signin_handoff;
mod keyring_memory;
mod unpack_watch;
mod update_mirror;
mod update_target;
mod steam_art;
mod launch;
mod proton_script;
mod library;
mod links;
mod lobbies;
#[cfg(target_os = "linux")]
mod linux_overlay;
#[cfg(target_os = "linux")]
mod linux_store_downloads;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux_open;
#[cfg(target_os = "linux")]
mod linux_pick;
mod logging;
mod net;
mod menus;
mod moving;
mod online;
mod online_fix;
mod steam_check;
mod repair;
mod release_files;
mod required;
mod joycons;
mod pad;
mod pad_games;
mod patchbay;
mod placement;
mod player_name;
mod presence;
mod preview_report;
mod proof;
mod resolvers;
mod runtimes;
mod safe_delete;
mod saves;
mod screenshots;
mod settings;
mod sites;
mod shortcuts;
mod storage;
mod system;
mod text_size;
mod vr;
mod window_place;
mod companion;
mod notes;
mod overlay_notices;
mod overlay_sys;

use serde::{Deserialize, Serialize};
use tauri::plugin::Builder as PluginBuilder;
#[cfg(not(target_os = "linux"))]
use tauri::webview::DownloadEvent;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{Emitter, Manager, Runtime, WebviewUrl, WindowEvent};

/// The Store / Community / profile pages: one real web view, kryo.to in it.
/// The label is what `capabilities/catalog.json` grants the reporting bridge to.
pub(crate) const STORE: &str = "catalog";
const HOME: &str = "https://kryo.to";

/// Navigation state for the web view, emitted to the shell.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserState {
    url: String,
    title: String,
    loading: bool,
    nav: Option<String>,
    back: Option<String>,
    forward: Option<String>,
    error: Option<String>,
}

/// Who is signed in to kryo.to in the web view.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    /// The account's number on kryo.to; chat goes by it. Empty from a page that
    /// did not say.
    #[serde(default)]
    id: String,
    username: String,
    display_name: Option<String>,
    avatar_url: Option<String>,
    /// The look the account picked on kryo.to (palette, corners, typeface,
    /// adult blur), which the client follows unless Settings says not to.
    #[serde(default)]
    appearance: Option<serde_json::Value>,
    /// A supporter (or bought "no ads"): the client does not ask them to donate.
    #[serde(default)]
    supporter: bool,
    /// Their current donation rank ('supporter', 'backer', 'patron', 'sponsor'):
    /// which rank emoji and stickers the editor offers. Missing from an older kryo.to.
    #[serde(default)]
    rank: Option<String>,
    /// Chat is rolled out to this account (kryo.to feature flag `chat`).
    #[serde(default)]
    chat: bool,
    /// Friends are rolled out to this account (kryo.to feature flag `friends`).
    #[serde(default)]
    friends: bool,
    /// Group chats are rolled out to this account (flag `chat_groups`).
    #[serde(default)]
    groups: bool,
    /// The public room is rolled out to this account (flag `chat_room`).
    #[serde(default)]
    room: bool,
    /// Voice calls are rolled out to this account (flag `voice`).
    #[serde(default)]
    voice: bool,
    /// Controller support is rolled out to this account (flag `controller`).
    #[serde(default)]
    controller: bool,
    /// Cloud saves are rolled out to this account (flag `cloud_saves`).
    #[serde(default)]
    cloud_saves: bool,
    /// Kryoto in other languages is rolled out to this account (flag `languages`).
    #[serde(default)]
    languages: bool,
    /// Playing now, Played and Find players are on for this account (flag `looking_to_play`).
    #[serde(default)]
    looking: bool,
    /// Remote is on for this account (kryo.to lib/remote-consent.ts, remote.rs).
    /// Missing (an older kryo.to) is off.
    #[serde(default)]
    remote: bool,
    /// The account has answered whether Remote is on.
    #[serde(default)]
    remote_decided: bool,
    /// Their Kryos balance (kryo.to's coin for perks and badges).
    #[serde(default)]
    kryos: Option<i64>,
    /// Anonymous mode: nothing Kryoto shows outside links to their profile.
    #[serde(default)]
    anonymous: bool,
}

/// The Store page's `/api/health` answer (`BrowserReport::health`).
#[derive(Clone, Deserialize)]
struct PageHealth {
    code: u16,
    #[serde(default)]
    body: String,
}

/// State reported by the page-side script.
///
/// The `url` field is only believed when it is on the web view's real origin
/// (a same-origin `pushState` can be ahead of what the native side reports),
/// so a page cannot spoof the address bar or claim to be kryo.to when
/// reporting an account.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrowserReport {
    /// The trusted site's resolved appearance, including guest preferences.
    #[serde(default)]
    appearance: Option<serde_json::Value>,
    url: String,
    #[serde(default)]
    title: Option<String>,
    loading: bool,
    /// How the page got to this address: `load`, `push`, `replace` or
    /// `pop`. Absent when only the title (or the account) is being reported.
    #[serde(default)]
    nav: Option<String>,
    /// The page's own previous and next addresses.
    #[serde(default)]
    back: Option<String>,
    #[serde(default)]
    forward: Option<String>,
    #[serde(default)]
    error: Option<String>,
    /// `Some(None)` = signed out; absent = not reported this time.
    #[serde(default, deserialize_with = "some_account")]
    account: Option<Option<Account>>,
    /// `{ unreadCount, notifications }` from kryo.to's `/api/notifications`.
    #[serde(default)]
    inbox: Option<serde_json::Value>,
    /// `{ code, body }` from kryo.to's `/api/health`, fetched by the page when
    /// health.rs asks (`code` 0: no answer at all).
    #[serde(default)]
    health: Option<PageHealth>,
    /// The look options (`design`, `textSize`, ...) a save to the account
    /// refused (`store_set_look`): the shell takes them back and says so.
    #[serde(default)]
    look_failed: Option<Vec<String>>,
    /// `{ version, date }` from kryo.to's `/api/changelog/latest`.
    #[serde(default)]
    news: Option<serde_json::Value>,
    /// `{ entries }` from kryo.to's `/api/account/library`: the games the
    /// account marked Playing, Plan to Play, Favorite and so on.
    #[serde(default)]
    saved: Option<serde_json::Value>,
    /// `{ collections }` from kryo.to's `/api/account/collections/sync`.
    #[serde(default)]
    collections: Option<serde_json::Value>,
    /// `{ friends, incoming, outgoing }` from kryo.to's `/api/friends`, when
    /// the account has the friends feature.
    #[serde(default)]
    friends: Option<serde_json::Value>,
    /// Whether a video or an embedded player in use plays on the page, sent as
    /// it changes: the idle screensaver waits for it (bigpicture/Screensaver.tsx).
    #[serde(default)]
    media: Option<bool>,
    /// Someone uses the page: sent at most twice a minute, for the same
    /// screensaver, which sees no input of its own while the Store has it.
    #[serde(default)]
    input: bool,
}

fn some_account<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<Account>>, D::Error> {
    Option::<Account>::deserialize(d).map(Some)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserErrorEvent {
    url: String,
    reason: String,
}

/// The game kryo.to said it was about to download (`store_expect_download`),
/// kept until the download arrives. A navigation that turns into a download
/// can reach `on_download` without its `#fragment` (WebView2 hands over the
/// address without it), and a board's `?game=` may be gone by then too, so
/// this is the context that survives. Used once, and only while fresh.
#[derive(Default)]
struct PendingDownload(std::sync::Mutex<Option<ExpectedDownload>>);

struct ExpectedDownload {
    slug: String,
    title: Option<String>,
    at: std::time::Instant,
}

/// How long a page's word about its next download holds.
const EXPECT_FOR: std::time::Duration = std::time::Duration::from_secs(90);

fn take_expected<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<ExpectedDownload> {
    let state = app.try_state::<PendingDownload>()?;
    let mut pending = state.0.lock().ok()?;
    pending.take()
}

/// Whether the page's word still holds for a download that arrived `waited`
/// after it, and the log line that says so. `arrived` is the game the
/// download's own address names, when it names one.
fn expected_arrival(expected: &ExpectedDownload, arrived: Option<&str>, waited: std::time::Duration) -> (bool, String) {
    let which = if arrived.is_some_and(|slug| slug != expected.slug) { "a download of another game" } else { "a download" };
    let line = format!("{which} arrived {:.1} s after kryo.to announced {}", waited.as_secs_f32(), expected.slug);
    if waited < EXPECT_FOR {
        (true, line)
    } else {
        (false, format!("{line}, past the {} s an announcement holds", EXPECT_FOR.as_secs()))
    }
}

/// A download's game and title, from everything that can say: the address's
/// fragment, what the page announced, then the page the Store is on.
fn download_game<R: Runtime>(
    app: &tauri::AppHandle<R>,
    url: &url::Url,
    page: Option<url::Url>,
    settings: &settings::Settings,
) -> (Option<String>, Option<String>) {
    let page_slug = page.and_then(|u| game_slug(&u, settings));
    let context = download_context(url);
    let expected = take_expected(app).filter(|expected| {
        // Nothing in the app runs between the page's word and the web view
        // handing the download over: a long wait was spent in the page, the
        // web view or the network.
        let (holds, line) = expected_arrival(expected, context.0.as_deref(), expected.at.elapsed());
        if holds {
            logging::info("download", &line);
        } else {
            logging::warn("download", &line);
        }
        holds
    });
    merge_download_context(context, expected, page_slug)
}

fn merge_download_context(
    (mut slug, mut title): (Option<String>, Option<String>),
    expected: Option<ExpectedDownload>,
    page_slug: Option<String>,
) -> (Option<String>, Option<String>) {
    if let Some(expected) = expected {
        // A fragment naming another game wins; a stale announcement never
        // renames a download it was not about.
        if slug.is_none() || slug.as_deref() == Some(expected.slug.as_str()) {
            title = title.or(expected.title);
            slug = slug.or(Some(expected.slug));
        }
    }
    (slug.or(page_slug), title)
}

/// The game whose page the Store is on, when `url` is a mirror Kryoto can
/// download from. Anywhere else the link opens like any other.
fn mirror_on_game_page<R: Runtime>(app: &tauri::AppHandle<R>, url: &url::Url) -> Option<String> {
    resolvers::classify(url.as_str())?;
    let page = app.get_webview(STORE)?.url().ok()?;
    game_slug(&page, &settings::load(app))
}

/// Download a game from one of its mirrors (the Library's download options
/// and Versions). `release` is the version string when it is not the current
/// release.
#[tauri::command]
fn download_mirror(
    app: tauri::AppHandle,
    url: String,
    slug: String,
    title: Option<String>,
    release: Option<String>,
) -> Result<(), String> {
    downloads::enqueue_mirror(&app, url, Some(slug), title, release)
}

#[derive(serde::Serialize)]
struct MirrorHost {
    host: String,
    /// `api` and `direct` download straight away; `page` opens the host's
    /// page in a window of its own and may ask for a check, or for the person
    /// to start the download there (any other site).
    kind: &'static str,
}

/// Which of these links Kryoto can download from itself: every web link but
/// the few that only work in their own page (MEGA).
#[tauri::command]
fn mirror_hosts(urls: Vec<String>) -> Vec<Option<MirrorHost>> {
    urls.iter()
        .map(|u| {
            resolvers::classify_any(u).map(|(kind, host)| MirrorHost {
                host,
                kind: match kind {
                    resolvers::Kind::Api => "api",
                    resolvers::Kind::Direct => "direct",
                    resolvers::Kind::Page | resolvers::Kind::Web => "page",
                },
            })
        })
        .collect()
}

/// The mirror hosts Kryoto downloads from itself, by name, for the download
/// order in Settings > Downloads (suggestion #110).
#[tauri::command]
fn download_hosts() -> Vec<&'static str> {
    resolvers::known_hosts()
}

/// Only plain web navigation stays inside the web view. Everything else
/// (file:, javascript:, data:, custom schemes) is blocked and reported.
/// A file of ours (dl.kryo.to's signed `/d/<token>` links, or the debug
/// stand-in for it), not one of kryo.to's pages.
fn is_our_file_link(url: &url::Url, settings: &settings::Settings) -> bool {
    // Not the site's own origin (its pages), which `is_catalog_origin` widens
    // to every kryo.to host, dl.kryo.to included.
    let site = url::Url::parse(&settings::catalog_endpoint(settings)).map(|u| u.origin()).ok();
    url.path().starts_with("/d/") && site.as_ref() != Some(&url.origin()) && downloads::is_ours(url, settings)
}

fn allowed_browser_url(url: &url::Url) -> bool {
    (url.scheme() == "https" || url.scheme() == "http") && !url.host_str().unwrap_or("").is_empty()
}

/// `/api/games/<slug>/kdn/install?release=<id>` on kryo.to: Install on a
/// release that is on KDN, for this app to start (kdn.rs `start`).
fn kdn_page_link<R: Runtime>(url: &url::Url, app: &tauri::AppHandle<R>) -> Option<(String, Option<String>)> {
    is_kryoto(url, app).then(|| kdn_install_of(url))?
}

fn kdn_install_of(url: &url::Url) -> Option<(String, Option<String>)> {
    let slug = url.path().strip_prefix("/api/games/")?.strip_suffix("/kdn/install")?;
    let release = url.query_pairs().find(|(k, _)| k == "release").map(|(_, v)| v.into_owned());
    (!slug.is_empty() && !slug.contains('/')).then(|| (slug.to_string(), release))
}

fn is_kryoto<R: Runtime>(url: &url::Url, app: &tauri::AppHandle<R>) -> bool {
    settings::is_catalog_origin(url, &settings::load(app))
}

fn map_catalog_url(url: url::Url, endpoint: &str) -> Result<url::Url, String> {
    let production = HOME.parse::<url::Url>().map_err(|e| e.to_string())?;
    if url.origin() != production.origin() {
        return Ok(url);
    }
    let mut mapped = url::Url::parse(endpoint).map_err(|e| e.to_string())?;
    mapped.set_path(url.path());
    mapped.set_query(url.query());
    mapped.set_fragment(url.fragment());
    Ok(mapped)
}

pub(crate) fn catalog_endpoint_changed<R: Runtime>(
    app: &tauri::AppHandle<R>,
    settings: &settings::Settings,
) -> Result<(), String> {
    if let Some(view) = app.get_webview(STORE) {
        let endpoint = settings::catalog_endpoint(settings);
        let url = url::Url::parse(&format!("{endpoint}/")).map_err(|e| e.to_string())?;
        view.navigate(url).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Counts the Store's page-load events, so an early injection of
/// BROWSER_STATE_SCRIPT for one page stops once the next event comes.
static STORE_LOAD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// kryo.to's own page has reported since the Store last started a load: the
/// page at kryo.to's address really is Kryoto (`watch_store_is_kryoto`).
static KRYOTO_ANSWERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How long a finished load at kryo.to's address has to report as Kryoto.
const KRYOTO_ANSWER_WAIT: std::time::Duration = std::time::Duration::from_secs(8);

/// What the Store shows when kryo.to's address loads something that is not
/// Kryoto: a network's block page, its certificate, or the web view's own
/// "cannot be reached" page (a DNS block, a cut connection). The shell puts its
/// own screen over it (`store-unreached`), which says so in plain words, and the
/// next load clears it.
#[derive(Clone, Serialize)]
struct StoreUnreached {
    url: String,
    reason: String,
    /// The developer endpoint on this PC did not answer: its server is not
    /// running, which no network, VPN or DNS explains.
    local: bool,
}

/// After a finished load at kryo.to's address: did kryo.to's own page say so?
/// Its script reports as soon as it runs; a block page or an error page cannot.
fn watch_store_is_kryoto<R: Runtime>(view: tauri::Webview<R>, load: u64, url: String) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(KRYOTO_ANSWER_WAIT).await;
        if STORE_LOAD.load(std::sync::atomic::Ordering::SeqCst) != load || KRYOTO_ANSWERED.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        // Asked once more, in case the page was only slow to run its script.
        let _ = view.eval("window.__kryoDesktopRefresh&&window.__kryoDesktopRefresh()");
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        if STORE_LOAD.load(std::sync::atomic::Ordering::SeqCst) != load || KRYOTO_ANSWERED.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let health = health::health_get();
        let endpoint = settings::catalog_endpoint(&settings::load(view.app_handle()));
        let local = net::loopback_url(&endpoint);
        let reason = if local {
            format!("Nothing answered at {}. Start that server, or clear the kryo.to endpoint in Settings > Troubleshooting.", endpoint.trim_end_matches('/'))
        } else if health.as_ref().is_some_and(|h| h.blocked) {
            "This network blocks kryo.to".to_string()
        } else {
            "kryo.to did not load: something on the way answered in its place".to_string()
        };
        logging::warn(
            "store",
            &format!("the Store's page at {url} is not Kryoto's (no answer from its script); health: {:?}", health.map(|h| (h.state, h.blocked))),
        );
        health::health_poke();
        let _ = view.app_handle().emit_to("main", "store-unreached", StoreUnreached { url, reason, local });
    });
}

/// A link to a picture rather than a page (`/api/steam/image.jpg?url=...`).
fn is_image_file(url: &url::Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif"].iter().any(|ext| path.ends_with(ext))
}

fn block_reason(url: &url::Url) -> String {
    match url.scheme() {
        "file" | "javascript" | "data" | "blob" => {
            format!("Blocked {} navigation: this scheme never opens inline.", url.scheme())
        }
        _ => format!("Blocked unsupported address: {}://", url.scheme()),
    }
}

/// WebKit sends subframe navigations through the Store's policy too.
/// Turnstile creates these documents for its challenge probes; refusing them
/// leaves the widget verifying until it fails. This permits those internal
/// documents without allowing arbitrary about:, data:, file: or script URLs.
fn is_internal_frame_document(url: &url::Url) -> bool {
    matches!(url.as_str(), "about:blank" | "about:srcdoc")
}

fn store<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<tauri::Webview<R>, String> {
    app.get_webview(STORE).ok_or_else(|| "The store is not open.".to_string())
}

/// Store events are the shell's business only.
fn emit_state<R: Runtime>(app: &tauri::AppHandle<R>, state: BrowserState) {
    let _ = app.emit_to("main", "browser-state", &state);
}

/// Whether the computer is in dark mode, for Settings' "System" theme.
#[tauri::command(async)]
fn system_dark() -> Option<bool> {
    system::os_dark()
}

/// Apply the shell's scheme to native window surfaces too.
#[tauri::command]
fn shell_theme(app: tauri::AppHandle, dark: bool, shell: Option<[u8; 3]>) {
    if let Some(window) = app.get_window("main") {
        let _ = window.set_theme(Some(if dark { tauri::Theme::Dark } else { tauri::Theme::Light }));
        let value = if dark { 10 } else { 249 };
        // Opaque everywhere. Linux had a see-through window for rounded
        // corners, but WebKitGTK 2.54 draws dark pixels in one as clear and the
        // app vanished on new distros (kryoto-bugs KB-0006, styles.css). The
        // Linux window fill below still paints behind the views, so nothing
        // that loses its alpha can show the desktop.
        let color = tauri::window::Color(value, value, value, 255);
        let _ = window.set_background_color(Some(color));
        #[cfg(target_os = "linux")]
        {
            // The shell's own background, and the Store's: a touch darker in
            // the dark theme, the same in the light one.
            let shell = shell.unwrap_or([value; 3]);
            system::set_window_fill(&window, shell, if dark { [11, 10, 12] } else { shell });
        }
        // Only Linux fills the window behind its views.
        #[cfg(not(target_os = "linux"))]
        let _ = shell;
        // The main window's own views only: the desktop pet is a window of
        // its own and must stay see-through (pet.rs).
        for view in window.webviews() {
            if view.label() != STORE {
                let _ = view.set_background_color(Some(color));
            }
        }
    }
}

/// Native suppression covers the shell, popups and every Store navigation.
fn disable_browser_menu(view: &tauri::Webview) {
    #[cfg(target_os = "linux")]
    let _ = view.with_webview(|w| {
        use webkit2gtk::WebViewExt;
        w.inner().connect_context_menu(|_, _, _, _| true);
    });
    #[cfg(windows)]
    let _ = view.with_webview(|w| unsafe {
        if let Ok(core) = w.controller().CoreWebView2() {
            if let Ok(settings) = core.Settings() {
                let _ = settings.SetAreDefaultContextMenusEnabled(false);
            }
        }
    });
}

/// Page-side reporting, run on every page the Store finishes loading. It only
/// REPORTS; the shell checks the address against the web view's own.
///
/// * Navigation: every change of address with how it happened (`load`,
///   `push`, `replace`, `pop`), so the shell keeps one history for the whole
///   client and a redirect or a page's own `replaceState` never adds a step.
///   `back`/`forward` are the page's neighbours, so the shell can step with
///   the page's own history (instant) when it matches its own.
/// * Title changes, batched.
/// * On kryo.to only: who is signed in, the bell, what is new, and the saved
///   games. The account is looked at on each page change (cheap); the saved
///   games list, which can be long, only when the account changes, when asked
///   (`__kryoDesktopRefresh`) or every ten minutes.
/// * Clicks, so an open menu closes like it would over any other page.
///
/// BROWSER_STATE_SCRIPT for a page, `kryo` when it is kryo.to's, `still`
/// with Still backgrounds on (`display_env::still_now`), which only kryo.to's
/// pages take.
fn store_script(kryo: bool, still: bool) -> String {
    let script = BROWSER_STATE_SCRIPT
        .replace("__BEHIND__", if kryo && STORE_BEHIND.load(std::sync::atomic::Ordering::SeqCst) { "true" } else { "false" })
        .replace("__KRYO__", if kryo { "true" } else { "false" })
        .replace("__STILL_WALL__", if cfg!(target_os = "linux") { "true" } else { "false" })
        .replace("__STILL__", if still && kryo { "true" } else { "false" });
    // The sign-in box's wall, for every kryo.to page it loads (`store_wall`).
    match (kryo, store_wall_message()) {
        (true, Some(message)) => format!("{script}\n{}", wall_post(&message)),
        _ => script,
    }
}

/// What the sign-in box last asked kryo.to's page to draw behind it, as JSON
/// (`store_wall`); None when the page draws its own wall.
static STORE_WALL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn store_wall_message() -> Option<String> {
    STORE_WALL.lock().ok().and_then(|m| m.clone())
}

/// The page script that hands kryo.to's page a wall message, posted to itself
/// as the page expects (it takes only messages from its own window).
fn wall_post(message: &str) -> String {
    format!("try {{ window.postMessage({message}, location.origin); }} catch (_) {{}}")
}

/// Checked and written out again before it goes into a page: only a
/// `kryo-wall` object, and only as JSON, never as code.
fn wall_message(message: &serde_json::Value) -> Option<String> {
    let object = message.as_object()?;
    (object.get("type")?.as_str()? == "kryo-wall").then(|| message.to_string())
}

/// Linux's sign-in box: the Store view cannot be see-through there, so
/// kryo.to's page draws the shell's wall itself from what the box sends
/// ("## Wall sync (site)" in the design hand-off's CONTRACT.md, route 2).
/// Posted to the page now and again on each kryo.to page load until a
/// `{ mode: 'site' }` message (posted too) or null puts the page's own back.
#[tauri::command]
fn store_wall(app: tauri::AppHandle, message: Option<serde_json::Value>) -> Result<(), String> {
    let json = match &message {
        Some(m) => Some(wall_message(m).ok_or("not a kryo-wall message")?),
        None => None,
    };
    let keep = json.clone().filter(|_| message.as_ref().and_then(|m| m.get("mode")).and_then(|m| m.as_str()) == Some("sync"));
    if let Ok(mut wall) = STORE_WALL.lock() {
        *wall = keep;
    }
    if let (Some(json), Some(view)) = (json, app.get_webview(STORE)) {
        if system::view_url(&view).is_some_and(|url| is_kryoto(&url, view.app_handle())) {
            let _ = view.eval(wall_post(&json));
        }
    }
    Ok(())
}

/// Still backgrounds for the Store's pages now. Off Linux it is always off,
/// so the settings are not read on every page load there.
fn store_still_now<R: Runtime>(app: &tauri::AppHandle<R>) -> bool {
    cfg!(target_os = "linux") && display_env::still_now(settings::load(app).still_backgrounds)
}

/// The shell draws its own wall of covers behind the Store's page (the
/// sign-in box, `store_behind`): the page is told so and drops its own.
static STORE_BEHIND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a web view can be see-through over the shell here. Not on Linux:
/// WebKitGTK 2.54 draws dark pixels in a see-through view as clear (KB-0006),
/// so the Store stays opaque there and the page keeps its own wall.
const STORE_CAN_SEE_THROUGH: bool = !cfg!(target_os = "linux");

/// The sign-in box (Boot.tsx `SignInPanel`): with `on`, the Store's view is
/// see-through and kryo.to's page is told the shell's wall is behind it
/// (`<html data-desktop-behind>` and `window.__kryoDesktopBehind`), so the
/// page draws its own dimming and form but not its own wall, and the covers
/// in the box are the shell's, lined up with the ones around it. Answers
/// whether the view is see-through; off it, nothing changes and the page
/// keeps its wall (Linux). Stays on across the page's own steps (sign up,
/// verify) until the box closes.
#[tauri::command]
fn store_behind(app: tauri::AppHandle, on: bool) -> bool {
    let on = on && STORE_CAN_SEE_THROUGH;
    STORE_BEHIND.store(on, std::sync::atomic::Ordering::SeqCst);
    if let Some(view) = app.get_webview(STORE) {
        let _ = view.set_background_color(if on { Some(tauri::window::Color(0, 0, 0, 0)) } else { None });
        let _ = view.eval(format!("window.__kryoBehind && window.__kryoBehind({on})"));
    }
    on
}

/// Still backgrounds changed in Settings: the open Store page follows at once.
pub(crate) fn store_still<R: Runtime>(app: &tauri::AppHandle<R>, choice: Option<bool>) {
    let on = display_env::still_now(choice);
    if let Some(view) = app.get_webview(STORE) {
        let _ = view.eval(format!("window.__kryoStill && window.__kryoStill({on})"));
    }
}

const BROWSER_STATE_SCRIPT: &str = r#"
(() => {
  if (window.__kryoDesktop) return;
  // The shell's wall is behind this page (`store_behind`): kryo.to's pages
  // leave theirs out and their background clear (design-handoff CONTRACT.md,
  // Wall sync). The attribute waits for <html> when the script runs first.
  window.__kryoBehind = (on) => {
    window.__kryoDesktopBehind = !!on && __KRYO__;
    const mark = () => document.documentElement && document.documentElement.toggleAttribute('data-desktop-behind', window.__kryoDesktopBehind);
    if (document.documentElement) mark();
    else new MutationObserver((_, o) => { if (document.documentElement) { o.disconnect(); mark(); } }).observe(document, { childList: true });
    try { window.dispatchEvent(new CustomEvent('kryo:desktop-behind', { detail: window.__kryoDesktopBehind })); } catch (_) {}
  };
  window.__kryoBehind(__BEHIND__);
  window.__kryoDesktop = true;
  const KRYO = __KRYO__;
  // Linux: kryo.to's home page drifts a wall of covers behind the search
  // (components/home/landing/backdrop.tsx). WebKitGTK repaints it on every
  // frame: measured on Fedora 44's WebKitGTK 2.54, the page ran at 8 fps with
  // it moving and 62 fps with it still, and players filmed 20 fps on real GPUs
  // (KB-0012). Here it holds still, as it does under reduced motion.
  // Not the sign-in pages' wall (`.kryo-auth-page`), which the shell's own
  // moving wall stands around: held there only with Still backgrounds on.
  if (KRYO && __STILL_WALL__) {
    try {
      const still = document.createElement('style');
      still.textContent = __STILL__
        ? '.kryo-landing-track{animation:none!important}'
        : '.kryo-landing-track:not(.kryo-auth-page .kryo-landing-track){animation:none!important}';
      (document.head || document.documentElement).appendChild(still);
    } catch (_) {}
  }
  const key = '__kryo_desktop_history__';
  const invoke = (command, payload) => {
    try {
      const target = window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke;
      if (typeof target === 'function') return target(command, payload);
    } catch (_) {}
    return Promise.resolve();
  };
  const readState = () => {
    try { return JSON.parse(sessionStorage.getItem(key) || 'null') || { entries: [], index: -1 }; }
    catch (_) { return { entries: [], index: -1 }; }
  };
  const save = (s) => { try { sessionStorage.setItem(key, JSON.stringify(s)); } catch (_) {} };
  let state = readState();
  const send = (extra) => {
    try {
      invoke('report_catalog_state', { state: Object.assign({
        url: location.href,
        title: (document.title || '').slice(0, 200),
        loading: false,
        back: state.entries[state.index - 1] || null,
        forward: state.entries[state.index + 1] || null
      }, extra || {}) });
    } catch (_) {}
  };
  let sent = '';
  let titleTimer = 0;
  const report = (nav) => {
    sent = location.href + '\n' + document.title;
    send({ nav });
  };
  // A title that changes after the page does is sent once, a moment later.
  const reportTitle = () => {
    clearTimeout(titleTimer);
    titleTimer = setTimeout(() => {
      if (location.href + '\n' + document.title !== sent) report(null);
    }, 150);
  };

  // Whether something plays here, for Kryoto Desktop's idle screensaver: a
  // video or sound that is not paused (not a silent loop, which is decoration),
  // an embedded player (YouTube and the like) that has the focus, or a call in
  // kryo.to's chat frame, which tells the page about it. Sent once as the page
  // starts and again as it changes. Sound in any frame is heard natively too
  // (idle_saver.rs).
  let media = null;
  let calling = false;
  const playing = () => {
    if (calling) return true;
    try {
      for (const m of document.querySelectorAll('video,audio')) if (!m.paused && !m.ended && !(m.muted && m.loop)) return true;
      const f = document.activeElement;
      return !!(f && f.tagName === 'IFRAME' && /youtube|youtu\.be|vimeo|twitch|streamable|dailymotion|kick\.com/i.test(f.src || ''));
    } catch (_) { return false; }
  };
  const tellMedia = () => {
    const now = playing();
    if (now !== media) { media = now; send({ media: now }); }
  };
  ['play', 'playing', 'pause', 'ended', 'emptied'].forEach((e) => document.addEventListener(e, tellMedia, true));
  window.addEventListener('blur', () => setTimeout(tellMedia, 50));
  window.addEventListener('focus', tellMedia);
  // A player taken off the page (closed, or the site moved on) ends without a word.
  setInterval(() => { if (media) tellMedia(); }, 10000);
  if (KRYO) addEventListener('message', (e) => {
    const d = e.data;
    if (!d || d.kryoto !== 'chat' || d.type !== 'call') return;
    calling = d.phase !== 'idle' && d.phase !== 'ended';
    tellMedia();
  });
  setTimeout(tellMedia, 0);
  let usedAt = 0;
  const used = (e) => {
    if (!e.isTrusted || Date.now() - usedAt < 30000) return;
    usedAt = Date.now();
    send({ input: true });
  };
  ['pointermove', 'pointerdown', 'keydown', 'wheel'].forEach((e) => addEventListener(e, used, { capture: true, passive: true }));

  // This page's place in the tab's history (sessionStorage outlives loads).
  const current = location.href;
  if (!Array.isArray(state.entries) || state.index < 0) state = { entries: [current], index: 0 };
  else if (state.entries[state.index] !== current) {
    if (state.entries[state.index - 1] === current) state.index -= 1;
    else if (state.entries[state.index + 1] === current) state.index += 1;
    else { state.entries = state.entries.slice(0, state.index + 1).concat(current).slice(-100); state.index = state.entries.length - 1; }
  }
  save(state);
  let pathname = location.pathname;
  const moved = (nav) => {
    save(state);
    report(nav);
    if (location.pathname !== pathname) { pathname = location.pathname; soon(); }
  };
  const push = history.pushState.bind(history);
  history.pushState = (...a) => {
    const r = push(...a);
    state.entries = state.entries.slice(0, state.index + 1).concat(location.href).slice(-100);
    state.index = state.entries.length - 1;
    moved('push');
    return r;
  };
  const replace = history.replaceState.bind(history);
  history.replaceState = (...a) => {
    const before = location.href;
    const r = replace(...a);
    if (location.href === before) return r;
    state.entries[state.index] = location.href;
    moved('replace');
    return r;
  };
  addEventListener('popstate', () => {
    const here = location.href;
    if (state.entries[state.index - 1] === here) state.index -= 1;
    else if (state.entries[state.index + 1] === here) state.index += 1;
    else {
      const at = state.entries.lastIndexOf(here);
      if (at >= 0) state.index = at;
      else { state.entries = state.entries.slice(0, state.index + 1).concat(here); state.index = state.entries.length - 1; }
    }
    moved('pop');
  });
  try { new MutationObserver(reportTitle).observe(document.querySelector('title') || document.head, { childList: true, subtree: true, characterData: true }); } catch (_) {}

  let me;
  // Remote is on for the signed-in account (kryo.to lib/remote-consent.ts).
  // Off until /api/auth/me says on; nothing below talks to Remote before.
  let remoteOn = false;
  let kryos = null;
  let account = null;
  let savedAt = 0;
  let listsAt = 0;
  // The friends list: not asked before this time, and why. kryo.to refuses it
  // to an account in Anonymous mode (403) or one the feature is not on for
  // (404); asked every minute regardless, that was 74,402 refusals in a week
  // (2026-11-21). A refusal waits for the account to change (sign-in, Anonymous
  // mode turned off) or half an hour; other errors back off, 2 to 30 minutes.
  let friendsAt = 0;
  let friendsWait = 0;
  let friendsFor = '';
  // The wallet on kryo.to's perks page moves the balance after a claim, an
  // exchange or a purchase (it sends this event); pass it on so the coin
  // beside the account keeps up.
  addEventListener('kryo:kryos', (e) => {
    const n = e && typeof e.detail === 'number' ? e.detail : null;
    if (!account || n === null || n === kryos) return;
    kryos = n;
    account = Object.assign({}, account, { kryos: n });
    send({ account });
  });
  // An error is no answer: a site having trouble must not read as "nobody is
  // signed in" or "no friends". 401 is an answer: signed out.
  const json = (path) => fetch(path, { credentials: 'include' }).then((r) => {
    if (!r.ok && r.status !== 401) throw new Error(String(r.status));
    return r.json();
  });
  // A page shows the site's default palette for a moment before it applies
  // the reader's own. The shell would flash that default, so while the page is
  // young a palette that is not the signed-in reader's saved one is not passed on.
  const loadedAt = Date.now();
  let wantPalette = null;
  const reportAppearance = () => {
    const root = document.documentElement;
    const palette = root.dataset.palette || 'monochrome';
    if (wantPalette && palette !== wantPalette && Date.now() - loadedAt < 6000) return;
    send({ appearance: {
      theme: root.classList.contains('dark') ? 'dark' : 'light',
      palette,
      radius: root.dataset.radius || 'pill',
      font: root.dataset.font || 'teletext',
      motion: root.dataset.motion || 'full',
      icons: root.dataset.icons === 'classic' ? 'classic' : 'pixel',
      season: root.dataset.season || null,
      // Kryoto's language on the site (the account's choice): the app follows it (src/i18n).
      language: root.lang || null,
      // The language the page keeps as this app's own (`store_set_language`): a
      // code, 'page' once one was picked on the page itself, or null.
      languageApp: root.dataset.langApp || null,
      // Design and Shelf's options (kryo.to lib/design.ts, lib/look.ts): only
      // from a site that has them, which always stamps data-design. The other
      // attributes are absent at their defaults.
      design: shelfSite() ? (root.dataset.design === 'classic' ? 'classic' : 'shelf') : null,
      textSize: shelfSite() ? (root.dataset.textSize || '100') : null,
      density: shelfSite() ? (root.dataset.density || 'comfortable') : null,
      contrast: shelfSite() ? (root.dataset.contrast || 'standard') : null,
      transparency: shelfSite() ? (root.dataset.transparency || 'glass') : null
    } });
  };
  const shelfSite = () => !!document.documentElement.dataset.design;
  // Kryoto Desktop's own Design and look options (Settings > Display & sound),
  // passed to the site as the site itself keeps them (kryo.to lib/look.ts):
  // the attribute and the device's copy at once, then the account. Defaults
  // are kept as no attribute. A save the account refuses is said back
  // (`lookFailed`), except a site too old to know them (400), and the page
  // goes back to what it showed, or it would report the refused value as the
  // account's and Desktop could not roll back.
  const LOOK_KEYS = { design: ['design', 'kryo-design', null], textSize: ['textSize', 'kryo-text-size', 100], density: ['density', 'kryo-density', 'comfortable'], contrast: ['contrast', 'kryo-contrast', 'standard'], transparency: ['transparency', 'kryo-transparency', 'glass'] };
  const putLook = (k, v) => {
    const spec = LOOK_KEYS[k];
    const root = document.documentElement;
    try {
      if (v !== null && (k === 'design' || v !== spec[2])) { root.dataset[spec[0]] = String(v); localStorage.setItem(spec[1], String(v)); }
      else { delete root.dataset[spec[0]]; localStorage.removeItem(spec[1]); }
    } catch (_) {}
  };
  window.__kryoDesktopSetLook = (patch) => {
    if (!KRYO || !patch) return;
    const root = document.documentElement;
    const was = {};
    const now = {};
    for (const k of Object.keys(patch)) {
      const spec = LOOK_KEYS[k];
      if (!spec) continue;
      was[k] = root.dataset[spec[0]] ?? null;
      putLook(k, patch[k]);
      now[k] = root.dataset[spec[0]];
    }
    if (me === null) return;
    fetch('/api/account/appearance', { method: 'PATCH', credentials: 'same-origin', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(patch) })
      .then((r) => { if (!r.ok && r.status !== 401 && r.status !== 400) throw new Error(String(r.status)); })
      .catch(() => {
        // Only what nothing else has changed since.
        for (const k of Object.keys(was)) if (root.dataset[LOOK_KEYS[k][0]] === now[k]) putLook(k, was[k]);
        reportAppearance();
        send({ lookFailed: Object.keys(patch) });
      });
  };
  const who = (full) => {
    if (!KRYO) return;
    // Once the reader is known; before that the page's palette is only its default.
    if (me !== undefined) reportAppearance();
    if (full) json('/api/changelog/latest').then((j) => send({ news: j })).catch(() => {});
    json('/api/auth/me')
      .then((j) => {
        const u = j && j.user;
        const id = u ? u.username : null;
        const coins = u && u.kryos && typeof u.kryos.balance === 'number' ? u.kryos.balance : null;
        const changed = id !== me || coins !== kryos;
        me = id;
        remoteOn = !!(u && u.remote && u.remote.enabled === true);
        kryos = coins;
        wantPalette = u && u.appearancePalette ? u.appearancePalette : null;
        reportAppearance();
        const nextAccount = u ? {
          id: String(u.id || ''),
          username: u.username,
          displayName: u.displayName || null,
          avatarUrl: u.avatarUrl || null,
          anonymous: !!u.isAnonymous,
          supporter: !!(u.isSupporter || (Array.isArray(u.perks) && u.perks.indexOf('ad_free') >= 0)),
          rank: typeof u.donationTier === 'string' ? u.donationTier : null,
          chat: !!(u.features && u.features.chat),
          friends: !!(u.features && u.features.friends),
          groups: !!(u.features && u.features.chat_groups),
          room: !!(u.features && u.features.chat_room),
          voice: !!(u.features && u.features.voice),
          controller: !!(u.features && u.features.controller),
          cloudSaves: !!(u.features && u.features.cloud_saves),
          languages: !!(u.features && u.features.languages),
          looking: !!(u.features && u.features.looking_to_play),
          remote: !!(u.remote && u.remote.enabled === true),
          remoteDecided: !!(u.remote && u.remote.decided === true),
          kryos: coins,
          appearance: {
            theme: u.appearanceTheme || null,
            palette: u.appearancePalette || null,
            radius: u.appearanceRadius || null,
            typeface: u.appearanceTypeface || null,
            nsfwBlur: u.appearanceNsfwBlur !== false,
            nsfwHide: u.appearanceNsfwHide === true,
            motion: u.appearanceMotion || null,
            // Null: never chosen on the account (kryo.to CONTRACT.md).
            design: u.appearanceDesign === 'classic' || u.appearanceDesign === 'shelf' ? u.appearanceDesign : null,
            textSize: [90, 100, 112, 125].indexOf(u.appearanceTextSize) >= 0 ? u.appearanceTextSize : null,
            density: u.appearanceDensity === 'compact' || u.appearanceDensity === 'comfortable' ? u.appearanceDensity : null,
            contrast: u.appearanceContrast === 'more' || u.appearanceContrast === 'standard' ? u.appearanceContrast : null,
            transparency: u.appearanceTransparency === 'solid' || u.appearanceTransparency === 'glass' ? u.appearanceTransparency : null
          }
        } : null;
        if (changed || full || JSON.stringify(nextAccount) !== JSON.stringify(account)) {
          account = nextAccount;
          send({ account });
        }
        if (!u) return;
        const friendsKey = id + (u.isAnonymous ? ':anonymous' : '');
        if (friendsKey !== friendsFor) { friendsFor = friendsKey; friendsAt = 0; friendsWait = 0; }
        if (u.features && u.features.friends && !u.isAnonymous && Date.now() >= friendsAt) {
          const face = (p) => ({ id: p.id, username: p.username, displayName: p.displayName || null, avatarUrl: p.avatarUrl || null, supporter: !!p.supporter, rank: typeof p.rank === 'string' ? p.rank : null });
          Promise.all([json('/api/friends'), json('/api/blocks/hidden').catch(() => ({ usernames: [] }))])
            .then(([f, h]) => { friendsWait = 0; friendsAt = 0; return [f, h]; }, (e) => {
              const code = Number(e && e.message);
              if (code === 403 || code === 404) friendsAt = Date.now() + 1800000;
              else { friendsWait = Math.min(friendsWait ? friendsWait * 2 : 120000, 1800000); friendsAt = Date.now() + friendsWait; }
              throw e;
            })
            .then(([f, h]) => send({ friends: {
              hidden: (h.usernames || []).slice(0, 5000).map(String),
              friends: (f.friends || []).slice(0, 500).map((p) => Object.assign(face(p), { favourite: !!p.favourite, nickname: p.nickname || null, muted: !!p.muted, online: !!p.online, playing: p.playing && typeof p.playing.slug === 'string' ? { slug: p.playing.slug, title: String(p.playing.title || p.playing.slug), cover: p.playing.cover || null, nsfw: !!p.playing.nsfw } : null })),
              incoming: (f.incoming || []).slice(0, 100).map((p) => Object.assign(face(p), { requestId: p.requestId })),
              outgoing: (f.outgoing || []).length,
              sent: (f.outgoing || []).slice(0, 100).map((p) => Object.assign(face(p), { requestId: p.requestId })),
              messageRequests: {
                incoming: ((f.messageRequests && f.messageRequests.incoming) || []).slice(0, 100).map(face),
                outgoing: ((f.messageRequests && f.messageRequests.outgoing) || []).slice(0, 100).map(face),
                accepted: ((f.messageRequests && f.messageRequests.accepted) || []).slice(0, 500).map(face)
              }
            } }))
            .catch(() => {});
        }
        json('/api/notifications?limit=8')
          .then((n) => send({ inbox: { unreadCount: n.unreadCount || 0, notifications: (n.notifications || []).slice(0, 8) } }))
          .catch(() => {});
        if (changed || full || Date.now() - savedAt > 600000) {
          savedAt = Date.now();
          json('/api/account/library')
            .then((l) => send({ saved: { entries: (l.entries || []).slice(0, 2000), hidden: l.hidden } }))
            .catch(() => {});
        }
        // The account's collections, for the sidebar and what is watched
        // (collections.rs): after a change, and every ten minutes.
        if (changed || full || Date.now() - listsAt > 600000) {
          listsAt = Date.now();
          json('/api/account/collections/sync')
            .then((l) => send({ collections: { collections: (l.collections || []).slice(0, 60) } }))
            .catch(() => {});
        }
      })
      .catch(() => {});
  };
  // Signing in or out happens on a page: look again once a new one settles.
  let whoTimer = 0;
  const soon = () => { clearTimeout(whoTimer); whoTimer = setTimeout(() => who(false), 800); };
  // Kryoto Desktop's own language (Settings > Language, when it is not "Follow
  // kryo.to"), or null to follow the account again: the page keeps it for this
  // PC and is drawn in it (kryo.to lib/i18n/choice.ts). Left on the window for
  // a page that is not listening yet.
  window.__kryoDesktopSetLanguage = (code) => {
    if (!KRYO) return;
    window.__kryoDesktopLanguage = code;
    try { window.dispatchEvent(new CustomEvent('kryo:desktop-language', { detail: code })); } catch (_) {}
  };
  window.__kryoDesktopRefresh = () => who(true);
  if (KRYO) new MutationObserver(reportAppearance).observe(document.documentElement, {
    attributes: true, attributeFilter: ['class', 'lang', 'data-lang-app', 'data-palette', 'data-radius', 'data-font', 'data-motion', 'data-season', 'data-icons', 'data-design', 'data-text-size', 'data-density', 'data-contrast', 'data-transparency']
  });
  // Kryoto Desktop from the website (kryo.to lib/desktop-remote.ts, remote.rs):
  // take what was queued there, hand it to the downloader, and report the
  // downloads' progress back whenever it changes (and every half minute).
  let remoteBusy = false;
  let lastReport = '';
  let lastReportAt = 0;
  // The library kryo.to said it keeps, as it was sent: the same one is not sent
  // again with every step of a download. Stays empty with a kryo.to that does not say so.
  let gamesKept = '';
  // kryo.to says how soon to ask again (`next` on take): every beat while
  // somebody is looking at this PC from kryo.to or a phone, every 20 s or so
  // otherwise. Asking every 3 s from every PC all day was the busiest load on
  // the site (kryoto-bugs KB-0002). An older kryo.to sends no `next`: every beat.
  let nextTakeAt = 0;
  let watched = true;
  // A refusal because Remote is off comes back as { remote: false }; any other as null.
  const post = (path, body) => fetch(path, { method: 'POST', credentials: 'include', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) })
    .then((r) => (r.ok ? r.json() : r.json().then((j) => (j && j.remote === false ? { remote: false } : null), () => null)));
  // Turned off on another device: stop at once, natively too (remote.rs).
  const remoteOff = () => {
    remoteOn = false;
    lastReport = '';
    gamesKept = '';
    nextTakeAt = 0;
    invoke('remote_consent_off').catch(() => {});
    soon();
  };
  const remote = async () => {
    if (!KRYO || !me || !remoteOn || remoteBusy || document.visibilityState === 'prerender') return;
    if (Date.now() < nextTakeAt) return;
    remoteBusy = true;
    try {
      const snap = await invoke('remote_snapshot');
      if (!snap || !snap.installId) return;
      // `mirrors`: a game only on mirrors may be sent too (remote.rs).
      const taken = await post('/api/desktop/remote/take', { installId: snap.installId, protocol: snap.protocol, mirrors: true, collections: true }).catch(() => null);
      if (taken && taken.remote === false) return remoteOff();
      const next = taken && typeof taken.next === 'number' && taken.next > 0 ? Math.min(taken.next, 60000) : 0;
      watched = !next || next <= 5000;
      nextTakeAt = next ? Date.now() + next - 500 : 0;
      if (next > 3500) invoke('remote_phone_seen', { nextMs: next }).catch(() => {});
      let now = snap;
      if (taken && Array.isArray(taken.commands) && taken.commands.length) {
        // Still on? Asked right before anything is carried out, so a command
        // in flight when Remote was turned off is never run.
        const still = await fetch('/api/account/remote', { credentials: 'include', cache: 'no-store' }).then((r) => (r.ok ? r.json() : null)).catch(() => null);
        if (!still || !still.remote || still.remote.enabled !== true || !remoteOn) return remoteOff();
        const results = await invoke('remote_apply', { commands: taken.commands });
        for (const result of results || []) {
          const command = taken.commands.find((c) => c.id === result.id);
            if (command) await post('/api/desktop/remote/ack', { installId: snap.installId, id: result.id, leaseToken: command.leaseToken, ...(result.error ? { error: result.error, retryable: result.retryable !== false } : {}) });
        }
        now = (await invoke('remote_snapshot')) || snap;
      }
      // Downloads moving, a game starting or stopping, or the library changing:
      // at once while watched, otherwise with the half-minute report that
      // keeps the PC listed as online.
      const body = JSON.stringify([now.downloads, now.running || [], (now.games || []).map((g) => g.id + ':' + (g.lastPlayed || 0))]);
      if ((body !== lastReport && watched) || Date.now() - lastReportAt > 30000) {
        lastReport = body;
        lastReportAt = Date.now();
        const games = JSON.stringify(now.games || []);
        // Without `games`: kryo.to keeps the ones it has.
        const answer = await post('/api/desktop/remote/report', games === gamesKept ? Object.assign({}, now, { games: undefined }) : now).catch(() => null);
        gamesKept = answer && answer.gamesKept === true ? games : '';
        if (answer && answer.remote === false) return remoteOff();
        // A phone connected through kryo.to, for Settings > Phone (phone.rs).
        if (answer && 'phoneSeenAt' in answer) invoke('remote_phone_seen', { seenAt: answer.phoneSeenAt ? Date.parse(answer.phoneSeenAt) : null }).catch(() => {});
      }
    } catch (_) {
    } finally {
      remoteBusy = false;
    }
  };
  // Run on remote.rs's native beat, not a timer here: a hidden Store page's
  // timers are slowed to about once a minute.
  window.__kryoRemoteTick = remote;
  // health.rs, when this app's own request to kryo.to got no answer: does
  // this page get one? (An antivirus or proxy can let one through and not
  // the other, KB-0323.)
  window.__kryoHealthTick = () => {
    if (!KRYO) return;
    fetch('/api/health', { cache: 'no-store', credentials: 'omit' })
      .then((r) => r.text().then((body) => send({ health: { code: r.status, body: body.slice(0, 4000) } })))
      .catch(() => send({ health: { code: 0, body: '' } }));
  };
  // Achievements saved to the account (achievements_cloud.rs, kryo.to
  // lib/cloud-achievements.ts), a supporter perk: send what is new, fetch
  // what this PC may lack, and hand kryo.to's answers back.
  let cloudBusy = false;
  const cloud = async () => {
    if (!KRYO || !me || cloudBusy || document.visibilityState === 'prerender') return;
    cloudBusy = true;
    try {
      const pending = await invoke('cloud_achievements_pending', { account: me });
      if (!pending) return;
      const report = { perk: null, sent: [], saved: [], fetched: {} };
      if (pending.games && pending.games.length) {
        const r = await fetch('/api/achievements/cloud', { method: 'POST', credentials: 'include', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ games: pending.games }) });
        const j = await r.json().catch(() => null);
        if (j && typeof j.perk === 'boolean') report.perk = j.perk;
        if (r.ok && j && Array.isArray(j.games)) { report.sent = pending.games; report.saved = j.games; }
      }
      if (pending.fetch && pending.fetch.length) {
        const j = await json('/api/achievements/cloud?appids=' + encodeURIComponent(pending.fetch.join(','))).catch(() => null);
        if (j && j.games && typeof j.games === 'object') {
          if (report.perk === null && typeof j.perk === 'boolean') report.perk = j.perk;
          for (const id of pending.fetch) report.fetched[id] = Array.isArray(j.games[id]) ? j.games[id] : [];
        }
      }
      if (report.perk !== null || report.saved.length || Object.keys(report.fetched).length) await invoke('cloud_achievements_report', { report });
    } catch (_) {
    } finally {
      cloudBusy = false;
    }
  };
  setTimeout(cloud, 8000);
  setInterval(cloud, 30000);
  // kryo.to names a download right before it starts it (the site's
  // game-downloads.tsx): the download can reach the app without the
  // address's #fragment, so this is the context that holds.
  try {
    Object.defineProperty(window, 'kryotoDesktop', {
      value: Object.freeze({
        expectDownload: (slug, title) => invoke('store_expect_download', {
          slug: String(slug || ''),
          title: title ? String(title) : null
        }),
        // This PC's copy of a game, and Play for it, so its page can offer
        // Play instead of Download. `kryoto-library` fires when either changes.
        installed: (slug) => invoke('store_installed', { slug: String(slug || '') }),
        play: (slug) => invoke('store_play', { slug: String(slug || '') }),
        // Any link a game lists, downloaded here: a mirror host the app
        // knows, a file, or a page that opens for the person to start it on.
        download: (url, slug, title) => invoke('store_download_link', {
          url: String(url || ''),
          slug: String(slug || ''),
          title: title ? String(title) : null
        }),
        // A collection's page: install what it holds here (collections.rs).
        installCollection: (collection) => invoke('store_install_collection', { collection }),
        // A link to one of our own files, asked for as this PC's app: the
        // account and this install, which kryo.to counts instead of
        // Cloudflare's check (`store_mint_release`). { url } or { challenge }.
        mint: (releaseId) => invoke('store_mint_release', { releaseId: String(releaseId || '') })
      })
    });
  } catch (_) {}
  // The mouse's back and forward buttons: the app's history, not the page's,
  // so they step through the Store and back into the Library like the arrows.
  const side = (e) => { if (e.button === 3 || e.button === 4) { e.preventDefault(); e.stopPropagation(); return true } return false };
  addEventListener('mousedown', side, true);
  addEventListener('mouseup', (e) => { if (side(e)) invoke('store_nav_button', { forward: e.button === 4 }) }, true);
  // Text size (text_size.rs): Ctrl + / Ctrl - / Ctrl 0 and Ctrl+wheel, as in the
  // shell (src/lib/text-size-keys.ts has the same rules, with tests). After the
  // page's own handlers, so a field that uses the key for itself keeps it.
  {
    const mac = /Mac/i.test(navigator.platform);
    let busy = false, turned = 0, last = -Infinity;
    const step = (s) => { if (busy) return; busy = true; Promise.resolve(invoke('text_size_step', { step: s })).catch(() => {}).finally(() => { busy = false; }); };
    addEventListener('keydown', (e) => {
      if (e.defaultPrevented || e.isComposing || e.altKey) return;
      if (mac ? (!e.metaKey || e.ctrlKey) : (!e.ctrlKey || e.metaKey)) return;
      const s = e.key === '+' || e.key === '=' || e.code === 'NumpadAdd' ? 1
        : e.shiftKey ? null
        : e.key === '-' || e.code === 'NumpadSubtract' ? -1
        : e.key === '0' || e.code === 'Numpad0' || e.code === 'Digit0' ? 0 : null;
      if (s === null) return;
      e.preventDefault();
      step(s);
    });
    addEventListener('wheel', (e) => {
      if (!(mac ? e.metaKey : e.ctrlKey) || e.altKey) return;
      e.preventDefault();
      const px = e.deltaY * (e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? 800 : 1);
      if (Math.sign(px) !== Math.sign(turned)) turned = 0;
      turned += px;
      if (Math.abs(turned) < 50 || e.timeStamp - last < 140) return;
      const s = turned < 0 ? 1 : -1;
      turned = 0; last = e.timeStamp;
      step(s);
    }, { passive: false });
  }
  // Linux: WebKitGTK re-blurs whatever is behind a `backdrop-filter` on the CPU
  // on every frame. kryo.to's landing page has a wall of moving covers behind
  // seven of them, which kept the page's process near 90% and the page choppy.
  // The shell drops the same effect for the same reason (styles.css).
  if (/Linux/i.test(navigator.userAgent) && !/Android/i.test(navigator.userAgent)) {
    const lite = document.createElement('style');
    lite.textContent = '*,*::before,*::after{backdrop-filter:none!important;-webkit-backdrop-filter:none!important}';
    (document.head || document.documentElement).append(lite);
    // Still backgrounds (Settings > Graphics, on by itself while drawing on
    // the CPU): every animation and transition ends at once, so nothing keeps
    // the page repainting. Ended, not removed: what fades in still ends
    // shown, and a menu that waits for its animation to end still closes.
    // kryo.to's pages only: on a mirror's or another site's page a spinner
    // stopped dead reads as a page that hung.
    const still = document.createElement('style');
    still.textContent = '*,*::before,*::after{animation-duration:0.01ms!important;animation-delay:0s!important;animation-iteration-count:1!important;transition-duration:0.01ms!important;transition-delay:0s!important}';
    window.__kryoStill = (on) => {
      try {
        if (on && KRYO) (document.head || document.documentElement).append(still);
        else still.remove();
      } catch (_) {}
    };
    window.__kryoStill(__STILL__);
  }
  // The tab and title bar menus, drawn here: the Store is a web view laid over
  // the shell, so a menu in the shell's page would open underneath it. This
  // one is part of the page - real rounded corners, no second surface to
  // flicker - and picks go back through two commands only this page may call.
  // A plain element under one id, not a shadow root: WebKitGTK did not hit-test
  // into the closed shadow tree, so the pointer never "entered" the menu. Every
  // element is reset (`all:unset`) so the page's own styles do not leak in.
  const menuHost = document.createElement('div');
  menuHost.id = '__kryo-menu';
  const closeMenuUi = () => { if (menuHost.isConnected) menuHost.remove(); menuHost.replaceChildren(); };
  const openMenuUi = (p) => {
    closeMenuUi();
    const c = p.colors || {};
    const r = c.radius || '16px';
    const ir = c.itemRadius || r;
    const hover = c.hover || c.primary, hoverFg = c.hoverForeground || c.primaryForeground;
    const style = document.createElement('style');
    const rules = [
      ['', 'position:fixed;left:0;top:0;width:0;height:0;z-index:2147483647'],
      [' *:not(svg):not(svg *):not(style)', 'all:unset;box-sizing:border-box'],
      [' .panel', `position:fixed;display:block;min-width:max(208px,${p.minWidth || 0}px);max-width:min(420px,calc(100vw - 12px));max-height:calc(100vh - 12px);padding:${c.pad || '4px 0'};overflow:hidden auto;scrollbar-width:thin;
        background:${c.popover};color:${c.foreground};border:1px solid ${c.border};border-radius:${r};
        box-shadow:${c.shadow || '0 25px 50px -12px rgba(0,0,0,.6)'};font:12px/16px ${c.font || 'system-ui,sans-serif'};
        animation:__kryo-pop .18s cubic-bezier(.2,.8,.2,1) both;user-select:none`],
      [' .item', `display:flex;align-items:center;gap:8px;width:100%;padding:6px 12px;cursor:pointer;
        border-radius:${ir};transition:color .12s,background-color .12s`],
      [' .item:hover, #__kryo-menu .item:focus', `background:${hover};color:${hoverFg}`],
      [' .item.danger', `color:${c.destructive}`],
      [' .item.danger:hover, #__kryo-menu .item.danger:focus', `background:${c.destructive};color:${c.destructiveForeground}`],
      [' .item[disabled]', 'opacity:.4;pointer-events:none'],
      [' .ico', 'display:grid;place-items:center;width:14px;height:14px;flex:none'],
      [' .ico svg', 'width:14px;height:14px'],
      [' .label', 'display:block;flex:1;white-space:nowrap;overflow:hidden;text-overflow:ellipsis'],
      [' .hint', 'display:block;font-size:10px;letter-spacing:.05em;opacity:.6;white-space:nowrap'],
      [' .sep', `display:block;height:1px;margin:4px 0;background:${c.border}`],
      [' .head', `display:block;padding:8px 12px 4px;font-size:10px;letter-spacing:.1em;text-transform:uppercase;color:${c.muted}`],
    ];
    style.textContent = rules.map(([sel, decl]) => `#__kryo-menu${sel}{${decl}}`).join('\n')
      + '\n@keyframes __kryo-pop{from{opacity:0;transform:scale(.97)}to{opacity:1;transform:none}}';
    const panel = document.createElement('div');
    panel.className = 'panel';
    panel.setAttribute('role', 'menu');
    panel.tabIndex = -1;
    const el = (tag, cls, text) => { const n = document.createElement(tag); n.className = cls; if (text !== undefined) n.textContent = text; return n; };
    for (const item of p.items || []) {
      if (item.separator) { panel.append(el('div', 'sep')); continue; }
      if (item.heading !== undefined) { panel.append(el('div', 'head', String(item.heading))); continue; }
      const row = el('button', 'item' + (item.danger ? ' danger' : ''));
      row.type = 'button';
      row.setAttribute('role', 'menuitem');
      row.disabled = !!item.disabled;
      const ico = el('span', 'ico');
      // The shell's own lucide markup, rendered by the main window (a checked
      // row's check included).
      if (item.icon) ico.innerHTML = item.icon;
      row.append(ico, el('span', 'label', String(item.label)));
      if (item.hint) row.append(el('span', 'hint', String(item.hint)));
      row.addEventListener('click', () => { closeMenuUi(); invoke('store_menu_pick', { id: item.id }); });
      panel.append(row);
    }
    panel.addEventListener('pointerenter', () => invoke('store_menu_hover', { inside: true }));
    panel.addEventListener('pointerleave', () => invoke('store_menu_hover', { inside: false }));
    panel.addEventListener('keydown', (e) => {
      const rows = Array.from(panel.querySelectorAll('.item:not([disabled])'));
      const at = rows.indexOf(document.activeElement);
      if (e.key === 'Escape') { e.preventDefault(); invoke('menu_close'); }
      else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        const next = e.key === 'ArrowDown' ? (at + 1) % rows.length : (at <= 0 ? rows.length - 1 : at - 1);
        if (rows[next]) rows[next].focus();
      }
    });
    menuHost.append(style, panel);
    document.documentElement.append(menuHost);
    // Under the anchor, kept inside the page; taller than the page, it scrolls.
    const w = panel.offsetWidth, h = panel.offsetHeight;
    const left = Math.max(6, Math.min(p.right ? p.anchorRight - w : p.x, innerWidth - w - 6));
    const top = Math.max(0, Math.min(p.y, innerHeight - h - 6));
    panel.style.left = left + 'px';
    panel.style.top = top + 'px';
    if (p.focus) panel.focus({ preventScroll: true });
  };
  window.__kryoMenu = { open: openMenuUi, close: closeMenuUi };
  // A press anywhere else in the page closes an open menu.
  addEventListener('pointerdown', (e) => {
    if (menuHost.contains(e.target)) return;
    invoke('menu_close');
  }, true);
  // A plain link that leaves kryo.to (Discord, Reddit, YouTube, a filehost's
  // page) opens in the system browser: window.open goes through the Store's
  // new-window handler, which sends anything not kryo.to out of the app.
  // Bubble phase, so a link the page handles itself (defaultPrevented) is left
  // alone; top frame only, since this script is, so ads and captchas in
  // iframes keep working. `target=_blank` already takes that path by itself.
  addEventListener('click', (e) => {
    if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (!a || a.hasAttribute('download') || (a.target && a.target !== '_self')) return;
    let url;
    try { url = new URL(a.href, location.href); } catch (_) { return; }
    if (url.protocol !== 'https:' && url.protocol !== 'http:') return;
    if (url.origin === location.origin || /(^|\.)kryo\.to$/.test(url.hostname)) return;
    e.preventDefault();
    window.open(url.href, '_blank', 'noopener');
  });
  addEventListener('offline', () => send({ error: 'offline' }));
  report('load');
  who(true);
  setInterval(() => who(false), 60000);
})();
"#;

pub(crate) fn open_external_url(url: &str) -> Result<(), String> {
    let parsed: url::Url = url.parse().map_err(|_| "Not a valid address.".to_string())?;
    if !allowed_browser_url(&parsed) {
        return Err(block_reason(&parsed));
    }
    open_with_system(parsed.as_str())
}

/// Hand an address to whatever this system opens it with.
pub(crate) fn open_with_system(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x0800_0000)
            .spawn()
    };
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    return linux_open::open(url);
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Open a link in the system browser.
#[tauri::command(async)]
fn open_external(url: String) -> Result<(), String> {
    open_external_url(&url)
}

/// The game a kryo.to page is showing: its own page (`/game/<slug>`), or the
/// card open on the home and browse boards (`?game=<slug>`), whose modal has
/// its own Download.
fn game_slug(url: &url::Url, settings: &settings::Settings) -> Option<String> {
    if !settings::is_catalog_origin(url, settings) {
        return None;
    }
    let valid = |s: &str| collections::plain_slug(&s.to_ascii_lowercase());
    let mut parts = url.path_segments()?;
    // A tester's page for a game in testing (`/testers/<slug>`) is that game's
    // page too. Unnamed, its download was looked up by title, which a game
    // still in testing does not answer, so it went into the library with no
    // game and its pages kept showing Download instead of Play (KB-0353).
    if matches!(parts.next(), Some("game" | "testers")) {
        if let Some(slug) = parts.next().filter(|s| valid(s)) {
            return Some(slug.to_ascii_lowercase());
        }
    }
    url.query_pairs()
        .find(|(k, _)| k == "game")
        .map(|(_, v)| v.into_owned())
        .filter(|s| valid(s))
        .map(|s| s.to_ascii_lowercase())
}

fn download_context(url: &url::Url) -> (Option<String>, Option<String>) {
    let Some(fragment) = url.fragment() else { return (None, None) };
    let fields: std::collections::HashMap<String, String> =
        url::form_urlencoded::parse(fragment.as_bytes()).into_owned().collect();
    let slug = fields.get("kryoto-game").filter(|slug| collections::plain_slug(&slug.to_ascii_lowercase()));
    let title = fields.get("kryoto-title").filter(|title| !title.trim().is_empty() && title.len() <= 300);
    (slug.map(|slug| slug.to_ascii_lowercase()), title.cloned())
}

/// Create the Store web view (or move it) inside the main window.
///
/// Built here rather than from JavaScript because the two hooks that make it a
/// client and not a browser tab only exist on the Rust builder: downloads of
/// kryo.to's files are taken over by the Downloads manager, and pop-ups open
/// in the same view (kryo.to) or the system browser (anywhere else).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn store_mount(
    app: tauri::AppHandle,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    visible: Option<bool>,
    user_agent: Option<String>,
    // The shell's devicePixelRatio; see placement.rs.
    scale: Option<f64>,
    viewport_width: Option<f64>,
) -> Result<(), String> {
    let window = app.get_window("main").ok_or("The main window is gone.")?;
    let scale = placement::shell_scale(&window, scale, viewport_width)?;
    menus::set_store_origin(x, y);
    if let Some(view) = app.get_webview(STORE) {
        placement::place(&view, x, y, width, height, scale)?;
        #[cfg(target_os = "linux")]
        linux_overlay::place(&view, x, y, width, height, scale);
        // Visibility is `store_visible`'s job: a resize while a dialog is up
        // must not bring the page back over it.
        return Ok(());
    }
    let parsed: url::Url = url.parse().map_err(|_| "Not a valid address.".to_string())?;
    let endpoint = settings::catalog_endpoint(&settings::load(&app));
    let parsed = map_catalog_url(parsed, &endpoint)?;
    let window = app.get_window("main").ok_or("The main window is gone.")?;
    let popup_app = app.clone();
    let mut builder = WebviewBuilder::new(STORE, WebviewUrl::External(parsed));
    // The browser's own user agent with the client named on the end, so
    // kryo.to can tell it is inside Kryoto Desktop: it drops the navigation
    // the client already has, and a phone approving a sign-in sees
    // "Kryoto Desktop Client" instead of a browser's name.
    if let Some(ua) = user_agent.filter(|u| !u.trim().is_empty() && u.len() < 512) {
        let ua = if ua.contains("KryotoDesktop/") { ua } else { format!("{ua} KryotoDesktop/{}", env!("CARGO_PKG_VERSION")) };
        builder = builder.user_agent(&ua);
    }
    let builder = builder.transparent(true);
    #[cfg(not(target_os = "linux"))]
    let builder = builder.on_download(|webview, event| match event {
            DownloadEvent::Requested { url, .. } => {
                let settings = settings::load(webview.app_handle());
                if !downloads::is_ours(&url, &settings) {
                    // Only the host: the address may carry a signed link.
                    logging::info("download", &format!("Store download left to the web view: {}", url.host_str().unwrap_or(url.scheme())));
                    return true;
                }
                let (slug, title) = download_game(webview.app_handle(), &url, webview.url().ok(), &settings);
                let mut clean_url = url;
                clean_url.set_fragment(None);
                // Off this thread: it is the window's own, and queueing reads the
                // library and saves the queue to disk (downloads.rs `enqueue`).
                let app = webview.app_handle().clone();
                std::thread::spawn(move || downloads::enqueue(&app, clean_url.to_string(), slug, title));
                false
            }
            _ => true,
        });
    let builder = builder.on_new_window(move |url, _features| {
            let endpoint = settings::catalog_endpoint(&settings::load(&popup_app));
            let url = match map_catalog_url(url.clone(), &endpoint) {
                Ok(url) => url,
                Err(error) => {
                    let _ = popup_app.emit(
                        "browser-error",
                        BrowserErrorEvent { url: url.to_string(), reason: error },
                    );
                    return NewWindowResponse::Deny;
                }
            };
            if is_kryoto(&url, &popup_app) && is_image_file(&url) {
                // A picture "in a new tab" (a screenshot): put in the Store,
                // it would replace the site with a bare image, signed-out
                // looking, until the next page. The browser shows it instead.
                // Off the UI thread: on Linux the opener waits to see it work.
                let target = url.to_string();
                std::thread::spawn(move || {
                    let _ = open_external_url(&target);
                });
            } else if is_kryoto(&url, &popup_app) {
                if let Some(view) = popup_app.get_webview(STORE) {
                    let _ = view.navigate(url);
                }
            } else if let Some(slug) = mirror_on_game_page(&popup_app, &url) {
                // A mirror pressed on a game's page downloads here, from
                // that mirror, instead of in a browser.
                if let Err(e) = downloads::enqueue_mirror(&popup_app, url.to_string(), Some(slug), None, None) {
                    let _ = popup_app.emit("notify", downloads::Notice::new("Can't use that mirror", &e, None));
                }
            } else if allowed_browser_url(&url) {
                // Off the UI thread: on Linux the opener waits to see it work.
                let target = url.to_string();
                std::thread::spawn(move || {
                    let _ = open_external_url(&target);
                });
            }
            NewWindowResponse::Deny
        });
    let (position, size) = placement::rect(x, y, width, height, scale);
    let view = window.add_child(builder, position, size).map_err(|e| e.to_string())?;
    display_env::watch_crashes(&view);
    adblock::install(&view, &settings::load(&app));
    #[cfg(target_os = "linux")]
    linux_store_downloads::install(&view)?;
    if visible == Some(false) {
        let _ = view.hide();
    }
    #[cfg(target_os = "linux")]
    linux_overlay::place(&view, x, y, width, height, scale);
    #[cfg(windows)]
    allow_repeat_downloads(&view, settings::load(&app));
    Ok(())
}

/// kryo.to starts a download once its check has passed, which is no longer the
/// click itself. Chromium lets a page do that once; after that it asks before
/// every further download, and WebView2 has nowhere to ask, so the second game
/// of a session never arrived. kryo.to pages may; nothing else is let through.
#[cfg(windows)]
fn allow_repeat_downloads(view: &tauri::Webview, settings: settings::Settings) {
    let _ = view.with_webview(|w| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use webview2_com::PermissionRequestedEventHandler;
        let Ok(core) = w.controller().CoreWebView2() else { return };
        let handler = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            args.PermissionKind(&mut kind)?;
            if kind != COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS {
                return Ok(());
            }
            let mut uri = windows::core::PWSTR::null();
            args.Uri(&mut uri)?;
            let uri = webview2_com::take_pwstr(uri);
            if uri
                .parse::<url::Url>()
                .is_ok_and(|u| downloads::is_ours(&u, &settings))
            {
                args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
            }
            Ok(())
        }));
        let mut token = Default::default();
        let _ = core.add_PermissionRequested(&handler, &mut token);
    });
}

#[tauri::command]
fn store_visible(app: tauri::AppHandle, visible: bool) -> Result<(), String> {
    menus::set_store_shown(visible);
    let Some(view) = app.get_webview(STORE) else { return Ok(()) };
    if visible { view.show() } else { view.hide() }.map_err(|e| e.to_string())?;
    if visible {
        // WebKitGTK 2.54 can show it again with only the changed parts drawn.
        #[cfg(target_os = "linux")]
        linux_overlay::repaint(&view);
        let _ = view.set_focus();
    } else if app.get_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false) {
        // The keyboard back to the shell: a hidden Store kept it, so after the
        // Store a controller (or the keys) moved nothing until a click.
        if let Some(shell) = app.get_webview("main") {
            let _ = shell.set_focus();
        }
    }
    Ok(())
}

/// A mouse back/forward button pressed in the Store: the shell steps its one
/// history, as its arrows do.
#[tauri::command]
fn store_nav_button(app: tauri::AppHandle, forward: bool) {
    let _ = app.emit_to("main", "nav-button", forward);
}

/// kryo.to is about to start a download: which game it is. Sent by the page
/// (`window.kryotoDesktop.expectDownload`, from BROWSER_STATE_SCRIPT) right
/// before it navigates to the file. Only a kryo.to page in the Store may say.
#[tauri::command]
fn store_expect_download(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    slug: String,
    title: Option<String>,
) -> Result<(), String> {
    if webview.label() != STORE {
        return Err("Only the Store names its downloads.".into());
    }
    let page = webview.url().map_err(|e| e.to_string())?;
    if !is_kryoto(&page, &app) {
        return Err("Only kryo.to names its downloads.".into());
    }
    let slug = slug.trim().to_ascii_lowercase();
    if !collections::plain_slug(&slug) {
        return Err("Not a kryo.to game.".into());
    }
    let title = title
        .map(|t| t.trim().chars().filter(|c| !c.is_control()).take(300).collect::<String>())
        .filter(|t| !t.is_empty());
    logging::info("download", &format!("kryo.to announced {slug}"));
    let state = app.state::<PendingDownload>();
    let mut pending = state.0.lock().map_err(|_| "busy".to_string())?;
    // The page announces right before it navigates to the file, so an
    // announcement still waiting is a download that has not reached the app.
    if let Some(earlier) = pending.replace(ExpectedDownload { slug, title, at: std::time::Instant::now() }) {
        logging::warn(
            "download",
            &format!("the announcement of {} from {:.1} s before had not reached the app", earlier.slug, earlier.at.elapsed().as_secs_f32()),
        );
    }
    Ok(())
}

/// The call came from kryo.to, showing in the Store: the only page that may
/// use the Store's own commands.
pub(crate) fn from_kryoto_store(app: &tauri::AppHandle, webview: &tauri::Webview) -> Result<(), String> {
    if webview.label() != STORE || !webview.url().map(|u| is_kryoto(&u, app)).unwrap_or(false) {
        return Err("Only kryo.to in the Store may ask.".into());
    }
    Ok(())
}

/// `kryotoDesktop.mint`'s answer: the link, or that only Cloudflare's check
/// will do (signed out), or what went wrong in words.
#[derive(Serialize)]
struct StoreMint {
    url: Option<String>,
    challenge: bool,
    error: Option<String>,
}

/// A press on Download in the Store, minted as this PC's app.
///
/// The page's own request to kryo.to carried no install id (a page never
/// learns it), so kryo.to could not recognise the install and fell back to
/// Cloudflare's check, which fails in some web views: about 300 refused
/// downloads in the logs ("not recognised as an install on Windows"). The app
/// mints instead, with the Store's session, this install's id and a proof of
/// work when asked (phone.rs `mint_release`); the id never reaches the page.
#[tauri::command]
async fn store_mint_release(app: tauri::AppHandle, webview: tauri::Webview, release_id: String) -> Result<StoreMint, String> {
    from_kryoto_store(&app, &webview)?;
    let answer = match phone::session(&app) {
        Ok(session) => phone::mint_release(&app, &session, release_id.trim(), None).await,
        Err(_) => Err(phone::MintError::Challenge),
    };
    Ok(match answer {
        Ok(url) => StoreMint { url: Some(url), challenge: false, error: None },
        // Signed out, or a check only the page can pass: the page asks as before.
        Err(phone::MintError::Challenge | phone::MintError::SignedOut) => StoreMint { url: None, challenge: true, error: None },
        Err(phone::MintError::Other(e)) => StoreMint { url: None, challenge: false, error: Some(e) },
    })
}

/// A row picked in the menu the Store's own page draws (`menus.rs`). Only a
/// kryo.to page in the Store may say, and only for the menu that is open.
#[tauri::command]
fn store_menu_pick(app: tauri::AppHandle, webview: tauri::Webview, id: String) -> Result<(), String> {
    from_kryoto_store(&app, &webview)?;
    menus::menu_pick(app, id);
    Ok(())
}

/// The pointer entered or left that menu.
#[tauri::command]
fn store_menu_hover(app: tauri::AppHandle, webview: tauri::Webview, inside: bool) -> Result<(), String> {
    from_kryoto_store(&app, &webview)?;
    menus::menu_hover(app, inside);
    Ok(())
}

/// This PC's copy of a game, for its kryo.to page: Play instead of Download,
/// the way Steam's store page shows an installed game
/// (`kryotoDesktop.installed`, kryo.to's game-downloads.tsx).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct InstalledGame {
    title: String,
    /// The kryo.to build it has, when it came from a download.
    version: Option<String>,
    running: bool,
}

fn installed_by_slug(app: &tauri::AppHandle, slug: &str) -> Option<library::LibraryGame> {
    library::load(app)
        .ok()?
        .into_iter()
        .find(|g| g.slug.as_deref() == Some(slug) && std::path::Path::new(&g.install_dir).is_dir())
}

#[tauri::command(async)]
fn store_installed(app: tauri::AppHandle, webview: tauri::Webview, slug: String) -> Result<Option<InstalledGame>, String> {
    from_kryoto_store(&app, &webview)?;
    let Some(game) = installed_by_slug(&app, &slug) else { return Ok(None) };
    let running = app
        .try_state::<library::Running>()
        .is_some_and(|r| r.0.lock().map(|m| m.contains_key(&game.id)).unwrap_or(false));
    Ok(Some(InstalledGame { title: game.title, version: game.version, running }))
}

/// Play pressed on the game's kryo.to page: the shell starts it the way its
/// own Play does (launch choice, Ask every time).
#[tauri::command(async)]
fn store_play(app: tauri::AppHandle, webview: tauri::Webview, slug: String) -> Result<(), String> {
    from_kryoto_store(&app, &webview)?;
    let game = installed_by_slug(&app, &slug).ok_or("That game is not installed on this PC.")?;
    app.emit_to("main", "store-play", game.id).map_err(|e| e.to_string())
}

/// A download link pressed on a game's kryo.to page (`kryotoDesktop.download`):
/// downloaded here from that link, whatever site it is on.
#[tauri::command]
fn store_download_link(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    url: String,
    slug: String,
    title: Option<String>,
) -> Result<(), String> {
    from_kryoto_store(&app, &webview)?;
    let slug = slug.trim().to_ascii_lowercase();
    if !collections::plain_slug(&slug) {
        return Err("Not a kryo.to game.".into());
    }
    let title = title
        .map(|t| t.trim().chars().filter(|c| !c.is_control()).take(300).collect::<String>())
        .filter(|t| !t.is_empty());
    // MEGA (and a filez.stream address without its key) only give their files
    // to their own page: those open in the browser, as the link would
    // anywhere else. A filez.stream file link is downloaded here (filez.rs).
    if resolvers::classify_any(&url).is_none() {
        let parsed: url::Url = url.parse().map_err(|_| "Not a valid link.".to_string())?;
        if !allowed_browser_url(&parsed) {
            return Err("Not a web link.".into());
        }
        return open_external_url(parsed.as_str());
    }
    downloads::enqueue_mirror(&app, url, Some(slug), title, None)
}

/// The library or what is running changed: a kryo.to page showing Play or
/// Download asks again (`kryoto-library`). Called by the shell, which sees both.
#[tauri::command]
fn store_library_changed(app: tauri::AppHandle, webview: tauri::Webview) {
    if webview.label() != "main" {
        return;
    }
    if let Some(store) = app.get_webview(STORE) {
        let _ = store.eval("dispatchEvent(new Event('kryoto-library'))");
    }
}

/// The look options kryo.to keeps on the account and Desktop passes on (`store_set_look`).
const LOOK_FIELDS: [&str; 5] = ["design", "textSize", "density", "contrast", "transparency"];

/// Design and Shelf's look options, chosen in the shell.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LookPatch {
    design: Option<String>,
    text_size: Option<u32>,
    density: Option<String>,
    contrast: Option<String>,
    transparency: Option<String>,
}

/// Only the values kryo.to accepts (its CONTRACT.md), as the JSON its
/// `PATCH /api/account/appearance` takes. Anything else is refused whole.
fn look_patch_json(patch: LookPatch) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let mut out = serde_json::Map::new();
    let mut text = |key: &str, value: Option<String>, allowed: [&str; 2]| -> Result<(), String> {
        if let Some(v) = value {
            if !allowed.contains(&v.as_str()) {
                return Err(format!("Unknown {key}."));
            }
            out.insert(key.into(), v.into());
        }
        Ok(())
    };
    text("design", patch.design, ["shelf", "classic"])?;
    text("density", patch.density, ["comfortable", "compact"])?;
    text("contrast", patch.contrast, ["standard", "more"])?;
    text("transparency", patch.transparency, ["glass", "solid"])?;
    if let Some(size) = patch.text_size {
        if !matches!(size, 90 | 100 | 112 | 125) {
            return Err("Unknown text size.".into());
        }
        out.insert("textSize".into(), size.into());
    }
    Ok(out)
}

/// Kryoto's language as picked in the shell for this PC (Settings > Language,
/// when it is not "Follow kryo.to"), told to kryo.to in the Store so its pages
/// are drawn in the language the app is in; `None` when the app follows the
/// account again. The page keeps it and says so with its look (`languageApp`).
/// False when the Store is not on kryo.to just now (the shell tries again).
#[tauri::command]
fn store_set_language(app: tauri::AppHandle, webview: tauri::Webview, language: Option<String>) -> Result<bool, String> {
    if webview.label() != "main" {
        return Err("Not allowed here.".into());
    }
    let code = store_language_json(language.as_deref())?;
    let view = store(&app)?;
    let url = view.url().map_err(|e| e.to_string())?;
    if !is_kryoto(&url, &app) {
        return Ok(false);
    }
    view.eval(format!("window.__kryoDesktopSetLanguage&&window.__kryoDesktopSetLanguage({code})")).map_err(|e| e.to_string())?;
    Ok(true)
}

/// A language code as JavaScript (`"pt-BR"`), or `null`. Only what a code is
/// made of: letters, digits and hyphens.
fn store_language_json(language: Option<&str>) -> Result<String, String> {
    match language {
        None => Ok("null".into()),
        Some(code) if !code.is_empty() && code.len() <= 16 && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => Ok(format!("\"{code}\"")),
        Some(_) => Err("Unknown language.".into()),
    }
}

/// Design and the look options chosen in the shell, told to kryo.to in the
/// Store: the page applies them and keeps them as it keeps its own (a guest's
/// on this PC), and saves them to the signed-in account, so the site and every
/// other app follow. The page then reports its look back as usual
/// (`catalog-appearance`), or `store-look-failed` when the account refused.
/// False when the Store is not on kryo.to just now (the shell tries again).
#[tauri::command]
fn store_set_look(app: tauri::AppHandle, webview: tauri::Webview, patch: LookPatch) -> Result<bool, String> {
    if webview.label() != "main" {
        return Err("Not allowed here.".into());
    }
    let json = look_patch_json(patch)?;
    if json.is_empty() {
        return Ok(true);
    }
    let view = store(&app)?;
    let url = view.url().map_err(|e| e.to_string())?;
    if !is_kryoto(&url, &app) {
        return Ok(false);
    }
    view.eval(format!("window.__kryoDesktopSetLook&&window.__kryoDesktopSetLook({})", serde_json::Value::Object(json)))
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// Kryoto path shortcut (menus, tabs). Path-only, same origin.
#[tauri::command]
fn navigate_catalog(app: tauri::AppHandle, path: String) -> Result<(), String> {
    if !path.starts_with('/') || path.contains("://") || path.contains('\\') {
        return Err("Invalid catalog path".to_string());
    }
    let endpoint = settings::catalog_endpoint(&settings::load(&app));
    browser_navigate(app, format!("{endpoint}{path}"))
}

/// Address-bar navigation. Only http(s) without credentials.
#[tauri::command]
fn browser_navigate(app: tauri::AppHandle, url: String) -> Result<(), String> {
    let parsed: url::Url = url.trim().parse().map_err(|_| "That address is not a valid URL.".to_string())?;
    if !allowed_browser_url(&parsed) {
        return Err(block_reason(&parsed));
    }
    if !parsed.username().is_empty() {
        return Err("Addresses with embedded credentials are blocked.".to_string());
    }
    let endpoint = settings::catalog_endpoint(&settings::load(&app));
    store(&app)?.navigate(map_catalog_url(parsed, &endpoint)?).map_err(|e| e.to_string())
}

/// The Store page's report, taken off the UI thread.
///
/// A sync command runs on the window's own thread, and a report that says who
/// is signed in sets off file reads and writes (the account's hidden games
/// against the library, cloud saves, chat's account, the player name), on a
/// hard disk too. Signing in was where it showed: the window stopped answering
/// ("Not responding") until they were done. The command only queues the report
/// now; one thread works through them in the order they came, so a sign-in and
/// a sign-out can never swap places.
#[tauri::command]
fn report_catalog_state(app: tauri::AppHandle, state: BrowserReport) -> Result<(), String> {
    static QUEUE: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<BrowserReport>>> = std::sync::OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<BrowserReport>();
        let app = app.clone();
        std::thread::Builder::new()
            .name("store-reports".into())
            .spawn(move || {
                for state in rx {
                    let _ = take_catalog_report(&app, state);
                }
            })
            .ok();
        std::sync::Mutex::new(tx)
    });
    queue.lock().unwrap_or_else(|e| e.into_inner()).send(state).map_err(|e| e.to_string())
}

fn take_catalog_report(app: &tauri::AppHandle, state: BrowserReport) -> Result<(), String> {
    let app = app.clone();
    let view = store(&app)?;
    let actual = view.url().map_err(|e| e.to_string())?;
    // Only kryo.to itself may say who is signed in, or what is in their inbox.
    if is_kryoto(&actual, &app) {
        // Its own page, not an error page standing at its address.
        if state.url.parse::<url::Url>().is_ok_and(|u| is_kryoto(&u, &app)) {
            KRYOTO_ANSWERED.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if let Some(appearance) = state.appearance.filter(|v| matches!(v["theme"].as_str(), Some("light" | "dark"))) {
            let _ = app.emit_to("main", "catalog-appearance", appearance);
        }
        if let Some(keys) = state.look_failed {
            let keys: Vec<String> = keys.into_iter().filter(|k| LOOK_FIELDS.contains(&k.as_str())).collect();
            if !keys.is_empty() {
                let _ = app.emit_to("main", "store-look-failed", keys);
            }
        }
        if let Some(account) = state.account {
            logging::set_account(account.as_ref().map(|a| a.username.clone()));
            discord_rpc::set_account(&app, account.as_ref().map(|a| a.username.as_str()), account.as_ref().is_some_and(|a| a.anonymous));
            phone::set_account(account.as_ref().map(|a| phone::PhoneProfile {
                username: a.username.clone(),
                display_name: a.display_name.clone(),
                avatar_url: a.avatar_url.clone(),
                supporter: a.supporter,
                kryos: a.kryos,
                counts: Default::default(),
            }));
            player_name::remember_account(&app, account.as_ref().map(|a| a.username.as_str()));
            saves::set_account(&app, account.as_ref().map(|a| a.username.as_str()), account.as_ref().is_some_and(|a| a.cloud_saves));
            // Remote follows the signed-in account's own answer; signed out is off.
            remote::set_consent(&app, account.as_ref().map(|a| (a.remote, a.remote_decided)));
            chat::follow_account(&app, account.as_ref().map(|a| a.id.as_str()));
            // Downloads that stopped for a sign-in go again once there is one.
            phone::account_reported(&app, account.is_some());
            if account.is_none() {
                collections::signed_out(&app);
            }
            let _ = app.emit_to("main", "account-state", account);
        }
        if let Some(friends) = state.friends {
            let _ = app.emit_to("main", "friends-state", friends);
        }
        if let Some(inbox) = state.inbox {
            let _ = app.emit_to("main", "inbox-state", inbox);
        }
        if let Some(health) = state.health {
            health::page_answered(health.code, health.body.chars().take(4000).collect());
        }
        if let Some(news) = state.news {
            let _ = app.emit_to("main", "news-state", news);
        }
        if let Some(saved) = state.saved {
            phone::set_saved(&saved);
            // A kryo.to from before hidden games sends no list: nothing to follow.
            if let Some(list) = saved["hidden"].as_array() {
                let slugs: Vec<String> = list.iter().filter_map(|s| s.as_str().map(String::from)).collect();
                if let Err(e) = library::account_hidden(&app, &slugs) {
                    logging::error("library", &format!("hidden games: {e}"));
                }
            }
            let _ = app.emit_to("main", "saved-state", saved);
        }
        if let Some(lists) = state.collections {
            collections::report(&app, lists);
        }
    }
    // Any site the Store shows: only a yes or no, nothing about what plays.
    if let Some(playing) = state.media {
        let _ = app.emit_to("main", "store-media", playing);
    }
    if state.input {
        let _ = app.emit_to("main", "store-input", ());
    }
    let same_origin = |u: &str| u.parse::<url::Url>().ok().filter(|u| u.origin() == actual.origin());
    let url = same_origin(&state.url).unwrap_or_else(|| actual.clone());
    let error = state.error.map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v != "offline");
    emit_state(
        &app,
        BrowserState {
            url: url.to_string(),
            title: state.title.unwrap_or_default(),
            loading: state.loading,
            nav: state.nav.filter(|n| matches!(n.as_str(), "load" | "push" | "replace" | "pop")),
            back: state.back.as_deref().and_then(same_origin).map(|u| u.to_string()),
            forward: state.forward.as_deref().and_then(same_origin).map(|u| u.to_string()),
            error,
        },
    );
    Ok(())
}

/// Sign out of kryo.to in the Store (its logout is a POST, not a page).
#[tauri::command]
fn store_sign_out(app: tauri::AppHandle) -> Result<(), String> {
    let view = store(&app)?;
    if !view.url().map(|u| is_kryoto(&u, &app)).unwrap_or(false) {
        // The Store is on another site: kryo.to first, and the sign-out when it
        // has loaded, so the one press does it.
        let endpoint = settings::catalog_endpoint(&settings::load(&app));
        *SIGN_OUT_NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
        return view
            .navigate(format!("{endpoint}/").parse().map_err(|e: url::ParseError| e.to_string())?)
            .map_err(|e| e.to_string());
    }
    view.eval(SIGN_OUT).map_err(|e| e.to_string())
}

const SIGN_OUT: &str = "fetch('/api/auth/logout',{method:'POST',credentials:'include'}).finally(()=>{location.href='/'})";

/// Sign out as soon as kryo.to has loaded in the Store, unless that takes so
/// long (no connection) that it would come as a surprise.
static SIGN_OUT_NEXT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

fn sign_out_is_due() -> bool {
    SIGN_OUT_NEXT.lock().unwrap_or_else(|e| e.into_inner()).take().is_some_and(|asked| asked.elapsed().as_secs() < 30)
}

/// Mark kryo.to notifications read, then have the page report again: every one,
/// or with `ids` only those (one opened from the bell, KB-0291).
#[tauri::command]
fn store_mark_read(app: tauri::AppHandle, ids: Option<Vec<String>>) -> Result<(), String> {
    let ids: Vec<String> = ids
        .unwrap_or_default()
        .into_iter()
        .filter(|id| !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit()))
        .take(50)
        .collect();
    let view = store(&app)?;
    if !view.url().map(|u| is_kryoto(&u, &app)).unwrap_or(false) {
        return Err("Open kryo.to first.".into());
    }
    let body = if ids.is_empty() { serde_json::json!({ "all": true }) } else { serde_json::json!({ "ids": ids }) };
    let body = serde_json::to_string(&body.to_string()).map_err(|e| e.to_string())?;
    view.eval(format!(
        "fetch('/api/notifications',{{method:'POST',credentials:'include',headers:{{'content-type':'application/json'}},body:{body}}}).finally(()=>window.__kryoDesktopRefresh&&window.__kryoDesktopRefresh())"
    ))
    .map_err(|e| e.to_string())
}

/// Tell kryo.to these notifications were shown here as system notifications,
/// so the account's other devices (Kryoto Mobile) do not show them again.
/// Runs in the Store's page, with the session the player signed in with.
#[tauri::command]
fn store_notifications_shown(app: tauri::AppHandle, ids: Vec<String>) -> Result<(), String> {
    let ids: Vec<String> = ids.into_iter().filter(|id| !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())).take(50).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let view = store(&app)?;
    if !view.url().map(|u| is_kryoto(&u, &app)).unwrap_or(false) {
        return Err("Open kryo.to first.".into());
    }
    let body = serde_json::to_string(&serde_json::json!({ "shown": ids })).map_err(|e| e.to_string())?;
    view.eval(format!(
        "fetch('/api/notifications',{{method:'POST',credentials:'include',headers:{{'content-type':'application/json'}},body:{}}}).catch(()=>{{}})",
        serde_json::to_string(&body).map_err(|e| e.to_string())?
    ))
    .map_err(|e| e.to_string())
}

/// Set a game's status in the account's kryo.to library (`playing`, `plan`,
/// `completed`, `onhold`, `dropped`, `favorite`, `notinterested`), or take it out with `None`.
/// Runs in the Store's page, with the session the player signed in with.
#[tauri::command]
fn store_set_status(
    app: tauri::AppHandle,
    slug: String,
    status: Option<String>,
    title: Option<String>,
    cover: Option<String>,
) -> Result<(), String> {
    const STATUSES: [&str; 7] = ["playing", "plan", "completed", "onhold", "dropped", "favorite", "notinterested"];
    let slug = slug.trim().to_ascii_lowercase();
    if !collections::plain_slug(&slug) {
        return Err("Not a kryo.to game.".into());
    }
    if status.as_deref().is_some_and(|s| !STATUSES.contains(&s)) {
        return Err("Not a library status.".into());
    }
    let view = store(&app)?;
    if !view.url().map(|u| is_kryoto(&u, &app)).unwrap_or(false) {
        return Err("Open kryo.to first.".into());
    }
    let call = match status {
        Some(s) => {
            let body = serde_json::json!({
                "slug": slug,
                "status": s,
                "title": title.unwrap_or_default(),
                "cover": cover.unwrap_or_default(),
            })
            .to_string();
            let body = serde_json::to_string(&body).map_err(|e| e.to_string())?;
            format!(
                "fetch('/api/account/library',{{method:'PUT',credentials:'include',headers:{{'content-type':'application/json'}},body:{body}}})"
            )
        }
        None => format!("fetch('/api/account/library?slug={slug}',{{method:'DELETE',credentials:'include'}})"),
    };
    view.eval(format!("{call}.finally(()=>window.__kryoDesktopRefresh&&window.__kryoDesktopRefresh())"))
        .map_err(|e| e.to_string())
}

/// Move many games in the account's kryo.to library to one status at once, or
/// take them all out with `None` (kryo.to `/api/account/library/bulk`, suggestion
/// #70). Runs in the Store's page, like `store_set_status`.
#[tauri::command]
fn store_set_status_many(app: tauri::AppHandle, slugs: Vec<String>, status: Option<String>) -> Result<(), String> {
    const STATUSES: [&str; 7] = ["playing", "plan", "completed", "onhold", "dropped", "favorite", "notinterested"];
    if slugs.is_empty() || slugs.len() > 5000 {
        return Err("Choose between 1 and 5,000 games.".into());
    }
    if slugs.iter().any(|s| s.is_empty() || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
        return Err("Not a kryo.to game.".into());
    }
    if status.as_deref().is_some_and(|s| !STATUSES.contains(&s)) {
        return Err("Not a library status.".into());
    }
    let view = store(&app)?;
    if !view.url().map(|u| is_kryoto(&u, &app)).unwrap_or(false) {
        return Err("Open kryo.to first.".into());
    }
    let body = match status {
        Some(s) => serde_json::json!({ "slugs": slugs, "status": s }),
        None => serde_json::json!({ "slugs": slugs, "remove": true }),
    }
    .to_string();
    let body = serde_json::to_string(&body).map_err(|e| e.to_string())?;
    view.eval(format!(
        "fetch('/api/account/library/bulk',{{method:'POST',credentials:'include',headers:{{'content-type':'application/json'}},body:{body}}}).finally(()=>window.__kryoDesktopRefresh&&window.__kryoDesktopRefresh())"
    ))
    .map_err(|e| e.to_string())
}

/// Hide games on the account, or show them again, through the Store's page.
/// `refresh` reads the account back at once; never from an answer to reading it.
pub(crate) fn store_send_hidden<R: Runtime>(app: &tauri::AppHandle<R>, slugs: &[String], hidden: bool, adult: bool, refresh: bool) -> Result<(), String> {
    let view = store(app)?;
    if !view.url().map(|u| is_kryoto(&u, app)).unwrap_or(false) {
        return Err("Open kryo.to first.".into());
    }
    let body = serde_json::json!({ "slugs": slugs, "hidden": hidden, "adult": adult }).to_string();
    let body = serde_json::to_string(&body).map_err(|e| e.to_string())?;
    let then = if refresh { ".finally(()=>window.__kryoDesktopRefresh&&window.__kryoDesktopRefresh())" } else { ".catch(()=>{})" };
    view.eval(format!(
        "fetch('/api/account/hidden-games',{{method:'POST',credentials:'include',headers:{{'content-type':'application/json'}},body:{body}}}){then}"
    ))
    .map_err(|e| e.to_string())
}

/// A game closed: add the session to the account's play time on kryo.to
/// (community statistics, the play-time board). Sent from the Store's page
/// with the player's own session. `key` makes a retried report count once.
/// A game started (`playing`), is still running, or closed: kryo.to shows how
/// many people are playing what right now (never who). Sent on start, every
/// few minutes while it runs, and on close, from the Store's page with the
/// player's own session; a beat that stops arriving ages out on the site.
#[tauri::command]
fn store_report_playing(app: tauri::AppHandle, slug: String, playing: bool) -> Result<(), String> {
    let slug = slug.trim().to_ascii_lowercase();
    if !collections::plain_slug(&slug) {
        return Err("Not a kryo.to game.".into());
    }
    let view = store(&app)?;
    if !view.url().map(|u| is_kryoto(&u, &app)).unwrap_or(false) {
        return Err("Open kryo.to first.".into());
    }
    view.eval(format!(
        "fetch('/api/desktop/playing',{{method:'POST',credentials:'include',headers:{{'content-type':'application/json'}},body:JSON.stringify({{slug:'{slug}',playing:{playing}}})}}).catch(()=>{{}})"
    ))
    .map_err(|e| e.to_string())
}

/// One play session on its way. It is only done with once kryo.to has answered
/// (`store_play_done`): a site that is down takes the request and says nothing,
/// and the session stays with the shell for the next try.
#[tauri::command]
fn store_report_play(app: tauri::AppHandle, slug: String, started_at: u64, seconds: u64, key: String) -> Result<(), String> {
    if slug.is_empty() || !slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Not a kryo.to game.".into());
    }
    if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || seconds == 0 {
        return Err("Not a play session.".into());
    }
    let view = store(&app)?;
    if !view.url().map(|u| is_kryoto(&u, &app)).unwrap_or(false) {
        return Err("Open kryo.to first.".into());
    }
    view.eval(format!(
        "fetch('/api/desktop/playtime',{{method:'POST',credentials:'include',headers:{{'content-type':'application/json'}},body:JSON.stringify({{slug:'{slug}',startedAt:{started_at},seconds:{seconds},sessionKey:'{key}'}})}}).then(r=>{{if(r.ok||(r.status>=400&&r.status<500&&r.status!==401&&r.status!==429))window.__TAURI_INTERNALS__.invoke('store_play_done',{{key:'{key}'}})}}).catch(()=>{{}})"
    ))
    .map_err(|e| e.to_string())
}

/// kryo.to's answer to `store_report_play`: taken, or refused for good. Signed
/// out on the page (401: an expired session), too many (429) or a server error
/// is tried again, for up to 14 days (lib/play-reports.ts); until 0.3.1 a 401
/// dropped the session. Guests' sessions are never queued (Shell).
#[tauri::command]
fn store_play_done(app: tauri::AppHandle, webview: tauri::Webview, key: String) -> Result<(), String> {
    from_kryoto_store(&app, &webview)?;
    app.emit_to("main", "play-reported", key).map_err(|e| e.to_string())
}

/// A game just linked to its kryo.to page: the play time it had before
/// (Hydra's hours, sessions while it was the player's own), once, under `key`
/// so a repeated send counts once (library.rs `carry_sends`). It stays queued
/// until kryo.to answers (`store_carry_done`): a signed-out page or a busy
/// server leaves it for the next try instead of losing it.
#[tauri::command]
fn store_report_carry(app: tauri::AppHandle, id: String, slug: String, seconds: u64, key: String) -> Result<(), String> {
    let safe = |s: &str| !s.is_empty() && s.len() <= 120 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !safe(&slug) || !safe(&id) {
        return Err("Not a kryo.to game.".into());
    }
    if !key.starts_with("carry-") || key.len() > 80 || !safe(&key) || seconds == 0 {
        return Err("Not a play time.".into());
    }
    let view = store(&app)?;
    if !view.url().map(|u| is_kryoto(&u, &app)).unwrap_or(false) {
        return Err("Open kryo.to first.".into());
    }
    // Stored, or refused for good (not a kryo.to game, not valid): done.
    // Signed out (401), too many (429) or a server error: tried again later.
    view.eval(format!(
        "fetch('/api/desktop/playtime',{{method:'POST',credentials:'include',headers:{{'content-type':'application/json'}},body:JSON.stringify({{slug:'{slug}',seconds:{seconds},sessionKey:'{key}',carried:true}})}}).then(r=>{{if(r.ok||(r.status>=400&&r.status<500&&r.status!==401&&r.status!==429))window.__TAURI_INTERNALS__.invoke('store_carry_done',{{id:'{id}',key:'{key}'}})}}).catch(()=>{{}})"
    ))
    .map_err(|e| e.to_string())
}

/// kryo.to's answer to `store_report_carry`: those hours are not sent again.
#[tauri::command]
fn store_carry_done(app: tauri::AppHandle, webview: tauri::Webview, id: String, key: String) -> Result<(), String> {
    from_kryoto_store(&app, &webview)?;
    if !key.starts_with("carry-") || key.len() > 80 {
        return Err("Not a play time.".into());
    }
    library::carry_sent(&app, &id, &key)
}

/// `notes?as=<account id>`, with `&since=<cursor>` once kryo.to gave one: digits both.
fn notes_query_allowed(rest: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
    let Some(q) = rest.strip_prefix("notes?as=") else { return false };
    match q.split_once("&since=") {
        None => digits(q),
        Some((who, since)) => digits(who) && digits(since),
    }
}

/// The most a request's body may be: notes go up several at a time
/// (src/lib/notes-sync.ts `portions`), everything else here is a few words.
fn friend_body_max(path: &str) -> usize {
    if path == "/api/account/notes" { 512 * 1024 } else { 4096 }
}

/// Whether the friends list may send this request: only the routes behind its
/// own actions (`src/lib/friends.ts`) and the few reads and writes the shell
/// makes the same way, never an arbitrary path on the account.
fn friend_route_allowed(method: &str, path: &str) -> bool {
    let id = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = path.split('/').collect();
    match (method, parts.as_slice()) {
        ("POST", ["", "api", "friends", "requests"]) | ("POST", ["", "api", "friends", "invites"]) => true,
        ("POST", ["", "api", "friends", "requests", n]) => id(n),
        ("DELETE" | "PATCH", ["", "api", "friends", n]) => id(n),
        ("POST" | "DELETE", ["", "api", "blocks", n]) | ("POST" | "DELETE", ["", "api", "mutes", n]) => id(n),
        // The emoji you pick most, so the picker's "Frequently used" row follows the account.
        ("GET" | "PUT", ["", "api", "account", "emoji-usage"]) => true,
        // Pinned sites and the chat provider follow the account (sites.rs,
        // src/lib/sites.ts); which Fluxer account is linked, read only, so the
        // Fluxer chat can say who to sign in as.
        ("GET" | "PATCH", ["", "api", "account", "ui-preferences"]) => true,
        ("GET", ["", "api", "account", "connections"]) => true,
        // The account's own profile pet, read only: the desktop pet wears the
        // sponsor's gold when that one does (App.tsx, KB-0437).
        ("GET", ["", "api", "account", "profile-layout"]) => true,
        // Reacting to a game's write-ups from its Library page (library/Writeups.tsx): only comments.
        ("POST", ["", "api", "reactions"]) => true,
        ("GET", ["", "api", rest]) if rest.starts_with("reactions?t=") => reaction_targets_allowed(&rest["reactions?t=".len()..]),
        // The account's copy of the player's notes (notes.rs, src/lib/notes-sync.ts).
        ("POST", ["", "api", "account", "notes"]) => true,
        ("GET", ["", "api", "account", rest]) if rest.starts_with("notes") => notes_query_allowed(rest),
        ("GET", ["", "api", "account", rest]) => playtime_query_allowed(rest),
        // Whether the account wrote a game up yet, for the "write one?" card.
        ("GET", ["", "api", "games", slug, "writeups?mine=1"]) => collections::plain_slug(slug),
        // A game put in one of the account's collections from the Library, or
        // taken out (src/lib/collections.ts): kryo.to's answer comes back, so a
        // refusal is shown in its words instead of nothing happening.
        ("POST", ["", "api", "account", "collections", n, "items"]) => id(n),
        ("DELETE", ["", "api", "account", "collections", n, rest]) => {
            id(n) && rest.strip_prefix("items?slug=").is_some_and(collections::plain_slug)
        }
        // Playing now, Played and Find players on a game's Library page
        // (library/PlayersHere.tsx): one game's lists, Played a page at a
        // time, the account's own post, reporting someone else's, and the
        // "Show me to others playing the same game" setting.
        ("GET", ["", "api", "games", slug, rest]) => {
            collections::plain_slug(slug)
                && (*rest == "players"
                    || rest
                        .strip_prefix("players?list=played&cursor=")
                        .is_some_and(|c| !c.is_empty() && c.len() <= 4 && c.bytes().all(|b| b.is_ascii_digit())))
        }
        ("POST" | "DELETE", ["", "api", "games", slug, "looking"]) => collections::plain_slug(slug),
        ("POST", ["", "api", "looking", n, "report"]) => id(n),
        ("GET" | "PUT", ["", "api", "privacy", "social"]) => true,
        _ => false,
    }
}

/// `comment:1,comment:2`: a few comments' reactions, nothing else.
fn reaction_targets_allowed(list: &str) -> bool {
    let ids: Vec<&str> = list.split(',').collect();
    !ids.is_empty()
        && ids.len() <= 10
        && ids.iter().all(|t| {
            t.strip_prefix("comment:")
                .is_some_and(|n| !n.is_empty() && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// The one read the shell makes through the same door: the account's play
/// time for a few games (`playtime?slugs=a,b`), for "restore your playtime?".
fn playtime_query_allowed(rest: &str) -> bool {
    let Some(slugs) = rest.strip_prefix("playtime?slugs=") else { return false };
    !slugs.is_empty() && slugs.len() <= 2000 && slugs.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b',')
}

/// A friends-list action (add, answer, remove, block, pin, mute, invite link),
/// sent from the Store's kryo.to page with the player's own session. The page
/// hands kryo.to's answer back through `store_friend_done`, tagged with `id`.
#[tauri::command]
fn store_friend_fetch(
    app: tauri::AppHandle,
    id: String,
    method: String,
    path: String,
    body: Option<serde_json::Value>,
) -> Result<(), String> {
    if id.is_empty() || id.len() > 40 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Not a request id.".into());
    }
    if !friend_route_allowed(&method, &path) {
        return Err("That is not something the friends list does.".into());
    }
    let body = match body {
        None | Some(serde_json::Value::Null) => "undefined".to_string(),
        Some(v @ serde_json::Value::Object(_)) => {
            let text = v.to_string();
            if text.len() > friend_body_max(&path) {
                return Err("That is too long.".into());
            }
            serde_json::to_string(&text).map_err(|e| e.to_string())?
        }
        Some(_) => return Err("Not a request body.".into()),
    };
    let view = store(&app)?;
    if !view.url().map(|u| is_kryoto(&u, &app)).unwrap_or(false) {
        return Err("Open kryo.to in the Store first.".into());
    }
    let js = |s: &str| serde_json::to_string(s).map_err(|e| e.to_string());
    let (id, method, path) = (js(&id)?, js(&method)?, js(&path)?);
    view.eval(format!(
        "(() => {{ const done = (r) => {{ try {{ window.__TAURI_INTERNALS__.invoke('store_friend_done', {{ result: Object.assign({{ id: {id} }}, r) }}); }} catch (_) {{}} }}; \
         fetch({path}, {{ method: {method}, credentials: 'include', headers: {{ 'content-type': 'application/json' }}, body: {body} }}) \
           .then((res) => res.json().catch(() => ({{}})).then((data) => done({{ ok: res.ok, status: res.status, data }}))) \
           .catch(() => done({{ ok: false, status: 0, data: null }})) \
           .finally(() => window.__kryoDesktopRefresh && window.__kryoDesktopRefresh()); }})()"
    ))
    .map_err(|e| e.to_string())
}

/// kryo.to's answer to a `store_friend_fetch`, passed on to the shell.
#[tauri::command]
fn store_friend_done(app: tauri::AppHandle, webview: tauri::Webview, result: serde_json::Value) -> Result<(), String> {
    from_kryoto_store(&app, &webview)?;
    // A game's Players answer (12 playing, 10 played, its Find players posts)
    // passes 16 KB on a busy game, and a page of notes is up to about 120,000
    // characters (kryo.to lib/desktop-notes.ts CHARS_PER_READ, up to 4 bytes
    // each); past the cap the shell would only time out.
    if result.to_string().len() > 1024 * 1024 || !result.get("id").is_some_and(|v| v.is_string()) {
        return Err("Not an answer.".into());
    }
    app.emit_to("main", "store-friend-done", result).map_err(|e| e.to_string())
}

/// Ask the page to say again who is signed in and what is new.
#[tauri::command]
fn store_refresh_account(app: tauri::AppHandle) -> Result<(), String> {
    store(&app)?
        .eval("window.__kryoDesktopRefresh&&window.__kryoDesktopRefresh()")
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn catalog_url(app: tauri::AppHandle) -> Result<String, String> {
    Ok(store(&app)?.url().map_err(|e| e.to_string())?.to_string())
}

#[tauri::command]
fn control_catalog(app: tauri::AppHandle, action: String) -> Result<(), String> {
    let script = match action.as_str() {
        "back" => "history.back()",
        "forward" => "history.forward()",
        "reload" => "location.reload()",
        "stop" => "window.stop()",
        _ => return Err("Invalid catalog action".to_string()),
    };
    store(&app)?.eval(script).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Started as administrator to trace a game's file writes (saves/precise.rs):
    // that, and nothing of the app.
    if let Some(code) = saves::precise::helper_from_args() {
        std::process::exit(code);
    }
    let instance = system::claim_instance();
    if matches!(instance, system::Instance::AlreadyRunning) {
        // The copy already running has been asked to come to the front. Before
        // the display setup on purpose: a copy that never shows a window must
        // not leave the "did it draw?" marker behind (KB-0311).
        return;
    }
    let context = tauri::generate_context!();
    channel::set_identifier(&context.config().identifier);
    let args: Vec<String> = std::env::args().collect();
    // `--tray` (a start at sign-in) keeps the window hidden, except for the
    // start an update makes from the open window (window_place.rs).
    let relaunch = channel::data_dir().and_then(|d| window_place::take_relaunch(&d));
    let version = context.package_info().version.to_string();
    channel::set_version(&version);
    let version_changed = channel::data_dir()
        .and_then(|d| window_place::swap_version(&d, &version))
        .is_some_and(|before| before != version);
    // Debug builds only: start in the tray, for a test the owner never sees
    // (2026-12-04: no window may appear on the visible desktop during tests).
    let dev_hidden = cfg!(debug_assertions) && std::env::var_os("KRYOTO_DEV_START_HIDDEN").is_some();
    let to_tray = dev_hidden || window_place::stays_in_tray(display_env::to_tray(&args, display_env::relaunched()), relaunch.as_ref(), version_changed);
    if let Some(note) = &relaunch {
        window_place::remember_view(note.view.clone());
    }
    // Still before GTK starts (the Builder below), which reads these variables.
    display_env::apply(display_env::arms_probe(true, to_tray));
    appimage_tls::apply();
    // Started by a `kryoto://` link: the shell takes it once it is ready.
    if let Some(link) = links::from_args() {
        links::set_pending(&link);
    }
    let mut listener = match instance {
        system::Instance::First(l) => Some(l),
        _ => None,
    };
    tauri::Builder::default()
        // tao listens to raw keyboard input by default, which nothing here uses. While a program does,
        // Windows does not call its own key listener (screenshots/windows.rs) when its window is in
        // front: the overlay's key opened the panel and could never close it.
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .manage(library::Running::default())
        .manage(downloads::Downloads::new())
        .manage(storage::Moving::default())
        .manage(menus::Menus::default())
        .manage(PendingDownload::default())
        .manage(chat::ChatState::default())
        .manage(phone::PhoneState::default())
        .manage(pad::Pads::default())
        .setup(move |app| {
            logging::init(app.handle());
            // Before anything reads a secret (keyring_memory.rs).
            if let Ok(dir) = app.path().app_data_dir() {
                keyring_memory::set_dir(dir);
            }
            // Before the phone, Remote, a second copy or the window can ask
            // for anything: a version kryo.to blocked last time stays blocked.
            required::init(app.handle());
            // `--tray` only ever comes from the start-with-Windows entry. With
            // the switch off, that entry is left over (settings reset or
            // restored, an old install): take it away and don't start.
            let start_with_system = settings::load(app.handle()).start_with_system;
            if to_tray && !start_with_system && !dev_hidden {
                logging::info("system", "started at sign-in with Start with Windows off; removing the entry and quitting");
                if let Err(e) = system::set_autostart(false) {
                    logging::error("system", &format!("start with Windows: {e}"));
                }
                std::process::exit(0);
            }
            // The entry follows the switch, whatever happened to either since
            // (and points at where this copy is installed now).
            std::thread::spawn(move || {
                if let Err(e) = system::set_autostart(start_with_system) {
                    crate::logging::error("system", &format!("start with Windows: {e}"));
                }
            });
            if let Err(e) = storage::recover_move(app.handle()) {
                logging::error("storage-recovery", &e);
            }
            if let Some(how) = display_env::describe() {
                logging::info("display", &how);
            }
            if let Some(how) = appimage_tls::describe() {
                logging::info("display", &how);
            }
            logging::start_reporter(app.handle().clone());
            presence::start(app.handle().clone());
            discord_rpc::start(app.handle().clone());
            remote::start(app.handle().clone());
            health::start(app.handle().clone());
            preload::start(app.handle().clone());
            patchbay::achievements::start(app.handle().clone());
            // Off the main thread: registry and xdg-mime are not worth a frame.
            std::thread::spawn(links::register);
            downloads::init(app.handle());
            game_update::recover_on_start(app.handle());
            library::recover_sessions(app.handle());
            library::fill_branches(app.handle());
            library::fill_icons(app.handle());
            // Shortcuts made by earlier versions show the game's icon, not the app's.
            shortcuts::refresh_all(app.handle());
            // Off the synchronous setup path: walking hundreds of cached art
            // files on disk before `main.show()` delays first paint.
            let prune_app = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(2));
                if !system::EXITING.load(std::sync::atomic::Ordering::SeqCst) {
                    art::prune(&prune_app, 512 * 1024 * 1024);
                }
            });
            if let Some(l) = listener.take() {
                system::serve_instance(app.handle().clone(), l);
            }
            // Chat reconnects on its own if it was turned on here before.
            chat::autostart(app.handle());
            phone::start_if_enabled(app.handle());
            if let Err(e) = system::build_tray(app.handle()) {
                logging::error("tray", &e.to_string());
            }
            if let Some(main) = app.get_window("main") {
                // A renderer crash on Linux reloads the view and is noted for
                // the next start (display_env.rs), instead of a blank window.
                for view in main.webviews() {
                    display_env::watch_crashes(&view);
                }
                system::round_corners(&main, false);
                // Behind other windows, all of it, the views rest (KB-0469).
                #[cfg(windows)]
                system::watch_cover(&main);
                system::no_alt_menu(&main);
                // The overlay's key, when it is on: it opens over Kryoto itself too, before any game runs.
                screenshots::sync(app.handle());
                // The window's name is in tauri.conf.json per platform; the preview
                // app says it is the preview in the taskbar too (src/channel.rs).
                if channel::PREVIEW {
                    let _ = main.set_title(channel::APP_NAME);
                }
                if !to_tray {
                    let _ = main.show();
                    system::mark_main_up(true);
                }
                // After show: before it, Windows still counts a caption in a frameless
                // window's size. The page has not loaded yet, so nothing is drawn first.
                text_size::size_start_window(&main);
            }
            // The desktop pet, when it is on: it comes out even when Kryoto
            // starts in the tray.
            pet::sync(app.handle());
            Ok(())
        })
        // Game art, cached on this PC (art.rs). Only the shell's own views may
        // ask: a Store page has no business reaching through it.
        .register_asynchronous_uri_scheme_protocol(art::SCHEME, |ctx, request, responder| {
            if !matches!(ctx.webview_label(), "main" | menus::LABEL) {
                responder.respond(tauri::http::Response::builder().status(403).body(Vec::new()).unwrap_or_default());
                return;
            }
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn(async move { responder.respond(art::serve(app, request).await) });
        })
        .on_window_event(|window, event| {
            logging::step(match event {
                WindowEvent::Focused(_) => "window focus",
                WindowEvent::Moved(_) => "window moved",
                WindowEvent::Resized(_) => "window resized",
                WindowEvent::CloseRequested { .. } => "window close",
                WindowEvent::ScaleFactorChanged { .. } => "window scale",
                WindowEvent::ThemeChanged(_) => "window theme",
                _ => "window event",
            });
            if window.label() == "main" {
                system::on_main_window_event(window, event);
                window_place::on_main_window_event(window, event);
            } else if window.label() == pet::LABEL {
                pet::on_window_event(window, event);
            } else if window.label() == system::TRAY_PANEL_LABEL && matches!(event, WindowEvent::Focused(false)) {
                // After the focus event, not inside it (system.rs `later`, KB-0370).
                let w = window.clone();
                system::later(window.app_handle(), move || {
                    let _ = w.hide();
                });
            }
        })
        // Updates: checked against latest.json on the newest GitHub release,
        // signed with the key in tauri.conf.json. Only the shell's own view may
        // call them (capabilities/updater.json), never a Store page. An AppImage asks
        // for the one of the two AppImages its system starts (update_target.rs).
        .plugin(update_target::updater_plugin())
        .plugin(tauri_plugin_process::init())
        .plugin(
            PluginBuilder::<tauri::Wry, ()>::new("app-context-menu")
                .on_webview_ready(|view| {
                    // Drawn at the player's text size from its first frame.
                    text_size::apply(&view);
                    // No script: one would run in other sites' pages too. A
                    // pinned site keeps its browser menu (copy, paste).
                    if !sites::is_site_view(view.label()) {
                        disable_browser_menu(&view);
                    }
                })
                .build(),
        )
        .plugin(
            PluginBuilder::<tauri::Wry, ()>::new("catalog-policy")
                .on_navigation(|webview, url| {
                    if webview.label() != STORE {
                        return true;
                    }
                    if is_internal_frame_document(url) {
                        return true;
                    }
                    // Fluxer's and Discord's sign-in, and any of their pages,
                    // open in the browser: never a password box inside Kryoto
                    // (KB-0312).
                    let from = webview.url().ok();
                    if let discord_web::Outside::Browser(target) = discord_web::route(url, is_kryoto(url, webview.app_handle()), from.as_ref()) {
                        let provider = discord_web::kryoto_sign_in_start(&target);
                        let signing_in = provider.is_some();
                        let name = provider.unwrap_or(if discord_web::is_fluxer_page(&target) { "Fluxer" } else { "Discord" });
                        // kryo.to's sign-in box waits for this sign-in itself
                        // (0.17.23 and later): the browser comes back to this PC
                        // with it (signin_handoff.rs).
                        let handed = signing_in && signin_handoff::code_in(&target).is_some();
                        let target = if handed { signin_handoff::start(webview.app_handle(), &target) } else { target };
                        let body = if handed {
                            format!("Sign in with {name} in your browser. Kryoto Desktop signs in by itself when you are done.")
                        } else if signing_in {
                            format!("Kryoto never shows {name}'s sign-in itself. Signed in there? Choose Sign in with your phone here, and approve it in the browser.")
                        } else {
                            format!("Kryoto never shows {name}'s sign-in itself, so {name}'s pages open in your browser.")
                        };
                        let _ = webview.app_handle().emit("notify", downloads::Notice::new("Opened in your browser", &body, None));
                        let target = target.to_string();
                        // Off the UI thread: on Linux the opener waits to see it work.
                        std::thread::spawn(move || {
                            let _ = open_external_url(&target);
                        });
                        return false;
                    }
                    // One of our own files (the page's Download, a signed
                    // dl.kryo.to link): the app fetches it, before the web view
                    // does. Left to the web view, a link refused on its first
                    // fetch (made for another network, run out, a block page)
                    // was not a download, so its raw answer replaced the Store's
                    // page. Fetched here, any refusal is the download row's to
                    // say, in words, and the Store stays on the game's page.
                    let settings = settings::load(webview.app_handle());
                    // A release on KDN has no file for the page to hand over: its
                    // Install goes to this address, which only the app reads.
                    if let Some((slug, release)) = kdn_page_link(url, webview.app_handle()).filter(|_| from.as_ref().is_some_and(|f| is_kryoto(f, webview.app_handle()))) {
                        let app = webview.app_handle().clone();
                        tauri::async_runtime::spawn(async move {
                            let said = match kdn::start(&app, &slug, release.as_deref()).await {
                                Ok(Some(_)) => return,
                                Ok(None) => "kryo.to does not hand out this game's files right now, so nothing was changed. Try again later.".to_string(),
                                Err(e) => e,
                            };
                            let _ = app.emit("notify", downloads::Notice::new("Download not started", &said, None));
                        });
                        return false;
                    }
                    if is_our_file_link(url, &settings) {
                        let (slug, title) = download_game(webview.app_handle(), url, webview.url().ok(), &settings);
                        let mut clean_url = url.clone();
                        clean_url.set_fragment(None);
                        logging::info("download", "Store download handed to the installer before the web view fetched it");
                        let app = webview.app_handle().clone();
                        std::thread::spawn(move || downloads::enqueue(&app, clean_url.to_string(), slug, title));
                        return false;
                    }
                    if allowed_browser_url(url) {
                        let endpoint = settings::catalog_endpoint(&settings);
                        match map_catalog_url(url.clone(), &endpoint) {
                            Ok(mapped) if mapped != *url => {
                                if let Err(error) = webview.navigate(mapped) {
                                    let _ = webview.app_handle().emit(
                                        "browser-error",
                                        BrowserErrorEvent {
                                            url: url.to_string(),
                                            reason: error.to_string(),
                                        },
                                    );
                                }
                                return false;
                            }
                            Ok(_) => return true,
                            Err(error) => {
                                let _ = webview.app_handle().emit(
                                    "browser-error",
                                    BrowserErrorEvent {
                                        url: url.to_string(),
                                        reason: error,
                                    },
                                );
                                return false;
                            }
                        }
                    }
                    // kryo.to's "Open in Kryoto Desktop", pressed inside the app.
                    // Deferred out of on_navigation (KB-0370): deliver calls show_main.
                    if url.scheme() == links::SCHEME || url.scheme() == links::SITE_SCHEME {
                        let app = webview.app_handle().clone();
                        let raw = url.to_string();
                        system::later(&app.clone(), move || links::deliver(&app, &raw));
                        return false;
                    }
                    let _ = webview.app_handle().emit(
                        "browser-error",
                        BrowserErrorEvent { url: url.to_string(), reason: block_reason(url) },
                    );
                    false
                })
                .build(),
        )
        .on_page_load(|webview, payload| {
            if webview.label() != STORE {
                return;
            }
            let loading = payload.event() == PageLoadEvent::Started;
            emit_state(
                webview.app_handle(),
                BrowserState {
                    url: payload.url().to_string(),
                    title: String::new(),
                    loading,
                    nav: None,
                    back: None,
                    forward: None,
                    error: None,
                },
            );
            let load = STORE_LOAD.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            // See-through only for kryo.to's own pages: another site (a sign-in
            // provider) may leave its background to the view, and its words
            // would sit straight on the covers.
            if loading && STORE_BEHIND.load(std::sync::atomic::Ordering::SeqCst) {
                let kryo = is_kryoto(payload.url(), webview.app_handle());
                let _ = webview.set_background_color(if kryo { Some(tauri::window::Color(0, 0, 0, 0)) } else { None });
            }
            if loading {
                KRYOTO_ANSWERED.store(false, std::sync::atomic::Ordering::SeqCst);
                // The page's `load` waits for every image, ad and frame on it;
                // one that stalls kept "Checking your account" up for minutes.
                // The script (and the account check in it) goes in as soon as
                // the document can be read instead. It runs once per page
                // (`__kryoDesktop`), so the copy at `load` does nothing then.
                let view = webview.clone();
                tauri::async_runtime::spawn(async move {
                    // Exponential backoff (200 -> 500 -> 1000 ms), stopping as
                    // soon as the page answers or a new load begins.
                    let mut delay_ms = 200u64;
                    let mut elapsed_ms = 0u64;
                    while elapsed_ms < 30_000 {
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                        elapsed_ms += delay_ms;
                        delay_ms = match delay_ms {
                            200 => 500,
                            _ => 1000,
                        };
                        if STORE_LOAD.load(std::sync::atomic::Ordering::SeqCst) != load
                            || KRYOTO_ANSWERED.load(std::sync::atomic::Ordering::SeqCst)
                        {
                            return;
                        }
                        let Some(url) = system::view_url(&view) else { return };
                        let kryo = is_kryoto(&url, view.app_handle());
                        let script = store_script(kryo, store_still_now(view.app_handle()));
                        let _ = view.eval(format!("if (document.readyState !== 'loading' && !window.__kryoDesktop && location.href !== 'about:blank') {{ {script} }}"));
                    }
                });
            } else {
                let kryo = is_kryoto(payload.url(), webview.app_handle());
                let _ = webview.eval(store_script(kryo, store_still_now(webview.app_handle())));
                if kryo && !KRYOTO_ANSWERED.load(std::sync::atomic::Ordering::SeqCst) {
                    watch_store_is_kryoto(webview.clone(), load, payload.url().to_string());
                }
                if kryo {
                    presence::beat(webview.app_handle());
                    if sign_out_is_due() {
                        let _ = webview.eval(SIGN_OUT);
                    }
                }
            }
        })
        .manage(repair::Sessions::default())
        .invoke_handler(tauri::generate_handler![
            community_offer::community_offer_state,
            preview_report::preview_report_screenshot,
            screenshots::screenshots_list,
            screenshots::screenshots_all,
            screenshots::screenshot_delete,
            screenshots::screenshot_open,
            screenshots::screenshot_reveal,
            screenshots::screenshots_forget_game,
            screenshots::screenshots_set_dir,
            screenshots::cloud::cloud_shots,
            screenshots::cloud::cloud_shot_delete,
            screenshots::cloud::cloud_shot_open,
            preview_report::preview_report_send,
            preview_report::preview_report_signed_out,
            preview_report::preview_report_flush,
            phone::catalog_downloads,
            preview_report::preview_round,
            art::game_images_folder,
            preview_report::preview_reports_mine,
            community_offer::community_offer_add_shot,
            community_offer::community_offer_send,
            community_offer::community_offer_cancel,
            community_update::community_update_check,
            community_update::community_update_try,
            preload::preload_list,
            preload::preload_start,
            preload::preload_pause,
            preload::preload_cancel,
            repair::repair_sources,
            repair::repair_state,
            repair::repair_apply,
            repair::repair_undo,
            repair::repair_switch,
            repair::game_emulators,
            online_fix::online_fix_state,
            online_fix::online_fix_lookup,
            online_fix::online_fix_get,
            online_fix::online_fix_from_file,
            online_fix::online_fix_open_page,
            repair::repair_support,
            repair::repair_support_url,
            links::take_pending_link,
            update_mirror::update_check_mirror,
            required::required_check,
            required::required_held,
            required::store_required_check,
            store_mint_release,
            display_env::display_rendered,
            display_env::display_webgl_ask,
            game_logs::game_logs,
            remote::remote_snapshot,
            remote::remote_phone_seen,
            remote::remote_apply,
            remote::remote_status,
            remote::remote_set_consent,
            remote::remote_consent_off,
            remote::remote_consent_done,
            phone::phone_status,
            phone::phone_set_lan,
            phone::phone_new_code,
            phone::phone_revoke,
            phone::phone_report_look,
            achievements_cloud::cloud_achievements_pending,
            achievements_cloud::cloud_achievements_report,
            achievements_cloud::cloud_achievements_status,
            patchbay::patchbay_status,
            patchbay::patchbay_set_token,
            patchbay::patchbay_test,
            saves::cloud_saves_status,
            saves::cloud_saves_refresh,
            saves::cloud_saves_game,
            saves::cloud_saves_location,
            saves::cloud_saves_leave_out,
            saves::cloud_saves_add_folder,
            saves::cloud_saves_backup,
            saves::cloud_saves_versions,
            saves::cloud_saves_restore,
            saves::cloud_saves_restore_local,
            saves::cloud_saves_answer,
            saves::cloud_saves_library,
            saves::cloud_saves_find_precisely,
            runtimes::runtimes_list,
            runtimes::runtimes_install,
            runtimes::runtimes_progress,
            runtimes::runtimes_cancel,
            runtimes::runtimes_clear_cache,
            game_logs::game_log_read,
            game_logs::game_logs_folder,
            library::library_prefix_folder,
            library::library_relocate,
            library::library_plain_folder,
            library::folder_exists,
            catalog_gone::catalog_gone,
            library::storage_leftover_prefixes,
            library::storage_delete_prefix,
            pad::pad_start,
            shell_theme,
            system_dark,
            pad::pad_stop,
            pad::pad_list,
            pad::pad_config_get,
            pad::pad_config_set,
            pad::pad_rumble,
            pad::pad_haptic,
            pad::pad_capture,
            pad::pad_forward,
            pad::pad_mapping_set,
            pad::pad_joycons_set,
            pad::pad_virtual_driver,
            pad_games::pad_game_get,
            pad_games::pad_game_set,
            pad_games::pad_game_default_set,
            pad_games::pad_game_seen,
            pad_games::pad_game_configured,
            display_env::display_state,
            display_env::display_set_mode,
            chat::chat_status,
            chat::chat_enable,
            chat::chat_remove_device,
            chat::chat_set_context,
            chat::chat_conversations,
            chat::chat_messages,
            chat::chat_send,
            chat::chat_send_gif,
            chat::chat_edit,
            chat::chat_delete,
            chat::chat_react,
            chat::chat_typing,
            chat::chat_mark_read,
            chat::chat_settings_get,
            chat::chat_settings_set,
            chat::chat_gif_search,
            chat::chat_message_request,
            chat::chat_message_request_respond,
            chat::chat_verify_info,
            chat::chat_verify_mark,
            chat::chat_identity_ack,
            chat::chat_backup_status,
            chat::chat_backup_create,
            chat::chat_backup_delete,
            chat::chat_devices,
            chat::chat_device_revoke,
            chat::chat_account_devices,
            chat::chat_account_device_remove,
            chat::chat_restore,
            chat::chat_history,
            chat::chat_history_answer,
            chat::chat_history_dismiss,
            chat::chat_history_ask_again,
            chat::chat_reset_identity,
            chat::chat_unlock,
            chat::chat_send_invite,
            chat::chat_report,
            chat::chat_export_history,
            chat::chat_send_file,
            chat::room_list,
            chat::chat_call_signal,
            chat::chat_call_log,
            chat::chat_active,
            chat::chat_ice_servers,
            chat::room_post,
            chat::room_delete,
            chat::room_edit,
            chat::room_react,
            chat::chat_file_save,
            chat::chat_file_preview,
            chat::chat_groups,
            chat::chat_people,
            chat::chat_mention_search,
            chat::chat_mention_lookup,
            chat::chat_mention_notify,
            chat::chat_group_create,
            chat::chat_group_rename,
            chat::chat_group_add,
            chat::chat_group_remove,
            lobbies::online_lobby,
            lobbies::steam_join_lobby,
            store_mount,
            signin_handoff::sign_in_in_browser,
            store_visible,
            store_behind,
            store_wall,
            store_sign_out,
            store_mark_read,
            store_notifications_shown,
            store_refresh_account,
            store_play_done,
            health::health_get,
            health::health_poke,
            store_friend_fetch,
            store_friend_done,
            store_set_status,
            store_set_status_many,
            store_report_play,
            store_report_carry,
            store_report_playing,
            navigate_catalog,
            browser_navigate,
            report_catalog_state,
            store_nav_button,
            store_expect_download,
            catalog_url,
            control_catalog,
            open_external,
            settings::settings_get,
            settings::settings_recover,
            settings::settings_save,
            text_size::text_size_get,
            text_size::text_size_set,
            text_size::text_size_step,
            art::art_import,
            custom_sounds::sound_custom_list,
            custom_sounds::sound_custom_set,
            custom_sounds::sound_custom_clear,
            custom_sounds::sound_custom_read,
            custom_sounds::sound_custom_folder,
            library::library_list,
            library::library_find_kryoto_games,
            library::library_restore_found,
            library::library_add,
            library::library_artwork,
            library::library_save,
            library::library_set_hidden,
            library::library_remove,
            library::library_uninstall_plan,
            library::game_launch,
            achievements::game_achievements,
            achievements::achievements_turn_on,
            library::game_launch_preview,
            library::game_running,
            library::game_stop,
            library::playtime_offer,
            library::playtime_answer,
            store_carry_done,
            discord_rpc::discord_presence_status,
            discord_rpc::discord_games_status,
            discord_rpc::discord_game_set,
            bridge::bridge_launchers,
            bridge::bridge_detect,
            bridge::bridge_scan,
            bridge::bridge_import,
            bridge::bridge_export_list,
            bridge::bridge_export,
            bridge::bridge_export_undo,
            bridge::library_merge_offers,
            bridge::library_merge_answer,
            steam_art::steam_art_search,
            steam_art::steam_art,
            library::game_launch_vr,
            vr::vr_status,
            defender::defender_status,
            antivirus::game_antivirus,
            antivirus::game_restore_files,
            release_files::game_files_state,
            release_files::game_files_fetch,
            release_files::game_files_check,
            release_files::game_files_check_cancel,
            release_files::game_files_restore,
            defender::defender_script,
            defender::defender_exclude,
            library::game_disk_size,
            library::game_start_files,
            library::open_folder,
            downloads::downloads_list,
            downloads::download_pause,
            downloads::download_resume,
            downloads::download_install_anyway,
            from_file::archive_look,
            from_file::archive_install,
            downloads::download_move,
            player_name::player_account_name,
            player_name::game_languages,
            shortcuts::game_shortcut,
            downloads::download_cancel,
            downloads::download_pick_folder,
            kdn::kdn_install,
            downloads::download_take_mirror,
            downloads::game_update,
            downloads::download_set_updates,
            kdn::kdn_verify,
            kdn::kdn_verify_cancel,
            kdn::kdn_row_parts,
            kdn::kdn_game_parts,
            kdn::kdn_set_parts,
            downloads::download_pick_parts,
            game_update::game_update_backup,
            game_update::game_update_undo,
            downloads::download_remove,
            downloads::downloads_when_done,
            downloads::downloads_when_done_get,
            download_mirror,
            mirror_hosts,
            download_hosts,
            compat::compat_tools,
            compat::compat_status,
            compat::compat_install,
            compat::compat_remove,
            addons::addon_undo,
            online::online_check,
            online::online_apply,
            online::online_undo,
            storage::storage_overview,
            storage::storage_add_folder,
            storage::storage_remove_folder,
            storage::storage_set_default,
            storage::storage_folders,
            storage::storage_move,
            logging::log_write,
            logging::logs_tail,
            logging::logs_folder,
            logging::logs_send,
            system::shell_ready,
            system::app_exit,
            system::tray_action,
            system::os_notify,
            system::pick_path,
            system::window_corners,
            system::window_became_client,
            system::pet_desktop_note,
            system::window_state_get,
            window_place::window_saved_get,
            window_place::window_saving,
            window_place::window_filling,
            idle_saver::idle_saver_now,
            companion::companion_back,
            companion::companion_expand,
            companion::companion_toggle,
            companion::companion_up,
            companion::companion_state,
            companion::companion_test_press,
            overlay_sys::overlay_system_stats,
            overlay_notices::overlay_notice,
            overlay_notices::overlay_notices_take,
            overlay_notices::overlay_notices_fit,
            overlay_notices::overlay_notice_open,
            overlay_notices::overlay_quiet_set,
            overlay_notices::overlay_quiet_words,
            notes::notes_book,
            notes::notes_shelves,
            notes::notes_add,
            notes::notes_edit,
            notes::notes_remove,
            notes::notes_search,
            notes::notes_import,
            notes::notes_pin,
            notes::notes_pinned,
            notes::notes_account,
            notes::notes_share,
            notes::notes_outbox,
            notes::notes_sent,
            notes::notes_merge,
            overlay_sys::overlay_audio_state,
            overlay_sys::overlay_audio_set_volume,
            overlay_sys::overlay_audio_set_mute,
            overlay_sys::overlay_audio_session_volume,
            overlay_sys::overlay_audio_session_mute,
            sites::sites_get,
            sites::sites_save,
            sites::site_mount,
            sites::site_show,
            sites::site_navigate,
            sites::site_action,
            sites::site_close,
            sites::site_mute,
            sites::site_states,
            sites::site_open_outside,
            sites::player::site_pop_out,
            sites::player::player_state,
            sites::player::player_source,
            sites::player::player_open,
            sites::player::player_close,
            sites::player::player_control,
            sites::player::player_show_page,
            window_place::update_restart_prepare,
            window_place::relaunch_view,
            pet::pet_menu,
            pet::pet_drag,
            pet::pet_hit,
            pet::pet_shape,
            pet::pet_shown,
            addons::addons_list,
            addons::addons_get,
            pet::pet_mascot,
            pet::pet_size,
            menus::menu_open,
            menus::menu_warm,
            menus::menu_payload,
            menus::menu_ready,
            menus::menu_pick,
            menus::menu_close,
            store_menu_pick,
            store_menu_hover,
            store_installed,
            store_play,
            store_download_link,
            collections::store_install_collection,
            collections::collections_state,
            collections::collection_install,
            collections::collection_later,
            collections::collection_forget,
            store_library_changed,
            store_set_look,
            store_set_language,
            menus::menu_hover,
            menus::menu_point
        ])
        .run(context)
        .expect("error while running Kryoto Desktop");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_passed_to_the_store_is_only_kryo_tos_values() {
        let patch = |v: serde_json::Value| look_patch_json(serde_json::from_value(v).unwrap());
        let ok = patch(serde_json::json!({ "design": "classic", "textSize": 112, "density": "compact" })).unwrap();
        assert_eq!(serde_json::Value::Object(ok), serde_json::json!({ "design": "classic", "textSize": 112, "density": "compact" }));
        // Desktop's own 150% is never sent; nor is a made-up design or anything aimed at the page.
        assert!(patch(serde_json::json!({ "textSize": 150 })).is_err());
        assert!(patch(serde_json::json!({ "design": "kit" })).is_err());
        assert!(patch(serde_json::json!({ "contrast": "more'});alert(1);//" })).is_err());
        assert!(patch(serde_json::json!({})).unwrap().is_empty());
    }

    /// Every command the shell can call must be allowed for its window, or
    /// Tauri refuses it at runtime with "Command not found" - which is how
    /// every call in 0.1 and the first 0.2 build failed while every Rust test
    /// passed.
    #[test]
    fn install_on_a_kdn_release_is_read_from_the_page() {
        let of = |u: &str| super::kdn_install_of(&u.parse().unwrap());
        assert_eq!(of("https://kryo.to/api/games/hades/kdn/install?release=8"), Some(("hades".into(), Some("8".into()))));
        assert_eq!(of("https://kryo.to/api/games/hades/kdn/install"), Some(("hades".into(), None)));
        assert!(of("https://kryo.to/api/games/hades/kdn").is_none() && of("https://kryo.to/api/games/a/b/kdn/install").is_none());
    }

    #[test]
    fn every_command_is_allowed_for_the_shell() {
        let src = include_str!("lib.rs");
        let start = src.find("generate_handler![").unwrap() + "generate_handler![".len();
        let end = start + src[start..].find(']').unwrap();
        let allowed = format!(
            "{}{}{}",
            include_str!("../permissions/shell.toml"),
            include_str!("../permissions/catalog.toml"),
            include_str!("../permissions/chat.toml")
        );
        let missing: Vec<&str> = src[start..end]
            .split(',')
            .map(|c| c.trim().rsplit("::").next().unwrap_or("").trim())
            .filter(|c| !c.is_empty())
            .filter(|c| !allowed.contains(&format!("\"{c}\"")))
            .collect();
        assert!(missing.is_empty(), "add to permissions/shell.toml: {missing:?}");
    }

    /// A version kryo.to blocked last time is blocked from its first moment
    /// (required.rs): the kept answer is read before anything that takes
    /// requests or carries work on is started.
    #[test]
    fn the_kept_required_answer_is_read_first() {
        let src = include_str!("lib.rs");
        let seed = src.find("required::init(app.handle())").expect("required::init in setup");
        for later in ["remote::start(app", "downloads::init(app", "system::serve_instance(app", "phone::start_if_enabled(app"] {
            assert!(seed < src.find(later).unwrap(), "{later} runs before required::init");
        }
    }

    /// The friends list reaches only its own routes through the Store's session.
    #[test]
    fn friend_actions_stay_on_their_routes() {
        for (m, p) in [
            ("POST", "/api/friends/requests"),
            ("POST", "/api/friends/requests/123"),
            ("POST", "/api/friends/invites"),
            ("DELETE", "/api/friends/11593063676510772"),
            ("PATCH", "/api/friends/42"),
            ("POST", "/api/blocks/42"),
            ("DELETE", "/api/mutes/42"),
            ("GET", "/api/account/notes?as=42"),
            ("GET", "/api/account/notes?as=42&since=7351234567890123456"),
            ("POST", "/api/account/notes"),
        ] {
            assert!(friend_route_allowed(m, p), "{m} {p}");
        }
        for (m, p) in [("GET", "/api/account/notes"), ("GET", "/api/account/notes?as=42&since=x"), ("GET", "/api/account/notes?as=42&since=1&y=1"), ("DELETE", "/api/account/notes"), ("GET", "/api/account/notesx")] {
            assert!(!friend_route_allowed(m, p), "{m} {p}");
        }
        for (m, p) in [
            ("GET", "/api/friends/42"),
            ("DELETE", "/api/friends/requests"),
            ("DELETE", "/api/friends/export"),
            ("POST", "/api/friends/requests/../../auth/logout"),
            ("POST", "/api/account/library"),
            ("DELETE", "/api/blocks/abc"),
            ("POST", "/api/blocks/42/x"),
            ("POST", "https://evil.example/api/friends/requests"),
            ("POST", "/api/friends/requests?next=1"),
            // Only the play-time read, only by GET, only plain slugs.
            ("POST", "/api/account/playtime?slugs=celeste"),
            ("GET", "/api/account/library"),
            ("GET", "/api/account/playtime"),
            ("GET", "/api/account/playtime?slugs=celeste&x=1"),
            ("GET", "/api/account/playtime?slugs=../auth"),
            // Only "did I write this up", only by GET, only a plain slug.
            ("POST", "/api/games/hades/writeups?mine=1"),
            ("GET", "/api/games/hades/writeups"),
            ("GET", "/api/games/Hades/writeups?mine=1"),
            ("GET", "/api/games/../writeups?mine=1"),
            ("GET", "/api/games/hades/writeups?mine=1&x=1"),
        ] {
            assert!(!friend_route_allowed(m, p), "{m} {p}");
        }
        assert!(friend_route_allowed("GET", "/api/account/playtime?slugs=celeste,hades-ii"));
        assert!(friend_route_allowed("GET", "/api/games/hades-ii/writeups?mine=1"));
        assert!(friend_route_allowed("GET", "/api/account/emoji-usage"));
        assert!(friend_route_allowed("PUT", "/api/account/emoji-usage"));
        assert!(!friend_route_allowed("DELETE", "/api/account/emoji-usage"));
        assert!(!friend_route_allowed("PUT", "/api/account/profile"));
        // The profile pet is read, never written, from the app (KB-0437).
        assert!(friend_route_allowed("GET", "/api/account/profile-layout"));
        assert!(!friend_route_allowed("PUT", "/api/account/profile-layout"));
        assert!(friend_route_allowed("POST", "/api/reactions"));
        assert!(friend_route_allowed("GET", "/api/reactions?t=comment:12,comment:7"));
        assert!(!friend_route_allowed("GET", "/api/reactions?t=profile:mira"));
        assert!(!friend_route_allowed("GET", "/api/reactions?t=comment:1&x=2"));
        assert!(!friend_route_allowed("DELETE", "/api/reactions"));
    }

    /// Filing a game in a collection reaches only that collection's items.
    #[test]
    fn collection_items_stay_on_their_route() {
        let long = format!("/api/account/collections/12/items?slug={}", "a".repeat(160));
        let too_long = format!("/api/account/collections/12/items?slug={}", "a".repeat(161));
        for (m, p) in [
            ("POST", "/api/account/collections/12/items"),
            ("DELETE", "/api/account/collections/12/items?slug=hades-ii"),
            ("DELETE", long.as_str()),
        ] {
            assert!(friend_route_allowed(m, p), "{m} {p}");
        }
        for (m, p) in [
            ("POST", "/api/account/collections/../items"),
            ("POST", "/api/account/collections/123456789012345678901/items"),
            ("POST", "/api/account/collections/12/items?slug=celeste"),
            ("PUT", "/api/account/collections/12/items"),
            ("GET", "/api/account/collections/12/items"),
            ("DELETE", "/api/account/collections/12/items"),
            ("DELETE", "/api/account/collections/12/items?slug=../auth"),
            ("DELETE", "/api/account/collections/12/items?slug=celeste&x=1"),
            ("DELETE", "/api/account/collections/12/items?slug=Celeste"),
            ("DELETE", too_long.as_str()),
            ("DELETE", "/api/account/collections/12"),
            ("POST", "/api/account/collections/12/items/x"),
        ] {
            assert!(!friend_route_allowed(m, p), "{m} {p}");
        }
    }

    /// Players on a game's page reach one game's lists, the account's own
    /// post, a report and the one privacy setting, nothing wider.
    #[test]
    fn players_stay_on_their_routes() {
        for (m, p) in [
            ("GET", "/api/games/deep-rock-galactic/players"),
            ("GET", "/api/games/deep-rock-galactic/players?list=played&cursor=10"),
            ("POST", "/api/games/deep-rock-galactic/looking"),
            ("DELETE", "/api/games/deep-rock-galactic/looking"),
            ("POST", "/api/looking/123/report"),
            ("GET", "/api/privacy/social"),
            ("PUT", "/api/privacy/social"),
        ] {
            assert!(friend_route_allowed(m, p), "{m} {p}");
        }
        for (m, p) in [
            ("GET", "/api/games/../players"),
            ("GET", "/api/games/Deep/players"),
            ("GET", "/api/games/drg/players?list=played"),
            ("GET", "/api/games/drg/players?list=played&cursor=10&x=1"),
            ("GET", "/api/games/drg/players?list=played&cursor=99999"),
            ("GET", "/api/games/drg/players?x=1"),
            ("POST", "/api/games/drg/players"),
            ("GET", "/api/games/drg/looking"),
            ("PUT", "/api/games/drg/looking"),
            ("GET", "/api/games/drg/downloads"),
            ("GET", "/api/looking"),
            ("DELETE", "/api/looking/123"),
            ("POST", "/api/looking/abc/report"),
            ("POST", "/api/admin/looking/mutes"),
            ("DELETE", "/api/privacy/social"),
            ("PUT", "/api/privacy"),
        ] {
            assert!(!friend_route_allowed(m, p), "{m} {p}");
        }
    }

    /// Chat acts on the account's encrypted messages and keys: only the
    /// shell's own `main` view may call it. A Store page (any remote site) and
    /// the menu view must never be granted a chat command.
    #[test]
    fn chat_is_out_of_reach_of_store_pages() {
        let catalog_perms = include_str!("../permissions/catalog.toml");
        let shell_perms = include_str!("../permissions/shell.toml");
        let catalog_cap = include_str!("../capabilities/catalog.json");
        let default_cap = include_str!("../capabilities/default.json");
        let chat_cap = include_str!("../capabilities/chat.json");
        for perms in [catalog_perms, shell_perms] {
            assert!(!perms.contains("\"chat_"), "a chat command is outside permissions/chat.toml");
        }
        for cap in [catalog_cap, default_cap] {
            assert!(!cap.contains("allow-chat"), "allow-chat granted outside capabilities/chat.json");
        }
        let cap: serde_json::Value = serde_json::from_str(chat_cap).unwrap();
        assert_eq!(cap["webviews"], serde_json::json!(["main"]));
        // By view, never by window: the Store and pinned sites are views in the
        // `main` window too, and a window rule would cover them (sites.rs).
        assert!(cap.get("windows").is_none());
        assert!(cap.get("remote").is_none(), "chat must never be granted to remote URLs");
    }

    /// The sign-in box's wall message (`store_wall`), and the still-wall rule beside it.
    #[test]
    fn the_sign_in_wall_goes_to_kryoto_pages_as_json_only() {
        // Only a kryo-wall object, written out as JSON: nothing else reaches the page.
        assert!(wall_message(&serde_json::json!({ "type": "other" })).is_none());
        assert!(wall_message(&serde_json::json!("alert(1)")).is_none());
        let sync = serde_json::json!({ "type": "kryo-wall", "mode": "sync", "covers": ["https://x/a.jpg\"</script>"], "x": 1, "y": 2 });
        let json = wall_message(&sync).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&json).unwrap(), sync);
        *STORE_WALL.lock().unwrap() = Some(json.clone());
        assert!(store_script(true, false).ends_with(&wall_post(&json)));
        assert!(!store_script(false, false).contains("kryo-wall"));
        *STORE_WALL.lock().unwrap() = None;
        assert!(!store_script(true, false).contains("postMessage"));
        // The sign-in pages' own wall keeps moving on Linux unless Still backgrounds is on.
        assert!(store_script(true, false).contains(".kryo-landing-track:not(.kryo-auth-page .kryo-landing-track)"));
    }

    /// Still backgrounds reach the Store's pages: the script starts with them
    /// on or off and keeps the switch for Settings, with no placeholder left
    /// for the page to choke on.
    #[test]
    fn the_store_script_carries_still_backgrounds() {
        let on = store_script(true, true);
        let off = store_script(true, false);
        assert!(on.contains("window.__kryoStill(true);"));
        assert!(off.contains("window.__kryoStill(false);"));
        // Another site's page (a mirror's) keeps its own spinners going, also
        // when Settings turns Still on while it is open.
        assert!(store_script(false, true).contains("window.__kryoStill(false);"));
        assert!(BROWSER_STATE_SCRIPT.contains("if (on && KRYO)"));
        for s in [&on, &off] {
            assert!(s.contains("window.__kryoStill = (on) =>"));
            assert!(!s.contains("__STILL__") && !s.contains("__STILL_WALL__") && !s.contains("__KRYO__") && !s.contains("__BEHIND__"));
        }
        // Animations end at once rather than being removed, so what fades in
        // still ends shown.
        assert!(BROWSER_STATE_SCRIPT.contains("animation-duration:0.01ms!important"));
        assert!(BROWSER_STATE_SCRIPT.contains("transition-duration:0.01ms!important"));
    }

    #[test]
    fn the_store_is_told_a_language_code_or_null_and_nothing_else() {
        assert_eq!(store_language_json(None).unwrap(), "null");
        assert_eq!(store_language_json(Some("pt-BR")).unwrap(), "\"pt-BR\"");
        assert!(store_language_json(Some("")).is_err());
        assert!(store_language_json(Some("en\");alert(1)//")).is_err());
        // The page hook the command calls, and what the page says back.
        assert!(BROWSER_STATE_SCRIPT.contains("window.__kryoDesktopSetLanguage = (code) =>"));
        assert!(BROWSER_STATE_SCRIPT.contains("languageApp: root.dataset.langApp || null"));
        assert!(BROWSER_STATE_SCRIPT.contains("'data-lang-app'"));
    }

    /// Remote is opt-in (remote.rs): a Store page can only say it was turned
    /// off, never turn it on, and its script does nothing for Remote until the
    /// signed-in account's answer says on.
    #[test]
    fn a_store_page_cannot_turn_remote_on() {
        let catalog_perms = include_str!("../permissions/catalog.toml");
        assert!(!catalog_perms.contains("\"remote_set_consent\""));
        assert!(!catalog_perms.contains("\"remote_status\""));
        assert!(BROWSER_STATE_SCRIPT.contains("let remoteOn = false;"));
        assert!(BROWSER_STATE_SCRIPT.contains("if (!KRYO || !me || !remoteOn ||"));
        assert!(BROWSER_STATE_SCRIPT.contains("u.remote.enabled === true"));
    }

    /// A plugin's page script runs in every frame of every web view, the Store's
    /// kryo.to pages and Cloudflare's challenge frame included. The notification
    /// plugin's replaced `window.Notification` and every download failed its
    /// Turnstile check. A new plugin has to be checked for that first.
    #[test]
    fn no_plugin_touches_the_store_pages() {
        let toml = include_str!("../Cargo.toml");
        let plugins: Vec<&str> = toml.lines().filter(|l| l.trim_start().starts_with("tauri-plugin-")).collect();
        // Neither injects a script into pages; both are reachable only from the
        // shell's own view (capabilities/updater.json).
        let checked = ["tauri-plugin-updater", "tauri-plugin-process"];
        let unchecked: Vec<&&str> = plugins.iter().filter(|l| !checked.iter().any(|c| l.trim_start().starts_with(c))).collect();
        assert!(unchecked.is_empty(), "check these add no page script, then list them here: {unchecked:?}");
    }

    #[test]
    fn challenge_frames_keep_their_internal_documents() {
        for address in ["about:blank", "about:srcdoc"] {
            assert!(is_internal_frame_document(&address.parse().unwrap()));
        }
        for address in ["about:config", "data:text/html,test", "javascript:alert(1)", "file:///etc/passwd", "https://evil.example/"] {
            assert!(!is_internal_frame_document(&address.parse().unwrap()));
        }
    }

    #[test]
    fn game_pages_give_their_slug() {
        let u = |s: &str| s.parse::<url::Url>().unwrap();
        let settings = settings::Settings::default();
        assert_eq!(
            game_slug(&u("https://kryo.to/game/captain-hardcore?download=1"), &settings).as_deref(),
            Some("captain-hardcore")
        );
        assert_eq!(game_slug(&u("https://kryo.to/browse"), &settings), None);
        // KB-0353: a tester's page names its game.
        assert_eq!(game_slug(&u("https://kryo.to/testers/the-glitched-paradise"), &settings).as_deref(), Some("the-glitched-paradise"));
        assert_eq!(game_slug(&u("https://kryo.to/testers"), &settings), None);
        assert_eq!(game_slug(&u("https://evil.example/game/x"), &settings), None);
        // The canvas modal on the home and browse boards.
        assert_eq!(game_slug(&u("https://kryo.to/?game=hades-ii"), &settings).as_deref(), Some("hades-ii"));
        assert_eq!(game_slug(&u("https://kryo.to/browse?q=x&game=Hades-II"), &settings).as_deref(), Some("hades-ii"));
        assert_eq!(game_slug(&u("https://kryo.to/?game=../x"), &settings), None);
        assert_eq!(game_slug(&u("https://evil.example/?game=x"), &settings), None);
    }

    /// Only our own signed file links are fetched by the app before the Store
    /// opens them: never one of kryo.to's pages, nor another host's file.
    #[test]
    fn only_our_own_file_links_are_taken_from_the_store() {
        let settings = settings::Settings::default();
        let u = |s: &str| s.parse::<url::Url>().unwrap();
        assert!(is_our_file_link(&u("https://dl.kryo.to/d/abc.sig#kryoto-game=hades"), &settings));
        for not in ["https://kryo.to/game/hades", "https://kryo.to/d/abc", "https://dl.kryo.to/upload", "https://files.catbox.moe/d/x.7z", "http://dl.kryo.to/d/x"] {
            assert!(!is_our_file_link(&u(not), &settings), "{not}");
        }
    }

    #[test]
    fn canvas_download_context_carries_slug_and_title_without_changing_the_file_url() {
        let mut url: url::Url =
            "https://dl.kryo.to/d/signed#kryoto-game=chinese-street-food-legend&kryoto-title=Chinese+Street+Food+Legend"
                .parse()
                .unwrap();
        assert_eq!(
            download_context(&url),
            (Some("chinese-street-food-legend".into()), Some("Chinese Street Food Legend".into()))
        );
        url.set_fragment(None);
        assert_eq!(url.as_str(), "https://dl.kryo.to/d/signed");
    }

    /// The same game names as everywhere else (collections::plain_slug): a
    /// game the Store downloads is one its page, collections and play
    /// reports take too.
    #[test]
    fn download_context_takes_the_one_slug_rule() {
        let at = |slug: &str| download_context(&format!("https://dl.kryo.to/d/x#kryoto-game={slug}").parse().unwrap()).0;
        let long = "a".repeat(160);
        assert_eq!(at(&long), Some(long.clone()));
        assert_eq!(at(&"a".repeat(161)), None);
        assert_eq!(at("Hades-II"), Some("hades-ii".into()));
        assert_eq!(at("a_b"), None);
    }

    /// The canvas modal's download used to arrive as "Download": WebView2
    /// hands the download over without the address's fragment. What the page
    /// announced fills in, and never overrides a fragment about another game.
    #[test]
    fn a_download_is_named_by_what_the_page_announced() {
        let expected = |slug: &str| ExpectedDownload {
            slug: slug.into(),
            title: Some("Hades II".into()),
            at: std::time::Instant::now(),
        };
        assert_eq!(
            merge_download_context((None, None), Some(expected("hades-ii")), None),
            (Some("hades-ii".into()), Some("Hades II".into()))
        );
        assert_eq!(
            merge_download_context((Some("celeste".into()), None), Some(expected("hades-ii")), None),
            (Some("celeste".into()), None)
        );
        assert_eq!(
            merge_download_context((None, None), None, Some("celeste".into())),
            (Some("celeste".into()), None)
        );
    }

    /// The log says how long a download took to reach the app after the
    /// page's word, and never pins another game's arrival on that word.
    #[test]
    fn a_download_arriving_after_the_word_is_timed_and_told_apart() {
        let expected = ExpectedDownload { slug: "hades-ii".into(), title: None, at: std::time::Instant::now() };
        let secs = std::time::Duration::from_secs_f32;
        assert_eq!(
            expected_arrival(&expected, None, secs(4.2)),
            (true, "a download arrived 4.2 s after kryo.to announced hades-ii".into())
        );
        assert_eq!(
            expected_arrival(&expected, Some("hades-ii"), secs(4.2)),
            (true, "a download arrived 4.2 s after kryo.to announced hades-ii".into())
        );
        assert_eq!(
            expected_arrival(&expected, Some("celeste"), secs(4.2)),
            (true, "a download of another game arrived 4.2 s after kryo.to announced hades-ii".into())
        );
        assert_eq!(
            expected_arrival(&expected, None, secs(120.0)),
            (false, "a download arrived 120.0 s after kryo.to announced hades-ii, past the 90 s an announcement holds".into())
        );
    }

    #[test]
    fn pictures_are_not_pages() {
        let url = |s: &str| s.parse::<url::Url>().unwrap();
        assert!(is_image_file(&url("https://kryo.to/api/steam/image.jpg?url=https%3A%2F%2Fx%2Fa.png")));
        assert!(is_image_file(&url("https://kryo.to/media/proof/ABC.WEBP")));
        assert!(!is_image_file(&url("https://kryo.to/game/hades-ii")));
        assert!(!is_image_file(&url("https://kryo.to/api/games/hades-ii/download?file=a.jpg")));
    }

    #[test]
    fn production_catalog_links_map_to_custom_endpoint() {
        let original: url::Url = "https://kryo.to/login?next=/".parse().unwrap();
        let mapped = map_catalog_url(original, "http://localhost:3000").unwrap();
        assert_eq!(mapped.as_str(), "http://localhost:3000/login?next=/");
    }

    #[test]
    fn a_signed_out_report_is_not_a_missing_one() {
        let out: BrowserReport = serde_json::from_str(r#"{"url":"x","loading":false,"account":null}"#).unwrap();
        assert!(matches!(out.account, Some(None)));
        let none: BrowserReport = serde_json::from_str(r#"{"url":"x","loading":false}"#).unwrap();
        assert!(none.account.is_none());
    }

    #[test]
    fn the_store_says_when_something_plays_for_the_idle_screensaver() {
        let playing: BrowserReport = serde_json::from_str(r#"{"url":"x","loading":false,"media":true}"#).unwrap();
        assert_eq!(playing.media, Some(true));
        let quiet: BrowserReport = serde_json::from_str(r#"{"url":"x","loading":false}"#).unwrap();
        assert_eq!(quiet.media, None);
        assert!(BROWSER_STATE_SCRIPT.contains("send({ media: now })"));
        let used: BrowserReport = serde_json::from_str(r#"{"url":"x","loading":false,"input":true}"#).unwrap();
        assert!(used.input && !quiet.input);
    }
}
