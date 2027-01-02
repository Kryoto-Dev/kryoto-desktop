//! Add-ons: a game's extra files from kryo.to - a language pack, the Online
//! add-on - put into the installed game, and taken out again.
//!
//! An add-on is added from its game's Add-ons & DLC card (`addons_get`: the
//! link is minted for this PC and the row knows its game), or downloaded like
//! any release from the Store's download window. When the finished file is one
//! of the game's add-ons (`downloads::match_file`), it is unpacked into the
//! game's own folder instead of a new one, and every file it wrote is recorded. A file it
//! replaces is first moved aside, into a hidden folder beside the game's
//! (`.<game>.kryoto-addons`: same drive, and outside the game, where nothing
//! that looks through its files can take an original for the game's own).
//! Undo deletes exactly the files it wrote and puts those back, so taking a DLC
//! out leaves the game as it was before.

use crate::downloads::{self, Status};
use crate::library::{self, LibraryGame};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Runtime};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstalledAddon {
    /// Its name on kryo.to, e.g. "Japanese language pack".
    pub label: String,
    /// The archive it came from.
    pub file: String,
    /// Every file it wrote, relative to the game's folder.
    pub files: Vec<String>,
    /// The game's files it replaced, kept under `backup_dir` for Undo.
    pub replaced: Vec<String>,
    pub installed_at: u64,
    /// A language pack's Steam code, as Add said it (kryo.to's own, which its
    /// label may not spell). None when it landed without Add.
    pub language: Option<String>,
    /// Landing it set the game's Language: only then does Remove put the game
    /// back on Settings, never over a language the player picked. None on
    /// add-ons applied before Kryoto kept this.
    pub set_language: Option<bool>,
    /// Installed from KDN: its manifest's id, which says when kryo.to has a
    /// newer build, and what Verify checks its files against (kdn.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kdn_manifest: Option<String>,
    /// Its files the game's last update wrote over, taken off the two lists
    /// above: they are the new build's now. Go back to the previous build
    /// puts this add-on's copies back, and these with them (`take_back`).
    #[serde(skip_serializing_if = "WrittenOver::is_empty")]
    pub updated: WrittenOver,
}

/// The paths a game update took off an add-on's `files` and `replaced`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WrittenOver {
    pub files: Vec<String>,
    pub replaced: Vec<String>,
    /// The update that took them: its journal's folder (game_update.rs
    /// `Journal::dir`). Only that update's rollback gives them back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub journal: Option<String>,
}

impl WrittenOver {
    fn is_empty(&self) -> bool {
        self.files.is_empty() && self.replaced.is_empty()
    }
}

/// A language pack Add was pressed on by itself, waiting for its download.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AskedPack {
    /// Its label on kryo.to ("Language: Japanese"), which its download carries too.
    pub label: String,
    /// Its Steam code (`japanese`).
    pub language: String,
}

/// The pack Add asked for has landed (`label`): the game now starts in its
/// language, and its packs lead with it. Only while the game still follows
/// Settings and Settings says another language; set at the Add press, a pack
/// that failed or was canceled left the game in a language it had no files
/// for. The pack's language and whether the game took it; None when this is
/// not the pack Add asked for.
fn language_on_landing(game: &mut LibraryGame, label: &str, settings_language: &str) -> Option<(String, bool)> {
    let asked = game.asked_pack.take_if(|p| p.label.trim().eq_ignore_ascii_case(label.trim()))?;
    let takes = game.game_language.is_none() && !asked.language.is_empty() && asked.language != settings_language;
    if takes {
        game.game_language = Some(asked.language.clone());
    }
    Some((asked.language, takes))
}

/// What a landing records as `set_language`. Applied again without setting
/// it, a pack keeps what its first landing said, and one applied before Kryoto
/// kept this stays None, which Remove counts as having set its language.
fn set_language_on_landing(before: Option<&InstalledAddon>, set: bool) -> Option<bool> {
    match before {
        Some(b) if !set => b.set_language,
        _ => Some(set),
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Where a game's add-ons keep the files they replaced: beside the game's
/// folder, one folder per add-on archive inside. Uninstalling deletes it too.
pub fn backups_of(root: &Path) -> PathBuf {
    let name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    root.with_file_name(format!(".{name}.kryoto-addons"))
}

fn backup_dir(root: &Path, file: &str) -> PathBuf {
    backups_of(root).join(downloads::safe_name(file))
}

/// The game's folder `from` is now `to` (moved or renamed): its add-on
/// backups go along, under the new name, or Undo would find none of the
/// originals they keep. A rename when it can, else a copy and the old one gone.
/// Once the copy is whole it is the one Undo reads, so an old file that will
/// not go is only left behind, not a failure.
pub(crate) fn carry_backups(from: &Path, to: &Path) -> Result<(), String> {
    let (old, new) = (backups_of(from), backups_of(to));
    if !old.is_dir() {
        return Ok(());
    }
    if std::fs::rename(&old, &new).is_ok() {
        return Ok(());
    }
    // A folder already there (left from an earlier move, or another game's
    // of the same name) is not this call's: a copy that fails takes back only
    // what it added, never the kept files that were there before.
    let there = new.exists().then(|| entries(&new));
    if let Err(e) = crate::storage::copy_tree(&old, &new, &mut |_| {}) {
        match &there {
            None => {
                let _ = std::fs::remove_dir_all(&new);
            }
            Some(there) => {
                let mut added: Vec<PathBuf> = entries(&new).into_iter().filter(|p| !there.contains(p)).collect();
                // The deepest first, so each folder it made is empty when its turn comes.
                added.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
                for p in added {
                    let _ = if p.is_dir() { std::fs::remove_dir(&p) } else { std::fs::remove_file(&p) };
                }
            }
        }
        return Err(format!("Could not move its add-ons' kept files: {e}"));
    }
    if let Err(e) = std::fs::remove_dir_all(&old) {
        crate::logging::warn("addons", &format!("Could not remove the old copy of its add-ons' kept files at {}: {e}", old.display()));
    }
    Ok(())
}

/// Every file and folder under `dir`, by its full path.
fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                todo.push(path.clone());
            }
            out.push(path);
        }
    }
    out
}

/// The files of `addons` a game update is about to write over: `staging` is
/// the unpacked update, merged into `dest`. Relative to `root`, as recorded.
pub(crate) fn shipped(addons: &[InstalledAddon], root: &Path, staging: &Path, dest: &Path) -> Vec<String> {
    let (root, dest) = (dunce::simplified(root), dunce::simplified(dest));
    let in_update = |rel: &String| {
        crate::launch::inside(root, rel).ok().and_then(|p| p.strip_prefix(dest).ok().map(|r| staging.join(r))).is_some_and(|p| p.is_file())
    };
    let mut out: Vec<String> = addons.iter().flat_map(|a| a.files.iter()).filter(|rel| in_update(rel)).cloned().collect();
    out.sort();
    out.dedup();
    out
}

/// A game update wrote its own files over `paths` (from `shipped`): they are
/// the new build's now. Each add-on lets go of them, so Undo neither deletes
/// the new build's file nor puts the old build's back over it. What it let go
/// is noted in `updated`, and the originals it kept stay (Undo clears them
/// with the rest): Go back to the previous build makes them its own again.
/// Run on every update, even one that writes over none, so `updated` is only
/// ever the last update's; `journal` names it (its journal's folder, none
/// when the update kept no backup and cannot be gone back on).
pub(crate) fn let_go(addons: &mut [InstalledAddon], paths: &[String], journal: Option<&str>) {
    for a in addons.iter_mut() {
        a.updated = WrittenOver {
            files: a.files.iter().filter(|r| paths.contains(r)).cloned().collect(),
            replaced: a.replaced.iter().filter(|r| paths.contains(r)).cloned().collect(),
            journal: journal.map(str::to_string),
        };
        a.files.retain(|r| !paths.contains(r));
        a.replaced.retain(|r| !paths.contains(r));
    }
}

/// The game's last update was undone, or rolled back after it was cut off:
/// its backup put back the files it had replaced (`restored`, relative to
/// `dest`), the add-ons' copies among them. Those are the add-ons' again, so
/// Undo takes them out and puts the game's originals back.
///
/// Only what that update (`journal`, its folder) took: an update cut off
/// after its merge but before the library was saved never let go of
/// anything, and `updated` is still the update before it, whose files are
/// that build's and stay the game's.
pub(crate) fn take_back(addons: &mut [InstalledAddon], root: &Path, dest: &Path, restored: &[String], journal: &str) {
    let (root, dest) = (dunce::simplified(root), dunce::simplified(dest));
    let put_back = |rel: &String| {
        crate::launch::inside(root, rel)
            .ok()
            .and_then(|p| p.strip_prefix(dest).ok().map(|r| r.to_string_lossy().replace('\\', "/")))
            .is_some_and(|r| restored.contains(&r))
    };
    for a in addons.iter_mut().filter(|a| a.updated.journal.as_deref() == Some(journal)) {
        let over = std::mem::take(&mut a.updated);
        a.files.extend(over.files.into_iter().filter(|r| put_back(r)));
        a.replaced.extend(over.replaced.into_iter().filter(|r| put_back(r)));
        for list in [&mut a.files, &mut a.replaced] {
            list.sort();
            list.dedup();
        }
    }
}

/// A file of the game that changed underneath an add-on (`Under`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// Relative to the game's own folder, as the add-ons' lists.
    pub path: String,
    /// The build before had it: the add-on kept that copy.
    pub had: bool,
}

/// A KDN game update beneath its KDN add-ons. An add-on lies over the game, so
/// where both have a file, the add-on's stays in the game and the new build's
/// becomes what it keeps: Remove then gives the new build whole. (Beneath an
/// add-on from an archive the update writes over it as ever, `shipped`: a fix
/// from before may be in the new build itself.)
pub(crate) struct Under {
    /// The update's files, out of its staging until the rest is in.
    hold: PathBuf,
    /// Each with whether the new build has it.
    files: Vec<(Kept, bool)>,
}

impl Under {
    /// `gone`: files the new build no longer has, relative to `dest`.
    pub fn plan(list: &[InstalledAddon], root: &Path, staging: &Path, dest: &Path, gone: &[String]) -> Result<Under, String> {
        let (root, dest) = (dunce::simplified(root), dunce::simplified(dest));
        let hold = staging.with_extension("under");
        let _ = std::fs::remove_dir_all(&hold);
        let gone: std::collections::BTreeSet<String> = gone.iter().map(|g| crate::release_files::key(g)).collect();
        let mut files: Vec<(Kept, bool)> = Vec::new();
        for rel in list.iter().flat_map(|a| &a.files) {
            let owners = || list.iter().filter(|a| a.files.contains(rel));
            if files.iter().any(|(k, _)| k.path == *rel) || owners().any(|a| a.kdn_manifest.is_none()) {
                continue;
            }
            let Some(inside) = downloads::from_root(root, dest, rel) else { continue };
            let new = crate::launch::inside(staging, &inside)?;
            let had = owners().next().is_some_and(|a| a.replaced.contains(rel));
            if new.is_file() {
                let to = crate::launch::inside(&hold, rel)?;
                place(&new, &to).map_err(|e| format!("Could not set {rel} aside for its add-on: {e}"))?;
                files.push((Kept { path: rel.clone(), had }, true));
            } else if had && gone.contains(&crate::release_files::key(&inside)) {
                files.push((Kept { path: rel.clone(), had }, false));
            }
        }
        Ok(Under { hold, files })
    }

    /// What the add-ons keep now, copied into the update's backup for Undo.
    pub fn back_up(&self, list: &[InstalledAddon], root: &Path, journal: &mut crate::game_update::Journal) -> Result<(), String> {
        for (k, _) in self.files.iter().filter(|(k, _)| k.had) {
            let Some(owner) = list.iter().find(|a| a.files.contains(&k.path)) else { continue };
            let from = crate::launch::inside(&backup_dir(root, &owner.file), &k.path)?;
            // Lost already: said when the add-on is removed, not now.
            if from.is_file() {
                let to = crate::launch::inside(&Path::new(&journal.dir).join("under"), &k.path)?;
                copy_to(&from, &to).and_then(|()| crate::library::flush(&to)).map_err(|e| format!("Backing up {} failed, so the update was not applied: {e}", k.path))?;
            }
        }
        journal.under = self.files.iter().map(|(k, _)| k.clone()).collect();
        journal.save()
    }

    /// The update is in: its files go to where the lowest add-on keeps the game's.
    pub fn apply(self, list: &mut [InstalledAddon], root: &Path) -> Result<(), String> {
        for (k, new) in &self.files {
            let Some(owner) = list.iter_mut().find(|a| a.files.contains(&k.path)) else { continue };
            let kept = crate::launch::inside(&backup_dir(root, &owner.file), &k.path)?;
            owner.replaced.retain(|r| *r != k.path);
            if *new {
                place(&crate::launch::inside(&self.hold, &k.path)?, &kept).map_err(|e| format!("Could not keep the new {} under {}: {e}", k.path, owner.label))?;
                owner.replaced.push(k.path.clone());
                owner.replaced.sort();
            } else {
                let _ = std::fs::remove_file(&kept);
            }
        }
        self.discard();
        Ok(())
    }

    pub fn discard(&self) {
        let _ = std::fs::remove_dir_all(&self.hold);
    }
}

fn copy_to(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to).map(|_| ())
}

/// Move a file over another.
fn place(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => std::fs::copy(from, to).and_then(|_| std::fs::remove_file(from)),
    }
}

/// `Under`, undone: the add-on that is lowest on each file now keeps the old
/// build's again. With no add-on on it any more, it is the game's own.
pub(crate) fn put_back_under(addons: &mut [InstalledAddon], root: &Path, journal: &crate::game_update::Journal) {
    for k in &journal.under {
        let owner = addons.iter_mut().find(|a| a.files.contains(&k.path));
        let folder = owner.as_ref().map_or_else(|| root.to_path_buf(), |a| backup_dir(root, &a.file));
        let (Ok(old), Ok(to)) = (crate::launch::inside(&Path::new(&journal.dir).join("under"), &k.path), crate::launch::inside(&folder, &k.path)) else { continue };
        let done = if k.had { copy_to(&old, &to) } else { std::fs::remove_file(&to) };
        if let Err(e) = done.or_else(|e| if !k.had && e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) {
            crate::logging::warn("addons", &format!("{} of the build before could not be put back: {e}", k.path));
        }
        if let Some(a) = owner {
            a.replaced.retain(|r| *r != k.path);
            if k.had {
                a.replaced.push(k.path.clone());
                a.replaced.sort();
            }
        }
    }
}

/// `take_back` for the game a game update's journal belongs to.
pub(crate) fn update_undone<R: Runtime>(app: &AppHandle<R>, journal: &crate::game_update::Journal) {
    let dest = PathBuf::from(&journal.dest);
    let _ = library::update(app, |games| {
        if let Some(g) = games.iter_mut().find(|g| g.slug.as_deref() == Some(journal.slug.as_str())) {
            let root = game_root(app, g);
            take_back(&mut g.addons, &root, &dest, &journal.replaced, &journal.dir);
            put_back_under(&mut g.addons, &root, journal);
        }
        Ok(())
    });
}

/// What applying records: the files written, and the game's files moved aside.
#[derive(Default)]
struct Applied {
    files: Vec<String>,
    replaced: Vec<String>,
    /// The folders it made, in order.
    made: Vec<PathBuf>,
}

/// Move `from` into `to`, overwriting, and note each file (relative to `root`).
/// A file already there is moved into `backup` first, unless it is in `own`
/// (this add-on's files from an earlier apply: its original is kept already).
/// A file in `under` goes to the path given with it instead (see `under`).
fn move_recording(from: &Path, to: &Path, root: &Path, backup: &Path, own: &[String], under: &[(String, PathBuf)], done: &mut Applied) -> std::io::Result<()> {
    if !to.exists() {
        std::fs::create_dir_all(to)?;
        done.made.push(to.to_path_buf());
    }
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            move_recording(&entry.path(), &target, root, backup, own, under, done)?;
            continue;
        }
        let rel = target.strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")).ok();
        if let Some((rel, kept)) = under.iter().find(|(r, _)| Some(r) == rel.as_ref()) {
            if let Some(parent) = kept.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::rename(entry.path(), kept)?;
            done.files.push(rel.clone());
            continue;
        }
        if target.exists() {
            match rel.as_ref().filter(|r| !own.contains(r)) {
                Some(rel) => {
                    let keep = backup.join(rel);
                    if let Some(parent) = keep.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::rename(&target, &keep)?;
                    done.replaced.push(rel.clone());
                }
                None => std::fs::remove_file(&target)?,
            }
        }
        std::fs::rename(entry.path(), &target)?;
        if let Some(rel) = rel {
            done.files.push(rel);
        }
    }
    Ok(())
}

/// `move_recording` from the top of the game's folder. One that stops halfway (a
/// file in use, a full disk) is taken out again: nothing has written down what it
/// did, and applied again over itself it kept its own files as the game's.
/// `note` is where it was written down (`GoingIn`), which goes with it.
fn move_in(from: &Path, root: &Path, backup: &Path, own: &[String], under: &[(String, PathBuf)], note: Option<&Path>) -> std::io::Result<Applied> {
    let mut done = Applied::default();
    match move_recording(from, root, root, backup, own, under, &mut done) {
        Ok(()) => Ok(done),
        Err(e) => {
            let left = back_out(root, backup, own, under, &done);
            if left.is_empty() {
                let _ = note.map(std::fs::remove_file);
            } else {
                crate::logging::warn("addons", &format!("an add-on stopped halfway and {} of its files could not be taken out: {}", left.len(), left.join(", ")));
            }
            Err(e)
        }
    }
}

/// An add-on on its way into a game, written down before its first file moves.
/// Kryoto or the PC stopping halfway left part of it in the game, on no record:
/// nothing could take it out, and it kept its own files as the game's when it was
/// applied again. The next start takes it out (`recover_on_start`).
#[derive(Debug, Serialize, Deserialize)]
struct GoingIn {
    game_id: String,
    game: String,
    label: String,
    file: String,
    root: PathBuf,
    /// What it puts in the game, but for its own files of an earlier time (those
    /// are on its record), and which of them the game has a file of its own for.
    files: Vec<String>,
    replaced: Vec<String>,
    /// The folders it makes, the outer one first.
    made: Vec<PathBuf>,
}

/// Where it is written: one a game, which has one change at a time (busy.rs).
fn going_in_path(data: &Path, game_id: &str) -> PathBuf {
    data.join("addon-installs").join(format!("{}.json", downloads::safe_name(game_id)))
}

impl GoingIn {
    /// What `from` will do in the game, as `move_recording` does it.
    fn plan(&mut self, from: &Path, own: &[String], under: &[(String, PathBuf)]) -> std::io::Result<()> {
        let mut dirs = vec![(from.to_path_buf(), self.root.clone())];
        while let Some((dir, to)) = dirs.pop() {
            if !to.exists() {
                self.made.push(to.clone());
            }
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let target = to.join(entry.file_name());
                if entry.file_type()?.is_dir() {
                    dirs.push((entry.path(), target));
                    continue;
                }
                let Ok(rel) = target.strip_prefix(&self.root).map(|r| r.to_string_lossy().replace('\\', "/")) else { continue };
                if own.contains(&rel) || under.iter().any(|(u, _)| *u == rel) {
                    continue;
                }
                if target.exists() {
                    self.replaced.push(rel.clone());
                }
                self.files.push(rel);
            }
        }
        Ok(())
    }

    fn write(&self, path: &Path) -> Result<(), String> {
        let write = || {
            self.clear_kept()?;
            std::fs::create_dir_all(path.parent().unwrap_or(path))?;
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, serde_json::to_vec(self)?)?;
            std::fs::rename(&tmp, path)
        };
        write().map_err(|e: std::io::Error| format!("Applying the add-on failed: {}", crate::logging::why(&e)))
    }

    /// Whether the game's record has it: it was in, and only this was not gone yet.
    fn recorded(&self, addons: &[InstalledAddon]) -> bool {
        addons.iter().any(|a| a.file == self.file && self.files.iter().all(|f| a.files.contains(f)))
    }

    /// Take away what `backup` still has for a file this is about to replace: kept
    /// from an older build of the game (`let_go`), it would pass for this one's
    /// original, and a stop before that file moved put the old build's back.
    fn clear_kept(&self) -> std::io::Result<()> {
        let backup = backup_dir(&self.root, &self.file);
        self.replaced.iter().map(|rel| std::fs::remove_file(backup.join(rel))).find(|r| r.as_ref().is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)).unwrap_or(Ok(()))
    }

    /// Take out as much of it as went in. A file of the game's is moved aside
    /// before the add-on's goes in its place, so a kept one says how far it got.
    fn take_out(&self) -> Vec<String> {
        let backup = backup_dir(&self.root, &self.file);
        let replaced: Vec<String> = self.replaced.iter().filter(|r| backup.join(r).is_file()).cloned().collect();
        let files = self.files.iter().filter(|r| self.root.join(r).is_file() && (replaced.contains(r) || !self.replaced.contains(r))).cloned().collect();
        back_out(&self.root, &backup, &[], &[], &Applied { files, replaced, made: self.made.clone() })
    }
}

/// Before anything else goes into a game: an add-on that was cut off and that no
/// start has taken out yet (a file was in use, its drive was away) goes first.
/// Left there, its half-put-in files counted as the game's own, and a new add-on
/// or update wrote over the only copies of the real ones. Call with the game held.
pub(crate) fn finish_cut_off<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Result<(), String> {
    finish_note(&going_in_path(&crate::game_update::data_dir(app), &game.id), &game_root(app, game), &game.addons)
}

/// `root` is the game's folder now, `addons` its record.
fn finish_note(note: &Path, root: &Path, addons: &[InstalledAddon]) -> Result<(), String> {
    let Some(mut found) = std::fs::read(note).ok().and_then(|b| serde_json::from_slice::<GoingIn>(&b).ok()) else { return Ok(()) };
    if !found.recorded(addons) {
        // Moved since: everything is where it was inside it.
        for made in &mut found.made {
            if let Ok(rel) = made.strip_prefix(&found.root) {
                *made = root.join(rel);
            }
        }
        found.root = root.to_path_buf();
        let left = found.take_out();
        if !left.is_empty() {
            crate::logging::warn("addons", &format!("{}: {} files of {} are still there: {}", found.game, left.len(), found.label, left.join(", ")));
            return Err(format!("Adding {} was interrupted earlier, and part of it is still in the game's folder ({}). Close everything that uses the game's files, then press Retry.", found.label, left[0]));
        }
    }
    let _ = std::fs::remove_file(note);
    Ok(())
}

/// The add-ons that were going in when Kryoto or the PC stopped: out again.
pub(crate) fn recover_on_start<R: Runtime>(app: &AppHandle<R>, games: &[LibraryGame]) {
    let data = crate::game_update::data_dir(app);
    let Ok(dir) = std::fs::read_dir(data.join("addon-installs")) else { return };
    let read = |path: &Path| std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<GoingIn>(&b).ok());
    for path in dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")) {
        let Some(found) = read(&path) else {
            crate::logging::warn("addons", &format!("{} cannot be read", path.display()));
            continue;
        };
        if !games.iter().any(|g| g.id == found.game_id) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let app = app.clone();
        crate::busy::when_free(found.game_id, found.root, "being put back as it was", move || {
            // Another change may have had the game first; on a drive that is not there, next time.
            let Some(now) = read(&path).filter(|n| n.root.is_dir()) else { return };
            let recorded = library::load(&app).is_ok_and(|games| games.iter().any(|g| g.id == now.game_id && now.recorded(&g.addons)));
            if recorded {
                let _ = std::fs::remove_file(&path);
                return;
            }
            let left = now.take_out();
            let (title, body) = if left.is_empty() {
                let _ = std::fs::remove_file(&path);
                (format!("{} was put back", now.game), format!("Adding {} was interrupted, so its files were taken out again. You can add it again from the game's page.", now.label))
            } else {
                (format!("{} still has part of an add-on", now.game), format!("Adding {} was interrupted, and {} of its files could not be taken out. Kryoto tries again the next time it starts.", now.label, left.len()))
            };
            crate::logging::error("addons", &format!("{}: {} was cut off, {} files left: {}", now.game, now.label, left.len(), left.join(", ")));
            let _ = app.emit("notify", downloads::Notice::new(&title, &body, Some(now.game_id)));
        });
    }
}

/// Undo a `move_recording` that stopped: the game's files back from `backup`,
/// what it added gone, and the folders made for both. Of an add-on applied
/// again, its own files stay (they are on its record, and Retry replaces them).
/// Says which could not be.
fn back_out(root: &Path, backup: &Path, own: &[String], under: &[(String, PathBuf)], done: &Applied) -> Vec<String> {
    let mut left = Vec::new();
    for rel in done.files.iter().filter(|r| !own.contains(r) && !under.iter().any(|(u, _)| u == *r)) {
        if std::fs::remove_file(root.join(rel)).is_err() {
            left.push(rel.clone());
        }
    }
    for rel in &done.replaced {
        let kept = backup.join(rel);
        if std::fs::rename(&kept, root.join(rel)).is_err() {
            left.push(rel.clone());
            continue;
        }
        // The folders in the backup it leaves empty, up to the backup itself.
        for dir in kept.ancestors().skip(1).take_while(|d| d.starts_with(backup)) {
            if std::fs::remove_dir(dir).is_err() {
                break;
            }
        }
    }
    let _ = std::fs::remove_dir(backups_of(root));
    for dir in done.made.iter().rev() {
        let _ = std::fs::remove_dir(dir);
    }
    left
}

/// An add-on applied again: of its files (`own`), those an add-on applied
/// after it (`later`, in order) wrote over, with where that one keeps what it
/// replaced. The new copy goes there, under it, as when they first went on in
/// that order: the later one stays in the game, and its Undo shows this one's.
fn under(root: &Path, later: &[InstalledAddon], own: &[String]) -> Vec<(String, PathBuf)> {
    own.iter()
        .filter_map(|rel| {
            let above = later.iter().find(|a| a.files.contains(rel))?;
            Some((rel.clone(), crate::launch::inside(&backup_dir(root, &above.file), rel).ok()?))
        })
        .collect()
}

/// The game's own folder: the top folder in its library folder, or where it is.
pub(crate) fn game_root<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> PathBuf {
    let folders = crate::settings::all_folders(&crate::settings::load(app));
    crate::storage::game_folder(&folders, game).unwrap_or_else(|| PathBuf::from(&game.install_dir))
}

/// Where an add-on's files come from.
#[derive(Debug, Clone)]
pub(crate) enum Files {
    /// The row's downloaded archive.
    Archive,
    /// Made whole by KDN in `staging`, beside the game (kdn.rs `run_addon`).
    Kdn { staging: PathBuf, manifest_id: String },
}

impl Files {
    /// All of them in `staging`, ready to go into the game.
    fn ready(&self, archive: &Path, staging: &Path, progress: &dyn Fn(u64, Option<u64>)) -> Result<(), String> {
        match self {
            Files::Archive => {
                let _ = std::fs::remove_dir_all(staging);
                downloads::extract(archive, staging, progress).and_then(|_| downloads::drop_links_out(staging))
            }
            Files::Kdn { .. } => {
                kryoto_depot::install::forget_progress(staging);
                Ok(())
            }
        }
    }

    fn manifest_id(&self) -> Option<String> {
        match self {
            Files::Archive => None,
            Files::Kdn { manifest_id, .. } => Some(manifest_id.clone()),
        }
    }
}

/// What an add-on is known by in its game's list, and its kept files' folder:
/// its archive's name. One from KDN has no archive: it keeps the name it went
/// in under before (the same label), else takes its label.
fn file_of(game: &LibraryGame, item: &downloads::Download, label: &str, from: &Files) -> String {
    match from {
        Files::Archive => item.file_name.clone(),
        Files::Kdn { .. } => game.addons.iter().find(|a| a.label.trim().eq_ignore_ascii_case(label.trim())).map(|a| a.file.clone()).unwrap_or_else(|| label.trim().to_string()),
    }
}

/// The installed game an add-on's row is for.
pub(crate) fn game_of<R: Runtime>(app: &AppHandle<R>, item: &downloads::Download) -> Result<LibraryGame, String> {
    let label = item.addon.clone().unwrap_or_else(|| "Add-on".into());
    let games = library::load(app).unwrap_or_else(|_| std::sync::Arc::new(Vec::new()));
    // The game it was added to from its card; else the one with its page.
    item
        .game_id
        .as_ref()
        .and_then(|id| games.iter().find(|g| &g.id == id))
        .or_else(|| item.slug.as_ref().and_then(|slug| games.iter().find(|g| g.slug.as_deref() == Some(slug.as_str()))))
        .cloned()
        .ok_or_else(|| {
            // A row named from its file reads "Forts DLC - Firebird" or
            // "Forts - DLC Firebird": the game comes first.
            let game = downloads::dlc_parts(&item.meta.title).map(|(game, _)| game).unwrap_or_else(|| item.meta.title.clone());
            if item.from_file {
                format!("{label} is an add-on for {game}. Install {game} first, then press Retry here. Your file stays where it is.")
            } else {
                format!("{label} is an add-on. Install {game} first, then download it again.")
            }
        })
}

/// Unpack a downloaded add-on into its game (called by the download runner).
pub async fn install<R: Runtime>(app: &AppHandle<R>, id: &str, settings: &crate::settings::Settings) -> Result<(), String> {
    apply(app, id, settings, Files::Archive).await
}

/// Put an add-on's files into its game, from its archive or from KDN.
pub(crate) async fn apply<R: Runtime>(app: &AppHandle<R>, id: &str, settings: &crate::settings::Settings, from: Files) -> Result<(), String> {
    let item = downloads::snapshot(app, id).ok_or("The download is gone.")?;
    let label = item.addon.clone().unwrap_or_else(|| "Add-on".into());
    let game = game_of(app, &item)?;
    let _busy = crate::busy::enter(&game.id, "getting an add-on")?;
    // Its files are in use while it runs. The archive stays, so Retry is quick.
    if library::is_running(app, &game.id) {
        return Err(downloads::close_first(&game.title));
    }
    finish_cut_off(app, &game)?;
    downloads::set_status_pub(app, id, Status::Extracting, None);
    // 7-Zip on hand, as for a game: faster, and it reads every filter.
    #[cfg(windows)]
    if matches!(from, Files::Archive) {
        downloads::ensure_7zr(app).await;
    }
    if item.repair {
        return install_fix(app, id, settings, &item, &game, &label, from).await;
    }

    let root = game_root(app, &game);
    // A repair from another Kryoto, or Play, waits on this as on a repair.
    // A repair fix above takes it itself, under the repair journal.
    let _lock = crate::busy::lock(&root)?;
    let staging = match &from {
        Files::Archive => root.with_file_name(format!(".{}.addon", downloads::safe_name(&game.title))),
        Files::Kdn { staging, .. } => staging.clone(),
    };
    let file = file_of(&game, &item, &label, &from);
    let archive = PathBuf::from(&item.archive_path);
    let (root_c, staging_c) = (root.clone(), staging.clone());
    let progress_app = app.clone();
    let pid = id.to_string();
    // Applied before (a DLC downloaded again): its files are its own, and the
    // originals they replaced are already kept.
    let at = game.addons.iter().position(|a| a.file == file);
    let applied_before = at.map(|i| game.addons[i].clone());
    let before = applied_before.clone().unwrap_or_default();
    let (from_c, list, file_c) = (from.clone(), game.addons.clone(), file.clone());
    let note = going_in_path(&crate::game_update::data_dir(app), &game.id);
    let going = GoingIn { game_id: game.id.clone(), game: game.title.clone(), label: label.clone(), file: file.clone(), root: root.clone(), files: vec![], replaced: vec![], made: vec![] };
    let note_c = note.clone();
    let PutIn { landed: landed_files, files, replaced, later } = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        from_c.ready(&archive, &staging_c, &|done, total| downloads::extract_progress(&progress_app, &pid, done, total))?;
        put_in(&staging_c, &root_c, &file_c, &list, from_c.manifest_id().is_some(), Some((&note_c, going)))
    })
    .await
    .map_err(|e| e.to_string())??;
    let (count, replaced_count) = (landed_files.len(), replaced.len());
    library::update(app, |games| {
        if let Some(g) = games.iter_mut().find(|g| g.id == game.id) {
            // Applied again, it keeps what the first landing said.
            let (language, set) = match language_on_landing(g, &label, &settings.game_language) {
                Some((language, set)) => (Some(language), set),
                None => (before.language.clone(), false),
            };
            let set_language = set_language_on_landing(applied_before.as_ref(), set);
            let addon = InstalledAddon { label: label.clone(), file: file.clone(), files, replaced, installed_at: now(), language, set_language, kdn_manifest: from.manifest_id(), updated: before.updated.clone() };
            // Applied again, it keeps its place: the list is the order the
            // add-ons first went on, which is how their kept originals stack.
            match g.addons.iter_mut().find(|a| a.file == file) {
                Some(slot) => *slot = addon,
                None => g.addons.push(addon),
            }
            // The add-ons on top of a file it let go of keep what it kept.
            for after in &later {
                if let Some(a) = g.addons.iter_mut().find(|a| a.file == after.file) {
                    a.replaced = after.replaced.clone();
                }
            }
        }
        Ok(())
    })?;
    let _ = std::fs::remove_file(&note);
    if let Some(path) = downloads::unshared_archive(app, &item).filter(|_| settings.delete_archives && matches!(from, Files::Archive)) {
        let _ = std::fs::remove_file(path);
    }
    downloads::finish_as(app, id, &game);
    // Which files, by their first part: "it says it applied" and nothing to look
    // at was all there was to a report (KB-0601).
    crate::logging::info("addons", &format!("{label} applied to {} ({count} files, {replaced_count} over the game's own): {}", game.title, landed(&landed_files)));
    let _ = app.emit("library-changed", ());
    let _ = app.emit(
        "notify",
        downloads::Notice::new(&format!("{label} applied"), &added_text(&game.title, &root, count, cfg!(target_os = "linux") && brings_a_start_file(&landed_files)), Some(game.id.clone())),
    );
    Ok(())
}

/// An add-on in its game: what `put_in` did.
struct PutIn {
    /// What it wrote now.
    landed: Vec<String>,
    /// All its files, and those of the game it replaced.
    files: Vec<String>,
    replaced: Vec<String>,
    /// The add-ons that went on after it, with what each keeps now.
    later: Vec<InstalledAddon>,
}

/// An add-on's files from `staging` into the game's folder, with the game's
/// own kept (`list` is the add-ons already there, `file` this one's name).
/// `whole`: the staging has every file of it (a KDN build), so what the last
/// build had and this one does not goes, as if it had been taken out.
/// `note` is written before the first file moves; the caller deletes it once the
/// library has the add-on.
fn put_in(staging: &Path, root: &Path, file: &str, list: &[InstalledAddon], whole: bool, note: Option<(&Path, GoingIn)>) -> Result<PutIn, String> {
    let at = list.iter().position(|a| a.file == file);
    let before = at.map(|i| list[i].clone()).unwrap_or_default();
    let mut later = at.map(|i| list[i + 1..].to_vec()).unwrap_or_default();
    let under = under(root, &later, &before.files);
    let game_name = root.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    // Only unwrap a single top folder when it is the game's own folder
    // name; an add-on made of one folder ("Binaries") keeps it.
    let top = downloads::single_child_dir(staging)
        .filter(|d| d.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == game_name))
        .unwrap_or_else(|| staging.to_path_buf());
    let note = match note {
        Some((path, mut going)) => {
            going.plan(&top, &before.files, &under).map_err(|e| format!("Applying the add-on failed: {}", crate::logging::why(&e)))?;
            going.write(path)?;
            Some(path)
        }
        None => None,
    };
    let done = move_in(&top, root, &backup_dir(root, file), &before.files, &under, note).map_err(|e| format!("Applying the add-on failed: {}", crate::logging::why(&e)))?;
    let _ = std::fs::remove_dir_all(staging);

    let gone: Vec<String> = before.files.iter().filter(|r| whole && !done.files.contains(r)).cloned().collect();
    let mut left = InstalledAddon { file: file.into(), files: gone.clone(), replaced: before.replaced.iter().filter(|r| gone.contains(r)).cloned().collect(), ..Default::default() };
    if let Err(e) = take_away(root, &mut left, &mut later) {
        // In use, say. They stay on its list, so Remove still finds them.
        crate::logging::warn("addons", &format!("files its new build no longer has are still there: {e}"));
    } else {
        left.files.clear();
    }
    let all = |now: &[String], had: Vec<String>, left: &[String]| {
        let mut all = now.to_vec();
        all.extend(had.into_iter().filter(|r| !gone.contains(r) || left.contains(r)));
        all.sort();
        all.dedup();
        all
    };
    Ok(PutIn { files: all(&done.files, before.files, &left.files), replaced: all(&done.replaced, before.replaced, &left.replaced), landed: done.files, later })
}

/// The first few places an add-on's files went, for the log.
fn landed(files: &[String]) -> String {
    let mut tops: Vec<&str> = files.iter().map(|f| f.split(['/', '\\']).next().unwrap_or(f)).collect();
    tops.sort_unstable();
    tops.dedup();
    let more = tops.len().saturating_sub(12);
    let text = tops.into_iter().take(12).collect::<Vec<_>>().join(", ");
    if more > 0 { format!("{text} and {more} more") } else { text }
}

/// A start script or AppImage among an add-on's files: Play still starts the
/// file the game started with before.
fn brings_a_start_file(files: &[String]) -> bool {
    files.iter().any(|f| crate::launch::is_shell_script(f) || f.to_ascii_lowercase().ends_with(".appimage"))
}

/// What the player is told once an add-on is in: that its files are in the
/// game already, and where, since there is nothing left to drop in by hand
/// (KB-0601).
fn added_text(game: &str, root: &Path, count: usize, starts: bool) -> String {
    let files = if count == 1 { "1 file is".to_string() } else { format!("{count} files are") };
    let start = if starts { " It brings its own start file: if Play does not use it, pick it under Properties > General." } else { "" };
    format!("{files} in {game}'s folder, {}. Nothing to copy by hand.{start}", dunce::simplified(root).display())
}

/// A game's add-ons on kryo.to (`addons` in `/api/games/<slug>/downloads`),
/// asked as the signed-in app so the answer names their files, which is how
/// an applied one is recognised. Signed out, kryo.to answers without them.
#[tauri::command]
pub async fn addons_list(app: AppHandle, slug: String) -> Result<serde_json::Value, String> {
    if slug.is_empty() || !slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err("That is not a kryo.to game.".into());
    }
    // A game kryo.to took off has no add-ons to list, and is not asked again
    // for a day (catalog_gone.rs): its Library page asked on every visit.
    let none = || serde_json::json!([]);
    if crate::catalog_gone::is_gone(&app, &slug) {
        return Ok(none());
    }
    let json = match crate::phone::session(&app) {
        Ok(session) => match crate::phone::listing(&session, &slug).await {
            Ok(json) => json,
            Err(e) if crate::phone::listing_says_gone(&e) => {
                crate::catalog_gone::set(&app, &slug, true);
                return Ok(none());
            }
            Err(e) => return Err(e),
        },
        Err(_) => {
            let endpoint = crate::settings::catalog_endpoint(&crate::settings::load(&app));
            let client = crate::net::builder()
                .user_agent(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION")))
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .map_err(|e| e.to_string())?;
            let res = client
                .get(format!("{endpoint}/api/games/{slug}/downloads"))
                .send()
                .await
                .map_err(|e| format!("Could not reach kryo.to: {}", crate::logging::why(&e)))?;
            if crate::catalog_gone::says_gone(res.status().as_u16()) {
                crate::catalog_gone::set(&app, &slug, true);
                return Ok(none());
            }
            res.json::<serde_json::Value>().await.map_err(|e| e.to_string())?
        }
    };
    Ok(json.get("addons").cloned().unwrap_or_else(|| serde_json::json!([])))
}

/// What pressing Add on a game's card did.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonsGot {
    /// The download rows now carrying them, one per add-on queued.
    pub queued: Vec<String>,
    /// Some could not be fetched by the app itself (signed out, or only on a
    /// host Kryoto cannot download from): the game's download window can.
    pub store: bool,
}

/// "1.2 GB" as kryo.to writes a size, in bytes: the progress bar until the
/// file's own length is known, and a game's install size (downloads.rs).
pub(crate) fn size_bytes(text: &str) -> Option<u64> {
    let mut parts = text.split_whitespace();
    let n: f64 = parts.next()?.replace(',', ".").parse().ok()?;
    let unit = match parts.next()?.to_ascii_uppercase().as_str() {
        "B" => 1.0,
        "KB" => 1024.0,
        "MB" => 1024.0 * 1024.0,
        "GB" => 1024.0 * 1024.0 * 1024.0,
        "TB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    (n.is_finite() && n > 0.0).then_some((n * unit) as u64)
}

fn id_of(addon: &serde_json::Value) -> String {
    match &addon["id"] {
        serde_json::Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// Where an add-on's archive downloads from: kryo.to's own copy (`Some(None)`),
/// a mirror Kryoto can use by itself, or nowhere.
fn archive_of(addon: &serde_json::Value) -> Option<Option<downloads::Mirror>> {
    if addon["links"].as_array().is_some_and(|l| !l.is_empty()) {
        return Some(None);
    }
    addon["pages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str())
        .find_map(|p| crate::resolvers::classify(p).map(|(_, host)| Some(downloads::Mirror { page: p.to_string(), host: host.to_string() })))
}

/// The archive of an add-on KDN could not bring, by its release on kryo.to.
pub(crate) fn archive_source(listing: &serde_json::Value, release: &str) -> Option<Option<downloads::Mirror>> {
    archive_of(listing["addons"].as_array()?.iter().find(|a| id_of(a) == release)?)
}

/// The rows to queue for `ids` from kryo.to's `addons` list. Ours (kryo.to's
/// own filehost) first; else a mirror Kryoto downloads from by itself; an
/// add-on with neither is left to the download window (`true`). Pure, for the tests.
fn requests_for(addons: &[serde_json::Value], ids: &[String]) -> (Vec<downloads::AddonRequest>, bool) {
    let mut out = Vec::new();
    let mut store = false;
    for want in ids {
        let Some(addon) = addons.iter().find(|a| &id_of(a) == want) else { continue };
        // On KDN: its turn asks kryo.to for it (kdn.rs `run_addon`).
        let mirror = match if addon["format"].as_str() == Some("depot") { Some(None) } else { archive_of(addon) } {
            Some(mirror) => mirror,
            None => {
                store = true;
                continue;
            }
        };
        out.push(downloads::AddonRequest {
            release: want.clone(),
            label: addon["label"].as_str().filter(|l| !l.trim().is_empty()).unwrap_or("Add-on").to_string(),
            repair: addon["kind"].as_str() == Some("repair"),
            mirror,
            total: addon["kdn"]["downloadSize"].as_u64().or_else(|| addon["download_size"].as_str().and_then(size_bytes)),
        });
    }
    (out, store)
}

/// Add-ons pressed on an installed game's card (one, or "Add all DLC"): each
/// is queued for this game and applies to its folder when it lands. Nothing
/// opens; the card follows the rows. Signed out there is no link to mint, so
/// the answer says to use the game's download window instead. `pack`: one
/// language pack pressed by itself, whose language the game takes once it
/// lands, however it is downloaded.
#[tauri::command]
pub async fn addons_get(app: AppHandle, game_id: String, ids: Vec<String>, pack: Option<AskedPack>) -> Result<AddonsGot, String> {
    crate::required::refuse()?;
    let game = library::load(&app)?.iter().find(|g| g.id == game_id).cloned().ok_or("That game is no longer in the library.")?;
    let slug = game.slug.clone().ok_or("This game is not from kryo.to, so it has no add-ons there.")?;
    if library::is_running(&app, &game.id) {
        return Err(format!("Close {} first: its files are in use.", game.title));
    }
    // Only a signed-in app can mint them (KB-0326): a guest gets the window.
    let Some(session) = crate::phone::session(&app).ok().filter(|s| s.signed_in()) else {
        remember_pack(&app, &game.id, pack)?;
        return Ok(AddonsGot { queued: Vec::new(), store: true });
    };
    let listing = crate::phone::listing(&session, &slug).await?;
    let addons = listing["addons"].as_array().cloned().unwrap_or_default();
    let (requests, store) = requests_for(&addons, &ids);
    if requests.is_empty() && !store {
        return Err("kryo.to no longer has that add-on. Reopen the game's page to see what it has now.".into());
    }
    remember_pack(&app, &game.id, pack)?;
    Ok(AddonsGot { queued: enqueue_all(&app, &game, requests)?, store })
}

fn enqueue_all<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, requests: Vec<downloads::AddonRequest>) -> Result<Vec<String>, String> {
    let mut queued = Vec::new();
    for req in requests {
        let label = req.label.clone();
        queued.push(downloads::enqueue_addon(app, game, req)?);
        crate::logging::info("addons", &format!("{label} queued for {}", game.title));
    }
    Ok(queued)
}

/// Queue add-ons of `game` by their release ids, from kryo.to's listing.
pub(crate) fn enqueue<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, listing: &serde_json::Value, ids: &[String]) -> Result<Vec<String>, String> {
    enqueue_all(app, game, requests_for(listing["addons"].as_array().map_or(&[], |v| v), ids).0)
}

/// Note the language pack pressed on the game, for when it lands
/// (`language_on_landing`). The last one pressed is the one that counts.
fn remember_pack(app: &AppHandle, game_id: &str, pack: Option<AskedPack>) -> Result<(), String> {
    let Some(pack) = pack else { return Ok(()) };
    let Some(language) = crate::player_name::clean_language(&pack.language) else { return Ok(()) };
    library::update(app, |games| {
        if let Some(g) = games.iter_mut().find(|g| g.id == game_id) {
            g.asked_pack = Some(AskedPack { label: pack.label, language });
        }
        Ok(())
    })
}

/// A repair fix (kryo.to kind `repair`: Online-Fix's generic fix, packed by
/// Forge) goes in as a repair rather than an add-on: checked against the game
/// (`kryoto_repair::fixpack`: its own app id, the game's folder layout, the
/// architecture) and copied under the repair journal, so a failure puts every
/// replaced file back and Properties > Repair can undo it, Steam's own dlls
/// included. A plain add-on's undo only deletes what it wrote, which would
/// leave the game without the dlls the fix replaced.
async fn install_fix<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    settings: &crate::settings::Settings,
    item: &downloads::Download,
    game: &LibraryGame,
    label: &str,
    from: Files,
) -> Result<(), String> {
    use kryoto_repair::fixpack;
    let root = game_root(app, game);
    let staging = match &from {
        Files::Archive => root.with_file_name(format!(".{}.fix", downloads::safe_name(&game.title))),
        Files::Kdn { staging, .. } => staging.clone(),
    };
    let from_c = from.clone();
    let archive = PathBuf::from(&item.archive_path);
    let progress_app = app.clone();
    let pid = id.to_string();
    let (root_c, staging_c) = (root.clone(), staging.clone());
    let plan = tauri::async_runtime::spawn_blocking(move || -> Result<fixpack::Plan, String> {
        let result = (|| {
            from_c.ready(&archive, &staging_c, &|done, total| downloads::extract_progress(&progress_app, &pid, done, total))?;
            let manifest = fixpack::read_manifest(&staging_c)
                .ok_or("This fix has no kryoto-fix.json, so Kryoto cannot tell which game it is for.")?;
            let scope = fixpack::scope_of_dir(&staging_c)?;
            let plan = fixpack::plan(&staging_c, &scope, &root_c, &manifest.steam_appid)?;
            fixpack::apply(&staging_c, &root_c, &plan, &manifest.package_sha256.chars().take(12).collect::<String>())?;
            Ok::<_, String>(plan)
        })();
        let _ = std::fs::remove_dir_all(&staging_c);
        result
    })
    .await
    .map_err(|e| e.to_string())?;
    let plan = plan.map_err(|e| {
        crate::logging::error("addons", &format!("{label} on {}: {e}", game.title));
        e
    })?;
    if let Some(path) = downloads::unshared_archive(app, item).filter(|_| settings.delete_archives && matches!(from, Files::Archive)) {
        let _ = std::fs::remove_file(path);
    }
    downloads::finish_as(app, id, game);
    crate::logging::info("addons", &format!("{label} applied to {} as a repair ({} files)", game.title, plan.placements.len()));
    let _ = app.emit("library-changed", ());
    let _ = app.emit(
        "notify",
        downloads::Notice::new(
            &format!("{label} applied"),
            &format!("{} is set up for Online-Fix. Steam must be running. Undo it under Properties > Repair.", game.title),
            Some(game.id.clone()),
        ),
    );
    Ok(())
}

/// Take an add-on out again: delete every file it wrote, put back the game's
/// files it replaced, then remove any folders it left empty.
#[tauri::command(async)]
pub fn addon_undo<R: Runtime>(app: AppHandle<R>, game_id: String, file: String) -> Result<LibraryGame, String> {
    let _busy = crate::busy::enter(&game_id, "having an add-on taken out")?;
    let game = library::load(&app)?.iter().find(|g| g.id == game_id).cloned().ok_or("That game is no longer in the library.")?;
    let at = game.addons.iter().position(|a| a.file == file).ok_or("That add-on is not applied.")?;
    let addon = game.addons[at].clone();
    // In use, some of its files would stay and others go.
    if library::is_running(&app, &game.id) {
        return Err("Close the game first.".into());
    }
    finish_cut_off(&app, &game)?;
    let root = game_root(&app, &game);
    let _lock = crate::busy::lock(&root)?;
    let mut left = addon.clone();
    let mut later = game.addons[at + 1..].to_vec();
    let undone = remove(&root, &mut left, &mut later);
    // Saved whether or not it got to the end: what it did is done, and the
    // record says what is left, so Undo again carries on from there.
    let updated = library::update(&app, |games| {
        let g = games.iter_mut().find(|g| g.id == game_id).ok_or("That game is no longer in the library.")?;
        for a in g.addons.iter_mut() {
            if a.file == file {
                (a.files, a.replaced) = (left.files.clone(), left.replaced.clone());
            } else if let Some(after) = later.iter().find(|l| l.file == a.file) {
                // The add-ons on top of it now keep what it kept.
                a.replaced = after.replaced.clone();
            }
        }
        if undone.is_ok() {
            g.addons.retain(|a| a.file != file);
        }
        Ok(g.clone())
    })?;
    let _ = app.emit("library-changed", ());
    let Undone { put_back, missing } = undone?;
    crate::logging::info("addons", &format!("{} removed from {} ({put_back} files put back)", addon.label, game.title));
    // Said, not skipped quietly: the game is missing these files now.
    if !missing.is_empty() {
        crate::logging::warn("addons", &format!("{}: the game's own {} not found to put back", addon.label, missing.join(", ")));
        let _ = app.emit(
            "notify",
            downloads::Notice::new(
                &format!("{} removed, with files missing", addon.label),
                &format!(
                    "Kryoto could not find the game's own {} to put back. Get the files back under Properties > Emulator & fixes > Files.",
                    missing.join(", ")
                ),
                Some(game.id.clone()),
            ),
        );
    }
    Ok(updated)
}

/// What an Undo did with the game's files it had replaced.
#[derive(Debug, Default)]
struct Undone {
    put_back: usize,
    /// Originals it had no kept copy of (see `remove`).
    missing: Vec<String>,
}

/// Undo on disk: the add-on's files out, the originals back, its empty folders gone.
///
/// `later` are the add-ons applied after it, in order. One that wrote over a
/// file of this one kept this one's copy as its original, so that file stays:
/// the first such add-on is given this one's original instead (or none, when
/// this one added the file), and its own Undo then puts the game's file back.
///
/// Each step is struck off `addon` as it is done. When one fails (a file in
/// use), the caller saves what is left, and Undo again carries on from there
/// instead of doing a step twice: handing over an original it already handed
/// over, or deleting one it already put back.
///
/// Says which originals it should put back and found no copy of (their kept
/// files were lost, as a Move or Rename folder used to leave them), so the
/// player hears which of the game's files are missing.
fn remove(root: &Path, addon: &mut InstalledAddon, later: &mut [InstalledAddon]) -> Result<Undone, String> {
    let undone = take_away(root, addon, later)?;
    let _ = std::fs::remove_dir_all(backup_dir(root, &addon.file));
    let _ = std::fs::remove_dir(backups_of(root));
    Ok(undone)
}

/// `remove` for the files on `addon`'s lists only: its other kept files stay.
fn take_away(root: &Path, addon: &mut InstalledAddon, later: &mut [InstalledAddon]) -> Result<Undone, String> {
    let backup = backup_dir(root, &addon.file);
    let mut dirs: Vec<PathBuf> = Vec::new();
    let taken_out = take_out(root, &backup, addon, later, &mut dirs);
    // Deepest first; remove_dir only succeeds on an empty folder.
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    dirs.dedup();
    for d in dirs {
        let _ = std::fs::remove_dir(d);
    }
    taken_out?;
    let mut undone = Undone::default();
    for rel in addon.replaced.clone() {
        let kept = crate::launch::inside(&backup, &rel)?;
        let path = crate::launch::inside(root, &rel)?;
        if !kept.is_file() {
            // Stays on the list: said again if this Undo has to be retried.
            undone.missing.push(rel);
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Could not put back {rel}: {e}"))?;
        }
        std::fs::rename(&kept, &path).map_err(|e| format!("Could not put back {rel}: {e}"))?;
        addon.replaced.retain(|r| r != &rel);
        undone.put_back += 1;
    }
    Ok(undone)
}

/// The add-on's files out of the game, or handed over to the add-on above
/// them; the folders they were in go into `dirs`, to remove when empty.
fn take_out(root: &Path, backup: &Path, addon: &mut InstalledAddon, later: &mut [InstalledAddon], dirs: &mut Vec<PathBuf>) -> Result<(), String> {
    for rel in addon.files.clone() {
        if let Some(above) = later.iter_mut().find(|a| a.files.contains(&rel)) {
            hand_over(root, backup, addon.replaced.contains(&rel), above, &rel)?;
            addon.replaced.retain(|r| r != &rel);
        } else {
            let path = crate::launch::inside(root, &rel)?;
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Could not delete {rel}: {e}")),
            }
            let mut parent = path.parent().map(Path::to_path_buf);
            while let Some(p) = parent {
                if p == root || !p.starts_with(root) {
                    break;
                }
                dirs.push(p.clone());
                parent = p.parent().map(Path::to_path_buf);
            }
        }
        addon.files.retain(|r| r != &rel);
    }
    Ok(())
}

/// `rel` stays as `above` wrote it. What `above` kept for it was this
/// add-on's copy; it keeps the game's original instead, or nothing when this
/// add-on added the file (`replaced` false), so its Undo deletes it. An
/// original that was lost stays on `above`'s list with nothing kept, so its
/// Undo says the game's file is missing rather than putting this one's back.
fn hand_over(root: &Path, backup: &Path, replaced: bool, above: &mut InstalledAddon, rel: &String) -> Result<(), String> {
    let theirs = crate::launch::inside(&backup_dir(root, &above.file), rel)?;
    let kept = crate::launch::inside(backup, rel)?;
    if replaced && kept.is_file() {
        if let Some(parent) = theirs.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Could not keep {rel}: {e}"))?;
        }
        std::fs::rename(&kept, &theirs).map_err(|e| format!("Could not keep {rel}: {e}"))?;
    } else {
        match std::fs::remove_file(&theirs) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not let go of {rel}: {e}")),
        }
    }
    if !replaced {
        above.replaced.retain(|r| r != rel);
    } else if !above.replaced.contains(rel) {
        above.replaced.push(rel.clone());
        above.replaced.sort();
    }
    Ok(())
}

/// For kdn.rs's tests: an add-on's staging into a game that has `list`, and out again.
#[cfg(test)]
pub(crate) fn put_in_for_test(staging: &Path, root: &Path, label: &str, list: &[InstalledAddon]) -> InstalledAddon {
    let done = put_in(staging, root, label, list, true, None).unwrap();
    InstalledAddon { label: label.into(), file: label.into(), files: done.files, replaced: done.replaced, kdn_manifest: Some("test".into()), ..Default::default() }
}

#[cfg(test)]
pub(crate) fn remove_for_test(root: &Path, mut addon: InstalledAddon) {
    remove(root, &mut addon, &mut []).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_applied_add_on_says_where_its_files_are() {
        let files = ["Run/start.sh".to_string(), "Run/a.so".into(), "readme.txt".into()];
        assert_eq!(landed(&files), "Run, readme.txt");
        assert!(brings_a_start_file(&files) && !brings_a_start_file(&files[1..]));
        let said = added_text("MechWarrior 4", Path::new("/games/mw4"), 3, true);
        assert!(said.contains("3 files are in MechWarrior 4's folder, /games/mw4") && said.contains("Properties"), "{said}");
        assert!(!added_text("X", Path::new("/x"), 1, false).contains("Properties"));
    }

    #[test]
    fn an_addon_is_queued_from_our_copy_else_a_mirror_else_left_to_the_window() {
        let addons = vec![
            serde_json::json!({ "id": 11, "label": "DLC: Firebird", "kind": "addon", "download_size": "1.5 GB", "links": [{ "name": "Forts DLC - Firebird - Kryoto.7z" }], "pages": ["https://pixeldrain.com/u/abc"] }),
            serde_json::json!({ "id": "12", "label": "", "kind": "repair", "download_size": null, "links": [], "pages": ["https://pixeldrain.com/u/def"] }),
            serde_json::json!({ "id": 13, "label": "DLC: Torrent only", "links": [], "pages": ["https://example.com/thing.torrent"] }),
        ];
        let ids = ["11", "12", "13", "99"].map(String::from);
        let (reqs, store) = requests_for(&addons, &ids);
        assert!(store, "the add-on Kryoto cannot fetch goes to the download window");
        assert_eq!(reqs.len(), 2);
        assert_eq!((reqs[0].release.as_str(), reqs[0].label.as_str()), ("11", "DLC: Firebird"));
        assert!(reqs[0].mirror.is_none() && !reqs[0].repair);
        assert_eq!(reqs[0].total, Some(1_610_612_736));
        assert_eq!(reqs[1].label, "Add-on");
        assert!(reqs[1].repair);
        assert_eq!(reqs[1].mirror.as_ref().map(|m| m.page.as_str()), Some("https://pixeldrain.com/u/def"));
        assert_eq!(size_bytes("300 MB"), Some(314_572_800));
        assert_eq!(size_bytes("about"), None);
    }

    #[test]
    fn an_addon_on_kdn_is_fetched_by_the_app_with_its_archive_behind_it() {
        let depot = |id: i64, pages: serde_json::Value| serde_json::json!({ "id": id, "label": "DLC: Firebird", "format": "depot", "kdn": { "manifestId": "a".repeat(64), "downloadSize": 1234 }, "download_size": "9 GB", "links": [], "pages": pages });
        let addons = vec![depot(21, serde_json::json!([])), depot(22, serde_json::json!(["https://pixeldrain.com/u/abc"]))];
        let (reqs, store) = requests_for(&addons, &["21".to_string(), "22".into()]);
        assert!(!store && reqs.len() == 2);
        assert!(reqs.iter().all(|r| r.mirror.is_none() && r.total == Some(1234)));
        let listing = serde_json::json!({ "addons": addons });
        assert!(archive_source(&listing, "21").is_none(), "only on KDN");
        assert_eq!(archive_source(&listing, "22").unwrap().unwrap().page, "https://pixeldrain.com/u/abc");
        assert!(archive_source(&listing, "23").is_none());
    }

    #[test]
    fn an_addon_from_kdn_keeps_the_name_it_went_in_under() {
        let game = LibraryGame { addons: vec![InstalledAddon { label: "DLC: Firebird".into(), file: "Forts DLC - Firebird - Kryoto.7z".into(), ..Default::default() }], ..Default::default() };
        let row = downloads::Download::default();
        let kdn = Files::Kdn { staging: PathBuf::new(), manifest_id: "a".into() };
        assert_eq!(file_of(&game, &row, "dlc: firebird", &kdn), "Forts DLC - Firebird - Kryoto.7z");
        assert_eq!(file_of(&game, &row, "DLC: Moonshine", &kdn), "DLC: Moonshine");
        // A label is no folder name: what it keeps still lands beside the others.
        let root = Path::new("/games/Forts");
        assert_eq!(backup_dir(root, "DLC: Moonshine").parent(), Some(backups_of(root).as_path()));
    }

    /// A new build of an add-on: what it no longer has goes, with the game's
    /// own file back under it, or under the add-on that went on after.
    #[test]
    fn a_new_build_takes_out_what_the_last_one_had() {
        let tmp = tempfile::tempdir().unwrap();
        let (game, staging) = (tmp.path().join("Game"), tmp.path().join(".Game.7.installing"));
        let write = |root: &Path, files: &[(&str, &str)]| {
            for (rel, body) in files {
                let p = root.join(rel);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, body).unwrap();
            }
        };
        let read = |rel: &str| std::fs::read_to_string(game.join(rel)).ok();
        write(&game, &[("a.pak", "game a"), ("b.pak", "game b"), ("c.pak", "game c")]);
        let mut list: Vec<InstalledAddon> = Vec::new();
        let put = |list: &mut Vec<InstalledAddon>, label: &str, files: &[(&str, &str)], whole| {
            write(&staging, files);
            let done = put_in(&staging, &game, label, list, whole, None).unwrap();
            assert!(!staging.exists());
            for l in &done.later {
                list.iter_mut().find(|a| a.file == l.file).unwrap().replaced = l.replaced.clone();
            }
            let new = InstalledAddon { label: label.into(), file: label.into(), files: done.files, replaced: done.replaced, ..Default::default() };
            match list.iter_mut().find(|a| a.file == label) {
                Some(slot) => *slot = new,
                None => list.push(new),
            }
        };
        put(&mut list, "DLC", &[("a.pak", "dlc a"), ("b.pak", "dlc b"), ("dlc/old.pak", "old"), ("dlc/same.pak", "same")], true);
        put(&mut list, "Fix", &[("b.pak", "fix b")], true);
        put(&mut list, "DLC", &[("c.pak", "dlc c"), ("dlc/same.pak", "same 2")], true);
        assert_eq!(list[0].files, ["c.pak", "dlc/same.pak"]);
        assert_eq!(list[0].replaced, ["c.pak"]);
        assert_eq!(read("a.pak").as_deref(), Some("game a"), "the game's own is back");
        assert_eq!(read("b.pak").as_deref(), Some("fix b"), "the later add-on's stays");
        assert!(read("dlc/old.pak").is_none());
        // Both out again, whichever order: the game as it was.
        let mut later = list.split_off(1);
        remove(&game, &mut list[0], &mut later).unwrap();
        remove(&game, &mut later[0], &mut []).unwrap();
        assert_eq!(["a.pak", "b.pak", "c.pak"].map(|f| read(f).unwrap()), ["game a", "game b", "game c"]);
        assert!(!game.join("dlc").exists());

        // An archive may be only a part of it (a patch): nothing goes.
        let mut list = Vec::new();
        put(&mut list, "Pack", &[("x.pak", "1"), ("y.pak", "1")], false);
        put(&mut list, "Pack", &[("x.pak", "2")], false);
        assert_eq!(list[0].files, ["x.pak", "y.pak"]);
        assert_eq!(read("y.pak").as_deref(), Some("1"));
    }

    #[test]
    fn undo_deletes_what_it_added_and_puts_back_what_it_replaced() {
        let base = std::env::temp_dir().join("kryoto-addon-test");
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("Game");
        let addon = base.join("addon");
        std::fs::create_dir_all(game.join("bin")).unwrap();
        std::fs::write(game.join("bin/steam_api64.dll"), "original").unwrap();
        std::fs::write(game.join("save.dat"), "save").unwrap();
        std::fs::create_dir_all(addon.join("bin")).unwrap();
        std::fs::create_dir_all(addon.join("lang/ja")).unwrap();
        std::fs::write(addon.join("bin/steam_api64.dll"), "online").unwrap();
        std::fs::write(addon.join("lang/ja/text.pak"), "ja").unwrap();

        let backup = backup_dir(&game, "Game - DLC Japan - kryoto.7z");
        let mut done = Applied::default();
        move_recording(&addon, &game, &game, &backup, &[], &[], &mut done).unwrap();
        done.files.sort();
        assert_eq!(done.files, ["bin/steam_api64.dll", "lang/ja/text.pak"]);
        assert_eq!(done.replaced, ["bin/steam_api64.dll"]);
        assert_eq!(std::fs::read_to_string(game.join("bin/steam_api64.dll")).unwrap(), "online");

        // Applied again (downloaded twice): the kept original is not overwritten.
        std::fs::create_dir_all(addon.join("bin")).unwrap();
        std::fs::write(addon.join("bin/steam_api64.dll"), "online 2").unwrap();
        let mut again = Applied::default();
        move_recording(&addon, &game, &game, &backup, &done.files, &[], &mut again).unwrap();
        assert!(again.replaced.is_empty());

        let mut record = InstalledAddon { label: "DLC: Japan".into(), file: "Game - DLC Japan - kryoto.7z".into(), files: done.files, replaced: done.replaced, ..Default::default() };
        assert!(remove(&game, &mut record, &mut []).unwrap().missing.is_empty());
        assert_eq!(std::fs::read_to_string(game.join("bin/steam_api64.dll")).unwrap(), "original");
        assert!(!game.join("lang").exists());
        assert!(!backups_of(&game).exists());
        assert!(game.join("save.dat").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_language_pack_sets_the_language_when_it_lands_not_when_it_is_asked_for() {
        let asked = || AskedPack { label: "Language: Japanese".into(), language: "japanese".into() };
        let mut game = LibraryGame { asked_pack: Some(asked()), ..Default::default() };

        // Another add-on landing changes nothing: the pack may still fail or be canceled.
        assert_eq!(language_on_landing(&mut game, "DLC: Soundtrack", "english"), None);
        assert_eq!(game.game_language, None);
        assert_eq!(game.asked_pack, Some(asked()));

        // The pack itself, from the card or the download window.
        assert_eq!(language_on_landing(&mut game, "language: japanese ", "english"), Some(("japanese".into(), true)));
        assert_eq!(game.game_language.as_deref(), Some("japanese"));
        assert_eq!(game.asked_pack, None);

        // A language picked in Properties meanwhile, or Settings' own, stays.
        let mut chosen = LibraryGame { asked_pack: Some(asked()), game_language: Some("german".into()), ..Default::default() };
        assert_eq!(language_on_landing(&mut chosen, "Language: Japanese", "english"), Some(("japanese".into(), false)));
        assert_eq!(chosen.game_language.as_deref(), Some("german"));
        assert_eq!(chosen.asked_pack, None);
        let mut same = LibraryGame { asked_pack: Some(asked()), ..Default::default() };
        assert_eq!(language_on_landing(&mut same, "Language: Japanese", "japanese"), Some(("japanese".into(), false)));
        assert_eq!(same.game_language, None);

        // Not asked for (downloaded from the Store page alone): left as it was.
        let mut plain = LibraryGame::default();
        assert_eq!(language_on_landing(&mut plain, "Language: Japanese", "english"), None);
        assert_eq!(plain.game_language, None);
    }

    #[test]
    fn landing_again_keeps_what_the_first_landing_said() {
        let applied = |set_language| InstalledAddon { label: "Language: Japanese".into(), set_language, ..Default::default() };
        // A first landing says what it did.
        assert_eq!(set_language_on_landing(None, true), Some(true));
        assert_eq!(set_language_on_landing(None, false), Some(false));
        // Downloaded again, it still set the language it set the first time.
        assert_eq!(set_language_on_landing(Some(&applied(Some(true))), false), Some(true));
        assert_eq!(set_language_on_landing(Some(&applied(Some(false))), false), Some(false));
        assert_eq!(set_language_on_landing(Some(&applied(Some(false))), true), Some(true));
        // Applied before Kryoto kept this: still unknown, so Remove still
        // resets the Language older Kryoto set at Add.
        assert_eq!(set_language_on_landing(Some(&applied(None)), false), None);
        assert_eq!(set_language_on_landing(Some(&applied(None)), true), Some(true));
    }

    /// Every file under `dir` with its text, relative and with `/`.
    fn tree(dir: &Path) -> std::collections::BTreeMap<String, String> {
        let mut out = std::collections::BTreeMap::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(d) = todo.pop() {
            for entry in std::fs::read_dir(&d).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    todo.push(path);
                } else {
                    let rel = path.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
                    out.insert(rel, std::fs::read_to_string(&path).unwrap());
                }
            }
        }
        out
    }

    /// Apply an add-on of `files` to `game` as `install` does, and its record.
    fn apply(game: &Path, label: &str, file: &str, files: &[(&str, &str)]) -> InstalledAddon {
        let src = game.with_file_name(format!("{file}.src"));
        for (rel, text) in files {
            std::fs::create_dir_all(src.join(rel).parent().unwrap()).unwrap();
            std::fs::write(src.join(rel), text).unwrap();
        }
        let mut done = Applied::default();
        move_recording(&src, game, game, &backup_dir(game, file), &[], &[], &mut done).unwrap();
        std::fs::remove_dir_all(&src).unwrap();
        done.files.sort();
        InstalledAddon { label: label.into(), file: file.into(), files: done.files, replaced: done.replaced, ..Default::default() }
    }

    #[test]
    fn an_addon_that_could_not_go_in_leaves_the_game_as_it_was() {
        let base = std::env::temp_dir().join("kryoto-addon-cut-test");
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("a.pak"), "game").unwrap();
        // Nothing can go into `mods/`: a file is in its place.
        std::fs::write(game.join("mods"), "in the way").unwrap();
        let before = tree(&game);
        let src = base.join("src");
        std::fs::create_dir_all(src.join("mods/deep")).unwrap();
        std::fs::create_dir_all(src.join("lang")).unwrap();
        for f in ["a.pak", "lang/new.pak", "mods/deep/m.pak"] {
            std::fs::write(src.join(f), "add-on").unwrap();
        }
        assert!(move_in(&src, &game, &backup_dir(&game, "a.7z"), &[], &[], None).is_err());
        assert_eq!(tree(&game), before, "half an add-on is taken out again");
        assert!(!game.join("lang").exists() && !backups_of(&game).exists());
        // Retry, with nothing in the way, and Undo: the game's own file is back.
        std::fs::remove_file(game.join("mods")).unwrap();
        let vanilla = tree(&game);
        let mut list = vec![apply(&game, "DLC: A", "a.7z", &[("a.pak", "add-on"), ("mods/deep/m.pak", "add-on")])];
        undo(&game, &mut list, "a.7z");
        assert_eq!(tree(&game), vanilla);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_addon_cut_off_anywhere_is_taken_out_at_the_next_start() {
        let base = std::env::temp_dir().join("kryoto-addon-crash-test");
        let game = base.join("Game");
        let src = base.join("src");
        let note = going_in_path(&base.join("data"), "id-1");
        let names = ["a.pak", "lang/new.pak", "mods/deep/m.pak"];
        // Stopped after each step: a file of the game's moved aside, a new one in.
        for stop in (0..=4).rev() {
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&game).unwrap();
            std::fs::write(game.join("a.pak"), "game").unwrap();
            std::fs::write(game.join("save.dat"), "mine").unwrap();
            for f in names {
                std::fs::create_dir_all(src.join(f).parent().unwrap()).unwrap();
                std::fs::write(src.join(f), "add-on").unwrap();
            }
            let before = tree(&game);
            let mut going = GoingIn { game_id: "id-1".into(), game: "Game".into(), label: "DLC: A".into(), file: "a.7z".into(), root: game.clone(), files: vec![], replaced: vec![], made: vec![] };
            going.plan(&src, &[], &[]).unwrap();
            going.write(&note).unwrap();
            let kept = backup_dir(&game, "a.7z");
            let step = |from: PathBuf, to: PathBuf| {
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::rename(from, to).unwrap();
            };
            let steps = [(game.join("a.pak"), kept.join("a.pak")), (src.join("a.pak"), game.join("a.pak")), (src.join(names[1]), game.join(names[1])), (src.join(names[2]), game.join(names[2]))];
            for (from, to) in steps.into_iter().take(stop) {
                step(from, to);
            }
            // As the next start reads it.
            let going: GoingIn = serde_json::from_slice(&std::fs::read(&note).unwrap()).unwrap();
            assert!(!going.recorded(&[]));
            assert!(going.take_out().is_empty());
            assert_eq!(tree(&game), before, "stopped after step {stop}");
            assert!(!game.join("lang").exists() && !game.join("mods").exists() && !backups_of(&game).exists());
            assert!(going.take_out().is_empty() && tree(&game) == before, "twice is harmless");
        }
        // One that is in, and on the game's record, stays.
        let going = GoingIn { game_id: "id-1".into(), game: "Game".into(), label: "DLC: A".into(), file: "a.7z".into(), root: game.clone(), files: vec![], replaced: vec![], made: vec![] };
        let done = put_in(&src, &game, "a.7z", &[], false, Some((&note, going))).unwrap();
        let on_record = InstalledAddon { file: "a.7z".into(), files: done.files, replaced: done.replaced, ..Default::default() };
        let going: GoingIn = serde_json::from_slice(&std::fs::read(&note).unwrap()).unwrap();
        assert!(going.recorded(std::slice::from_ref(&on_record)));
        assert!(!going.recorded(&[InstalledAddon { files: vec!["a.pak".into()], ..on_record }]));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// `a.7z` cut off in `game` after its first `moved` files, as the note says.
    fn cut_off(base: &Path, game: &Path, files: &[&str], moved: usize) -> PathBuf {
        let (src, note) = (base.join("src"), going_in_path(&base.join("data"), "id-1"));
        for f in files {
            std::fs::create_dir_all(src.join(f).parent().unwrap()).unwrap();
            std::fs::write(src.join(f), "add-on").unwrap();
        }
        let mut going = GoingIn { game_id: "id-1".into(), game: "Game".into(), label: "DLC: A".into(), file: "a.7z".into(), root: game.to_path_buf(), files: vec![], replaced: vec![], made: vec![] };
        going.plan(&src, &[], &[]).unwrap();
        going.write(&note).unwrap();
        for f in &files[..moved] {
            let (at, kept) = (game.join(f), backup_dir(game, "a.7z").join(f));
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            if at.exists() {
                std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
                std::fs::rename(&at, &kept).unwrap();
            }
            std::fs::rename(src.join(f), &at).unwrap();
        }
        std::fs::remove_dir_all(&src).unwrap();
        note
    }

    #[test]
    fn a_cut_off_addon_goes_before_the_game_is_changed_again() {
        let base = std::env::temp_dir().join(format!("kryoto-addon-cut-off-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (game, src) = (base.join("Game"), base.join("again"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("a.pak"), "game").unwrap();
        let before = tree(&game);
        let note = cut_off(&base, &game, &["a.pak", "new/b.pak", "c.pak"], 2);
        // Moved since, as a game whose drive was away at the start may be.
        let game = { let to = base.join("Moved"); std::fs::rename(&game, &to).unwrap(); carry_backups(&game, &to).unwrap(); to };
        finish_note(&note, &game, &[]).unwrap();
        assert!(!note.exists() && tree(&game) == before && !game.join("new").exists());
        // The same add-on again keeps the game's own file, not its own half.
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.pak"), "add-on").unwrap();
        put_in(&src, &game, "a.7z", &[], false, None).unwrap();
        assert_eq!(std::fs::read_to_string(backup_dir(&game, "a.7z").join("a.pak")).unwrap(), "game");
        // One the game has on its record stays.
        let note = cut_off(&base, &game, &["d.pak"], 1);
        finish_note(&note, &game, &[InstalledAddon { file: "a.7z".into(), files: vec!["d.pak".into()], ..Default::default() }]).unwrap();
        assert!(!note.exists() && game.join("d.pak").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn what_an_older_build_left_kept_never_goes_over_the_new_one() {
        let base = std::env::temp_dir().join(format!("kryoto-addon-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("Game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(backup_dir(&game, "a.7z")).unwrap();
        // An update shipped a.pak itself: the add-on let it go, its copy stayed.
        std::fs::write(backup_dir(&game, "a.7z").join("a.pak"), "old build").unwrap();
        std::fs::write(game.join("a.pak"), "new build").unwrap();
        // The add-on again, and the PC stopped before its first file moved.
        let note = cut_off(&base, &game, &["a.pak"], 0);
        finish_note(&note, &game, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(game.join("a.pak")).unwrap(), "new build");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The add-on `file` in `list` downloaded again with `files`, as `install` does.
    fn apply_again(game: &Path, list: &mut [InstalledAddon], file: &str, files: &[(&str, &str)]) {
        let at = list.iter().position(|a| a.file == file).unwrap();
        let src = game.with_file_name(format!("{file}.src"));
        for (rel, text) in files {
            std::fs::create_dir_all(src.join(rel).parent().unwrap()).unwrap();
            std::fs::write(src.join(rel), text).unwrap();
        }
        let own = list[at].files.clone();
        let mut done = Applied::default();
        move_recording(&src, game, game, &backup_dir(game, file), &own, &under(game, &list[at + 1..], &own), &mut done).unwrap();
        std::fs::remove_dir_all(&src).unwrap();
        list[at].files.extend(done.files);
        list[at].replaced.extend(done.replaced);
        for l in [&mut list[at].files, &mut list[at].replaced] {
            l.sort();
            l.dedup();
        }
    }

    /// `addon_undo` on disk and in the list: what is left of it is kept when
    /// it fails, and it is gone from the list when it is done.
    fn try_undo(game: &Path, list: &mut Vec<InstalledAddon>, file: &str) -> Result<Undone, String> {
        let at = list.iter().position(|a| a.file == file).unwrap();
        let mut left = list[at].clone();
        let undone = remove(game, &mut left, &mut list[at + 1..]);
        list[at] = left;
        if undone.is_ok() {
            list.remove(at);
        }
        undone
    }

    fn undo(game: &Path, list: &mut Vec<InstalledAddon>, file: &str) {
        assert!(try_undo(game, list, file).unwrap().missing.is_empty());
    }

    #[test]
    fn two_addons_on_one_file_undo_to_the_original_in_either_order() {
        let base = std::env::temp_dir().join("kryoto-addon-stack-test");
        for order in ["a then b", "b then a", "a only", "language packs"] {
            let _ = std::fs::remove_dir_all(&base);
            let game = base.join("Game");
            std::fs::create_dir_all(game.join("lang")).unwrap();
            std::fs::write(game.join("lang/text.pak"), "game").unwrap();
            std::fs::write(game.join("game.exe"), "exe").unwrap();
            let vanilla = tree(&game);
            let (a, b) = if order == "language packs" { ("Language: Japanese", "Language: French") } else { ("DLC: A", "DLC: B") };
            // Both replace the game's text.pak, and both write a file the game does not have.
            let mut list = vec![apply(&game, a, "a.7z", &[("lang/text.pak", "A"), ("lang/extra.pak", "A")])];
            list.push(apply(&game, b, "b.7z", &[("lang/text.pak", "B"), ("lang/extra.pak", "B")]));
            assert_eq!(tree(&game)["lang/text.pak"], "B");
            match order {
                "b then a" => {
                    undo(&game, &mut list, "b.7z");
                    assert_eq!(tree(&game)["lang/text.pak"], "A");
                    undo(&game, &mut list, "a.7z");
                }
                "a only" => {
                    undo(&game, &mut list, "a.7z");
                    let now = tree(&game);
                    assert_eq!((now["lang/text.pak"].as_str(), now["lang/extra.pak"].as_str()), ("B", "B"), "B's files stay");
                    // B keeps the game's own text.pak now, and nothing for the file A added.
                    assert_eq!(list[0].replaced, ["lang/text.pak"]);
                    undo(&game, &mut list, "b.7z");
                }
                _ => {
                    undo(&game, &mut list, "a.7z");
                    undo(&game, &mut list, "b.7z");
                }
            }
            assert_eq!(tree(&game), vanilla, "{order}: the game's files as they were");
            assert!(!backups_of(&game).exists(), "{order}: no backups left");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_undo_that_stops_halfway_carries_on_without_losing_the_original() {
        let base = std::env::temp_dir().join("kryoto-addon-retry-test");
        for then in ["the same again", "the other first"] {
            let _ = std::fs::remove_dir_all(&base);
            let game = base.join("Game");
            std::fs::create_dir_all(game.join("lang")).unwrap();
            std::fs::write(game.join("lang/text.pak"), "game").unwrap();
            std::fs::write(game.join("game.exe"), "exe").unwrap();
            let vanilla = tree(&game);
            let mut list = vec![apply(&game, "Language: Japanese", "a.7z", &[("lang/text.pak", "A"), ("lang/z.pak", "A")])];
            list.push(apply(&game, "Language: French", "b.7z", &[("lang/text.pak", "B")]));
            // Something has z.pak open: here a folder in its place, which no file delete takes.
            std::fs::remove_file(game.join("lang/z.pak")).unwrap();
            std::fs::create_dir_all(game.join("lang/z.pak/open")).unwrap();
            assert!(try_undo(&game, &mut list, "a.7z").is_err());
            assert_eq!(list.len(), 2, "{then}: still applied");
            assert_eq!(tree(&game)["lang/text.pak"], "B");
            std::fs::remove_dir_all(game.join("lang/z.pak")).unwrap();
            std::fs::write(game.join("lang/z.pak"), "A").unwrap();
            if then == "the other first" {
                undo(&game, &mut list, "b.7z");
                assert_eq!(tree(&game)["lang/text.pak"], "game");
                undo(&game, &mut list, "a.7z");
            } else {
                undo(&game, &mut list, "a.7z");
                assert_eq!(tree(&game)["lang/text.pak"], "B");
                undo(&game, &mut list, "b.7z");
            }
            assert_eq!(tree(&game), vanilla, "{then}: the game's files as they were");
            assert!(!backups_of(&game).exists(), "{then}: no backups left");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn one_downloaded_again_under_another_stays_under_it() {
        let base = std::env::temp_dir().join("kryoto-addon-again-test");
        for order in ["a then b", "b then a"] {
            let _ = std::fs::remove_dir_all(&base);
            let game = base.join("Game");
            std::fs::create_dir_all(game.join("lang")).unwrap();
            std::fs::write(game.join("lang/text.pak"), "game").unwrap();
            let vanilla = tree(&game);
            let mut list = vec![apply(&game, "Language: Japanese", "a.7z", &[("lang/text.pak", "A")])];
            list.push(apply(&game, "Language: French", "b.7z", &[("lang/text.pak", "B")]));
            apply_again(&game, &mut list, "a.7z", &[("lang/text.pak", "A2")]);
            assert_eq!(tree(&game)["lang/text.pak"], "B", "the one applied last stays in the game");
            if order == "a then b" {
                undo(&game, &mut list, "a.7z");
                assert_eq!(tree(&game)["lang/text.pak"], "B", "French stays when Japanese goes");
                undo(&game, &mut list, "b.7z");
            } else {
                undo(&game, &mut list, "b.7z");
                assert_eq!(tree(&game)["lang/text.pak"], "A2");
                undo(&game, &mut list, "a.7z");
            }
            assert_eq!(tree(&game), vanilla, "{order}: the game's files as they were");
            assert!(!backups_of(&game).exists(), "{order}: no backups left");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Unpack a game update in `staging` over `game` as `downloads::install`
    /// does, with its backup in `backups` for Go back: what it wrote over.
    fn update(game: &Path, list: &mut [InstalledAddon], staging: &Path, backups: &Path) -> crate::game_update::Journal {
        let journal = crate::game_update::prepare(crate::game_update::Prepare {
            slug: "game",
            title: "Game",
            staging,
            dest: game,
            backup_root: backups,
            from_version: None,
            to_version: None,
        })
        .unwrap();
        let written = shipped(list, game, staging, game);
        for rel in journal.replaced.iter().chain(&journal.added) {
            std::fs::rename(staging.join(rel), game.join(rel)).unwrap();
        }
        let_go(list, &written, Some(&journal.dir));
        journal
    }

    /// An update cut off after its merge, before the library was saved: it
    /// never let go of the add-on's files, and `updated` is still the update
    /// before it. Its rollback at the next start must not hand that one's
    /// files (the build's own now) to the add-on, whose Undo would delete them.
    #[test]
    fn an_update_cut_off_before_the_library_was_saved_gives_back_nothing() {
        let base = std::env::temp_dir().join(format!("kryoto-addon-cut-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("Game");
        std::fs::create_dir_all(game.join("bin")).unwrap();
        std::fs::write(game.join("bin/text.pak"), "old build").unwrap();
        let mut list = vec![apply(&game, "Language: Japanese", "ja.7z", &[("bin/text.pak", "ja"), ("bin/font.ttf", "ja")])];
        let staging = base.join(".Game.installing");
        std::fs::create_dir_all(staging.join("bin")).unwrap();
        std::fs::write(staging.join("bin/text.pak"), "new build").unwrap();
        let first = update(&game, &mut list, &staging, &base.join("Backups"));
        assert_eq!(list[0].files, ["bin/font.ttf"]);
        let after_first = list.clone();
        // The second update merges, and the app stops before `let_go` is saved.
        std::fs::create_dir_all(staging.join("bin")).unwrap();
        std::fs::write(staging.join("bin/text.pak"), "newer build").unwrap();
        let mut cut = crate::game_update::prepare(crate::game_update::Prepare {
            slug: "game",
            title: "Game",
            staging: &staging,
            dest: &game,
            backup_root: &base.join("Backups 2"),
            from_version: None,
            to_version: None,
        })
        .unwrap();
        for rel in cut.replaced.iter().chain(&cut.added) {
            std::fs::rename(staging.join(rel), game.join(rel)).unwrap();
        }
        // The next start rolls it back (`recover_on_start`).
        crate::game_update::restore(&mut cut).unwrap();
        take_back(&mut list, &game, &game, &cut.replaced, &cut.dir);
        let lists = |l: &[InstalledAddon]| l.iter().map(|a| (a.files.clone(), a.replaced.clone(), a.updated.clone())).collect::<Vec<_>>();
        assert_eq!(lists(&list), lists(&after_first), "the first update's files stay the build's");
        assert_eq!(list[0].updated.journal.as_deref(), Some(first.dir.as_str()));
        undo(&game, &mut list, "ja.7z");
        let now = tree(&game);
        assert_eq!((now.len(), now["bin/text.pak"].as_str()), (1, "new build"), "{now:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn undo_after_an_update_keeps_the_new_builds_files() {
        let base = std::env::temp_dir().join("kryoto-addon-update-test");
        for then in ["kept", "gone back", "back one of two"] {
            let _ = std::fs::remove_dir_all(&base);
            let game = base.join("Game");
            std::fs::create_dir_all(game.join("bin")).unwrap();
            std::fs::write(game.join("bin/text.pak"), "old build").unwrap();
            let vanilla = tree(&game);
            let mut list = vec![apply(&game, "Language: Japanese", "ja.7z", &[("bin/text.pak", "ja"), ("bin/ja.pak", "ja"), ("bin/font.ttf", "ja")])];
            let applied = list[0].clone();
            // The update ships text.pak and, new in this build, ja.pak; not font.ttf.
            let staging = base.join(".Game.installing");
            std::fs::create_dir_all(staging.join("bin")).unwrap();
            std::fs::write(staging.join("bin/text.pak"), "new build").unwrap();
            std::fs::write(staging.join("bin/ja.pak"), "new build").unwrap();
            assert_eq!(shipped(&list, &game, &staging, &game), ["bin/ja.pak", "bin/text.pak"]);
            let mut journal = update(&game, &mut list, &staging, &base.join("Backups"));
            assert_eq!(list[0].files, ["bin/font.ttf"]);
            assert!(list[0].replaced.is_empty(), "the old build's text.pak is not put back over the new one");
            match then {
                "kept" => {
                    undo(&game, &mut list, "ja.7z");
                    let now = tree(&game);
                    assert_eq!(now.len(), 2, "the add-on's own font is gone: {now:?}");
                    assert_eq!((now["bin/text.pak"].as_str(), now["bin/ja.pak"].as_str()), ("new build", "new build"));
                }
                "gone back" => {
                    // Go back to the previous build (or the rollback, at the next start, of an update cut off).
                    crate::game_update::restore(&mut journal).unwrap();
                    take_back(&mut list, &game, &game, &journal.replaced, &journal.dir);
                    assert_eq!((&list[0].files, &list[0].replaced), (&applied.files, &applied.replaced));
                    undo(&game, &mut list, "ja.7z");
                    assert_eq!(tree(&game), vanilla, "the old build's own files, the add-on's gone");
                }
                _ => {
                    // A second update, of none of the add-on's files, then Go back: one step only.
                    std::fs::create_dir_all(staging.join("bin")).unwrap();
                    std::fs::write(staging.join("bin/text.pak"), "newer build").unwrap();
                    let mut second = update(&game, &mut list, &staging, &base.join("Backups 2"));
                    crate::game_update::restore(&mut second).unwrap();
                    take_back(&mut list, &game, &game, &second.replaced, &second.dir);
                    assert_eq!(list[0].files, ["bin/font.ttf"], "the first update's files stay the game's");
                    undo(&game, &mut list, "ja.7z");
                    let now = tree(&game);
                    assert_eq!((now.len(), now["bin/text.pak"].as_str()), (2, "new build"));
                }
            }
            assert!(!backups_of(&game).exists(), "{then}: no backups left");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A Move whose copy of the kept files fails takes back what it copied,
    /// and only that: a kept-files folder already at the new place keeps
    /// everything it had (it used to be deleted whole).
    #[test]
    fn a_failed_carry_leaves_a_kept_files_folder_that_was_there() {
        let base = std::env::temp_dir().join(format!("kryoto-carry-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (from, to) = (base.join("Game"), base.join("Moved"));
        let (old, new) = (backups_of(&from), backups_of(&to));
        std::fs::create_dir_all(old.join("ja.7z")).unwrap();
        std::fs::write(old.join("ja.7z").join("a.txt"), "ja").unwrap();
        std::fs::write(old.join("ja.7z").join("b.txt"), "ja").unwrap();
        // There already: another add-on's kept file, and a folder where b.txt
        // would go, so the rename and the copy both fail.
        std::fs::create_dir_all(new.join("fr.7z")).unwrap();
        std::fs::write(new.join("fr.7z").join("text.pak"), "fr").unwrap();
        std::fs::create_dir_all(new.join("ja.7z").join("b.txt").join("inside")).unwrap();
        let before = entries(&new).len();
        assert!(carry_backups(&from, &to).is_err());
        assert_eq!(std::fs::read_to_string(new.join("fr.7z").join("text.pak")).unwrap(), "fr");
        assert!(new.join("ja.7z").join("b.txt").join("inside").is_dir());
        assert!(!new.join("ja.7z").join("a.txt").exists(), "what the copy added is taken back");
        assert_eq!(entries(&new).len(), before);
        assert!(old.join("ja.7z").join("a.txt").is_file() && old.join("ja.7z").join("b.txt").is_file(), "the originals stay where they were");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn undo_after_a_move_or_rename_finds_the_originals() {
        let base = std::env::temp_dir().join("kryoto-addon-move-test");
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("Game’s Folder");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("text.pak"), "game").unwrap();
        let mut record = apply(&game, "Language: Japanese", "ja.7z", &[("text.pak", "ja")]);
        // Rename folder; a move to another library folder is the same, a level over.
        let renamed = base.join("Library 2").join("Games Folder");
        std::fs::create_dir_all(renamed.parent().unwrap()).unwrap();
        std::fs::rename(&game, &renamed).unwrap();
        carry_backups(&game, &renamed).unwrap();
        assert!(!backups_of(&game).exists() && backups_of(&renamed).is_dir());
        assert!(remove(&renamed, &mut record, &mut []).unwrap().missing.is_empty());
        assert_eq!(std::fs::read_to_string(renamed.join("text.pak")).unwrap(), "game");
        assert!(!backups_of(&renamed).exists());

        // Kept files that are gone are said, not skipped quietly.
        let mut record = apply(&renamed, "Language: Japanese", "ja.7z", &[("text.pak", "ja")]);
        std::fs::remove_dir_all(backups_of(&renamed)).unwrap();
        assert_eq!(remove(&renamed, &mut record, &mut []).unwrap().missing, ["text.pak"]);

        // Two on the file: the one under it lets go, the last one says so.
        std::fs::write(renamed.join("text.pak"), "game").unwrap();
        let mut list = vec![apply(&renamed, "Language: Japanese", "ja.7z", &[("text.pak", "ja")])];
        list.push(apply(&renamed, "Language: French", "fr.7z", &[("text.pak", "fr")]));
        std::fs::remove_file(backup_dir(&renamed, "ja.7z").join("text.pak")).unwrap();
        undo(&renamed, &mut list, "ja.7z");
        assert_eq!(std::fs::read_to_string(renamed.join("text.pak")).unwrap(), "fr");
        assert_eq!(try_undo(&renamed, &mut list, "fr.7z").unwrap().missing, ["text.pak"]);
        assert!(!renamed.join("text.pak").exists(), "not the Japanese pack's copy put back");
        let _ = std::fs::remove_dir_all(&base);
    }
}
