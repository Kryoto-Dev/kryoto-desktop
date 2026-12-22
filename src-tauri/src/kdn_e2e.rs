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

use super::*;

#[derive(Deserialize)]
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

async fn install_and_check(job: Job) {
    assert!(job.site.contains("localhost") || job.site.contains("127.0.0.1"), "local sites only");
    let client = downloads::client_builder().build().unwrap();

    // What the app reads first: the public listing, which names the build only.
    let listing: serde_json::Value = client.get(format!("{}/api/games/{}/downloads", job.site, job.slug)).send().await.unwrap().json().await.unwrap();
    let listed = listed_in(&listing, job.version.as_deref()).unwrap_or_else(|| panic!("no KDN release listed: {listing:#}"));
    assert!(listing.to_string().find("gameKey").is_none(), "the public listing must not carry the game's key");

    // Then access, as `phone::kdn_access` asks for it: a proof of work when
    // kryo.to wants one, as for a download link.
    const INSTALL: &str = "kdn-e2e-install-0001";
    let ask = |proof: Option<String>| {
        let mut req = client
            .post(format!("{}/api/games/{}/kdn", job.site, job.slug))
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
    let m = Arc::new(m);
    let (dest, staging) = (job.work.join("Game"), job.work.join(".Game.installing"));
    let files = m.files_of(&[]);
    let (mm, s, mid) = (m.clone(), staging.clone(), id.clone());
    let install = blocking(move || start_or_resume(mm, &mid, &s, files, |_| Ok(()))).await.unwrap().unwrap();
    let line = Line {
        client,
        store: kdn.store.clone(),
        token: kdn.token.clone(),
        connections: 8,
        limiter: Arc::new(Limiter::new(0)),
        stop: Arc::new(AtomicU8::new(RUN)),
        counters: Arc::default(),
    };
    let install = Arc::new(install);
    fetch_missing(install.clone(), &line).await.unwrap();
    blocking(move || install.finish()).await.unwrap().unwrap();
    let swap = Swap { staging, dest: dest.clone(), removed: Vec::new(), backup: None, addons: None };
    blocking(move || swap.run()).await.unwrap().unwrap();

    // Every file, byte for byte.
    let mut bytes_checked = 0u64;
    for f in &m.files {
        let path = dest.join(&f.path);
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(data.len() as u64, f.size, "{}", f.path);
        assert_eq!(hex::encode(ring::digest::digest(&ring::digest::SHA256, &data).as_ref()), f.sha256, "{}", f.path);
        bytes_checked += f.size;
    }
    eprintln!("{}: {} files, {} bytes, every one as the manifest says", job.slug, m.files.len(), bytes_checked);
}
