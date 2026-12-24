//! What an update has to do: two manifests compared, the way Steam compares
//! the installed build's manifest with the new one.

use crate::id::ChunkId;
use crate::local::join;
use crate::manifest::Manifest;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Diff {
    /// New-manifest files that are the same as before: left where they are.
    pub unchanged: Vec<u32>,
    /// New-manifest files whose bytes changed: written anew from chunks.
    pub changed: Vec<u32>,
    /// New-manifest files that were not there before.
    pub added: Vec<u32>,
    /// Paths the old build had and the new one does not: deleted.
    pub removed: Vec<String>,
    /// Sealed bytes to download: the chunks the changed and added files need
    /// that the old build does not have.
    pub download: u64,
    /// Plain bytes the changed and added files take from the old build.
    pub reused: u64,
    /// Plain bytes the changed and added files are, in all.
    pub written: u64,
}

impl Diff {
    /// The files to write, as `Install::begin` takes them.
    pub fn to_write(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self.changed.iter().chain(&self.added).copied().collect();
        v.sort_unstable();
        v
    }
}

/// Files of the build in `dir` that the new one has under a name that differs in
/// case alone (`Data/a.pak`, now `data/a.pak`), where the disk tells the two
/// apart, as Linux does: the new one goes in beside the old one, which stayed
/// for ever, and a game asking for the old name got the old file. Never where
/// both names are one file, as on Windows. Asked before the new files go in.
pub fn recased<'a>(dir: &Path, old: impl Iterator<Item = &'a str>, new: impl Iterator<Item = &'a str>) -> Vec<String> {
    let names: HashSet<&str> = new.collect();
    let keys: HashMap<String, &str> = names.iter().map(|n| (n.to_lowercase(), *n)).collect();
    let apart = |old: &str, new: &str| match (join(dir, old).canonicalize(), join(dir, new).canonicalize()) {
        (Ok(a), Ok(b)) => a != b,
        (Ok(_), Err(_)) => true,
        _ => false,
    };
    old.filter(|o| !names.contains(o) && keys.get(&o.to_lowercase()).is_some_and(|n| apart(o, n))).map(String::from).collect()
}

/// Compare the installed build (`old`, with the parts that were installed)
/// with `new` (and the parts wanted now). Paths compare without case, as
/// Windows does.
pub fn diff(old: &Manifest, old_parts: &[String], new: &Manifest, new_parts: &[String]) -> Diff {
    let installed: HashMap<String, &crate::manifest::File> =
        old.files.iter().filter(|f| Manifest::wanted(f, old_parts)).map(|f| (f.path.to_lowercase(), f)).collect();
    let have: HashSet<ChunkId> = installed.values().flat_map(|f| f.chunks.iter().map(|&c| old.chunks[c as usize].id)).collect();
    let mut out = Diff::default();
    let mut fetched: HashSet<u32> = HashSet::new();
    let mut kept: HashSet<String> = HashSet::new();
    for (i, f) in new.files.iter().enumerate() {
        if !Manifest::wanted(f, new_parts) {
            continue;
        }
        let key = f.path.to_lowercase();
        kept.insert(key.clone());
        match installed.get(&key) {
            Some(before) if before.size == f.size && before.sha256.eq_ignore_ascii_case(&f.sha256) && before.path == f.path => {
                out.unchanged.push(i as u32);
                continue;
            }
            Some(_) => out.changed.push(i as u32),
            None => out.added.push(i as u32),
        }
        for &c in &f.chunks {
            let chunk = &new.chunks[c as usize];
            out.written += u64::from(chunk.size);
            if have.contains(&chunk.id) {
                out.reused += u64::from(chunk.size);
            } else if fetched.insert(c) {
                out.download += u64::from(chunk.sealed);
            }
        }
    }
    let mut removed: Vec<String> = installed.iter().filter(|(k, _)| !kept.contains(*k)).map(|(_, f)| f.path.clone()).collect();
    removed.sort();
    out.removed = removed;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_only_changed_case_leaves_no_second_file_where_the_disk_tells_them_apart() {
        let dir = std::env::temp_dir().join(format!("kdn-case-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fresh = |name: &str| {
            let at = dir.join(name);
            std::fs::create_dir_all(&at).unwrap();
            at
        };
        let fill = |at: &Path| {
            std::fs::create_dir_all(at.join("Data")).unwrap();
            std::fs::write(at.join("Data/a.pak"), "old").unwrap();
            std::fs::write(at.join("same.txt"), "same").unwrap();
        };
        let (old, new) = (["Data/a.pak", "same.txt", "gone.txt"], ["data/a.pak", "same.txt", "new.txt"]);
        let ask = |at: &Path| recased(at, old.into_iter(), new.into_iter());
        let tells_apart = fresh("sensitive");
        #[cfg(windows)]
        let sensitive = std::process::Command::new("fsutil").args(["file", "setCaseSensitiveInfo"]).arg(&tells_apart).arg("enable").output().is_ok_and(|o| o.status.success());
        #[cfg(not(windows))]
        let sensitive = cfg!(target_os = "linux");
        if sensitive {
            fill(&tells_apart);
            assert_eq!(ask(&tells_apart), ["Data/a.pak"]);
            // Both are there already: left by an update before this was known.
            std::fs::create_dir_all(tells_apart.join("data")).unwrap();
            std::fs::write(tells_apart.join("data/a.pak"), "new").unwrap();
            assert_eq!(std::fs::read(tells_apart.join("Data/a.pak")).unwrap(), b"old");
            assert_eq!(ask(&tells_apart), ["Data/a.pak"]);
            // A build that has both keeps both.
            assert!(recased(&tells_apart, old.into_iter(), ["data/a.pak", "Data/a.pak"].into_iter()).is_empty());
        } else {
            eprintln!("no folder that tells names apart here: only half of this ran");
        }
        #[cfg(windows)]
        {
            let one = fresh("plain");
            fill(&one);
            assert!(ask(&one).is_empty(), "both names are the one file");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
