//! The client's life on the desktop: one copy running at a time, the tray icon,
//! closing to the tray, and starting with the computer.

use serde::Serialize;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;
// The tray's menu, built only where the tray delivers clicks to it (see build_tray).
#[cfg(not(windows))]
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, WindowEvent,
};
#[cfg(windows)]
use tauri::{window::Color, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

/* ── One copy at a time ───────────────────────────────────── */

/// Debug builds use their own port, so a development copy runs beside an
/// installed one instead of handing over to it.
/// Kryoto Desktop Preview has its own as well (src/channel.rs).
const INSTANCE_PORT: u16 = if cfg!(debug_assertions) { 47_632 } else if crate::channel::PREVIEW { 47_633 } else { 47_631 };

/// The port, which a debug build can move with `KRYOTO_INSTANCE_PORT` so two
/// development copies (two sessions testing at once) never hand links or
/// "come to the front" to each other. A release build always uses its own.
fn instance_port() -> u16 {
    if cfg!(debug_assertions) {
        if let Some(p) = std::env::var("KRYOTO_INSTANCE_PORT").ok().and_then(|v| v.parse().ok()) {
            return p;
        }
    }
    INSTANCE_PORT
}
const HELLO: &str = "kryoto-desktop show";
const ANSWER: &str = "kryoto-desktop ok";
/// A later start with `--safe-graphics` (KB-0377). Not `HELLO` and more: a
/// copy that runs reads anything after `HELLO ` as a link.
const SAFE_HELLO: &str = "kryoto-desktop safe-graphics";

/// What a later copy asks of the running one.
#[derive(Debug, PartialEq, Eq)]
enum Ask {
    Show,
    Link(String),
    SafeGraphics,
}

/// A link wins over `--safe-graphics`: with `KRYOTO_SAFE_GRAPHICS` set for
/// good, every game shortcut and browser link carries both, and the copy that
/// runs already draws on the CPU.
fn hello_line(link: Option<String>, safe: bool) -> String {
    match (link, safe) {
        (Some(link), _) => format!("{HELLO} {link}"),
        (None, true) => SAFE_HELLO.to_string(),
        (None, false) => HELLO.to_string(),
    }
}

fn read_hello(line: &str) -> Option<Ask> {
    let line = line.trim();
    if line == SAFE_HELLO {
        return Some(Ask::SafeGraphics);
    }
    match line.strip_prefix(HELLO)? {
        "" => Some(Ask::Show),
        rest if rest.starts_with(' ') => Some(Ask::Link(rest.trim().to_string())),
        _ => None,
    }
}

/// Take the instance port, or - when a Kryoto is already running - ask it to
/// come to the front and say so. Anything else on the port that does not
/// answer like a Kryoto is ignored, and this copy runs without the guard.
pub enum Instance {
    First(TcpListener),
    AlreadyRunning,
    Unguarded,
}

pub fn claim_instance() -> Instance {
    // A copy started by the one before it to replace it (display_env.rs restarts
    // with hardware rendering off): that one is quitting, so wait for its port
    // rather than hand over to it and end with no window at all.
    if crate::display_env::relaunched().is_some() {
        for _ in 0..50 {
            if let Ok(l) = TcpListener::bind(("127.0.0.1", instance_port())) {
                return Instance::First(l);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    match TcpListener::bind(("127.0.0.1", instance_port())) {
        Ok(l) => Instance::First(l),
        Err(_) => {
            // A `kryoto://` link this copy was started for rides on the same
            // line, so the running copy opens it (see links.rs). So does
            // `--safe-graphics`, which this copy cannot act on itself: without
            // it the player got the same black window back, and no word why.
            // Not from a copy the app started, whose old one is quitting.
            let args: Vec<String> = std::env::args().collect();
            let safe = cfg!(target_os = "linux")
                && crate::display_env::relaunched().is_none()
                && crate::display_env::env_mode(&args, None, crate::display_env::safe_var().map(str::to_string)).is_some();
            hand_over(instance_port(), &hello_line(crate::links::from_args(), safe))
        }
    }
}

/// Say `hello` to the copy on `port`. One from before `SAFE_HELLO` hangs up
/// on it without a word: asked to come to the front instead, as it was
/// before, rather than a second copy starting beside it.
fn hand_over(port: u16, hello: &str) -> Instance {
    let mut answer = say(port, hello);
    if hello == SAFE_HELLO && answer.as_deref() == Some("") {
        answer = say(port, HELLO);
    }
    match answer {
        Some(line) if line.trim() == ANSWER => Instance::AlreadyRunning,
        _ => Instance::Unguarded,
    }
}

/// The running copy's answer to `hello`: empty when it hung up without one.
fn say(port: u16, hello: &str) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(600)).ok()?;
    // A slow while: the first copy takes the port at once, but only answers
    // once it has started, and on a hard disk that takes seconds. Giving up
    // early started a second copy beside it.
    let _ = s.set_read_timeout(Some(Duration::from_secs(6)));
    writeln!(s, "{hello}").ok()?;
    let mut line = String::new();
    BufReader::new(&s).read_line(&mut line).ok()?;
    Some(line)
}

/// Answer later copies: bring the window back, and open the link one carried.
pub fn serve_instance<R: Runtime>(app: AppHandle<R>, listener: TcpListener) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
            let mut line = String::new();
            let mut reader = BufReader::new(&stream);
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let Some(ask) = read_hello(&line) else { continue };
            let mut w = &stream;
            let _ = writeln!(w, "{ANSWER}");
            match ask {
                Ask::Link(url) => {
                    let app = app.clone();
                    later(&app.clone(), move || crate::links::deliver(&app, &url));
                }
                Ask::Show => {
                    let app = app.clone();
                    later(&app.clone(), move || show_main(&app));
                }
                Ask::SafeGraphics => safe_graphics(&app),
            }
        }
    });
}

/// `--safe-graphics` given to a later start: on the main thread, as the
/// tray's "Start in compatible graphics" is.
fn safe_graphics<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "linux")]
    {
        let handle = app.clone();
        if app.run_on_main_thread(move || crate::display_env::restart_safe(&handle)).is_ok() {
            return;
        }
    }
    show_main(app);
}

/// Run `f` on the event loop after the event being handled now, never inside
/// it (KB-0370, KB-0419). Window work done inside a window, tray or menu
/// event (hide, show, focus, a web view's visibility, making a window) runs
/// Windows' message loop, which hands tao its next event while this one is
/// still being handled: "either event handler is re-entrant" and the app
/// is gone. `run_on_main_thread` from the main thread runs at once, so it is
/// asked from one persistent worker thread, which posts each task strictly
/// FIFO to the loop without spawning a thread per event.
pub fn later<R: Runtime>(app: &AppHandle<R>, f: impl FnOnce() + Send + 'static) {
    static WORKER: OnceLock<mpsc::Sender<Box<dyn FnOnce() + Send>>> = OnceLock::new();
    let tx = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let _ = std::thread::Builder::new().name("ui-later".into()).spawn(move || {
            while let Ok(task) = rx.recv() {
                task();
            }
        });
        tx
    });
    let app = app.clone();
    let _ = tx.send(Box::new(move || {
        if EXITING.load(Ordering::SeqCst) {
            return;
        }
        // The loop is gone when the app is quitting: nothing left to do.
        let _ = app.run_on_main_thread(f);
    }));
}

/// Whether the main window currently has focus, tracked from its own events
/// so background tasks (chat notifications, calls) never block on a sync
/// event-loop query that can panic on close (KB-0419).
static MAIN_FOCUSED: AtomicBool = AtomicBool::new(false);
/// Whether the main window is currently visible and not minimized.
static MAIN_UP: AtomicBool = AtomicBool::new(false);

pub fn main_focused() -> bool {
    MAIN_FOCUSED.load(Ordering::Relaxed)
}

pub fn main_up() -> bool {
    MAIN_UP.load(Ordering::Relaxed)
}

pub fn mark_main_up(up: bool) {
    MAIN_UP.store(up, Ordering::Relaxed);
}

/// Safely read a webview's URL from any thread without panicking if the event
/// loop is closing (KB-0419).
pub fn view_url<R: Runtime>(view: &tauri::Webview<R>) -> Option<url::Url> {
    if EXITING.load(Ordering::SeqCst) {
        return None;
    }
    crate::logging::quietly(|| view.url().ok()).flatten()
}

pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if EXITING.load(Ordering::SeqCst) {
        return;
    }
    if let Some(w) = app.get_window("main") {
        let _ = crate::logging::quietly(|| {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            rest_views(&w, false);
        });
        MAIN_UP.store(true, Ordering::Relaxed);
    }
}

/* ── Views at rest while nobody can see them ──────────────── */

/// The views put to rest, by label: only these wake again, so a Store the
/// shell had hidden (the Library is open) stays hidden.
#[cfg(windows)]
static RESTING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A minimized window, or one closed to the tray, kept drawing its pages in
/// WebView2: kryo.to's moving covers ran at full speed with nobody looking,
/// and loud fans were the result. A browser hides a minimized window's tabs;
/// this does the same, telling each view that was showing that it is not, so
/// Chromium stops drawing it and the page reads `document.hidden`.
#[cfg(windows)]
pub fn rest_views<R: Runtime>(window: &tauri::Window<R>, rest: bool) {
    if rest {
        if RESTING.lock().is_ok_and(|r| !r.is_empty()) {
            return;
        }
        for view in window.webviews() {
            let label = view.label().to_string();
            let _ = view.with_webview(move |w| unsafe {
                let controller = w.controller();
                let mut visible = windows::core::BOOL(0);
                // A view hidden already (the Store behind the Library) is not
                // ours to wake later.
                if controller.IsVisible(&mut visible).is_ok() && visible.as_bool() && controller.SetIsVisible(false).is_ok() {
                    if let Ok(mut resting) = RESTING.lock() {
                        resting.push(label);
                    }
                }
            });
        }
    } else {
        COVERED.store(false, Ordering::Relaxed);
        let labels = RESTING.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default();
        for view in window.webviews().into_iter().filter(|v| labels.iter().any(|l| l == v.label())) {
            let _ = view.with_webview(|w| unsafe {
                let _ = w.controller().SetIsVisible(true);
            });
        }
    }
}

#[cfg(not(windows))]
pub fn rest_views<R: Runtime>(_window: &tauri::Window<R>, _rest: bool) {}

/// Alt on its own opens a window's menu, and this window has none to show:
/// Windows still waited in it, unseen, and the app stood still until the next
/// click or Esc. tao taps Alt itself to bring the window to the front, so the
/// overlay's key froze the app on its second press. Alt+Space still works.
/// Call on the window's own thread.
#[cfg(windows)]
pub fn no_alt_menu<R: Runtime>(window: &tauri::Window<R>) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_SYSCOMMAND;

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _id: usize, _data: usize) -> LRESULT {
        if msg == WM_SYSCOMMAND && opens_bare_menu(w, l) {
            return 0;
        }
        DefSubclassProc(hwnd, msg, w, l)
    }

    if let Ok(hwnd) = window.hwnd() {
        // SAFETY: a live window of this thread, and a procedure that lives as long as the app.
        unsafe { SetWindowSubclass(hwnd.0 as _, Some(proc), 0x4B59_414D, 0) };
    }
}

#[cfg(not(windows))]
pub fn no_alt_menu<R: Runtime>(_window: &tauri::Window<R>) {}

/// The window menu asked for by Alt (or F10) alone: no letter comes with it,
/// where Alt+Space brings the space.
#[cfg(windows)]
fn opens_bare_menu(command: usize, key: isize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::SC_KEYMENU;
    // The last four bits are Windows' own.
    command & 0xFFF0 == SC_KEYMENU as usize && key == 0
}

/// The views are at rest because other windows cover the whole window.
#[cfg(windows)]
static COVERED: AtomicBool = AtomicBool::new(false);

/// A window left open behind others (a game in front, a maximized browser)
/// kept drawing: WebView2 does not notice that nobody can see it, so the
/// page still reads `visible` and kryo.to's moving covers in the Store kept
/// the graphics card busy (KB-0469: 7-9% here, 25.6% on a player's PC).
/// While the window is not the one in use, this looks every 1.5 s whether
/// any of it can be seen, and rests the views as minimizing does until it
/// can. Started with the main window, for the app's life.
#[cfg(windows)]
pub fn watch_cover<R: Runtime>(window: &tauri::Window<R>) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let Ok(hwnd) = window.hwnd() else {
        STARTED.store(false, Ordering::SeqCst);
        return;
    };
    let main = hwnd.0 as isize;
    let w = window.clone();
    let _ = std::thread::Builder::new().name("cover-watch".into()).spawn(move || loop {
        std::thread::sleep(Duration::from_millis(1500));
        if EXITING.load(Ordering::SeqCst) {
            return;
        }
        // In use, minimized or in the tray: focus, resize and close rest and
        // wake the views themselves.
        if MAIN_FOCUSED.load(Ordering::Relaxed) || !MAIN_UP.load(Ordering::Relaxed) {
            continue;
        }
        let covered = cover::fully_covered(main);
        if covered != COVERED.load(Ordering::Relaxed) {
            COVERED.store(covered, Ordering::Relaxed);
            crate::logging::info("window", if covered { "covered by other windows: views at rest" } else { "seen again: views wake" });
            let w2 = w.clone();
            later(w.app_handle(), move || rest_views(&w2, covered));
        }
    });
}

#[cfg(windows)]
mod cover {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows_sys::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, EnumDisplayMonitors, HDC, HMONITOR, HRGN, NULLREGION, RGN_AND, RGN_DIFF, RGN_OR};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetLayeredWindowAttributes, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE, GW_HWNDPREV,
        LWA_ALPHA, LWA_COLORKEY, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    /// The window's frame as drawn, without the invisible resize border.
    unsafe fn bounds(w: HWND) -> Option<RECT> {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let drawn = DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&mut r as *mut RECT).cast(), std::mem::size_of::<RECT>() as u32) == 0;
        (drawn || GetWindowRect(w, &mut r) != 0).then_some(r)
    }

    /// Whether `w` hides what is under it: shown, not on another virtual
    /// desktop, not see-through or click-through, not one of Kryoto's own.
    unsafe fn hides(w: HWND, own: u32) -> bool {
        if IsWindowVisible(w) == 0 || IsIconic(w) != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(w, DWMWA_CLOAKED as u32, (&mut cloaked as *mut u32).cast(), 4) == 0 && cloaked != 0 {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        if pid == own {
            return false;
        }
        let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TRANSPARENT != 0 {
            return false;
        }
        if ex & WS_EX_LAYERED != 0 {
            // Only a layered window with one opaque alpha hides; per-pixel
            // alpha (UpdateLayeredWindow) answers nothing here and may be clear.
            let (mut key, mut alpha, mut flags) = (0u32, 0u8, 0u32);
            if GetLayeredWindowAttributes(w, &mut key, &mut alpha, &mut flags) == 0 || flags & LWA_COLORKEY != 0 || (flags & LWA_ALPHA != 0 && alpha != 255) {
                return false;
            }
        }
        true
    }

    /// Adds one screen to the region `data` points at (EnumDisplayMonitors).
    unsafe extern "system" fn add_screen(_: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> BOOL {
        let r = &*r;
        let one = CreateRectRgn(r.left, r.top, r.right, r.bottom);
        let all = *(data as *const HRGN);
        CombineRgn(all, all, one, RGN_OR);
        DeleteObject(one);
        1
    }

    /// Whether no part of the window can be seen: every piece of it that is
    /// on a screen lies under windows above it. When unsure, it is seen.
    pub fn fully_covered(main: isize) -> bool {
        let main = main as HWND;
        // SAFETY: plain Win32 queries on window handles (a handle gone in the
        // meantime only fails the call); each region made here is deleted.
        unsafe {
            let Some(r) = bounds(main) else { return false };
            // The screens themselves, not the box around them: a part of the
            // window beside a smaller screen is on none.
            let screen = CreateRectRgn(0, 0, 0, 0);
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(add_screen), &screen as *const HRGN as LPARAM);
            let seen: HRGN = CreateRectRgn(r.left, r.top, r.right, r.bottom);
            let mut left_over = CombineRgn(seen, seen, screen, RGN_AND);
            DeleteObject(screen);
            let own = std::process::id();
            let mut w = GetWindow(main, GW_HWNDPREV);
            let mut steps = 0;
            while !w.is_null() && left_over != NULLREGION && steps < 4096 {
                if hides(w, own) {
                    if let Some(b) = bounds(w) {
                        let above = CreateRectRgn(b.left, b.top, b.right, b.bottom);
                        left_over = CombineRgn(seen, seen, above, RGN_DIFF);
                        DeleteObject(above);
                    }
                }
                w = GetWindow(w, GW_HWNDPREV);
                steps += 1;
            }
            DeleteObject(seen);
            left_over == NULLREGION
        }
    }
}

/* ── Tray, and closing to it ──────────────────────────────── */

/// Set once the shell is past sign-in. Before that, closing the window quits:
/// hiding a sign-in screen in the tray would only look like it failed to close.
pub static SHELL_READY: AtomicBool = AtomicBool::new(false);

/// Whether the tray icon exists. Without one (a Linux desktop with no tray),
/// closing must quit: a hidden window with no icon to bring it back is lost.
pub static TRAY_OK: AtomicBool = AtomicBool::new(false);
pub const TRAY_PANEL_LABEL: &str = "tray";

#[tauri::command]
pub fn shell_ready(ready: bool) {
    SHELL_READY.store(ready, Ordering::SeqCst);
}

/// A system notification (the corner pop-up and the notification centre).
///
/// Sent from here and not through the notification plugin on purpose: that
/// plugin swaps `window.Notification` for its own in every frame of every web
/// view, the Store's pages and Cloudflare's challenge frame included, and
/// Turnstile reads a replaced browser API as a tampered browser. Downloads then
/// failed with "Could not verify this browser".
///
/// `kind` says what it is about (overlay_notices.rs `allows`) and `sound`
/// which of Kryoto's sounds goes with it: with the overlay's notices on, one
/// over the game in front is drawn by Kryoto instead, and the system's toast
/// and its sound are not sent.
#[tauri::command(async)]
pub fn os_notify(app: AppHandle, title: String, body: Option<String>, kind: Option<String>, sound: Option<String>, about: Option<String>) {
    notify_system(&app, title, body, kind.as_deref().unwrap_or("other"), sound, about);
}

/// `os_notify` for the native side. True when Kryoto drew it over the game in
/// front (overlay_notices.rs) rather than the system: a caller that would also
/// bring its window up (a call ringing) leaves the game in front then. `about`:
/// what a click on that notice opens (`OverlayNotice::about`).
pub fn notify_system<R: Runtime>(app: &AppHandle<R>, title: String, body: Option<String>, kind: &str, sound: Option<String>, about: Option<String>) -> bool {
    let body = body.filter(|b| !b.trim().is_empty());
    let notice = crate::overlay_notices::OverlayNotice { kind: kind.to_string(), title: title.clone(), body: body.clone(), sound, open: None, about };
    if crate::overlay_notices::take(app, notice) {
        return true;
    }
    system_toast(app, &title, body.as_deref());
    false
}

/// The system's toast, never drawn over a game (`notify_system` asks the
/// overlay first). Also where a notice goes that the overlay could not draw.
pub fn system_toast<R: Runtime>(app: &AppHandle<R>, title: &str, body: Option<&str>) {
    let app = app.clone();
    let mut note = notify_rust::Notification::new();
    note.summary(title);
    if let Some(body) = body {
        note.body(body);
    }
    note.auto_icon();
    // Windows files a toast under the installed app's ID; a build run from
    // `target/` has no shortcut carrying that ID, so it leaves the default.
    #[cfg(windows)]
    if !cfg!(debug_assertions) {
        note.app_id(&app.config().identifier);
    }
    let fallback = crate::downloads::Notice::new(title, body.unwrap_or(""), None);
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = note.show() {
            // Windows without its notification platform (a stripped install,
            // notifications turned off for the app) or a Linux desktop with no
            // notification service: the app's own toast says it instead. This
            // PC's log keeps the reason; it is not a fault to report.
            crate::logging::warn("notify", &format!("{e}; shown in the app instead"));
            let _ = tauri::Emitter::emit_to(&app, "main", "notify-fallback", fallback);
        }
    });
}

/// A file or folder picker is open. One at a time on Windows, where the
/// picker holds the whole window while it is up: a second press (one that got
/// through while it opened behind Kryoto, KB-0020) says where it is instead of
/// stacking another out of sight.
#[cfg(windows)]
static PICKING: AtomicBool = AtomicBool::new(false);

/// Holds `PICKING` for one picker and lets go however it ends: picked,
/// cancelled, closed, failed or panicked.
#[cfg(windows)]
struct PickerOpen;

#[cfg(windows)]
impl PickerOpen {
    fn take() -> Result<Self, String> {
        PICKING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| PickerOpen)
            .map_err(|_| "Another file window is still open. It may be behind Kryoto: press Alt+Tab to find it, then pick a file or cancel.".to_string())
    }
}

#[cfg(windows)]
impl Drop for PickerOpen {
    fn drop(&mut self) {
        PICKING.store(false, Ordering::SeqCst);
    }
}

/// The system's file or folder picker, over the main window. Our own for the
/// same reason as `os_notify`: the dialog plugin also swaps `alert` and
/// `confirm` in every frame of the Store.
///
/// Every way it ends answers the page: a path, or null for Cancel (and for
/// the window's own close button). Add a game's Browse, Find the .exe and
/// Choose picture opened once and then never again (KB-0020, firesync), which
/// is what a first answer that never arrives looks like: Choose picture stays
/// busy waiting for it. On Windows the dialog now runs start to end on a
/// thread of its own with rfd's plain blocking call, not rfd's future driven
/// from the main thread: that future can lose its wake-up when the dialog ends
/// while it is first checked (a dialog that fails to show ends at once), and
/// then nothing answers.
#[tauri::command]
pub async fn pick_path(
    window: tauri::Window,
    title: Option<String>,
    directory: bool,
    default_path: Option<String>,
    extensions: Option<Vec<String>>,
    filter_name: Option<String>,
) -> Result<Option<String>, String> {
    #[cfg(windows)]
    let open = PickerOpen::take()?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let parent = window.clone();
    let directory_ok = default_path.filter(|p| std::path::Path::new(p).is_dir());
    #[cfg(windows)]
    {
        std::thread::Builder::new()
            .name("file picker".into())
            .spawn(move || {
                let _open = open;
                let mut dialog = rfd::FileDialog::new().set_parent(&parent).set_can_create_directories(true);
                if let Some(title) = title {
                    dialog = dialog.set_title(title);
                }
                if let Some(dir) = directory_ok {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(ext) = extensions.filter(|e| !e.is_empty()) {
                    let ext: Vec<&str> = ext.iter().map(String::as_str).collect();
                    dialog = dialog.add_filter(filter_name.as_deref().unwrap_or("Games"), &ext);
                }
                let picked = if directory { dialog.pick_folder() } else { dialog.pick_file() };
                let _ = tx.send(picked.map(|p| p.display().to_string()));
            })
            .map_err(|e| format!("The file window could not open: {e}"))?;
    }
    // Linux: made and answered on Tauri's own GTK thread, the desktop's
    // portal first, never rfd's second GTK loop (KB-0042, linux_pick.rs).
    #[cfg(target_os = "linux")]
    {
        let ask = crate::linux_pick::Ask {
            title: title.unwrap_or_else(|| if directory { "Choose a folder".into() } else { "Choose a file".into() }),
            directory,
            folder: directory_ok,
            extensions: extensions.unwrap_or_default(),
            filter_name: filter_name.unwrap_or_else(|| "Games".into()),
        };
        window
            .run_on_main_thread(move || {
                let gtk_parent = parent.gtk_window().ok().map(gtk::prelude::Cast::upcast::<gtk::Window>);
                crate::linux_pick::open(gtk_parent, ask, tx);
            })
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        // Built on the main thread (GTK insists), awaited off it.
        window
            .run_on_main_thread(move || {
                let mut dialog = rfd::AsyncFileDialog::new().set_parent(&parent).set_can_create_directories(true);
                if let Some(title) = title {
                    dialog = dialog.set_title(title);
                }
                if let Some(dir) = directory_ok {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(ext) = extensions.filter(|e| !e.is_empty()) {
                    let ext: Vec<&str> = ext.iter().map(String::as_str).collect();
                    dialog = dialog.add_filter(filter_name.as_deref().unwrap_or("Games"), &ext);
                }
                type Picked = std::pin::Pin<Box<dyn std::future::Future<Output = Option<rfd::FileHandle>> + Send>>;
                let picked: Picked = if directory { Box::pin(dialog.pick_folder()) } else { Box::pin(dialog.pick_file()) };
                std::thread::spawn(move || {
                    let path = tauri::async_runtime::block_on(picked).map(|h| h.path().display().to_string());
                    let _ = tx.send(path);
                });
            })
            .map_err(|e| e.to_string())?;
    }
    rx.await.map_err(|_| "The file window closed unexpectedly. Try again.".to_string())
}

#[tauri::command]
pub fn app_exit(app: AppHandle) {
    quit(&app);
}

/// Every way out: friends stop seeing this PC online at once, rather than when
/// its last beat runs out.
/// The app is on its way out: nothing waits on the event loop any more.
pub static EXITING: AtomicBool = AtomicBool::new(false);

/// The kryo.to session a test of the whole app is signed in with (kdn_full.rs):
/// the mock runtime has no Store view to read one from.
#[cfg(test)]
pub(crate) static TEST_SESSION: Mutex<Option<String>> = Mutex::new(None);

/// The Store's cookies for `url`, from any thread. Tauri asks the event loop
/// and unwraps its answer, which panicked ("RecvError", KB-0419) when the
/// player closed Kryoto while a download, chat or the phone asked: after the
/// close nothing is asked, and a panic during it is caught.
pub fn store_cookies<R: Runtime>(app: &AppHandle<R>, url: url::Url) -> Option<Vec<tauri::webview::Cookie<'static>>> {
    if EXITING.load(Ordering::SeqCst) {
        return None;
    }
    #[cfg(test)]
    if let Some(token) = TEST_SESSION.lock().ok().and_then(|t| t.clone()) {
        return Some(vec![tauri::webview::Cookie::new("kryo_session", token)]);
    }
    let view = app.get_webview(crate::STORE)?;
    crate::logging::quietly(move || view.cookies_for_url(url).ok()).flatten()
}

fn quit<R: Runtime>(app: &AppHandle<R>) {
    EXITING.store(true, Ordering::SeqCst);
    // Sharing stops with the app, and the router forgets its port.
    crate::nodes::share::stop_on_exit();
    crate::presence::disconnect(app);
    // A move in the last moment before quitting is not lost.
    crate::window_place::save_now(app);
    crate::logging::info("app", "exit");
    app.exit(0);
}

/// The tray's indicator library. The tray crate panics when it finds none, which
/// stopped the app at start on a Linux without it, so look first.
#[cfg(target_os = "linux")]
fn indicator_library_present() -> bool {
    [c"libayatana-appindicator3.so.1", c"libappindicator3.so.1", c"libayatana-appindicator3.so", c"libappindicator3.so"]
        .iter()
        .any(|name| !unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY) }.is_null())
}

/// The tray panel's size, in logical pixels. Tall enough for the header, the
/// four ways in, three recent covers and Exit in either design: at 430 Shelf's
/// panel ran to 497 and Classic's to 467, so Exit sat under a scrollbar.
#[cfg(windows)]
const TRAY_PANEL: (f64, f64) = (336.0, 500.0);

/// Open the tray panel beside the pointer that opened it, kept inside the
/// screen's work area whatever the scale and wherever the taskbar is.
/// Windows only: elsewhere the tray opens its native menu.
/// Runs on the main thread (scheduled via `later`), never blocking a
/// background thread on event-loop queries that panic during exit (KB-0419).
#[cfg(windows)]
pub fn show_tray_panel<R: Runtime>(app: &AppHandle<R>, position: tauri::PhysicalPosition<f64>) {
    if EXITING.load(Ordering::SeqCst) {
        return;
    }
    let (panel_width, panel_height) = TRAY_PANEL;
    let monitor = crate::logging::quietly(|| {
        app.monitor_from_point(position.x, position.y).ok().flatten().or_else(|| app.primary_monitor().ok().flatten())
    })
    .flatten();
    let scale = monitor.as_ref().map_or(1.0, |m| m.scale_factor());
    let (w, h) = ((panel_width * scale).round() as i32, (panel_height * scale).round() as i32);
    let gap = (10.0 * scale).round() as i32;
    let (px, py) = (position.x.round() as i32, position.y.round() as i32);
    let (x, y) = match monitor {
        Some(m) => {
            let area = m.work_area();
            let (left, top) = (area.position.x, area.position.y);
            let (right, bottom) = (left + area.size.width as i32, top + area.size.height as i32);
            // Above the pointer when the taskbar is at the bottom, below it otherwise.
            let y = if py - gap - h >= top { py - gap - h } else { py + gap };
            ((px - w).clamp(left, (right - w).max(left)), y.clamp(top, (bottom - h).max(top)))
        }
        None => (px - w, py - gap - h),
    };
    let panel = match app.get_webview_window(TRAY_PANEL_LABEL) {
        Some(panel) => panel,
        None => match crate::logging::quietly(|| {
            WebviewWindowBuilder::new(app, TRAY_PANEL_LABEL, WebviewUrl::default())
                .title("Kryoto")
                .inner_size(panel_width, panel_height)
                .resizable(false)
                .decorations(false)
                .transparent(true)
                .background_color(Color(0, 0, 0, 0))
                .shadow(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible(false)
                .build()
        }) {
            Some(Ok(panel)) => panel,
            Some(Err(error)) => {
                crate::logging::error("tray", &format!("tray panel: {error}"));
                return;
            }
            None => return,
        },
    };
    let _ = crate::logging::quietly(|| {
        let _ = panel.set_position(PhysicalPosition::new(x, y));
        let _ = panel.show();
        let _ = panel.set_focus();
    });
}

#[tauri::command]
pub fn tray_action(app: AppHandle, action: String) -> Result<(), String> {
    if action == "exit" {
        // The same way out as the tray menu's Exit Kryoto.
        let a = app.clone();
        later(&app, move || quit(&a));
        return Ok(());
    }
    if action == "close" || action == "hide-pet" {
        let a = app.clone();
        later(&app, move || {
            // From the tray, which opens when nothing else can be clicked (KB-0369).
            if action == "hide-pet" {
                crate::pet::hide(&a);
            }
            if let Some(panel) = a.get_webview_window(TRAY_PANEL_LABEL) {
                let _ = panel.hide();
            }
        });
        return Ok(());
    }
    // After this call (`later`, KB-0370): bringing the window up runs
    // Windows' message loop.
    let a = app.clone();
    later(&app, move || {
        show_main(&a);
        if let Some(panel) = a.get_webview_window(TRAY_PANEL_LABEL) {
            let _ = panel.hide();
        }
    });
    if action != "open" {
        app.emit_to("main", "tray-go", action).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn build_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    #[cfg(target_os = "linux")]
    if !indicator_library_present() {
        crate::logging::info("tray", "no appindicator library on this system, so no tray icon");
        return Ok(());
    }
    // The panel's menu, where the tray opens it: on Linux a click on the icon
    // itself is not delivered, so this is the only way in. Windows opens the
    // panel on either button, so it builds no menu.
    #[cfg(not(windows))]
    let menu = {
        let open = MenuItem::with_id(app, "tray-open", "Open Kryoto", true, None::<&str>)?;
        let store = MenuItem::with_id(app, "tray-store", "Store", true, None::<&str>)?;
        let library = MenuItem::with_id(app, "tray-library", "Library", true, None::<&str>)?;
        let downloads = MenuItem::with_id(app, "tray-downloads", "Downloads", true, None::<&str>)?;
        let settings = MenuItem::with_id(app, "tray-settings", "Settings", true, None::<&str>)?;
        let sep = PredefinedMenuItem::separator(app)?;
        // For when the window cannot be used: the pet in the way (KB-0369),
        // or a window that stays black on NVIDIA (KB-0377).
        let hide_pet = MenuItem::with_id(app, "tray-hide-pet", "Hide the pet", true, None::<&str>)?;
        let safe = MenuItem::with_id(app, "tray-safe-graphics", "Start in compatible graphics", true, None::<&str>)?;
        let sep_safe = PredefinedMenuItem::separator(app)?;
        let exit = MenuItem::with_id(app, "tray-exit", "Exit Kryoto", true, None::<&str>)?;
        let sep_top = PredefinedMenuItem::separator(app)?;
        Menu::with_items(app, &[&open, &sep_top, &store, &library, &downloads, &settings, &sep, &hide_pet, &safe, &sep_safe, &exit])?
    };
    let mut builder = TrayIconBuilder::with_id("kryoto")
        // The channel keeps the name right in a dev or Preview build (channel.rs).
        .tooltip(crate::channel::APP_NAME)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            crate::logging::step("menu pick");
            let id = event.id().as_ref();
            // Every menu's clicks arrive here, the pet's right-click menu
            // included: only the tray's own items bring Kryoto up.
            if !id.starts_with("tray-") {
                return;
            }
            if id == "tray-exit" {
                let app = app.clone();
                later(&app.clone(), move || quit(&app));
                return;
            }
            if id == "tray-hide-pet" {
                let app = app.clone();
                later(&app.clone(), move || crate::pet::hide(&app));
                return;
            }
            #[cfg(target_os = "linux")]
            if id == "tray-safe-graphics" {
                crate::display_env::restart_compatible(app);
                return;
            }
            let (app, id) = (app.clone(), id.to_string());
            later(&app.clone(), move || {
                show_main(&app);
                if id != "tray-open" {
                    let _ = app.emit_to("main", "tray-go", id.trim_start_matches("tray-"));
                }
            });
        })
        .on_tray_icon_event(|tray, event| {
            #[cfg(windows)]
            if let TrayIconEvent::Click {
                button: MouseButton::Left | MouseButton::Right,
                button_state: MouseButtonState::Up,
                position,
                ..
            } = event {
                crate::logging::step("tray click");
                // After the tray's event (`later`, KB-0370, KB-0419): making
                // the panel's web view runs Windows' message loop.
                let app = tray.app_handle().clone();
                later(&app.clone(), move || show_tray_panel(&app, position));
            }
            #[cfg(not(windows))]
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                let app = tray.app_handle().clone();
                later(&app.clone(), move || show_main(&app));
            }
        });
    #[cfg(not(windows))]
    {
        builder = builder.menu(&menu);
    }
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    TRAY_OK.store(true, Ordering::SeqCst);
    Ok(())
}

/// The unread count the tooltip last said.
static UNREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The tray icon's tooltip: the app, unread chat messages, and whether this
/// PC is sharing with other players (nodes/share.rs).
pub fn refresh_tray_tip<R: Runtime>(app: &AppHandle<R>) {
    let Some(tray) = app.tray_by_id("kryoto") else { return };
    let base = crate::channel::APP_NAME;
    let mut tip = match UNREAD.load(Ordering::SeqCst) {
        0 => base.to_string(),
        1 => format!("{base} - 1 unread message"),
        n => format!("{base} - {n} unread messages"),
    };
    if crate::nodes::share::sharing() {
        tip.push_str(" - sharing with other players");
    }
    let _ = tray.set_tooltip(Some(tip));
}

/// Unread chat messages, on the tray icon's tooltip and (Windows) as a dot on
/// the taskbar button; elsewhere as the dock/launcher badge where supported.
pub fn set_unread_badge<R: Runtime>(app: &AppHandle<R>, unread: u32) {
    UNREAD.store(unread, Ordering::SeqCst);
    refresh_tray_tip(app);
    // `get_window`: the main window holds several views, and
    // `get_webview_window` finds none for it.
    let Some(window) = app.get_window("main") else { return };
    #[cfg(windows)]
    {
        // Only when the dot comes or goes. Every icon made here stays until the
        // app closes, so making one per chat event ran the process out of window
        // handles after hours open, and then no window could open at all.
        static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if SHOWN.swap(unread > 0, Ordering::SeqCst) != (unread > 0) {
            let _ = window.set_overlay_icon((unread > 0).then(unread_dot));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window.set_badge_count((unread > 0).then_some(i64::from(unread)));
    }
}

/// A 16 px round dot for the taskbar overlay, drawn here (no asset to ship).
#[cfg(windows)]
fn unread_dot() -> tauri::image::Image<'static> {
    const N: u32 = 16;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    let c = (N as f32 - 1.0) / 2.0;
    for y in 0..N {
        for x in 0..N {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
            // White ring, then red fill, soft edge.
            let (r, g, b) = if d > c - 2.0 { (255, 255, 255) } else { (229, 57, 53) };
            let a = ((c + 0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    tauri::image::Image::new_owned(rgba, N, N)
}

/// The main window's close button: to the tray once signed in (Steam's
/// default), unless Settings says quit. A move or resize closes an open menu
/// and tells the shell when the window became (or stopped being) maximized or
/// full screen, so the title bar never has to ask on every resize.
pub fn on_main_window_event<R: Runtime>(window: &tauri::Window<R>, event: &WindowEvent) {
    let app = window.app_handle();
    match event {
        // Each one's window work runs after the event (`later`, KB-0370).
        WindowEvent::CloseRequested { api, .. } => {
            let to_tray = SHELL_READY.load(Ordering::SeqCst) && TRAY_OK.load(Ordering::SeqCst);
            if to_tray && crate::settings::load(app).close_to_tray {
                api.prevent_close();
                MAIN_UP.store(false, Ordering::Relaxed);
                MAIN_FOCUSED.store(false, Ordering::Relaxed);
                let w = window.clone();
                later(app, move || {
                    crate::menus::close(w.app_handle());
                    let _ = w.hide();
                    rest_views(&w, true);
                });
            } else {
                // Keep the window alive until `quit` runs on the next tick so
                // `EXITING`, `presence::disconnect` and `window_place::save_now`
                // always complete before teardown (KB-0370, KB-0419).
                api.prevent_close();
                EXITING.store(true, Ordering::SeqCst);
                MAIN_UP.store(false, Ordering::Relaxed);
                MAIN_FOCUSED.store(false, Ordering::Relaxed);
                let app = app.clone();
                let _ = std::thread::Builder::new().name("ui-quit".into()).spawn(move || {
                    let a = app.clone();
                    let _ = app.run_on_main_thread(move || quit(&a));
                });
            }
        }
        // Only a real move or resize: Linux window managers send the same
        // geometry again on focus and stacking changes.
        WindowEvent::Moved(p) if changed(&LAST_POS, (p.x, p.y)) => {
            let app = app.clone();
            later(&app.clone(), move || crate::menus::close(&app));
        }
        WindowEvent::Resized(s) if changed(&LAST_SIZE, (s.width as i32, s.height as i32)) => {
            let w = window.clone();
            later(app, move || {
                crate::menus::close(w.app_handle());
                // Into or out of full screen or maximized: the corners and the
                // border follow (KB-0266); otherwise only the Windows 10 region.
                if report_window_state(&w) {
                    apply_corners(&w);
                } else {
                    refresh_corners(&w);
                }
                // Minimizing is a resize too; so is coming back.
                let minimized = w.is_minimized().unwrap_or(false);
                let visible = w.is_visible().unwrap_or(true);
                MAIN_UP.store(visible && !minimized, Ordering::Relaxed);
                rest_views(&w, minimized);
            });
        }
        // Back from the taskbar or the tray without a resize.
        WindowEvent::Focused(focused) => {
            MAIN_FOCUSED.store(*focused, Ordering::Relaxed);
            if *focused {
                MAIN_UP.store(true, Ordering::Relaxed);
                let w = window.clone();
                later(app, move || {
                    rest_views(&w, false);
                    crate::menus::window_focused(w.app_handle());
                });
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    maximized: bool,
    fullscreen: bool,
}

static LAST_STATE: Mutex<Option<WindowState>> = Mutex::new(None);

fn window_state<R: Runtime>(window: &tauri::Window<R>) -> WindowState {
    WindowState {
        maximized: window.is_maximized().unwrap_or(false),
        fullscreen: window.is_fullscreen().unwrap_or(false),
    }
}

/// Tell the shell when the window is maximized or full screen, or stops being.
/// True when that changed.
fn report_window_state<R: Runtime>(window: &tauri::Window<R>) -> bool {
    let now = window_state(window);
    let Ok(mut last) = LAST_STATE.lock() else { return false };
    let changed = last.replace(now) != Some(now);
    if changed {
        let _ = window.app_handle().emit_to("main", "window-state", now);
    }
    changed
}

/// Whether the main window is maximized or full screen right now.
#[tauri::command]
pub fn window_state_get(window: tauri::Window) -> WindowState {
    window_state(&window)
}

static LAST_POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);
static LAST_SIZE: Mutex<Option<(i32, i32)>> = Mutex::new(None);

/// Record `now` and say whether it differs from what was recorded before.
fn changed(last: &Mutex<Option<(i32, i32)>>, now: (i32, i32)) -> bool {
    let Ok(mut last) = last.lock() else { return true };
    let was = last.replace(now);
    was != Some(now)
}

/* ── Window corners ───────────────────────────────────────── */

/// The window's corner radius in logical pixels: the reader's corner style
/// (Settings > Appearance, or their kryo.to account), sent by the shell with
/// `window_corners`. Square while the window fills the screen (maximized,
/// full screen, tiled), where a rounded corner would show the desktop behind.
static RADIUS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(16);

pub fn corner() -> i32 {
    RADIUS.load(std::sync::atomic::Ordering::Relaxed)
}

/// The same corner as the page draws it, grown or shrunk with the text size
/// (text_size.rs): what a shape or region cut around the page must follow.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn corner_drawn() -> i32 {
    (f64::from(corner()) * crate::text_size::factor()).round() as i32
}

/// A corner style as pixels: the same `--kryo-radius` the pages use (styles.css).
pub fn radius_for(style: &str) -> i32 {
    match style {
        "sharp" => 0,
        "soft" => 2,
        "rounded" => 5,
        "round" => 10,
        _ => 16,
    }
}

/// A desktop that lays windows out itself (Hyprland, sway, i3, river, niri
/// and the like), by what it puts in the environment.
pub fn tiling_desktop(var: impl Fn(&str) -> Option<String>) -> bool {
    if ["HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "I3SOCK", "NIRI_SOCKET"].iter().any(|k| var(k).is_some_and(|v| !v.is_empty())) {
        return true;
    }
    let names = [var("XDG_CURRENT_DESKTOP"), var("XDG_SESSION_DESKTOP"), var("DESKTOP_SESSION")];
    names.iter().flatten().flat_map(|v| v.split(':')).any(|d| {
        let d = d.trim().to_ascii_lowercase();
        ["hyprland", "sway", "i3", "river", "niri", "dwl", "bspwm", "awesome", "qtile", "xmonad", "herbstluftwm", "labwc-tiling"].contains(&d.as_str())
    })
}

/// What Settings says about the pet on this desktop: on a tiling one the
/// desktop decides where every window goes, so the pet is laid out as a tile
/// unless the desktop is told to let it float (KB-0336). `None` elsewhere.
#[tauri::command]
pub fn pet_desktop_note() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    if !tiling_desktop(|k| std::env::var(k).ok()) {
        // Not a tiling desktop: only an app told to be a Wayland app has a
        // pet that cannot stand where it likes (Preview report #19).
        return crate::pet::wayland_note();
    }
    let hyprland = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
        || std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_ascii_lowercase().contains("hyprland"));
    Some(if hyprland {
        "Your desktop tiles windows, so it decides where the pet goes. To let it float above everything, add this line to hyprland.conf: windowrulev2 = float, pin, noborder, noshadow, title:^(Kryoto pet)$".to_string()
    } else {
        "Your desktop tiles windows, so it decides where the pet goes. To let it float above everything, add a rule for the window titled \"Kryoto pet\" to make it floating and sticky (in sway: for_window [title=\"^Kryoto pet$\"] floating enable, sticky enable).".to_string()
    })
}

/// The sign-in box has become the client. A tiling desktop decides once, as a
/// window first appears, whether it floats, and floats one of a fixed size:
/// the box is one, so the client it grew into stayed floating over the tiles
/// (KB-0336). Taken off the screen and put back, it is looked at again as the
/// resizable window it now is, and tiled. Nowhere else: other desktops would
/// only see it blink.
#[tauri::command]
pub fn window_became_client(window: tauri::Window) {
    if !cfg!(target_os = "linux") || !tiling_desktop(|k| std::env::var(k).ok()) {
        return;
    }
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        let _ = window.show();
        let _ = window.set_focus();
        crate::logging::info("window", "tiling desktop: the client window was shown again so it is tiled");
    }
}

/// The shell's corner style changed: round the window to match.
#[tauri::command]
pub fn window_corners(window: tauri::Window, radius: String) {
    RADIUS.store(radius_for(&radius), std::sync::atomic::Ordering::Relaxed);
    apply_corners(&window);
}

/// Set up the corners once, at start, and draw them at the current style.
///
/// * Windows 11 rounds a frameless window and draws its shadow when asked.
/// * Windows 10 has no such call: the window gets a rounded region instead,
///   redone on every resize (`refresh_corners`).
/// * Linux: a shape mask on an opaque window. The window used to be
///   see-through for its corners, but WebKitGTK 2.54 draws dark pixels in a
///   see-through window as clear and the app vanished on new distros
///   (kryoto-bugs KB-0006). A shape cuts the corners off for real instead.
pub fn round_corners<R: Runtime>(window: &tauri::Window<R>, small: bool) {
    let _ = small;
    #[cfg(target_os = "linux")]
    {
        use gtk::glib::Propagation;
        use gtk::prelude::*;
        if let Ok(win) = window.gtk_window() {
            dark_first_frame(&win);
            // The views in the window are separate surfaces, and where one is
            // transparent (a menu's corners over the Store) it shows the
            // window: so the window is filled in the shell's colour.
            win.connect_draw(|win, cr| {
                let fill = WINDOW_FILL.lock().map(|f| *f).unwrap_or_default();
                let (w, h) = (f64::from(win.allocated_width()), f64::from(win.allocated_height()));
                let rgb = |c: [u8; 3]| (f64::from(c[0]) / 255.0, f64::from(c[1]) / 255.0, f64::from(c[2]) / 255.0);
                let (sr, sg, sb) = rgb(fill.store);
                cr.set_source_rgb(sr, sg, sb);
                cr.rectangle(0.0, 0.0, w, h);
                let _ = cr.fill();
                // Above the Store's top edge it is the shell's own colour (the
                // nav bar), so a menu's see-through corners over it match.
                let (hr, hg, hb) = rgb(fill.shell);
                cr.set_source_rgb(hr, hg, hb);
                cr.rectangle(0.0, 0.0, w, fill.store_top.clamp(0.0, h));
                let _ = cr.fill();
                Propagation::Proceed
            });
            win.connect_size_allocate(|win, _| linux_shape::window(win));
            win.connect_window_state_event(|win, _| {
                linux_shape::window(win);
                Propagation::Proceed
            });
        }
    }
    apply_corners(window);
}

/// Draw the corners at the current style (and text size, which sizes them).
pub fn apply_corners<R: Runtime>(window: &tauri::Window<R>) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE};
        if let Ok(hwnd) = window.hwnd() {
            let fills = window.label() == "main" && (window.is_maximized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false));
            let (pref, border) = dwm_frame(corner(), fills);
            // SAFETY: a live window handle and a pointer to a 4-byte value.
            // Refused before Windows 11, where there is no such border.
            unsafe {
                DwmSetWindowAttribute(hwnd.0 as _, DWMWA_BORDER_COLOR as u32, (&border as *const u32).cast(), std::mem::size_of::<u32>() as u32);
            }
            // SAFETY: a live window handle and a pointer to a 4-byte value.
            let result = unsafe {
                DwmSetWindowAttribute(
                    hwnd.0 as _,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&pref as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                )
            };
            // Refused before Windows 11: a region does it there.
            if result != 0 {
                WIN10_REGION.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        refresh_corners(window);
    }
    // GTK only on its own thread; the Tauri window travels, the GTK one is
    // looked up there.
    #[cfg(target_os = "linux")]
    {
        let handle = window.clone();
        let _ = window.run_on_main_thread(move || {
            if let Ok(win) = handle.gtk_window() {
                linux_shape::window(&win);
            }
        });
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = window;
}

/// Windows 11's corner preference and border colour for a frameless window.
///
/// Rounded, Windows draws a one-pixel border in the accent colour around the
/// window. Full screen or maximized it has to be gone and the corners square,
/// or Big Picture showed a thin frame with a gap at the screen's edge
/// (KB-0266). DWMWCP_DONOTROUND = 1, DWMWCP_ROUND = 2, DWMWCP_ROUNDSMALL = 3;
/// DWMWA_COLOR_NONE = 0xFFFFFFFE, DWMWA_COLOR_DEFAULT = 0xFFFFFFFF.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn dwm_frame(radius: i32, fills_screen: bool) -> (i32, u32) {
    if fills_screen {
        return (1, 0xFFFF_FFFE);
    }
    let pref = match radius {
        0 => 1,
        1..=5 => 3,
        _ => 2,
    };
    (pref, 0xFFFF_FFFF)
}

/// Windows 10: the window's corners are a region, which follows the size.
#[cfg(windows)]
static WIN10_REGION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Redo the rounded region after a resize (Windows 10 only; a no-op elsewhere).
pub fn refresh_corners<R: Runtime>(window: &tauri::Window<R>) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
        if !WIN10_REGION.load(std::sync::atomic::Ordering::Relaxed) || window.label() != "main" {
            return;
        }
        let Ok(hwnd) = window.hwnd() else { return };
        let square = corner() == 0 || window.is_maximized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false);
        let Ok(size) = window.outer_size() else { return };
        let scale = window.scale_factor().unwrap_or(1.0);
        let d = (f64::from(corner_drawn() * 2) * scale).round() as i32;
        // SAFETY: a live window handle; SetWindowRgn takes ownership of the region.
        unsafe {
            if square {
                SetWindowRgn(hwnd.0 as _, std::ptr::null_mut(), 1);
            } else {
                let region = CreateRoundRectRgn(0, 0, size.width as i32 + 1, size.height as i32 + 1, d, d);
                SetWindowRgn(hwnd.0 as _, region, 1);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Linux shape masks: corners cut off a widget for real, on an opaque surface.
#[cfg(target_os = "linux")]
pub mod linux_shape {
    use gtk::cairo::{RectangleInt, Region};
    use gtk::gdk::WindowState;
    use gtk::prelude::*;
    use std::cell::Cell;

    /// A rounded rectangle as rows of pixels: what X11 shapes are made of.
    pub fn rounded(w: i32, h: i32, radius: i32) -> Region {
        let region = Region::create();
        let r = radius.min(w / 2).min(h / 2).max(0);
        for y in 0..r {
            let dy = f64::from(r) - f64::from(y) - 0.5;
            let inset = (f64::from(r) - (f64::from(r * r) - dy * dy).max(0.0).sqrt()).round() as i32;
            let _ = region.union_rectangle(&RectangleInt::new(inset, y, w - 2 * inset, 1));
            let _ = region.union_rectangle(&RectangleInt::new(inset, h - 1 - y, w - 2 * inset, 1));
        }
        let _ = region.union_rectangle(&RectangleInt::new(0, r, w, h - 2 * r));
        region
    }

    /// The main window at the reader's corner style, square while it fills the screen.
    pub fn window(win: &impl IsA<gtk::Widget>) {
        const SQUARE: WindowState = WindowState::MAXIMIZED.union(WindowState::FULLSCREEN).union(WindowState::TILED);
        let widget = win.as_ref();
        let radius = super::corner_drawn();
        let square = radius == 0 || widget.window().is_none_or(|g| g.state().intersects(SQUARE));
        let (w, h) = (widget.allocated_width(), widget.allocated_height());
        if square || w <= 2 * radius || h <= 2 * radius {
            widget.shape_combine_region(None);
        } else {
            widget.shape_combine_region(Some(&rounded(w, h, radius)));
        }
    }

    /// The menu view's corners, in GTK's pixels. Main thread only.
    pub fn set_corner(widget: &gtk::Widget, radius: i32) {
        CORNER.set(radius);
        widget.queue_draw();
    }

    thread_local! {
        static CORNER: Cell<i32> = const { Cell::new(0) };
    }

    /// Cut the menu view to its corners as it is drawn; once, when it is made.
    ///
    /// A shape on the view does nothing: its GDK window is client-side, and
    /// WebKit draws past it (KB-0273). But GTK draws the page under the menu and
    /// then the menu into one picture, so what a clip keeps the menu from drawing
    /// is the page itself, live, on X11 and Wayland. The view stays opaque (KB-0006).
    pub fn cut(widget: &gtk::Widget) {
        widget.connect_draw(|widget, cr| {
            let radius = CORNER.get();
            if radius > 0 {
                // In the screen's own pixels: whole ones, so WebKit keeps its fast way of drawing.
                let s = widget.scale_factor().max(1);
                let region = rounded(widget.allocated_width() * s, widget.allocated_height() * s, radius * s);
                let to = 1.0 / f64::from(s);
                cr.scale(to, to);
                for i in 0..region.num_rectangles() {
                    let r = region.rectangle(i);
                    cr.rectangle(r.x().into(), r.y().into(), r.width().into(), r.height().into());
                }
                cr.clip();
                cr.scale(f64::from(s), f64::from(s));
            }
            // GTK takes a clip back after each handler, so WebKit's own drawing is called from this one.
            // SAFETY: a live widget and its class, inside GTK's draw, on the main thread.
            unsafe {
                let widget = widget.as_ptr();
                let class = (*widget.cast::<gtk::glib::gobject_ffi::GTypeInstance>()).g_class.cast::<gtk::ffi::GtkWidgetClass>();
                if let Some(draw) = (*class).draw {
                    draw(widget, cr.to_raw_none());
                }
            }
            gtk::glib::Propagation::Stop
        });
    }
}

/// What the Linux window is filled with behind its views: the shell's colour
/// down to where the Store starts, the Store's colour below it.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Default)]
struct Fill {
    shell: [u8; 3],
    store: [u8; 3],
    store_top: f64,
}

/// The window's own background, before anything draws in it. GTK gives a new
/// window its theme's background as soon as it is realised, and the server
/// shows that until the first draw: the AppImage carries Adwaita, so its first
/// frames were light #f6f5f4 on every distro (KB-0481), where the system
/// packages show black. The shell's dark colour goes in first, as CSS, before
/// the window is first shown and realised.
#[cfg(target_os = "linux")]
fn dark_first_frame(win: &gtk::ApplicationWindow) {
    use gtk::prelude::*;
    let css = gtk::CssProvider::new();
    if css.load_from_data(b"window.kryoto-shell { background-color: #0b0b0b; }").is_ok() {
        win.style_context().add_class("kryoto-shell");
        win.style_context().add_provider(&css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

#[cfg(target_os = "linux")]
static WINDOW_FILL: Mutex<Fill> = Mutex::new(Fill { shell: [10; 3], store: [10; 3], store_top: 0.0 });

#[cfg(target_os = "linux")]
pub fn set_window_fill<R: Runtime>(window: &tauri::Window<R>, shell: [u8; 3], store: [u8; 3]) {
    use gtk::prelude::WidgetExt;
    if let Ok(mut f) = WINDOW_FILL.lock() {
        f.shell = shell;
        f.store = store;
    }
    if let Ok(win) = window.gtk_window() {
        // The page has drawn and knows its theme: the dark start-up
        // background (dark_first_frame) gives way to the theme's, as before.
        use gtk::prelude::StyleContextExt;
        win.style_context().remove_class("kryoto-shell");
        win.queue_draw();
    }
}

/// Where the Store's view starts, from the top of the window.
#[cfg(target_os = "linux")]
pub fn set_fill_split(store_top: f64) {
    if let Ok(mut f) = WINDOW_FILL.lock() {
        f.store_top = store_top;
    }
}

/* ── Starting with the computer ───────────────────────────── */

#[cfg(windows)]
pub fn set_autostart(on: bool) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide(crate::channel::APP_NAME);
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let value = wide(&format!("\"{}\" --tray", exe.display()));
        // SAFETY: NUL-terminated UTF-16 strings; the size is the value's bytes.
        let rc = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        if rc != 0 {
            return Err(format!("Windows refused (error {rc})"));
        }
    } else {
        // SAFETY: NUL-terminated UTF-16 strings.
        let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
        // 2 = it was not there, which is the state we wanted.
        if rc != 0 && rc != 2 {
            return Err(format!("Windows refused (error {rc})"));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_autostart(on: bool) -> Result<(), String> {
    let home = std::env::var("HOME").map_err(|_| "No home folder.".to_string())?;
    let dir = std::path::Path::new(&home).join(".config/autostart");
    let file = dir.join("kryoto-desktop.desktop");
    if on {
        // An AppImage runs from a temporary mount; $APPIMAGE is the file itself.
        let exe = match std::env::var_os("APPIMAGE") {
            Some(p) => std::path::PathBuf::from(p),
            None => std::env::current_exe().map_err(|e| e.to_string())?,
        };
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(
            &file,
            format!("[Desktop Entry]\nType=Application\nName=Kryoto Desktop\nExec=\"{}\" --tray\nX-GNOME-Autostart-enabled=true\n", exe.display()),
        )
        .map_err(|e| e.to_string())
    } else {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

/* ── The computer's own theme ─────────────────────────────── */

/// Whether the computer is set to dark mode, for the "System" theme. The
/// webview can't tell: its prefers-color-scheme reports the window's theme,
/// which the page sets. None when it can't be read.
#[cfg(windows)]
pub fn os_dark() -> Option<bool> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: NUL-terminated UTF-16 strings; `value` holds the DWORD asked for.
    let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut value as *mut u32).cast(), &mut size) };
    (rc == 0).then_some(value == 0)
}

/// GNOME's (and most desktops') color-scheme preference.
#[cfg(not(windows))]
pub fn os_dark() -> Option<bool> {
    let mut cmd = std::process::Command::new("gsettings");
    cmd.args(["get", "org.gnome.desktop.interface", "color-scheme"]);
    // The system's gsettings is GLib's: on the AppImage's older GLib it fails
    // like gio did (KB-0005, the uninstall's Trash).
    crate::launch::clean_appimage_env(&mut cmd);
    let out = cmd.output().ok()?;
    let scheme = String::from_utf8_lossy(&out.stdout);
    match scheme.trim().trim_matches('\'') {
        "prefer-dark" => Some(true),
        "prefer-light" | "default" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod instance_tests {
    use super::{hand_over, hello_line, read_hello, Ask, Instance, ANSWER, HELLO, SAFE_HELLO};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// KB-0377: `--safe-graphics` given while Kryoto runs reaches the running
    /// copy, and is never taken for a link. A link still opens with the flag
    /// or the variable set: that start was for the link.
    #[test]
    fn a_second_start_with_safe_graphics_says_so() {
        assert_eq!(read_hello(&hello_line(None, true)), Some(Ask::SafeGraphics));
        assert_eq!(read_hello(&hello_line(Some("kryoto://game/x".into()), true)), Some(Ask::Link("kryoto://game/x".into())));
        assert_eq!(read_hello(&hello_line(None, false)), Some(Ask::Show));
        assert_eq!(read_hello(&hello_line(Some("kryoto://game/x".into()), false)), Some(Ask::Link("kryoto://game/x".into())));
        assert_eq!(read_hello("kryoto-desktop showing"), None);
        assert_eq!(read_hello("something else"), None);
    }

    /// A copy from before the safe-graphics ask, still running after an
    /// update, hangs up on it: it is asked to come to the front instead, and
    /// no second copy starts beside it.
    #[test]
    fn an_older_copy_still_comes_to_the_front() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten().take(2) {
                let mut line = String::new();
                let _ = BufReader::new(&stream).read_line(&mut line);
                // As 0.4.0 reads it.
                if matches!(line.trim().strip_prefix(HELLO), Some(rest) if rest.is_empty() || rest.starts_with(' ')) {
                    let mut w = &stream;
                    let _ = writeln!(w, "{ANSWER}");
                }
            }
        });
        assert!(matches!(hand_over(port, SAFE_HELLO), Instance::AlreadyRunning));
    }
}

#[cfg(test)]
mod frame_tests {
    use super::{dwm_frame, radius_for};

    /// KB-0266: full screen (Big Picture) and maximized are square and
    /// borderless whatever the corner style; otherwise the style decides.
    #[test]
    fn filling_the_screen_is_square_and_borderless() {
        for style in ["sharp", "soft", "rounded", "round", "pill"] {
            assert_eq!(dwm_frame(radius_for(style), true), (1, 0xFFFF_FFFE), "{style}");
        }
        assert_eq!(dwm_frame(radius_for("pill"), false), (2, 0xFFFF_FFFF));
        assert_eq!(dwm_frame(radius_for("rounded"), false), (3, 0xFFFF_FFFF));
        assert_eq!(dwm_frame(radius_for("sharp"), false).0, 1);
    }
}

#[cfg(test)]
mod tiling_tests {
    use super::tiling_desktop;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(name, _)| *name == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn tiling_desktops_are_known_by_their_environment() {
        assert!(tiling_desktop(env(&[("HYPRLAND_INSTANCE_SIGNATURE", "abc123")])));
        assert!(tiling_desktop(env(&[("SWAYSOCK", "/run/user/1000/sway-ipc.sock")])));
        assert!(tiling_desktop(env(&[("XDG_CURRENT_DESKTOP", "Hyprland")])));
        assert!(tiling_desktop(env(&[("XDG_CURRENT_DESKTOP", "sway:wlroots")])));
        for desktop in ["KDE", "GNOME", "ubuntu:GNOME", "X-Cinnamon", "XFCE", ""] {
            assert!(!tiling_desktop(env(&[("XDG_CURRENT_DESKTOP", desktop)])), "{desktop}");
        }
        assert!(!tiling_desktop(env(&[])));
    }
}

#[cfg(test)]
mod later_tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    /// `EXITING` is the whole process's: while one test has the app quitting,
    /// `later` drops the work another waits for. So they take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn turn() -> std::sync::MutexGuard<'static, ()> {
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// KB-0370: window work from an event handler runs after the handler has
    /// returned, never inside it (where it would run Windows' message loop
    /// inside tao's handler). Driven on tauri's mock runtime, no real window.
    #[test]
    fn window_work_from_an_event_runs_after_the_event() {
        let _turn = turn();
        let app = tauri::test::mock_app();
        // Hold the worker on a gate first, so the check below cannot race it:
        // whatever `later` does, it must not run the work inside this call.
        let (open, gate) = std::sync::mpsc::channel::<()>();
        later(app.handle(), move || {
            let _ = gate.recv_timeout(Duration::from_secs(5));
        });
        let ran = Arc::new(AtomicBool::new(false));
        let r = ran.clone();
        later(app.handle(), move || r.store(true, Ordering::SeqCst));
        // Back in the handler: nothing has run yet.
        assert!(!ran.load(Ordering::SeqCst));
        let _ = open.send(());
        let start = std::time::Instant::now();
        while !ran.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(ran.load(Ordering::SeqCst), "the work never ran");
    }

    /// `later` runs tasks strictly FIFO on a single persistent worker thread.
    #[cfg(windows)]
    #[test]
    fn only_alt_alone_is_kept_from_the_window_menu() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SC_CLOSE, SC_KEYMENU, SC_MINIMIZE};
        assert!(opens_bare_menu(SC_KEYMENU as usize, 0));
        assert!(opens_bare_menu(SC_KEYMENU as usize | 2, 0));
        assert!(!opens_bare_menu(SC_KEYMENU as usize, 0x20), "Alt+Space");
        assert!(!opens_bare_menu(SC_CLOSE as usize, 0), "Alt+F4");
        assert!(!opens_bare_menu(SC_MINIMIZE as usize, 0));
    }

    #[test]
    fn later_runs_in_fifo_order() {
        let _turn = turn();
        let app = tauri::test::mock_app();
        let order = Arc::new(Mutex::new(Vec::new()));
        let done = Arc::new(AtomicBool::new(false));
        for i in 0..10 {
            let o = order.clone();
            later(app.handle(), move || o.lock().unwrap().push(i));
        }
        let d = done.clone();
        later(app.handle(), move || d.store(true, Ordering::SeqCst));
        let start = std::time::Instant::now();
        while !done.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(done.load(Ordering::SeqCst));
        assert_eq!(*order.lock().unwrap(), (0..10).collect::<Vec<_>>());
    }

    /// KB-0419: once the app is quitting, the Store's cookies are not asked of
    /// the event loop (whose answer Tauri unwraps).
    #[test]
    fn no_cookie_read_while_quitting() {
        let _turn = turn();
        let app = tauri::test::mock_app();
        EXITING.store(true, Ordering::SeqCst);
        assert!(store_cookies(app.handle(), "https://kryo.to".parse().unwrap()).is_none());
        EXITING.store(false, Ordering::SeqCst);
    }
}
