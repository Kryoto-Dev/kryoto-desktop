//! What an update has to do: two manifests compared, the way Steam compares
//! the installed build's manifest with the new one.

use crate::id::ChunkId;
use crate::manifest::Manifest;
use std::collections::{HashMap, HashSet};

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
