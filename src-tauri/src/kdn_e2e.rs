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
    open_listed(job, slug, client, &listing, listed).await
}

/// Access, as `phone::kdn_access` asks for it: a proof of work when kryo.to
/// wants one, as for a download link.
async fn ask_kdn(job: &Job, slug: &str, client: &reqwest::Client, release: &str) -> (reqwest::StatusCode, serde_json::Value) {
    ask_site(job.site.clone(), job.token.clone(), format!("/api/games/{slug}/kdn"), serde_json::json!({ "release": release }), client.clone()).await
}

/// The release's objects by their own links when kryo.to signs them, as the
/// app does it (`links_of`), so both ways are tried against the stand-in.
fn links_for(job: &Job, client: &reqwest::Client, kdn: &KdnRelease) -> Option<Arc<Links>> {
    if kdn.objects.is_empty() {
        return None;
    }
    let (site, token, path, named, client) = (job.site.clone(), job.token.clone(), kdn.objects.clone(), kdn.clone(), client.clone());
    Some(Links::new(
        kdn.batch,
        Box::new(move |keys| {
            let ask = ask_site(site.clone(), token.clone(), path.clone(), objects_body(&named, &keys), client.clone());
            Box::pin(async move {
                let (status, body) = ask.await;
                links_in(status.as_u16(), &body)
            })
        }),
    ))
}

async fn ask_site(site: String, token: String, path: String, json: serde_json::Value, client: reqwest::Client) -> (reqwest::StatusCode, serde_json::Value) {
    // One per sign-in: kryo.to counts an install's downloads for ten minutes.
    let install = format!("kdn-e2e-{}", &hex::encode(kryoto_depot::id::sha256(token.as_bytes()))[..24]);
    let ask = |proof: Option<String>| {
        let mut req = client.post(format!("{site}{path}")).bearer_auth(&token).header("x-kryo-install", &install).json(&json);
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
            .get(format!("{site}{}", crate::proof::CHALLENGE_PATH))
            .bearer_auth(&token)
            .header("x-kryo-install", &install)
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
    (status, body)
}

async fn open_listed(job: &Job, slug: &str, client: reqwest::Client, listing: &serde_json::Value, listed: Listed) -> (Arc<Manifest>, String, Line) {
    assert!(listing.to_string().find("gameKey").is_none(), "the public listing must not carry the game's key");

    let (status, body) = ask_kdn(job, slug, &client, &listed.release).await;
    assert!(status.is_success(), "access refused: {status} {body}");
    let kdn = granted(&listed, &body).unwrap_or_else(|| panic!("access answer not usable: {body}"));

    let bytes = manifest_bytes(&client, &kdn).await.unwrap();
    let (m, id) = Manifest::open(&bytes, &trusted_keys(), &GameKey::from_hex(&kdn.game_key).unwrap()).unwrap();
    assert_eq!(id, listed.manifest_id);
    let links = links_for(job, &client, &kdn);
    let line = Line {
        client,
        store: kdn.store.clone(),
        token: kdn.token.clone(),
        links,
        connections: connections_for(16, crate::storage::is_hard_disk(&job.work)),
        limiter: Arc::new(Limiter::new(0)),
        stop: Arc::new(AtomicU8::new(RUN)),
        counters: Arc::default(),
        nodes: None,
        keeper: None,
    };
    (Arc::new(m), id, line)
}

/// Every file against the manifest (no DLC or language ticked), byte for byte:
/// how many, and their bytes.
fn check_files(m: &Manifest, dest: &Path) -> (usize, u64) {
    let mut bytes_checked = 0u64;
    let files = m.files_of(&[]);
    for f in files.iter().map(|&i| &m.files[i as usize]) {
        let path = dest.join(&f.path);
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(data.len() as u64, f.size, "{}", f.path);
        assert_eq!(hex::encode(ring::digest::digest(&ring::digest::SHA256, &data).as_ref()), f.sha256, "{}", f.path);
        bytes_checked += f.size;
    }
    (files.len(), bytes_checked)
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
        let swap = Swap { staging: staging.clone(), dest: dest.clone(), removed: Vec::new(), gone: Vec::new(), backup: None, addons: None, mark: crate::put_in::Mark::none(), was: None };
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
        let swap = Swap { staging, dest: dest.clone(), removed: Vec::new(), gone: Vec::new(), backup: None, addons: None, mark: crate::put_in::Mark::none(), was: None };
        blocking(move || swap.run()).await.unwrap().unwrap();
        let ready = started.elapsed().as_secs_f64();
        let (files, bytes) = check_files(&m, &dest);
        let received = line.counters.received.load(Ordering::SeqCst);
        eprintln!("{} over {}: {changed} files differed; {files} files, {bytes} bytes, every one as the manifest says; {received} bytes came of {}, {ready:.1} s", job.slug, over.display(), m.download_size());
        return;
    }
    let mut install = begin(&m, &id, &staging, m.files_of(&[])).await;
    // Those of an unticked DLC or language are not this install's.
    let needed = m.files_of(&[]).iter().flat_map(|&f| m.files[f as usize].chunks.iter().copied()).collect::<std::collections::HashSet<_>>().len();
    let had = needed - install.remaining().len();
    assert_eq!(job.resume, had > 0, "{had} of {needed} pieces were there already");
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
    let swap = Swap { staging, dest: dest.clone(), removed: Vec::new(), gone: Vec::new(), backup: None, addons: None, mark: crate::put_in::Mark::none(), was: None };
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
        before: None,
        from_parts: None,
    };
    let swap = Swap { staging: staging.to_path_buf(), dest: dest.to_path_buf(), gone: work.removed.clone(), removed: work.removed, backup: Some(backup), addons: None, mark: crate::put_in::Mark::none(), was: None };
    let (journal, ..) = blocking(move || swap.run()).await.unwrap().unwrap();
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

/// What `scripts/kdn-site-tests.mjs` set up on a local kryo.to.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SiteJob {
    #[serde(flatten)]
    job: Job,
    /// Two archive releases of one add-on, to be moved to KDN.
    addons: [String; 2],
}

/// Publishes as Forge does, over kryo.to's own API.
struct Publisher<'a> {
    job: &'a Job,
    client: reqwest::Client,
    /// What went up already.
    index: kryoto_depot::store::Index,
}

/// A build's packs, until they are uploaded.
#[derive(Default)]
struct Held(Mutex<Vec<(String, Vec<u8>)>>);

impl kryoto_depot::store::Sink for Held {
    fn put(&self, key: &str, data: &[u8]) -> kryoto_depot::Result<()> {
        self.0.lock().unwrap().push((key.into(), data.to_vec()));
        Ok(())
    }
}

impl Publisher<'_> {
    async fn post(&self, path: &str, body: serde_json::Value) -> serde_json::Value {
        let answer = self.client.post(format!("{}{path}", self.job.site)).bearer_auth(&self.job.token).json(&body).send().await.unwrap();
        let (status, said) = (answer.status(), answer.text().await.unwrap());
        assert!(status.is_success(), "{path} {}: {status} {said}", body["step"]);
        serde_json::from_str(&said).unwrap()
    }

    /// The folder's manifest id on kryo.to; with `version`, that release is it now.
    async fn publish(&mut self, dir: &Path, version: Option<&str>) -> String {
        use kryoto_depot::manifest::Part;
        let part = |id: &str, name: &str, default| Part { id: id.into(), name: name.into(), default };
        let held = Held::default();
        let mut options = kryoto_depot::build::Options { threads: 2, ..Default::default() };
        if version.is_some() {
            options.parts = vec![part("dlc:1001", "Soundtrack", true), part("lang:german", "German", false)];
            options.part_of = &|p: &str| match p.split('/').next() {
                Some("dlc") => Some("dlc:1001".into()),
                Some("german") => Some("lang:german".into()),
                _ => None,
            };
        }
        let (mut m, _) = kryoto_depot::build::build(dir, &options, &self.index, &held).unwrap();
        for (key, data) in held.0.into_inner().unwrap() {
            let to = self.post("/api/admin/kdn", serde_json::json!({ "step": "uploads", "objects": [{ "key": key, "bytes": data.len() }] })).await;
            for t in to["targets"].as_array().unwrap() {
                let sent = self.client.put(t["url"].as_str().unwrap()).header("x-kdn-token", t["headers"]["x-kdn-token"].as_str().unwrap_or("")).body(data.clone()).send().await.unwrap();
                assert!(sent.status().is_success(), "upload {key}: {}", sent.status());
            }
        }
        self.index.absorb(&m);
        m.game = Some(self.job.slug.clone());
        m.version = version.map(Into::into);
        let key = self.post("/api/admin/kdn", serde_json::json!({ "step": "game-key", "slug": self.job.slug })).await;
        let payload = m.payload(&GameKey::from_hex(key["gameKey"].as_str().unwrap()).unwrap()).unwrap();
        let version = version.map(|v| format!("&version={v}")).unwrap_or_default();
        let answer = self.client.post(format!("{}/api/admin/kdn/manifest?slug={}{version}", self.job.site, self.job.slug)).bearer_auth(&self.job.token).body(payload).send().await.unwrap();
        let (status, said) = (answer.status(), answer.text().await.unwrap());
        assert!(status.is_success(), "manifest: {status} {said}");
        serde_json::from_str::<serde_json::Value>(&said).unwrap()["manifestId"].as_str().unwrap().to_string()
    }

    /// The add-on's archive release becomes `dir` on KDN, as the move does it.
    async fn move_addon(&mut self, release: &str, dir: &Path) {
        let source = self.post("/api/admin/kdn/move", serde_json::json!({ "step": "source", "release": release })).await;
        let id = self.publish(dir, None).await;
        let (files, bytes) = walk(dir).values().fold((0, 0), |(n, b), body| (n + 1, b + body.len()));
        self.post("/api/admin/kdn/move", serde_json::json!({ "step": "switch", "release": release, "manifestId": id, "revision": source["revision"], "proof": { "files": files, "bytes": bytes } })).await;
    }
}

type Takes = fn(&str) -> bool;

/// Every file under `root`, by its relative path.
fn walk(root: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let files = walkdir::WalkDir::new(root).into_iter().map(Result::unwrap).filter(|e| e.file_type().is_file());
    files.map(|e| (e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(e.path()).unwrap())).collect()
}

fn fill(root: &Path, files: &[(&str, usize, u64)]) {
    for (rel, size, seed) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Bytes nothing compresses, the same for the same seed.
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let body: Vec<u8> = (0..*size).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as u8 }).collect();
        std::fs::write(path, body).unwrap();
    }
}

/// A game whose DLC and language are parts, and an add-on moved to KDN that
/// replaces some of its files, all through kryo.to: listed with their
/// defaults, installed, parts changed, both updated and repaired, and the
/// add-on out again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a local kryo.to and the stand-in: scripts/kdn-site-tests.mjs"]
async fn parts_and_a_layered_addon_from_kryo_to() {
    let Some(spec) = std::env::var_os("KDN_SITE_E2E") else { return };
    let SiteJob { job, addons } = serde_json::from_str(&spec.to_string_lossy()).unwrap();
    let client = downloads::client_builder().build().unwrap();
    let (v1, v2, a1, a2) = (job.work.join("v1"), job.work.join("v2"), job.work.join("a1"), job.work.join("a2"));
    fill(&v1, &[("Game.exe", 3 << 20, 1), ("api.dll", 300_000, 2), ("data/a.pak", 2 << 20, 3), ("dlc/ost.pak", 700_000, 4), ("german/voice.pak", 600_000, 5)]);
    fill(&v2, &[("Game.exe", 3 << 20, 1), ("api.dll", 310_000, 12), ("data/a.pak", 2 << 20, 13), ("data/new.pak", 90_000, 16), ("dlc/ost.pak", 700_000, 4), ("german/voice.pak", 610_000, 15)]);
    fill(&a1, &[("api.dll", 200_000, 21), ("online/fix.dll", 100_000, 22)]);
    fill(&a2, &[("api.dll", 210_000, 23), ("online/fix2.dll", 100_000, 24)]);

    let mut to = Publisher { job: &job, client: client.clone(), index: Default::default() };
    to.publish(&v1, Some("1.0")).await;
    to.publish(&v2, Some("1.1")).await;
    to.move_addon(&addons[0], &a1).await;
    to.move_addon(&addons[1], &a2).await;

    // What the app reads: the parts and their defaults, and the add-ons.
    let listing: serde_json::Value = client.get(format!("{}/api/games/{}/downloads", job.site, job.slug)).send().await.unwrap().json().await.unwrap();
    let row = downloads::listed_build(&listing, Some("1.0")).unwrap();
    let told: Vec<_> = row["kdn"]["parts"].as_array().unwrap().iter().map(|p| (p["id"].as_str().unwrap(), p["name"].as_str().unwrap(), p["default"].as_bool().unwrap_or(false))).collect();
    assert_eq!(told, [("dlc:1001", "Soundtrack", true), ("lang:german", "German", false)]);
    let (m1, id1, line) = open_release(&job, &job.slug, Some("1.0")).await;
    let usual = parts_for(&m1, None, None, "english");
    assert_eq!(choices(&m1, &usual).iter().map(|c| (c.id.as_str(), c.ticked)).collect::<Vec<_>>(), [("dlc:1001", true), ("lang:german", false)]);

    let (dest, staging, over) = (job.work.join("Game"), job.work.join(".Game.installing"), job.work.join(".Game.9.installing"));
    let received = |line: &Line| line.counters.received.load(Ordering::SeqCst);
    let get = |m: Arc<Manifest>, id: String, to: PathBuf, files: Vec<u32>, local: LocalChunks, line: Line| async move {
        let install = begin(&m, &id, &to, files).await;
        install.fill_from(&local, None, &|_| {}).unwrap();
        fetch_missing(install.clone(), &line).await.unwrap();
        blocking(move || install.finish()).await.unwrap().unwrap();
        received(&line)
    };
    // As `run` puts a build over what is there, `list` being the game's add-ons.
    let game = |list: &[crate::addons::InstalledAddon]| LibraryGame { install_dir: dest.to_string_lossy().into_owned(), addons: list.to_vec(), ..Default::default() };
    let put = |work: (Vec<String>, Vec<crate::addons::InstalledAddon>)| {
        let theirs = addon_files(&game(&work.1), &dest, &dest);
        let removed = work.0.iter().filter(|p| !theirs.contains(&crate::release_files::key(p))).cloned().collect();
        let (_, over, list) = Swap { staging: staging.clone(), dest: dest.clone(), removed, gone: work.0, backup: None, addons: Some((dest.clone(), work.1)), mark: crate::put_in::Mark::none(), was: None }.run().unwrap();
        assert!(over.is_empty(), "written over: {over:?}");
        list
    };
    // The files of these folders, those the filter takes, and nothing else.
    let holds = |of: &[(&Path, Takes)]| {
        let mut want = std::collections::BTreeMap::new();
        of.iter().for_each(|(dir, take)| want.extend(walk(dir).into_iter().filter(|(rel, _)| take(rel))));
        let have = walk(&dest);
        assert_eq!(have.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>());
        assert!(have == want, "a file is not the one expected");
    };
    let (all, no_german, no_dlc): (Takes, Takes, Takes) = (|_| true, |p| !p.starts_with("german/"), |p| !p.starts_with("dlc/"));

    get(m1.clone(), id1.clone(), staging.clone(), m1.files_of(&usual), LocalChunks::default(), line).await;
    put((Vec::new(), Vec::new()));
    holds(&[(&v1, no_german)]);

    // German on, the DLC off: only those files.
    let german = vec!["lang:german".to_string()];
    let work = work_for_update(&m1, &usual, &m1, &dest, &german, &|_| false);
    let (_, _, line) = open_release(&job, &job.slug, Some("1.0")).await;
    let came = get(m1.clone(), id1.clone(), staging.clone(), work.files, work.local, line).await;
    assert!((590_000..620_000).contains(&came), "{came} bytes for German");
    put((work.removed, Vec::new()));
    holds(&[(&v1, no_dlc)]);

    // The add-on over it.
    let addon = |release: &str| {
        let release = release.to_string();
        let (job, listing, client) = (&job, &listing, client.clone());
        async move { open_listed(job, &job.slug, client, listing, listed_addon(listing, |l| l.release == release).expect("the moved add-on is listed on KDN")).await }
    };
    let (x1, x1_id, line) = addon(&addons[0]).await;
    get(x1.clone(), x1_id, over.clone(), x1.files_of(&[]), LocalChunks::default(), line).await;
    kryoto_depot::install::forget_progress(&over);
    let mut list = vec![crate::addons::put_in_for_test(&over, &dest, "Online", &[])];
    holds(&[(&v1, no_dlc), (&a1, all)]);

    // The game's update goes under it.
    let (m2, id2, line) = open_release(&job, &job.slug, Some("1.1")).await;
    let theirs = addon_files(&game(&list), &dest, &dest);
    let work = work_for_update(&m1, &german, &m2, &dest, &german, &|p| theirs.contains(&crate::release_files::key(p)));
    let came = get(m2.clone(), id2.clone(), staging.clone(), work.files, work.local, line).await;
    assert!(came < 3_300_000, "{came} bytes: Game.exe did not change");
    list = put((work.removed, list));
    holds(&[(&v2, no_dlc), (&a1, all)]);

    // The add-on's own update.
    let (x2, x2_id, line) = addon(&addons[1]).await;
    get(x2.clone(), x2_id.clone(), over.clone(), x2.files_of(&[]), LocalChunks::from_manifest(&x1, &dest), line).await;
    kryoto_depot::install::forget_progress(&over);
    list = vec![crate::addons::put_in_for_test(&over, &dest, "Online", &list)];
    holds(&[(&v2, no_dlc), (&a2, all)]);

    // Both damaged, each repaired from its own release.
    for rel in ["data/a.pak", "api.dll"] {
        let mut body = std::fs::read(dest.join(rel)).unwrap();
        body[70_000] ^= 1;
        std::fs::write(dest.join(rel), body).unwrap();
    }
    let none = std::collections::BTreeSet::new();
    let theirs = addon_files(&game(&list), &dest, &dest);
    let base: Vec<u32> = m2.files_of(&german).into_iter().filter(|&f| !theirs.contains(&crate::release_files::key(&m2.files[f as usize].path))).collect();
    let (_, _, base_line) = open_release(&job, &job.slug, Some("1.1")).await;
    let (_, _, addon_line) = addon(&addons[1]).await;
    for (m, id, files, line) in [(&m2, &id2, base, base_line), (&x2, &x2_id, addon_checks(&x2, &dest, &dest, &list[0], &[], &none), addon_line)] {
        let found = kryoto_depot::verify::check(m, &dest, &files, None, &|_| {}).unwrap();
        assert_eq!(found.damaged.len(), 1);
        let fix = Arc::new(Install::repair(m.clone(), id, &dest, &found.to_repair()).unwrap());
        fetch_missing(fix.clone(), &line).await.unwrap();
        fix.finish().unwrap();
        kryoto_depot::install::forget_progress(&dest);
    }
    holds(&[(&v2, no_dlc), (&a2, all)]);

    // Out again: the new build, with the parts that are ticked.
    crate::addons::remove_for_test(&dest, list.remove(0));
    holds(&[(&v2, no_dlc)]);
    eprintln!("parts and a layered add-on through {}: every file as published, at every step", job.site);
}

/// kryo.to's own refusal while KDN is for supporters, as the row shows it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a local kryo.to and the stand-in: scripts/kdn-site-tests.mjs"]
async fn supporters_only_from_kryo_to() {
    let Some(spec) = std::env::var_os("KDN_SITE_E2E") else { return };
    let SiteJob { job, .. } = serde_json::from_str(&spec.to_string_lossy()).unwrap();
    let client = downloads::client_builder().build().unwrap();
    let listing: serde_json::Value = client.get(format!("{}/api/games/{}/downloads", job.site, job.slug)).send().await.unwrap().json().await.unwrap();
    let (status, body) = ask_kdn(&job, &job.slug, &client, &listed_in(&listing, None).unwrap().release).await;
    assert_eq!(status.as_u16(), 403, "{body}");
    let locked = downloads::Locked::of(&body).expect("supporters only");
    assert!(locked.message.starts_with("KDN is open to supporters only"), "{body}");
    assert_eq!(locked.learn_more.as_deref(), Some("/faq#kdn"));
}
