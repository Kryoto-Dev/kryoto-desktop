//! What the normal window's screensaver asks before it covers the screen
//! (src/bigpicture/Screensaver.tsx).
//!
//! The page sees only its own input. Someone reading in the Store (another web
//! view), working in another program beside Kryoto, or watching a video with a
//! player inside a frame looks to it like nobody at all, so it asks here, once
//! its own wait is over and now and then while the screensaver shows.

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdleNow {
    /// The main window is on screen and the one in use: not minimized, not in
    /// the tray, not behind or beside the program the player works in.
    front: bool,
    /// Milliseconds since any key, click or pointer move in the whole system.
    /// None where it cannot be told (Linux): the Store's page says so there.
    quiet_ms: Option<u32>,
    /// Something in one of the window's views makes sound: a trailer, a
    /// stream in a frame, a call.
    sound: bool,
}

#[tauri::command]
pub async fn idle_saver_now(app: AppHandle) -> IdleNow {
    let front = front(&app);
    IdleNow { front, quiet_ms: quiet_ms(), sound: front && sound(&app).await }
}

fn front<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(window) = app.get_window("main") else { return false };
    window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true) && crate::pad::in_front(app)
}

#[cfg(windows)]
fn quiet_ms() -> Option<u32> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount() -> u32;
    }
    let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: a struct of the size it says; both calls only read a counter.
    unsafe { (GetLastInputInfo(&mut last) != 0).then(|| since(GetTickCount(), last.dwTime)) }
}

#[cfg(not(windows))]
fn quiet_ms() -> Option<u32> {
    None
}

/// Both are the same 32-bit counter of milliseconds, which starts over every 49.7 days.
#[cfg_attr(not(windows), allow(dead_code))]
fn since(now: u32, then: u32) -> u32 {
    now.wrapping_sub(then)
}

/// Whether any of the main window's views plays sound right now. A view that
/// does not answer in a second is taken as quiet.
async fn sound<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(window) = app.get_window("main") else { return false };
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    for view in window.webviews() {
        let tx = tx.clone();
        let _ = view.with_webview(move |w| {
            let _ = tx.send(plays(&w));
        });
    }
    drop(tx);
    tauri::async_runtime::spawn_blocking(move || {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while let Ok(playing) = rx.recv_timeout(until.saturating_duration_since(std::time::Instant::now())) {
            if playing {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

#[cfg(windows)]
fn plays(view: &tauri::webview::PlatformWebview) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows::core::Interface;
    let mut playing = windows::core::BOOL(0);
    // SAFETY: on the view's own thread (with_webview), with a live controller.
    unsafe {
        view.controller()
            .CoreWebView2()
            .and_then(|core| core.cast::<ICoreWebView2_8>())
            .and_then(|core| core.IsDocumentPlayingAudio(&mut playing))
            .is_ok()
            && playing.as_bool()
    }
}

#[cfg(target_os = "linux")]
fn plays(view: &tauri::webview::PlatformWebview) -> bool {
    use gtk::prelude::ObjectExt;
    let view = view.inner();
    view.find_property("is-playing-audio").is_some() && view.property::<bool>("is-playing-audio")
}

#[cfg(not(any(windows, target_os = "linux")))]
fn plays(_view: &tauri::webview::PlatformWebview) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quiet_time_survives_the_counter_starting_over() {
        assert_eq!(since(10_000, 4_000), 6_000);
        assert_eq!(since(500, u32::MAX - 499), 1_000);
    }

    #[cfg(windows)]
    #[test]
    fn windows_says_how_long_it_has_been_quiet() {
        assert!(quiet_ms().is_some());
    }
}
