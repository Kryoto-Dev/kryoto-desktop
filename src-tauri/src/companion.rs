//! The Kryoto overlay (Suggestion #134): Ctrl+Shift+Tab over a game Kryoto
//! started shows Kryoto as a narrow always-on-top panel on that game's monitor,
//! and the same key (or Esc, or Close / Back to game) puts everything back. Off
//! by default (Settings > Running games). Without a game it opens from the logo
//! menu only: elsewhere the key belongs to the program in front (it is
//! "previous tab" in every browser).
//!
//! It is the main window itself, not a new one: friends, chat, library,
//! downloads, audio mixer, Big Picture launch and notices already live in its
//! page, so the panel is that page drawn compact (src/shell/Companion.tsx),
//! held always on top at the monitor's edge, and given back afterwards with
//! the size, place and state it had (hidden in the tray, minimized,
//! maximized). Its size while it is a panel is never saved as the player's
//! (window_place.rs `hold`).
//!
//! Kryoto never draws inside a game: the panel is a window beside it, so it
//! shows over games in borderless or windowed mode and never over exclusive
//! fullscreen (Windows does not let any window there); the Settings line and
//! the panel's first notice say so.

#![cfg_attr(not(windows), allow(dead_code))]

use serde::Serialize;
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
    /// The window that was in front before the overlay opened, to give focus back to.
    pub target: Option<usize>,
}

/// Snapshot emitted to the frontend whenever overlay state changes.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionState {
    pub up: bool,
    pub game_id: Option<String>,
}

static UP: AtomicBool = AtomicBool::new(false);
static BEFORE: Mutex<Option<Before>> = Mutex::new(None);
static ACTIVE_GAME: Mutex<Option<String>> = Mutex::new(None);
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
    target: Option<usize>,
) -> Before {
    let sane = !minimized && !maximized && size.0 >= 200 && size.1 >= 200;
    Before {
        restored: sane.then_some((pos.0, pos.1, size.0, size.1)),
        maximized,
        minimized,
        visible,
        target,
    }
}

/// The panel's width, in the page's pixels.
const WIDTH: f64 = 460.0;
/// Space kept from the monitor's edges, in the page's pixels.
const MARGIN: f64 = 16.0;

/// The panel is showing.
pub fn is_up() -> bool {
    UP.load(Ordering::SeqCst)
}

fn current_state() -> CompanionState {
    CompanionState {
        up: is_up(),
        game_id: ACTIVE_GAME.lock().ok().and_then(|g| g.clone()),
    }
}

fn emit_state<R: Runtime>(w: &tauri::Window<R>) {
    let st = current_state();
    let _ = w.emit_to("main", "companion", st.up);
    let _ = w.emit_to("main", "companion-state", st);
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

/// The key was pressed: over a game, or with the panel up.
/// Called on the keyboard hook's thread: the work is posted, never done here.
pub fn pressed<R: Runtime>(app: &AppHandle<R>, target: Option<usize>, game_id: Option<String>) {
    let handle = app.clone();
    crate::system::later(app, move || {
        if is_up() {
            put_back(&handle, false);
        } else {
            show(&handle, target, game_id);
        }
    });
}

/// No game runs any more: keep the overlay open if the user is using it,
/// just clear the active game context.
pub fn game_ended<R: Runtime>(app: &AppHandle<R>) {
    if let Ok(mut g) = ACTIVE_GAME.lock() {
        *g = None;
    }
    if is_up() {
        if let Some(w) = app.get_window("main") {
            emit_state(&w);
        }
    }
}

/// Esc, or "Back to the game" / "Close", in the panel.
#[tauri::command]
pub fn companion_back(app: AppHandle) {
    if is_up() {
        let handle = app.clone();
        crate::system::later(&app, move || put_back(&handle, false));
    }
}

/// Leave overlay mode and expand into the full Kryoto window (used when
/// launching Big Picture, opening Settings, or switching to full app).
#[tauri::command]
pub fn companion_expand(app: AppHandle) {
    if is_up() {
        let handle = app.clone();
        crate::system::later(&app, move || put_back(&handle, true));
    }
}

/// Toggle the overlay from inside the UI (TitleBar, Tray, etc.).
#[tauri::command]
pub fn companion_toggle(app: AppHandle) {
    let handle = app.clone();
    crate::system::later(&app, move || {
        if is_up() {
            put_back(&handle, false);
        } else {
            let fg = current_foreground_non_self(&handle);
            show(&handle, fg, None);
        }
    });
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
    pressed(&app, game.or(Some(0)), None);
    Ok(())
}

fn dev_work() -> Option<(i32, i32, i32, i32)> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let v: Vec<i32> = std::env::var("KRYOTO_DEV_COMPANION_WORK")
        .ok()?
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    (v.len() == 4).then(|| (v[0], v[1], v[2], v[3]))
}

/// Whether the panel is showing, for a page that loads while it is.
#[tauri::command]
pub fn companion_up() -> bool {
    is_up()
}

/// Full overlay state (up + active game id if opened over a game).
#[tauri::command]
pub fn companion_state() -> CompanionState {
    current_state()
}

fn show<R: Runtime>(app: &AppHandle<R>, target: Option<usize>, game_id: Option<String>) {
    let Some(w) = app.get_window("main") else { return };
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.inner_size()) else { return };
    let target = filter_out_self(&w, target);
    let before = capture_before(
        (pos.x, pos.y),
        (size.width, size.height),
        w.is_maximized().unwrap_or(false),
        w.is_minimized().unwrap_or(false),
        w.is_visible().unwrap_or(true),
        target,
    );
    let Some(work) = dev_work()
        .or_else(|| target.and_then(work_area))
        .or_else(cursor_work_area)
        .or_else(|| window_work_area(&w))
    else {
        return;
    };
    HOLD_GEN.fetch_add(1, Ordering::SeqCst);
    crate::window_place::hold(true);
    if let Ok(mut b) = BEFORE.lock() {
        *b = Some(before);
    }
    if let Ok(mut g) = ACTIVE_GAME.lock() {
        *g = game_id;
    }
    UP.store(true, Ordering::SeqCst);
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
    emit_state(&w);
    // Notices drawn over the game sit at the same edge; the panel says it all.
    crate::overlay_notices::hide_now(app);
    let _ = w.set_always_on_top(true);
    let _ = w.set_size(tauri::PhysicalSize::new(width, height));
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = w.show();
    crate::system::rest_views(&w, false);
    crate::system::mark_main_up(true);
    if !(cfg!(debug_assertions) && std::env::var_os("KRYOTO_DEV_COMPANION_NOFOCUS").is_some()) {
        let _ = w.set_focus();
    }
    crate::logging::info("companion", "the overlay is up");
}

fn put_back<R: Runtime>(app: &AppHandle<R>, keep_open: bool) {
    if !UP.swap(false, Ordering::SeqCst) {
        return;
    }
    if let Ok(mut g) = ACTIVE_GAME.lock() {
        *g = None;
    }
    let before = BEFORE.lock().ok().and_then(|mut b| b.take());
    let Some(w) = app.get_window("main") else {
        crate::window_place::hold(false);
        return;
    };
    emit_state(&w);
    let _ = w.set_always_on_top(false);
    if let Some(b) = before {
        if let Some((x, y, width, height)) = b.restored {
            let _ = w.set_size(tauri::PhysicalSize::new(width, height));
            let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
        }
        if b.maximized {
            let _ = w.maximize();
        }
        if keep_open {
            let _ = w.show();
            let _ = w.set_focus();
            crate::system::rest_views(&w, false);
            crate::system::mark_main_up(true);
        } else {
            if !b.visible {
                let _ = w.hide();
                crate::system::rest_views(&w, true);
                crate::system::mark_main_up(false);
            } else if b.minimized {
                let _ = w.minimize();
                crate::system::rest_views(&w, true);
                crate::system::mark_main_up(false);
            }
            if let Some(target) = b.target {
                to_front(target);
            }
        }
    }
    let generation = HOLD_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        if HOLD_GEN.load(Ordering::SeqCst) == generation && !is_up() {
            crate::window_place::hold(false);
        }
    });
    crate::logging::info("companion", if keep_open { "the overlay expanded into the main window" } else { "the overlay gave the window back" });
}

fn filter_out_self<R: Runtime>(w: &tauri::Window<R>, target: Option<usize>) -> Option<usize> {
    let hwnd = target?;
    #[cfg(windows)]
    {
        if let Ok(self_hwnd) = w.hwnd() {
            if self_hwnd.0 as usize == hwnd {
                return None;
            }
        }
    }
    let _ = w;
    Some(hwnd)
}

#[cfg(windows)]
fn current_foreground_non_self<R: Runtime>(app: &AppHandle<R>) -> Option<usize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, GA_ROOT};
    let fg = unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return None;
        }
        let root = GetAncestor(fg, GA_ROOT);
        if root.is_null() { fg } else { root }
    };
    let w = app.get_window("main")?;
    filter_out_self(&w, Some(fg as usize))
}

#[cfg(not(windows))]
fn current_foreground_non_self<R: Runtime>(_app: &AppHandle<R>) -> Option<usize> {
    None
}

/// The work area (left, top, right, bottom) of the monitor a window is on.
#[cfg(windows)]
fn work_area(hwnd: usize) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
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

/// The work area of the monitor currently containing the mouse cursor.
#[cfg(windows)]
fn cursor_work_area() -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        let _ = GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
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
fn cursor_work_area() -> Option<(i32, i32, i32, i32)> {
    None
}

fn window_work_area<R: Runtime>(w: &tauri::Window<R>) -> Option<(i32, i32, i32, i32)> {
    let mon = w.current_monitor().ok().flatten()?;
    let pos = mon.position();
    let size = mon.size();
    Some((pos.x, pos.y, pos.x + size.width as i32, pos.y + size.height as i32))
}

/// Give the keyboard focus back to the window that was in front before the overlay opened.
#[cfg(windows)]
fn to_front(hwnd: usize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};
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
        assert_eq!(panel_rect((0, 0, 1920, 1032), 1.0), (1920 - 16 - 460, 16, 460, 1000));
        assert_eq!(panel_rect((0, 0, 1920, 1032), 1.5), (1920 - 24 - 690, 24, 690, 984));
        // A second monitor left of the first.
        assert_eq!(panel_rect((-2560, 0, 0, 1400), 1.0), (-16 - 460, 16, 460, 1368));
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
