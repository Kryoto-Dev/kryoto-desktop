//! Updates when GitHub is out of reach.
//!
//! The updater asks GitHub (`plugins.updater` in tauri.conf.json) with its own
//! client, which has neither of this app's ways past a network that filters:
//! no public-resolver lookup when the network's DNS will not answer (players
//! fixed "can't update" by changing their DNS) and no Encrypted Client Hello.
//! When that check or its download fails, the shell asks here: the same
//! updater, pointed at kryo.to's copy of the release's manifest
//! (`/api/desktop/update/latest.json`, which relays the release's own files),
//! with kryo.to looked up the way every client here looks it up (net.rs
//! `lookup`) and its name hidden where that works (net.rs `ech_for`). The
//! signatures are the release's and are checked against the key built into
//! this app, as for GitHub's copy: nothing about verification changes.
//!
//! The update it finds goes into the same resource table the updater plugin's
//! own `check` uses, so the shell installs it with the plugin's own
//! `downloadAndInstall` (src/lib/updates.ts).
//!
//! When kryo.to does not answer either, the same command asks the nodes
//! (nodes/update.rs): the directory's catalog root lists the release and its
//! signature, checked against the same built-in key.

use std::time::Duration;

use serde::Serialize;
use tauri::{Manager, ResourceId, Webview};
use tauri_plugin_updater::UpdaterExt;

/// What the updater plugin's `check` answers, so `new Update(...)` in the shell takes it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    rid: ResourceId,
    current_version: String,
    version: String,
    date: Option<String>,
    body: Option<String>,
    raw_json: serde_json::Value,
}

/// Who is asking. The plugin's own client calls itself "tauri-plugin-updater/…",
/// a name kryo.to does not know: the Preview's gate refused both the check and
/// the download with 403, so the Preview never updated this way (2026-12-06).
/// The header stays on the update the check finds, so its download says it too.
const USER_AGENT: &str = concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION"));

fn as_this_app(builder: tauri_plugin_updater::UpdaterBuilder) -> Result<tauri_plugin_updater::UpdaterBuilder, String> {
    builder.header("User-Agent", USER_AGENT).map_err(|e| e.to_string())
}

/// kryo.to's copy of this channel's manifest.
fn mirror_url(endpoint: &str, preview: bool) -> String {
    format!("{}/api/desktop/update/latest.json{}", endpoint.trim_end_matches('/'), if preview { "?channel=preview" } else { "" })
}

/// Check for an update through kryo.to. The shell's own view only.
#[tauri::command]
pub async fn update_check_mirror(webview: Webview) -> Result<Option<Found>, String> {
    if webview.label() != "main" {
        return Err("Only the app itself checks for updates.".into());
    }
    let endpoint = crate::settings::catalog_endpoint(&crate::settings::load(webview.app_handle()));
    let url = mirror_url(&endpoint, crate::channel::PREVIEW);
    let parsed = url::Url::parse(&url).map_err(|e| e.to_string())?;
    let host = parsed.host_str().unwrap_or_default().to_string();
    let addrs = crate::net::lookup(&host, parsed.port_or_known_default().unwrap_or(443)).await;
    let ech = crate::net::ech_for(&url);
    let check = |target: Option<&str>| {
        let (host, addrs, ech) = (host.clone(), addrs.clone(), ech.clone());
        let mut builder = webview.updater_builder();
        if let Some(target) = target {
            builder = builder.target(target);
        }
        let updater = builder
            .endpoints(vec![parsed.clone()])
            .map_err(|e| e.to_string())
            .and_then(as_this_app)
            .and_then(|b| {
                b.configure_client(move |builder| {
                    let builder = if addrs.is_empty() { builder } else { builder.resolve_to_addrs(&host, &addrs) };
                    match &ech {
                        Some(config) => builder.tls_backend_preconfigured((**config).clone()),
                        None => builder,
                    }
                })
                .build()
                .map_err(|e| e.to_string())
            });
        async move {
            tokio::time::timeout(Duration::from_secs(25), updater?.check())
                .await
                .map_err(|_| "kryo.to did not answer the update check in time.".to_string())?
                .map_err(|e| e.to_string())
        }
    };
    let update = match check(None).await {
        // A release from before the two AppImages: the usual one (update_target.rs).
        Err(e) if crate::update_target::newer_key_missing(&e) => check(Some(crate::update_target::USUAL_KEY)).await,
        other => other,
    };
    let update = match update {
        Ok(Some(update)) => {
            crate::logging::info("update", &format!("found {} through kryo.to (GitHub could not be reached)", update.version));
            update
        }
        Ok(None) => return Ok(None),
        // kryo.to did not answer either: the nodes' copy, when the directory lists a newer one.
        Err(e) => match crate::nodes::update::check(&webview).await {
            Ok(Some(update)) => update,
            Ok(None) => return Err(e),
            Err(nodes) => {
                crate::logging::info("update", &format!("Kryoto Nodes: {nodes}"));
                return Err(e);
            }
        },
    };
    Ok(Some(Found {
        current_version: update.current_version.clone(),
        version: update.version.clone(),
        date: update.raw_json["pub_date"].as_str().map(String::from),
        body: update.body.clone(),
        raw_json: update.raw_json.clone(),
        rid: webview.resources_table().add(update),
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn asks_kryotos_copy_of_its_own_channel() {
        assert_eq!(super::mirror_url("https://kryo.to/", false), "https://kryo.to/api/desktop/update/latest.json");
        assert_eq!(super::mirror_url("https://preview.kryo.to", true), "https://preview.kryo.to/api/desktop/update/latest.json?channel=preview");
    }

    /// The check reaches the server as this app, not as the plugin's client.
    #[test]
    fn the_check_says_it_is_kryoto_desktop() {
        use std::io::{Read, Write};
        use tauri_plugin_updater::UpdaterExt;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/desktop/update/latest.json?channel=preview", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let n = socket.read(&mut buf).unwrap();
            socket.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase()
        });
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().plugins.0.insert("updater".into(), serde_json::json!({ "pubkey": "unused" }));
        let app = tauri::test::mock_builder().plugin(tauri_plugin_updater::Builder::new().build()).build(context).unwrap();
        let updater = super::as_this_app(app.updater_builder().endpoints(vec![url.parse().unwrap()]).unwrap()).unwrap().build().unwrap();
        let found = tauri::async_runtime::block_on(updater.check()).unwrap();
        assert!(found.is_none());
        let request = server.join().unwrap();
        let ua: Vec<&str> = request.lines().filter(|l| l.starts_with("user-agent:")).collect();
        assert_eq!(ua, vec![format!("user-agent: kryotodesktop/{}", env!("CARGO_PKG_VERSION")).as_str()], "{request}");
    }
}
