//! Game updates that can be undone.
//!
//! An update is a newer Kryoto release unpacked over the installed game
//! (`downloads::install`): the files it ships replace the old ones, and
//! everything else in the folder (saves, settings the game wrote next to
//! itself) stays. Releases are single archives, so there is no smaller "only
//! the changed files" download to be had; what this module adds is the safety
//! net around the merge:
//!
//!   * Before anything is replaced, each file the update will overwrite is
//!     copied to the backup folder the player chose, and the files it will
//!     add are listed. Both go in a journal next to the copies.
//!   * If the merge fails, the journal puts the old files back and removes
//!     the added ones, and the game is left as it was.
//!   * If Kryoto is closed or crashes in the middle, the journal is still
//!     marked `applying`, and the next start rolls it back the same way.
//!   * After a successful update, "Undo update" restores the previous build
//!     from the same journal.
//!
//! The journals are listed in `update-backups.json` in the app's data folder,
//! newest per game, since the backup folder is the player's and can be
//! anywhere.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Copies made, merge running (or interrupted).
    Applying,
    /// The new build is in place; the copies can undo it.
    Applied,
    /// Put back, after a failure, an interruption or "Undo update".
    RolledBack,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Journal {
    pub slug: String,
    pub title: String,
    /// The game's folder.
    pub dest: String,
    /// Where the copies are: `<backup root>/<game>-<time>/`.
    pub dir: String,
    pub from_version: Option<String>,
    pub to_version: Option<String>,
    /// Relative paths the update overwrote; their old copies are under `dir/files`.
    pub replaced: Vec<String>,
    /// Relative paths the update created; removed on rollback.
    pub added: Vec<String>,
    pub bytes: u64,
    pub created_at: i64,
    pub state: State,
    /// The backup this one takes over from, until this update is in for good.
    #[serde(default)]
    pub previous: Option<String>,
    /// The KDN manifest of the build it replaced (kdn.rs); none for an archive's.
    #[serde(default)]
    pub from_manifest: Option<String>,
    /// The DLC and languages it had before, when this changed which ones are
    /// installed (kdn.rs `kdn_set_parts`). Undo ticks them again from `before`.
    #[serde(default)]
    pub from_parts: Option<Vec<String>>,
    /// Files it changed underneath an add-on that has its own version of them
    /// (addons.rs `Under`). What the add-on kept before is in `dir/under`.
    #[serde(default)]
    pub under: Vec<crate::addons::Kept>,
    /// The library entry's side of the old build, which Undo puts back too.
    /// None on a journal from before Kryoto kept it: Undo then only puts back
    /// the version number.
    #[serde(default)]
    pub before: Option<Before>,
}

/// What the library said about the build an update replaces: which file Play
/// starts and which upload it is. Undo put the old files back and left these on
/// the new build, so a game whose exe had been renamed no longer started, and
/// Repair and the update check took the old files for the new build's.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    /// The install folder, relative to the game's folder (`dest`), `/`-separated.
    pub place: String,
    pub executable: String,
    pub default_args: String,
    pub entries: Vec<crate::launch::LaunchEntry>,
    pub preferred_entry: Option<usize>,
    pub source: Option<String>,
    pub build_sha: Option<String>,
    pub unverified: bool,
    pub pinned_version: Option<String>,
    pub steam_branch: Option<String>,
    /// Which KDN build it was, with the DLC and languages it had.
    pub kdn_manifest: Option<String>,
    pub kdn_inside: String,
    pub kdn_parts: Vec<String>,
}

impl Before {
    pub fn of(game: &crate::library::LibraryGame, dest: &Path) -> Before {
        let install = dunce::canonicalize(&game.install_dir).unwrap_or_else(|_| PathBuf::from(&game.install_dir));
        let dest = dunce::canonicalize(dest).unwrap_or_else(|_| dest.to_path_buf());
        Before {
            place: install.strip_prefix(&dest).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default(),
            executable: game.executable.clone(),
            default_args: game.default_args.clone(),
            entries: game.entries.clone(),
            preferred_entry: game.preferred_entry,
            source: game.source.clone(),
            build_sha: game.build_sha.clone(),
            unverified: game.unverified,
            pinned_version: game.pinned_version.clone(),
            steam_branch: game.steam_branch.clone(),
            kdn_manifest: game.kdn_manifest.clone(),
            kdn_inside: game.kdn_inside.clone(),
            kdn_parts: game.kdn_parts.clone(),
        }
    }

    /// The old build's files are back in `dest`: the entry follows them.
    fn put_back(&self, game: &mut crate::library::LibraryGame, dest: &Path) {
        game.default_args = self.default_args.clone();
        game.entries = self.entries.clone();
        game.preferred_entry = self.preferred_entry;
        game.source = self.source.clone();
        game.build_sha = self.build_sha.clone();
        game.unverified = self.unverified;
        game.pinned_version = self.pinned_version.clone();
        game.steam_branch = self.steam_branch.clone();
        game.kdn_manifest = self.kdn_manifest.clone();
        game.kdn_inside = self.kdn_inside.clone();
        game.kdn_parts = self.kdn_parts.clone();
        game.executable = self.executable.clone();
        // Only where that exe really is.
        let install = if self.place.is_empty() { dest.to_path_buf() } else { dest.join(&self.place) };
        if !self.executable.is_empty() && install.join(&self.executable).is_file() {
            game.install_dir = dunce::simplified(&install).to_string_lossy().into_owned();
        }
    }
}

impl Journal {
    fn path(&self) -> PathBuf {
        Path::new(&self.dir).join("journal.json")
    }

    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_whole(&self.path(), text.as_bytes()).map_err(|e| format!("Writing the update journal failed: {}", crate::logging::why(&e)))
    }

    pub fn load(dir: &Path) -> Option<Journal> {
        serde_json::from_slice(&std::fs::read(dir.join("journal.json")).ok()?).ok()
    }
}

/// The old one or the new one, never half of either, and on the disk: what is
/// written here is what a start after a power cut goes by.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    crate::library::write_synced(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Every file under `root`, as `/`-separated paths relative to it.
fn files(root: &Path) -> Vec<String> {
    // Kryoto's own records at its top never go into the game (`move_tree`).
    let stays = |rel: &str| crate::downloads::STAYS.contains(&rel);
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for entry in read.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(path),
                Ok(_) => {
                    if let Ok(rel) = path.strip_prefix(root) {
                        out.push(rel.to_string_lossy().replace('\\', "/"));
                        if out.last().is_some_and(|rel| stays(rel)) {
                            out.pop();
                        }
                    }
                }
                Err(_) => {}
            }
        }
    }
    out.sort();
    out
}

/// What merging `staging` into `dest` will overwrite and what it will add.
pub fn plan(staging: &Path, dest: &Path) -> (Vec<String>, Vec<String>) {
    files(staging).into_iter().partition(|rel| dest.join(rel).is_file())
}

fn safe(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(60)
        .collect()
}

pub struct Prepare<'a> {
    pub slug: &'a str,
    pub title: &'a str,
    pub staging: &'a Path,
    pub dest: &'a Path,
    pub backup_root: &'a Path,
    pub from_version: Option<String>,
    pub to_version: Option<String>,
}

/// Copy what the update will replace and write the journal, before the merge.
/// Fails without touching the game when the copies cannot all be made.
pub fn prepare(p: Prepare) -> Result<Journal, String> {
    prepare_with(p, &[], None)
}

/// `prepare` for a KDN update, which also deletes the files the new build no
/// longer has (`removed`): they are copied like the replaced ones, so Undo
/// brings them back.
pub fn prepare_with(p: Prepare, removed: &[String], from_manifest: Option<String>) -> Result<Journal, String> {
    let (mut replaced, added) = plan(p.staging, p.dest);
    replaced.extend(removed.iter().filter(|r| p.dest.join(r).is_file()).cloned());
    // A file the update has a folder for goes too, whoever says so.
    let in_the_way: std::collections::BTreeSet<String> = added
        .iter()
        .flat_map(|rel| rel.match_indices('/').map(|(at, _)| &rel[..at]))
        .filter(|dir| p.dest.join(dir).is_file() && !replaced.iter().any(|r| r == dir))
        .map(str::to_string)
        .collect();
    replaced.extend(in_the_way);
    let now = chrono_like_now();
    let dir = p.backup_root.join(format!("{}-{}", safe(p.title), now));
    let files_dir = dir.join("files");
    std::fs::create_dir_all(&files_dir)
        .map_err(|e| format!("The backup folder {} cannot be written: {e}", p.backup_root.display()))?;
    let bytes: u64 = replaced
        .iter()
        .filter_map(|r| std::fs::metadata(p.dest.join(r)).ok())
        .map(|m| m.len())
        .sum();
    crate::storage::check_room(&dir, bytes, p.title)?;
    for rel in &replaced {
        let to = files_dir.join(rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Backing up {rel} failed: {e}"))?;
        }
        std::fs::copy(p.dest.join(rel), &to).map_err(|e| {
            let _ = std::fs::remove_dir_all(&dir);
            format!("Backing up {rel} failed, so the update was not applied: {e}")
        })?;
    }
    // On the disk before the first original is written over.
    crate::library::flush_all(replaced.iter().map(|rel| files_dir.join(rel)).collect()).map_err(|e| {
        let _ = std::fs::remove_dir_all(&dir);
        format!("Backing up {} failed, so the update was not applied: {e}", p.title)
    })?;
    let journal = Journal {
        slug: p.slug.to_string(),
        title: p.title.to_string(),
        dest: p.dest.to_string_lossy().into_owned(),
        dir: dir.to_string_lossy().into_owned(),
        from_version: p.from_version,
        to_version: p.to_version,
        replaced,
        added,
        bytes,
        created_at: now,
        state: State::Applying,
        previous: None,
        from_manifest,
        from_parts: None,
        under: Vec::new(),
        before: None,
    };
    journal.save()?;
    Ok(journal)
}

/// Put the game back the way the journal found it. Safe to run twice.
pub fn restore(journal: &mut Journal) -> Result<(), String> {
    let dest = PathBuf::from(&journal.dest);
    let files_dir = Path::new(&journal.dir).join("files");
    let mut failed = Vec::new();
    let mut written = Vec::new();
    for rel in &journal.added {
        let path = dest.join(rel);
        if path.is_file() && std::fs::remove_file(&path).is_err() {
            failed.push(rel.clone());
        }
    }
    for rel in &journal.replaced {
        let from = files_dir.join(rel);
        let to = dest.join(rel);
        if let Some(parent) = to.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        // The update had a folder where this file was: empty now, it goes.
        if to.is_dir() {
            remove_empty_folders(&to);
        }
        // A file marked read-only is not written over, only replaced. One that
        // is in use is often why the update stopped: it is still as it was.
        if std::fs::copy(&from, &to).or_else(|_| std::fs::remove_file(&to).and_then(|()| std::fs::copy(&from, &to))).is_ok() {
            written.push(to);
        } else if !same_bytes(&from, &to) {
            failed.push(rel.clone());
        }
    }
    // The copies go once the journal says so (`step_back`): the files first. Also
    // when some failed, since the next try may find these right and in use.
    let flushed = crate::library::flush_all(written);
    if !failed.is_empty() {
        return Err(format!(
            "{} file(s) could not be put back ({}{}). The copies are in {}.",
            failed.len(),
            failed[0],
            if failed.len() > 1 { " and more" } else { "" },
            files_dir.display()
        ));
    }
    flushed?;
    journal.state = State::RolledBack;
    journal.save()
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    let read = |p: &Path| Some((std::fs::metadata(p).ok()?.len(), std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(p).ok()?)));
    let (Some((a_len, mut a)), Some((b_len, mut b))) = (read(a), read(b)) else { return false };
    if a_len != b_len {
        return false;
    }
    use std::io::BufRead;
    loop {
        let (Ok(x), Ok(y)) = (a.fill_buf(), b.fill_buf()) else { return false };
        let n = x.len().min(y.len());
        if x[..n] != y[..n] {
            return false;
        }
        if n == 0 {
            return x.len() == y.len();
        }
        a.consume(n);
        b.consume(n);
    }
}

/// `dir` and the folders in it, as far as they hold no file.
fn remove_empty_folders(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            remove_empty_folders(&entry.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
}

fn chrono_like_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ---- The index: newest journal per game ------------------------------------

fn index_path(data_dir: &Path) -> PathBuf {
    data_dir.join("update-backups.json")
}

fn read_index(data_dir: &Path) -> std::collections::BTreeMap<String, String> {
    std::fs::read(index_path(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Make this the game's newest. Says which backup it takes over from.
pub fn remember(data_dir: &Path, journal: &Journal) -> Option<String> {
    let mut index = read_index(data_dir);
    let previous = index.insert(journal.slug.clone(), journal.dir.clone());
    write_index(data_dir, &index);
    previous.filter(|p| *p != journal.dir)
}

fn write_index(data_dir: &Path, index: &std::collections::BTreeMap<String, String>) {
    if let Ok(text) = serde_json::to_string_pretty(index) {
        let _ = std::fs::create_dir_all(data_dir);
        let _ = write_whole(&index_path(data_dir), text.as_bytes());
    }
}

/// A backup folder, when it really is this game's.
fn remove_backup(dir: &str, slug: &str) {
    if Journal::load(Path::new(dir)).is_some_and(|j| j.slug == slug) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The update is in for good, so the backup before it can never be used: Undo
/// goes back one. Every update of a big game left a copy that nothing listed
/// and nothing deleted.
pub fn drop_previous(journal: &Journal) {
    let (Some(dir), slug) = (journal.previous.clone(), journal.slug.clone()) else { return };
    std::thread::spawn(move || remove_backup(&dir, &slug));
}

/// This update did not go in and the game is back on the build it had: Undo is
/// for the update before it again, and this one's copies are of files the game
/// has. Its journal stayed the game's newest, so that Undo was gone, and the
/// backup it pointed at was never used or deleted again.
pub fn step_back(data_dir: &Path, journal: &Journal) {
    let mut index = read_index(data_dir);
    if index.get(&journal.slug) != Some(&journal.dir) {
        return;
    }
    match &journal.previous {
        Some(dir) => index.insert(journal.slug.clone(), dir.clone()),
        None => index.remove(&journal.slug),
    };
    write_index(data_dir, &index);
    remove_backup(&journal.dir, &journal.slug);
}

/// The game was uninstalled: its backup has nothing left to go back to.
pub fn forget(data_dir: &Path, slug: &str) {
    let mut index = read_index(data_dir);
    if let Some(dir) = index.remove(slug) {
        write_index(data_dir, &index);
        remove_backup(&dir, slug);
    }
}

/// A put-in that was cut off is about to be finished instead of taken back
/// (put_in.rs), so its journal must never be rolled back over the new build:
/// one still at "applying", or on a drive that is not connected now.
pub fn forget_unfinished(data_dir: &Path, slug: &str) {
    let Some(dir) = read_index(data_dir).get(slug).cloned() else { return };
    if Journal::load(Path::new(&dir)).is_none_or(|j| j.state == State::Applying) {
        forget(data_dir, slug);
    }
}

/// The newest journal for a game, if its copies are still where they were.
pub fn latest(data_dir: &Path, slug: &str) -> Option<Journal> {
    let dir = read_index(data_dir).get(slug)?.clone();
    Journal::load(Path::new(&dir))
}

/// Updates that never finished (closed or crashed mid-merge).
pub fn interrupted(data_dir: &Path) -> Vec<Journal> {
    read_index(data_dir).into_values().filter_map(|dir| Journal::load(Path::new(&dir))).filter(|j| j.state == State::Applying).collect()
}

/// Roll one of those back, with the game held: read again first, since whatever
/// had the game until now may have put it back or updated it. None when so.
fn recover(data_dir: &Path, found: &Journal) -> Option<(Journal, Result<(), String>)> {
    let mut j = latest(data_dir, &found.slug).filter(|j| j.dir == found.dir && j.state == State::Applying)?;
    let res = restore(&mut j);
    Some((j, res))
}

#[cfg(test)]
fn recover_interrupted(data_dir: &Path) -> Vec<(Journal, Result<(), String>)> {
    interrupted(data_dir).iter().filter_map(|j| recover(data_dir, j)).collect()
}

// ---- The app's side ---------------------------------------------------------

use tauri::{AppHandle, Emitter, Manager, Runtime};

pub fn data_dir<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Run once at start: an update that was cut off mid-merge is rolled back,
/// and the player is told, rather than finding a half-old, half-new game.
pub fn recover_on_start<R: Runtime>(app: &AppHandle<R>) {
    let data = data_dir(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let library = crate::library::load(&app);
        let cut_off = interrupted(&data);
        let put_back: Vec<String> = cut_off.iter().map(|j| j.slug.clone()).collect();
        for found in cut_off {
            let games = library.as_ref().map(|g| g.as_slice()).unwrap_or(&[]);
            let id = games.iter().find(|g| g.slug.as_deref() == Some(found.slug.as_str())).map_or_else(|| found.slug.clone(), |g| g.id.clone());
            let (app, data) = (app.clone(), data.clone());
            crate::busy::when_free(id, PathBuf::from(&found.dest), "being put back as it was", move || put_back_on_start(&app, &data, &found));
        }
        // A library that could not be read does not say which games are gone.
        match library {
            Ok(games) => {
                crate::addons::recover_on_start(&app, &games);
                crate::put_in::finish_on_start(&app, &games, &put_back);
            }
            Err(e) => crate::logging::warn("addons", &format!("the library could not be read, so cut-off add-ons wait: {e}")),
        }
    });
}

fn put_back_on_start<R: Runtime>(app: &AppHandle<R>, data: &Path, found: &Journal) {
    let Some((j, res)) = recover(data, found) else { return };
    if res.is_ok() {
        let _ = crate::library::update(app, |games| {
            library_back(games, &j, Path::new(&j.dest));
            Ok(())
        });
        // A community update's record is of the build that just left.
        if let Some(g) = crate::library::load(app).ok().and_then(|games| games.iter().find(|g| g.slug.as_deref() == Some(j.slug.as_str())).cloned()) {
            crate::community_offer::update_undone(Path::new(&g.install_dir), j.to_version.as_deref());
        }
        // Its add-ons' copies of the files it wrote over are back too.
        crate::addons::update_undone(app, &j);
        step_back(data, &j);
    } else {
        // Some of it is back and some is not: not to be played as it is.
        let _ = crate::library::update(app, |games| {
            if let Some(g) = games.iter_mut().find(|g| g.slug.as_deref() == Some(j.slug.as_str())) {
                g.going_in = Some(j.from_version.clone().unwrap_or_default());
            }
            Ok(())
        });
    }
    let (title, body) = match &res {
        Ok(()) => (
            format!("{} was put back", j.title),
            "Its update was interrupted, so the previous build was restored from your backup.".to_string(),
        ),
        Err(e) => (format!("{} needs a repair", j.title), format!("Its update was interrupted. {e}")),
    };
    crate::logging::error("game-update", &format!("{}: interrupted update, {}", j.title, res.as_ref().err().map(String::as_str).unwrap_or("rolled back")));
    let _ = app.emit("notify", crate::downloads::Notice::new(&title, &body, None));
}

/// The undo on offer for a game: its last update's journal, while the copies exist.
#[derive(Serialize)]
pub struct BackupInfo {
    pub from_version: Option<String>,
    pub to_version: Option<String>,
    pub created_at: i64,
    pub files: usize,
    pub bytes: u64,
    pub dir: String,
    pub state: State,
    /// It changed which DLC and languages are installed, not the build.
    pub parts: bool,
}

#[tauri::command]
pub fn game_update_backup(app: AppHandle, slug: String) -> Option<BackupInfo> {
    let j = latest(&data_dir(&app), &slug)?;
    Path::new(&j.dir).join("files").is_dir().then(|| BackupInfo {
        from_version: j.from_version.clone(),
        to_version: j.to_version.clone(),
        created_at: j.created_at,
        files: j.replaced.len() + j.added.len(),
        bytes: j.bytes,
        dir: j.dir.clone(),
        state: j.state.clone(),
        parts: j.from_parts.is_some() && j.from_version == j.to_version,
    })
}

/// Where the update's files are now: the folder it wrote them into, while the
/// game is still in it. Moved since, the game's folder in its new library (`top`),
/// or the folder the game itself is in (`install`) when that is the one with
/// the update's files. The files went to the folder a moved game had left; and
/// a game a folder deeper than its own got them in the wrong one of the two.
/// The one with more of them, not all: a KDN update also lists files it deleted.
fn place_now(j: &Journal, install: &Path, top: PathBuf) -> PathBuf {
    let real = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let was = Path::new(&j.dest);
    if was.is_dir() && real(install).starts_with(real(was)) {
        return was.to_path_buf();
    }
    let holds = |d: &Path| j.replaced.iter().chain(&j.added).filter(|rel| d.join(rel).is_file()).count();
    if holds(install) > holds(&top) {
        return install.to_path_buf();
    }
    top
}

/// The library's side of putting a build back: the game is on the version its
/// files are again, and starts the way that build did.
fn library_back(games: &mut [crate::library::LibraryGame], j: &Journal, dest: &Path) {
    let Some(g) = games.iter_mut().find(|g| g.slug.as_deref() == Some(j.slug.as_str())) else { return };
    g.version = j.from_version.clone();
    g.going_in = None;
    if let Some(before) = &j.before {
        before.put_back(g, dest);
    }
}

/// Undo the last update: the old files back, the added ones gone, and the
/// library back on the old version (so the update is offered again).
#[tauri::command(async)]
pub fn game_update_undo<R: Runtime>(app: AppHandle<R>, slug: String) -> Result<(), String> {
    let mut j = latest(&data_dir(&app), &slug).ok_or("There is no backup of this game's last update.")?;
    if j.state != State::Applied {
        return Err("This update was already undone.".into());
    }
    let games = crate::library::load(&app)?;
    let game = games.iter().find(|g| g.slug.as_deref() == Some(slug.as_str())).ok_or("That game is no longer in the library.")?;
    let _busy = crate::busy::enter(&game.id, "going back to its previous build")?;
    if crate::library::is_running(&app, &game.id) {
        return Err("Close the game first.".into());
    }
    let folders = crate::settings::all_folders(&crate::settings::load(&app));
    let install = PathBuf::from(&game.install_dir);
    let top = crate::storage::game_folder(&folders, game).unwrap_or_else(|| install.clone());
    let dest = place_now(&j, &install, top);
    if !dest.is_dir() {
        return Err("The game's folder cannot be found.".into());
    }
    j.dest = dunce::simplified(&dest).to_string_lossy().into_owned();
    restore(&mut j)?;
    // A community update's record is of the build that just left.
    crate::community_offer::update_undone(&install, j.to_version.as_deref());
    crate::library::update(&app, |games| {
        library_back(games, &j, &dest);
        Ok(())
    })?;
    // The add-ons' copies of the files the update wrote over are back: theirs again.
    crate::addons::update_undone(&app, &j);
    let _ = app.emit("library-changed", ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kryoto-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: PathBuf, body: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn setup(d: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let game = d.join("Game");
        write(game.join("Game.exe"), b"v1");
        write(game.join("Data/level.bin"), b"L1");
        write(game.join("save.dat"), b"mine");
        let staging = d.join("staging");
        write(staging.join("Game.exe"), b"v2");
        write(staging.join("Data/level.bin"), b"L2");
        write(staging.join("Data/new.pak"), b"N");
        (game, staging, d.join("backups"))
    }

    fn prep<'a>(game: &'a Path, staging: &'a Path, root: &'a Path) -> Prepare<'a> {
        Prepare {
            slug: "game",
            title: "The Game: Deluxe",
            staging,
            dest: game,
            backup_root: root,
            from_version: Some("1.0".into()),
            to_version: Some("1.1".into()),
        }
    }

    #[test]
    fn backs_up_only_what_the_update_replaces() {
        let d = scratch("plan");
        let (game, staging, root) = setup(&d);
        let j = prepare(prep(&game, &staging, &root)).unwrap();
        assert_eq!(j.replaced, vec!["Data/level.bin", "Game.exe"]);
        assert_eq!(j.added, vec!["Data/new.pak"]);
        assert_eq!(j.state, State::Applying);
        let files = Path::new(&j.dir).join("files");
        assert_eq!(std::fs::read(files.join("Game.exe")).unwrap(), b"v1");
        assert!(!files.join("save.dat").exists(), "saves are not part of the update, so not copied");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_rollback_puts_the_old_build_back_and_keeps_saves() {
        let d = scratch("undo");
        let (game, staging, root) = setup(&d);
        let mut j = prepare(prep(&game, &staging, &root)).unwrap();
        crate::downloads::move_tree(&staging, &game).unwrap();
        std::fs::write(game.join("save.dat"), b"played after the update").unwrap();
        assert_eq!(std::fs::read(game.join("Game.exe")).unwrap(), b"v2");
        restore(&mut j).unwrap();
        assert_eq!(std::fs::read(game.join("Game.exe")).unwrap(), b"v1");
        assert_eq!(std::fs::read(game.join("Data/level.bin")).unwrap(), b"L1");
        assert!(!game.join("Data/new.pak").exists());
        assert_eq!(std::fs::read(game.join("save.dat")).unwrap(), b"played after the update");
        assert_eq!(Journal::load(Path::new(&j.dir)).unwrap().state, State::RolledBack);
        // Twice is harmless.
        restore(&mut j).unwrap();
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_interrupted_update_is_rolled_back_on_the_next_start() {
        let d = scratch("crash");
        let (game, staging, root) = setup(&d);
        let data = d.join("appdata");
        let j = prepare(prep(&game, &staging, &root)).unwrap();
        remember(&data, &j);
        // Half a merge: one file replaced, then the app died.
        std::fs::write(game.join("Game.exe"), b"v2").unwrap();
        let done = recover_interrupted(&data);
        assert_eq!(done.len(), 1);
        assert!(done[0].1.is_ok());
        assert_eq!(std::fs::read(game.join("Game.exe")).unwrap(), b"v1");
        assert!(recover_interrupted(&data).is_empty(), "nothing left to recover");
        // Found at the start, and updated by the time it is its turn: left alone.
        let mut newer = prepare(Prepare { title: "The Game", ..prep(&game, &staging, &root) }).unwrap();
        remember(&data, &newer);
        assert!(recover(&data, &j).is_none(), "that journal is not the game's newest any more");
        newer.state = State::Applied;
        newer.save().unwrap();
        assert!(recover(&data, &newer).is_none(), "and this one finished");
        remember(&data, &j);
        assert_eq!(latest(&data, "game").unwrap().state, State::RolledBack);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn only_the_newest_backup_is_kept_and_it_goes_with_the_game() {
        let d = scratch("prune");
        let (game, staging, root) = setup(&d);
        let data = d.join("appdata");
        // Another title for a folder of its own: two in one second would share.
        let first = prepare(Prepare { title: "The Game", ..prep(&game, &staging, &root) }).unwrap();
        assert_eq!(remember(&data, &first), None);
        let mut second = prepare(prep(&game, &staging, &root)).unwrap();
        second.previous = remember(&data, &second);
        assert_eq!(second.previous.as_deref(), Some(first.dir.as_str()));
        remove_backup(second.previous.as_deref().unwrap(), &second.slug);
        assert!(!Path::new(&first.dir).exists());
        assert!(Path::new(&second.dir).exists());
        // Somebody else's folder, named by a damaged index, is left alone.
        remove_backup(&second.dir, "another-game");
        assert!(Path::new(&second.dir).exists());
        forget(&data, "game");
        assert!(!Path::new(&second.dir).exists());
        assert!(latest(&data, "game").is_none());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_update_that_did_not_go_in_leaves_the_undo_before_it() {
        let d = scratch("stepback");
        let (game, staging, root) = setup(&d);
        let data = d.join("appdata");
        // Another title for a folder of its own: two in one second would share.
        let mut first = prepare(Prepare { title: "The Game", ..prep(&game, &staging, &root) }).unwrap();
        remember(&data, &first);
        crate::downloads::move_tree(&staging, &game).unwrap();
        first.state = State::Applied;
        first.save().unwrap();
        // The next one is cut off, and put back at the next start.
        write(staging.join("Game.exe"), b"v3");
        let mut second = prepare(prep(&game, &staging, &root)).unwrap();
        second.previous = remember(&data, &second);
        second.save().unwrap();
        let (j, res) = recover_interrupted(&data).remove(0);
        res.unwrap();
        step_back(&data, &j);
        let mut undo = latest(&data, "game").expect("the first update's Undo is still there");
        assert_eq!((undo.dir.as_str(), undo.state.clone()), (first.dir.as_str(), State::Applied));
        assert!(!Path::new(&second.dir).exists(), "and the second's copies are gone");
        restore(&mut undo).unwrap();
        assert_eq!(std::fs::read(game.join("Game.exe")).unwrap(), b"v1");
        // With none before it there is nothing to undo.
        let only = prepare(prep(&game, &staging, &root)).unwrap();
        write_index(&data, &Default::default());
        remember(&data, &only);
        step_back(&data, &only);
        assert!(latest(&data, "game").is_none() && !Path::new(&only.dir).exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn undo_puts_back_a_read_only_file() {
        let d = scratch("readonly");
        let (game, staging, root) = setup(&d);
        let locked = |path: PathBuf, on: bool| {
            let mut p = std::fs::metadata(&path).unwrap().permissions();
            p.set_readonly(on);
            std::fs::set_permissions(path, p).unwrap();
        };
        locked(game.join("Game.exe"), true);
        let mut j = prepare(prep(&game, &staging, &root)).unwrap();
        crate::downloads::move_tree(&staging, &game).unwrap();
        locked(game.join("Data/level.bin"), true);
        restore(&mut j).unwrap();
        assert_eq!(std::fs::read(game.join("Game.exe")).unwrap(), b"v1");
        assert_eq!(std::fs::read(game.join("Data/level.bin")).unwrap(), b"L1");
        // Killed while it put files back, and asked again: the first are there already, read-only.
        restore(&mut j).unwrap();
        locked(game.join("Game.exe"), false);
        locked(game.join("Data/level.bin"), false);
        locked(Path::new(&j.dir).join("files/Game.exe"), false);
        let _ = std::fs::remove_dir_all(d);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_in_use_that_never_changed_is_no_failure() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = scratch("in-use");
        let (game, staging, root) = setup(&d);
        // Others may read it, as with a program that runs.
        let running = std::fs::OpenOptions::new().read(true).share_mode(1).open(game.join("Game.exe")).unwrap();
        let mut j = prepare(prep(&game, &staging, &root)).unwrap();
        assert!(crate::downloads::move_tree(&staging, &game).is_err());
        restore(&mut j).unwrap();
        assert_eq!(std::fs::read(game.join("Data/level.bin")).unwrap(), b"L1");
        drop(running);
        // One that did change and cannot be written is one.
        std::fs::write(game.join("Game.exe"), b"v2").unwrap();
        let running = std::fs::OpenOptions::new().read(true).share_mode(1).open(game.join("Game.exe")).unwrap();
        assert!(restore(&mut j).unwrap_err().contains("Game.exe"));
        drop(running);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_file_the_update_makes_a_folder_of_comes_back() {
        let d = scratch("folder");
        let (game, staging, root) = setup(&d);
        write(game.join("mods"), b"a file");
        write(staging.join("mods/base/a.pak"), b"in a folder");
        let mut j = prepare(prep(&game, &staging, &root)).unwrap();
        crate::downloads::move_tree(&staging, &game).unwrap();
        assert_eq!(std::fs::read(game.join("mods/base/a.pak")).unwrap(), b"in a folder");
        restore(&mut j).unwrap();
        assert_eq!(std::fs::read(game.join("mods")).unwrap(), b"a file");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn undo_writes_where_the_update_did() {
        let d = scratch("place");
        let (game, staging, root) = setup(&d);
        // The update went into the game's own folder, a level below the top one.
        let top = d.join("Top");
        let inner = top.join("Inner");
        std::fs::create_dir_all(&top).unwrap();
        std::fs::rename(&game, &inner).unwrap();
        let j = prepare(prep(&inner, &staging, &root)).unwrap();
        crate::downloads::move_tree(&staging, &inner).unwrap();
        assert_eq!(place_now(&j, &inner, top.clone()), inner);
        // Moved to another library since: the same folder there.
        let moved = d.join("Other/Top");
        std::fs::create_dir_all(d.join("Other")).unwrap();
        std::fs::rename(&top, &moved).unwrap();
        assert_eq!(place_now(&j, &moved.join("Inner"), moved.clone()), moved.join("Inner"));
        // The same when the update also deleted a file (KDN's do).
        let gone = Journal { replaced: j.replaced.iter().cloned().chain(["Data/dropped.bin".into()]).collect(), ..j.clone() };
        assert_eq!(place_now(&gone, &moved.join("Inner"), moved.clone()), moved.join("Inner"));
        // And one that went into the top folder, with the game deeper in it.
        let j = Journal { dest: d.join("gone").to_string_lossy().into_owned(), replaced: vec!["Inner/Game.exe".into()], added: vec![], ..j };
        assert_eq!(place_now(&j, &moved.join("Inner"), moved.clone()), moved);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_unwritable_backup_folder_stops_the_update_before_anything_changes() {
        let d = scratch("nofolder");
        let (game, staging, _) = setup(&d);
        // A file where the folder should be.
        let blocked = d.join("blocked");
        std::fs::write(&blocked, b"x").unwrap();
        assert!(prepare(prep(&game, &staging, &blocked)).is_err());
        assert_eq!(std::fs::read(game.join("Game.exe")).unwrap(), b"v1");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn undo_puts_the_librarys_side_of_the_old_build_back() {
        let d = scratch("before");
        let game = d.join("Game");
        write(game.join("bin/Old.exe"), b"v1");
        let old = crate::library::LibraryGame {
            install_dir: game.join("bin").to_string_lossy().into_owned(),
            executable: "Old.exe".into(),
            default_args: "-old".into(),
            build_sha: Some("aa".repeat(32)),
            source: Some("Steam".into()),
            kdn_manifest: Some("old-build".into()),
            kdn_inside: "bin".into(),
            kdn_parts: vec!["german".into()],
            ..Default::default()
        };
        let before = Before::of(&old, &game);
        assert_eq!(before.place, "bin");
        // The update moved the exe, and is another upload.
        let mut now = crate::library::LibraryGame {
            install_dir: game.to_string_lossy().into_owned(),
            executable: "New.exe".into(),
            build_sha: Some("bb".repeat(32)),
            pinned_version: Some("2".into()),
            kdn_manifest: Some("new-build".into()),
            kdn_parts: vec!["french".into()],
            ..Default::default()
        };
        now.slug = Some("game".into());
        now.version = Some("1.1".into());
        // Through the journal's file, as a restart reads it.
        let staging = d.join("staging");
        write(staging.join("New.exe"), b"v2");
        let mut j = prepare(prep(&game, &staging, &d.join("backups"))).unwrap();
        j.before = Some(before);
        j.save().unwrap();
        let j = Journal::load(Path::new(&j.dir)).unwrap();
        let mut games = [now];
        library_back(&mut games, &j, &game);
        let [now] = games;
        assert_eq!(now.version.as_deref(), Some("1.0"));
        assert_eq!((now.executable.as_str(), now.default_args.as_str()), ("Old.exe", "-old"));
        assert_eq!((now.build_sha, now.pinned_version, now.source), (old.build_sha, None, old.source));
        assert_eq!((now.kdn_manifest, now.kdn_inside, now.kdn_parts), (old.kdn_manifest, old.kdn_inside, old.kdn_parts));
        assert!(Path::new(&now.install_dir).join(&now.executable).is_file());
        let _ = std::fs::remove_dir_all(d);
    }
}
