//! A KDN release from end to end, by the app's own code: kryo.to's listing
//! names the build, its access endpoint hands out the manifest, key and token
//! (signed in, as this app), the engine installs it from the store, and every
//! file is hashed against the manifest.
//!
//! Not run with the other tests. It needs a local kryo.to on local databases
//! with `KDN_STORE=standin` and the stand-in (`scripts/kdn-standin.mjs`), and
//! a release Forge published there:
//!
//!   KDN_E2E='[{"site":"http://localhost:3107","token":"<session>","slug":"<slug>","version":"<version>","work":"<empty folder>"}, ...]'
//!   cargo test --lib kdn:: -- --include-ignored --nocapture
//!
//! With the stand-in alone as the `site` (it answers the listing and the access
//! itself) and builds from the depot crate's `publish` example, a job can also
//! say `from` (an older build's slug: installed first, then updated and undone),
//! `pauseAt` (pause at that share of the download, then resume), `over` (a
//! folder of the game that is there already) or `resume` (a killed run is
//! carried on). `scripts/kdn-install-tests.mjs` runs them all.

use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Job {
    site: String,
    /// A local account's kryo.to session.
    token: String,
    slug: String,
    /// The release's version; none: the current one.
    #[serde(default)]
    version: Option<String>,
    /// An empty folder.
    work: PathBuf,
    /// The slug of the build to have installed first; this one then updates it.
    #[serde(default)]
    from: Option<String>,
    /// Pause once this share of the download has come (0 to 1), then resume.
    #[serde(default)]
    pause_at: Option<f64>,
    /// A copy of this folder is there already, as a preload from Steam or an
    /// archive install is: taken over, and only what differs is fetched.
    #[serde(default)]
    over: Option<PathBuf>,
    /// Carry on what a killed run left in `work`: some of it must be there.
    #[serde(default)]
    resume: bool,
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a local kryo.to and the stand-in: see the file's note"]
async fn a_published_release_installs_from_kdn() {
    let Some(jobs) = std::env::var_os("KDN_E2E") else { return };
    // One job, or a list of them.
    let jobs: Vec<Job> = serde_json::from_str(&jobs.to_string_lossy()).or_else(|_| serde_json::from_str(&jobs.to_string_lossy()).map(|j| vec![j])).unwrap();
    for job in jobs {
        install_and_check(job).await;
    }
}

/// A release as the app opens it, and the line to fetch it on.
async fn open_release(job: &Job, slug: &str, version: Option<&str>) -> (Arc<Manifest>, String, Line) {
    assert!(job.site.contains("localhost") || job.site.contains("127.0.0.1"), "local sites only");
    let client = downloads::client_builder().build().unwrap();

    // What the app reads first: the public listing, which names the build only.
    let listing: serde_json::Value = client.get(format!("{}/api/games/{}/downloads", job.site, slug)).send().await.unwrap().json().await.unwrap();
    let listed = listed_in(&listing, version).unwrap_or_else(|| panic!("no KDN release listed: {listing:#}"));
    assert!(listing.to_string().find("gameKey").is_none(), "the public listing must not carry the game's key");

    // Then access, as `phone::kdn_access` asks for it: a proof of work when
    // kryo.to wants one, as for a download link.
    const INSTALL: &str = "kdn-e2e-install-0001";
    let ask = |proof: Option<String>| {
        let mut req = client
            .post(format!("{}/api/games/{}/kdn", job.site, slug))
            .bearer_auth(&job.token)
            .header("x-kryo-install", INSTALL)
            .json(&serde_json::json!({ "release": listed.release }));
        if let Some(proof) = proof {
            req = req.header(crate::proof::HEADER, proof);
        }
        req.send()
    };
    let mut answer = ask(None).await.unwrap();
    let mut status = answer.status();
    let mut body: serde_json::Value = answer.json().await.unwrap();
    if crate::proof::asked_for(status.as_u16(), body["error"].as_str()) {
        let challenge: serde_json::Value = client
            .get(format!("{}{}", job.site, crate::proof::CHALLENGE_PATH))
            .bearer_auth(&job.token)
            .header("x-kryo-install", INSTALL)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let proof = crate::proof::answer(&challenge).await.unwrap();
        answer = ask(Some(proof)).await.unwrap();
        status = answer.status();
        body = answer.json().await.unwrap();
    }
    assert!(status.is_success(), "access refused: {status} {body}");
    let kdn = granted(&listed, &body).unwrap_or_else(|| panic!("access answer not usable: {body}"));

    let bytes = manifest_bytes(&client, &kdn).await.unwrap();
    let (m, id) = Manifest::open(&bytes, &trusted_keys(), &GameKey::from_hex(&kdn.game_key).unwrap()).unwrap();
    assert_eq!(id, listed.manifest_id);
    let line = Line {
        client,
        store: kdn.store.clone(),
        token: kdn.token.clone(),
        connections: connections_for(16, crate::storage::is_hard_disk(&job.work)),
        limiter: Arc::new(Limiter::new(0)),
        stop: Arc::new(AtomicU8::new(RUN)),
        counters: Arc::default(),
    };
    (Arc::new(m), id, line)
}

/// Every file against the manifest, byte for byte: how many, and their bytes.
fn check_files(m: &Manifest, dest: &Path) -> (usize, u64) {
    let mut bytes_checked = 0u64;
    for f in &m.files {
        let path = dest.join(&f.path);
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(data.len() as u64, f.size, "{}", f.path);
        assert_eq!(hex::encode(ring::digest::digest(&ring::digest::SHA256, &data).as_ref()), f.sha256, "{}", f.path);
        bytes_checked += f.size;
    }
    (m.files.len(), bytes_checked)
}

async fn begin(m: &Arc<Manifest>, id: &str, staging: &Path, files: Vec<u32>) -> Arc<Install> {
    let (m, id, staging) = (m.clone(), id.to_string(), staging.to_path_buf());
    Arc::new(blocking(move || start_or_resume(m, &id, &staging, files, |_| Ok(()))).await.unwrap().unwrap())
}

async fn install_and_check(job: Job) {
    let started = Instant::now();
    let (dest, staging) = (job.work.join("Game"), job.work.join(".Game.installing"));
    if let Some(from) = &job.from {
        let (old, old_id, line) = open_release(&job, from, None).await;
        let install = begin(&old, &old_id, &staging, old.files_of(&[])).await;
        fetch_missing(install.clone(), &line).await.unwrap();
        blocking(move || install.finish()).await.unwrap().unwrap();
        let swap = Swap { staging: staging.clone(), dest: dest.clone(), removed: Vec::new(), backup: None, addons: None };
        blocking(move || swap.run()).await.unwrap().unwrap();
        update_and_undo(&job, &old, &old_id, &dest, &staging).await;
        return;
    }
    let (m, id, line) = open_release(&job, &job.slug, job.version.as_deref()).await;
    if let Some(over) = &job.over {
        for e in walkdir::WalkDir::new(over).into_iter().map(Result::unwrap) {
            let to = dest.join(e.path().strip_prefix(over).unwrap());
            if e.file_type().is_dir() { std::fs::create_dir_all(&to).unwrap() } else { std::fs::copy(e.path(), &to).map(|_| ()).unwrap() }
        }
        let started = Instant::now();
        let all = m.files_of(&[]);
        let found = kryoto_depot::local::adopt(&m, &dest, &all, None, &|_| {}).unwrap();
        let files: Vec<u32> = all.into_iter().filter(|f| !found.same.contains(f)).collect();
        let changed = files.len();
        let install = begin(&m, &id, &staging, files).await;
        install.fill_from(&found.chunks, None, &|_| {}).unwrap();
        fetch_missing(install.clone(), &line).await.unwrap();
        blocking(move || install.finish()).await.unwrap().unwrap();
        let swap = Swap { staging, dest: dest.clone(), removed: Vec::new(), backup: None, addons: None };
        blocking(move || swap.run()).await.unwrap().unwrap();
        let ready = started.elapsed().as_secs_f64();
        let (files, bytes) = check_files(&m, &dest);
        let received = line.counters.received.load(Ordering::SeqCst);
        eprintln!("{} over {}: {changed} files differed; {files} files, {bytes} bytes, every one as the manifest says; {received} bytes came of {}, {ready:.1} s", job.slug, over.display(), m.download_size());
        return;
    }
    let mut install = begin(&m, &id, &staging, m.files_of(&[])).await;
    let had = m.chunks.len() - install.remaining().len();
    assert_eq!(job.resume, had > 0, "{had} of {} pieces were there already", m.chunks.len());
    if let Some(share) = job.pause_at {
        let (stop, counters, at) = (line.stop.clone(), line.counters.clone(), (m.download_size() as f64 * share) as u64);
        let watch = tokio::spawn(async move {
            while counters.received.load(Ordering::SeqCst) < at {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            stop.store(downloads::PAUSE, Ordering::SeqCst);
        });
        let paused = fetch_missing(install.clone(), &line).await;
        assert!(matches!(paused, Err(Trouble::Stopped)), "{paused:?}");
        watch.await.unwrap();
        drop(install);
        line.stop.store(RUN, Ordering::SeqCst);
        install = begin(&m, &id, &staging, m.files_of(&[])).await;
        assert!(!install.is_complete() && install.remaining().len() < m.chunks.len(), "a pause keeps what came and leaves the rest");
    }
    fetch_missing(install.clone(), &line).await.unwrap();
    blocking(move || install.finish()).await.unwrap().unwrap();
    let swap = Swap { staging, dest: dest.clone(), removed: Vec::new(), backup: None, addons: None };
    blocking(move || swap.run()).await.unwrap().unwrap();
    let ready = started.elapsed().as_secs_f64();
    let (files, bytes) = check_files(&m, &dest);
    let received = line.counters.received.load(Ordering::SeqCst);
    // What a pause costs is the pieces that were on their way.
    assert!(received <= m.download_size() + (64 << 20), "{received} bytes came for a download of {}", m.download_size());
    eprintln!("{}: {files} files, {bytes} bytes, every one as the manifest says; {had} pieces were there, {received} bytes came of {}, {ready:.1} s", job.slug, m.download_size());
}

/// `job.slug` over the installed `old`, then Undo: each checked file by file.
async fn update_and_undo(job: &Job, old: &Manifest, old_id: &str, dest: &Path, staging: &Path) {
    let (new, new_id, line) = open_release(job, &job.slug, job.version.as_deref()).await;
    std::fs::write(dest.join("my save.dat"), b"mine").unwrap();
    let started = Instant::now();
    let work = work_for_update(old, &[], &new, dest, &[], &|_| false);
    let (changed, removed) = (work.files.len(), work.removed.clone());
    let update = begin(&new, &new_id, staging, work.files).await;
    update.fill_from(&work.local, None, &|_| {}).unwrap();
    fetch_missing(update.clone(), &line).await.unwrap();
    blocking(move || update.finish()).await.unwrap().unwrap();
    check_files(old, dest);
    let backup = Backup {
        root: job.work.join("backups"),
        data: job.work.join("data"),
        slug: "game".into(),
        title: "Game".into(),
        from_version: Some("1".into()),
        to_version: Some("2".into()),
        from_manifest: Some(old_id.to_string()),
        from_build_sha: Some(old_id.to_string()),
        from_parts: None,
    };
    let swap = Swap { staging: staging.to_path_buf(), dest: dest.to_path_buf(), removed: work.removed, backup: Some(backup), addons: None };
    let (journal, _) = blocking(move || swap.run()).await.unwrap().unwrap();
    let ready = started.elapsed().as_secs_f64();
    let (files, bytes) = check_files(&new, dest);
    assert!(removed.iter().all(|r| !dest.join(r).exists()), "a file the new build dropped is still there");
    assert_eq!(std::fs::read(dest.join("my save.dat")).unwrap(), b"mine");
    crate::game_update::restore(&mut journal.unwrap()).unwrap();
    check_files(old, dest);
    assert_eq!(std::fs::read(dest.join("my save.dat")).unwrap(), b"mine");
    let received = line.counters.received.load(Ordering::SeqCst);
    eprintln!(
        "{} to {}: {changed} files changed, {} dropped, {files} files and {bytes} bytes as the new manifest says; {received} bytes came of {}, {ready:.1} s; Undo put the old build back whole",
        job.from.as_deref().unwrap_or(""),
        job.slug,
        removed.len(),
        new.download_size()
    );
}
