//! The Windows half of screenshots: the key, listened for with a low-level
//! keyboard hook only while a Kryoto-started game runs, and the picture of
//! the game's window.
//!
//! The hook decides on the spot, in a few milliseconds: the key (with exactly
//! its Ctrl, Alt and Shift) while the window in front belongs to a running
//! game's process tree. Then, and only then, the key does not reach the game
//! (nor its release, nor its repeats while held), and the capture thread
//! takes the picture. Every other key, and this key anywhere else, passes on
//! untouched. A game run as administrator is out of a normal program's reach
//! (Windows keeps its keys from lower programs), so there the key does nothing.

use super::{crop, mostly_black, parse_key, Hotkey, Stamp, Taken};
use crate::downloads::Notice;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, DIB_RGB_COLORS, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetAncestor, GetClientRect, GetForegroundWindow, GetMessageW, GetWindowRect, GetWindowThreadProcessId, IsIconic, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, GA_ROOT, HC_ACTION,
    KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// A press that becomes a picture: the game and the window in front.
struct Request {
    id: String,
    hwnd: usize,
}

/// How the hook reaches the running games (the `Running` state).
type Games = Box<dyn Fn() -> Vec<(String, u32)> + Send + Sync>;

static GAMES: OnceLock<Games> = OnceLock::new();
/// The key the hook listens for, packed (`pack`); 0 is none.
static KEY: AtomicU64 = AtomicU64::new(0);
/// The key is down and was taken: its repeats and release are taken too.
static HELD: AtomicBool = AtomicBool::new(false);
/// Where a press goes, while armed.
static WORK: Mutex<Option<Sender<Request>>> = Mutex::new(None);
/// The hook's thread, while armed.
static THREAD: Mutex<Option<u32>> = Mutex::new(None);
/// The companion panel's key is listened for too (Settings > Running games).
static COMPANION: AtomicBool = AtomicBool::new(false);
/// The companion key is down and was taken.
static COMPANION_HELD: AtomicBool = AtomicBool::new(false);
/// Do not disturb's key (overlay_notices.rs), packed; 0 while the overlay's
/// notices are off. Only taken over a game.
static QUIET: AtomicU64 = AtomicU64::new(0);
/// The Do not disturb key is down and was taken.
static QUIET_HELD: AtomicBool = AtomicBool::new(false);
/// Where a Do not disturb press goes, off the hook's thread.
static QUIET_TO: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// Ctrl+Shift+Tab: clashes with neither Steam's Shift+Tab nor the screenshot key.
pub const COMPANION_KEY: Hotkey = Hotkey { vk: 0x09, ctrl: true, alt: false, shift: true };
type CompanionPress = dyn Fn(Option<usize>, Option<String>) + Send + Sync;
/// Where a companion press goes (companion.rs), off the hook's thread:
/// `(foreground_hwnd, running_game_id)`.
static COMPANION_TO: OnceLock<Box<CompanionPress>> = OnceLock::new();
/// Games already told their picture came out black, this time round.
static TOLD: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// Snapshot of each running game's process tree, refreshed off the hook thread
/// so `WH_KEYBOARD_LL` never locks `Running` or calls `CreateToolhelp32Snapshot`
/// (which could exceed Windows' 300 ms `LowLevelHooksTimeout` and silently
/// evict the hook for the session).
static TREE_SNAP: RwLock<Vec<(String, HashSet<u32>)>> = RwLock::new(Vec::new());

fn refresh_trees() {
    let Some(games) = GAMES.get().map(|g| g()) else { return };
    if games.is_empty() {
        if let Ok(mut snap) = TREE_SNAP.write() {
            snap.clear();
        }
        return;
    }
    let roots: Vec<u32> = games.iter().map(|(_, p)| *p).collect();
    let trees = kryoto_repair::window_capture::process_trees(&roots);
    let next: Vec<(String, HashSet<u32>)> = games
        .into_iter()
        .zip(trees)
        .map(|((id, _), tree)| (id, tree.into_iter().collect()))
        .collect();
    if let Ok(mut snap) = TREE_SNAP.write() {
        *snap = next;
    }
}

fn pack(k: Hotkey) -> u64 {
    u64::from(k.vk) | u64::from(k.ctrl) << 32 | u64::from(k.alt) << 33 | u64::from(k.shift) << 34
}

fn unpack(v: u64) -> Hotkey {
    Hotkey { vk: (v & 0xFFFF_FFFF) as u32, ctrl: v >> 32 & 1 == 1, alt: v >> 33 & 1 == 1, shift: v >> 34 & 1 == 1 }
}

/// Listen for the key exactly while a Kryoto-started game runs.
pub fn sync(app: &AppHandle) {
    let handle = app.clone();
    let _ = GAMES.set(Box::new(move || {
        let Some(running) = handle.try_state::<crate::library::Running>() else { return Vec::new() };
        let Ok(map) = running.0.lock() else { return Vec::new() };
        map.iter().filter_map(|(id, s)| s.pid().map(|pid| (id.clone(), pid))).collect()
    }));
    let toggle = app.clone();
    let _ = COMPANION_TO.set(Box::new(move |target, game_id| crate::companion::pressed(&toggle, target, game_id)));
    let quiet = app.clone();
    let _ = QUIET_TO.set(Box::new(move || crate::overlay_notices::toggle_quiet(&quiet)));
    let any = GAMES.get().is_some_and(|g| !g().is_empty());
    let settings = crate::settings::load(app);
    let key = parse_key(&settings.screenshots.key).ok();
    // The overlay's key is listened for as long as it is on: it also opens over Kryoto itself.
    let companion = settings.companion;
    COMPANION.store(companion, Ordering::SeqCst);
    let quiet_key = (companion && settings.overlay_notices.on)
        .then(|| parse_key(&settings.overlay_notices.quiet_key).ok())
        .flatten()
        .filter(|k| Some(*k) != key && *k != COMPANION_KEY);
    QUIET.store(quiet_key.map(pack).unwrap_or(0), Ordering::SeqCst);
    if !any {
        crate::companion::game_ended(app);
    }
    let mut thread = THREAD.lock().unwrap_or_else(|e| e.into_inner());
    let need_hook = companion || (any && key.is_some());
    if need_hook {
        KEY.store(key.map(pack).unwrap_or(0), Ordering::SeqCst);
        refresh_trees();
        if thread.is_none() {
            *thread = arm(app);
        }
    } else {
        KEY.store(0, Ordering::SeqCst);
        if let Ok(mut snap) = TREE_SNAP.write() {
            snap.clear();
        }
        if let Some(id) = thread.take() {
            // SAFETY: a thread id this module started; WM_QUIT ends its loop.
            unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
            *WORK.lock().unwrap_or_else(|e| e.into_inner()) = None;
            crate::logging::info("screenshots", "the keys are free again");
        }
    }
}

/// Start the hook's thread first, then the capture thread only if the hook
/// succeeded (so a failed `SetWindowsHookExW` never leaks a worker thread).
fn arm(app: &AppHandle) -> Option<u32> {
    let (ready_tx, ready_rx) = channel::<Option<u32>>();
    std::thread::Builder::new()
        .name("screenshot-key".into())
        .spawn(move || {
            // SAFETY: plain Win32 calls on this thread's own message queue.
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                // The queue exists before anyone posts WM_QUIT to it.
                PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), std::ptr::null_mut(), 0);
                if hook.is_null() {
                    let _ = ready_tx.send(None);
                    return;
                }
                let _ = ready_tx.send(Some(GetCurrentThreadId()));
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                UnhookWindowsHookEx(hook);
                HELD.store(false, Ordering::SeqCst);
                COMPANION_HELD.store(false, Ordering::SeqCst);
            }
        })
        .ok()?;
    let id = ready_rx.recv().ok().flatten();
    let Some(id) = id else {
        crate::logging::warn("screenshots", "the screenshot key could not be listened for");
        return None;
    };
    let (tx, rx) = channel::<Request>();
    *WORK.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    *TOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(HashSet::new());
    let worker = app.clone();
    if std::thread::Builder::new()
        .name("screenshots".into())
        .spawn(move || {
            refresh_trees();
            loop {
                match rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(r) => take(&worker, r),
                    Err(RecvTimeoutError::Timeout) => refresh_trees(),
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .is_err()
    {
        unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
        *WORK.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return None;
    }
    crate::logging::info("screenshots", "listening for the screenshot and overlay keys");
    Some(id)
}

fn pressed(vk: u16) -> bool {
    // SAFETY: a plain query of the keyboard's state.
    unsafe { GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000 != 0 }
}

/// Kryoto's own window is the one in front.
fn kryoto_in_front() -> bool {
    // SAFETY: plain queries about the window in front.
    unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        !fg.is_null() && GetWindowThreadProcessId(fg, &mut pid) != 0 && pid == std::process::id()
    }
}

/// The running game whose window is in front, with that window.
/// Reads only the cached `TREE_SNAP` (non-blocking) so `WH_KEYBOARD_LL`
/// never stalls on a mutex or process-table snapshot.
fn game_in_front() -> Option<Request> {
    // SAFETY: plain queries about the window in front.
    let (root, pid) = unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return None;
        }
        let root = GetAncestor(fg, GA_ROOT);
        let root = if root.is_null() { fg } else { root };
        let mut pid = 0u32;
        GetWindowThreadProcessId(root, &mut pid);
        (root, pid)
    };
    let snap = TREE_SNAP.try_read().ok()?;
    let id = snap.iter().find(|(_, tree)| tree.contains(&pid)).map(|(id, _)| id.clone())?;
    Some(Request { id, hwnd: root as usize })
}

/// The running game whose window is in front, and that window, for a notice
/// drawn over it (overlay_notices.rs). Off the hook's thread, so a miss reads
/// the process trees again: a launcher can start the game's own process after
/// the last snapshot.
pub fn game_window_in_front() -> Option<(String, usize)> {
    if GAMES.get().is_none_or(|g| g().is_empty()) || kryoto_in_front() {
        return None;
    }
    if let Some(r) = game_in_front() {
        return Some((r.id, r.hwnd));
    }
    refresh_trees();
    game_in_front().map(|r| (r.id, r.hwnd))
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0 {
        // SAFETY: for HC_ACTION, Windows passes a KBDLLHOOKSTRUCT.
        let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
        if COMPANION.load(Ordering::SeqCst) && kb.vkCode == COMPANION_KEY.vk {
            let message = wparam as u32;
            if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                if COMPANION_HELD.load(Ordering::SeqCst) {
                    return 1;
                }
                let k = COMPANION_KEY;
                if pressed(VK_CONTROL) == k.ctrl && pressed(VK_MENU) == k.alt && pressed(VK_SHIFT) == k.shift {
                    // Only over the game, over Kryoto itself, or with the panel up.
                    // Everywhere else the key is not ours: it is "previous tab" in every browser.
                    let game = game_in_front();
                    if game.is_some() || crate::companion::is_up() || kryoto_in_front() {
                        if let Some(to) = COMPANION_TO.get() {
                            let (target, game_id) = game.map_or((None, None), |r| (Some(r.hwnd), Some(r.id)));
                            to(target, game_id);
                        }
                        COMPANION_HELD.store(true, Ordering::SeqCst);
                        return 1;
                    }
                }
            } else if (message == WM_KEYUP || message == WM_SYSKEYUP) && COMPANION_HELD.swap(false, Ordering::SeqCst) {
                return 1;
            }
        }
        let quiet = QUIET.load(Ordering::SeqCst);
        if quiet != 0 && kb.vkCode == unpack(quiet).vk {
            let k = unpack(quiet);
            let message = wparam as u32;
            if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                if QUIET_HELD.load(Ordering::SeqCst) {
                    return 1;
                }
                // Over a game only: anywhere else the key is not ours.
                if pressed(VK_CONTROL) == k.ctrl && pressed(VK_MENU) == k.alt && pressed(VK_SHIFT) == k.shift && game_in_front().is_some() {
                    if let Some(to) = QUIET_TO.get() {
                        to();
                    }
                    QUIET_HELD.store(true, Ordering::SeqCst);
                    return 1;
                }
            } else if (message == WM_KEYUP || message == WM_SYSKEYUP) && QUIET_HELD.swap(false, Ordering::SeqCst) {
                return 1;
            }
        }
        let key = KEY.load(Ordering::SeqCst);
        if key != 0 && kb.vkCode == unpack(key).vk {
            let k = unpack(key);
            let message = wparam as u32;
            if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
                if HELD.load(Ordering::SeqCst) {
                    return 1;
                }
                if pressed(VK_CONTROL) == k.ctrl && pressed(VK_MENU) == k.alt && pressed(VK_SHIFT) == k.shift {
                    if let Some(request) = game_in_front() {
                        let sent = WORK.lock().ok().and_then(|w| w.as_ref().map(|tx| tx.send(request).is_ok())).unwrap_or(false);
                        if sent {
                            HELD.store(true, Ordering::SeqCst);
                            return 1;
                        }
                    }
                }
            } else if (message == WM_KEYUP || message == WM_SYSKEYUP) && HELD.swap(false, Ordering::SeqCst) {
                return 1;
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

/* ── the picture ───────────────────────────────────────────────────── */

/// The window's client area inside its whole rectangle: (x, y, w, h).
fn client_area(hwnd: HWND) -> Option<(u32, u32, u32, u32)> {
    // SAFETY: plain queries about one window.
    unsafe {
        let (mut whole, mut client) = (RECT { left: 0, top: 0, right: 0, bottom: 0 }, RECT { left: 0, top: 0, right: 0, bottom: 0 });
        if GetWindowRect(hwnd, &mut whole) == 0 || GetClientRect(hwnd, &mut client) == 0 {
            return None;
        }
        let mut origin = POINT { x: 0, y: 0 };
        if ClientToScreen(hwnd, &mut origin) == 0 {
            return None;
        }
        let (x, y) = (origin.x - whole.left, origin.y - whole.top);
        (x >= 0 && y >= 0).then_some((x as u32, y as u32, client.right.max(0) as u32, client.bottom.max(0) as u32))
    }
}

/// What the screen shows on the monitor the window is on, while that window
/// is still the one in front. RGBA with its size.
fn monitor(hwnd: HWND) -> Option<(u32, u32, Vec<u8>)> {
    // SAFETY: GDI objects made here are freed here.
    unsafe {
        let front = |hwnd: HWND| {
            let fg = GetForegroundWindow();
            !fg.is_null() && GetAncestor(fg, GA_ROOT) == hwnd
        };
        if !front(hwnd) {
            return None;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if mon.is_null() || GetMonitorInfoW(mon, &mut info) == 0 {
            return None;
        }
        let r = info.rcMonitor;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if !(64..=16384).contains(&w) || !(64..=16384).contains(&h) {
            return None;
        }
        let screen = GetDC(std::ptr::null_mut());
        if screen.is_null() {
            return None;
        }
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let mut out = None;
        if !mem.is_null() && !bmp.is_null() {
            let old = SelectObject(mem, bmp);
            let copied = BitBlt(mem, 0, 0, w, h, screen, r.left, r.top, SRCCOPY | CAPTUREBLT) != 0;
            SelectObject(mem, old);
            if copied && front(hwnd) {
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
                let mut buf = vec![0u8; (w * h * 4) as usize];
                if GetDIBits(screen, bmp, 0, h as u32, buf.as_mut_ptr().cast(), &mut bmi, DIB_RGB_COLORS) == h {
                    for px in buf.as_chunks_mut::<4>().0.iter_mut() {
                        px.swap(0, 2);
                        px[3] = 255;
                    }
                    out = Some((w as u32, h as u32, buf));
                }
            }
        }
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        if !mem.is_null() {
            DeleteDC(mem);
        }
        ReleaseDC(std::ptr::null_mut(), screen);
        out
    }
}

/// The game's window, its client area only; else its monitor; never black.
fn picture(hwnd: usize) -> Option<(u32, u32, Vec<u8>)> {
    let h = hwnd as HWND;
    // SAFETY: a plain query about one window.
    if unsafe { IsIconic(h) } != 0 {
        return None;
    }
    let window = kryoto_repair::window_capture::capture_rgba(hwnd).and_then(|(w, ht, px)| match client_area(h) {
        Some((x, y, cw, ch)) if cw >= 64 && ch >= 64 => crop(w, ht, &px, x, y, cw, ch).or(Some((w, ht, px))),
        _ => Some((w, ht, px)),
    });
    window.filter(|(_, _, px)| !mostly_black(px)).or_else(|| monitor(h).filter(|(_, _, px)| !mostly_black(px)))
}

/// One press: the picture, saved, and the player told.
fn take(app: &AppHandle, r: Request) {
    let title = crate::library::load(app).ok().and_then(|g| g.iter().find(|g| g.id == r.id).cloned()).map(|g| g.title).unwrap_or_else(|| "Game".into());
    let Some((w, h, px)) = picture(r.hwnd) else {
        let first = TOLD.lock().ok().and_then(|mut t| t.as_mut().map(|t| t.insert(r.id.clone()))).unwrap_or(true);
        crate::logging::warn("screenshots", &format!("{}: nothing but black to save", r.id));
        let why = format!("{title} draws where Kryoto cannot take a picture, as games in exclusive full screen do. Switch it to borderless or windowed in its own settings, then press the key again.");
        let _ = app.emit_to("main", "screenshot-failed", serde_json::json!({ "id": r.id, "message": why }));
        if first {
            let _ = app.emit_to("main", "notify", Notice::new("No screenshot", &why, Some(r.id.clone())).sound("error"));
        }
        return;
    };
    match super::save(app, &r.id, &title, w, h, &px) {
        Ok(taken) => {
            crate::logging::info("screenshots", &format!("{}: saved {}x{}", r.id, w, h));
            told(app, &taken);
        }
        Err(why) => {
            crate::logging::warn("screenshots", &why);
            let _ = app.emit_to("main", "screenshot-failed", serde_json::json!({ "id": r.id, "message": why }));
            let _ = app.emit_to("main", "notify", Notice::new("Screenshot not saved", &why, Some(r.id.clone())).sound("error"));
        }
    }
}

/// A quiet word that it worked, the way every notice of the app's goes
/// (shell/Toasts.tsx): the system's corner notification while the game is in
/// front (Windows keeps it to itself during a full-screen game when the
/// player asked it to), else the window's toast and its sound when sounds are
/// on. The toast opens the game's page, where the picture is.
fn told(app: &AppHandle, taken: &Taken) {
    let _ = app.emit_to("main", "screenshot-taken", taken);
    let _ = app.emit_to("main", "notify", Notice::new("Screenshot saved", &taken.title, Some(taken.id.clone())).sound("screenshot"));
    // A supporter's goes to their account too (cloud.rs); quiet for everyone else.
    super::cloud::kick(app);
}

/// Now in this PC's time zone.
pub fn local_now() -> Option<Stamp> {
    use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let utc = super::civil(secs);
    let st = SYSTEMTIME { wYear: utc.year as u16, wMonth: utc.month as u16, wDayOfWeek: 0, wDay: utc.day as u16, wHour: utc.hour as u16, wMinute: utc.minute as u16, wSecond: utc.second as u16, wMilliseconds: 0 };
    // SAFETY: two SYSTEMTIMEs; a null zone means this PC's current one.
    let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
    (unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &st, &mut local) } != 0).then_some(Stamp {
        year: u32::from(local.wYear),
        month: u32::from(local.wMonth),
        day: u32::from(local.wDay),
        hour: u32::from(local.wHour),
        minute: u32::from(local.wMinute),
        second: u32::from(local.wSecond),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_survives_packing() {
        for k in ["F12", "Ctrl+Shift+S", "Alt+PrintScreen", "Ctrl+Alt+Shift+F1"] {
            let key = parse_key(k).unwrap();
            assert_eq!(unpack(pack(key)), key);
        }
    }

    #[test]
    fn local_time_is_a_real_date() {
        let now = local_now().unwrap();
        assert!(now.year >= 2026 && (1..=12).contains(&now.month) && (1..=31).contains(&now.day) && now.hour < 24);
    }

    /// A real window of this test's own, captured as the key would: client
    /// area only, not black. Opt in: it puts a window on the screen.
    #[test]
    #[ignore]
    fn a_window_in_front_is_captured() {
        // Run by hand with a stand-in game in front; see the screenshots note.
        let fg = unsafe { GetForegroundWindow() } as usize;
        let (w, h, px) = picture(fg).expect("a picture");
        assert!(w >= 64 && h >= 64 && !mostly_black(&px));
    }
}
