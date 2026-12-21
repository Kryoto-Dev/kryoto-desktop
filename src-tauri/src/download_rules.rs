//! When downloads may run, and how fast: the speed limit, the download hours
//! and what a running game means for them (Settings > Downloads).
//!
//! One rule for both engines (archives in downloads.rs, KDN in kdn.rs). They
//! draw every byte from a `Limiter`; `Governor` sets its rate twice a second
//! from the settings as they are now, so a changed limit, a game started or
//! the end of the download hours reaches a download already running. Why a
//! download is held or slowed is on its row (`Download::hold`), and "Download
//! now" lifts it for that row (`Download::regardless`).

use crate::downloads::{self, Limiter, RUN};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime};

/// What downloads do while a game runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhilePlaying {
    #[default]
    Slow,
    Pause,
    Full,
}

/// Why a row is waiting or slowed; the app has the words (messages/en/kdn.json).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "why")]
pub enum Hold {
    /// Outside the download hours: starts at `from`, minutes past midnight.
    Hours { from: u32 },
    /// A game is running and downloads wait for it.
    Playing,
    /// A game is running and downloads go slowly.
    Slowed,
    /// The update is downloaded and goes in when this game closes.
    Close { title: String },
}

/// The speed left to a download while a game runs: enough to get on with,
/// little enough for an online game on a home line (16 Mbps).
pub const SLOW_MB: u32 = 2;

#[derive(Debug, Clone, Copy)]
pub struct Rules {
    /// MB/s; 0 is no limit.
    pub limit_mb: u32,
    /// From and to, minutes past midnight; none: any time.
    pub hours: Option<(u32, u32)>,
    pub while_playing: WhilePlaying,
}

impl Rules {
    pub fn of(s: &crate::settings::Settings) -> Self {
        Rules { limit_mb: s.speed_limit_mb, hours: s.download_hours.then_some((s.download_from, s.download_to)), while_playing: s.while_playing }
    }
}

/// What a download may do right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pace {
    /// MB/s; 0 is no limit.
    Go(u32, Option<Hold>),
    Wait(Hold),
}

/// Whether `now` is in the hours; they may run past midnight, and the same
/// start and end is the whole day.
fn in_hours((from, to): (u32, u32), now: u32) -> bool {
    match from.cmp(&to) {
        std::cmp::Ordering::Equal => true,
        std::cmp::Ordering::Less => (from..to).contains(&now),
        std::cmp::Ordering::Greater => now >= from || now < to,
    }
}

/// The rules at `now` (minutes past midnight). `regardless`: the player
/// pressed Download now, which lifts all but the speed limit.
pub fn pace(rules: &Rules, now: u32, playing: bool, regardless: bool) -> Pace {
    if regardless {
        return Pace::Go(rules.limit_mb, None);
    }
    if let Some(hours) = rules.hours.filter(|h| !in_hours(*h, now)) {
        return Pace::Wait(Hold::Hours { from: hours.0 });
    }
    match rules.while_playing {
        WhilePlaying::Pause if playing => Pace::Wait(Hold::Playing),
        // A limit already lower than that is what holds.
        WhilePlaying::Slow if playing && (rules.limit_mb == 0 || rules.limit_mb > SLOW_MB) => Pace::Go(SLOW_MB, Some(Hold::Slowed)),
        _ => Pace::Go(rules.limit_mb, None),
    }
}

/// Minutes past midnight on this PC's clock.
fn minute_now() -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: fills a plain struct of our own.
        let t = unsafe {
            let mut t = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
            t
        };
        u32::from(t.wHour) * 60 + u32::from(t.wMinute)
    }
    #[cfg(unix)]
    {
        // SAFETY: both pointers are to locals; localtime_r keeps nothing.
        unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut t: libc::tm = std::mem::zeroed();
            libc::localtime_r(&now, &mut t);
            (t.tm_hour * 60 + t.tm_min).max(0) as u32
        }
    }
}

fn pace_now<R: Runtime>(app: &AppHandle<R>, id: &str) -> Pace {
    let playing = app.try_state::<crate::library::Running>().is_some_and(|r| r.0.lock().map(|m| !m.is_empty()).unwrap_or(false));
    let regardless = downloads::snapshot(app, id).is_some_and(|d| d.regardless);
    pace(&Rules::of(&crate::settings::load(app)), minute_now(), playing, regardless)
}

fn note<R: Runtime>(app: &AppHandle<R>, id: &str, hold: Option<Hold>) {
    if downloads::snapshot(app, id).is_some_and(|d| d.hold != hold) {
        downloads::edit_row(app, id, |d| d.hold = hold);
        downloads::emit_pub(app, true);
    }
}

/// Before a download takes its turn: waits, still queued, until the rules let
/// it start. False when it was paused or cancelled meanwhile.
pub async fn may_start<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &AtomicU8) -> bool {
    loop {
        if flag.load(Ordering::SeqCst) != RUN {
            note(app, id, None);
            return false;
        }
        match pace_now(app, id) {
            Pace::Wait(hold) => note(app, id, Some(hold)),
            Pace::Go(..) => {
                note(app, id, None);
                return true;
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Keeps a running download's `Limiter` to the rules until it is dropped.
pub struct Governor {
    task: tokio::task::JoinHandle<()>,
    limiter: Arc<Limiter>,
    clear: Box<dyn Fn() + Send + Sync>,
}

pub fn govern<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &Arc<AtomicU8>) -> (Arc<Limiter>, Governor) {
    let limiter = Arc::new(Limiter::new(0));
    apply(app, id, &limiter);
    let task = {
        let (app, id, flag, limiter) = (app.clone(), id.to_string(), flag.clone(), limiter.clone());
        tokio::spawn(async move {
            while flag.load(Ordering::SeqCst) == RUN {
                tokio::time::sleep(Duration::from_millis(500)).await;
                apply(&app, &id, &limiter);
            }
            // Pause or Cancel: nothing may sit waiting for its bytes.
            limiter.set(Some(0));
        })
    };
    let clear = {
        let (app, id) = (app.clone(), id.to_string());
        Box::new(move || note(&app, &id, None))
    };
    (limiter.clone(), Governor { task, limiter, clear })
}

fn apply<R: Runtime>(app: &AppHandle<R>, id: &str, limiter: &Limiter) {
    match pace_now(app, id) {
        Pace::Go(mb, hold) => {
            limiter.set(Some(mb));
            limiter.hold_back(hold.is_some());
            note(app, id, hold);
        }
        Pace::Wait(hold) => {
            limiter.set(None);
            limiter.hold_back(true);
            note(app, id, Some(hold));
        }
    }
}

impl Drop for Governor {
    fn drop(&mut self) {
        self.task.abort();
        self.limiter.set(Some(0));
        (self.clear)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Rules = Rules { limit_mb: 0, hours: None, while_playing: WhilePlaying::Slow };

    #[test]
    fn hours_run_past_midnight() {
        let night = (23 * 60, 7 * 60);
        assert!(in_hours(night, 23 * 60) && in_hours(night, 0) && in_hours(night, 6 * 60 + 59));
        assert!(!in_hours(night, 7 * 60) && !in_hours(night, 12 * 60) && !in_hours(night, 22 * 60 + 59));
        assert!(in_hours((9 * 60, 17 * 60), 12 * 60) && !in_hours((9 * 60, 17 * 60), 17 * 60));
        assert!(in_hours((60, 60), 5), "the same start and end is all day");
    }

    #[test]
    fn a_running_game_slows_holds_or_changes_nothing() {
        assert_eq!(pace(&DAY, 0, false, false), Pace::Go(0, None));
        assert_eq!(pace(&DAY, 0, true, false), Pace::Go(SLOW_MB, Some(Hold::Slowed)));
        assert_eq!(pace(&Rules { limit_mb: 1, ..DAY }, 0, true, false), Pace::Go(1, None), "a lower limit already is slow");
        assert_eq!(pace(&Rules { limit_mb: 50, ..DAY }, 0, true, false), Pace::Go(SLOW_MB, Some(Hold::Slowed)));
        assert_eq!(pace(&Rules { while_playing: WhilePlaying::Pause, ..DAY }, 0, true, false), Pace::Wait(Hold::Playing));
        assert_eq!(pace(&Rules { while_playing: WhilePlaying::Full, limit_mb: 10, ..DAY }, 0, true, false), Pace::Go(10, None));
    }

    #[test]
    fn download_now_lifts_everything_but_the_limit() {
        let rules = Rules { limit_mb: 10, hours: Some((60, 120)), while_playing: WhilePlaying::Pause };
        assert_eq!(pace(&rules, 600, true, false), Pace::Wait(Hold::Hours { from: 60 }));
        assert_eq!(pace(&rules, 600, true, true), Pace::Go(10, None));
        assert!(minute_now() < 24 * 60);
    }
}
