//! The main window as the player left it, across starts and updates.
//!
//! **Placement.** Where the client window was and how big, and whether it was
//! maximized, kept in `window.json` in the app's data folder. Written here,
//! from the window's own move and resize events, so it is there however the
//! app ended (an update's installer ends it with `exit(0)`, which a page's
//! `localStorage` write did not survive). Only while the client is on screen
//! (`window_saving`): the splash and sign-in boxes are not the player's size.
//! Before 0.4.2 only the size was kept, by the page, and never whether the
//! window was maximized: the app always opened restored and centred.
//!
//! **After an update.** The updater restarts the app with the arguments the
//! running copy had (tauri-plugin-updater passes them to the NSIS installer's
//! `/ARGS`, and `relaunch` on Linux reuses them). A copy started at sign-in has
//! `--tray`, so the copy after the update stayed in the tray, even when the
//! player had just pressed Update now in the open window. `update_restart_prepare`
//! notes, just before the update installs, whether the window is on screen and
//! which page it shows (`relaunch.json`); the next start reads it once
//! (`take_relaunch`). Updating from a copy that predates the note: a start
//! with `--tray` whose version differs from the one that ran last is the
//! restart after an update, never a sign-in start, so it shows the window too.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, WindowEvent};

const PLACE_FILE: &str = "window.json";
const RELAUNCH_FILE: &str = "relaunch.json";
const VERSION_FILE: &str = "last-version";
/// A note older than this is from an update that never restarted.
const RELAUNCH_FRESH_SECS: u64 = 15 * 60;

/// Where the client window was. `x`/`y`: its outer top-left in physical
/// pixels (one space across every monitor); `width`/`height`: its inner size
/// in logical pixels, so it keeps its size on a monitor with another scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

/// What the copy before an update said about its window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Relaunch {
    pub at: u64,
    pub show: bool,
    #[serde(default)]
    pub view: Option<String>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/* ── After an update ─────────────────────────────────────── */

/// The view the page showed before the update, for the shell to open again.
static RESTORE_VIEW: Mutex<Option<String>> = Mutex::new(None);

/// Read once at start, before anything shows: the note from the copy before
/// an update, removed so it counts for this one start only.
pub fn take_relaunch(dir: &Path) -> Option<Relaunch> {
    let file = dir.join(RELAUNCH_FILE);
    let text = std::fs::read_to_string(&file).ok()?;
    let _ = std::fs::remove_file(&file);
    let note: Relaunch = serde_json::from_str(&text).ok()?;
    fresh(&note, now()).then_some(note)
}

fn fresh(note: &Relaunch, now: u64) -> bool {
    note.at <= now + 60 && now.saturating_sub(note.at) <= RELAUNCH_FRESH_SECS
}

/// The version that ran here last, and this one noted for next time.
pub fn swap_version(dir: &Path, current: &str) -> Option<String> {
    let file = dir.join(VERSION_FILE);
    let before = std::fs::read_to_string(&file).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if before.as_deref() != Some(current) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(&file, current);
    }
    before
}

/// Whether this start stays in the tray. `asked_tray`: `--tray` was given and
/// the start is not one the player asked for (display_env::to_tray).
/// `relaunch`: the note from the copy before an update. `version_changed`:
/// the version that ran last is another one.
pub fn stays_in_tray(asked_tray: bool, relaunch: Option<&Relaunch>, version_changed: bool) -> bool {
    if !asked_tray {
        return false;
    }
    match relaunch {
        // The window was open when the update ran: it is open again.
        Some(note) => !note.show,
        // An update from a copy without the note: the start with `--tray`
        // right after it is the updater's, not the sign-in's.
        None => !version_changed,
    }
}

pub fn remember_view(view: Option<String>) {
    if let Ok(mut v) = RESTORE_VIEW.lock() {
        *v = view.filter(|v| !v.is_empty() && v.len() <= 4096);
    }
}

/// Just before an update installs: note the window and the page it shows.
#[tauri::command]
pub fn update_restart_prepare(app: AppHandle, view: Option<String>) -> Result<(), String> {
    let show = app
        .get_window("main")
        .map(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
        .unwrap_or(true);
    let note = Relaunch { at: now(), show, view: view.filter(|v| v.len() <= 4096) };
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(RELAUNCH_FILE), serde_json::to_vec(&note).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    // Saved now too: the installer ends this copy before a debounced write.
    save_now(&app);
    crate::logging::info("update", &format!("restarting for an update; the window comes back {}", if show { "open" } else { "in the tray" }));
    Ok(())
}

/// The page the copy before an update showed, once.
#[tauri::command]
pub fn relaunch_view() -> Option<String> {
    RESTORE_VIEW.lock().ok().and_then(|mut v| v.take())
}

/* ── Placement ───────────────────────────────────────────── */

/// The client is on screen: its moves and resizes are the player's.
static SAVING: AtomicBool = AtomicBool::new(false);
/// The last placement seen, written a moment after the moves stop.
static PENDING: Mutex<Option<Placement>> = Mutex::new(None);
/// Disk was read once into `PENDING`, so `Moved`/`Resized` never hit disk again.
static LOADED: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// One debouncer thread is already waiting for the moves to stop.
static DEBOUNCING: AtomicBool = AtomicBool::new(false);

fn place_file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join(PLACE_FILE))
}

pub fn read(file: &Path) -> Option<Placement> {
    let p: Placement = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    sane(&p).then_some(p)
}

fn sane(p: &Placement) -> bool {
    p.width.is_finite() && p.height.is_finite() && p.width >= 200.0 && p.height >= 200.0 && p.width <= 20_000.0 && p.height <= 20_000.0
}

/// The placement the window is in now, keeping the last restored bounds
/// while it is maximized (Windows reports a maximized window's frame there).
/// None while minimized, full screen or hidden: nothing to keep then.
pub fn next_placement(last: Option<Placement>, visible: bool, minimized: bool, fullscreen: bool, maximized: bool, bounds: Option<(i32, i32, f64, f64)>) -> Option<Placement> {
    if !visible || minimized || fullscreen {
        return None;
    }
    if maximized {
        // Never restored before: the client's own size, on this monitor.
        let before = last.or_else(|| bounds.map(|(x, y, _, _)| Placement { x, y, width: 1280.0, height: 800.0, maximized: false }))?;
        return Some(Placement { maximized: true, ..before });
    }
    let (x, y, width, height) = bounds?;
    let p = Placement { x, y, width, height, maximized: false };
    sane(&p).then_some(p)
}

fn current<R: Runtime>(window: &tauri::Window<R>) -> Option<Placement> {
    let last = if LOADED.load(Ordering::SeqCst) {
        PENDING.lock().ok().and_then(|p| *p)
    } else {
        LOADED.store(true, Ordering::SeqCst);
        let disk = place_file(window.app_handle()).and_then(|f| read(&f));
        if let Ok(mut pending) = PENDING.lock() {
            if pending.is_none() {
                *pending = disk;
            }
            *pending
        } else {
            disk
        }
    };
    let maximized = window.is_maximized().unwrap_or(false);
    let bounds = (|| {
        let scale = window.scale_factor().ok()?;
        let pos = window.outer_position().ok()?;
        let size = window.inner_size().ok()?.to_logical::<f64>(scale);
        Some((pos.x, pos.y, size.width, size.height))
    })();
    next_placement(
        last,
        window.is_visible().unwrap_or(false),
        window.is_minimized().unwrap_or(false),
        window.is_fullscreen().unwrap_or(false),
        maximized,
        bounds,
    )
}

/// From the main window's events (lib.rs): a move or a resize of the client.
/// While the companion panel holds the main window (companion.rs), its size
/// and place are the panel's, not the player's: nothing is saved.
static HELD: AtomicBool = AtomicBool::new(false);

pub fn hold(on: bool) {
    HELD.store(on, Ordering::SeqCst);
}

/// From just before the window goes full screen until it is back as it was
/// (src/lib/window.ts). A maximized window is restored on the way in, which
/// would be kept as the player's choice: an update installed overnight, under
/// the screensaver, started Kryoto in a small window again.
static FILLING: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn window_filling(app: AppHandle, on: bool) {
    FILLING.store(on, Ordering::SeqCst);
    if !on {
        if let Some(w) = app.get_window("main") {
            on_main_window_event(&w, &WindowEvent::Moved(Default::default()));
        }
    }
}

pub fn on_main_window_event<R: Runtime>(window: &tauri::Window<R>, event: &WindowEvent) {
    if !SAVING.load(Ordering::SeqCst) || HELD.load(Ordering::SeqCst) || FILLING.load(Ordering::SeqCst) || !matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_)) {
        return;
    }
    let Some(p) = current(window) else { return };
    if let Ok(mut pending) = PENDING.lock() {
        if *pending == Some(p) {
            return;
        }
        *pending = Some(p);
    }
    // One debouncer thread waits for the moves to stop, instead of spawning a
    // new OS thread on every pixel of a drag or resize.
    GENERATION.fetch_add(1, Ordering::SeqCst);
    if !DEBOUNCING.swap(true, Ordering::SeqCst) {
        let app = window.app_handle().clone();
        let _ = std::thread::Builder::new().name("window-place".into()).spawn(move || {
            loop {
                let seen = GENERATION.load(Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(700));
                if GENERATION.load(Ordering::SeqCst) == seen {
                    write_pending(&app);
                    DEBOUNCING.store(false, Ordering::SeqCst);
                    // Another move may have landed right before DEBOUNCING cleared.
                    if GENERATION.load(Ordering::SeqCst) != seen && !DEBOUNCING.swap(true, Ordering::SeqCst) {
                        continue;
                    }
                    break;
                }
            }
        });
    }
}

fn write_pending<R: Runtime>(app: &AppHandle<R>) {
    let (Some(p), Some(file)) = (PENDING.lock().ok().and_then(|p| *p), place_file(app)) else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_vec(&p) {
        let _ = std::fs::write(&file, text);
    }
}

/// Write what is pending right away (an update or a quit is coming).
pub fn save_now<R: Runtime>(app: &AppHandle<R>) {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    write_pending(app);
}

/// The client's last placement, for the page to put the window back (src/lib/window.ts).
#[tauri::command]
pub fn window_saved_get(app: AppHandle) -> Option<Placement> {
    place_file(&app).and_then(|f| read(&f))
}

/// The client is on screen (true) or gave way to the sign-in box (false).
#[tauri::command]
pub fn window_saving(app: AppHandle, on: bool) {
    if !on {
        save_now(&app);
    }
    SAVING.store(on, Ordering::SeqCst);
    if on {
        // The page starts afresh: nothing it had going is still on its way back.
        FILLING.store(false, Ordering::SeqCst);
        if let Some(w) = app.get_window("main") {
            on_main_window_event(&w, &WindowEvent::Moved(Default::default()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_from_the_open_window_comes_back_open() {
        let open = Relaunch { at: 0, show: true, view: None };
        let hidden = Relaunch { at: 0, show: false, view: None };
        // Started at sign-in with --tray, updated from the open window.
        assert!(!stays_in_tray(true, Some(&open), false));
        // Updated while in the tray: back to the tray.
        assert!(stays_in_tray(true, Some(&hidden), false));
        // A plain start at sign-in.
        assert!(stays_in_tray(true, None, false));
        // From a copy before the note: --tray right after a new version is the updater's.
        assert!(!stays_in_tray(true, None, true));
        // Without --tray the window always shows.
        assert!(!stays_in_tray(false, Some(&hidden), true));
    }

    #[test]
    fn a_note_counts_only_soon_after_it_was_written() {
        let note = |at| Relaunch { at, show: true, view: None };
        assert!(fresh(&note(1000), 1000 + 30));
        assert!(fresh(&note(1000), 1000 + RELAUNCH_FRESH_SECS));
        assert!(!fresh(&note(1000), 1000 + RELAUNCH_FRESH_SECS + 1));
        assert!(!fresh(&note(5000), 1000));
    }

    #[test]
    fn a_note_is_read_once() {
        let dir = std::env::temp_dir().join(format!("kryoto-relaunch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(RELAUNCH_FILE), serde_json::to_vec(&Relaunch { at: now(), show: true, view: Some("{\"kind\":\"home\"}".into()) }).unwrap()).unwrap();
        let first = take_relaunch(&dir).unwrap();
        assert!(first.show);
        assert_eq!(first.view.as_deref(), Some("{\"kind\":\"home\"}"));
        assert!(take_relaunch(&dir).is_none());
        assert_eq!(swap_version(&dir, "0.4.2"), None);
        assert_eq!(swap_version(&dir, "0.4.2").as_deref(), Some("0.4.2"));
        assert_eq!(swap_version(&dir, "0.4.3").as_deref(), Some("0.4.2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn maximized_keeps_the_size_it_had_before() {
        let restored = next_placement(None, true, false, false, false, Some((100, 80, 1280.0, 800.0))).unwrap();
        assert_eq!(restored, Placement { x: 100, y: 80, width: 1280.0, height: 800.0, maximized: false });
        let maxed = next_placement(Some(restored), true, false, false, true, Some((-8, -8, 1920.0, 1032.0))).unwrap();
        assert_eq!(maxed, Placement { maximized: true, ..restored });
        // Maximized before it was ever restored: the client's size, on that monitor.
        let first = next_placement(None, true, false, false, true, Some((2552, -8, 2560.0, 1392.0))).unwrap();
        assert_eq!(first, Placement { x: 2552, y: -8, width: 1280.0, height: 800.0, maximized: true });
        // Minimized, hidden in the tray or full screen: nothing changes.
        assert_eq!(next_placement(Some(maxed), true, true, false, false, Some((-32000, -32000, 160.0, 28.0))), None);
        assert_eq!(next_placement(Some(maxed), false, false, false, false, Some((0, 0, 900.0, 600.0))), None);
        assert_eq!(next_placement(Some(maxed), true, false, true, false, Some((0, 0, 1920.0, 1080.0))), None);
        // A size nobody could use is not kept.
        assert_eq!(next_placement(None, true, false, false, false, Some((0, 0, 50.0, 40.0))), None);
    }

    #[test]
    fn debounce_keeps_a_single_worker_across_rapid_bumps() {
        // Rapid generation bumps while DEBOUNCING is held must never allow a
        // second worker to claim the flag.
        DEBOUNCING.store(true, Ordering::SeqCst);
        let start = GENERATION.load(Ordering::SeqCst);
        let mut spawned = 0;
        for _ in 0..50 {
            GENERATION.fetch_add(1, Ordering::SeqCst);
            if !DEBOUNCING.swap(true, Ordering::SeqCst) {
                spawned += 1;
            }
        }
        assert_eq!(spawned, 0);
        assert_eq!(GENERATION.load(Ordering::SeqCst), start + 50);
        DEBOUNCING.store(false, Ordering::SeqCst);
    }
}
