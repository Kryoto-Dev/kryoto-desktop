//! While a game unpacks: saying so when the count stops moving (KB-0616: "the
//! unpacked number is stuck", with nothing to tell a slow drive from an
//! unpacker that hangs, and nothing in the log to look at).
//!
//! It only watches and says. Pause and Cancel stop every unpacker
//! (downloads.rs `run_7zip`, `extract_with_tar`, hatchzip.rs `extract_once`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Runtime};

use crate::downloads::{edit_pub as edit, Status, RUN};

const LOOK_EVERY: Duration = Duration::from_secs(10);
/// How long the count may stand still before it is said. A solid archive's
/// first files and an antivirus reading a big one take a minute or two.
const STILL: Duration = Duration::from_secs(180);

pub const STUCK: &str = "Nothing has been unpacked for a few minutes. A slow drive or an antivirus reading the files can do this. If it stays like this, press Pause and then Resume: the download is kept.";
pub const PLACING: &str = "Unpacked. Putting the files in the game's folder.";

/// What to say about a count that has been at `done` of `total` for `still`.
fn say(done: u64, total: Option<u64>, still: Duration) -> Option<&'static str> {
    if total.is_some_and(|t| t > 0 && done >= t) {
        // Every file is out; copying an update's backup or moving the files
        // in moves no counter.
        return (still >= LOOK_EVERY).then_some(PLACING);
    }
    (still >= STILL).then_some(STUCK)
}

/// Watch the row until its unpack ends. `staging` and `archive` are only for
/// the log line.
pub fn start<R: Runtime>(app: &AppHandle<R>, id: &str, flag: &Arc<AtomicU8>, archive: PathBuf, staging: PathBuf) {
    let (app, id, flag) = (app.clone(), id.to_string(), flag.clone());
    tauri::async_runtime::spawn(async move {
        let mut seen = None;
        let mut since = Instant::now();
        let mut said: Option<&'static str> = None;
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            let Some(d) = crate::downloads::snapshot(&app, &id) else { return };
            if d.status != Status::Extracting || flag.load(Ordering::SeqCst) != RUN {
                if said.is_some() {
                    edit(&app, &id, |d| if d.notice.as_deref() == said { d.notice = None });
                }
                return;
            }
            if seen != Some(d.extracted) {
                seen = Some(d.extracted);
                since = Instant::now();
            }
            let now = say(d.extracted, d.extract_total, since.elapsed());
            if now != said {
                if now == Some(STUCK) {
                    let size = |p: &PathBuf| std::fs::metadata(p).map(|m| crate::storage::human_size(m.len())).unwrap_or_else(|_| "gone".into());
                    let free = crate::storage::disk_space(staging.parent().unwrap_or(&staging)).map(|(_, free)| crate::storage::human_size(free)).unwrap_or_default();
                    crate::logging::warn(
                        "install",
                        &format!(
                            "{}: unpacking has stood at {} of {} for {} s (archive {}, in place: {}, {free} free)",
                            d.meta.title,
                            crate::storage::human_size(d.extracted),
                            d.extract_total.map(crate::storage::human_size).unwrap_or_else(|| "?".into()),
                            since.elapsed().as_secs(),
                            size(&archive),
                            crate::hatchzip::resumes(&archive),
                        ),
                    );
                }
                edit(&app, &id, |d| {
                    if d.notice.is_none() || d.notice.as_deref() == said {
                        d.notice = now.map(str::to_string);
                    }
                });
                crate::downloads::emit_pub(&app, true);
                said = now;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_that_stands_still_is_said_after_a_while() {
        let s = Duration::from_secs;
        assert_eq!(say(5, Some(10), s(60)), None);
        assert_eq!(say(5, Some(10), s(200)), Some(STUCK));
        assert_eq!(say(0, None, s(200)), Some(STUCK));
        assert_eq!(say(10, Some(10), s(1)), None);
        assert_eq!(say(10, Some(10), s(200)), Some(PLACING), "every file is out: it is not stuck");
    }
}
