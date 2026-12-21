//! "Verify integrity of game files": an installed game checked against its
//! manifest, and the exact chunks to fetch again named, as Steam does.
//!
//! A file whose SHA-256 matches is fine (one read). Only a file that does not
//! is checked chunk by chunk, so a repair downloads the broken chunks and
//! nothing else. Files the player added are never looked at.

use crate::id::{ChunkId, Hasher};
use crate::local::join;
use crate::manifest::Manifest;
use crate::{Error, Result};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Damaged {
    pub file: u32,
    /// Positions in the file's chunk list that do not match.
    pub chunks: Vec<usize>,
    pub missing: bool,
}

#[derive(Debug, Default, Clone)]
pub struct Report {
    pub files: u64,
    pub bytes: u64,
    pub damaged: Vec<Damaged>,
}

impl Report {
    /// What `Install::repair` takes.
    pub fn to_repair(&self) -> Vec<(u32, Vec<usize>)> {
        self.damaged.iter().map(|d| (d.file, d.chunks.clone())).collect()
    }

    /// Plain bytes to put back.
    pub fn damaged_bytes(&self, manifest: &Manifest) -> u64 {
        self.damaged
            .iter()
            .map(|d| {
                let f = &manifest.files[d.file as usize];
                d.chunks.iter().map(|&n| u64::from(manifest.chunks[f.chunks[n] as usize].size)).sum::<u64>()
            })
            .sum()
    }
}

/// Check the files of `parts` in `dir`. `progress` gets the plain bytes read so far.
pub fn check(manifest: &Manifest, dir: &Path, parts: &[String], stop: Option<&AtomicBool>, progress: &dyn Fn(u64)) -> Result<Report> {
    let mut report = Report::default();
    let mut read = 0u64;
    for (i, f) in manifest.files.iter().enumerate() {
        if !Manifest::wanted(f, parts) {
            continue;
        }
        if stop.is_some_and(|s| s.load(Ordering::SeqCst)) {
            return Err(Error::Stopped);
        }
        report.files += 1;
        let path = join(dir, &f.path);
        let all = || (0..f.chunks.len()).collect::<Vec<_>>();
        let Ok(meta) = std::fs::metadata(&path) else {
            report.damaged.push(Damaged { file: i as u32, chunks: all(), missing: true });
            continue;
        };
        if meta.len() == f.size && whole_matches(&path, &f.sha256, &mut read, progress)? {
            report.bytes += f.size;
            continue;
        }
        // Chunk by chunk: what does not match is fetched again. A file of the
        // wrong length is cut or grown to the right one by the repair.
        let mut bad = Vec::new();
        let mut file = std::fs::File::open(&path)?;
        for (n, (c, offset)) in manifest.placements(f).enumerate() {
            let chunk = &manifest.chunks[c as usize];
            let mut buf = vec![0u8; chunk.size as usize];
            let fine = offset + u64::from(chunk.size) <= meta.len()
                && file.seek(SeekFrom::Start(offset)).is_ok()
                && file.read_exact(&mut buf).is_ok()
                && ChunkId::of(&buf) == chunk.id;
            if !fine {
                bad.push(n);
            }
        }
        // Right bytes, wrong length (extra bytes at the end): listed with no
        // chunks, and the repair trims it to its size.
        if bad.is_empty() && meta.len() == f.size {
            continue;
        }
        report.bytes += f.size;
        report.damaged.push(Damaged { file: i as u32, chunks: bad, missing: false });
    }
    Ok(report)
}

fn whole_matches(path: &Path, sha256: &str, read: &mut u64, progress: &dyn Fn(u64)) -> Result<bool> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Hasher::default();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        *read += n as u64;
        progress(*read);
    }
    Ok(hex::encode(hasher.finish()).eq_ignore_ascii_case(sha256))
}
