//! Copying a game to another drive so that nothing is lost however it stops
//! (storage.rs `move_game`; KB-0605: hundreds of gigabytes, and Kryoto closed
//! partway).
//!
//! The copy goes on from where it stopped. Every file is written as
//! `<name>.kryoto-part` and takes its own name only once it is whole and, for
//! anything big, on the disk; so a file under its own name with the original's
//! size and time is done and is not copied again. The original is untouched
//! until every file has been checked against it.
//!
//! [`PARTIAL`] in the copy's top folder says it is Kryoto's and unfinished: a
//! folder there without it is somebody else's and is never written into.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

/// In the top folder of a copy that is not finished: the folder it copies.
pub const PARTIAL: &str = ".kryoto-moving.json";
/// Beside it, a line for every file this copy wrote: what may go from it again.
const WROTE: &str = ".kryoto-moving.files";
const PART: &str = "kryoto-part";
/// Files from this size on are flushed to the disk before they count as copied.
const SYNC_FROM: u64 = 1024 * 1024;

#[derive(Deserialize, Serialize)]
struct Partial {
    from: PathBuf,
}

/// Mark `dest` as Kryoto's unfinished copy of `from`.
pub fn mark(from: &Path, dest: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    std::fs::write(dest.join(PARTIAL), serde_json::to_vec(&Partial { from: from.to_path_buf() })?)
}

/// Whether `dest` is Kryoto's own unfinished copy of `from`.
pub fn is_partial_of(from: &Path, dest: &Path) -> bool {
    let read = || serde_json::from_slice::<Partial>(&std::fs::read(dest.join(PARTIAL)).ok()?).ok();
    read().is_some_and(|p| p.from == from)
}

/// Bring `dest` up to `from`, going on from an earlier copy of it. `progress`
/// gets the bytes done as they are done, the ones already there too. Returns
/// whether anything had to be copied.
pub fn copy(from: &Path, dest: &Path, progress: &mut dyn FnMut(u64)) -> std::io::Result<bool> {
    // The game's own marker goes last: until then no scan of the library
    // folder can take the copy for an installed game.
    let mut last = Vec::new();
    std::fs::create_dir_all(dest)?;
    let mut list = std::fs::OpenOptions::new().create(true).append(true).open(dest.join(WROTE))?;
    let mut wrote = |to: &Path| {
        if let (Ok(rel), Some(stamp)) = (to.strip_prefix(dest), kryoto_repair::community::stamp(to)) {
            if let Ok(line) = serde_json::to_string(&(rel, stamp)) {
                let _ = writeln!(list, "{line}");
            }
        }
    };
    let mut copied = copy_level(from, dest, progress, &mut last, &mut wrote)?;
    for (a, b) in last {
        if copy_file(&a, &b, progress)? {
            wrote(&b);
            copied = true;
        }
    }
    drop_deleted(from, dest)?;
    Ok(copied)
}

/// The files this copy wrote, with how they were then: the last word on each.
fn wrote(dest: &Path) -> std::collections::BTreeMap<PathBuf, kryoto_repair::community::Stamp> {
    let text = std::fs::read_to_string(dest.join(WROTE)).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// A file deleted from the game since it was copied (a mod taken out while the
/// move was stopped, a save) would come back with the move: the copy of it goes.
/// Only one this copy wrote itself, and as it wrote it.
fn drop_deleted(from: &Path, dest: &Path) -> std::io::Result<()> {
    let gone = |path: &Path| matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    let deleted: Vec<PathBuf> = wrote(dest)
        .into_iter()
        .filter(|(rel, then)| gone(&from.join(rel)) && kryoto_repair::community::stamp(&dest.join(rel)).is_some_and(|now| now == *then))
        .map(|(rel, _)| rel)
        .collect();
    // A drive that went away has none of its files either.
    std::fs::read_dir(from)?;
    for rel in deleted {
        let path = dest.join(&rel);
        #[cfg(windows)]
        let _ = writable(&path);
        std::fs::remove_file(&path)?;
        for dir in rel.ancestors().skip(1).take_while(|d| !d.as_os_str().is_empty() && gone(&from.join(d))) {
            if std::fs::remove_dir(dest.join(dir)).is_err() {
                break;
            }
        }
    }
    Ok(())
}

/// The small files of the copy, which were not flushed one by one, on the disk
/// too: the original goes next.
pub fn settle(dest: &Path) -> std::io::Result<()> {
    let small = wrote(dest).into_iter().filter(|(_, s)| s.size < SYNC_FROM).map(|(rel, _)| dest.join(rel)).collect();
    crate::library::flush_all(small).map_err(std::io::Error::other)
}

/// The copy is whole: it is a game folder like any other from here on.
pub fn finish(dest: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_file(dest.join(WROTE));
    match std::fs::remove_file(dest.join(PARTIAL)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn copy_level(from: &Path, to: &Path, progress: &mut dyn FnMut(u64), last: &mut Vec<(PathBuf, PathBuf)>, wrote: &mut dyn FnMut(&Path)) -> std::io::Result<bool> {
    let mut copied = false;
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        #[cfg(unix)]
        if kind.is_symlink() {
            // Linux games ship links (libraries, launch scripts); keep them links.
            let link = std::fs::read_link(entry.path())?;
            if std::fs::read_link(&target).ok().as_ref() != Some(&link) {
                let _ = std::fs::remove_file(&target);
                std::os::unix::fs::symlink(link, &target)?;
                copied = true;
            }
            continue;
        }
        if kind.is_dir() {
            copied |= copy_level(&entry.path(), &target, progress, last, wrote)?;
        } else if kind.is_file() {
            if entry.file_name() == crate::library::MARKER {
                last.push((entry.path(), target));
            } else if copy_file(&entry.path(), &target, progress)? {
                wrote(&target);
                copied = true;
            }
        }
    }
    Ok(copied)
}

/// Drives keep times to different precisions (exFAT: two seconds).
fn same_time(a: SystemTime, b: SystemTime) -> bool {
    a.duration_since(b).unwrap_or_else(|e| e.duration()) <= Duration::from_secs(2)
}

fn copy_file(from: &Path, to: &Path, progress: &mut dyn FnMut(u64)) -> std::io::Result<bool> {
    let meta = std::fs::metadata(from)?;
    if let Ok(there) = std::fs::metadata(to) {
        if there.is_file() && there.len() == meta.len() && same_time(there.modified()?, meta.modified()?) {
            progress(meta.len());
            return Ok(false);
        }
        // Not what this copy wrote: one side changed since. The library plays
        // the original, so that one counts; a newer file here is kept beside it.
        if there.modified()? > meta.modified()? {
            std::fs::rename(to, beside(to, "before-move"))?;
        }
    }
    let part = beside(to, PART);
    let mut reader = std::fs::File::open(from)?;
    let mut writer = std::fs::File::create(&part)?;
    let mut buf = vec![0u8; 1024 * 1024];
    let mut size = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        size += n as u64;
        progress(n as u64);
    }
    // Some drives (a FAT stick on Linux) keep no such time: then the file is
    // only copied again if the move stops, never lost.
    let _ = writer.set_times(std::fs::FileTimes::new().set_modified(meta.modified()?));
    if size >= SYNC_FROM {
        writer.sync_all()?;
    }
    drop(writer);
    #[cfg(windows)]
    if std::fs::metadata(to).is_ok_and(|m| m.permissions().readonly()) {
        // Windows replaces no read-only file.
        std::fs::remove_file(to).or_else(|_| writable(to).and_then(|()| std::fs::remove_file(to)))?;
    }
    std::fs::rename(&part, to)?;
    std::fs::set_permissions(to, meta.permissions()).or_else(|e| if cfg!(windows) { Err(e) } else { Ok(()) })?;
    Ok(true)
}

#[cfg(windows)]
fn writable(path: &Path) -> std::io::Result<()> {
    let mut p = std::fs::metadata(path)?.permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    p.set_readonly(false);
    std::fs::set_permissions(path, p)
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{suffix}"));
    path.with_file_name(name)
}

/// Every file of `from` is in `to` with its size: the last look before the
/// original goes. Names the first that is not.
pub fn missing(from: &Path, to: &Path) -> std::io::Result<Option<PathBuf>> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if let Some(path) = missing(&entry.path(), &target)? {
                return Ok(Some(path));
            }
        } else if kind.is_file() {
            let size = entry.metadata()?.len();
            if !std::fs::metadata(&target).is_ok_and(|m| m.is_file() && m.len() == size) {
                return Ok(Some(entry.path()));
            }
        } else if std::fs::symlink_metadata(&target).is_err() {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kryoto-moving-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn game(root: &Path) -> (PathBuf, PathBuf) {
        let (from, dest) = (root.join("from"), root.join("dest"));
        std::fs::create_dir_all(from.join("data/deep")).unwrap();
        for i in 0..12u8 {
            std::fs::write(from.join(format!("data/pak{i:02}.bin")), vec![i; 3 * 1024 * 1024]).unwrap();
        }
        std::fs::write(from.join("data/deep/save.dat"), "saved").unwrap();
        std::fs::write(from.join(crate::library::MARKER), "{}").unwrap();
        (from, dest)
    }

    fn contents(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        walkdir(dir).into_iter().map(|p| (p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&p).unwrap())).collect()
    }

    fn walkdir(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir).unwrap().flat_map(|e| { let p = e.unwrap().path(); if p.is_dir() { walkdir(&p) } else { vec![p] } }).collect()
    }

    /// A move stopped partway, and files deleted from the game before it went on:
    /// they do not come back with it. What the copy did not write itself stays.
    #[test]
    fn a_file_deleted_while_a_move_was_stopped_does_not_come_back() {
        let root = root("deleted");
        let (from, dest) = game(&root);
        std::fs::create_dir_all(from.join("mods")).unwrap();
        std::fs::write(from.join("mods/loader.dll"), "mod").unwrap();
        mark(&from, &dest).unwrap();
        copy(&from, &dest, &mut |_| {}).unwrap();
        std::fs::remove_dir_all(from.join("mods")).unwrap();
        std::fs::remove_file(from.join("data/pak03.bin")).unwrap();
        std::fs::remove_file(from.join("data/pak04.bin")).unwrap();
        // Not as the copy wrote it, and not written by it at all.
        std::fs::write(dest.join("data/pak04.bin"), "somebody's").unwrap();
        std::fs::write(dest.join("mine.txt"), "mine").unwrap();
        copy(&from, &dest, &mut |_| {}).unwrap();
        assert!(!dest.join("mods").exists() && !dest.join("data/pak03.bin").exists());
        assert!(dest.join("data/pak04.bin").is_file() && dest.join("mine.txt").is_file());
        assert_eq!(missing(&from, &dest).unwrap(), None);
        settle(&dest).unwrap();
        finish(&dest).unwrap();
        for extra in ["data/pak04.bin", "mine.txt"] {
            std::fs::remove_file(dest.join(extra)).unwrap();
        }
        assert_eq!(contents(&dest), contents(&from));
        // The original out of reach is not a game with every file deleted.
        mark(&from, &dest).unwrap();
        std::fs::remove_file(dest.join("data/pak05.bin")).unwrap();
        copy(&from, &dest, &mut |_| {}).unwrap();
        std::fs::rename(&from, root.join("unplugged")).unwrap();
        assert!(drop_deleted(&from, &dest).is_err());
        assert!(dest.join("data/pak05.bin").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Not a test by itself: the copy the next test kills. Slow on purpose.
    #[test]
    fn slow_copy_for_the_kill_test() {
        let Some(root) = std::env::var_os("KRYOTO_TEST_KILL_COPY").map(PathBuf::from) else { return };
        let (from, dest) = (root.join("from"), root.join("dest"));
        mark(&from, &dest).unwrap();
        copy(&from, &dest, &mut |_| std::thread::sleep(Duration::from_millis(40))).unwrap();
        finish(&dest).unwrap();
    }

    /// KB-0605: Kryoto stops dead in the middle of a move. The original is
    /// whole, and moving again takes up the copy where it stopped.
    #[test]
    fn a_copy_killed_partway_loses_nothing_and_goes_on() {
        // It starts this test program, which the handoff tests would follow and stop.
        let _turn = crate::handoff::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let root = root("kill");
        let (from, dest) = game(&root);
        let before = contents(&from);
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "moving::tests::slow_copy_for_the_kill_test"])
            .env("KRYOTO_TEST_KILL_COPY", &root)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // In the middle of a file: some are done, one is a part.
        let done = |ext: &str| if dest.is_dir() { walkdir(&dest).iter().filter(|p| p.extension().is_some_and(|e| e == ext)).count() } else { 0 };
        for _ in 0..1000 {
            if done("bin") >= 3 && done(PART) == 1 {
                break;
            }
            assert!(child.try_wait().unwrap().is_none(), "the copy ended before it could be killed");
            std::thread::sleep(Duration::from_millis(10));
        }
        child.kill().unwrap();
        child.wait().unwrap();

        assert_eq!(contents(&from), before, "the original is untouched");
        assert!(is_partial_of(&from, &dest));
        assert!(!dest.join(crate::library::MARKER).exists(), "half a game must not read as an installed one");
        let already = done("bin");
        assert!((3..12).contains(&already), "{already}");
        assert!(missing(&from, &dest).unwrap().is_some());

        let kept: Vec<_> = walkdir(&dest).into_iter().filter(|p| p.extension().is_some_and(|e| e == "bin")).collect();
        let stamps: Vec<_> = kept.iter().map(|p| std::fs::metadata(p).unwrap().created().ok()).collect();
        let mut seen = 0;
        assert!(copy(&from, &dest, &mut |n| seen += n).unwrap());
        assert_eq!(seen, before.values().map(|b| b.len() as u64).sum::<u64>(), "progress counts what was already there");
        assert_eq!(kept.iter().map(|p| std::fs::metadata(p).unwrap().created().ok()).collect::<Vec<_>>(), stamps, "whole files are not copied again");
        assert!(!copy(&from, &dest, &mut |_| {}).unwrap(), "a second look finds nothing left to do");
        assert_eq!(missing(&from, &dest).unwrap(), None);
        finish(&dest).unwrap();
        assert_eq!(contents(&dest), before);
        let _ = std::fs::remove_dir_all(root);
    }

    /// The original changed after the copy stopped (it was played): the game
    /// as it is now is what moves, and a newer file in the copy is kept.
    #[test]
    fn what_changed_since_is_copied_again_and_a_newer_file_is_kept() {
        let root = root("changed");
        let (from, dest) = game(&root);
        copy(&from, &dest, &mut |_| {}).unwrap();
        std::fs::write(from.join("data/deep/save.dat"), "saved again").unwrap();
        let old = std::fs::File::options().write(true).open(from.join("data/pak00.bin")).unwrap();
        old.set_times(std::fs::FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(9000))).unwrap();
        drop(old);
        std::fs::write(dest.join("data/pak00.bin"), "edited in the copy").unwrap();
        assert!(copy(&from, &dest, &mut |_| {}).unwrap());
        assert_eq!(std::fs::read(dest.join("data/deep/save.dat")).unwrap(), b"saved again");
        assert_eq!(std::fs::read(dest.join("data/pak00.bin")).unwrap(), std::fs::read(from.join("data/pak00.bin")).unwrap());
        assert_eq!(std::fs::read(dest.join("data/pak00.bin.before-move")).unwrap(), b"edited in the copy");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn somebody_elses_folder_is_not_taken_for_a_copy() {
        let root = root("other");
        let (from, dest) = game(&root);
        std::fs::create_dir_all(&dest).unwrap();
        assert!(!is_partial_of(&from, &dest));
        mark(&root.join("another"), &dest).unwrap();
        assert!(!is_partial_of(&from, &dest));
        let _ = std::fs::remove_dir_all(root);
    }
}
