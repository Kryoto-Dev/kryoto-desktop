//! One measured install, by the app's own engines: a KDN release, or the same
//! game as an archive that is downloaded, checked and unpacked.
//!
//! Not run with the other tests: `scripts/bench-kdn.mjs` sets a game up,
//! starts the stand-in at a network speed and runs this once per install, in
//! a program of its own. What it measures goes to a JSON file.

use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Job {
    /// "kdn", "archive" (unpacked by 7-Zip beside the archive) or "in-place"
    /// (unpacked by HatchZip, which cuts the archive short as it goes).
    arm: String,
    kdn: KdnRelease,
    archive_url: String,
    archive_sha256: String,
    /// An empty folder on the disk being measured.
    work: PathBuf,
    /// Settings > Downloads > Connections; the app's default is 16.
    connections: u32,
    hatchzip: Option<PathBuf>,
    out: PathBuf,
}

/// Everything this program and the ones it starts write, as Windows counts it.
#[cfg(windows)]
struct Written(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Written {
    fn start() -> Self {
        use windows_sys::Win32::System::{JobObjects::*, Threading::GetCurrentProcess};
        // SAFETY: a new unnamed job, and this very process put in it.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            assert!(!job.is_null() && AssignProcessToJobObject(job, GetCurrentProcess()) != 0, "no job to count in");
            Written(job)
        }
    }

    fn bytes(&self) -> u64 {
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: the struct this class asks for, at its own size.
        unsafe {
            let mut info: JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION = std::mem::zeroed();
            let size = std::mem::size_of_val(&info) as u32;
            let ok = QueryInformationJobObject(self.0, JobObjectBasicAndIoAccountingInformation, (&raw mut info).cast(), size, std::ptr::null_mut());
            assert!(ok != 0, "the job did not say what was written");
            info.IoInfo.WriteTransferCount
        }
    }
}

#[cfg(not(windows))]
struct Written;

#[cfg(not(windows))]
impl Written {
    fn start() -> Self {
        Written
    }

    /// This process and the children it has waited for.
    fn bytes(&self) -> u64 {
        let io = std::fs::read_to_string("/proc/self/io").unwrap_or_default();
        io.lines().find_map(|l| l.strip_prefix("wchar: ")).and_then(|n| n.trim().parse().ok()).unwrap_or(0)
    }
}

/// The most the install's folder ever held, looked at four times a second.
struct Peak {
    most: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

impl Peak {
    fn watch(dir: PathBuf) -> Self {
        let (most, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (m, s) = (most.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            while !s.load(Ordering::SeqCst) {
                let now = walkdir::WalkDir::new(&dir).into_iter().filter_map(Result::ok).filter_map(|e| std::fs::metadata(e.path()).ok()).filter(|m| m.is_file()).map(|m| m.len()).sum();
                m.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(250));
            }
        });
        Peak { most, stop, thread }
    }

    fn end(self) -> u64 {
        self.stop.store(true, Ordering::SeqCst);
        self.thread.join().unwrap();
        self.most.load(Ordering::SeqCst)
    }
}

/// As `downloads::hash_archive` reads an archive, without its row.
fn sha256_of(path: &Path) -> String {
    use std::io::Read;
    let (mut file, mut sha) = (std::fs::File::open(path).unwrap(), ring::digest::Context::new(&ring::digest::SHA256));
    let mut buf = vec![0u8; 4 << 20];
    loop {
        match file.read(&mut buf).unwrap() {
            0 => return hex::encode(sha.finish().as_ref()),
            n => sha.update(&buf[..n]),
        }
    }
}

/// Every file of the game out of Windows' memory and on the disk itself.
fn flush(dir: &Path) {
    for e in walkdir::WalkDir::new(dir).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()) {
        std::fs::OpenOptions::new().write(true).open(e.path()).and_then(|f| f.sync_all()).unwrap_or_else(|why| panic!("{}: {why}", e.path().display()));
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement: scripts/bench-kdn.mjs runs it"]
async fn one_install() {
    let Some(job) = std::env::var_os("KDN_BENCH") else { return };
    let job: Job = serde_json::from_slice(&std::fs::read(job).unwrap()).unwrap();
    assert!(std::fs::read_dir(&job.work).unwrap().next().is_none(), "{} is not empty", job.work.display());
    let client = downloads::client_builder().build().unwrap();
    let (dest, staging) = (job.work.join("Game"), job.work.join(".Game.installing"));
    let hard_disk = crate::storage::is_hard_disk(&job.work);
    let written = Written::start();
    let mut peak = Some(Peak::watch(job.work.clone()));
    // Ended before the folder is renamed: Windows refuses that while one inside is being listed.
    let mut most = 0;
    let mut steps = serde_json::Map::new();
    let started = Instant::now();
    let mut at = started;
    let mut step = |name: &str, steps: &mut serde_json::Map<String, serde_json::Value>| {
        steps.insert(name.into(), at.elapsed().as_secs_f64().into());
        at = Instant::now();
    };

    let connections;
    if job.arm == "kdn" {
        let bytes = manifest_bytes(&client, &job.kdn).await.unwrap();
        let (m, id) = Manifest::open(&bytes, &trusted_keys(), &GameKey::from_hex(&job.kdn.game_key).unwrap()).unwrap();
        assert_eq!(id, job.kdn.manifest_id);
        let (m, parts) = (Arc::new(m), Vec::<String>::new());
        let files = m.files_of(&parts);
        let (s, work) = (staging.clone(), job.work.clone());
        let install = blocking(move || start_or_resume(m, &id, &s, files, |bytes| crate::storage::check_room(&work, bytes, "the game"))).await.unwrap().unwrap();
        step("filesMade", &mut steps);
        connections = connections_for(job.connections, hard_disk);
        let line = Line {
            client,
            store: job.kdn.store.clone(),
            token: job.kdn.token.clone(),
            links: None,
            connections,
            limiter: Arc::new(Limiter::new(0)),
            stop: Arc::new(AtomicU8::new(RUN)),
            counters: Arc::default(),
            nodes: None,
            keeper: None,
        };
        let install = Arc::new(install);
        fetch_missing(install.clone(), &line).await.unwrap();
        blocking(move || install.finish()).await.unwrap().unwrap();
        step("downloadAndInstall", &mut steps);
        most = most.max(peak.take().map(Peak::end).unwrap_or(0));
        let swap = Swap { staging, dest: dest.clone(), removed: Vec::new(), gone: Vec::new(), backup: None, addons: None, mark: crate::put_in::Mark::none(), was: None };
        blocking(move || swap.run()).await.unwrap().unwrap();
        step("intoPlace", &mut steps);
    } else {
        let archive = job.work.join("Game.7z");
        connections = job.connections as usize;
        downloads::bench_fetch(&client, &job.archive_url, &archive, job.connections).await;
        step("download", &mut steps);
        let a = archive.clone();
        assert_eq!(blocking(move || sha256_of(&a)).await.unwrap(), job.archive_sha256);
        step("check", &mut steps);
        let (a, s, tool, in_place) = (archive.clone(), staging.clone(), job.hatchzip.clone(), job.arm == "in-place");
        blocking(move || {
            let run = AtomicU8::new(RUN);
            if in_place {
                use crate::hatchzip;
                let tool = tool.expect("in-place needs HatchZip");
                let plan = hatchzip::check(&tool, &a, &s, hatchzip::KEEP_FREE).unwrap();
                assert!(plan.gains(), "the app would not unpack this archive in place: {plan:?}");
                hatchzip::extract(&tool, &a, &s, hatchzip::KEEP_FREE, Some(plan.standard), None, None, &|_, _| {}, &run, false).unwrap();
            } else {
                assert!(downloads::extract_until(&a, &s, &|_, _| {}, &run).unwrap().is_empty());
            }
        })
        .await
        .unwrap();
        step("unpack", &mut steps);
        most = most.max(peak.take().map(Peak::end).unwrap_or(0));
        rename_fresh(&staging, &dest).unwrap();
        step("intoPlace", &mut steps);
    }
    let ready = started.elapsed().as_secs_f64();
    let d = dest.clone();
    blocking(move || flush(&d)).await.unwrap();
    let on_disk = started.elapsed().as_secs_f64();
    let (written, peak) = (written.bytes(), most);

    // Outside the clock: both ways must have made the same, whole game.
    let bytes = manifest_bytes(&reqwest::Client::new(), &job.kdn).await.unwrap();
    let (m, _) = Manifest::open(&bytes, &trusted_keys(), &GameKey::from_hex(&job.kdn.game_key).unwrap()).unwrap();
    let report = kryoto_depot::verify::check(&m, &dest, &m.files_of(&[]), None, &|_| {}).unwrap();
    assert!(report.damaged.is_empty(), "{} files are not as they should be", report.damaged.len());

    let result = serde_json::json!({
        "arm": job.arm,
        "connections": connections,
        "hardDisk": hard_disk,
        "secondsToReady": ready,
        "secondsToAllOnDisk": on_disk,
        "steps": steps,
        "bytesWritten": written,
        "peakBytesInFolder": peak,
        "gameBytes": m.install_size(),
        "verified": true,
        "optimized": !cfg!(debug_assertions),
    });
    std::fs::write(&job.out, serde_json::to_vec_pretty(&result).unwrap()).unwrap();
}
