//! Experimental, with the Kryoto Overlay: Kryoto's own notices over the game
//! in front, in place of the system's (Settings > Running games > Kryoto
//! Overlay > Notices over games). Off by default.
//!
//! Every system notice the app sends goes through `system::os_notify`, which
//! asks here first. When the overlay's notices are on, that kind is on, and a
//! game Kryoto started is the window in front, the notice is drawn in a small
//! window of Kryoto's at that game's corner and the system's toast (with its
//! sound) is not sent: never both. Anywhere else (no game, a game in the
//! background, the overlay's panel open, the setting off), nothing changes:
//! the system's toast as before.
//!
//! The window never takes the keyboard: it is created without focus and shown
//! with `SWP_NOACTIVATE`, so a game in borderless full screen keeps the focus
//! and does not minimise. A click on a notice opens the overlay on what it is
//! about (`overlay_notice_open`). It is only as big as the notices it
//! shows (the page measures them, `overlay_notices_fit`) and opaque, so there
//! is nothing see-through to draw. Like the overlay itself it cannot appear
//! over a game in exclusive full screen.
//!
//! Do not disturb (`quiet`, its own key over a game, or the overlay's
//! header): nothing is shown over the game, neither here nor by the system,
//! except calls. What came in waits where it always does (Friends, the bell).
//!
//! Windows only for now, as the overlay is: elsewhere `take` says no and the
//! system's toast goes as before.

#![cfg_attr(not(windows), allow(dead_code))]

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Mutex;
use tauri::{AppHandle, Runtime};

pub const LABEL: &str = "notices";

/// Which notices are drawn over a game, and whether they make a sound.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayNotices {
    pub on: bool,
    /// Kryoto's sound for each notice (Settings > Sounds has the sounds and
    /// their volume). Off by default: games make their own.
    pub sound: bool,
    pub achievement: bool,
    pub message: bool,
    pub friend_request: bool,
    pub friend_online: bool,
    pub friend_playing: bool,
    pub call: bool,
    pub download: bool,
    pub screenshot: bool,
    /// kryo.to's own notifications: replies, mentions, requests filled.
    pub site: bool,
    pub controller: bool,
    /// Everything else the app says (an add-on applied, a save backed up).
    pub other: bool,
    /// Do not disturb: nothing over the game but calls.
    pub quiet: bool,
    /// The key that turns `quiet` on and off over a game, as Settings writes keys.
    pub quiet_key: String,
}

/// Do not disturb's key unless the player picks another.
pub const QUIET_KEY: &str = "Ctrl+Shift+D";

impl Default for OverlayNotices {
    fn default() -> Self {
        Self {
            on: false,
            sound: false,
            achievement: true,
            message: true,
            friend_request: true,
            friend_online: true,
            friend_playing: true,
            call: true,
            download: true,
            screenshot: true,
            site: true,
            controller: true,
            other: true,
            quiet: false,
            quiet_key: QUIET_KEY.to_string(),
        }
    }
}

impl OverlayNotices {
    /// Whether a notice of this kind is drawn over a game.
    pub fn allows(&self, kind: &str) -> bool {
        self.on
            && match kind {
                "achievement" => self.achievement,
                "message" => self.message,
                "friendRequest" => self.friend_request,
                "friendOnline" => self.friend_online,
                "friendPlaying" => self.friend_playing,
                "call" => self.call,
                "download" => self.download,
                "screenshot" => self.screenshot,
                "site" => self.site,
                "controller" => self.controller,
                _ => self.other,
            }
    }
}

/// One notice for the window's page (src/notices/NoticesApp.tsx).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayNotice {
    /// As `OverlayNotices::allows` reads it; anything else is `other`.
    pub kind: String,
    pub title: String,
    pub body: Option<String>,
    /// Which of Kryoto's sounds plays with it (src/lib/sound-recipes.ts).
    /// Cleared here when the player wants none.
    pub sound: Option<String>,
    /// The overlay's tab a click opens (`tab_of`), filled in here.
    pub open: Option<String>,
    /// What exactly it is about, for that tab to open on: a conversation (a
    /// friend's id, `g:<group id>`), an achievement's name, a kryo.to
    /// notification's id.
    pub about: Option<String>,
}

/// Where a click on a notice takes the player in the overlay: its Chat for
/// people, Downloads for a download, else the first screen (the game, its
/// achievements and notes). A kryo.to notification opens its page, which needs
/// the full window (`site`).
pub fn tab_of(kind: &str) -> &'static str {
    match kind {
        "message" | "call" | "friendRequest" | "friendOnline" | "friendPlaying" => "chat",
        "download" => "downloads",
        "site" => "site",
        _ => "game",
    }
}

/// Notices waiting for the page to take them (`overlay_notices_take`).
static WAITING: Mutex<VecDeque<OverlayNotice>> = Mutex::new(VecDeque::new());
/// Where the notices go: the game's window, kept inside its monitor, in
/// physical pixels (left, top, right, bottom).
static AT: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);
/// Notices the page has not drawn yet are dropped past this.
const MAX_WAITING: usize = 8;

/// Draw `notice` over the game in front, if the player wants it there.
/// True means it is shown (or about to be) and the system's toast must not go.
#[cfg(windows)]
pub fn take<R: Runtime>(app: &AppHandle<R>, mut notice: OverlayNotice) -> bool {
    let settings = crate::settings::load(app);
    let wanted = &settings.overlay_notices;
    if !settings.companion || !wanted.on {
        return false;
    }
    let (panel, front) = (crate::companion::is_up(), crate::screenshots::game_window_in_front());
    // Do not disturb: not here, and not from the system either. Calls still come.
    if wanted.quiet && notice.kind != "call" && (panel || front.is_some()) {
        return true;
    }
    if panel {
        return false;
    }
    let Some((_, hwnd)) = front else { return false };
    // No window of Kryoto's can appear over exclusive full screen: the
    // system's toast goes (and a call brings Kryoto up), so nothing is lost.
    if !wanted.allows(&notice.kind) || exclusive_full_screen() {
        return false;
    }
    if !wanted.sound {
        notice.sound = None;
    }
    draw(app, hwnd, notice)
}

/// Put `notice` in the corner of the game window `hwnd`.
#[cfg(windows)]
fn draw<R: Runtime>(app: &AppHandle<R>, hwnd: usize, mut notice: OverlayNotice) -> bool {
    let Some(rect) = corner_of(hwnd) else { return false };
    notice.open = Some(tab_of(&notice.kind).to_string());
    if let Ok(mut at) = AT.lock() {
        *at = Some(rect);
    }
    if let Ok(mut waiting) = WAITING.lock() {
        waiting.push_back(notice);
        while waiting.len() > MAX_WAITING {
            waiting.pop_front();
        }
    }
    let handle = app.clone();
    crate::system::later(app, move || {
        use tauri::{Emitter, Manager};
        if handle.get_webview_window(LABEL).is_none() {
            // The page takes what waits as it loads.
            if let Err(e) = create(&handle) {
                crate::logging::warn("overlay-notices", &e);
                // Said nowhere otherwise: what waited goes the system's way
                // instead, and a call brings Kryoto up as it would without notices.
                let missed: Vec<OverlayNotice> = WAITING.lock().map(|mut w| w.drain(..).collect()).unwrap_or_default();
                for n in missed {
                    crate::system::system_toast(&handle, &n.title, n.body.as_deref());
                    if n.kind == "call" {
                        crate::system::show_main(&handle);
                    }
                }
            }
            return;
        }
        let _ = handle.emit_to(LABEL, "overlay-notices", ());
    });
    true
}

#[cfg(not(windows))]
pub fn take<R: Runtime>(_app: &AppHandle<R>, _notice: OverlayNotice) -> bool {
    false
}

#[cfg(windows)]
fn create<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    // Clicks reach it (a notice opens the overlay on itself); the keyboard never does.
    tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::default())
        .title("Kryoto notices")
        .inner_size(360.0, 64.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        // Shown by `overlay_notices_fit` once the page has measured what it draws.
        .visible(false)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// A game holds the screen in exclusive full screen (Direct3D), where no other
/// window shows. Borderless full screen is not this: notices show there.
#[cfg(windows)]
fn exclusive_full_screen() -> bool {
    use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
    let mut state = 0;
    // SAFETY: a plain query into a local.
    let ok = unsafe { SHQueryUserNotificationState(&mut state) } == 0;
    ok && state == QUNS_RUNNING_D3D_FULL_SCREEN
}

/// The game's window, kept inside its monitor (a window can hang over an edge).
#[cfg(windows)]
fn corner_of(hwnd: usize) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    // SAFETY: plain queries about one window and its monitor.
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd as _, &mut r) == 0 {
            return None;
        }
        let mon = MonitorFromWindow(hwnd as _, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if mon.is_null() || GetMonitorInfoW(mon, &mut info) == 0 {
            return None;
        }
        let m = info.rcMonitor;
        clip((r.left, r.top, r.right, r.bottom), (m.left, m.top, m.right, m.bottom))
    }
}

/// `window` inside `monitor`; none when nothing of it is on that monitor. Pure, for the tests.
pub fn clip(window: (i32, i32, i32, i32), monitor: (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let r = (window.0.max(monitor.0), window.1.max(monitor.1), window.2.min(monitor.2), window.3.min(monitor.3));
    (r.2 - r.0 >= 200 && r.3 - r.1 >= 150).then_some(r)
}

/// Where a `width` x `height` stack of notices goes in `area`: its bottom
/// right corner, `margin` in from both edges, never past its top or left.
/// Pure, for the tests.
pub fn place(area: (i32, i32, i32, i32), width: i32, height: i32, margin: i32) -> (i32, i32, i32, i32) {
    let (left, top, right, bottom) = area;
    let width = width.clamp(1, (right - left - 2 * margin).max(1));
    let height = height.clamp(1, (bottom - top - 2 * margin).max(1));
    (right - margin - width, bottom - margin - height, width, height)
}

/// A notice that only exists over a game (a friend coming online or starting
/// a game): drawn there when the player wants it, else nothing at all, as
/// before there were notices over games. Says whether it was drawn.
#[tauri::command(async)]
pub fn overlay_notice(app: AppHandle, notice: OverlayNotice) -> bool {
    take(&app, notice)
}

/// The page's notices, oldest first, as they were taken.
#[tauri::command]
pub fn overlay_notices_take() -> Vec<OverlayNotice> {
    WAITING.lock().map(|mut w| w.drain(..).collect()).unwrap_or_default()
}

/// The page has drawn its notices at this size, in physical pixels (`scale`
/// is its device pixel ratio): show the window at the game's corner, or hide
/// it when there is nothing (0 high). Runs on the window's own thread.
#[tauri::command]
pub fn overlay_notices_fit(window: tauri::WebviewWindow, width: f64, height: f64, scale: f64) {
    if window.label() != LABEL {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE};
        let Ok(hwnd) = window.hwnd() else { return };
        let hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
        let area = AT.lock().ok().and_then(|a| *a);
        // The overlay's panel is up: it says everything itself, at the same edge.
        let (Some(area), false) = (area.filter(|_| height >= 1.0), crate::companion::is_up()) else {
            // SAFETY: hiding our own window.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            return;
        };
        let margin = (24.0 * scale.clamp(0.5, 4.0)).round() as i32;
        let (x, y, w, h) = place(area, width.round() as i32, height.round() as i32, margin);
        // SAFETY: our own window, shown where asked without taking the focus
        // from the game, above it. tao is never told it is shown: its own
        // show would activate it.
        unsafe { SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }
    #[cfg(not(windows))]
    let _ = (width, height, scale);
}

/// A notice was clicked: the overlay opens over the game on what it is about
/// (`tab_of`, `about`), as its key would open it.
#[tauri::command]
pub fn overlay_notice_open(app: AppHandle, tab: String, about: Option<String>) {
    use tauri::Emitter;
    let tab = match tab.as_str() {
        "chat" | "downloads" | "site" => tab,
        _ => "game".to_string(),
    };
    let about = about.filter(|a| !a.is_empty() && a.len() <= 200 && !a.chars().any(char::is_control));
    #[cfg(windows)]
    hide_now(&app);
    let _ = app.emit_to("main", "companion-tab", serde_json::json!({ "tab": tab, "about": about }));
    if tab == "site" {
        let handle = app.clone();
        crate::system::later(&app, move || crate::system::show_main(&handle));
    }
    #[cfg(windows)]
    if tab != "site" {
        let (target, game) = crate::screenshots::game_window_in_front().map_or((None, None), |(id, hwnd)| (Some(hwnd), Some(id)));
        if !crate::companion::is_up() {
            crate::companion::pressed(&app, target, game);
        }
    }
}

/// Do not disturb, on or off: from Settings, the overlay, or its key over a
/// game (then said in the game's corner, so the player sees it took). Kept in
/// the settings, and only changed here: saving the Settings page leaves it be.
#[tauri::command]
pub fn overlay_quiet_set(app: AppHandle, on: bool) -> Result<bool, String> {
    set_quiet(&app, Some(on), false)
}

/// The key was pressed over a game: the other way round, said in its corner.
pub fn toggle_quiet<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    crate::system::later(app, move || {
        if let Err(e) = set_quiet(&handle, None, true) {
            crate::logging::warn("overlay-notices", &e);
        }
    });
}

fn set_quiet<R: Runtime>(app: &AppHandle<R>, on: Option<bool>, say: bool) -> Result<bool, String> {
    use tauri::Emitter;
    let mut settings = crate::settings::load(app);
    let on = on.unwrap_or(!settings.overlay_notices.quiet);
    if settings.overlay_notices.quiet != on {
        settings.overlay_notices.quiet = on;
        crate::settings::write(app, &settings)?;
    }
    let _ = app.emit_to("main", "overlay-quiet", on);
    #[cfg(windows)]
    if say {
        if let Some((_, hwnd)) = crate::screenshots::game_window_in_front() {
            let words = quiet_words(&settings, on);
            draw(app, hwnd, OverlayNotice { kind: "quiet".into(), title: words.0, body: Some(words.1), ..Default::default() });
        }
    }
    #[cfg(not(windows))]
    let _ = say;
    Ok(on)
}

/// What the corner says when the key turns Do not disturb on or off, in the
/// player's language: the page gives the words (`overlay_quiet_words`), as
/// Rust has no messages of its own.
fn quiet_words(settings: &crate::settings::Settings, on: bool) -> (String, String) {
    let words = QUIET_WORDS.lock().ok().and_then(|w| w.clone()).unwrap_or_default();
    let key = settings.overlay_notices.quiet_key.clone();
    let pick = |i: usize, fallback: &str| words.get(i).cloned().filter(|w| !w.is_empty()).unwrap_or_else(|| fallback.to_string()).replace("{key}", &key);
    if on {
        (pick(0, "Do not disturb is on"), pick(1, "Nothing shows over your games but calls. {key} turns it off."))
    } else {
        (pick(2, "Do not disturb is off"), pick(3, "Notifications show over your games again."))
    }
}

/// The page's words for `quiet_words`: on title, on body, off title, off body.
static QUIET_WORDS: Mutex<Option<Vec<String>>> = Mutex::new(None);

#[tauri::command]
pub fn overlay_quiet_words(words: Vec<String>) {
    if let Ok(mut w) = QUIET_WORDS.lock() {
        *w = Some(words.into_iter().take(4).map(|s| s.chars().take(200).collect()).collect());
    }
}

/// Put the notices away now: the overlay's panel is opening over the same edge.
#[cfg(windows)]
pub fn hide_now<R: Runtime>(app: &AppHandle<R>) {
    use tauri::Manager;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    if let Some(Ok(hwnd)) = app.get_webview_window(LABEL).map(|w| w.hwnd()) {
        // SAFETY: hiding our own window.
        unsafe { ShowWindow(hwnd.0 as _, SW_HIDE) };
    }
}

#[cfg(not(windows))]
pub fn hide_now<R: Runtime>(_app: &AppHandle<R>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_and_each_kind_answers_for_itself() {
        let mut s = OverlayNotices::default();
        assert!(!s.allows("achievement"));
        s.on = true;
        assert!(s.allows("achievement") && s.allows("call") && s.allows("anything-new"));
        s.message = false;
        s.other = false;
        assert!(!s.allows("message"));
        assert!(!s.allows("anything-new"));
        assert!(s.allows("friendOnline"));
    }

    #[test]
    fn an_old_settings_file_reads_as_off() {
        let s: OverlayNotices = serde_json::from_str("{}").unwrap();
        assert_eq!(s, OverlayNotices::default());
        let s: OverlayNotices = serde_json::from_str(r#"{"on":true,"friendOnline":false}"#).unwrap();
        assert!(s.on && !s.friend_online && s.friend_playing && !s.sound);
    }

    #[test]
    fn a_click_opens_the_tab_the_notice_is_about() {
        assert_eq!(tab_of("message"), "chat");
        assert_eq!(tab_of("call"), "chat");
        assert_eq!(tab_of("download"), "downloads");
        assert_eq!(tab_of("achievement"), "game");
        assert_eq!(tab_of("anything"), "game");
        assert_eq!(tab_of("site"), "site");
        let s: OverlayNotices = serde_json::from_str("{}").unwrap();
        assert!(!s.quiet && s.quiet_key == QUIET_KEY);
    }

    #[test]
    fn notices_sit_in_the_games_bottom_right_corner() {
        // A full screen game on a 1920x1080 monitor at 100%.
        assert_eq!(place((0, 0, 1920, 1080), 360, 120, 24), (1920 - 24 - 360, 1080 - 24 - 120, 360, 120));
        // A windowed game on a second monitor left of the first.
        assert_eq!(place((-1800, 100, -200, 1000), 540, 90, 36), (-200 - 36 - 540, 1000 - 36 - 90, 540, 90));
        // A stack taller than the game is cut to it, never above its top.
        let (_, y, _, h) = place((0, 0, 800, 300), 360, 900, 24);
        assert_eq!((y, h), (24, 252));
    }

    #[test]
    fn a_window_is_kept_to_its_monitor() {
        assert_eq!(clip((-8, -8, 1928, 1088), (0, 0, 1920, 1080)), Some((0, 0, 1920, 1080)));
        assert_eq!(clip((1900, 0, 2900, 800), (0, 0, 1920, 1080)), None);
    }
}
