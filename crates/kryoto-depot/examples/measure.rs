//! Measures chunk size, compression and pack size on real game folders, read only.
//!
//! cargo run --release --features measure --example measure -- [--cap-gb N] <game dir>...
//!   [--update <old build dir> <new build dir>]
//!
//! Prints a Markdown table per game. A game bigger than --cap-gb is sampled:
//! whole files picked by a hash of their path until the cap is reached.

use kryoto_depot::chunker::{chunk_stream, Params};
use kryoto_depot::id::{sha256, ChunkId};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

const MIB: u64 = 1 << 20;

fn configs() -> Vec<(&'static str, Params)> {
    vec![
        ("fixed 1M (Steam)", Params::Fixed { size: 1 << 20 }),
        ("cdc 256K", Params::Cdc { min: 64 << 10, avg: 256 << 10, max: 1 << 20 }),
        ("cdc 512K", Params::Cdc { min: 128 << 10, avg: 512 << 10, max: 2 << 20 }),
        ("cdc 1M", Params::Cdc { min: 256 << 10, avg: 1 << 20, max: 4 << 20 }),
        ("cdc 2M", Params::Cdc { min: 512 << 10, avg: 2 << 20, max: 8 << 20 }),
        ("cdc 4M", Params::Cdc { min: 1 << 20, avg: 4 << 20, max: 16 << 20 }),
    ]
}

fn pick(files: Vec<(String, PathBuf, u64)>, cap: u64) -> (Vec<(String, PathBuf, u64)>, u64, u64, usize) {
    let total: u64 = files.iter().map(|f| f.2).sum();
    let count = files.len();
    if total <= cap {
        return (files, total, total, count);
    }
    // Deterministic sample: by hash of the path, until the cap.
    let mut keyed: Vec<_> = files.into_iter().map(|f| (sha256(f.0.as_bytes()), f)).collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Vec::new();
    let mut taken = 0;
    for (_, f) in keyed {
        if taken + f.2 > cap && taken > 0 {
            continue;
        }
        taken += f.2;
        out.push(f);
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    (out, taken, total, count)
}

struct ChunkStats {
    pieces: u64,
    unique: HashMap<ChunkId, u32>,
    /// Chunks in read order (first time seen), with their sizes, for the pack model.
    order: Vec<u32>,
    seconds: f64,
}

fn chunk_all(files: &[(String, PathBuf, u64)], params: Params, data: &HashMap<String, Vec<u8>>) -> ChunkStats {
    let mut s = ChunkStats { pieces: 0, unique: HashMap::new(), order: Vec::new(), seconds: 0.0 };
    let t = Instant::now();
    for (rel, _, _) in files {
        let bytes = &data[rel];
        chunk_stream(bytes.as_slice(), params, |p| {
            s.pieces += 1;
            if s.unique.insert(p.id, p.data.len() as u32).is_none() {
                s.order.push(p.data.len() as u32);
            }
            Ok(())
        })
        .unwrap();
    }
    s.seconds = t.elapsed().as_secs_f64();
    s
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut cap = 2560 * MIB;
    if let Some(i) = args.iter().position(|a| a == "--cap-gb") {
        cap = (args[i + 1].parse::<f64>().unwrap() * 1024.0) as u64 * MIB;
        args.drain(i..=i + 1);
    }
    let mut update = None;
    if let Some(i) = args.iter().position(|a| a == "--update") {
        update = Some((PathBuf::from(&args[i + 1]), PathBuf::from(&args[i + 2])));
        args.drain(i..=i + 2);
    }
    hash_speed();
    for dir in &args {
        measure_game(Path::new(dir), cap);
    }
    if let Some((old, new)) = update {
        measure_update(&old, &new, cap);
    }
}

fn load(files: &[(String, PathBuf, u64)]) -> (HashMap<String, Vec<u8>>, f64) {
    let t = Instant::now();
    let mut out = HashMap::new();
    for (rel, path, _) in files {
        let mut buf = Vec::new();
        std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut buf)).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        out.insert(rel.clone(), buf);
    }
    (out, t.elapsed().as_secs_f64())
}

fn hash_speed() {
    let data: Vec<u8> = (0..256 * MIB as usize).map(|i| (i * 31 % 251) as u8).collect();
    let t = Instant::now();
    for piece in data.chunks(1 << 20) {
        std::hint::black_box(sha256(piece));
    }
    let sha = 256.0 / t.elapsed().as_secs_f64();
    let t = Instant::now();
    for piece in data.chunks(1 << 20) {
        std::hint::black_box(blake3::hash(piece));
    }
    let b3 = 256.0 / t.elapsed().as_secs_f64();
    let t = Instant::now();
    let mut n = 0;
    kryoto_depot::chunker::chunk_stream(data.as_slice(), kryoto_depot::chunker::KDN, |_| {
        n += 1;
        Ok(())
    })
    .unwrap();
    let cdc = 256.0 / t.elapsed().as_secs_f64();
    println!("\n## Hashing on one core\n\nSHA-256 (ring): {sha:.0} MB/s; BLAKE3: {b3:.0} MB/s; FastCDC 1M + SHA-256 per chunk: {cdc:.0} MB/s\n");
}

fn measure_game(dir: &Path, cap: u64) {
    let (listed, _, _) = kryoto_depot::build::list(dir, &|_| false).unwrap();
    let (files, sampled, total, count) = pick(listed, cap);
    let name = dir.file_name().unwrap().to_string_lossy();
    println!("\n## {name}\n");
    println!(
        "{count} files, {:.2} GB; measured {} files, {:.2} GB{}",
        total as f64 / 1e9,
        files.len(),
        sampled as f64 / 1e9,
        if sampled < total { " (sampled)" } else { "" }
    );
    let small = files.iter().filter(|f| f.2 < 64 * 1024).count();
    println!("files under 64 KB: {small}; median file {} KB", {
        let mut s: Vec<u64> = files.iter().map(|f| f.2).collect();
        s.sort();
        s.get(s.len() / 2).copied().unwrap_or(0) / 1024
    });
    let (data, read_s) = load(&files);
    println!("read in {read_s:.1} s ({:.0} MB/s)\n", sampled as f64 / 1e6 / read_s.max(0.001));

    println!("| chunking | pieces | distinct | repeats saved | mean chunk | manifest rows | chunk MB/s |");
    println!("|---|---|---|---|---|---|---|");
    let mut kdn_chunks = None;
    for (label, params) in configs() {
        let s = chunk_all(&files, params, &data);
        let distinct_bytes: u64 = s.unique.values().map(|&v| u64::from(v)).sum();
        println!(
            "| {label} | {} | {} | {:.1}% | {} KB | {} | {:.0} |",
            s.pieces,
            s.unique.len(),
            100.0 * (1.0 - distinct_bytes as f64 / sampled.max(1) as f64),
            distinct_bytes / s.unique.len().max(1) as u64 / 1024,
            s.pieces + files.len() as u64,
            sampled as f64 / 1e6 / s.seconds.max(0.001)
        );
        if params == kryoto_depot::chunker::KDN {
            kdn_chunks = Some(s);
        }
    }

    // Compression, per chunk, on the KDN cut.
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut seen = HashSet::new();
    for (rel, _, _) in &files {
        chunk_stream(data[rel].as_slice(), kryoto_depot::chunker::KDN, |p| {
            if seen.insert(p.id) {
                chunks.push(p.data);
            }
            Ok(())
        })
        .unwrap();
    }
    drop(data);
    let plain: u64 = chunks.iter().map(|c| c.len() as u64).sum();
    println!("\nCompression per chunk (cdc 1M), {} distinct chunks, {:.2} GB; speeds per core:\n", chunks.len(), plain as f64 / 1e9);
    println!("| codec | stored | of plain | compress MB/s | decompress MB/s |");
    println!("|---|---|---|---|---|");
    let threads = 8;
    for level in [1, 3, 6, 9, 12, 19] {
        if level == 19 && plain > 2048 * MIB {
            continue;
        }
        let (stored, c_s, d_s) = zstd_pass(&chunks, level, threads);
        println!(
            "| zstd {level} | {:.2} GB | {:.1}% | {:.0} | {:.0} |",
            stored as f64 / 1e9,
            100.0 * stored as f64 / plain as f64,
            plain as f64 / 1e6 / c_s,
            plain as f64 / 1e6 / d_s
        );
    }
    // LZMA2 is slow: on a sample of at most 512 MB.
    let sample: Vec<&Vec<u8>> = {
        let mut taken = 0u64;
        let step = (plain / (512 * MIB)).max(1) as usize;
        chunks.iter().step_by(step).take_while(|c| {
            taken += c.len() as u64;
            taken <= 512 * MIB
        }).collect()
    };
    let sample_plain: u64 = sample.iter().map(|c| c.len() as u64).sum();
    let (z_stored, _, _) = zstd_pass(&sample.iter().map(|c| (*c).clone()).collect::<Vec<_>>(), kryoto_depot::seal::LEVEL, threads);
    let (l_stored, l_c, l_d) = lzma_pass(&sample, threads);
    println!(
        "| lzma2 preset 6 (sample {:.2} GB; zstd {} there: {:.1}%) | | {:.1}% | {:.0} | {:.0} |",
        sample_plain as f64 / 1e9,
        kryoto_depot::seal::LEVEL,
        100.0 * z_stored as f64 / sample_plain as f64,
        100.0 * l_stored as f64 / sample_plain as f64,
        sample_plain as f64 / 1e6 / l_c,
        sample_plain as f64 / 1e6 / l_d
    );

    // Packs: objects and full-install requests, chunks in read order, sealed
    // at the KDN level, requests joined up to 32 MiB.
    if let Some(s) = kdn_chunks {
        let ratio = {
            let (stored, _, _) = zstd_pass(&chunks.iter().step_by((chunks.len() / 200).max(1)).cloned().collect::<Vec<_>>(), kryoto_depot::seal::LEVEL, threads);
            let p: u64 = chunks.iter().step_by((chunks.len() / 200).max(1)).map(|c| c.len() as u64).sum();
            stored as f64 / p as f64
        };
        println!("\n| storage | objects | requests, full install | mean request |");
        println!("|---|---|---|---|");
        println!("| one object per chunk | {} | {} | {} KB |", s.order.len(), s.order.len(), (plain as f64 * ratio / s.order.len() as f64 / 1024.0) as u64);
        for pack in [16u64, 32, 64, 128, 256] {
            let target = pack * MIB;
            let (mut objects, mut requests, mut in_pack, mut in_req) = (0u64, 0u64, 0u64, 0u64);
            for &len in &s.order {
                let sealed = (len as f64 * ratio) as u64 + kryoto_depot::seal::OVERHEAD as u64;
                if in_req == 0 {
                    requests += 1;
                }
                in_pack += sealed;
                in_req += sealed;
                if in_req >= 32 * MIB {
                    in_req = 0;
                }
                if in_pack >= target {
                    objects += 1;
                    in_pack = 0;
                    in_req = 0;
                }
            }
            if in_pack > 0 {
                objects += 1;
            }
            println!("| packs of {pack} MiB | {objects} | {requests} | {} KB |", (plain as f64 * ratio / requests as f64 / 1024.0) as u64);
        }
    }
}

fn zstd_pass(chunks: &[Vec<u8>], level: i32, threads: usize) -> (u64, f64, f64) {
    let stored = Mutex::new(0u64);
    let c_ns = Mutex::new(0u128);
    let d_ns = Mutex::new(0u128);
    kryoto_depot::parallel(threads, chunks.len(), |i| {
        let t = Instant::now();
        let packed = kryoto_depot::seal::compress(&chunks[i], level)?;
        let c = t.elapsed().as_nanos();
        let keep = packed.len() < chunks[i].len() - chunks[i].len() / 50;
        let t = Instant::now();
        if keep {
            let back = zstd::bulk::decompress(&packed, chunks[i].len()).unwrap();
            std::hint::black_box(back);
        }
        let d = t.elapsed().as_nanos();
        *stored.lock().unwrap() += if keep { packed.len() as u64 } else { chunks[i].len() as u64 } + kryoto_depot::seal::OVERHEAD as u64;
        *c_ns.lock().unwrap() += c;
        *d_ns.lock().unwrap() += d;
        Ok(())
    })
    .unwrap();
    (stored.into_inner().unwrap(), c_ns.into_inner().unwrap() as f64 / 1e9, (d_ns.into_inner().unwrap() as f64 / 1e9).max(1e-6))
}

fn lzma_pass(chunks: &[&Vec<u8>], threads: usize) -> (u64, f64, f64) {
    use std::io::Write;
    let stored = Mutex::new(0u64);
    let c_ns = Mutex::new(0u128);
    let d_ns = Mutex::new(0u128);
    kryoto_depot::parallel(threads, chunks.len(), |i| {
        let t = Instant::now();
        let mut enc = liblzma::write::XzEncoder::new(Vec::new(), 6);
        enc.write_all(chunks[i]).unwrap();
        let packed = enc.finish().unwrap();
        let c = t.elapsed().as_nanos();
        let t = Instant::now();
        let mut back = Vec::new();
        liblzma::read::XzDecoder::new(packed.as_slice()).read_to_end(&mut back).unwrap();
        let d = t.elapsed().as_nanos();
        *stored.lock().unwrap() += packed.len().min(chunks[i].len()) as u64 + kryoto_depot::seal::OVERHEAD as u64;
        *c_ns.lock().unwrap() += c;
        *d_ns.lock().unwrap() += d;
        Ok(())
    })
    .unwrap();
    (stored.into_inner().unwrap(), c_ns.into_inner().unwrap() as f64 / 1e9, d_ns.into_inner().unwrap() as f64 / 1e9)
}

/// Two builds of one game: how much of the new one is new, per chunking.
fn measure_update(old: &Path, new: &Path, cap: u64) {
    println!("\n## Update: {} -> {}\n", old.display(), new.display());
    let (old_files, _, _) = kryoto_depot::build::list(old, &|_| false).unwrap();
    let (new_files, _, _) = kryoto_depot::build::list(new, &|_| false).unwrap();
    let (old_files, ..) = pick(old_files, cap);
    let (new_files, new_size, ..) = pick(new_files, cap);
    let (old_data, _) = load(&old_files);
    let (new_data, _) = load(&new_files);
    let unchanged: u64 = new_files
        .iter()
        .filter(|(rel, _, _)| old_data.get(rel).is_some_and(|o| o == &new_data[rel]))
        .map(|f| f.2)
        .sum();
    println!("new build {:.2} GB; whole files unchanged: {:.2} GB\n", new_size as f64 / 1e9, unchanged as f64 / 1e9);
    println!("| chunking | new bytes to download (plain) | of changed files |");
    println!("|---|---|---|");
    for (label, params) in configs() {
        let mut have = HashSet::new();
        for (rel, _, _) in &old_files {
            chunk_stream(old_data[rel].as_slice(), params, |p| {
                have.insert(p.id);
                Ok(())
            })
            .unwrap();
        }
        let mut new_bytes = 0u64;
        let mut counted = HashSet::new();
        for (rel, _, _) in &new_files {
            chunk_stream(new_data[rel].as_slice(), params, |p| {
                if !have.contains(&p.id) && counted.insert(p.id) {
                    new_bytes += p.data.len() as u64;
                }
                Ok(())
            })
            .unwrap();
        }
        let changed = (new_size - unchanged).max(1);
        println!("| {label} | {:.1} MB | {:.1}% |", new_bytes as f64 / 1e6, 100.0 * new_bytes as f64 / changed as f64);
    }
}
