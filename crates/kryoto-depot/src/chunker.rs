//! Cutting a file into chunks.
//!
//! Cut points come from the content (FastCDC 2020, the same crate Kryoto
//! Permafrost uses), not from fixed offsets: bytes inserted early in a big
//! file move only the chunks around the insert, not every chunk after it, so
//! an update of a game's packed data files still shares most of its chunks
//! with the build before. The measurements that chose the sizes are in the
//! plan ("KDN format").

use crate::id::{ChunkId, Hasher};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::io::Read;

/// How files are cut. Recorded in every manifest, so a Preload or a verify
/// cuts files on the disk exactly as the release was cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Params {
    /// Content-defined (FastCDC 2020): chunks between `min` and `max`, `avg` on average.
    Cdc { min: u32, avg: u32, max: u32 },
    /// Fixed pieces (Steam's way). Kept for measuring against.
    Fixed { size: u32 },
}

/// KDN's chunking, chosen by measurement (plan, "KDN format").
pub const KDN: Params = Params::Cdc { min: 256 * 1024, avg: 1024 * 1024, max: 4 * 1024 * 1024 };

impl Params {
    /// The biggest chunk these settings make.
    pub fn max_len(&self) -> u32 {
        match *self {
            Params::Cdc { max, .. } => max,
            Params::Fixed { size } => size,
        }
    }

    pub fn valid(&self) -> bool {
        match *self {
            Params::Cdc { min, avg, max } => {
                (64..=1 << 20).contains(&min) && (256..=4 << 20).contains(&avg) && (1024..=16 << 20).contains(&max) && min <= avg && avg <= max
            }
            Params::Fixed { size } => (4096..=64 << 20).contains(&size),
        }
    }
}

/// One cut: where it is in the file, and its bytes.
pub struct Piece {
    pub offset: u64,
    pub id: ChunkId,
    pub data: Vec<u8>,
}

/// Reads `reader` to its end, handing each chunk to `each`, and returns the
/// SHA-256 of everything read. An empty file has no chunks.
pub fn chunk_stream<R: Read>(reader: R, params: Params, mut each: impl FnMut(Piece) -> Result<()>) -> Result<([u8; 32], u64)> {
    if !params.valid() {
        return Err(crate::Error::other(format!("chunking settings out of range: {params:?}")));
    }
    let mut hasher = Hasher::default();
    let mut total = 0u64;
    let reader = HashingReader { inner: reader, hasher: &mut hasher, total: &mut total };
    match params {
        Params::Cdc { min, avg, max } => {
            for chunk in fastcdc::v2020::StreamCDC::new(reader, min, avg, max) {
                let chunk = chunk.map_err(|e| match e {
                    fastcdc::v2020::Error::IoError(e) => crate::Error::Io(e),
                    other => crate::Error::other(format!("chunking: {other}")),
                })?;
                each(Piece { offset: chunk.offset, id: ChunkId::of(&chunk.data), data: chunk.data })?;
            }
        }
        Params::Fixed { size } => {
            let mut reader = reader;
            let mut offset = 0u64;
            loop {
                let mut data = vec![0u8; size as usize];
                let n = read_full(&mut reader, &mut data)?;
                if n == 0 {
                    break;
                }
                data.truncate(n);
                each(Piece { offset, id: ChunkId::of(&data), data })?;
                offset += n as u64;
                if n < size as usize {
                    break;
                }
            }
        }
    }
    Ok((hasher.finish(), total))
}

/// Fills `buf` unless the reader ends first; how much it got.
pub(crate) fn read_full<R: Read>(reader: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match reader.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(got)
}

struct HashingReader<'a, R> {
    inner: R,
    hasher: &'a mut Hasher,
    total: &'a mut u64,
}

impl<R: Read> Read for HashingReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.hasher.update(&buf[..n]);
        *self.total += n as u64;
        Ok(n)
    }
}

#[cfg(test)]
pub(crate) fn tests_noise(len: usize) -> Vec<u8> {
    tests::noise(len, 7)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic bytes that do not compress or repeat.
    pub(crate) fn noise(len: usize, seed: u64) -> Vec<u8> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    }

    fn cuts(data: &[u8], params: Params) -> Vec<(u64, usize, ChunkId)> {
        let mut out = Vec::new();
        chunk_stream(data, params, |p| {
            out.push((p.offset, p.data.len(), p.id));
            Ok(())
        })
        .unwrap();
        out
    }

    #[test]
    fn chunks_cover_the_file_in_order() {
        let data = noise(9 << 20, 1);
        let list = cuts(&data, KDN);
        let mut at = 0;
        for (offset, len, id) in &list {
            assert_eq!(*offset, at);
            assert_eq!(*id, ChunkId::of(&data[at as usize..at as usize + len]));
            at += *len as u64;
        }
        assert_eq!(at, data.len() as u64);
        assert!(list.len() > 3, "a 9 MiB file is cut in several pieces");
    }

    #[test]
    fn an_empty_file_has_no_chunks_and_a_tiny_one_has_one() {
        assert!(cuts(&[], KDN).is_empty());
        assert_eq!(cuts(b"hello", KDN).len(), 1);
    }

    #[test]
    fn an_insert_moves_only_nearby_chunks() {
        let data = noise(16 << 20, 2);
        let mut changed = data.clone();
        changed.splice(3 << 20..3 << 20, noise(1000, 3));
        let before: std::collections::HashSet<_> = cuts(&data, KDN).into_iter().map(|c| c.2).collect();
        let after = cuts(&changed, KDN);
        let new = after.iter().filter(|c| !before.contains(&c.2)).count();
        assert!(new <= 2, "{new} of {} chunks changed after a 1000-byte insert", after.len());
    }

    /// The format: these cut points must never move (see Cargo.toml on the pin).
    #[test]
    fn boundaries_never_move() {
        let data = noise(12 << 20, 42);
        let list: Vec<u64> = cuts(&data, KDN).iter().map(|c| c.0).collect();
        let first = cuts(&data, KDN)[0].2.hex();
        // Recorded with fastcdc 3.2.1 when the format was set.
        assert_eq!(list, GOLDEN_CUTS);
        assert_eq!(&first[..16], GOLDEN_FIRST);
    }

    const GOLDEN_CUTS: [u64; 14] = [0, 570828, 992655, 1400346, 3136419, 3900195, 6175430, 7295019, 8425269, 8854735, 9726602, 10327311, 11248341, 12442600];
    const GOLDEN_FIRST: &str = "a1bd71d814f44d6a";
}
