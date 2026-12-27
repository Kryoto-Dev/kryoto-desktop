//! Pinned sites: websites a player keeps one click away (Fluxer, YouTube,
//! Twitch, anything), opened inside Kryoto instead of a browser, in the main
//! window, in the Kryoto Overlay over a game, and (YouTube and Twitch) in a
//! mini player that floats over games. Fluxer as the chat provider (Settings,
//! Chat) is the same kind of view, with the fixed id `fluxer`.
//!
//! Someone else's page is never given anything of Kryoto's:
//!
//! - **Its own profile.** Pinned sites and Fluxer keep their cookies and
//!   sign-ins in `web-sites/`, YouTube and Twitch in `web-media/` (the mini
//!   player's too), both apart from the Store's kryo.to session and the shell's.
//! - **No Kryoto commands.** Their views are labelled `site-*` and
//!   `player-media`/`player-chat`; no capability names them or the window they
//!   are in, and Tauri refuses every command no capability covers
//!   (`no_capability_reaches_a_pinned_site`). Tauri's own IPC bootstrap is in
//!   every view; it answers these pages with "not allowed".
//! - **No scripts of ours in their pages**, neither as they load
//!   (kryoto-desktop-no-page-script-plugins) nor later: the mini player's
//!   buttons are key presses, the web view's own mute and Windows' volume for
//!   it. The one script is on kryo.to's own page (`player::BRIDGE`).
//! - **Nothing reaches the app.** The app's own addresses (`tauri.localhost`,
//!   the dev server) never load in them, frames included; other programs'
//!   links (`steam://`) and downloads are refused, and the shell offers the
//!   browser instead, as it does for a link to another site that wants a new
//!   window.
//! - **Microphone, camera and screen for Fluxer only.** Its calls get them
//!   without a question; every other site is refused.
//!
//! The ad blocker for YouTube and Twitch refuses requests to ad servers
//! (adblock.rs `media_refuses`), in their views only.

use serde::{Deserialize, Serialize};
use std::sync::{LazyLock, Mutex};
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, Manager, Runtime, Url, WebviewUrl};

/// More than anyone keeps in view; the list is for one-click places.
pub const MAX_PINNED: usize = 24;
/// Site views kept alive when another is shown (each is a page in memory).
/// Fluxer, while it is the chat, is kept besides these: its calls go on.
const KEEP_ALIVE: usize = 3;
const FILE: &str = "sites.json";
const PREFIX: &str = "site-";
/// The id of Fluxer's web app (lib/sites.ts FLUXER_APP), the chat when Fluxer
/// is the chat provider.
pub const FLUXER_ID: &str = "fluxer";

/// Whether a web view shows somebody else's site: a pinned one, or the mini
/// player's video or chat.
pub fn is_site_view(label: &str) -> bool {
    label.starts_with(PREFIX) || matches!(label, player::MEDIA | player::CHAT)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PinnedSite {
    pub id: String,
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SitesFile {
    pub pinned: Vec<PinnedSite>,
    /// The suggestions were offered (the first time Sites opened).
    pub started: bool,
    /// Settings, "Block ads on YouTube and Twitch".
    pub block_ads: bool,
    /// Which chat Kryoto's chat buttons open: `kryoto` or `fluxer`.
    pub chat_provider: String,
    /// Where the mini player was last, in physical pixels: x, y, width, height.
    pub player: Option<[i32; 4]>,
    /// When the list or the chat choice last changed on this PC (ms), so an
    /// account's copy can tell whether it is newer.
    pub changed_at: u64,
}

impl Default for SitesFile {
    fn default() -> Self {
        Self { pinned: Vec::new(), started: false, block_ads: true, chat_provider: "kryoto".into(), player: None, changed_at: 0 }
    }
}

// ---------------------------------------------------------------- addresses

/// An address a pinned site may be: a web page with a host.
pub fn pinnable(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "http") && url.host_str().is_some_and(|h| !h.is_empty()) && !is_app_origin(url)
}

/// The app's own pages and the hosts Tauri answers itself (its custom
/// protocols): never loaded in a pinned view, where they would run with the
/// app's own rights.
pub fn is_app_origin(url: &Url) -> bool {
    if matches!(url.scheme(), "tauri" | "ipc" | "asset" | "kryoto" | crate::art::SCHEME) {
        return true;
    }
    let host = url.host_str().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
    // On Windows a custom protocol is `http://<name>.localhost`, with no port.
    if host.ends_with(".localhost") && url.port().is_none() {
        return true;
    }
    // The dev server the shell is served from in a debug build.
    cfg!(debug_assertions) && matches!(host.as_str(), "localhost" | "127.0.0.1") && matches!(url.port_or_known_default(), Some(1420..=1440))
}

fn host_is(url: &Url, domains: &[&str]) -> bool {
    let host = url.host_str().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
    domains.iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// YouTube and Twitch, which have their own profile, ad blocker and mini player.
pub fn is_media(url: &Url) -> bool {
    host_is(url, &["youtube.com", "youtu.be", "youtube-nocookie.com", "twitch.tv"])
}

/// Fluxer's own pages: the only ones given the microphone and camera.
pub fn is_fluxer(url: &Url) -> bool {
    url.scheme() == "https" && host_is(url, &["fluxer.app", "fluxer.com", "fluxer.gg"])
}

/// The registrable part of a host, near enough (`www.youtube.com` and
/// `m.youtube.com` are one site).
fn site_of(url: &Url) -> String {
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    labels[labels.len().saturating_sub(2)..].join(".")
}

fn valid_id(id: &str) -> bool {
    (1..=24).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn new_id() -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    format!("s{:x}", t ^ N.fetch_add(0x9e37_79b9, std::sync::atomic::Ordering::Relaxed))
}

/// What is kept: pages only, one entry per address, short names, at most
/// `MAX_PINNED`.
pub fn clean(mut file: SitesFile) -> SitesFile {
    let mut seen_ids = std::collections::HashSet::from([FLUXER_ID.to_string()]);
    let mut seen_urls = std::collections::HashSet::new();
    file.pinned = file
        .pinned
        .into_iter()
        .filter_map(|mut s| {
            let mut url = Url::parse(s.url.trim()).ok().filter(pinnable).filter(|u| u.as_str().len() <= 2048)?;
            // Never a name and password: the list goes to the account.
            let _ = url.set_username("");
            let _ = url.set_password(None);
            if !seen_urls.insert(url.as_str().trim_end_matches('/').to_string()) {
                return None;
            }
            if !valid_id(&s.id) || !seen_ids.insert(s.id.clone()) {
                s.id = loop {
                    let id = new_id();
                    if seen_ids.insert(id.clone()) {
                        break id;
                    }
                };
            }
            // 60 as kryo.to counts them (UTF-16), or it refuses the whole list.
            let mut units = 0;
            let title: String = s.title.trim().chars().filter(|c| !c.is_control()).take_while(|c| {
                units += c.len_utf16();
                units <= 60
            }).collect();
            s.title = if title.is_empty() { url.host_str().unwrap_or("").trim_start_matches("www.").to_string() } else { title };
            s.url = url.to_string();
            Some(s)
        })
        .take(MAX_PINNED)
        .collect();
    if !matches!(file.chat_provider.as_str(), "kryoto" | "fluxer") {
        file.chat_provider = "kryoto".into();
    }
    file.player = file.player.filter(|[_, _, w, h]| (160..=8000).contains(w) && (120..=8000).contains(h));
    file
}

/// An unread count a page puts in its title, as browsers show on a tab:
/// `(3) Fluxer`, `[3] ...`, or a dot for "something new" (0).
pub fn title_badge(title: &str) -> Option<u32> {
    let t = title.trim_start();
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some((n, _)) = t.strip_prefix(open).and_then(|rest| rest.split_once(close)) {
            // "99+": more than it counts.
            let n = n.trim().trim_end_matches('+');
            if !n.is_empty() && n.len() <= 5 && n.bytes().all(|b| b.is_ascii_digit()) {
                return n.parse().ok();
            }
        }
    }
    t.starts_with(['•', '●', '*']).then_some(0)
}

// ------------------------------------------------------------------ storage

static CACHE: Mutex<Option<SitesFile>> = Mutex::new(None);

fn path<R: Runtime>(app: &AppHandle<R>) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(FILE))
}

pub fn load<R: Runtime>(app: &AppHandle<R>) -> SitesFile {
    if let Some(cached) = CACHE.lock().ok().and_then(|c| c.clone()) {
        return cached;
    }
    let file = path(app)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<SitesFile>(&s).ok())
        .map(clean)
        .unwrap_or_default();
    if let Ok(mut c) = CACHE.lock() {
        *c = Some(file.clone());
    }
    file
}

fn store<R: Runtime>(app: &AppHandle<R>, file: &SitesFile) -> Result<(), String> {
    let target = path(app)?;
    let temp = target.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&temp, &target).map_err(|e| e.to_string())?;
    if let Ok(mut c) = CACHE.lock() {
        *c = Some(file.clone());
    }
    Ok(())
}

#[tauri::command]
pub fn sites_get(app: AppHandle) -> SitesFile {
    load(&app)
}

/// Save the list and the switches; a site taken off the list closes, and so
/// does Fluxer when it stops being the chat.
#[tauri::command(async)]
pub fn sites_save(app: AppHandle, file: SitesFile) -> Result<SitesFile, String> {
    let before = load(&app);
    let mut file = clean(file);
    // The mini player's place is the player's own; the page never moves it.
    file.player = before.player;
    store(&app, &file)?;
    for gone in before.pinned.iter().filter(|b| !file.pinned.iter().any(|s| s.id == b.id)) {
        close_view(&app, &gone.id);
    }
    if before.chat_provider == "fluxer" && file.chat_provider != "fluxer" {
        close_view(&app, FLUXER_ID);
    }
    if before.block_ads != file.block_ads {
        apply_block_ads(&app, file.block_ads);
    }
    let _ = app.emit("sites-changed", &file);
    Ok(file)
}

// -------------------------------------------------------------- the profiles

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Sites,
    Media,
}

impl Profile {
    pub fn of(url: &Url) -> Self {
        if is_media(url) {
            Profile::Media
        } else {
            Profile::Sites
        }
    }
    fn dir(self) -> &'static str {
        match self {
            Profile::Sites => "web-sites",
            Profile::Media => "web-media",
        }
    }
}

/// What every view of a profile is built with. WebView2 shares one browser
/// per folder, and every view sharing it must ask for the same options.
fn with_profile<R: Runtime>(app: &AppHandle<R>, builder: WebviewBuilder<R>, profile: Profile) -> Result<WebviewBuilder<R>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join(profile.dir());
    let builder = builder
        .data_directory(dir)
        .background_color(tauri::window::Color(11, 11, 11, 255))
        .zoom_hotkeys_enabled(true)
        .devtools(cfg!(debug_assertions));
    #[cfg(windows)]
    let builder = match profile {
        // SmartScreen on (wry's default switches it off), and nothing else.
        Profile::Sites => builder.additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI"),
        // The keyboard's media keys and Windows' media flyout reach the
        // video, and a video started by a press plays with its sound.
        Profile::Media => builder
            .additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI --enable-features=HardwareMediaKeyHandling --autoplay-policy=no-user-gesture-required"),
    };
    Ok(builder)
}

/// Switch the ad blocker in every open YouTube and Twitch view, and reload them.
fn apply_block_ads<R: Runtime>(app: &AppHandle<R>, on: bool) {
    for view in app.webviews().into_values() {
        if is_site_view(view.label()) && view.url().is_ok_and(|u| is_media(&u)) {
            crate::adblock::set_media(&view, on);
            let _ = view.reload();
        }
    }
}

/// Everything a new site view gets before its first page: the permission
/// rules, the frame and program-link guards, and the ad blocker for media.
fn prepare<R: Runtime>(view: &tauri::Webview<R>, profile: Profile) {
    permissions(view);
    #[cfg(windows)]
    guards(view);
    if profile == Profile::Media {
        crate::adblock::install_media(view, load(view.app_handle()).block_ads);
    }
}

/// What the page hooks do not see on Windows: frames (the app's own pages are
/// never framed by a site), links that start another program, and screen
/// sharing, which is for Fluxer's calls.
#[cfg(windows)]
fn guards<R: Runtime>(view: &tauri::Webview<R>) {
    let _ = view.with_webview(|w| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use webview2_com::{LaunchingExternalUriSchemeEventHandler, NavigationStartingEventHandler, ScreenCaptureStartingEventHandler};
        use windows::core::{Interface, PWSTR};
        let Ok(core) = w.controller().CoreWebView2() else { return };
        let mut token = Default::default();
        let frames = NavigationStartingEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut uri = PWSTR::null();
            args.Uri(&mut uri)?;
            if webview2_com::take_pwstr(uri).parse::<Url>().is_ok_and(|u| is_app_origin(&u)) {
                args.SetCancel(true)?;
            }
            Ok(())
        }));
        let _ = core.add_FrameNavigationStarting(&frames, &mut token);
        if let Ok(core) = core.cast::<ICoreWebView2_18>() {
            let programs = LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| args.map_or(Ok(()), |a| a.SetCancel(true))));
            let _ = core.add_LaunchingExternalUriScheme(&programs, &mut token);
        }
        if let Ok(core) = core.cast::<ICoreWebView2_27>() {
            let screen = ScreenCaptureStartingEventHandler::create(Box::new(|_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.OriginalSourceFrameInfo()?.Source(&mut uri)?;
                if !webview2_com::take_pwstr(uri).parse::<Url>().is_ok_and(|u| is_fluxer(&u)) {
                    args.SetCancel(true)?;
                }
                Ok(())
            }));
            let _ = core.add_ScreenCaptureStarting(&screen, &mut token);
        }
    });
}

/// Microphone and camera for Fluxer's calls, and nothing of the kind for
/// anyone else (no question either: a pinned page cannot ask its way in).
fn permissions<R: Runtime>(view: &tauri::Webview<R>) {
    #[cfg(windows)]
    let _ = view.with_webview(|w| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use webview2_com::PermissionRequestedEventHandler;
        let Ok(core) = w.controller().CoreWebView2() else { return };
        let handler = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            args.PermissionKind(&mut kind)?;
            let mut uri = windows::core::PWSTR::null();
            args.Uri(&mut uri)?;
            let fluxer = webview2_com::take_pwstr(uri).parse::<Url>().is_ok_and(|u| is_fluxer(&u));
            let state = match kind {
                COREWEBVIEW2_PERMISSION_KIND_MICROPHONE | COREWEBVIEW2_PERMISSION_KIND_CAMERA if fluxer => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                // A paste the page asked for (WebView2 asks the player), and
                // sound that starts by itself.
                COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ | COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY => return Ok(()),
                _ => COREWEBVIEW2_PERMISSION_STATE_DENY,
            };
            args.SetState(state)?;
            Ok(())
        }));
        let mut token = Default::default();
        let _ = core.add_PermissionRequested(&handler, &mut token);
    });
    #[cfg(target_os = "linux")]
    let _ = view.with_webview(|w| {
        use webkit2gtk::glib::prelude::*;
        use webkit2gtk::{PermissionRequestExt, WebViewExt};
        w.inner().connect_permission_request(|view, request| {
            let fluxer = view.uri().and_then(|u| u.parse::<Url>().ok()).is_some_and(|u| is_fluxer(&u));
            if fluxer && request.is::<webkit2gtk::UserMediaPermissionRequest>() {
                request.allow();
            } else {
                request.deny();
            }
            true
        });
    });
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = view;
}

// ------------------------------------------------------------ what happens

/// The shell's view of a site, sent as it changes.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteState {
    pub id: String,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_back: bool,
    pub can_forward: bool,
    /// What the page's title says is unread, like a browser tab: a count, or
    /// 0 for "something new". None for nothing.
    pub badge: Option<u32>,
}

static STATES: LazyLock<Mutex<std::collections::HashMap<String, SiteState>>> = LazyLock::new(|| Mutex::new(Default::default()));

fn update<R: Runtime>(app: &AppHandle<R>, id: &str, change: impl FnOnce(&mut SiteState)) {
    let state = {
        let Ok(mut all) = STATES.lock() else { return };
        let s = all.entry(id.to_string()).or_insert_with(|| SiteState { id: id.to_string(), ..Default::default() });
        change(s);
        s.clone()
    };
    let _ = app.emit("site-state", state);
}

/// Something a site wanted that Kryoto does not do in its own view: a
/// download, a window on another site, another site's link where only the
/// page's own go. The shell says so and offers the browser.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteAsk {
    pub id: String,
    pub kind: &'static str,
    pub url: String,
}

fn ask<R: Runtime>(app: &AppHandle<R>, id: &str, kind: &'static str, url: &Url) {
    // Only web addresses are offered; anything else is dropped in silence, and
    // so is a page that keeps asking.
    static LAST: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);
    if pinnable(url) {
        let Ok(mut last) = LAST.lock() else { return };
        let key = format!("{id} {kind}");
        if last.as_ref().is_some_and(|(k, at)| *k == key && at.elapsed().as_secs() < 3) {
            return;
        }
        *last = Some((key, std::time::Instant::now()));
        drop(last);
        let _ = app.emit_to("main", "site-ask", SiteAsk { id: id.to_string(), kind, url: url.to_string() });
    }
}

/// Where a site view may go by itself: web pages, not the app's own. On Linux
/// this is asked for frames too, so their written-in documents pass.
fn may_navigate(url: &Url) -> bool {
    match url.scheme() {
        "blob" => url.path().parse::<Url>().is_ok_and(|inner| pinnable(&inner)),
        _ => crate::is_internal_frame_document(url) || pinnable(url),
    }
}

fn label(id: &str) -> String {
    format!("{PREFIX}{id}")
}

/// The view a hook's id stands for: a site's, or the mini player's own.
fn view_of<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<tauri::Webview<R>> {
    app.get_webview(&label(id)).or_else(|| app.get_webview(id))
}

/// The navigation, window, download and page-state hooks every site view
/// (and the mini player's) has.
fn hooks<R: Runtime>(app: &AppHandle<R>, builder: WebviewBuilder<R>, id: String) -> WebviewBuilder<R> {
    let (nav_app, nav_id) = (app.clone(), id.clone());
    let (win_app, win_id) = (app.clone(), id.clone());
    let (dl_app, dl_id) = (app.clone(), id.clone());
    let (load_id, title_id) = (id.clone(), id);
    builder
        .on_navigation(move |url| {
            // Discord's pages go to the browser, as everywhere in Kryoto (KB-0312).
            if crate::discord_web::is_discord_page(url) {
                let target = url.to_string();
                std::thread::spawn(move || {
                    let _ = crate::open_external_url(&target);
                });
                return false;
            }
            if may_navigate(url) {
                return true;
            }
            ask(&nav_app, &nav_id, "link", url);
            false
        })
        .on_new_window(move |url, _features| {
            let here = view_of(&win_app, &win_id).and_then(|v| v.url().ok());
            let same_site = here.as_ref().is_some_and(|h| site_of(h) == site_of(&url));
            if same_site && may_navigate(&url) {
                // A link "in a new tab" on the same site opens here.
                let (app, id, target) = (win_app.clone(), win_id.clone(), url.clone());
                crate::system::later(&win_app, move || {
                    if let Some(v) = view_of(&app, &id) {
                        let _ = v.navigate(target);
                    }
                });
            } else {
                ask(&win_app, &win_id, "window", &url);
            }
            NewWindowResponse::Deny
        })
        .on_download(move |_, event| {
            if let DownloadEvent::Requested { url, .. } = event {
                ask(&dl_app, &dl_id, "download", &url);
            }
            false
        })
        .on_page_load(move |view, payload| {
            let app = view.app_handle().clone();
            let (url, loading) = (payload.url().to_string(), matches!(payload.event(), PageLoadEvent::Started));
            if url == "about:blank" {
                return;
            }
            update(&app, &load_id, |s| {
                s.url = url;
                s.loading = loading;
            });
            if !loading {
                history_state(&view, load_id.clone());
            }
        })
        .on_document_title_changed(move |view, title| {
            let title: String = title.chars().filter(|c| !c.is_control()).take(200).collect();
            update(view.app_handle(), &title_id, |s| {
                s.badge = title_badge(&title);
                s.title = title;
            });
        })
}

/// Back and Forward, from the view itself.
fn history_state<R: Runtime>(view: &tauri::Webview<R>, id: String) {
    let app = view.app_handle().clone();
    let _ = view.with_webview(move |w| {
        #[cfg(windows)]
        let (back, forward) = unsafe {
            let (mut b, mut f) = (windows::core::BOOL::default(), windows::core::BOOL::default());
            if let Ok(core) = w.controller().CoreWebView2() {
                let _ = core.CanGoBack(&mut b);
                let _ = core.CanGoForward(&mut f);
            }
            (b.as_bool(), f.as_bool())
        };
        #[cfg(target_os = "linux")]
        let (back, forward) = {
            use webkit2gtk::WebViewExt;
            (w.inner().can_go_back(), w.inner().can_go_forward())
        };
        #[cfg(not(any(windows, target_os = "linux")))]
        let (back, forward) = {
            let _ = w;
            (false, false)
        };
        update(&app, &id, |s| {
            s.can_back = back;
            s.can_forward = forward;
        });
    });
}

// ------------------------------------------------------------ site views

struct Shown {
    /// Most recently shown last.
    order: Vec<String>,
    current: Option<String>,
}

static SHOWN: Mutex<Shown> = Mutex::new(Shown { order: Vec::new(), current: None });

fn close_view<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if let Some(view) = app.get_webview(&label(id)) {
        let _ = view.close();
    }
    if let Ok(mut s) = SHOWN.lock() {
        s.order.retain(|i| i != id);
        if s.current.as_deref() == Some(id) {
            s.current = None;
        }
    }
    if let Ok(mut all) = STATES.lock() {
        all.remove(id);
    }
    let _ = app.emit("site-closed", id);
}

/// Make the view of site `id` at `url` (or move it), inside the main window
/// at the shell's slot. `visible` shows it and hides every other.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn site_mount(
    app: AppHandle,
    id: String,
    url: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    visible: bool,
    scale: Option<f64>,
    viewport_width: Option<f64>,
) -> Result<(), String> {
    if !valid_id(&id) {
        return Err("Not a pinned site.".into());
    }
    let window = app.get_window("main").ok_or("The main window is gone.")?;
    let scale = crate::placement::shell_scale(&window, scale, viewport_width)?;
    // One at a time: a resize while the view is being made must find it, not make another.
    static MOUNTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = MOUNTING.lock().await;
    if let Some(view) = app.get_webview(&label(&id)) {
        crate::placement::place(&view, x, y, width, height, scale)?;
        #[cfg(target_os = "linux")]
        crate::linux_overlay::place(&view, x, y, width, height, scale);
    } else {
        let target: Url = url.parse().map_err(|_| "Not a valid address.".to_string())?;
        if !pinnable(&target) {
            return Err("Only web pages open here.".into());
        }
        let profile = Profile::of(&target);
        // Straight to the page, so Back never ends on a blank one; the rules
        // of `prepare` are on before its first answer comes.
        let builder = WebviewBuilder::new(label(&id), WebviewUrl::External(target.clone())).focused(false);
        let builder = hooks(&app, with_profile(&app, builder, profile)?, id.clone());
        let (position, size) = crate::placement::rect(x, y, width, height, scale);
        let view = window.add_child(builder, position, size).map_err(|e| format!("could not open it ({e})"))?;
        let _ = view.hide();
        prepare(&view, profile);
        #[cfg(target_os = "linux")]
        crate::linux_overlay::place(&view, x, y, width, height, scale);
        update(&app, &id, |s| {
            s.url = target.to_string();
            s.loading = true;
        });
    }
    if visible {
        show(&app, Some(&id));
    }
    Ok(())
}

fn show(app: &AppHandle, id: Option<&str>) {
    let mut evict = Vec::new();
    if let Ok(mut s) = SHOWN.lock() {
        s.current = id.map(str::to_string);
        if let Some(id) = id {
            s.order.retain(|i| i != id);
            s.order.push(id.to_string());
            // Fluxer as the chat stays: a call in it must not end.
            let fluxer_chat = load(app).chat_provider == "fluxer";
            while s.order.iter().filter(|i| !(fluxer_chat && *i == FLUXER_ID)).count() > KEEP_ALIVE {
                let Some(at) = s.order.iter().position(|i| !(fluxer_chat && i == FLUXER_ID)) else { break };
                evict.push(s.order.remove(at));
            }
        }
    }
    for gone in evict {
        close_view(app, &gone);
    }
    for (name, view) in app.webviews() {
        if let Some(other) = name.strip_prefix(PREFIX) {
            if Some(other) == id {
                let _ = view.show();
                #[cfg(target_os = "linux")]
                crate::linux_overlay::repaint(&view);
                let _ = view.set_focus();
            } else {
                let _ = view.hide();
            }
        }
    }
    if id.is_none() && app.get_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false) {
        if let Some(shell) = app.get_webview("main") {
            let _ = shell.set_focus();
        }
    }
}

/// Show site `id` (made by `site_mount`), or hide them all.
#[tauri::command]
pub fn site_show(app: AppHandle, id: Option<String>) {
    show(&app, id.as_deref());
}

#[tauri::command]
pub fn site_navigate(app: AppHandle, id: String, url: String) -> Result<(), String> {
    let target: Url = url.parse().map_err(|_| "Not a valid address.".to_string())?;
    if !pinnable(&target) {
        return Err("Only web pages open here.".into());
    }
    let view = app.get_webview(&label(&id)).ok_or("That site is not open.")?;
    view.navigate(target).map_err(|e| e.to_string())
}

/// Back, Forward, Reload or Stop in site `id`.
#[tauri::command]
pub fn site_action(app: AppHandle, id: String, action: String) -> Result<(), String> {
    let view = app.get_webview(&label(&id)).ok_or("That site is not open.")?;
    if action == "reload" {
        return view.reload().map_err(|e| e.to_string());
    }
    view.with_webview(move |w| {
        #[cfg(windows)]
        unsafe {
            if let Ok(core) = w.controller().CoreWebView2() {
                let _ = match action.as_str() {
                    "back" => core.GoBack(),
                    "forward" => core.GoForward(),
                    "stop" => core.Stop(),
                    _ => Ok(()),
                };
            }
        }
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::WebViewExt;
            match action.as_str() {
                "back" => w.inner().go_back(),
                "forward" => w.inner().go_forward(),
                "stop" => w.inner().stop_loading(),
                _ => {}
            }
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        let _ = (w, &action);
    })
    .map_err(|e| e.to_string())
}

/// Close a site's view (it opens fresh next time).
#[tauri::command]
pub fn site_close(app: AppHandle, id: String) {
    close_view(&app, &id);
}

/// Mute or unmute everything a site's view plays (a Fluxer call's sound
/// from the overlay, say). Its microphone is the page's own business.
#[tauri::command]
pub fn site_mute(app: AppHandle, id: String, muted: bool) -> Result<(), String> {
    let view = app.get_webview(&label(&id)).ok_or("That site is not open.")?;
    set_muted(&view, muted);
    Ok(())
}

/// What each site view is showing now, for a page that mounts late.
#[tauri::command]
pub fn site_states() -> Vec<SiteState> {
    STATES.lock().map(|all| all.values().cloned().collect()).unwrap_or_default()
}

/// Send what a page wanted to open to the system browser, on the player's say.
#[tauri::command(async)]
pub fn site_open_outside(url: String) -> Result<(), String> {
    let target: Url = url.parse().map_err(|_| "Not a valid address.".to_string())?;
    if !matches!(target.scheme(), "https" | "http") {
        return Err("Only web addresses open in the browser.".into());
    }
    crate::open_external_url(target.as_str())
}

fn set_muted<R: Runtime>(view: &tauri::Webview<R>, muted: bool) {
    let _ = view.with_webview(move |w| {
        #[cfg(windows)]
        unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
            use windows::core::Interface;
            if let Ok(core) = w.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_8>()) {
                let _ = core.SetIsMuted(muted);
            }
        }
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::WebViewExt;
            w.inner().set_is_muted(muted);
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        let _ = (w, muted);
    });
}

// ---------------------------------------------------------------- the player

pub mod player {
    //! The mini player: YouTube or Twitch in a small window that stays on top
    //! of games. A window of its own (`player`) with two views: Kryoto's bar
    //! (the shell's page, `player`) and the video (`player-media`, the media
    //! profile), plus Twitch's chat beside it when asked (`player-chat`).

    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};
    use tauri::{PhysicalPosition, PhysicalSize};

    pub const WINDOW: &str = "player";
    pub const BAR: &str = "player";
    pub const MEDIA: &str = "player-media";
    pub const CHAT: &str = "player-chat";
    /// The bar's height and the frame around the video, in logical pixels.
    const BAR_HEIGHT: f64 = 48.0;
    const FRAME: f64 = 4.0;
    /// On Windows the video fills the window and the bar lies over its top only
    /// while somebody points at it, so nothing but the video is over the game.
    /// Elsewhere the pointer cannot always be asked for (Wayland), so the bar
    /// keeps its own strip above the video.
    const FLOATS: bool = cfg!(windows);
    /// How long the bar stays after the pointer stopped on the video, and after it left.
    const RESTS: Duration = Duration::from_millis(2500);
    const LEAVES: Duration = Duration::from_millis(700);
    static BAR_SHOWN: AtomicBool = AtomicBool::new(true);
    /// Which player window the pointer is followed for: a player closed and
    /// opened again quickly must not be followed twice.
    static FOLLOWING: AtomicU64 = AtomicU64::new(0);

    /// Whether the bar shows: not over a player that lets clicks through, always
    /// while the pointer is on the bar itself, and a moment after it last moved.
    pub fn bar_wanted(click_through: bool, inside: bool, on_bar: bool, still: Duration) -> bool {
        !click_through && (on_bar || still < if inside { RESTS } else { LEAVES })
    }

    /// Windows 11 draws the player's rounded corners and its thin light
    /// outline, whatever corners the main window has. Windows 10 refuses both
    /// and keeps a square window.
    #[cfg(windows)]
    fn outline<R: Runtime>(window: &tauri::Window<R>) {
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE};
        let Ok(hwnd) = window.hwnd() else { return };
        // DWMWCP_ROUND, and a light grey (COLORREF 0x00BBGGRR).
        let (round, border): (i32, u32) = (2, 0x0070_7070);
        // SAFETY: a live window handle and pointers to 4-byte values.
        unsafe {
            DwmSetWindowAttribute(hwnd.0 as _, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&round as *const i32).cast(), 4);
            DwmSetWindowAttribute(hwnd.0 as _, DWMWA_BORDER_COLOR as u32, (&border as *const u32).cast(), 4);
        }
    }

    /// Show and hide the bar as the pointer comes and goes. The video is another
    /// site's page and is given no script, so the pointer is asked of the system.
    fn follow_pointer<R: Runtime>(app: &AppHandle<R>) {
        if !FLOATS {
            return;
        }
        BAR_SHOWN.store(true, Ordering::Relaxed);
        let me = FOLLOWING.fetch_add(1, Ordering::Relaxed) + 1;
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut last = None;
            // A little longer as it opens, so the buttons are seen to be there.
            let mut moved = Instant::now() + Duration::from_secs(2);
            loop {
                tokio::time::sleep(Duration::from_millis(120)).await;
                if FOLLOWING.load(Ordering::Relaxed) != me {
                    return;
                }
                let Some(window) = app.get_window(WINDOW) else { return };
                let (Ok(at), Ok(from), Ok(size)) = (app.cursor_position(), window.inner_position(), window.inner_size()) else { continue };
                let (x, y) = (at.x - f64::from(from.x), at.y - f64::from(from.y));
                let inside = x >= 0.0 && y >= 0.0 && x < f64::from(size.width) && y < f64::from(size.height);
                let on_bar = inside && y < (BAR_HEIGHT + FRAME) * window.scale_factor().unwrap_or(1.0);
                if last != Some((at.x, at.y)) {
                    if inside && last.is_some() {
                        moved = moved.max(Instant::now());
                    }
                    last = Some((at.x, at.y));
                }
                let click_through = LIVE.lock().map(|l| l.state.click_through).unwrap_or(false);
                let want = bar_wanted(click_through, inside, on_bar, Instant::now().saturating_duration_since(moved));
                if BAR_SHOWN.swap(want, Ordering::Relaxed) != want {
                    if let Some(bar) = app.get_webview(BAR) {
                        let _ = if want { bar.show() } else { bar.hide() };
                    }
                }
            }
        });
    }

    /// What the mini player plays, made from a YouTube or Twitch page.
    #[derive(Debug, Clone, PartialEq, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Source {
        /// The player-only page.
        pub url: String,
        /// The page it came from, for Open in Kryoto.
        pub page: String,
        /// Twitch's chat for a channel.
        pub chat: Option<String>,
        /// Seconds into the video it starts at.
        pub start: u32,
    }

    fn youtube_id(s: &str) -> Option<String> {
        (s.len() == 11 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then(|| s.to_string())
    }

    /// `1h2m3s`, `90s` or `90`.
    fn seconds(t: &str) -> u32 {
        let t = t.trim().trim_end_matches('s');
        if let Ok(n) = t.parse::<u32>() {
            return n;
        }
        let (mut total, mut num) = (0u32, 0u32);
        for c in t.chars() {
            match c {
                '0'..='9' => num = num.saturating_mul(10).saturating_add(c as u32 - '0' as u32),
                'h' => (total, num) = (total.saturating_add(num.saturating_mul(3600)), 0),
                'm' => (total, num) = (total.saturating_add(num.saturating_mul(60)), 0),
                _ => return 0,
            }
        }
        total.saturating_add(num)
    }

    fn twitch_name(s: &str) -> Option<String> {
        let s = s.to_ascii_lowercase();
        ((3..=25).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then_some(s)
    }

    /// The player-only page for a YouTube video or a Twitch channel or video.
    /// None for anything else (a home page, a search).
    pub fn source(page: &Url, at: Option<u32>) -> Option<Source> {
        let host = page.host_str()?.trim_end_matches('.').to_ascii_lowercase();
        let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(&host).to_string();
        let segs: Vec<&str> = page.path_segments().map(|s| s.filter(|p| !p.is_empty()).collect()).unwrap_or_default();
        let query = |k: &str| page.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
        match host.as_str() {
            "youtube.com" | "music.youtube.com" | "youtu.be" | "youtube-nocookie.com" => {
                let id = if host == "youtu.be" {
                    segs.first().and_then(|s| youtube_id(s))
                } else if segs.first() == Some(&"watch") {
                    query("v").and_then(|v| youtube_id(&v))
                } else if matches!(segs.first(), Some(&("shorts" | "live" | "embed"))) {
                    segs.get(1).and_then(|s| youtube_id(s))
                } else {
                    None
                }?;
                let start = at.unwrap_or_else(|| query("t").or_else(|| query("start")).map(|t| seconds(&t)).unwrap_or(0));
                let mut url = Url::parse(&format!("https://www.youtube.com/embed/{id}")).ok()?;
                url.query_pairs_mut().append_pair("autoplay", "1").append_pair("playsinline", "1").append_pair("rel", "0");
                if start > 0 {
                    url.query_pairs_mut().append_pair("start", &start.to_string());
                }
                Some(Source { url: url.to_string(), page: format!("https://www.youtube.com/watch?v={id}"), chat: None, start })
            }
            "twitch.tv" => {
                let mut url = Url::parse("https://player.twitch.tv/").ok()?;
                let (page, chat) = match segs.as_slice() {
                    ["videos", v] if v.bytes().all(|b| b.is_ascii_digit()) => {
                        url.query_pairs_mut().append_pair("video", &format!("v{v}"));
                        (format!("https://www.twitch.tv/videos/{v}"), None)
                    }
                    [name] | [name, "videos" | "about" | "schedule"] => {
                        let name = twitch_name(name)?;
                        if matches!(name.as_str(), "directory" | "search" | "settings" | "subscriptions" | "inventory" | "wallet" | "downloads" | "videos" | "login" | "signup") {
                            return None;
                        }
                        url.query_pairs_mut().append_pair("channel", &name);
                        (format!("https://www.twitch.tv/{name}"), Some(format!("https://www.twitch.tv/popout/{name}/chat?popout=")))
                    }
                    _ => return None,
                };
                // Twitch's own pop-out player: `parent` is the site it is on.
                url.query_pairs_mut().append_pair("parent", "twitch.tv").append_pair("player", "popout").append_pair("autoplay", "true").append_pair("muted", "false");
                Some(Source { url: url.to_string(), page, chat, start: 0 })
            }
            _ => None,
        }
    }

    /// YouTube plays an embedded video only when it is told what site it is
    /// on (its "Error 153" without a referrer). The player starts on
    /// kryo.to's robots.txt, a page of Kryoto's own with nothing on it, and
    /// goes on from there, so YouTube sees kryo.to. Only that page is ever
    /// given a script by Kryoto.
    pub const BRIDGE: &str = "/robots.txt";

    #[derive(Debug, Clone, Default, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct PlayerState {
        pub open: bool,
        pub title: String,
        pub page: String,
        pub chat_available: bool,
        pub chat: bool,
        pub click_through: bool,
        pub muted: bool,
        pub volume: f64,
        pub paused: bool,
        /// Whether Play, Pause and the volume work from Kryoto's bar here
        /// (Windows). Elsewhere the video's own controls do them.
        pub controls: bool,
    }

    struct Live {
        state: PlayerState,
        source: Option<Source>,
        /// Where to go once the kryo.to bridge page has loaded.
        pending: Option<String>,
    }

    static LIVE: Mutex<Live> = Mutex::new(Live {
        state: PlayerState { open: false, title: String::new(), page: String::new(), chat_available: false, chat: false, click_through: false, muted: false, volume: 1.0, paused: false, controls: cfg!(windows) },
        source: None,
        pending: None,
    });

    fn emit<R: Runtime>(app: &AppHandle<R>) {
        let state = LIVE.lock().map(|l| l.state.clone()).unwrap_or_default();
        let _ = app.emit("player-state", state);
    }

    #[tauri::command]
    pub fn player_state() -> PlayerState {
        LIVE.lock().map(|l| l.state.clone()).unwrap_or_default()
    }

    /// Whether a page can go in the mini player, and how it would.
    #[tauri::command]
    pub fn player_source(url: String) -> Option<Source> {
        url.parse::<Url>().ok().and_then(|u| source(&u, None))
    }

    fn layout<R: Runtime>(app: &AppHandle<R>) {
        let Some(window) = app.get_window(WINDOW) else { return };
        let Ok(size) = window.inner_size() else { return };
        let scale = window.scale_factor().unwrap_or(1.0);
        let (bar, frame) = ((BAR_HEIGHT * scale).round() as u32, (FRAME * scale).round() as u32);
        let chat = LIVE.lock().map(|l| l.state.chat).unwrap_or(false) && app.get_webview(CHAT).is_some();
        let inner_w = size.width.saturating_sub(frame * 2).max(1);
        // Where the video starts: under the bar's strip, or behind the bar.
        let top = if FLOATS { frame } else { bar };
        let inner_h = size.height.saturating_sub(top + frame).max(1);
        let chat_w = if chat { (inner_w * 2 / 5).clamp((260.0 * scale) as u32, (420.0 * scale) as u32).min(inner_w / 2) } else { 0 };
        if let Some(v) = app.get_webview(BAR) {
            // Over the video, never over Twitch's chat beside it.
            let (at, width) = if FLOATS { (frame as i32, inner_w.saturating_sub(chat_w)) } else { (0, size.width) };
            let _ = v.set_position(PhysicalPosition::new(at, at));
            let _ = v.set_size(PhysicalSize::new(width.max(1), bar));
        }
        if let Some(v) = app.get_webview(MEDIA) {
            let _ = v.set_position(PhysicalPosition::new(frame as i32, top as i32));
            let _ = v.set_size(PhysicalSize::new(inner_w.saturating_sub(chat_w).max(1), inner_h));
        }
        if let Some(v) = app.get_webview(CHAT) {
            if chat {
                let _ = v.set_position(PhysicalPosition::new((frame + inner_w - chat_w) as i32, top as i32));
                let _ = v.set_size(PhysicalSize::new(chat_w.max(1), inner_h));
                let _ = v.show();
            } else {
                let _ = v.hide();
            }
        }
    }

    fn remember_place<R: Runtime>(app: &AppHandle<R>) {
        let Some(window) = app.get_window(WINDOW) else { return };
        let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) else { return };
        let mut file = load(app);
        file.player = Some([pos.x, pos.y, size.width as i32, size.height as i32]);
        let _ = store(app, &file);
    }

    /// The mini player's media views: the media profile, the site hooks, and
    /// for the video the kryo.to bridge (YouTube).
    fn media_view<R: Runtime>(app: &AppHandle<R>, window: &tauri::Window<R>, label: &str, url: Url) -> Result<tauri::Webview<R>, String> {
        let builder = WebviewBuilder::new(label, WebviewUrl::External("about:blank".parse().map_err(|_| "about:blank")?)).focused(false);
        let builder = hooks(app, with_profile(app, builder, Profile::Media)?, label.to_string());
        let builder = if label == MEDIA {
            builder.on_page_load(|view, payload| {
                if !matches!(payload.event(), PageLoadEvent::Finished) || payload.url().path() != BRIDGE {
                    return;
                }
                if let Some(next) = LIVE.lock().ok().and_then(|mut l| l.pending.take()) {
                    let _ = view.eval(format!("location.replace({})", serde_json::to_string(&next).unwrap_or_default()));
                }
            })
        } else {
            builder
        };
        let view = window.add_child(builder, PhysicalPosition::new(0, 0), PhysicalSize::new(2, 2)).map_err(|e| format!("could not open the video ({e})"))?;
        prepare(&view, Profile::Media);
        if label == MEDIA {
            #[cfg(windows)]
            native::watch_sound(&view);
        }
        view.navigate(url).map_err(|e| e.to_string())?;
        Ok(view)
    }

    /// Where the video view goes first: Twitch's player straight away,
    /// YouTube's by way of the kryo.to bridge.
    fn first_stop<R: Runtime>(app: &AppHandle<R>, src: &Source) -> Result<Url, String> {
        let target: Url = src.url.parse().map_err(|e: url::ParseError| e.to_string())?;
        if target.host_str() != Some("www.youtube.com") {
            return Ok(target);
        }
        let endpoint = crate::settings::catalog_endpoint(&crate::settings::load(app));
        let bridge: Url = format!("{}{BRIDGE}", endpoint.trim_end_matches('/')).parse().map_err(|e: url::ParseError| e.to_string())?;
        if let Ok(mut l) = LIVE.lock() {
            l.pending = Some(target.to_string());
        }
        Ok(bridge)
    }

    /// Open the mini player on a YouTube or Twitch page (or change what it
    /// plays). `at` starts a video where the page had got to.
    #[tauri::command]
    pub async fn player_open(app: AppHandle, url: String, title: Option<String>, at: Option<u32>) -> Result<(), String> {
        let page: Url = url.parse().map_err(|_| "Not a valid address.".to_string())?;
        let src = source(&page, at).ok_or("Only a YouTube video or a Twitch channel plays in the mini player.")?;
        let first = first_stop(&app, &src)?;
        let title: String = title.unwrap_or_default().chars().filter(|c| !c.is_control()).take(120).collect();
        if let Ok(mut l) = LIVE.lock() {
            l.state = PlayerState { open: true, title, page: src.page.clone(), chat_available: src.chat.is_some(), volume: l.state.volume, controls: cfg!(windows), ..Default::default() };
            l.source = Some(src.clone());
        }
        if let Some(window) = app.get_window(WINDOW) {
            if let Some(chat) = app.get_webview(CHAT) {
                let _ = chat.close();
            }
            let _ = window.set_ignore_cursor_events(false);
            if let Some(media) = app.get_webview(MEDIA) {
                media.navigate(first).map_err(|e| e.to_string())?;
            }
            let _ = window.show();
            layout(&app);
            emit(&app);
            return Ok(());
        }
        let monitor = app.primary_monitor().ok().flatten();
        let scale = monitor.as_ref().map_or(1.0, |m| m.scale_factor());
        let (w, h) = (((480.0 + FRAME * 2.0) * scale) as i32, ((270.0 + FRAME + if FLOATS { FRAME } else { BAR_HEIGHT }) * scale) as i32);
        // Where it was, while that is still on a screen.
        let screens = app.available_monitors().unwrap_or_default();
        let on_screen = |[x, y, w, _]: &[i32; 4]| {
            screens.iter().any(|m| {
                let (p, s) = (m.position(), m.size());
                x + w > p.x + 80 && *x < p.x + s.width as i32 - 80 && *y >= p.y - 10 && *y < p.y + s.height as i32 - 40
            })
        };
        let [x, y, w, h] = load(&app).player.filter(on_screen).unwrap_or_else(|| {
            let (mw, mh, mx, my) = monitor.as_ref().map_or((1920, 1080, 0, 0), |m| (m.size().width as i32, m.size().height as i32, m.position().x, m.position().y));
            let margin = (24.0 * scale) as i32;
            [mx + mw - w - margin, my + mh - h - margin * 3, w, h]
        });
        let window = tauri::window::WindowBuilder::new(&app, WINDOW)
            .title("Kryoto")
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(true)
            .shadow(true)
            .min_inner_size(260.0, 180.0)
            .focused(false)
            .visible(false)
            .build()
            .map_err(|e| format!("could not open the mini player ({e})"))?;
        let _ = window.set_position(PhysicalPosition::new(x, y));
        let _ = window.set_size(PhysicalSize::new(w.max(260) as u32, h.max(180) as u32));
        let bar = WebviewBuilder::new(BAR, WebviewUrl::default()).background_color(tauri::window::Color(11, 11, 11, 255)).focused(false);
        // The video first: a view made later lies above it, and the bar has to.
        let made = media_view(&app, &window, MEDIA, first)
            .and_then(|_| window.add_child(bar, PhysicalPosition::new(0, 0), PhysicalSize::new(w.max(1) as u32, BAR_HEIGHT as u32)).map_err(|e| e.to_string()));
        if let Err(e) = made {
            player_close(app.clone());
            return Err(e);
        }
        let events = app.clone();
        window.on_window_event(move |e| match e {
            tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. } => {
                let app = events.clone();
                crate::system::later(&events, move || layout(&app));
            }
            tauri::WindowEvent::Destroyed => {
                if let Ok(mut l) = LIVE.lock() {
                    l.state.open = false;
                    l.source = None;
                    l.pending = None;
                }
                emit(&events);
            }
            _ => {}
        });
        layout(&app);
        let _ = window.set_background_color(Some(tauri::window::Color(11, 11, 11, 255)));
        #[cfg(windows)]
        outline(&window);
        let _ = window.show();
        follow_pointer(&app);
        emit(&app);
        Ok(())
    }

    /// Close the mini player, keeping where it was.
    #[tauri::command]
    pub fn player_close(app: AppHandle) {
        remember_place(&app);
        // Windows keeps a program's volume: leave it as it was for the next one.
        #[cfg(windows)]
        if let Some(m) = app.get_webview(MEDIA) {
            native::set_volume(&m, 1.0);
        }
        if let Some(window) = app.get_window(WINDOW) {
            let _ = window.destroy();
        }
        if let Ok(mut l) = LIVE.lock() {
            l.state.open = false;
            l.source = None;
        }
        emit(&app);
    }

    /// The bar's "Open in Kryoto": the page the video came from, in the main
    /// window, which comes to the front.
    #[tauri::command]
    pub fn player_show_page(app: AppHandle) {
        let page = LIVE.lock().ok().map(|l| l.state.page.clone()).unwrap_or_default();
        if page.is_empty() {
            return;
        }
        let _ = app.emit_to("main", "player-show-page", page);
        if let Some(main) = app.get_window("main") {
            let _ = main.unminimize();
            let _ = main.show();
            let _ = main.set_focus();
        }
    }

    /// The mini player's buttons: `toggle`, `mute`, `unmute`,
    /// `volume` (0 to 1), `chat` (1 on, 0 off), `clickThrough` (1 on, 0 off).
    #[tauri::command]
    pub fn player_control(app: AppHandle, action: String, value: Option<f64>) -> Result<(), String> {
        let media = app.get_webview(MEDIA);
        let on = value.unwrap_or(1.0) > 0.5;
        match action.as_str() {
            "toggle" => {
                #[cfg(windows)]
                if let Some(m) = &media {
                    native::press_play(m);
                }
                // At once here; `watch_sound` corrects it.
                if let Ok(mut l) = LIVE.lock() {
                    l.state.paused = !l.state.paused;
                }
            }
            "mute" | "unmute" => {
                let muted = action == "mute";
                if let Some(m) = &media {
                    set_muted(m, muted);
                }
                if let Ok(mut l) = LIVE.lock() {
                    l.state.muted = muted;
                }
            }
            "volume" => {
                let v = value.unwrap_or(1.0).clamp(0.0, 1.0);
                if let Some(m) = &media {
                    #[cfg(windows)]
                    native::set_volume(m, v as f32);
                    if v > 0.0 {
                        set_muted(m, false);
                    }
                }
                if let Ok(mut l) = LIVE.lock() {
                    l.state.volume = v;
                    if v > 0.0 {
                        l.state.muted = false;
                    }
                }
            }
            "chat" => {
                let chat_url = LIVE.lock().ok().and_then(|l| l.source.as_ref().and_then(|s| s.chat.clone()));
                let Some(chat_url) = chat_url else { return Ok(()) };
                if on && app.get_webview(CHAT).is_none() {
                    let window = app.get_window(WINDOW).ok_or("The mini player is closed.")?;
                    let target: Url = chat_url.parse().map_err(|e: url::ParseError| e.to_string())?;
                    media_view(&app, &window, CHAT, target)?;
                    // A wider window for the chat, when it was a small one.
                    if let Ok(size) = window.inner_size() {
                        let want = (760.0 * window.scale_factor().unwrap_or(1.0)) as u32;
                        if size.width < want {
                            let _ = window.set_size(PhysicalSize::new(want, size.height));
                        }
                    }
                }
                if let Ok(mut l) = LIVE.lock() {
                    l.state.chat = on;
                }
                layout(&app);
            }
            "clickThrough" => {
                let window = app.get_window(WINDOW).ok_or("The mini player is closed.")?;
                window.set_ignore_cursor_events(on).map_err(|e| e.to_string())?;
                if let Ok(mut l) = LIVE.lock() {
                    l.state.click_through = on;
                }
            }
            _ => return Err("Unknown button.".into()),
        }
        emit(&app);
        Ok(())
    }

    /// Play a pinned YouTube or Twitch page in the mini player, from where
    /// its video had got to (Windows). The page itself goes back to the site's
    /// front, so nothing plays twice and the player can look around meanwhile.
    #[tauri::command]
    pub async fn site_pop_out(app: AppHandle, id: String) -> Result<(), String> {
        let view = app.get_webview(&super::label(&id)).ok_or("That site is not open.")?;
        let page = view.url().map_err(|e| e.to_string())?;
        source(&page, None).ok_or("Only a YouTube video or a Twitch channel plays in the mini player.")?;
        let title = STATES.lock().ok().and_then(|s| s.get(&id).map(|s| s.title.clone()));
        #[cfg(windows)]
        let at = native::position(&view).await;
        #[cfg(not(windows))]
        let at = None;
        player_open(app, page.to_string(), title, at).await?;
        view.navigate(page.join("/").map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    /// The bar's buttons on Windows, with nothing run in the page: a key
    /// press, Windows' own volume for the player's sound, and the web view's
    /// report of whether it is making any.
    #[cfg(windows)]
    mod native {
        use super::*;
        use serde_json::{json, Value};
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, IsDocumentPlayingAudioChangedEventHandler};
        use windows::core::{Interface, HSTRING};

        async fn protocol<R: Runtime>(view: &tauri::Webview<R>, method: &'static str, params: Value) -> Option<Value> {
            let (tx, rx) = tokio::sync::oneshot::channel::<String>();
            let tx = Mutex::new(Some(tx));
            view.with_webview(move |w| unsafe {
                let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, answer| {
                    if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
                        let _ = tx.send(answer);
                    }
                    Ok(())
                }));
                if let Ok(core) = w.controller().CoreWebView2() {
                    let _ = core.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(params.to_string()), &handler);
                }
            })
            .ok()?;
            let answer = tokio::time::timeout(std::time::Duration::from_secs(2), rx).await.ok()?.ok()?;
            serde_json::from_str(&answer).ok()
        }

        /// K, both players' own key for play and pause.
        pub fn press_play<R: Runtime>(view: &tauri::Webview<R>) {
            let view = view.clone();
            tauri::async_runtime::spawn(async move {
                let key = |kind: &str| json!({ "type": kind, "key": "k", "code": "KeyK", "text": if kind == "keyDown" { "k" } else { "" }, "windowsVirtualKeyCode": 75, "nativeVirtualKeyCode": 75 });
                protocol(&view, "Input.dispatchKeyEvent", key("keyDown")).await;
                protocol(&view, "Input.dispatchKeyEvent", key("keyUp")).await;
            });
        }

        /// Seconds into a YouTube video, as its seek bar says to a screen reader.
        pub async fn position<R: Runtime>(view: &tauri::Webview<R>) -> Option<u32> {
            let doc = protocol(view, "DOM.getDocument", json!({ "depth": 0 })).await?;
            let bar = protocol(view, "DOM.querySelector", json!({ "nodeId": doc["root"]["nodeId"], "selector": ".ytp-progress-bar[aria-valuenow]" })).await?;
            let attrs = protocol(view, "DOM.getAttributes", json!({ "nodeId": bar["nodeId"] })).await?;
            let attrs: Vec<&str> = attrs["attributes"].as_array()?.iter().filter_map(Value::as_str).collect();
            attrs.chunks(2).find(|a| a[0] == "aria-valuenow")?.get(1)?.parse::<f64>().ok().filter(|t| *t > 0.0).map(|t| t as u32)
        }

        /// Windows' volume for the sound of YouTube and Twitch's views: they
        /// have a browser of their own, and its helpers are asked by process.
        pub fn set_volume<R: Runtime>(view: &tauri::Webview<R>, volume: f32) {
            let _ = view.with_webview(move |w| unsafe {
                let pids = (|| -> windows::core::Result<Vec<u32>> {
                    let environment = w.controller().CoreWebView2()?.cast::<ICoreWebView2_2>()?.Environment()?;
                    let all = environment.cast::<ICoreWebView2Environment8>()?.GetProcessInfos()?;
                    let mut count = 0;
                    all.Count(&mut count)?;
                    let mut pids = Vec::new();
                    for i in 0..count {
                        let info = all.GetValueAtIndex(i)?;
                        let (mut kind, mut pid) = (COREWEBVIEW2_PROCESS_KIND::default(), 0);
                        info.Kind(&mut kind)?;
                        info.ProcessId(&mut pid)?;
                        if kind == COREWEBVIEW2_PROCESS_KIND_UTILITY {
                            pids.push(pid as u32);
                        }
                    }
                    Ok(pids)
                })()
                .unwrap_or_default();
                std::thread::spawn(move || {
                    for pid in pids {
                        let _ = crate::overlay_sys::overlay_audio_session_volume(pid, volume);
                    }
                });
            });
        }

        /// Play or pause on the bar follows whether the video makes sound, and
        /// a video that starts gets the volume that was set.
        pub fn watch_sound<R: Runtime>(view: &tauri::Webview<R>) {
            let app = view.app_handle().clone();
            let _ = view.with_webview(move |w| unsafe {
                let Ok(core) = w.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_8>()) else { return };
                let handler = IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |core, _| {
                    let Some(core) = core else { return Ok(()) };
                    let mut playing = windows::core::BOOL::default();
                    core.cast::<ICoreWebView2_8>()?.IsDocumentPlayingAudio(&mut playing)?;
                    let volume = LIVE.lock().ok().map(|mut l| {
                        l.state.paused = !playing.as_bool();
                        l.state.volume
                    });
                    let app2 = app.clone();
                    crate::system::later(&app, move || {
                        if let (true, Some(v), Some(m)) = (playing.as_bool(), volume, app2.get_webview(MEDIA)) {
                            set_volume(&m, v as f32);
                        }
                        emit(&app2);
                    });
                    Ok(())
                }));
                let mut token = Default::default();
                let _ = core.add_IsDocumentPlayingAudioChanged(&handler, &mut token);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::player::source;
    use super::*;

    fn u(s: &str) -> Url {
        s.parse().unwrap()
    }

    #[test]
    fn the_players_bar_comes_and_goes_with_the_pointer() {
        use std::time::Duration;
        let ms = Duration::from_millis;
        assert!(player::bar_wanted(false, true, false, ms(200)), "moving over the video");
        assert!(!player::bar_wanted(false, true, false, ms(3000)), "resting on the video");
        assert!(player::bar_wanted(false, true, true, ms(9000)), "resting on the bar");
        assert!(player::bar_wanted(false, false, false, ms(300)) && !player::bar_wanted(false, false, false, ms(900)), "gone from the player");
        assert!(!player::bar_wanted(true, true, true, ms(0)), "clicks go through to the game");
    }

    #[test]
    fn only_web_pages_are_pinned() {
        assert!(pinnable(&u("https://web.fluxer.app/")));
        assert!(pinnable(&u("http://192.168.1.4:8080/")));
        for bad in ["tauri://localhost/", "http://tauri.localhost/index.html", "http://ipc.localhost/x", "http://kimg.localhost/x", "https://tauri.localhost/", "kimg://localhost/x", "file:///C:/x", "javascript:alert(1)", "steam://run/1", "data:text/html,x"] {
            assert!(!Url::parse(bad).is_ok_and(|u| pinnable(&u)), "{bad}");
        }
    }

    #[test]
    fn the_list_is_cleaned() {
        let file = clean(SitesFile {
            pinned: vec![
                PinnedSite { id: "a1".into(), url: "https://www.youtube.com".into(), title: "  YouTube\u{7} ".into() },
                PinnedSite { id: "a1".into(), url: "https://twitch.tv/".into(), title: String::new() },
                PinnedSite { id: "BAD ID".into(), url: "https://www.youtube.com/".into(), title: "dupe".into() },
                PinnedSite { id: "x".into(), url: "http://tauri.localhost/".into(), title: "app".into() },
                PinnedSite { id: "fluxer".into(), url: "https://example.org/".into(), title: String::new() },
            ],
            chat_provider: "discord".into(),
            ..Default::default()
        });
        assert_eq!(file.pinned.len(), 3);
        assert_eq!(file.pinned[0].title, "YouTube");
        assert_eq!(file.pinned[1].title, "twitch.tv");
        assert_ne!(file.pinned[0].id, file.pinned[1].id);
        assert_ne!(file.pinned[2].id, FLUXER_ID, "fluxer is the chat's own id");
        assert!(file.pinned.iter().all(|s| valid_id(&s.id)));
        assert_eq!(file.chat_provider, "kryoto");
        let many = clean(SitesFile {
            pinned: (0..40).map(|i| PinnedSite { id: format!("s{i}"), url: format!("https://e{i}.example/"), title: String::new() }).collect(),
            ..Default::default()
        });
        assert_eq!(many.pinned.len(), MAX_PINNED);
        let odd = clean(SitesFile {
            pinned: vec![PinnedSite { id: "a".into(), url: "https://me:secret@e.example/".into(), title: "\u{1f600}".repeat(60) }],
            ..Default::default()
        });
        assert_eq!(odd.pinned[0].url, "https://e.example/");
        assert_eq!(odd.pinned[0].title.encode_utf16().count(), 60);
    }

    #[test]
    fn youtube_and_twitch_get_their_own_profile() {
        for m in ["https://www.youtube.com/", "https://m.youtube.com/watch?v=x", "https://youtu.be/abc", "https://www.twitch.tv/x", "https://player.twitch.tv/?channel=x"] {
            assert_eq!(Profile::of(&u(m)), Profile::Media, "{m}");
        }
        for s in ["https://web.fluxer.app/", "https://notyoutube.com/", "https://youtube.com.evil.example/", "https://chat.kryo.to/"] {
            assert_eq!(Profile::of(&u(s)), Profile::Sites, "{s}");
        }
    }

    #[test]
    fn only_fluxer_gets_the_microphone() {
        assert!(is_fluxer(&u("https://web.fluxer.app/channels/1")));
        assert!(is_fluxer(&u("https://fluxer.com/invite/x")));
        for no in ["http://web.fluxer.app/", "https://fluxer.app.evil.example/", "https://www.youtube.com/", "https://notfluxer.app/"] {
            assert!(!is_fluxer(&u(no)), "{no}");
        }
    }

    #[test]
    fn unread_counts_come_from_the_title() {
        assert_eq!(title_badge("(3) Fluxer"), Some(3));
        assert_eq!(title_badge("[12] Inbox"), Some(12));
        assert_eq!(title_badge("(99+) Twitch"), Some(99));
        assert_eq!(title_badge("• Fluxer"), Some(0));
        assert_eq!(title_badge("Fluxer"), None);
        assert_eq!(title_badge("(Official video) Song"), None);
        assert_eq!(title_badge("(1080p) clip"), None);
        assert_eq!(title_badge("( 7 ) Inbox"), Some(7));
        assert_eq!(title_badge("(3 Fluxer"), None);
        assert_eq!(title_badge("(+) Fluxer"), None);
    }

    #[test]
    fn the_mini_player_takes_videos_and_channels() {
        let yt = source(&u("https://www.youtube.com/watch?v=jNQXAC9IVRw&t=1m5s"), None).unwrap();
        assert_eq!(yt.url, "https://www.youtube.com/embed/jNQXAC9IVRw?autoplay=1&playsinline=1&rel=0&start=65");
        assert_eq!(yt.start, 65);
        assert_eq!(source(&u("https://youtu.be/jNQXAC9IVRw?t=90"), Some(12)).unwrap().start, 12);
        assert!(source(&u("https://www.youtube.com/shorts/jNQXAC9IVRw"), None).is_some());
        assert!(source(&u("https://www.youtube.com/"), None).is_none());
        assert!(source(&u("https://www.youtube.com/watch?v=short"), None).is_none());
        let tw = source(&u("https://www.twitch.tv/Some_Streamer"), None).unwrap();
        assert!(tw.url.starts_with("https://player.twitch.tv/?channel=some_streamer&parent=twitch.tv"));
        assert_eq!(tw.chat.as_deref(), Some("https://www.twitch.tv/popout/some_streamer/chat?popout="));
        assert!(source(&u("https://www.twitch.tv/videos/123456"), None).unwrap().url.contains("video=v123456"));
        assert!(source(&u("https://www.twitch.tv/directory"), None).is_none());
        assert!(source(&u("https://web.fluxer.app/"), None).is_none());
    }

    /// No capability gives a site view (or the mini player's video) any
    /// command. A capability that names a window covers every view in it, and
    /// pinned sites are views in the `main` window: a site that framed the
    /// app's own address had the shell's commands. So none may name a window,
    /// and the views they name are Kryoto's own.
    #[test]
    fn no_capability_reaches_a_pinned_site() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
        let mut seen = 0;
        for file in std::fs::read_dir(dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "json")) {
            let name = file.file_name().to_string_lossy().into_owned();
            let cap: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file.path()).unwrap()).unwrap();
            assert!(cap.get("windows").is_none(), "{name} names a window");
            let views: Vec<&str> = cap["webviews"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
            assert!(!views.is_empty(), "{name}");
            for l in &views {
                assert!(!is_site_view(l) && !l.contains(['*', '?', '[', '{']), "{name} names {l}");
            }
            if cap.get("remote").is_some() {
                assert_eq!(views, ["catalog"], "{name}: only the Store has remote pages");
            }
            seen += 1;
        }
        assert!(seen >= 6);
        assert!(is_site_view(&label("a1")) && is_site_view(player::MEDIA) && is_site_view(player::CHAT) && !is_site_view(player::BAR));
    }

    #[test]
    fn the_app_itself_never_loads_in_a_site_view() {
        assert!(!may_navigate(&u("http://tauri.localhost/")));
        assert!(!may_navigate(&u("ipc://localhost/cmd")));
        assert!(may_navigate(&u("about:blank")));
        assert!(may_navigate(&u("about:srcdoc")));
        assert!(may_navigate(&u("blob:https://web.fluxer.app/1f")));
        for bad in ["blob:http://tauri.localhost/1f", "about:config", "file:///C:/x", "steam://run/1", "data:text/html,x", "javascript:alert(1)", "http://kimg.localhost/x"] {
            assert!(!may_navigate(&u(bad)), "{bad}");
        }
        assert!(may_navigate(&u("https://accounts.google.com/")));
    }
}
