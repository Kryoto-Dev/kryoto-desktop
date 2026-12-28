//! The directory: the signed list of Kryoto Nodes and of where kryo.to and the
//! catalog are (NODES-SPEC.md, "Directory"). Fetched, newest valid one wins:
//! 1. kryo.to `GET /api/nodes/directory`;
//! 2. the directory Worker on a spare domain (Settings' address, then
//!    [`DIRECTORY_HOSTS`] and the `hosts` the last directory named) `GET /directory`;
//! 3. any known node's `GET /directory`;
//! 4. the copy built into this release (`resources/nodes-directory.json`).
//!
//! Everything in it is signed, so who serves it does not matter. The newest
//! one is kept on disk (`nodes/directory.json`); one past its `expires` is
//! still used, marked stale, while nothing newer can be had.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use kryoto_depot::nodes::{CheckedDirectory, SignedDirectory};
use tauri::{AppHandle, Manager, Runtime};

/// The directory Worker's addresses. Empty until the owner names the spare
/// domain (NODES-SPEC.md); a directory's own `hosts` are used as well.
pub const DIRECTORY_HOSTS: &[&str] = &[];

/// The copy built into this release: `null` until the owner's root key exists.
const BUILT_IN: &str = include_str!("../../resources/nodes-directory.json");

/// The biggest directory read.
const MAX_BYTES: usize = 8 << 20;
/// Nodes asked for their directory when nothing else answers.
const NODES_ASKED: usize = 4;

/// The directory in use.
pub struct Held {
    pub checked: CheckedDirectory,
    /// Where it came from: `kryo.to`, a host, a node, `kept` or `built in`.
    pub from: String,
}

impl Held {
    /// Past its `expires` now.
    pub fn stale(&self) -> bool {
        super::now() > self.checked.directory.expires
    }
}

static HELD: RwLock<Option<Arc<Held>>> = RwLock::new(None);

#[cfg(test)]
thread_local! {
    /// A directory for this test thread only, in place of the one held.
    pub static TEST_HELD: std::cell::RefCell<Option<Arc<Held>>> = const { std::cell::RefCell::new(None) };
}

pub fn current() -> Option<Arc<Held>> {
    #[cfg(test)]
    if let Some(h) = TEST_HELD.with(|t| t.borrow().clone()) {
        return Some(h);
    }
    HELD.read().unwrap_or_else(|p| p.into_inner()).clone()
}

fn path<R: Runtime>(app: &AppHandle<R>) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("nodes").join("directory.json"))
}

/// Take `signed` when it checks out and is newer than the one held. Whether it was taken.
pub fn offer<R: Runtime>(app: &AppHandle<R>, signed: SignedDirectory, from: &str) -> bool {
    let checked = match signed.check(&super::roots(), super::now()) {
        Ok(c) => c,
        Err(e) => {
            crate::logging::warn("nodes", &format!("a directory from {from} was refused: {e}"));
            return false;
        }
    };
    for (node, why) in checked.refused.iter().take(5) {
        crate::logging::info("nodes", &format!("node {} left out: {why}", node.get(..12).unwrap_or(node)));
    }
    let mut held = HELD.write().unwrap_or_else(|p| p.into_inner());
    if held.as_ref().is_some_and(|h| h.checked.directory.seq >= checked.directory.seq) {
        return false;
    }
    crate::logging::info("nodes", &format!("directory {} from {from}: {} nodes{}", checked.directory.seq, checked.nodes.len(), if checked.stale { " (stale)" } else { "" }));
    let keep = from != "kept" && from != "built in";
    *held = Some(Arc::new(Held { checked, from: from.to_string() }));
    drop(held);
    if keep {
        if let (Some(path), Ok(text)) = (path(app), serde_json::to_string(&signed)) {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path)).is_err() {
                crate::logging::warn("nodes", "the directory could not be kept on disk");
            }
        }
    }
    true
}

/// The kept copy and the built-in one, whichever is newer. At start, before any fetch.
pub fn load_kept<R: Runtime>(app: &AppHandle<R>) {
    if let Some(signed) = path(app).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<SignedDirectory>(&t).ok()) {
        offer(app, signed, "kept");
    }
    if let Ok(Some(signed)) = serde_json::from_str::<Option<SignedDirectory>>(BUILT_IN) {
        offer(app, signed, "built in");
    }
}

/// A body of at most `MAX_BYTES`, as a directory.
async fn read_directory(res: reqwest::Response) -> Result<SignedDirectory, String> {
    if !res.status().is_success() {
        return Err(format!("answered {}", res.status().as_u16()));
    }
    if res.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return Err("too big".into());
    }
    let mut res = res;
    let mut out = Vec::new();
    while let Some(piece) = res.chunk().await.map_err(|e| crate::logging::why(&e))? {
        out.extend_from_slice(&piece);
        if out.len() > MAX_BYTES {
            return Err("too big".into());
        }
    }
    serde_json::from_slice(&out).map_err(|_| "not a directory".to_string())
}

/// Ask every place in order; stop at kryo.to when it answers. Whether a newer one was taken.
pub async fn refresh<R: Runtime>(app: &AppHandle<R>) -> bool {
    if super::roots().is_empty() {
        return false;
    }
    let settings = crate::settings::load(app);
    let endpoint = crate::settings::catalog_endpoint(&settings);
    let url = format!("{endpoint}/api/nodes/directory");
    let site = crate::net::kryoto_tls(&url, crate::net::builder()).timeout(Duration::from_secs(20)).build();
    if let Ok(client) = site {
        match client.get(&url).send().await.map_err(|e| crate::logging::why(&e)) {
            Ok(res) => match read_directory(res).await {
                Ok(signed) => return offer(app, signed, "kryo.to"),
                Err(e) => crate::logging::info("nodes", &format!("kryo.to's directory: {e}")),
            },
            Err(e) => crate::logging::info("nodes", &format!("kryo.to's directory: {e}")),
        }
    }
    // kryo.to did not answer: the Worker's hosts and the nodes, side by side.
    let mut hosts: Vec<String> = Some(settings.nodes_directory_url.trim().trim_end_matches('/').to_string()).filter(|u| u.starts_with("https://") || (cfg!(debug_assertions) && !u.is_empty())).into_iter().collect();
    hosts.extend(DIRECTORY_HOSTS.iter().map(|h| h.to_string()));
    let held = current();
    if let Some(h) = &held {
        hosts.extend(h.checked.directory.hosts.iter().filter(|u| u.starts_with("https://")).cloned());
    }
    let mut seen = std::collections::HashSet::new();
    hosts.retain(|h| seen.insert(h.trim_end_matches('/').to_string()));
    let mut asks = tokio::task::JoinSet::new();
    for host in hosts {
        asks.spawn(async move {
            let client = crate::net::builder().timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
            let res = client.get(format!("{}/directory", host.trim_end_matches('/'))).send().await.map_err(|e| crate::logging::why(&e))?;
            read_directory(res).await.map(|d| (d, "a directory host".to_string()))
        });
    }
    if let Some(h) = &held {
        for node in h.checked.nodes.iter().take(NODES_ASKED) {
            let (url, pin) = (node.url.clone(), node.spki());
            asks.spawn(async move {
                let client = super::tls::client_for(pin.ok_or("no pin")?)?;
                let res = tokio::time::timeout(Duration::from_secs(20), client.get(format!("{url}/directory")).send())
                    .await
                    .map_err(|_| "no answer".to_string())?
                    .map_err(|e| crate::logging::why(&e))?;
                read_directory(res).await.map(|d| (d, "a node".to_string()))
            });
        }
    }
    let mut took = false;
    while let Some(done) = asks.join_next().await {
        if let Ok(Ok((signed, from))) = done {
            took |= offer(app, signed, &from);
        }
    }
    took
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_built_in_copy_reads() {
        assert!(serde_json::from_str::<Option<kryoto_depot::nodes::SignedDirectory>>(super::BUILT_IN).is_ok());
    }
}
