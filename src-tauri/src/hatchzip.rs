//! HatchZip (hatchzip.dev, MIT/Apache-2.0): unpacking an archive in place.
//!
//! 7-Zip writes the game next to its archive, so a 180 GB game needs 360 GB
//! free for a moment. HatchZip reads the archive from its end and cuts it
//! short as each file lands, so the drive only ever has to hold the game and
//! a little extra. Its `check` says beforehand whether that will fit and how
//! much it saves; a 7z packed as one solid block saves nothing (the block
//! can only go once all of it is out), and 7-Zip stays the unpacker then.
//!
//! The pinned release is fetched once into `<app_data>/tools/`, like `7zr.exe`
//! (downloads.rs `ensure_7zr`), and its SHA-256 is checked against the hash
//! recorded here before it is ever run. Exit codes, from its README: 0 done,
//! 1 failed (progress kept), 2 bad arguments, 3 not enough space (nothing
//! changed), 4 damaged archive (nothing deleted), 5 password, 130 paused.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Runtime};

/// The release this build fetches. Bump the three together.
const VERSION: &str = "v0.1.14";

struct Pinned {
    /// The asset's name under the release.
    asset: &'static str,
    /// SHA-256 of that asset, from its `.sha256` companion on the release.
    sha256: &'static str,
    /// The CLI's path inside the asset.
    inner: &'static str,
}

#[cfg(all(windows, target_arch = "x86_64"))]
const PINNED: Option<Pinned> = Some(Pinned {
    asset: "hatchzip-x86_64-windows.zip",
    sha256: "8a0f58a9bd02595a3f9b0d89ffbf4824ccd62d6759e19cd78b140326a9dc5b2d",
    inner: "hatchzip.exe",
});
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PINNED: Option<Pinned> = Some(Pinned {
    asset: "hatchzip-x86_64-linux.tar.gz",
    sha256: "20475dc318a501c9e0d7f93a182fd9c4197ab869033382458cb41e105c0713a6",
    inner: "hatchzip-x86_64-linux/hatchzip",
});
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const PINNED: Option<Pinned> = Some(Pinned {
    asset: "hatchzip-aarch64-linux.tar.gz",
    sha256: "b79b9bcc96669cbfa0e36c625549e391141e90da6770bd907ec6fc099ecbf7a6",
    inner: "hatchzip-aarch64-linux/hatchzip",
});
#[cfg(not(any(all(windows, target_arch = "x86_64"), all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))))]
const PINNED: Option<Pinned> = None;

/// Free space HatchZip leaves untouched on the drive while it works.
pub const KEEP_FREE: &str = "500MB";

/// What `hatchzip check` said about an archive, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// What 7-Zip would need next to the archive: the unpacked size.
    pub standard: u64,
    /// What HatchZip needs on top of what is there now (reserve not counted).
    pub required: u64,
    pub available: u64,
}

impl Plan {
    /// Whether unpacking in place is worth anything: a solid single-block 7z
    /// needs the whole block out before a byte of the archive can go.
    pub fn gains(&self) -> bool {
        self.standard > 0 && self.required < self.standard.saturating_mul(9) / 10
    }
}

/// Why an unpack did not finish, by HatchZip's exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Exit 3: not enough room even in place. Nothing was changed.
    NoSpace,
    /// Exit 4: the archive is damaged. Nothing was deleted.
    Damaged(String),
    /// Exit 5: a password is wanted.
    Password,
    /// Stopped by Pause or Cancel.
    Stopped,
    /// Anything else, with what it printed. Progress is kept on disk and the
    /// same command carries on from there.
    Other(String),
}

static TOOL: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
static FETCH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Whether this platform has a HatchZip build to unpack in place with.
pub fn supported() -> bool {
    PINNED.is_some()
}

#[cfg(unix)]
fn ensure_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) if meta.permissions().mode() & 0o111 != 0 => true,
        Ok(_) => std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).is_ok(),
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn ensure_executable(path: &Path) -> bool {
    path.is_file()
}

/// Where the CLI lives once fetched, or `None` on a platform with no pinned
/// build, or while it cannot be fetched (the unpack then goes to 7-Zip).
pub async fn ensure<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    if let Some(p) = TOOL.lock().ok().and_then(|g| g.clone()) {
        if p.is_file() && ensure_executable(&p) {
            return Some(p);
        }
        if let Ok(mut g) = TOOL.lock() {
            *g = None;
        }
    }
    let pinned = PINNED?;
    let _guard = FETCH_LOCK.lock().await;
    if let Some(p) = TOOL.lock().ok().and_then(|g| g.clone()) {
        if p.is_file() && ensure_executable(&p) {
            return Some(p);
        }
    }
    let dir = app.path().app_data_dir().ok()?.join("tools");
    let file = dir.join(if cfg!(windows) { "hatchzip.exe" } else { "hatchzip" });
    let stamp = dir.join("hatchzip.version");
    if file.is_file() && std::fs::read_to_string(&stamp).ok().as_deref() == Some(VERSION) && ensure_executable(&file) {
        if let Ok(mut g) = TOOL.lock() {
            *g = Some(file.clone());
        }
        return Some(file);
    }
    let _ = std::fs::create_dir_all(&dir);
    match fetch(&pinned, &dir, &file).await {
        Ok(()) => {
            let _ = std::fs::write(&stamp, VERSION);
            if let Ok(mut g) = TOOL.lock() {
                *g = Some(file.clone());
            }
            crate::logging::info("hatchzip", &format!("{VERSION} ready at {}", file.display()));
            Some(file)
        }
        Err(e) => {
            crate::logging::warn("hatchzip", &format!("could not fetch {VERSION}: {e}; unpacking with 7-Zip"));
            None
        }
    }
}

async fn fetch(pinned: &Pinned, dir: &Path, file: &Path) -> Result<(), String> {
    let url = format!("https://github.com/xevrion/hatchzip/releases/download/{VERSION}/{}", pinned.asset);
    let res = crate::net::builder()
        .user_agent(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("GitHub answered {}", res.status().as_u16()));
    }
    let bytes = res.bytes().await.map_err(|e| e.to_string())?;
    let actual = sha256_hex(&bytes);
    if actual != pinned.sha256 {
        return Err(format!("{} is not the pinned build (sha256 {actual})", pinned.asset));
    }
    // Extract into a private temporary directory so upgrading on Windows never
    // overwrites a live `hatchzip.exe` in place before atomic rename.
    let unpack_dir = dir.join(format!(".hatchzip-unpack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&unpack_dir);
    std::fs::create_dir_all(&unpack_dir).map_err(|e| e.to_string())?;
    let archive = unpack_dir.join(pinned.asset);
    let result = (|| -> Result<(), String> {
        std::fs::write(&archive, &bytes).map_err(|e| e.to_string())?;
        let out = unpack_tool(&archive, &unpack_dir, pinned.inner)?;
        let tmp = file.with_extension("part");
        let _ = std::fs::remove_file(&tmp);
        std::fs::rename(&out, &tmp).or_else(|_| std::fs::copy(&out, &tmp).map(|_| ())).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, file).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&unpack_dir);
    result
}

/// The one file wanted out of the release asset, with the system's tar
/// (Windows' tar.exe reads zip; GNU and bsd tar read .tar.gz).
fn unpack_tool(archive: &Path, dir: &Path, inner: &str) -> Result<PathBuf, String> {
    #[cfg(windows)]
    let tar = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"System32\tar.exe");
    #[cfg(not(windows))]
    let tar = PathBuf::from("tar");
    let mut cmd = std::process::Command::new(tar);
    cmd.arg("-xf").arg(archive).arg("-C").arg(dir).arg(inner);
    crate::launch::clean_appimage_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("tar: {}", crate::logging::why(&e)))?;
    if !out.status.success() {
        return Err(format!("tar: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let path = dir.join(inner);
    path.is_file().then_some(path).ok_or_else(|| format!("{inner} was not in the asset"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}

fn command(tool: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(tool);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    // Never the AppImage's own library paths for HatchZip (KB-0311).
    crate::launch::clean_appimage_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// `hatchzip check --json -o <dest>`: whether unpacking in place fits on
/// `dest`'s volume, and what it saves. Falls back to parsing text output if
/// `--json` is unavailable.
pub fn check(tool: &Path, archive: &Path, dest: &Path, keep_free: &str) -> Result<Plan, Failure> {
    let out = command(tool)
        .arg("check")
        .arg("--json")
        .arg("--keep-free")
        .arg(keep_free)
        .arg("-o")
        .arg(dest)
        .arg(archive)
        .output()
        .map_err(|e| Failure::Other(e.to_string()))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let text = format!("{stdout}\n{stderr}");
    match out.status.code() {
        Some(0) => parse_plan_json(&stdout)
            .or_else(|| parse_plan(&text))
            .ok_or_else(|| Failure::Other(format!("check said: {}", text.trim()))),
        Some(3) => Err(Failure::NoSpace),
        Some(4) => Err(Failure::Damaged(json_error_in(&stdout).unwrap_or_else(|| text.trim().to_string()))),
        Some(5) => Err(Failure::Password),
        _ => Err(Failure::Other(json_error_in(&stdout).unwrap_or_else(|| text.trim().to_string()))),
    }
}

/// Extract exact byte counts from `hatchzip check --json` (v0.1.11+).
/// When HatchZip refuses in-place extraction (e.g. hard-linked or single solid
/// block with an `in_place_refusal_reason`), sets `required = standard` so
/// `Plan::gains()` returns false and 7-Zip takes over cleanly.
pub fn parse_plan_json(stdout: &str) -> Option<Plan> {
    let doc: serde_json::Value = serde_json::from_str(stdout.trim()).ok()?;
    let entry = doc.get("archives")?.as_array()?.first()?;
    if entry.get("error").and_then(|e| e.as_str()).is_some_and(|e| !e.is_empty()) {
        return None;
    }
    let sp = entry.get("space_plan")?;
    let standard = entry.get("remaining_uncompressed_size_bytes")?.as_u64()?;
    let available = sp.get("available_bytes")?.as_u64()?;
    let refused = sp.get("in_place_refusal_reason").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty());
    let required = if refused { standard } else { sp.get("needed_bytes")?.as_u64()? };
    Some(Plan { standard, required, available })
}

fn json_error_in(stdout: &str) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(stdout.trim()).ok()?;
    let entry = doc.get("archives")?.as_array()?.first()?;
    entry.get("error")?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// The three numbers out of `check`'s report:
///
/// ```text
///   available                    30.6 GB
///   standard extraction needs    10.3 MB
///   required                     6.3 MB (+500.0 MB reserved)
/// ```
pub fn parse_plan(text: &str) -> Option<Plan> {
    let mut standard = None;
    let mut required = None;
    let mut available = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("standard extraction needs") {
            standard = parse_size(rest);
        } else if let Some(rest) = line.strip_prefix("required") {
            required = parse_size(rest);
        } else if let Some(rest) = line.strip_prefix("available after") {
            let _ = rest;
        } else if let Some(rest) = line.strip_prefix("available") {
            available = parse_size(rest);
        }
    }
    Some(Plan { standard: standard?, required: required?, available: available? })
}

/// `"6.3 MB (+500.0 MB reserved)"` → bytes of the first number. Decimal
/// units, as HatchZip prints them (10,292,302 bytes is "10.3 MB").
fn parse_size(text: &str) -> Option<u64> {
    let mut words = text.split_whitespace();
    let number: f64 = words.next()?.replace(',', "").parse().ok()?;
    let unit = words.next().unwrap_or("B").trim_end_matches(|c: char| !c.is_ascii_alphabetic()).to_ascii_uppercase();
    let scale: f64 = match unit.as_str() {
        "B" | "BYTES" => 1.0,
        "KB" => 1e3,
        "KIB" => 1024.0,
        "MB" => 1e6,
        "MIB" => 1024.0 * 1024.0,
        "GB" => 1e9,
        "GIB" => 1024.0 * 1024.0 * 1024.0,
        "TB" => 1e12,
        "TIB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((number * scale).round() as u64)
}

/// HatchZip could not allocate what the archive needs: a block's LZMA
/// dictionary ("dictionary allocation too large", KB-0264), a memory limit,
/// or a Linux kernel OOM kill (`SIGKILL`). 7-Zip, one block at a time, takes
/// over then.
pub fn out_of_memory(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    ["dictionary allocation too large", "needed memory too big", "not enough memory", "memory allocation", "maxmemlimited", "out of memory", "sigkill"]
        .iter()
        .any(|m| text.contains(m))
}

/* ── Memory ──────────────────────────────────────────────────────────────
 *
 * HatchZip decodes many solid blocks at once, one per core (its engine.rs
 * hands the blocks to rayon; v0.1.8 to v0.1.10 have no switch for it), and
 * every block being decoded holds its own LZMA dictionary. An archive packed
 * with a big dictionary on a PC with many cores and little free RAM then asks
 * for cores x dictionary at once, and the allocation fails part way through:
 * "dictionary allocation too large" (KB-0264 Baldur's Gate 3, KB-0295
 * Pragmata on Linux, Red Dead Redemption 2 twice on one PC on 2026-11-20,
 * KB-0329). 7-Zip decodes one block at a time, so it went on, but by then the
 * archive was partly eaten and the whole game had to be downloaded again.
 *
 * So the number of blocks decoded at once is set from the archive's biggest
 * dictionary and the memory free now (`RAYON_NUM_THREADS`, which rayon's
 * shared pool reads), and an archive whose one block will not fit is left to
 * 7-Zip before anything is eaten.
 */

/// The dictionary an LZMA or LZMA2 coder of a 7z needs, from its properties.
pub fn dictionary_of(method: &[u8], props: &[u8]) -> Option<u64> {
    match method {
        // LZMA2: one byte, 40 meaning 4 GiB - 1.
        [0x21] => match *props.first()? {
            b @ 0..=39 => Some(u64::from(2 | (b & 1)) << (b / 2 + 11)),
            40 => Some(0xFFFF_FFFF),
            _ => None,
        },
        // LZMA: lc/lp/pb, then the dictionary as four little-endian bytes.
        [3, 1, 1] => Some(u64::from(u32::from_le_bytes(props.get(1..5)?.try_into().ok()?))),
        _ => None,
    }
}

/// Facts read in a single pass over a `.7z`'s header: unpacked total size,
/// biggest LZMA/LZMA2 dictionary across all blocks, and every non-directory
/// entry `(path, size)` for antivirus loss detection after HatchZip eats the
/// archive.
#[derive(Debug, Clone)]
pub struct SevenZInfo {
    pub unpacked: u64,
    pub largest_dictionary: Option<u64>,
    pub entries: Vec<(String, u64)>,
}

/// Read a `.7z` header once for size, dictionary memory cap, and file list.
pub fn inspect_7z(archive: &Path) -> Option<SevenZInfo> {
    let is_7z = archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("7z"));
    if !is_7z {
        return None;
    }
    let a = sevenz_rust::Archive::open(archive).ok()?;
    let unpacked = a.files.iter().map(|f| f.size()).sum();
    let largest_dictionary = a
        .folders
        .iter()
        .flat_map(|f| f.coders.iter())
        .filter_map(|c| dictionary_of(c.decompression_method_id(), &c.properties))
        .max();
    let entries = a.files.iter().filter(|f| !f.is_directory()).map(|f| (f.name().replace('\\', "/"), f.size())).collect();
    Some(SevenZInfo { unpacked, largest_dictionary, entries })
}

/// The biggest dictionary any block of `archive` (a .7z) needs.
pub fn largest_dictionary(archive: &Path) -> Option<u64> {
    inspect_7z(archive)?.largest_dictionary
}

/// What one block being decoded costs beyond its dictionary: the decoder's
/// own tables and buffers, and the file being written.
const PER_BLOCK: u64 = 64 << 20;

/// How many blocks may be decoded at once with `available` bytes of memory
/// free: what fits in 60% of it, at most `cores`. `None` when not even one
/// fits, and the unpack should be 7-Zip's from the start.
pub fn blocks_at_once(dictionary: u64, available: u64, cores: usize) -> Option<usize> {
    let fit = (available / 10 * 6) / (dictionary + PER_BLOCK);
    (fit >= 1).then(|| (fit as usize).min(cores.max(1)))
}

/// Memory free now, in bytes, honoring Linux cgroup limits (Flatpak, Docker,
/// systemd `MemoryMax`) and Windows commit-charge headroom when commit has
/// spilled past physical RAM.
fn available_memory() -> u64 {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let mut avail = sys.available_memory();
    #[cfg(target_os = "linux")]
    if let Some(cg) = sys.cgroup_limits() {
        if cg.total_memory > 0 {
            avail = avail.min(cg.free_memory);
        }
    }
    #[cfg(windows)]
    if sys.used_swap() > 0 {
        avail = avail.min(sys.free_swap());
    }
    avail
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Whether unpacking an archive with `dictionary` fits this PC's free memory.
pub fn fits_in_memory_dict(dictionary: Option<u64>) -> bool {
    match dictionary {
        Some(dict) => {
            let available = available_memory();
            let fits = blocks_at_once(dict, available, cores()).is_some();
            if !fits {
                crate::logging::info(
                    "hatchzip",
                    &format!("a block needs a {} dictionary and {} of memory is free; 7-Zip instead", crate::storage::human_size(dict), crate::storage::human_size(available)),
                );
            }
            fits
        }
        None => true,
    }
}

/// `RAYON_NUM_THREADS` for an unpack needing `dictionary`, when fewer blocks
/// than cores fit in memory at once.
fn threads_for_dict(dictionary: Option<u64>) -> Option<usize> {
    let dict = dictionary?;
    let cores = cores();
    let n = blocks_at_once(dict, available_memory(), cores).unwrap_or(1);
    (n < cores).then_some(n)
}

/// The two files HatchZip keeps beside an archive while an unpack is
/// unfinished (`game.7z.hatchzip`, `game.7z.hatchzip-tail`): the same
/// command carries on from them, so a stopped unpack is never started over.
pub fn resumes(archive: &Path) -> bool {
    let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    archive.with_file_name(format!("{name}.hatchzip")).is_file()
}

/// Forget an unpack: its two files go. Left behind, the next download of the
/// same name read as one to carry on, and HatchZip then answers "done" with
/// nothing unpacked.
pub fn forget(archive: &Path) {
    let name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for side in ["hatchzip", "hatchzip-tail"] {
        let _ = std::fs::remove_file(archive.with_file_name(format!("{name}.{side}")));
    }
}

/// `hatchzip extract -y -q -o <dest>`: the archive is gone when this returns
/// Ok. The tool prints no progress in quiet mode, so it is read from disk:
/// every half second the archive's size (one `metadata` call; in place it is
/// cut short as it goes, so what is gone is done; a stored zip only shrinks
/// at the very end), and the size of `dest`, which walks every file written
/// so far and is what keeps the bar moving. The walk is throttled by how long
/// the last one took: a big game on a hard disk takes seconds to walk, and
/// walked twice a second it fought the unpack for the disk. Pause or Cancel
/// kills the tool; its own files keep where it got to.
///
/// A run that stops for space with part of the archive eaten is carried on at
/// once, as often as each run gets further (`stopped_for_space`).
///
/// `one_at_a_time` decodes one block at a time, as 7-Zip does: for a run
/// carrying on after one that ran out of memory. Otherwise as many blocks at
/// once as fit in the memory free (`threads_for`).
#[allow(clippy::too_many_arguments)]
pub fn extract(
    tool: &Path,
    archive: &Path,
    dest: &Path,
    keep_free: &str,
    total: Option<u64>,
    dictionary: Option<u64>,
    orig_archive_size: Option<u64>,
    progress: &dyn Fn(u64, Option<u64>),
    stop: &AtomicU8,
    one_at_a_time: bool,
) -> Result<(), Failure> {
    let threads = if one_at_a_time { Some(1) } else { threads_for_dict(dictionary.or_else(|| largest_dictionary(archive))) };
    if let Some(n) = threads {
        crate::logging::info("hatchzip", &format!("decoding {n} block(s) at a time to stay within this PC's free memory"));
    }
    let size = || std::fs::metadata(archive).map(|m| m.len()).unwrap_or(0);
    // Original archive size before any in-place truncation, so resumed runs
    // scale progress honestly across Pause/Resume and retries.
    let whole = orig_archive_size.unwrap_or_else(size).max(size());
    // Seed the monotonic high-water mark from what is already on disk when resuming.
    let initial = if resumes(archive) { dir_size_until(dest, stop) } else { 0 };
    let high = std::cell::Cell::new(initial);
    if initial > 0 {
        progress(total.map_or(initial, |t| initial.min(t)), total);
    }
    let forward = |done: u64, total: Option<u64>| {
        if done >= high.get() {
            high.set(done);
            progress(done, total);
        }
    };
    let mut runs = 1u32;
    let mut busy = 0u32;
    loop {
        let before = size();
        match extract_once(tool, archive, dest, keep_free, total, whole, &forward, stop, threads) {
            Err(Failure::Other(text)) if stopped_for_space(&text) && resumes(archive) && size() < before => {
                crate::logging::info("hatchzip", &format!("run {runs} stopped for space with {} of the archive freed; carrying on ({})", crate::storage::human_size(before - size()), first_line(&text)));
                runs += 1;
            }
            // Held open by something else for a moment: an antivirus reading
            // the archive that has just landed, or Windows' search indexer.
            // Each ended the unpack with "Press Retry", which was all it took
            // (KB-0338); now it waits and tries again by itself, for a minute.
            Err(Failure::Other(text)) if held_open(&text) && busy < 12 => {
                busy += 1;
                if busy == 1 {
                    crate::logging::info("hatchzip", &format!("the archive is held open by another program; trying again for a minute ({})", first_line(&text)));
                }
                for _ in 0..50 {
                    if stop.load(Ordering::SeqCst) != crate::downloads::RUN {
                        return Err(Failure::Stopped);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            done => return done,
        }
    }
}

/// The archive is open in another program, or another HatchZip.
pub fn held_open(text: &str) -> bool {
    text.to_ascii_lowercase().contains("is in use by another program")
}

/// HatchZip will not unpack this archive at all, and said so before changing
/// anything: an entry whose name it refuses on this system (such as an NTFS
/// stream `forzahorizon6.exe:4` in Forza Horizon 6, KB-0338), a case-folding
/// collision on a case-insensitive filesystem, a hard-linked archive, or a 7z
/// compression method it cannot decode. 7-Zip takes over.
pub fn refused(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    [
        "would be written outside the destination folder",
        "extraction refused",
        "refused before anything changes",
        "cannot be created at this location",
        "the archive was not modified",
        "appears more than once in the archive",
        "hard link",
        "unsupported compression",
        "unsupported method",
        "cannot decode",
    ]
    .iter()
    .any(|m| t.contains(m))
}

/// HatchZip refused to resume from an existing progress file (e.g. an unpack
/// paused under an older HatchZip release before v0.1.11's local-record check,
/// or under another user profile).
pub fn stale_resume(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ["cannot be resumed", "newer progress file format", "not created by this", "untrusted progress", "another user profile", "progress file"]
        .iter()
        .any(|m| t.contains(m))
}

/// The archive cannot be read as it is: damaged on the way, or cut short by an
/// unpack in place whose progress files are gone. HatchZip says it plainly;
/// only a fresh copy helps, and "Press Retry to carry on" sent players round
/// the same failure (KB-0338).
pub fn unreadable(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    t.contains("not a readable") || t.contains("checksumverificationfailed") || t.contains("next header offset out of range") || t.contains("corrupted input data")
}

/// HatchZip stopped mid-unpack saying the drive is full, with its progress
/// saved. Through 0.1.10 that is usually not true on Windows: NTFS keeps the
/// part of the archive it cut off allocated until HatchZip's handle on it
/// closes, so its own look at the free space between batches misses what it
/// just freed, and it stops on a drive with room (xevrion/hatchzip#79; fixed
/// there after 0.1.10, in no release yet). The same command then carries on,
/// which is all Retry did: ten PCs in Desktop 0.3.10's first day stopped this
/// way, some three times in one game (KB-0329). A run that freed nothing is a
/// drive that really is full, and is not tried again.
pub fn stopped_for_space(text: &str) -> bool {
    text.to_ascii_lowercase().contains("not enough disk space to continue")
}

fn first_line(text: &str) -> String {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no details").chars().take(300).collect()
}

/// Maximum bytes kept from each of HatchZip's stdout and stderr pipes.
const PIPE_CAP: usize = 64 * 1024;

/// Drain a child pipe to EOF, keeping at most `cap` bytes so a chatty child
/// can neither block on a full OS pipe buffer nor grow memory without bound.
fn drain_bounded<R: std::io::Read>(mut pipe: R, cap: usize) -> String {
    let mut kept = Vec::new();
    let mut buf = [0u8; 8192];
    while let Ok(n) = pipe.read(&mut buf) {
        if n == 0 {
            break;
        }
        if kept.len() < cap {
            let take = (cap - kept.len()).min(n);
            kept.extend_from_slice(&buf[..take]);
        }
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// Measuring a folder being written into, at a pace that leaves the drive to
/// the writer: each walk waits ten times as long as the last one took, from
/// half a second up. At most twenty seconds: on a big game on a slow drive the
/// first walk can take a minute, and ten of those with a count that did not
/// move read as a hang (KB-0616). Later walks find the folder in the cache.
#[derive(Default)]
pub struct Pace(Option<(Instant, Duration)>);

impl Pace {
    fn wait(took: Duration) -> Duration {
        (took * 10).clamp(Duration::from_millis(500), Duration::from_secs(20))
    }

    /// The folder's size, when it is time for another walk.
    pub fn measure(&mut self, dest: &Path, stop: &AtomicU8) -> Option<u64> {
        if self.0.is_some_and(|(at, took)| at.elapsed() < Self::wait(took)) {
            return None;
        }
        let started = Instant::now();
        let size = dir_size_until(dest, stop);
        self.0 = Some((Instant::now(), started.elapsed()));
        (stop.load(Ordering::SeqCst) == crate::downloads::RUN).then_some(size)
    }
}

/// Walk `dest` for its total bytes, stopping early if Pause or Cancel arrives
/// (checked every 256 entries so a 100k-file HDD game never freezes Pause/Cancel).
fn dir_size_until(path: &Path, stop: &AtomicU8) -> u64 {
    let mut total = 0u64;
    let mut seen = 0u32;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for entry in read.flatten() {
            seen = seen.wrapping_add(1);
            if seen & 0xFF == 0 && stop.load(Ordering::Relaxed) != crate::downloads::RUN {
                return total;
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(entry.path()),
                Ok(t) if t.is_file() => total += entry.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    total
}

/// Stop `child`: on Unix Pause, send `SIGINT` first so HatchZip flushes its
/// progress state cleanly (exit 130) with a 3 s grace window before `SIGKILL`;
/// Cancel or Windows kills immediately.
fn stop_child(child: &mut std::process::Child, stop: &AtomicU8) {
    #[cfg(unix)]
    if stop.load(Ordering::SeqCst) == crate::downloads::PAUSE {
        let pid = child.id() as libc::pid_t;
        if pid > 0 {
            // SAFETY: `pid` is a live child owned by this process.
            let _ = unsafe { libc::kill(pid, libc::SIGINT) };
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                if stop.load(Ordering::SeqCst) != crate::downloads::PAUSE {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = stop;
    let _ = child.kill();
    let _ = child.wait();
}

/// One run of `hatchzip extract`. `whole` is the archive's size when the
/// unpack began, which a run carrying on from another no longer sees.
#[allow(clippy::too_many_arguments)]
fn extract_once(tool: &Path, archive: &Path, dest: &Path, keep_free: &str, total: Option<u64>, whole: u64, progress: &dyn Fn(u64, Option<u64>), stop: &AtomicU8, threads: Option<usize>) -> Result<(), Failure> {
    let mut cmd = command(tool);
    if let Some(n) = threads {
        cmd.env("RAYON_NUM_THREADS", n.to_string());
    }
    let mut child = cmd
        .arg("extract")
        .arg("-y")
        .arg("-q")
        .arg("--keep-free")
        .arg(keep_free)
        .arg("-o")
        .arg(dest)
        .arg(archive)
        .spawn()
        .map_err(|e| Failure::Other(e.to_string()))?;
    // Full speed whichever window is in front (KB-0306).
    crate::downloads::full_speed_child(&child);
    // Drain stderr and stdout concurrently on separate bounded reader threads
    // so neither pipe can ever fill and deadlock HatchZip.
    let err_pipe = child.stderr.take();
    let out_pipe = child.stdout.take();
    let err_reader = std::thread::spawn(move || err_pipe.map(|p| drain_bounded(p, PIPE_CAP)).unwrap_or_default());
    let out_reader = std::thread::spawn(move || out_pipe.map(|p| drain_bounded(p, PIPE_CAP)).unwrap_or_default());
    let join_pipes = move || {
        let mut text = err_reader.join().unwrap_or_default();
        let out = out_reader.join().unwrap_or_default();
        if !out.trim().is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&out);
        }
        text.trim().to_string()
    };
    progress(0, total);
    let archive_size = whole;
    let mut last = Instant::now();
    let mut pace = Pace::default();
    // Never reported lower than before: the two readings measure different
    // things (compressed bytes gone, bytes written) and would otherwise jitter.
    let mut shown = 0u64;
    let mut report = |done: u64, total: Option<u64>| {
        let done = match total {
            Some(t) => done.min(t),
            None => done,
        };
        if done > shown {
            shown = done;
            progress(done, total);
        }
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(e) => break Err(e),
        }
        if stop.load(Ordering::SeqCst) != crate::downloads::RUN {
            stop_child(&mut child, stop);
            let _ = join_pipes();
            return Err(Failure::Stopped);
        }
        if last.elapsed() >= Duration::from_millis(500) {
            last = Instant::now();
            // What the archive has given up so far, scaled to the unpacked total.
            if archive_size > 0 {
                let left = match std::fs::metadata(archive) {
                    Ok(m) => m.len(),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
                    Err(_) => archive_size,
                };
                let consumed = archive_size.saturating_sub(left);
                match total {
                    Some(t) => report(((consumed as u128 * t as u128) / archive_size as u128) as u64, Some(t)),
                    None => report(consumed, None),
                }
            }
            if let Some(size) = pace.measure(dest, stop) {
                report(size, total);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let text = join_pipes();
    #[cfg(unix)]
    if let Ok(s) = &status {
        use std::os::unix::process::ExitStatusExt;
        if s.code().is_none() && s.signal() == Some(9) && stop.load(Ordering::SeqCst) == crate::downloads::RUN {
            return Err(Failure::Other("killed by system (out of memory / SIGKILL)".into()));
        }
    }
    match status.map(|s| s.code()) {
        Ok(Some(0)) => {
            if let Some(t) = total {
                progress(t, Some(t));
            }
            Ok(())
        }
        Ok(Some(3)) => Err(Failure::NoSpace),
        Ok(Some(4)) => Err(Failure::Damaged(text)),
        Ok(Some(5)) => Err(Failure::Password),
        Ok(Some(130)) => Err(Failure::Stopped),
        Ok(_) => Err(Failure::Other(text)),
        Err(e) => Err(Failure::Other(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHECK: &str = "test-blocks.7z  10.3 MB 7z, 10.3 MB uncompressed in 4 entries
  available                    30.6 GB
  standard extraction needs    10.3 MB
  required                     6.3 MB (+500.0 MB reserved)
  available after              30.6 GB
  note: there is also enough space to keep the archive (--keep-archive)";

    /// KB-0264: these hand the unpack to 7-Zip; a damaged archive does not.
    #[test]
    fn running_out_of_memory_is_told_apart() {
        assert!(out_of_memory("error: extracting Baldur's Gate 3\\Baldur's Gate 3\\Data\\Assets.pak: dictionary allocation too large"));
        assert!(out_of_memory("needed memory too big for mem_limit_kb"));
        assert!(!out_of_memory("error: extracting Game.pck: corrupted input data (LZMA2:3)"));
        assert!(!out_of_memory(""));
    }

    /// KB-0616: a slow walk never keeps the count still for minutes.
    #[test]
    fn the_count_is_measured_at_least_every_twenty_seconds() {
        assert_eq!(Pace::wait(Duration::from_millis(1)), Duration::from_millis(500));
        assert_eq!(Pace::wait(Duration::from_millis(300)), Duration::from_secs(3));
        assert_eq!(Pace::wait(Duration::from_secs(60)), Duration::from_secs(20));
    }

    /// KB-0329: HatchZip's own words when it stops for space mid-unpack.
    #[test]
    fn a_stop_for_space_is_told_apart() {
        assert!(stopped_for_space(
            "error: not enough disk space to continue: 'paks/chunk1.pak' requires 419.4 MB and 390.3 MB is available (1.3 TB reserved).\n29.1 MB more is required. Progress is saved; free up space and resume the extraction."
        ));
        assert!(!stopped_for_space("error: extracting Game.pck: corrupted input data (LZMA2:3)"));
        assert!(!stopped_for_space("error: An Application Control policy has blocked this file. (os error 4551)"));
    }

    /// KB-0338: what HatchZip printed for each of these in Desktop 0.3.10's reports.
    #[test]
    fn its_other_failures_are_told_apart() {
        let refusal = "'FH6/Forza Horizon 6/forzahorizon6.exe:4' would be written outside the destination folder; extraction refused";
        assert!(refused(refusal) && !unreadable(refusal) && !held_open(refusal));
        for damaged in [
            "not a readable 7z archive: Other(\"next header offset out of range\")",
            "extracting 'End/Content/Movie/MV_TITLB_0010.emov': ChecksumVerificationFailed",
        ] {
            assert!(unreadable(damaged) && !refused(damaged), "{damaged}");
        }
        let busy = "~/Downloads/_downloads/Project Exhibitionist - Kryoto.7z is in use by another program or HatchZip process";
        assert!(held_open(busy) && !refused(busy) && !unreadable(busy));
        assert!(!refused("dictionary allocation too large") && !unreadable("not enough disk space to continue"));
    }

    /// KB-0329/KB-0295: a dictionary read from the 7z's own coder properties,
    /// and as many blocks at once as fit in the memory free.
    #[test]
    fn blocks_decoded_at_once_fit_the_memory_free() {
        // LZMA2 property bytes as 7-Zip writes them: 16 = 1 MiB, 24 = 16 MiB, 40 = 4 GiB - 1.
        assert_eq!(dictionary_of(&[0x21], &[16]), Some(1 << 20));
        assert_eq!(dictionary_of(&[0x21], &[17]), Some(3 << 19));
        assert_eq!(dictionary_of(&[0x21], &[24]), Some(16 << 20));
        assert_eq!(dictionary_of(&[0x21], &[40]), Some(0xFFFF_FFFF));
        assert_eq!(dictionary_of(&[0x21], &[41]), None);
        // LZMA: 64 MiB as four little-endian bytes after lc/lp/pb.
        assert_eq!(dictionary_of(&[3, 1, 1], &[0x5d, 0, 0, 0, 4]), Some(64 << 20));
        assert_eq!(dictionary_of(&[4, 1, 8], &[]), None);
        let gb = 1u64 << 30;
        // A 1.5 GB dictionary on 16 cores with 8 GB free: three at a time, not sixteen.
        assert_eq!(blocks_at_once(3 * gb / 2, 8 * gb, 16), Some(3));
        // Forge's default level (a small dictionary): every core.
        assert_eq!(blocks_at_once(1 << 20, 8 * gb, 16), Some(16));
        // Not even one block fits: 7-Zip from the start, before anything is eaten.
        assert_eq!(blocks_at_once(4 * gb, 2 * gb, 8), None);
        assert_eq!(blocks_at_once(gb, 4 * gb, 0), Some(1));
    }

    #[test]
    fn reads_the_space_plan_out_of_check() {
        let plan = parse_plan(CHECK).unwrap();
        assert_eq!(plan, Plan { standard: 10_300_000, required: 6_300_000, available: 30_600_000_000 });
        assert!(plan.gains());
        // A solid single-block 7z: nothing can go until everything is out.
        let solid = parse_plan(&CHECK.replace("required                     6.3 MB", "required                     10.3 MB")).unwrap();
        assert!(!solid.gains());
        assert_eq!(parse_plan("error: reading x: no such file"), None);
    }

    #[test]
    fn sizes_are_decimal_and_binary_as_printed() {
        assert_eq!(parse_size("500.0 MB reserved"), Some(500_000_000));
        assert_eq!(parse_size("1.5 GB"), Some(1_500_000_000));
        assert_eq!(parse_size("12 B"), Some(12));
        assert_eq!(parse_size("1 KiB"), Some(1024));
        assert_eq!(parse_size("2 MiB"), Some(2 * 1024 * 1024));
        assert_eq!(parse_size("1 GiB"), Some(1024 * 1024 * 1024));
        assert_eq!(parse_size("ten MB"), None);
    }

    #[test]
    fn parses_v0_1_14_check_json_and_refusals() {
        let json = r#"{"version":1,"archives":[{"archive_path":"x.7z","state":"fresh","format":"7z","archive_size_bytes":16783003,"entry_count":12,"remaining_uncompressed_size_bytes":33554458,"space_plan":{"needed_bytes":18873709,"available_bytes":1707802624,"reserved_bytes":500000000,"fits_in_place":true,"fits_with_archive_kept":true,"in_place_refusal_reason":null},"error":null}]}"#;
        let plan = parse_plan_json(json).unwrap();
        assert_eq!(plan, Plan { standard: 33_554_458, required: 18_873_709, available: 1_707_802_624 });
        assert!(plan.gains());

        let refused_json = json.replace(r#""in_place_refusal_reason":null"#, r#""in_place_refusal_reason":"hard link""#);
        let plan2 = parse_plan_json(&refused_json).unwrap();
        assert!(!plan2.gains());

        // v0.1.14 Windows refusal wording for NTFS ADS (`forzahorizon6.exe:4`, KB-0338).
        let win14 = "error: 'forzahorizon6.exe:4' cannot be created at this location: it contains a character that Windows does not allow in names. The archive was not modified";
        assert!(refused(win14) && !unreadable(win14) && !held_open(win14));
        assert!(refused("error: 'readme.txt' appears more than once in the archive (ignoring case); extraction refused"));
        assert!(out_of_memory("killed by system (out of memory / SIGKILL)"));
        assert!(stale_resume("error: this extraction cannot be resumed because its progress file was not created by this computer"));
    }

    #[test]
    fn drain_bounded_keeps_cap_and_drains_rest() {
        let huge = vec![b'x'; PIPE_CAP + 4096];
        let kept = drain_bounded(std::io::Cursor::new(huge), PIPE_CAP);
        assert_eq!(kept.len(), PIPE_CAP);
    }

    /// The pinned build for this platform, fetched and checked, then a real
    /// archive unpacked in place with it. Network and a 7z/zip tool needed:
    /// `KRYOTO_HZ_ARCHIVE=<a .7z or .zip to copy and unpack> cargo test --lib hatchzip_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn hatchzip_live() {
        let Some(pinned) = PINNED else { return };
        let dir = std::env::temp_dir().join(format!("kryoto-hz-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join(if cfg!(windows) { "hatchzip.exe" } else { "hatchzip" });
        tauri::async_runtime::block_on(fetch(&pinned, &dir, &tool)).expect("pinned build fetched and its hash matched");
        let source = std::path::PathBuf::from(std::env::var("KRYOTO_HZ_ARCHIVE").expect("KRYOTO_HZ_ARCHIVE"));
        let archive = dir.join(source.file_name().unwrap());
        std::fs::copy(&source, &archive).unwrap();
        let out = dir.join("out");
        let plan = check(&tool, &archive, &out, "100MB").expect("check");
        println!("plan: {plan:?} gains={}", plan.gains());
        std::fs::create_dir_all(&out).unwrap();
        let stop = AtomicU8::new(crate::downloads::RUN);
        extract(&tool, &archive, &out, "100MB", Some(plan.standard), None, None, &|d, t| println!("progress {d}/{t:?}"), &stop, false).expect("extract");
        assert!(!archive.exists(), "the archive is eaten as it unpacks");
        let size = crate::library::dir_size(&out);
        println!("unpacked {size} bytes into {}", out.display());
        assert!(size > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_files_sit_beside_the_archive() {
        let dir = std::env::temp_dir().join(format!("kryoto-hz-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("Game - kryoto.7z");
        assert!(!resumes(&archive));
        std::fs::write(dir.join("Game - kryoto.7z.hatchzip"), b"").unwrap();
        assert!(resumes(&archive));
        let _ = std::fs::remove_dir_all(dir);
    }
}
