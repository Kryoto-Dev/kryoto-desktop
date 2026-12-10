//! The companion panel (Suggestion #134, owner 2026-12-04): Ctrl+Shift+Tab
//! over a game Kryoto started shows Kryoto's friends and chat as a narrow
//! panel on that game's monitor, above it, and the same key (or Esc, or "Back
//! to the game") puts everything back. Off by default (Settings > Running
//! games).
//!
//! It is the main window itself, not a new one: friends, chat and the
//! notices (achievements, messages) already live in its page, so the panel is
//! that page drawn compact (src/shell/Companion.tsx), held always on top at
//! the monitor's edge, and given back afterwards with the size, place and
//! state it had (hidden in the tray, minimized, maximized). Its size while it
//! is a panel is never saved as the player's (window_place.rs `hold`).
//!
//! Kryoto never draws inside a game: the panel is a window beside it, so it
//! shows over games in borderless or windowed mode and never over exclusive
//! fullscreen (Windows does not let any window there); the Settings line and
//! the panel's first notice say so. The key is heard by the screenshot key's
//! hook (screenshots/windows.rs), only while a Kryoto-started game runs.
//! Windows only for now: on Linux an always-on-top window over a game is up to
//! each window manager, and the key cannot be heard globally under Wayland.

// The key is heard on Windows only (screenshots/windows.rs); elsewhere the
// panel's code is there but nothing calls it.
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// How the main window was before the panel took it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Before {
    /// Restored physical `(x, y, width, height)` — only recorded when the
    /// window was neither minimized (Windows reports `(-32000, -32000, 0x0)`)
    /// nor maximized (Windows reports the maximized frame, which would corrupt
    /// the restored size when unmaximized later).
    pub restored: Option<(i32, i32, u32, u32)>,
    pub maximized: bool,
    pub minimized: bool,
    pub visible: bool,
    /// The game's window, to give the keyboard back to.
    pub game: Option<usize>,
}

static UP: AtomicBool = AtomicBool::new(false);
static BEFORE: Mutex<Option<Before>> = Mutex::new(None);
/// Generation counter so an older `put_back` delay thread can never clear
/// `window_place::hold` after a subsequent `show` / `put_back` cycle.
static HOLD_GEN: AtomicU64 = AtomicU64::new(0);

/// Build a `Before` snapshot, discarding bogus minimized/maximized rects.
/// Pure, for the tests.
pub fn capture_before(
    pos: (i32, i32),
    size: (u32, u32),
    maximized: bool,
    minimized: bool,
    visible: bool,
    game: Option<usize>,
) -> Before {
    let sane = !minimized && !maximized && size.0 >= 200 && size.1 >= 200;
    Before {
        restored: sane.then_some((pos.0, pos.1, size.0, size.1)),
        maximized,
        minimized,
        visible,
        game,
    }
}

/// The panel's width, in the page's pixels.
const WIDTH: f64 = 420.0;
/// Space kept from the monitor's edges, in the page's pixels.
const MARGIN: f64 = 16.0;

/// The panel is showing.
pub fn is_up() -> bool {
    UP.load(Ordering::SeqCst)
}

/// Where the panel goes in a monitor's work area (physical pixels): its right
/// edge, the work area's height less the margins. Pure, for the tests.
pub fn panel_rect(work: (i32, i32, i32, i32), scale: f64) -> (i32, i32, u32, u32) {
    let (left, top, right, bottom) = work;
    let margin = (MARGIN * scale).round() as i32;
    let width = ((WIDTH * scale).round() as i32).min((right - left - 2 * margin).max(200));
    let height = (bottom - top - 2 * margin).max(300);
    (right - margin - width, top + margin, width as u32, height as u32)
}

/// The key was pressed: over a game (`game`, its window) or with the panel up.
/// Called on the keyboard hook's thread: the work is posted, never done here.
pub fn pressed<R: Runtime>(app: &AppHandle<R>, game: Option<usize>) {
    let handle = app.clone();
    crate::system::later(app, move || {
        if is_up() {
            put_back(&handle);
        } else if game.is_some() {
            show(&handle, game);
        }
    });
}

/// No game runs any more: the window goes back to how it was.
pub fn game_ended<R: Runtime>(app: &AppHandle<R>) {
    if is_up() {
        let handle = app.clone();
        crate::system::later(app, move || put_back(&handle));
    }
}

/// Esc, or "Back to the game", in the panel.
#[tauri::command]
pub fn companion_back(app: AppHandle) {
    if is_up() {
        let handle = app.clone();
        crate::system::later(&app, move || put_back(&handle));
    }
}

/// Debug builds only: the key, pressed by a test (`game` stands for the
/// game's window). With `KRYOTO_DEV_COMPANION_WORK=left,top,right,bottom` the
/// panel goes to that area (off-screen, for a test nobody sees), and with
/// `KRYOTO_DEV_COMPANION_NOFOCUS` it never takes the keyboard.
#[tauri::command]
pub fn companion_test_press(app: AppHandle, game: Option<usize>) -> Result<(), String> {
    if !cfg!(debug_assertions) {
        return Err("Only in a debug build.".into());
    }
    pressed(&app, game.or(Some(0)));
    Ok(())
}

fn dev_work() -> Option<(i32, i32, i32, i32)> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let v: Vec<i32> = std::env::var("KRYOTO_DEV_COMPANION_WORK").ok()?.split(',').filter_map(|n| n.trim().parse().ok()).collect();
    (v.len() == 4).then(|| (v[0], v[1], v[2], v[3]))
}

/// Whether the panel is showing, for a page that loads while it is.
#[tauri::command]
pub fn companion_up() -> bool {
    is_up()
}

fn show<R: Runtime>(app: &AppHandle<R>, game: Option<usize>) {
    let Some(w) = app.get_window("main") else { return };
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.inner_size()) else { return };
    let before = capture_before(
        (pos.x, pos.y),
        (size.width, size.height),
        w.is_maximized().unwrap_or(false),
        w.is_minimized().unwrap_or(false),
        w.is_visible().unwrap_or(true),
        game,
    );
    let Some(work) = dev_work().or_else(|| game.and_then(work_area)) else { return };
    HOLD_GEN.fetch_add(1, Ordering::SeqCst);
    crate::window_place::hold(true);
    if let Ok(mut b) = BEFORE.lock() {
        *b = Some(before);
    }
    UP.store(true, Ordering::SeqCst);
    // Use the game's monitor scale (not the main window's monitor) so mixed-DPI
    // multi-monitor setups size the panel accurately on the game's screen.
    let cx = f64::from(work.0) + f64::from(work.2 - work.0) * 0.5;
    let cy = f64::from(work.1) + f64::from(work.3 - work.1) * 0.5;
    let scale = app
        .monitor_from_point(cx, cy)
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .or_else(|| w.scale_factor().ok())
        .unwrap_or(1.0);
    let (x, y, width, height) = panel_rect(work, scale);
    if before.minimized {
        let _ = w.unminimize();
    }
    if before.maximized {
        let _ = w.unmaximize();
    }
    let _ = w.emit_to("main", "companion", true);
    let _ = w.set_always_on_top(true);
    let _ = w.set_size(tauri::PhysicalSize::new(width, height));
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = w.show();
    crate::system::rest_views(&w, false);
    crate::system::mark_main_up(true);
    if !(cfg!(debug_assertions) && std::env::var_os("KRYOTO_DEV_COMPANION_NOFOCUS").is_some()) {
        let _ = w.set_focus();
    }
    crate::logging::info("companion", "the panel is up over the game");
}

fn put_back<R: Runtime>(app: &AppHandle<R>) {
    if !UP.swap(false, Ordering::SeqCst) {
        return;
    }
    let before = BEFORE.lock().ok().and_then(|mut b| b.take());
    let Some(w) = app.get_window("main") else {
        crate::window_place::hold(false);
        return;
    };
    let _ = w.emit_to("main", "companion", false);
    let _ = w.set_always_on_top(false);
    if let Some(b) = before {
        if let Some((x, y, width, height)) = b.restored {
            let _ = w.set_size(tauri::PhysicalSize::new(width, height));
            let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
        }
        if b.maximized {
            let _ = w.maximize();
        }
        if !b.visible {
            let _ = w.hide();
            crate::system::rest_views(&w, true);
            crate::system::mark_main_up(false);
        } else if b.minimized {
            let _ = w.minimize();
            crate::system::rest_views(&w, true);
            crate::system::mark_main_up(false);
        }
        if let Some(game) = b.game {
            to_front(game);
        }
    }
    // The moves above arrive as window events a moment later: only then is
    // the player's own placement followed again (guarded by HOLD_GEN so a
    // quick reopen/close never releases `hold` early).
    let generation = HOLD_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        if HOLD_GEN.load(Ordering::SeqCst) == generation && !is_up() {
            crate::window_place::hold(false);
        }
    });
    crate::logging::info("companion", "the panel gave the window back");
}

/// The work area (left, top, right, bottom) of the monitor a window is on.
#[cfg(windows)]
fn work_area(hwnd: usize) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    // SAFETY: plain queries about one window and its monitor, into a local of the size given.
    unsafe {
        let mon = MonitorFromWindow(hwnd as _, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if mon.is_null() || GetMonitorInfoW(mon, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        Some((r.left, r.top, r.right, r.bottom))
    }
}

#[cfg(not(windows))]
fn work_area(_hwnd: usize) -> Option<(i32, i32, i32, i32)> {
    None
}

/// The keyboard back to the game.
#[cfg(windows)]
fn to_front(hwnd: usize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};
    // SAFETY: a window handle the hook read from the window in front; checked
    // to still be a window before it is brought forward.
    unsafe {
        if IsWindow(hwnd as _) != 0 {
            SetForegroundWindow(hwnd as _);
        }
    }
}

#[cfg(not(windows))]
fn to_front(_hwnd: usize) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_sits_at_the_right_edge_of_the_games_monitor() {
        // A 1920x1080 monitor with a 48 px taskbar, at 100% and at 150%.
        assert_eq!(panel_rect((0, 0, 1920, 1032), 1.0), (1920 - 16 - 420, 16, 420, 1000));
        assert_eq!(panel_rect((0, 0, 1920, 1032), 1.5), (1920 - 24 - 630, 24, 630, 984));
        // A second monitor left of the first.
        assert_eq!(panel_rect((-2560, 0, 0, 1400), 1.0), (-16 - 420, 16, 420, 1368));
        // A tiny screen still gets a usable panel.
        let (_, _, w, h) = panel_rect((0, 0, 300, 200), 1.0);
        assert!(w >= 200 && h >= 300);
    }

    #[test]
    fn minimized_and_maximized_do_not_save_bogus_restored_bounds() {
        let min = capture_before((-32000, -32000), (0, 0), false, true, true, Some(42));
        assert_eq!(min.restored, None);
        assert!(min.minimized);
        let max = capture_before((-8, -8), (1920, 1080), true, false, true, Some(42));
        assert_eq!(max.restored, None);
        assert!(max.maximized);
        let norm = capture_before((100, 80), (1280, 800), false, false, true, Some(42));
        assert_eq!(norm.restored, Some((100, 80, 1280, 800)));
    }
}
