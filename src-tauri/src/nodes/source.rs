//! Kryoto Nodes as a source for KDN downloads, beside Mocha.
//!
//! For each object the placement (`kryoto_depot::nodes::holders`) names the
//! nodes that hold it; they are tried first, best first. A node that answers
//! 404 or fails is passed over for that object and the next holder is tried;
//! when none is left, the object comes from Mocha through kryo.to's signed
//! links as before. Every chunk is still opened and checked against its id
//! (kdn.rs `fetch_one`): a node that sends one damaged chunk is dropped for
//! the rest of this run and reported to kryo.to.
//!
//! Each node gets at most [`PER_NODE`] requests at once from this PC, over a
//! client pinned to its certificate's TLS key (tls.rs).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use kryoto_depot::nodes::NodeCert;
use tauri::{AppHandle, Runtime};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::directory::Held;

/// Requests to one node at once from this PC.
pub const PER_NODE: usize = 4;
/// Failures (not 404) before a node is passed over for the rest of the run.
const FAILURES_TO_DROP: u32 = 3;

struct Conn {
    client: reqwest::Client,
    gate: Arc<Semaphore>,
}

/// Clients by node, kept for the run (one TLS session pool each).
static CONNS: Mutex<Option<HashMap<String, Arc<Conn>>>> = Mutex::new(None);
/// Nodes dropped for this run, and why.
static DROPPED: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
/// Failures by node this run.
static FAILURES: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);

fn conn(node: &NodeCert) -> Option<Arc<Conn>> {
    let mut all = CONNS.lock().unwrap_or_else(|p| p.into_inner());
    let all = all.get_or_insert_with(HashMap::new);
    let id = format!("{}|{}|{}", node.node, node.url, node.tls_spki_sha256);
    if let Some(c) = all.get(&id) {
        return Some(c.clone());
    }
    let client = super::tls::client_for(node.spki()?).ok()?;
    let c = Arc::new(Conn { client, gate: Arc::new(Semaphore::new(PER_NODE)) });
    all.insert(id, c.clone());
    Some(c)
}

pub fn is_dropped(node: &str) -> bool {
    DROPPED.lock().unwrap_or_else(|p| p.into_inner()).as_ref().is_some_and(|d| d.contains_key(node))
}

/// Nodes dropped this run, for Settings.
pub fn dropped() -> Vec<(String, String)> {
    DROPPED.lock().unwrap_or_else(|p| p.into_inner()).as_ref().map(|d| d.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()
}

/// One node about to be asked for one object.
pub struct Hit {
    pub node: String,
    pub url: String,
    pub client: reqwest::Client,
    pub pass: Option<String>,
    _permit: OwnedSemaphorePermit,
}

/// The nodes for one download.
pub struct NodeSource {
    held: Arc<Held>,
    pass: Option<String>,
    /// (node, object) that answered 404 or failed: not asked again in this download.
    passed: Mutex<HashSet<(String, String)>>,
    /// Sealed bytes accepted, by node and object: the receipts.
    served: Mutex<BTreeMap<String, BTreeMap<String, u64>>>,
    /// Damaged data seen, by node: reported once each.
    damaged: Mutex<Vec<(String, String)>>,
}

impl NodeSource {
    /// Nodes for a download, when the setting is on and the directory names any.
    pub fn for_download<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<Self>> {
        if !super::enabled(app) {
            return None;
        }
        let held = super::directory::current().filter(|h| !h.checked.nodes.is_empty())?;
        Some(Arc::new(NodeSource { held, pass: super::pass::header(), passed: Default::default(), served: Default::default(), damaged: Default::default() }))
    }

    /// Whether any holder of `key` is still worth asking.
    pub fn has_holder(&self, key: &str) -> bool {
        let passed = self.passed.lock().unwrap_or_else(|p| p.into_inner());
        self.held.checked.holders(key).iter().any(|n| !is_dropped(&n.node) && !passed.contains(&(n.node.clone(), key.to_string())))
    }

    /// The best holder of `key` still worth asking, once it has a free connection.
    pub async fn pick(&self, key: &str) -> Option<Hit> {
        let candidates: Vec<NodeCert> = {
            let passed = self.passed.lock().unwrap_or_else(|p| p.into_inner());
            self.held.checked.holders(key).into_iter().filter(|n| !is_dropped(&n.node) && !passed.contains(&(n.node.clone(), key.to_string()))).cloned().collect()
        };
        let conns: Vec<(NodeCert, Arc<Conn>)> = candidates.into_iter().filter_map(|n| conn(&n).map(|c| (n, c))).collect();
        // A free connection on any holder, best first; else wait for the best.
        for (node, c) in &conns {
            if let Ok(permit) = c.gate.clone().try_acquire_owned() {
                return Some(self.hit(node, c, permit, key));
            }
        }
        let (node, c) = conns.first()?;
        let permit = c.gate.clone().acquire_owned().await.ok()?;
        Some(self.hit(node, c, permit, key))
    }

    fn hit(&self, node: &NodeCert, c: &Conn, permit: OwnedSemaphorePermit, key: &str) -> Hit {
        Hit { node: node.node.clone(), url: format!("{}/o/{key}", node.url.trim_end_matches('/')), client: c.client.clone(), pass: self.pass.clone(), _permit: permit }
    }

    /// The node did not have `key` (404) or failed on it: the next holder.
    pub fn pass_over(&self, node: &str, key: &str, failed: bool) {
        self.passed.lock().unwrap_or_else(|p| p.into_inner()).insert((node.to_string(), key.to_string()));
        if failed {
            let mut f = FAILURES.lock().unwrap_or_else(|p| p.into_inner());
            let n = f.get_or_insert_with(HashMap::new).entry(node.to_string()).or_default();
            *n += 1;
            if *n >= FAILURES_TO_DROP {
                drop_node(node, "kept failing");
            }
        }
    }

    pub fn served(&self, node: &str, key: &str, bytes: u64) {
        if bytes == 0 {
            return;
        }
        *self.served.lock().unwrap_or_else(|p| p.into_inner()).entry(node.to_string()).or_default().entry(key.to_string()).or_default() += bytes;
    }

    /// The node sent a chunk that did not open or match its id.
    pub fn damaged(&self, node: &str, key: &str) {
        drop_node(node, "sent damaged data");
        self.damaged.lock().unwrap_or_else(|p| p.into_inner()).push((node.to_string(), key.to_string()));
    }

    /// Bytes this download had from nodes.
    pub fn bytes(&self) -> u64 {
        self.served.lock().unwrap_or_else(|p| p.into_inner()).values().flat_map(|m| m.values()).sum()
    }

    /// After the download: a receipt per node to kryo.to (`POST /api/nodes/receipts`),
    /// and a report of nodes that sent damaged data (`POST /api/nodes/report`).
    /// Best effort, never waited on.
    pub fn finish<R: Runtime>(&self, app: &AppHandle<R>) {
        let served = std::mem::take(&mut *self.served.lock().unwrap_or_else(|p| p.into_inner()));
        let damaged = std::mem::take(&mut *self.damaged.lock().unwrap_or_else(|p| p.into_inner()));
        if served.is_empty() && damaged.is_empty() {
            return;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let receipts: Vec<_> = served
                .into_iter()
                .filter_map(|(node, objects)| super::pass::sign_receipt(&node, objects.into_iter().map(|(key, bytes)| kryoto_depot::nodes::ReceiptObject { key, bytes }).collect()))
                .collect();
            if !receipts.is_empty() {
                match crate::phone::nodes_post(&app, "/api/nodes/receipts", &serde_json::json!({ "receipts": receipts })).await {
                    Ok((status, _)) if (200..300).contains(&status) => {}
                    Ok((status, _)) => crate::logging::info("nodes", &format!("receipts: kryo.to answered {status}")),
                    Err(e) => crate::logging::info("nodes", &format!("receipts: {e}")),
                }
            }
            for (node, key) in damaged {
                let _ = crate::phone::nodes_post(&app, "/api/nodes/report", &serde_json::json!({ "node": node, "key": key, "kind": "damaged" })).await;
            }
        });
    }
}

fn drop_node(node: &str, why: &str) {
    let mut d = DROPPED.lock().unwrap_or_else(|p| p.into_inner());
    let d = d.get_or_insert_with(HashMap::new);
    if !d.contains_key(node) {
        crate::logging::warn("nodes", &format!("node {} dropped for this run: {why}", node.get(..12).unwrap_or(node)));
        d.insert(node.to_string(), why.to_string());
    }
}
