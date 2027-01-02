//! Kryoto Desktop's own updates from the nodes (CONTRACT.md 20, 21), for
//! when neither GitHub nor kryo.to answers the update check.
//!
//! The newest directory's catalog root lists `apps.desktop.<platform>`: a
//! version, the Tauri updater's own signature and an `app/<sha>` object every
//! node keeps. That is handed to the **existing** updater plugin unchanged: a
//! small server on this PC's loopback answers it with a `latest.json` and the
//! file, which it fetches from the nodes (pinned TLS, checked by SHA-256)
//! only when the updater downloads it. The updater checks the signature
//! against the key built into this app as always; a file that fails it is
//! never installed, whoever served it. Only a version newer than this one.
//!
//! The updater takes only https addresses, so the loopback server speaks TLS
//! with a certificate made at start for this one check, and the updater's
//! client is pinned to it (nodes/tls.rs) and sent to 127.0.0.1 for its made-up
//! host name.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kryoto_depot::nodes::{AppRelease, CatalogRoot};
use tauri::{Runtime, Webview};

/// The made-up host the updater is pointed at; `.invalid` never resolves.
const HOST: &str = "update.nodes.kryoto.invalid";
/// The loopback server stops after this, used or not.
const SERVES_FOR: Duration = Duration::from_secs(30 * 60);
/// Loopback answers at once; more than this is a local flood.
const MAX_ANSWERS: usize = 8;

/* ── a certificate for the loopback hop ─────────────────────── */

fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    match body.len() {
        n @ 0..=127 => out.push(n as u8),
        n @ 128..=255 => out.extend_from_slice(&[0x81, n as u8]),
        n => out.extend_from_slice(&[0x82, (n >> 8) as u8, n as u8]),
    }
    out.extend_from_slice(body);
    out
}

/// A self-signed Ed25519 certificate and its PKCS#8 key, from a fresh seed.
fn self_signed(seed: &[u8; 32]) -> Result<(Vec<u8>, Vec<u8>), String> {
    use ring::signature::{Ed25519KeyPair, KeyPair};
    let pair = Ed25519KeyPair::from_seed_unchecked(seed).map_err(|e| e.to_string())?;
    let ed25519 = tlv(0x30, &tlv(0x06, &[0x2b, 0x65, 0x70]));
    let name = tlv(0x30, &tlv(0x31, &tlv(0x30, &[tlv(0x06, &[0x55, 0x04, 0x03]), tlv(0x0c, b"kryoto-update")].concat())));
    let validity = tlv(0x30, &[tlv(0x17, b"250101000000Z"), tlv(0x17, b"491231235959Z")].concat());
    let spki = tlv(0x30, &[ed25519.clone(), tlv(0x03, &[&[0u8][..], pair.public_key().as_ref()].concat())].concat());
    let tbs = tlv(0x30, &[tlv(0xa0, &tlv(0x02, &[2])), tlv(0x02, &[1]), ed25519.clone(), name.clone(), validity, name, spki].concat());
    let sig = pair.sign(&tbs);
    let cert = tlv(0x30, &[tbs, ed25519, tlv(0x03, &[&[0u8][..], sig.as_ref()].concat())].concat());
    let pkcs8 = [&hex::decode("302e020100300506032b657004220420").unwrap_or_default()[..], seed].concat();
    Ok((cert, pkcs8))
}

/* ── what the updater is told ───────────────────────────────── */

/// The newest Desktop release the root lists, when it is newer than `current`:
/// its version and each platform's entry (with a signature) at that version.
fn newest<'a>(root: &'a CatalogRoot, current: &str) -> Option<(semver::Version, BTreeMap<&'a str, &'a AppRelease>)> {
    let current = semver::Version::parse(current).ok()?;
    let platforms = root.apps.get("desktop")?;
    let usable = |p: &str| root.app_release("desktop", p).filter(|r| !r.signature.trim().is_empty());
    let newest = platforms.keys().filter_map(|p| usable(p)).filter_map(|r| semver::Version::parse(r.version.trim()).ok()).max()?;
    if newest <= current {
        return None;
    }
    let at: BTreeMap<&str, &AppRelease> = platforms.keys().filter_map(|p| Some((p.as_str(), usable(p)?))).filter(|(_, r)| semver::Version::parse(r.version.trim()).ok().as_ref() == Some(&newest)).collect();
    Some((newest, at))
}

/// `latest.json` as the updater reads it, every file at the loopback server.
fn manifest(version: &semver::Version, at: &BTreeMap<&str, &AppRelease>, port: u16) -> serde_json::Value {
    let any = at.values().next();
    let platforms: serde_json::Map<String, serde_json::Value> =
        at.iter().map(|(p, r)| (p.to_string(), serde_json::json!({ "signature": r.signature, "url": format!("https://{HOST}:{port}/file/{p}") }))).collect();
    serde_json::json!({
        "version": version.to_string(),
        "notes": any.map(|r| r.notes.clone()).unwrap_or_default(),
        "pub_date": any.map(|r| r.pub_date.clone()).filter(|d| !d.is_empty()),
        "platforms": platforms,
    })
}

/* ── the loopback server ────────────────────────────────────── */

/// Gives a platform's file (from the nodes, checked by its hash).
type Source = Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;

/// Serve `latest.json` and `/file/<platform>` over TLS on 127.0.0.1 until
/// [`SERVES_FOR`] has passed. Its port and its certificate's SPKI SHA-256.
fn serve(latest: impl FnOnce(u16) -> serde_json::Value, files: Source) -> Result<(u16, [u8; 32]), String> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
    let (cert, key) = self_signed(&seed)?;
    let spki = super::tls::spki_sha256(&rustls::pki_types::CertificateDer::from(cert.clone())).ok_or("the loopback certificate does not read")?;
    let config = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(vec![rustls::pki_types::CertificateDer::from(cert)], rustls::pki_types::PrivateKeyDer::Pkcs8(key.into()))
            .map_err(|e| e.to_string())?,
    );
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let latest = Arc::new(serde_json::to_vec(&latest(port)).map_err(|e| e.to_string())?);
    let cache: Arc<Mutex<HashMap<String, PathBuf>>> = Arc::default();
    let cache_dir = std::env::temp_dir().join("kryoto-nodes-update").join(format!("{}-{port}", std::process::id()));
    let live = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        let started = Instant::now();
        while started.elapsed() < SERVES_FOR && !crate::system::EXITING.load(std::sync::atomic::Ordering::SeqCst) {
            match listener.accept() {
                Ok((socket, from)) if from.ip().is_loopback() => {
                    if live.load(Ordering::SeqCst) >= MAX_ANSWERS {
                        continue;
                    }
                    live.fetch_add(1, Ordering::SeqCst);
                    let (config, latest, files, cache, cache_dir, live) = (config.clone(), latest.clone(), files.clone(), cache.clone(), cache_dir.clone(), live.clone());
                    std::thread::spawn(move || {
                        answer(socket, config, &latest, &files, &cache, &cache_dir);
                        live.fetch_sub(1, Ordering::SeqCst);
                    });
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        for path in cache.lock().unwrap_or_else(|p| p.into_inner()).values() {
            let _ = std::fs::remove_file(path);
        }
        let _ = std::fs::remove_dir(&cache_dir);
    });
    Ok((port, spki))
}

fn cache_name(platform: &str) -> Option<&str> {
    if platform.is_empty() || platform.contains(['/', '\\', ':']) || platform.contains("..") {
        None
    } else {
        Some(platform)
    }
}

fn cached_file(platform: &str, files: &Source, cache: &Mutex<HashMap<String, PathBuf>>, cache_dir: &std::path::Path) -> Result<PathBuf, String> {
    let name = cache_name(platform).ok_or("no such platform")?;
    if let Some(path) = cache.lock().unwrap_or_else(|p| p.into_inner()).get(name).cloned() {
        if path.is_file() {
            return Ok(path);
        }
    }
    let bytes = files(name)?;
    std::fs::create_dir_all(cache_dir).map_err(|e| e.to_string())?;
    let path = cache_dir.join(name);
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    cache.lock().unwrap_or_else(|p| p.into_inner()).insert(name.to_string(), path.clone());
    Ok(path)
}

fn answer(socket: TcpStream, config: Arc<rustls::ServerConfig>, latest: &[u8], files: &Source, cache: &Mutex<HashMap<String, PathBuf>>, cache_dir: &std::path::Path) {
    let _ = socket.set_nonblocking(false);
    let _ = socket.set_read_timeout(Some(Duration::from_secs(30)));
    let Ok(conn) = rustls::ServerConnection::new(config) else { return };
    let mut tls = rustls::StreamOwned::new(conn, socket);
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 16 << 10 || tls.read(&mut byte).unwrap_or(0) == 0 {
            return;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head);
    let path = head.split(' ').nth(1).unwrap_or("").split('?').next().unwrap_or("").to_string();
    let say = |status: &str, kind: &str, body: &[u8]| {
        let mut out = format!("HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()).into_bytes();
        out.extend_from_slice(body);
        out
    };
    if path == "/latest.json" {
        let _ = tls.write_all(&say("200 OK", "application/json", latest));
    } else if let Some(platform) = path.strip_prefix("/file/") {
        match cached_file(platform, files, cache, cache_dir) {
            Ok(file) => {
                let Ok(meta) = std::fs::metadata(&file) else { return };
                let header = format!("HTTP/1.1 200 OK\r\ncontent-type: application/octet-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", meta.len());
                if tls.write_all(header.as_bytes()).is_ok() {
                    if let Ok(mut input) = std::fs::File::open(&file) {
                        let _ = std::io::copy(&mut input, &mut tls);
                    }
                }
            }
            Err(e) => {
                crate::logging::info("update", &format!("the update from Kryoto Nodes: {e}"));
                let _ = tls.write_all(&say("502 Bad Gateway", "text/plain", b""));
            }
        }
    } else {
        let _ = tls.write_all(&say("404 Not Found", "text/plain", b""));
    }
    let _ = tls.flush();
    tls.conn.send_close_notify();
    let _ = tls.flush();
}

/// An updater pointed at the loopback server, pinned to it.
fn updater_for(mut builder: tauri_plugin_updater::UpdaterBuilder, port: u16, spki: [u8; 32], target: Option<&str>) -> Result<tauri_plugin_updater::Updater, String> {
    let url: url::Url = format!("https://{HOST}:{port}/latest.json").parse().map_err(|e: url::ParseError| e.to_string())?;
    if let Some(t) = target {
        builder = builder.target(t);
    }
    builder
        .endpoints(vec![url])
        .map_err(|e| e.to_string())?
        .configure_client(move |b| b.resolve_to_addrs(HOST, &[SocketAddr::from(([127, 0, 0, 1], port))]).tls_backend_preconfigured(super::tls::pinned_config(spki)).no_proxy())
        .build()
        .map_err(|e| e.to_string())
}

/// The update from the nodes, when the newest directory lists a newer
/// Desktop for this platform. Preview builds update from the Preview only.
pub async fn check<R: Runtime>(webview: &Webview<R>) -> Result<Option<tauri_plugin_updater::Update>, String> {
    let app = tauri::Manager::app_handle(webview).clone();
    if crate::channel::PREVIEW || !super::enabled(&app) {
        return Ok(None);
    }
    let Some(root) = super::directory::current().and_then(|h| h.checked.catalog.clone()) else { return Ok(None) };
    let Some((version, at)) = newest(&root, &app.package_info().version.to_string()) else { return Ok(None) };
    let objects: HashMap<String, String> = at.iter().map(|(p, r)| (p.to_string(), r.object.clone())).collect();
    let files: Source = {
        let app = app.clone();
        Arc::new(move |platform: &str| {
            let key = objects.get(platform).ok_or("no such platform")?.clone();
            tauri::async_runtime::block_on(super::mirror::app_file(&app, &key))
        })
    };
    let (port, spki) = serve(|port| manifest(&version, &at, port), files)?;
    let check = |target: Option<&'static str>| {
        let updater = updater_for(tauri_plugin_updater::UpdaterExt::updater_builder(webview), port, spki, target);
        async move {
            tokio::time::timeout(Duration::from_secs(25), updater?.check()).await.map_err(|_| "the nodes' update did not answer in time".to_string())?.map_err(|e| e.to_string())
        }
    };
    let found = match check(None).await {
        Err(e) if crate::update_target::newer_key_missing(&e) => check(Some(crate::update_target::USUAL_KEY)).await?,
        other => other?,
    };
    if let Some(u) = &found {
        crate::logging::info("update", &format!("found {} on Kryoto Nodes (GitHub and kryo.to could not be reached)", u.version));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(apps: serde_json::Value) -> CatalogRoot {
        serde_json::from_value(serde_json::json!({"t": "catalog-root", "v": 1, "seq": 1, "issued": 1, "index": format!("catalog/{}", "a".repeat(64)), "images": 0, "apps": apps})).unwrap()
    }

    fn rel(version: &str, sig: &str) -> serde_json::Value {
        serde_json::json!({"version": version, "object": format!("app/{}", "b".repeat(64)), "size": 3, "signature": sig})
    }

    #[test]
    fn only_a_newer_signed_desktop_is_offered() {
        let r = root(serde_json::json!({"desktop": {"windows-x86_64": rel("0.9.0", "s1"), "linux-x86_64-appimage": rel("0.9.0", "s2"), "linux-x86_64-deb": rel("0.8.0", "s3"), "darwin-aarch64": rel("1.0.0", "")}, "node": {"windows-x86_64": rel("5.0.0", "s")}}));
        let (v, at) = newest(&r, "0.4.3").unwrap();
        // The unsigned 1.0.0 is not taken; the 0.8.0 is not at the newest version.
        assert_eq!(v.to_string(), "0.9.0");
        assert_eq!(at.keys().copied().collect::<Vec<_>>(), vec!["linux-x86_64-appimage", "windows-x86_64"]);
        assert!(newest(&r, "0.9.0").is_none());
        assert!(newest(&r, "1.2.0").is_none());
        let m = manifest(&v, &at, 4242);
        assert_eq!(m["platforms"]["windows-x86_64"]["url"], format!("https://{HOST}:4242/file/windows-x86_64"));
        assert_eq!(m["platforms"]["windows-x86_64"]["signature"], "s1");
    }

    /// The loopback server answers a pinned client at the made-up host, and a
    /// client pinned to another key is refused.
    #[test]
    fn the_loopback_hop_is_pinned() {
        let served = Arc::new(Mutex::new(0));
        let count = served.clone();
        let files: Source = Arc::new(move |p: &str| {
            *count.lock().unwrap() += 1;
            Ok(format!("file for {p}").into_bytes())
        });
        let (port, spki) = serve(|port| serde_json::json!({"version": "9.9.9", "port": port}), files).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let get = |pin: [u8; 32], path: &str| {
            let client = reqwest::Client::builder().resolve_to_addrs(HOST, &[SocketAddr::from(([127, 0, 0, 1], port))]).use_preconfigured_tls(super::super::tls::pinned_config(pin)).no_proxy().build().unwrap();
            let url = format!("https://{HOST}:{port}{path}");
            rt.block_on(async move { client.get(url).send().await?.bytes().await })
        };
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&get(spki, "/latest.json").unwrap()).unwrap()["version"], "9.9.9");
        assert_eq!(&get(spki, "/file/windows-x86_64").unwrap()[..], b"file for windows-x86_64");
        // Asked once, then from memory.
        assert_eq!(&get(spki, "/file/windows-x86_64").unwrap()[..], b"file for windows-x86_64");
        assert_eq!(*served.lock().unwrap(), 1);
        assert!(get([7; 32], "/latest.json").is_err());
    }

    /// The updater plugin itself finds the nodes' release through the
    /// loopback hop, downloads the file through the same pinned client, and
    /// refuses a file whose signature is not the app's key.
    #[test]
    fn the_updater_downloads_through_the_hop_and_checks_the_signature() {
        use tauri_plugin_updater::UpdaterExt;
        let r = root(serde_json::json!({"desktop": {"windows-x86_64": rel("99.0.0", "not a minisign signature"), "linux-x86_64": rel("99.0.0", "not a minisign signature"), "darwin-aarch64": rel("99.0.0", "not a minisign signature"), "darwin-x86_64": rel("99.0.0", "not a minisign signature")}}));
        let (version, at) = newest(&r, env!("CARGO_PKG_VERSION")).unwrap();
        let fetched = Arc::new(Mutex::new(0));
        let count = fetched.clone();
        let files: Source = Arc::new(move |_: &str| {
            *count.lock().unwrap() += 1;
            Ok(b"an update".to_vec())
        });
        let (port, spki) = serve(|port| manifest(&version, &at, port), files).unwrap();
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        // The app's own key, as in tauri.conf.json.
        context.config_mut().plugins.0.insert("updater".into(), serde_json::json!({ "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEVCNzZGNEI2NkM4Nzk0M0MKUldROGxJZHN0dlIyNitpeEtnWmRzNnY4R0txVm1HNkxoUmtucVd3NXFPc0pOcTNRL0VLbEdYcjcK" }));
        let app = tauri::test::mock_builder().plugin(tauri_plugin_updater::Builder::new().build()).build(context).unwrap();
        let updater = updater_for(app.updater_builder(), port, spki, None).unwrap();
        let update = tauri::async_runtime::block_on(updater.check()).unwrap().expect("the nodes' newer release is found");
        assert_eq!(update.version, "99.0.0");
        let got = tauri::async_runtime::block_on(update.download(|_, _| {}, || {}));
        assert!(got.is_err(), "a file not signed by the app's key is never handed over");
        assert_eq!(*fetched.lock().unwrap(), 1, "the file came through the hop");
    }
}
