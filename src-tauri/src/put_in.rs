//! A new build going into an installed game's folder, over a power cut or a
//! crash in the middle.
//!
//! From the first file until the library is updated the folder is a mix of two
//! builds. The game is marked for that long (`LibraryGame::going_in`, written
//! and flushed first): Play refuses while it stands and says the way out, and
//! the next start finishes it when its files are still beside the game. With a
//! backup folder the build before is put back instead (game_update.rs), and the
//! mark goes with that.

use crate::downloads::{self, Download};
use crate::library::{self, LibraryGame};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Runtime};

/// The mark on one game, for the code that moves the files.
pub(crate) struct Mark {
    /// It stood already: an earlier put-in never finished.
    stood: bool,
    /// There is a game to mark: what goes in is flushed before the mark goes.
    game: bool,
    #[allow(clippy::type_complexity)]
    set: Box<dyn Fn(bool) -> Result<(), String> + Send>,
}

impl Mark {
    /// `what`: the build going in. No mark for a game not in the library yet:
    /// there is nothing to press Play on.
    pub fn on<R: Runtime>(app: &AppHandle<R>, game: Option<&LibraryGame>, what: String) -> Mark {
        let Some(game) = game else { return Mark { stood: false, game: false, set: Box::new(|_| Ok(())) } };
        let (app, id) = (app.clone(), game.id.clone());
        Mark { stood: game.going_in.is_some(), game: true, set: Box::new(move |on| put(&app, &id, on.then(|| what.clone()))) }
    }

    #[cfg(test)]
    pub fn none() -> Mark {
        Mark { stood: false, game: false, set: Box::new(|_| Ok(())) }
    }

    #[cfg(test)]
    pub fn told(stood: bool, set: impl Fn(bool) + Send + 'static) -> Mark {
        Mark {
            stood,
            game: true,
            set: Box::new(move |on| {
                set(on);
                Ok(())
            }),
        }
    }

    pub fn stood(&self) -> bool {
        self.stood
    }

    /// For code that moves the files its own way (community_update.rs).
    pub fn begin(&self) -> Result<(), String> {
        (self.set)(true)
    }

    /// The folder is as it was before this put-in: whole, unless an earlier one
    /// had left it half done.
    pub fn back(&self) {
        if !self.stood {
            if let Err(e) = (self.set)(false) {
                crate::logging::warn("put-in", &e);
            }
        }
    }
}

/// Mark a game (`Some`: the build going in), or take the mark away.
pub(crate) fn put<R: Runtime>(app: &AppHandle<R>, id: &str, what: Option<String>) -> Result<(), String> {
    library::update(app, |games| {
        if let Some(g) = games.iter_mut().find(|g| g.id == id) {
            g.going_in = what;
        }
        Ok(())
    })
}

/// Move `from` into the game at `to`, marked first, and on the disk before it
/// returns: the mark goes next, and a power cut after that must find whole
/// files. One that fails before anything went in leaves the game as it was, and
/// unmarked.
pub(crate) fn merge(mark: &Mark, from: &Path, to: &Path) -> Result<(), String> {
    mark.begin()?;
    let files = if mark.game { downloads::staged_files(from) } else { Vec::new() };
    let touched = Cell::new(false);
    downloads::move_tree_noting(from, to, &touched).map_err(|e| {
        if !touched.get() {
            mark.back();
        }
        e.to_string()
    })?;
    library::flush_all(files.iter().map(|rel| to.join(rel)).collect()).unwrap_or_else(|e| crate::logging::warn("put-in", &format!("{}: {e}", to.display())));
    Ok(())
}

/// The files the new build no longer has go (`rels`, inside `dest`), and the
/// folders they leave empty. One the player changed (`mine`) is not lost: it
/// goes to the Recycle Bin (`bin`), and stays when that cannot take it.
pub(crate) fn drop_files(dest: &Path, rels: &[String], mine: &dyn Fn(&str) -> bool, bin: &dyn Fn(&[PathBuf]) -> Result<(), String>) {
    let mut kept = Vec::new();
    let mut gone = Vec::new();
    for rel in rels {
        if !kryoto_depot::local::no_links_below(dest, rel) {
            crate::logging::warn("put-in", &format!("{rel} is behind a link in the game's folder: left alone"));
            continue;
        }
        let path = kryoto_depot::local::join(dest, rel);
        if mine(rel) {
            crate::logging::info("put-in", &format!("{rel} is not in the new build, and it was changed on this PC: into the Recycle Bin"));
            kept.push(path);
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => gone.push(path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => crate::logging::warn("put-in", &format!("{rel} is not in the new build and could not be removed: {e}")),
        }
    }
    if !kept.is_empty() {
        match bin(&kept) {
            Ok(()) => gone.append(&mut kept),
            Err(e) => crate::logging::warn("put-in", &format!("{} changed files the new build does not have stay in {}: {e}", kept.len(), dest.display())),
        }
    }
    // Folders the release leaves empty go too, never one with something in it.
    for path in gone {
        for dir in path.ancestors().skip(1).take_while(|d| *d != dest) {
            if std::fs::remove_dir(dir).is_err() {
                break;
            }
        }
    }
}

/// Left in the staging folder, beside the files, when the archive they came
/// from was used up unpacking it in place: they are the only copy, so a put-in
/// that was cut off goes on from them.
pub(crate) const NOTE: &str = ".kryoto-put-in.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Note {
    /// The row it belongs to.
    pub row: String,
    pub dest: PathBuf,
    /// The folder in the staging folder that goes in; empty: all of it.
    pub top: String,
    /// Every file of it, with its size.
    pub files: Vec<(String, u64)>,
    pub over_addons: Vec<String>,
    pub damaged: Vec<String>,
    /// What the archive listed (antivirus.rs `unpack_losses_from_entries`).
    pub listed: Option<Vec<(String, u64)>>,
}

impl Note {
    pub fn write(&self, staging: &Path) -> Result<(), String> {
        let top = self.top_in(staging);
        for (rel, _) in self.files.iter().filter(|(_, size)| *size >= kryoto_depot::install::FLUSHED) {
            library::flush(&top.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
        }
        let json = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        library::write_synced(&staging.join(NOTE), &json).map_err(|e| downloads::explain_os_error(format!("Could not save the progress: {e}")))
    }

    pub fn top_in(&self, staging: &Path) -> PathBuf {
        if self.top.is_empty() { staging.to_path_buf() } else { staging.join(&self.top) }
    }

    /// The note in `staging` for this row, when every file it lists is still
    /// there or went into `dest` already. `game` is the installed one: without
    /// its mark the build before was put back or repaired since, and going on
    /// would mix the two.
    pub fn of(row: &Download, staging: &Path, dest: &Path, game: Option<&LibraryGame>) -> Option<Note> {
        if row.addon.is_some() || Path::new(&row.archive_path).is_file() || game.is_some_and(|g| g.going_in.is_none()) {
            return None;
        }
        let note: Note = serde_json::from_slice(&std::fs::read(staging.join(NOTE)).ok()?).ok()?;
        let top = note.top_in(staging);
        let whole = |at: PathBuf, size: u64| std::fs::metadata(at).is_ok_and(|m| m.is_file() && m.len() == size);
        let real = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        (note.row == row.id && real(&note.dest) == real(dest) && note.files.iter().all(|(rel, size)| whole(top.join(rel), *size) || whole(dest.join(rel), *size))).then_some(note)
    }
}

/// Why Play cannot start a marked game, with what to press. `row`: its update is
/// still in Downloads.
fn refusal(game: &LibraryGame, row: bool) -> String {
    let title = &game.title;
    if row {
        format!("The last update of {title} stopped halfway, so it cannot start yet. Press Resume or Retry in Downloads to finish it.")
    } else if game.kdn_manifest.is_some() {
        format!("The last update of {title} stopped halfway, so it cannot start yet. Press Reinstall to finish it, or use Verify files in its Properties.")
    } else {
        format!("The last update of {title} stopped halfway, so it cannot start yet. Press Reinstall to finish it.")
    }
}

/// Play's question. "Keep my files" plays the folder as it is, as with a repair
/// that was interrupted (repair.rs `can_launch`).
pub(crate) fn can_launch<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Result<(), String> {
    if game.going_in.is_none() || game.keep_files {
        return Ok(());
    }
    use downloads::Status::*;
    let rows = downloads::rows(app);
    let row = rows.iter().find(|d| d.slug.is_some() && d.slug == game.slug && d.addon.is_none() && !matches!(d.status, Installed | Canceled));
    match row {
        // It is being finished now (downloads.rs, `launch_with`'s own words).
        Some(d) if !matches!(d.status, Paused | Failed) => Err("It is being updated. Press Play once that is done.".into()),
        row => Err(refusal(game, row.is_some())),
    }
}

/// The row that finishes `game` by itself at a start: its own, stopped with
/// files still there to put in. Not one that waits for the player (a question,
/// an archive that failed its check).
fn to_finish<'a>(game: &LibraryGame, rows: &'a [Download]) -> Option<&'a Download> {
    let slug = game.slug.as_deref().filter(|_| game.going_in.is_some() && !game.keep_files)?;
    rows.iter().find(|d| {
        d.slug.as_deref() == Some(slug)
            && d.addon.is_none()
            && !d.ask_folder
            && !d.hash_mismatch
            && matches!(d.status, downloads::Status::Paused | downloads::Status::Failed)
            && (d.staging.as_ref().is_some_and(|s| Path::new(s).is_dir()) || (!d.archive_path.is_empty() && Path::new(&d.archive_path).is_file()))
    })
}

/// Run at start, once downloads and the interrupted updates are read: a game
/// left half put in is finished. One whose build before can be put back
/// (`game_update::interrupted`) is not: that comes first.
pub(crate) fn finish_on_start<R: Runtime>(app: &AppHandle<R>, games: &[LibraryGame], put_back: &[String]) {
    if !games.iter().any(|g| g.going_in.is_some()) {
        return;
    }
    let rows = downloads::rows(app);
    for g in games.iter().filter(|g| !g.slug.as_ref().is_some_and(|s| put_back.contains(s))) {
        let Some(row) = to_finish(g, &rows) else { continue };
        crate::logging::warn("put-in", &format!("{}: its update was cut off halfway; finishing it", g.title));
        if let Err(e) = downloads::requeue(app, &row.id) {
            crate::logging::warn("put-in", &format!("{}: {e}", g.title));
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::downloads::Status;
    use std::sync::{Arc, Mutex};

    fn put_file(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    #[test]
    fn the_mark_comes_before_the_first_file_and_goes_only_when_nothing_went_in() {
        let tmp = tempfile::tempdir().unwrap();
        let (staging, game) = (tmp.path().join(".Game.installing"), tmp.path().join("Game"));
        let marks = Arc::new(Mutex::new(Vec::new()));
        let mark = |stood| {
            let (marks, exe) = (marks.clone(), game.join("game.exe"));
            Mark::told(stood, move |on| marks.lock().unwrap().push((on, std::fs::read_to_string(&exe).unwrap_or_default())))
        };
        let said = || std::mem::take(&mut *marks.lock().unwrap());
        put_file(&game.join("game.exe"), "old");
        put_file(&staging.join("game.exe"), "new");
        put_file(&staging.join(kryoto_depot::install::PROGRESS_FILE), "{}");
        put_file(&staging.join(NOTE), "{}");
        merge(&mark(false), &staging, &game).unwrap();
        assert_eq!(said(), [(true, "old".into())]);
        assert!(STAYS_OUT.iter().all(|n| !game.join(n).exists() && staging.join(n).is_file()), "Kryoto's own records stay out of the game");

        // Only one file, and something is in its place: the game is as it was.
        put_file(&staging.join("locked.pak"), "new");
        put_file(&game.join("locked.pak/inside"), "");
        assert!(merge(&mark(false), &staging, &game).is_err());
        assert_eq!(said().iter().map(|m| m.0).collect::<Vec<_>>(), [true, false]);
        // Half done already before this try: it still is.
        assert!(merge(&mark(true), &staging, &game).is_err());
        assert_eq!(said().iter().map(|m| m.0).collect::<Vec<_>>(), [true]);
        // Something went in before it failed.
        put_file(&staging.join("a.pak"), "new");
        if cfg!(windows) {
            assert!(merge(&mark(false), &staging, &game).is_err());
            assert_eq!(said().iter().map(|m| m.0).collect::<Vec<_>>(), [true]);
        }
    }
    #[test]
    fn a_file_the_new_build_drops_is_kept_when_the_player_changed_it() {
        let tmp = tempfile::tempdir().unwrap();
        let (game, bin) = (tmp.path().join("Game"), tmp.path().join("bin"));
        std::fs::create_dir_all(&bin).unwrap();
        let rels = ["mods/list.txt".to_string(), "old/a.pak".into(), "never-there.txt".into()];
        let fill = || {
            put_file(&game.join("mods/list.txt"), "the player's");
            put_file(&game.join("old/a.pak"), "the release's");
        };
        let mine = |rel: &str| rel == "mods/list.txt";
        fill();
        drop_files(&game, &rels, &mine, &|paths| {
            for p in paths {
                std::fs::rename(p, bin.join(p.file_name().unwrap())).map_err(|e| e.to_string())?;
            }
            Ok(())
        });
        assert_eq!(std::fs::read_to_string(bin.join("list.txt")).unwrap(), "the player's");
        assert!(!bin.join("a.pak").exists() && !game.join("old").exists() && !game.join("mods").exists());
        // No Recycle Bin on that drive: it stays where it is.
        fill();
        drop_files(&game, &rels, &mine, &|_| Err("no bin".into()));
        assert_eq!(std::fs::read_to_string(game.join("mods/list.txt")).unwrap(), "the player's");
        assert!(!game.join("old").exists());
    }

    const STAYS_OUT: [&str; 2] = downloads::STAYS;

    #[test]
    fn an_older_and_a_newer_library_both_read() {
        let marked = LibraryGame { id: "a".into(), going_in: Some("b2".into()), ..Default::default() };
        let json = serde_json::to_value(&marked).unwrap();
        assert_eq!(json["goingIn"], "b2");
        assert_eq!(serde_json::from_value::<LibraryGame>(json).unwrap().going_in.as_deref(), Some("b2"));
        assert!(serde_json::to_value(LibraryGame::default()).unwrap().get("goingIn").is_none(), "nothing new in the file without it");
        // What a version before the field does with it: as this one with a field it does not know.
        let newer: LibraryGame = serde_json::from_str(r#"{"id":"a","title":"A","fromTheFuture":{"x":1}}"#).unwrap();
        assert_eq!((newer.id.as_str(), newer.going_in), ("a", None));
    }

    /// A test app's folders, gone with the test, a failed one too.
    pub(crate) struct Data([PathBuf; 2]);

    impl Drop for Data {
        fn drop(&mut self) {
            for dir in &self.0 {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    /// Its own app data folder, and kryo.to nowhere.
    pub(crate) fn app(name: &str) -> (tauri::App<tauri::test::MockRuntime>, Data) {
        use tauri::Manager;
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().identifier = format!("to.kryo.test.{name}.{}", std::process::id());
        let app = tauri::test::mock_builder().manage(downloads::Downloads::new()).manage(library::Running::default()).build(context).unwrap();
        let data = app.path().app_data_dir().unwrap();
        let made = Data([data.clone(), app.path().app_local_data_dir().unwrap()]);
        let settings = crate::settings::Settings { catalog_endpoint: "http://127.0.0.1:9".into(), ..Default::default() };
        put_file(&data.join("settings.json"), &serde_json::to_string(&settings).unwrap());
        (app, made)
    }

    #[test]
    fn play_waits_until_the_update_is_finished_and_says_how() {
        let (app, _data) = app("put-in-play");
        let h = app.handle();
        let game = LibraryGame { id: "half".into(), title: "Half".into(), slug: Some("half".into()), install_dir: "Z:/none".into(), ..Default::default() };
        library::update(h, |games| {
            games.push(game.clone());
            Ok(())
        })
        .unwrap();
        let now = || (*library::load(h).unwrap()).clone().remove(0);
        assert!(can_launch(h, &now()).is_ok());
        Mark::on(h, Some(&now()), "b2".into()).set.as_ref()(true).unwrap();
        assert_eq!(now().going_in.as_deref(), Some("b2"), "on the disk");
        let why = |g: &LibraryGame| can_launch(h, g).unwrap_err();
        assert!(why(&now()).ends_with("Press Reinstall to finish it."));
        assert!(why(&LibraryGame { kdn_manifest: Some("m".into()), ..now() }).contains("Verify files"));
        downloads::rows_for_test(h, vec![Download { id: "r".into(), slug: Some("half".into()), status: Status::Paused, ..Default::default() }]);
        assert!(why(&now()).contains("Press Resume or Retry in Downloads"));
        downloads::rows_for_test(h, vec![Download { id: "r".into(), slug: Some("half".into()), status: Status::Queued, ..Default::default() }]);
        assert!(why(&now()).contains("being updated"));
        // An add-on's row finishes nothing.
        downloads::rows_for_test(h, vec![Download { id: "r".into(), slug: Some("half".into()), addon: Some("DLC".into()), status: Status::Paused, ..Default::default() }]);
        assert!(why(&now()).contains("Reinstall"));
        assert!(can_launch(h, &LibraryGame { keep_files: true, ..now() }).is_ok());
        // The whole build in: the mark is gone with it.
        library::upsert_installed(h, LibraryGame { version: Some("2".into()), going_in: None, ..game.clone() }).unwrap();
        assert!(now().going_in.is_none() && can_launch(h, &now()).is_ok());
    }

    #[test]
    fn a_start_finishes_only_what_it_can() {
        let tmp = tempfile::tempdir().unwrap();
        let staging = tmp.path().join(".Half.installing");
        std::fs::create_dir_all(&staging).unwrap();
        let game = LibraryGame { slug: Some("half".into()), going_in: Some("b2".into()), ..Default::default() };
        let row = Download { id: "r".into(), slug: Some("half".into()), status: Status::Paused, staging: Some(staging.to_string_lossy().into_owned()), ..Default::default() };
        let finds = |g: &LibraryGame, d: Download| to_finish(g, &[d]).is_some();
        assert!(finds(&game, row.clone()));
        assert!(finds(&game, Download { status: Status::Failed, ..row.clone() }));
        assert!(!finds(&LibraryGame { going_in: None, ..game.clone() }, row.clone()), "whole: a paused update stays the player's to resume");
        assert!(!finds(&LibraryGame { keep_files: true, ..game.clone() }, row.clone()));
        assert!(!finds(&game, Download { staging: None, ..row.clone() }), "nothing here to put in");
        assert!(!finds(&game, Download { staging: Some(tmp.path().join("gone").to_string_lossy().into_owned()), ..row.clone() }));
        assert!(!finds(&game, Download { hash_mismatch: true, ..row.clone() }));
        assert!(!finds(&game, Download { status: Status::Installed, ..row.clone() }));
        assert!(!finds(&game, Download { addon: Some("DLC".into()), ..row.clone() }));
        // The archive is still there: unpacked once more.
        put_file(&tmp.path().join("half.7z"), "archive");
        assert!(finds(&game, Download { staging: None, archive_path: tmp.path().join("half.7z").to_string_lossy().into_owned(), ..row }));
    }

    #[test]
    fn the_only_copy_of_a_build_is_gone_on_from_when_it_is_all_there() {
        let tmp = tempfile::tempdir().unwrap();
        let (staging, dest) = (tmp.path().join(".Half.installing"), tmp.path().join("Half"));
        put_file(&dest.join("a.pak"), "in");
        put_file(&staging.join("Wrapped/game.exe"), "still out");
        let row = Download { id: "r".into(), slug: Some("half".into()), archive_path: tmp.path().join("half.7z").to_string_lossy().into_owned(), ..Default::default() };
        let game = LibraryGame { going_in: Some("b2".into()), ..Default::default() };
        let note = Note { row: "r".into(), dest: dest.clone(), top: "Wrapped".into(), files: vec![("a.pak".into(), 2), ("game.exe".into(), 9)], over_addons: vec![], damaged: vec![], listed: None };
        note.write(&staging).unwrap();
        assert_eq!(Note::of(&row, &staging, &dest, Some(&game)), Some(note));
        assert!(Note::of(&row, &staging, &dest, None).is_some(), "a first install");
        assert!(Note::of(&row, &staging, &dest, Some(&LibraryGame::default())).is_none(), "the build before was put back since");
        assert!(Note::of(&Download { id: "other".into(), ..row.clone() }, &staging, &dest, Some(&game)).is_none());
        assert!(Note::of(&row, &staging, &tmp.path().join("Moved"), Some(&game)).is_none());
        put_file(&dest.join("a.pak"), "cut");
        assert!(Note::of(&row, &staging, &dest, Some(&game)).is_none(), "a file is not whole");
        put_file(&dest.join("a.pak"), "in");
        put_file(Path::new(&row.archive_path), "archive");
        assert!(Note::of(&row, &staging, &dest, Some(&game)).is_none(), "the archive is there: unpacked again instead");
    }
}
