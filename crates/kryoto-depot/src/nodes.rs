//! Kryoto Nodes: players with the Node keeper role keep KDN's objects, the
//! catalog and its covers on their PCs and serve them to players, and it keeps
//! working while kryo.to is down or blocked. The contract is
//! `NODES-SPEC.md` (workspace root); this module is its reference
//! implementation, used by Kryoto Desktop and by Kryoto Node, and kryo.to's
//! `lib/nodes/place.ts` passes the same vectors (`nodes-vectors.json`).
//!
//! - [`Envelope`]: `{payload, sig, key}`, Ed25519 over the payload's bytes
//!   (canonical JSON, base64url without padding). Every payload names its type
//!   (`t`), so one signature cannot be passed off as another kind.
//! - Trust: the **root key** (built in, [`ROOT_KEYS`]) signs only
//!   [`Delegation`]s; a delegated **directory key** signs directories, catalog
//!   roots, node certificates and player passes. A stolen directory key dies
//!   with its delegation (at most 120 days).
//! - [`SignedDirectory::check`]: the list of nodes and of where kryo.to is.
//! - [`holders`]: weighted rendezvous hashing, which node holds which object,
//!   worked out from the directory alone.
//! - [`KeyBundle`]: every published game's key, sealed under a bundle key that
//!   signed-in players get with their pass, so games install from the nodes
//!   while kryo.to cannot be reached.
//!
//! Times are whole seconds since 1970 (UTC) everywhere.

use crate::id::sha256;
use base64::Engine as _;
use ring::signature::{Ed25519KeyPair, UnparsedPublicKey, ED25519};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

/// The root public keys built into the apps. Empty until the owner makes the
/// root key (`node tools/nodes-keys.mjs root`); then its public key goes here
/// and is released before kryo.to signs a delegation with it. With none, no
/// directory is accepted and the apps use Mocha alone, as before.
/// Kryoto's root, made 2026-12-27 (public key 863e0032...7801af).
pub const ROOT_KEYS: &[[u8; 32]] = &[[
    0x86, 0x3e, 0x00, 0x32, 0x9c, 0x87, 0xd4, 0xd8, 0x3a, 0xd7, 0xf7, 0x38, 0x27, 0xee, 0x51, 0x47,
    0xac, 0xea, 0x3b, 0x62, 0x88, 0x43, 0xa0, 0xf3, 0x7c, 0x9a, 0x52, 0x93, 0x24, 0x78, 0x01, 0xaf,
]];

/// A development root, the way `manifest::DEV_SEED` is a development manifest
/// key: what the tests, the local stand-ins and debug builds of the apps use.
/// Release builds never trust it.
pub const DEV_ROOT_SEED: [u8; 32] = *b"kryoto-nodes-development-root-k!";
/// The development directory key the development root delegates to.
pub const DEV_DIRECTORY_SEED: [u8; 32] = *b"kryoto-nodes-development-dir-ky!";

/// The root keys this build trusts: [`ROOT_KEYS`], and in debug builds (and
/// tests) the development root too. A release build never takes the
/// development root, whatever the environment says.
pub fn trusted_roots() -> Vec<[u8; 32]> {
    #[allow(unused_mut)]
    let mut roots = ROOT_KEYS.to_vec();
    if dev_root_allowed() {
        if let Ok(dev) = public_key_of(&DEV_ROOT_SEED) {
            roots.push(dev);
        }
    }
    roots
}

/// Whether this build takes [`DEV_ROOT_SEED`]'s key: debug builds only.
pub const fn dev_root_allowed() -> bool {
    cfg!(debug_assertions)
}

/// The longest a delegation may run.
pub const MAX_DELEGATION_SECS: u64 = 120 * 86_400;
/// A directory runs 14 days from its issue; a day more is allowed for clocks.
pub const MAX_DIRECTORY_SECS: u64 = 15 * 86_400;
/// A node certificate runs at most 7 days; a day more for clocks.
pub const MAX_CERT_SECS: u64 = 8 * 86_400;
/// The most holders an object may have, whatever a directory says.
pub const MAX_REPLICAS: usize = 16;
/// The biggest envelope read at all (a directory of some thousands of nodes).
pub const MAX_ENVELOPE: usize = 8 << 20;
/// The biggest key bundle unpacked.
pub const MAX_BUNDLE_JSON: usize = 64 << 20;

/// How an app connects (kryoto-node docs/CONNECTING.md), the player's one
/// choice, asked once on the first start and kept with the app's settings
/// as `connect`:
/// - [`Connect::Auto`] (the default): kryo.to for the account; game files,
///   covers, the catalog and app updates from Kryoto Nodes and sharers
///   first, then Kryoto's storage. The catalog and downloads keep working
///   through the nodes while kryo.to cannot be reached.
/// - [`Connect::Kryoto`]: never a player's PC. No directory is fetched, no
///   node or sharer is asked for a file, the catalog copy and updates from
///   the nodes are off: everything comes from kryo.to and Kryoto's storage.
///
/// Read leniently: a word this build does not know is [`Connect::Auto`],
/// so a settings file from a newer version never stops an older one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Connect {
    #[default]
    Auto,
    Kryoto,
}

impl Connect {
    /// Whether players' PCs may be asked for anything at all: the directory,
    /// a node or sharer for a download, the catalog copy, an update.
    pub const fn uses_nodes(self) -> bool {
        matches!(self, Connect::Auto)
    }

    /// The choice an older settings file made with its on/off switch
    /// (`useNodes`): off was "only Kryoto", on is the default.
    pub const fn from_switch(use_nodes: bool) -> Self {
        if use_nodes {
            Connect::Auto
        } else {
            Connect::Kryoto
        }
    }
}

impl<'de> Deserialize<'de> for Connect {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let word = Value::deserialize(d)?;
        Ok(if word.as_str() == Some("kryoto") { Connect::Kryoto } else { Connect::Auto })
    }
}

/// Why something signed or served was not taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Refusal(pub String);

fn refuse<T>(why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal(why.into()))
}

pub type Checked<T> = Result<T, Refusal>;

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
}

/// 64 hex digits as 32 bytes (lowercase only, as every key here is written).
pub fn key_from_hex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0u8; 32];
    hex::decode_to_slice(text, &mut out).ok()?;
    Some(out)
}

/// The public half of an Ed25519 seed.
pub fn public_key_of(seed: &[u8; 32]) -> Checked<[u8; 32]> {
    let pair = Ed25519KeyPair::from_seed_unchecked(seed)
        .map_err(|_| Refusal("not an Ed25519 seed".into()))?;
    let mut out = [0u8; 32];
    out.copy_from_slice(ring::signature::KeyPair::public_key(&pair).as_ref());
    Ok(out)
}

/// JSON with every object's keys sorted and no spaces: what is signed, written
/// the way JavaScript's `JSON.stringify` writes it with sorted keys (keys
/// ordered by UTF-16 code units, a whole-number float as an integer), so
/// kryo.to's `lib/nodes` and this module sign the very same bytes. Verifiers
/// never rebuild it: they check the payload bytes they received
/// (CONTRACT.md, "Decisions after the first round", 1).
pub fn canonical_json(value: &Value) -> String {
    fn write(v: &Value, out: &mut String) {
        match v {
            Value::Object(map) => {
                let mut sorted: Vec<(&String, &Value)> = map.iter().collect();
                sorted.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
                out.push('{');
                for (i, (k, v)) in sorted.into_iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::String(k.clone()).to_string());
                    out.push(':');
                    write(v, out);
                }
                out.push('}');
            }
            Value::Array(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(v, out);
                }
                out.push(']');
            }
            Value::Number(n) if n.is_f64() => {
                let f = n.as_f64().unwrap_or(0.0);
                // JavaScript writes 1.0 as 1; integers only belong in signed payloads anyway.
                if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
                    out.push_str(&(f as i64).to_string());
                } else {
                    out.push_str(&n.to_string());
                }
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut out = String::new();
    write(value, &mut out);
    out
}

/* ── envelopes ─────────────────────────────────────────────────────── */

/// `{"payload": base64url(canonical JSON), "sig": base64url(Ed25519 over the
/// payload's bytes), "key": hex public key}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub payload: String,
    pub sig: String,
    pub key: String,
}

impl Envelope {
    /// Sign a payload (it must carry its `t`).
    pub fn sign(payload: &Value, seed: &[u8; 32]) -> Checked<Envelope> {
        if !payload.get("t").is_some_and(Value::is_string) {
            return refuse("a payload names its type");
        }
        let pair = Ed25519KeyPair::from_seed_unchecked(seed)
            .map_err(|_| Refusal("not an Ed25519 seed".into()))?;
        let bytes = canonical_json(payload).into_bytes();
        let sig = pair.sign(&bytes);
        Ok(Envelope {
            payload: b64().encode(&bytes),
            sig: b64().encode(sig.as_ref()),
            key: hex::encode(ring::signature::KeyPair::public_key(&pair).as_ref()),
        })
    }

    /// The signer's public key, as written (not yet trusted).
    pub fn signer(&self) -> Option<[u8; 32]> {
        key_from_hex(&self.key)
    }

    /// The payload's bytes, its signature checked against one of `trusted`.
    pub fn verified_bytes(&self, trusted: &[[u8; 32]]) -> Checked<Vec<u8>> {
        if self.payload.len() > MAX_ENVELOPE * 4 / 3 + 4 {
            return refuse("it is too big");
        }
        let Some(key) = self.signer() else {
            return refuse("its key is not a key");
        };
        if !trusted.contains(&key) {
            return refuse("it is not signed by a key Kryoto trusts");
        }
        let bytes = b64()
            .decode(&self.payload)
            .map_err(|_| Refusal("its payload is not base64url".into()))?;
        let sig = b64()
            .decode(&self.sig)
            .map_err(|_| Refusal("its signature is not base64url".into()))?;
        if sig.len() != 64
            || UnparsedPublicKey::new(&ED25519, key)
                .verify(&bytes, &sig)
                .is_err()
        {
            return refuse("its signature does not match");
        }
        Ok(bytes)
    }

    /// The payload as `T`, checked: signed by one of `trusted`, of type `t`,
    /// version 1.
    pub fn open<T: DeserializeOwned>(&self, trusted: &[[u8; 32]], t: &str) -> Checked<T> {
        let bytes = self.verified_bytes(trusted)?;
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|_| Refusal("its payload is not JSON".into()))?;
        if value.get("t").and_then(Value::as_str) != Some(t) {
            return refuse(format!("it is not a {t}"));
        }
        if value.get("v").and_then(Value::as_u64) != Some(1) {
            return refuse(format!("a {t} of a version this app does not know"));
        }
        serde_json::from_value(value).map_err(|e| Refusal(format!("a {t} that does not read: {e}")))
    }
}

/* ── delegation ────────────────────────────────────────────────────── */

/// `t: "delegation"`, signed by the root: `key` may sign directories, catalog
/// roots, node certificates and passes from `not_before` to `not_after`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delegation {
    pub t: String,
    pub v: u32,
    pub key: String,
    pub not_before: u64,
    pub not_after: u64,
}

/// The directory key a delegation names, when the root signed it and it holds `now`.
pub fn delegated_key(delegation: &Envelope, roots: &[[u8; 32]], now: u64) -> Checked<[u8; 32]> {
    let d: Delegation = delegation.open(roots, "delegation")?;
    if d.not_after <= d.not_before || d.not_after - d.not_before > MAX_DELEGATION_SECS {
        return refuse("a delegation longer than 120 days");
    }
    if now < d.not_before || now > d.not_after {
        return refuse("the directory key's delegation is not valid now");
    }
    key_from_hex(&d.key)
        .ok_or_else(|| Refusal("a delegation to something that is not a key".into()))
}

/* ── node certificates ─────────────────────────────────────────────── */

/// `t: "node-cert"`, signed by the directory key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeCert {
    pub t: String,
    pub v: u32,
    /// The node's Ed25519 public key, hex.
    pub node: String,
    pub keeper: String,
    /// `https://<host>:<port>`
    pub url: String,
    /// SHA-256 of the DER SubjectPublicKeyInfo of the node's TLS key, hex.
    pub tls_spki_sha256: String,
    #[serde(default)]
    pub region: String,
    /// Its share of storage: how much of the data it is given.
    pub weight: f64,
    pub max_players: u32,
    pub not_after: u64,
    /// The node answers on a host name with a certificate chain a browser
    /// accepts (the site's port test saw it); the directory Worker fetches
    /// only from these. The pin still applies.
    #[serde(default)]
    pub public_tls: bool,
    /// `node` (a keeper's Kryoto Node, in the placement) or `sharer` (a
    /// player sharing from Desktop: weight 0, no placement, no Kryos;
    /// CONTRACT.md decision 33). Absent is `node`.
    #[serde(default = "node_kind", skip_serializing_if = "is_node_kind")]
    pub kind: String,
}

fn node_kind() -> String {
    "node".into()
}

fn is_node_kind(k: &String) -> bool {
    k == "node"
}

impl NodeCert {
    /// A player sharing from Desktop, not a keeper's node.
    pub fn is_sharer(&self) -> bool {
        self.kind == "sharer"
    }

    pub fn node_key(&self) -> Option<[u8; 32]> {
        key_from_hex(&self.node)
    }

    pub fn spki(&self) -> Option<[u8; 32]> {
        key_from_hex(&self.tls_spki_sha256)
    }

    /// Whether everything in it can be used: a key, a pin, an https address
    /// with nothing after the port, a positive weight.
    fn problem(&self) -> Option<&'static str> {
        if self.node_key().is_none() {
            return Some("its node key is not a key");
        }
        if self.spki().is_none() {
            return Some("its TLS pin is not a hash");
        }
        if self.is_sharer() {
            if self.weight != 0.0 {
                return Some("a sharer with a share of the placement");
            }
        } else if self.kind != "node" {
            return Some("its kind is not node or sharer");
        } else if !(self.weight.is_finite() && self.weight > 0.0 && self.weight <= 1e9) {
            return Some("its weight is not a positive number");
        }
        if !node_url_ok(&self.url) {
            return Some("its address is not https://host:port");
        }
        None
    }
}

/// `https://<host>[:<port>]`, nothing more: no user, path, query or fragment,
/// and only letters, digits, dots, hyphens and a bracketed IPv6 in the host.
pub fn node_url_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if rest.is_empty() || rest.len() > 260 {
        return false;
    }
    let port = if let Some(v6) = rest.strip_prefix('[') {
        let Some((inside, after)) = v6.split_once(']') else {
            return false;
        };
        if inside.is_empty()
            || !inside
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
        {
            return false;
        }
        match after {
            "" => None,
            a => match a.strip_prefix(':') {
                Some(p) => Some(p),
                None => return false,
            },
        }
    } else {
        let (host, port) = match rest.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (rest, None),
        };
        if host.is_empty()
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        {
            return false;
        }
        port
    };
    match port {
        None => true,
        Some(p) => {
            !p.is_empty()
                && p.len() <= 5
                && p.bytes().all(|b| b.is_ascii_digit())
                && p.parse::<u16>().is_ok_and(|n| n > 0)
        }
    }
}

/* ── the catalog root ─────────────────────────────────────────────── */

/// `t: "catalog-root"`, signed by the directory key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogRoot {
    pub t: String,
    pub v: u32,
    pub seq: u64,
    pub issued: u64,
    /// `catalog/<sha256>`: the zstd JSON index.
    pub index: String,
    pub images: u64,
    /// `keys/<sha256>`: the current key bundle, when kryo.to builds them.
    #[serde(default)]
    pub keys: Option<String>,
    /// The apps' updates on the nodes, by app (`desktop`, `node`, `launcher`,
    /// `mobile`; never Forge) and platform as Tauri's updater names them
    /// (`windows-x86_64`, `linux-x86_64`, `darwin-aarch64`, ...; `android`).
    #[serde(default)]
    pub apps: BTreeMap<String, BTreeMap<String, AppRelease>>,
    /// `backup/<sha256>`: the encrypted index of the code backups.
    #[serde(default)]
    pub backup_index: Option<String>,
}

/// One app update the nodes keep (`catalog-root.apps.<app>.<platform>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRelease {
    pub version: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub notes: String,
    /// `app/<sha256>`: the update file's own bytes.
    pub object: String,
    #[serde(default)]
    pub size: u64,
    /// The Tauri updater's minisign signature string for the file (empty for
    /// the APK, which Android checks by its signing key).
    #[serde(default)]
    pub signature: String,
}

impl CatalogRoot {
    /// The update for `app` on `platform`, when the root lists a usable one
    /// (an `app/` object and a version).
    pub fn app_release(&self, app: &str, platform: &str) -> Option<&AppRelease> {
        self.apps.get(app)?.get(platform).filter(|r| {
            r.object.starts_with("app/") && is_object_key(&r.object) && !r.version.trim().is_empty()
        })
    }
}

/* ── the directory ────────────────────────────────────────────────── */

/// `t: "directory"`, signed by the directory key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Directory {
    pub t: String,
    pub v: u32,
    pub seq: u64,
    pub issued: u64,
    pub expires: u64,
    #[serde(default)]
    pub sites: Vec<String>,
    #[serde(default)]
    pub hosts: Vec<String>,
    pub replicas: usize,
    #[serde(default)]
    pub nodes: Vec<Envelope>,
    #[serde(default)]
    pub revoked: Vec<String>,
    #[serde(default)]
    pub catalog: Option<Envelope>,
    #[serde(default)]
    pub settings: Value,
    /// Who signs Mocha links when kryo.to cannot (`POST <signer> {keys}` with
    /// the pass): dl.kryo.to's and the directory Worker's `/nodes/sign`, in order.
    #[serde(default)]
    pub signers: Vec<String>,
    /// Players sharing from Desktop: node certificates of kind `sharer`
    /// (CONTRACT.md decision 33). Who holds which release is asked of kryo.to
    /// or read from the signed shards ([`SharerShard`]).
    #[serde(default)]
    pub sharers: Vec<Envelope>,
}

/// How a directory travels: itself and the delegation of the key that signed
/// it. `delegations` may carry more (a key being rotated in or out) for the
/// envelopes inside it; each is checked the same way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignedDirectory {
    pub directory: Envelope,
    pub delegation: Envelope,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delegations: Vec<Envelope>,
}

/// A directory that passed every check.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckedDirectory {
    pub directory: Directory,
    /// The directory keys valid now (the one that signed it first).
    pub keys: Vec<[u8; 32]>,
    /// Past `expires`: used only while nothing newer can be had.
    pub stale: bool,
    /// The nodes that may hold objects, in the directory's order: signed,
    /// usable, not revoked, valid when the directory was issued.
    pub nodes: Vec<NodeCert>,
    /// Node certificates left out, and why (signature, revoked, damaged).
    pub refused: Vec<(String, String)>,
    pub catalog: Option<CatalogRoot>,
    /// The sharers that may be asked for releases they hold: signed, kind
    /// `sharer`, usable, not revoked, valid when the directory was issued.
    /// Never in the placement.
    pub sharers: Vec<NodeCert>,
}

impl SignedDirectory {
    /// Check it against the root keys at `now`. An expired directory is
    /// returned marked `stale`; a bad signature, a delegation not valid now or
    /// a directory issued for longer than 15 days is refused.
    pub fn check(&self, roots: &[[u8; 32]], now: u64) -> Checked<CheckedDirectory> {
        let signer = delegated_key(&self.delegation, roots, now)?;
        let mut keys = vec![signer];
        for d in &self.delegations {
            if let Ok(k) = delegated_key(d, roots, now) {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
        }
        let directory: Directory = self.directory.open(&[signer], "directory")?;
        if directory.expires <= directory.issued
            || directory.expires - directory.issued > MAX_DIRECTORY_SECS
        {
            return refuse("a directory issued for longer than 14 days");
        }
        if directory.issued > now + 86_400 {
            return refuse("a directory issued in the future");
        }
        if directory.replicas == 0 {
            return refuse("a directory with no replicas");
        }
        let revoked: HashSet<&str> = directory.revoked.iter().map(String::as_str).collect();
        let mut nodes = Vec::new();
        let mut sharers = Vec::new();
        let mut refused = Vec::new();
        let mut seen = HashSet::new();
        let listed = directory.nodes.iter().map(|e| (e, false)).chain(directory.sharers.iter().map(|e| (e, true)));
        for (env, as_sharer) in listed {
            let named = env.signer().map(hex::encode).unwrap_or_default();
            let cert: NodeCert = match env.open(&keys, "node-cert") {
                Ok(c) => c,
                Err(e) => {
                    refused.push((named, e.0));
                    continue;
                }
            };
            let why = if let Some(p) = cert.problem() {
                Some(p.to_string())
            } else if cert.is_sharer() != as_sharer {
                Some(if as_sharer { "a node listed as a sharer" } else { "a sharer listed as a node" }.into())
            } else if revoked.contains(cert.node.as_str()) {
                Some("revoked".into())
            } else if cert.not_after < directory.issued
                || cert.not_after > directory.issued + MAX_CERT_SECS
            {
                Some("its certificate was not valid when the directory was issued".into())
            } else if !seen.insert(cert.node.clone()) {
                Some("listed twice".into())
            } else {
                None
            };
            match why {
                Some(w) => refused.push((cert.node.clone(), w)),
                None if as_sharer => sharers.push(cert),
                None => nodes.push(cert),
            }
        }
        let catalog = match &directory.catalog {
            Some(env) => Some(env.open::<CatalogRoot>(&keys, "catalog-root")?),
            None => None,
        };
        if let Some(c) = &catalog {
            if !is_object_key(&c.index)
                || !c.index.starts_with("catalog/")
                || c.keys
                    .as_deref()
                    .is_some_and(|k| !is_object_key(k) || !k.starts_with("keys/"))
                || c.backup_index
                    .as_deref()
                    .is_some_and(|k| !is_object_key(k) || !k.starts_with("backup/"))
            {
                return refuse("a catalog root naming something that is not one of its objects");
            }
        }
        let stale = now > directory.expires;
        Ok(CheckedDirectory {
            directory,
            keys,
            stale,
            nodes,
            refused,
            catalog,
            sharers,
        })
    }
}

impl CheckedDirectory {
    /// How many nodes hold each object: the directory's number, within reason.
    pub fn replicas(&self) -> usize {
        self.directory.replicas.clamp(1, MAX_REPLICAS)
    }

    /// The nodes holding `key`, best first.
    pub fn holders(&self, key: &str) -> Vec<&NodeCert> {
        let weighted: Vec<([u8; 32], f64)> = self
            .nodes
            .iter()
            .filter_map(|n| Some((n.node_key()?, n.weight)))
            .collect();
        holders(key, &weighted, self.replicas())
            .into_iter()
            .filter_map(|k| {
                let hex = hex::encode(k);
                self.nodes.iter().find(|n| n.node == hex)
            })
            .collect()
    }

    /// A sharer of this directory by its node key (hex).
    pub fn sharer(&self, node: &str) -> Option<&NodeCert> {
        self.sharers.iter().find(|s| s.node == node)
    }

    /// Whether `other` should replace this one: newer by `seq`. (An expired
    /// directory stays in use, marked stale, until a newer one comes.)
    pub fn is_replaced_by(&self, other: &CheckedDirectory) -> bool {
        other.directory.seq > self.directory.seq
    }
}

/* ── who holds a release: the sharer shards ───────────────────────── */

/// `t: "sharer-shard"`, signed by the directory key: which sharers hold
/// which releases (KDN manifest ids), for the releases whose
/// [`sharer_shard_of`] is this shard's. Served at `/nodes/sharers/<2 hex>`
/// beside the directory's files, so the lookup works while kryo.to is down.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharerShard {
    pub t: String,
    pub v: u32,
    pub seq: u64,
    pub issued: u64,
    /// Release (manifest id) to the node keys (hex) of its holders.
    #[serde(default)]
    pub releases: BTreeMap<String, Vec<String>>,
}

impl SharerShard {
    /// Open a shard signed by one of the directory keys valid now.
    pub fn check(env: &Envelope, keys: &[[u8; 32]]) -> Checked<SharerShard> {
        env.open(keys, "sharer-shard")
    }

    /// The holders of `release` it names, without repeats or anything that is not a key.
    pub fn holders(&self, release: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for n in self.releases.get(release).into_iter().flatten() {
            if key_from_hex(n).is_some() && !out.contains(n) {
                out.push(n.clone());
            }
        }
        out
    }
}

/// The shard a release is listed in: the first two hex digits of SHA-256 over
/// the release id as text.
pub fn sharer_shard_of(release: &str) -> String {
    hex::encode(&sha256(release.as_bytes())[..1])
}

/* ── placement ────────────────────────────────────────────────────── */

/// `h(k ‖ n)`: the first 8 bytes of SHA-256 over the object key's UTF-8 bytes
/// followed by the node's 32-byte public key, read big-endian; its top 53 bits
/// `x` give `(x + 0.5) / 2^53`, strictly between 0 and 1 and exact in a double
/// (so JavaScript computes the very same number).
pub fn unit_hash(key: &str, node: &[u8; 32]) -> f64 {
    let mut input = Vec::with_capacity(key.len() + 32);
    input.extend_from_slice(key.as_bytes());
    input.extend_from_slice(node);
    let digest = sha256(&input);
    let mut first = [0u8; 8];
    first.copy_from_slice(&digest[..8]);
    let x = u64::from_be_bytes(first) >> 11;
    (x as f64 + 0.5) / 9_007_199_254_740_992.0
}

/// A node's score for an object: `-weight / ln(h)`.
pub fn score(key: &str, node: &[u8; 32], weight: f64) -> f64 {
    -weight / unit_hash(key, node).ln()
}

/// The `replicas` nodes with the highest scores for `key`, highest first;
/// equal scores go by public key, lowest first. Nodes with a weight that is
/// not a positive number hold nothing.
pub fn holders(key: &str, nodes: &[([u8; 32], f64)], replicas: usize) -> Vec<[u8; 32]> {
    let mut scored: Vec<(f64, [u8; 32])> = nodes
        .iter()
        .filter(|(_, w)| w.is_finite() && *w > 0.0)
        .map(|(n, w)| (score(key, n, *w), *n))
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.dedup_by(|a, b| a.1 == b.1);
    scored.into_iter().take(replicas).map(|(_, n)| n).collect()
}

/// Whether `key` is an object a node may serve: exactly KDN's key shapes and
/// the catalog's, lowercase hex, nothing else.
pub fn is_object_key(key: &str) -> bool {
    fn hash(s: &str) -> bool {
        s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
    if let Some(rest) = key.strip_prefix("chunks/") {
        let Some((two, name)) = rest.split_once('/') else {
            return false;
        };
        return two.len() == 2 && hash(name) && name.starts_with(two);
    }
    if let Some(rest) = key.strip_prefix("manifests/") {
        return rest.strip_suffix(".kdnm").is_some_and(hash);
    }
    ["packs/", "catalog/", "img/", "keys/", "app/", "backup/"]
        .iter()
        .any(|p| key.strip_prefix(p).is_some_and(hash))
}

/// Whether bytes served for a hash-named object (`catalog/`, `img/`, `keys/`,
/// `app/`, `backup/`) are that object. KDN's own objects are checked chunk by
/// chunk instead.
pub fn object_matches(key: &str, bytes: &[u8]) -> bool {
    let Some((_, name)) = key.split_once('/') else {
        return false;
    };
    matches!(
        key.split('/').next(),
        Some("catalog" | "img" | "keys" | "app" | "backup")
    ) && is_object_key(key)
        && hex::encode(sha256(bytes)) == name
}

/* ── the player pass ──────────────────────────────────────────────── */

/// `t: "pass"`, signed by the directory key; nodes check it offline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass {
    pub t: String,
    pub v: u32,
    /// A salted hash of the account: never the account id itself.
    pub account: String,
    /// The Ed25519 public key Desktop made for this pass, hex.
    pub session: String,
    pub not_after: u64,
    /// A guest's pass: lower limits, no bundle keys.
    #[serde(default)]
    pub guest: bool,
}

impl Pass {
    /// A pass a node can take now: signed by a delegated key, not expired.
    pub fn check(env: &Envelope, keys: &[[u8; 32]], now: u64) -> Checked<Pass> {
        let pass: Pass = env.open(keys, "pass")?;
        if key_from_hex(&pass.session).is_none() {
            return refuse("its session is not a key");
        }
        if now > pass.not_after {
            return refuse("the pass has expired");
        }
        Ok(pass)
    }

    /// What goes in `Authorization` to a node:
    /// `Kryoto-Pass <base64url(the envelope's JSON)>` (CONTRACT.md).
    pub fn header(env: &Envelope) -> String {
        format!(
            "Kryoto-Pass {}",
            b64().encode(serde_json::to_vec(env).unwrap_or_default())
        )
    }

    /// The envelope in an `Authorization` header, when it is one.
    pub fn from_header(value: &str) -> Option<Envelope> {
        let encoded = value.strip_prefix("Kryoto-Pass ")?.trim();
        if encoded.len() > 16 << 10 {
            return None;
        }
        serde_json::from_slice(&b64().decode(encoded).ok()?).ok()
    }

    /// The hash a node's served report names a pass by: SHA-256 of the
    /// envelope's payload as sent (its base64url text decoded), hex.
    pub fn id(env: &Envelope) -> Option<String> {
        Some(hex::encode(sha256(&b64().decode(&env.payload).ok()?)))
    }
}

/* ── receipts ─────────────────────────────────────────────────────── */

/// `t: "receipt"`, signed by the pass's session key: what a player got from a
/// node, for kryo.to to set beside the node's own report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub t: String,
    pub v: u32,
    pub node: String,
    pub objects: Vec<ReceiptObject>,
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptObject {
    pub key: String,
    pub bytes: u64,
}

impl Receipt {
    pub fn sign(
        node: &str,
        objects: Vec<ReceiptObject>,
        at: u64,
        session_seed: &[u8; 32],
    ) -> Checked<Envelope> {
        let value = serde_json::to_value(Receipt {
            t: "receipt".into(),
            v: 1,
            node: node.to_string(),
            objects,
            at,
        })
        .map_err(|e| Refusal(e.to_string()))?;
        Envelope::sign(&value, session_seed)
    }
}

/* ── node reports and requests ────────────────────────────────────── */

/// `t: "served"`, signed by the node key: what a node served per pass on one day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Served {
    pub t: String,
    pub v: u32,
    pub node: String,
    /// `YYYY-MM-DD` (UTC).
    pub day: String,
    pub passes: Vec<ServedPass>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedPass {
    /// [`Pass::id`] of the pass.
    pub pass: String,
    pub bytes: u64,
    pub objects: u64,
}

impl Served {
    pub fn sign(node_seed: &[u8; 32], day: &str, passes: Vec<ServedPass>) -> Checked<Envelope> {
        let node = hex::encode(public_key_of(node_seed)?);
        let value = serde_json::to_value(Served {
            t: "served".into(),
            v: 1,
            node,
            day: day.to_string(),
            passes,
        })
        .map_err(|e| Refusal(e.to_string()))?;
        Envelope::sign(&value, node_seed)
    }
}

/// `t: "node-request"`, signed by the node key, sent as `X-Kryoto-Node:
/// base64url(envelope JSON)` with a node's requests to kryo.to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeRequest {
    pub t: String,
    pub v: u32,
    pub method: String,
    pub path: String,
    pub ts: u64,
    /// SHA-256 of the request body (of nothing for a GET), hex.
    pub body_sha256: String,
}

impl NodeRequest {
    /// The `X-Kryoto-Node` header's value for one request.
    pub fn header(
        node_seed: &[u8; 32],
        method: &str,
        path: &str,
        ts: u64,
        body: &[u8],
    ) -> Checked<String> {
        let value = serde_json::to_value(NodeRequest {
            t: "node-request".into(),
            v: 1,
            method: method.to_string(),
            path: path.to_string(),
            ts,
            body_sha256: hex::encode(sha256(body)),
        })
        .map_err(|e| Refusal(e.to_string()))?;
        let env = Envelope::sign(&value, node_seed)?;
        Ok(b64().encode(serde_json::to_vec(&env).map_err(|e| Refusal(e.to_string()))?))
    }
}

/* ── key bundles ──────────────────────────────────────────────────── */

const BUNDLE_MAGIC: &[u8; 4] = b"KNKB";
const BUNDLE_VERSION: u8 = 1;
const BUNDLE_HEADER: usize = 4 + 1 + 8 + 24;

/// A bundle key as `POST /api/nodes/pass` gives it to a signed-in player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleKey {
    /// `hex(sha256(key)[..8])`: which bundles it opens.
    pub id: String,
    /// 32 bytes, hex.
    pub key: String,
    pub not_after: u64,
}

impl BundleKey {
    pub fn bytes(&self) -> Option<[u8; 32]> {
        let k = key_from_hex(&self.key)?;
        (hex::encode(&sha256(&k)[..8]) == self.id).then_some(k)
    }
}

/// The JSON inside a key bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBundle {
    pub t: String,
    pub v: u32,
    pub seq: u64,
    /// Each published game's key (64 hex) by its slug.
    pub games: BTreeMap<String, String>,
}

impl KeyBundle {
    /// `"KNKB" | 1 | key id (8) | nonce (24) | XChaCha20-Poly1305(zstd(JSON)) | tag`,
    /// the first 13 bytes as associated data. Stored as `keys/<sha256 of all of it>`.
    pub fn seal(&self, key: &[u8; 32], nonce: [u8; 24]) -> Checked<Vec<u8>> {
        use chacha20poly1305::aead::{Aead, KeyInit, Payload};
        let json = serde_json::to_vec(self).map_err(|e| Refusal(e.to_string()))?;
        let packed = zstd::bulk::compress(&json, 9).map_err(|e| Refusal(e.to_string()))?;
        let mut out = Vec::with_capacity(BUNDLE_HEADER + packed.len() + 16);
        out.extend_from_slice(BUNDLE_MAGIC);
        out.push(BUNDLE_VERSION);
        out.extend_from_slice(&sha256(key)[..8]);
        let cipher = chacha20poly1305::XChaCha20Poly1305::new_from_slice(key)
            .map_err(|_| Refusal("not a key".into()))?;
        let body = cipher
            .encrypt(
                &chacha20poly1305::XNonce::from(nonce),
                Payload {
                    msg: &packed,
                    aad: &out[..13],
                },
            )
            .map_err(|_| Refusal("could not seal".into()))?;
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// Open a bundle with whichever of `keys` it was sealed under.
    pub fn open(bytes: &[u8], keys: &[BundleKey]) -> Checked<KeyBundle> {
        use chacha20poly1305::aead::{Aead, KeyInit, Payload};
        if bytes.len() < BUNDLE_HEADER + 16
            || &bytes[..4] != BUNDLE_MAGIC
            || bytes[4] != BUNDLE_VERSION
        {
            return refuse("not a key bundle");
        }
        let id = hex::encode(&bytes[5..13]);
        let Some(key) = keys
            .iter()
            .filter(|k| k.id == id)
            .find_map(BundleKey::bytes)
        else {
            return refuse("no bundle key this app holds opens it");
        };
        let mut nonce = [0u8; 24];
        nonce.copy_from_slice(&bytes[13..BUNDLE_HEADER]);
        let cipher = chacha20poly1305::XChaCha20Poly1305::new_from_slice(&key)
            .map_err(|_| Refusal("not a key".into()))?;
        let packed = cipher
            .decrypt(
                &chacha20poly1305::XNonce::from(nonce),
                Payload {
                    msg: &bytes[BUNDLE_HEADER..],
                    aad: &bytes[..13],
                },
            )
            .map_err(|_| Refusal("the key bundle does not open".into()))?;
        let json = zstd::bulk::decompress(&packed, MAX_BUNDLE_JSON)
            .map_err(|_| Refusal("the key bundle does not unpack".into()))?;
        let bundle: KeyBundle = serde_json::from_slice(&json)
            .map_err(|_| Refusal("the key bundle does not read".into()))?;
        if bundle.t != "key-bundle" || bundle.v != 1 {
            return refuse("not a key bundle of this version");
        }
        Ok(bundle)
    }
}

/* ── for tests and stand-ins ──────────────────────────────────────── */

/// Builders the tests, the vectors and local stand-ins use. Signs with any seed given.
pub mod build {
    use super::*;

    pub fn delegation(
        root_seed: &[u8; 32],
        key: &[u8; 32],
        not_before: u64,
        not_after: u64,
    ) -> Envelope {
        Envelope::sign(&serde_json::json!({"t": "delegation", "v": 1, "key": hex::encode(key), "not_before": not_before, "not_after": not_after}), root_seed).expect("a seed")
    }

    #[allow(clippy::too_many_arguments)]
    pub fn node_cert(
        dir_seed: &[u8; 32],
        node: &[u8; 32],
        url: &str,
        spki: &[u8; 32],
        weight: f64,
        max_players: u32,
        not_after: u64,
    ) -> Envelope {
        Envelope::sign(
            &serde_json::json!({"t": "node-cert", "v": 1, "node": hex::encode(node), "keeper": "test", "url": url, "tls_spki_sha256": hex::encode(spki), "region": "eu", "weight": weight, "max_players": max_players, "not_after": not_after}),
            dir_seed,
        )
        .expect("a seed")
    }

    /// A sharer's certificate (kind `sharer`, weight 0), as kryo.to signs one.
    pub fn sharer_cert(dir_seed: &[u8; 32], node: &[u8; 32], url: &str, spki: &[u8; 32], not_after: u64) -> Envelope {
        Envelope::sign(
            &serde_json::json!({"t": "node-cert", "v": 1, "kind": "sharer", "node": hex::encode(node), "keeper": "test", "url": url, "tls_spki_sha256": hex::encode(spki), "region": "eu", "weight": 0, "max_players": 4, "not_after": not_after, "public_tls": false}),
            dir_seed,
        )
        .expect("a seed")
    }

    /// One sharer shard: releases to their holders' node keys.
    pub fn sharer_shard(dir_seed: &[u8; 32], seq: u64, issued: u64, releases: &[(&str, &[[u8; 32]])]) -> Envelope {
        let map: serde_json::Map<String, Value> = releases.iter().map(|(r, ks)| (r.to_string(), Value::from(ks.iter().map(hex::encode).collect::<Vec<_>>()))).collect();
        Envelope::sign(&serde_json::json!({"t": "sharer-shard", "v": 1, "seq": seq, "issued": issued, "releases": map}), dir_seed).expect("a seed")
    }

    pub fn directory(
        dir_seed: &[u8; 32],
        seq: u64,
        issued: u64,
        nodes: Vec<Envelope>,
        revoked: Vec<String>,
        catalog: Option<Envelope>,
    ) -> Envelope {
        Envelope::sign(
            &serde_json::json!({"t": "directory", "v": 1, "seq": seq, "issued": issued, "expires": issued + 14 * 86_400, "sites": ["https://kryo.to"], "hosts": [], "replicas": 3, "nodes": nodes, "revoked": revoked, "catalog": catalog, "settings": {"anonymous_rate": 1, "pass_days": 7}}),
            dir_seed,
        )
        .expect("a seed")
    }

    pub fn pass(dir_seed: &[u8; 32], session: &[u8; 32], not_after: u64) -> Envelope {
        Envelope::sign(&serde_json::json!({"t": "pass", "v": 1, "account": "a".repeat(64), "session": hex::encode(session), "not_after": not_after}), dir_seed).expect("a seed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_798_000_000;

    #[test]
    fn sharers_are_listed_apart_from_the_placement_and_old_payloads_read() {
        let dir_pk = pk(&DEV_DIRECTORY_SEED);
        let issued = NOW - 10;
        let node = build::node_cert(&DEV_DIRECTORY_SEED, &pk(&seed(1)), "https://n.example:7443", &[1; 32], 10.0, 8, NOW + 86_400);
        let sharer = build::sharer_cert(&DEV_DIRECTORY_SEED, &pk(&seed(3)), "https://198.51.100.7:7444", &[4; 32], NOW + 86_400);
        // A node cert without `kind` (every one before sharing) is a node.
        let old: NodeCert = node.open(&[dir_pk], "node-cert").unwrap();
        assert_eq!(old.kind, "node");
        assert!(!old.is_sharer());
        assert!(!serde_json::to_string(&old).unwrap().contains("kind"), "a node's cert writes no kind, as before");
        let mut payload: Value = serde_json::from_slice(&build::directory(&DEV_DIRECTORY_SEED, 1, issued, vec![node.clone(), sharer.clone()], vec![], None).verified_bytes(&[dir_pk]).unwrap()).unwrap();
        payload["sharers"] = serde_json::json!([sharer, node]);
        let signed = SignedDirectory {
            directory: Envelope::sign(&payload, &DEV_DIRECTORY_SEED).unwrap(),
            delegation: build::delegation(&DEV_ROOT_SEED, &dir_pk, NOW - 100, NOW + 86_400),
            delegations: vec![],
        };
        let checked = signed.check(&[pk(&DEV_ROOT_SEED)], NOW).unwrap();
        assert_eq!(checked.nodes.iter().map(|n| n.node.clone()).collect::<Vec<_>>(), vec![hex::encode(pk(&seed(1)))]);
        assert_eq!(checked.sharers.len(), 1);
        assert!(checked.sharer(&hex::encode(pk(&seed(3)))).is_some_and(NodeCert::is_sharer));
        let why: Vec<&str> = checked.refused.iter().map(|(_, w)| w.as_str()).collect();
        assert!(why.contains(&"a sharer listed as a node") && why.contains(&"a node listed as a sharer"), "{why:?}");
        // A sharer is never placed.
        assert!(checked.holders("packs/aa").iter().all(|n| !n.is_sharer()));
        // A directory from before sharing has none.
        let before = build::directory(&DEV_DIRECTORY_SEED, 2, issued, vec![node], vec![], None);
        let d: Directory = before.open(&[dir_pk], "directory").unwrap();
        assert!(d.sharers.is_empty());
        // A sharer with a share of the placement, or another kind, is not usable.
        let mut c = old.clone();
        c.kind = "sharer".into();
        assert!(c.problem().is_some());
        c.kind = "mirror".into();
        assert!(c.problem().is_some());
    }

    #[test]
    fn a_sharer_shard_names_holders_by_release() {
        let release = "17ffd5f06c9c48ffdfed2f1c2918388b63fbdc3e5aefbd5ce155bae42ab51178";
        let env = build::sharer_shard(&DEV_DIRECTORY_SEED, 3, NOW, &[(release, &[pk(&seed(3)), pk(&seed(3))])]);
        let shard = SharerShard::check(&env, &[pk(&DEV_DIRECTORY_SEED)]).unwrap();
        assert_eq!(shard.holders(release), vec![hex::encode(pk(&seed(3)))]);
        assert!(shard.holders("another").is_empty());
        assert!(SharerShard::check(&env, &[pk(&seed(9))]).is_err(), "only the directory keys sign shards");
        assert_eq!(sharer_shard_of(release).len(), 2);
        assert_eq!(sharer_shard_of("abc"), "ba", "sha256(\"abc\") starts ba78");
    }

    #[test]
    fn only_kryoto_turns_every_node_use_off_and_reads_leniently() {
        assert_eq!(Connect::default(), Connect::Auto);
        assert!(Connect::Auto.uses_nodes());
        assert!(!Connect::Kryoto.uses_nodes());
        assert_eq!(serde_json::to_string(&Connect::Kryoto).unwrap(), r#""kryoto""#);
        assert_eq!(serde_json::to_string(&Connect::Auto).unwrap(), r#""auto""#);
        let read = |s: &str| serde_json::from_str::<Connect>(s).unwrap();
        assert_eq!(read(r#""kryoto""#), Connect::Kryoto);
        assert_eq!(read(r#""auto""#), Connect::Auto);
        // A newer version's word, a wrong type or null: the default, never an unreadable file.
        assert_eq!(read(r#""kryoto-plus""#), Connect::Auto);
        assert_eq!(read("3"), Connect::Auto);
        assert_eq!(read("null"), Connect::Auto);
        // The old on/off switch: off was "only Kryoto".
        assert_eq!(Connect::from_switch(false), Connect::Kryoto);
        assert_eq!(Connect::from_switch(true), Connect::Auto);
    }

    fn seed(n: u8) -> [u8; 32] {
        [n; 32]
    }

    fn pk(s: &[u8; 32]) -> [u8; 32] {
        public_key_of(s).unwrap()
    }

    fn signed(nodes: Vec<Envelope>, revoked: Vec<String>) -> SignedDirectory {
        let dir = pk(&DEV_DIRECTORY_SEED);
        SignedDirectory {
            directory: build::directory(&DEV_DIRECTORY_SEED, 7, NOW - 100, nodes, revoked, None),
            delegation: build::delegation(&DEV_ROOT_SEED, &dir, NOW - 1000, NOW + 90 * 86_400),
            delegations: vec![],
        }
    }

    fn roots() -> Vec<[u8; 32]> {
        vec![pk(&DEV_ROOT_SEED)]
    }

    fn cert(n: u8, weight: f64) -> Envelope {
        build::node_cert(
            &DEV_DIRECTORY_SEED,
            &pk(&seed(n)),
            "https://203.0.113.5:7443",
            &[9; 32],
            weight,
            8,
            NOW + 5 * 86_400,
        )
    }

    #[test]
    fn root_keys_are_empty_until_the_owner_makes_one() {
        // A release with the development root in it would trust anyone who read this file.
        assert!(!ROOT_KEYS.contains(&pk(&DEV_ROOT_SEED)));
    }

    #[test]
    fn an_envelope_signs_and_opens() {
        let env = Envelope::sign(
            &serde_json::json!({"t": "pass", "v": 1, "b": 2, "a": 1}),
            &seed(1),
        )
        .unwrap();
        let bytes = env.verified_bytes(&[pk(&seed(1))]).unwrap();
        assert_eq!(bytes, br#"{"a":1,"b":2,"t":"pass","v":1}"#);
        assert!(env.verified_bytes(&[pk(&seed(2))]).is_err());
    }

    #[test]
    fn a_changed_byte_or_another_type_is_refused() {
        let env = Envelope::sign(&serde_json::json!({"t": "pass", "v": 1}), &seed(1)).unwrap();
        let mut bad = env.clone();
        let mut raw = b64().decode(&bad.payload).unwrap();
        raw[3] ^= 1;
        bad.payload = b64().encode(raw);
        assert!(bad.verified_bytes(&[pk(&seed(1))]).is_err());
        // Signed as a pass, never taken as a directory.
        assert!(env.open::<Value>(&[pk(&seed(1))], "directory").is_err());
        assert!(env.open::<Value>(&[pk(&seed(1))], "pass").is_ok());
        // A key that names itself is still only trusted when listed.
        let mut claimed = env.clone();
        claimed.key = hex::encode(pk(&seed(3)));
        assert!(claimed
            .verified_bytes(&[pk(&seed(1)), pk(&seed(3))])
            .is_err());
    }

    #[test]
    fn a_directory_needs_a_valid_delegation() {
        let d = signed(vec![cert(1, 1.0)], vec![]);
        let ok = d.check(&roots(), NOW).unwrap();
        assert_eq!(ok.nodes.len(), 1);
        assert!(!ok.stale);
        // No root built in: nothing is trusted.
        assert!(d.check(&[], NOW).is_err());
        // A delegation the root did not sign.
        let mut forged = d.clone();
        forged.delegation =
            build::delegation(&seed(5), &pk(&DEV_DIRECTORY_SEED), NOW - 1000, NOW + 1000);
        assert!(forged.check(&roots(), NOW).is_err());
        // Expired, not yet valid, or too long.
        assert!(d.check(&roots(), NOW + 91 * 86_400).is_err());
        let mut early = d.clone();
        early.delegation = build::delegation(
            &DEV_ROOT_SEED,
            &pk(&DEV_DIRECTORY_SEED),
            NOW + 10,
            NOW + 1000,
        );
        assert!(early.check(&roots(), NOW).is_err());
        let mut long = d.clone();
        long.delegation = build::delegation(
            &DEV_ROOT_SEED,
            &pk(&DEV_DIRECTORY_SEED),
            NOW - 10,
            NOW - 10 + 121 * 86_400,
        );
        assert!(long.check(&roots(), NOW).is_err());
        // A directory signed by a key other than the delegated one.
        let mut other = d.clone();
        other.directory = build::directory(&seed(6), 7, NOW - 100, vec![], vec![], None);
        assert!(other.check(&roots(), NOW).is_err());
    }

    #[test]
    fn an_expired_directory_is_stale_not_refused() {
        let d = signed(vec![cert(1, 1.0)], vec![]);
        let later = d.check(&roots(), NOW + 20 * 86_400).unwrap();
        assert!(later.stale);
        // Certificates are judged at the directory's issue, so the nodes stay usable.
        assert_eq!(later.nodes.len(), 1);
    }

    #[test]
    fn revoked_forged_and_damaged_certificates_are_left_out() {
        let forged = build::node_cert(
            &seed(7),
            &pk(&seed(2)),
            "https://203.0.113.6:7443",
            &[9; 32],
            1.0,
            8,
            NOW + 86_400,
        );
        let bad_url = build::node_cert(
            &DEV_DIRECTORY_SEED,
            &pk(&seed(3)),
            "https://x.example/path",
            &[9; 32],
            1.0,
            8,
            NOW + 86_400,
        );
        let zero = cert(4, 0.0);
        let old = build::node_cert(
            &DEV_DIRECTORY_SEED,
            &pk(&seed(5)),
            "https://203.0.113.7:7443",
            &[9; 32],
            1.0,
            8,
            NOW - 200,
        );
        let d = signed(
            vec![
                cert(1, 1.0),
                forged,
                bad_url,
                zero,
                old,
                cert(6, 1.0),
                cert(1, 1.0),
            ],
            vec![hex::encode(pk(&seed(6)))],
        );
        let ok = d.check(&roots(), NOW).unwrap();
        assert_eq!(
            ok.nodes.iter().map(|n| n.node.clone()).collect::<Vec<_>>(),
            vec![hex::encode(pk(&seed(1)))]
        );
        assert_eq!(ok.refused.len(), 6);
    }

    #[test]
    fn node_addresses_are_only_https_host_port() {
        for good in [
            "https://203.0.113.5:7443",
            "https://node.example.org",
            "https://[2001:db8::1]:443",
            "https://a-b.c:1",
        ] {
            assert!(node_url_ok(good), "{good}");
        }
        for bad in [
            "http://1.2.3.4:80",
            "https://u@h:1",
            "https://h:1/x",
            "https://h:1?x",
            "https://h:0",
            "https://h:70000",
            "https://",
            "https://h:",
            "https://[::1]x",
            "https://h#a",
        ] {
            assert!(!node_url_ok(bad), "{bad}");
        }
    }

    #[test]
    fn object_keys_are_exactly_kdns() {
        let h = "ab".to_string() + &"0".repeat(62);
        for good in [
            format!("chunks/ab/{h}"),
            format!("packs/{h}"),
            format!("manifests/{h}.kdnm"),
            format!("catalog/{h}"),
            format!("img/{h}"),
            format!("keys/{h}"),
        ] {
            assert!(is_object_key(&good), "{good}");
        }
        for bad in [
            format!("chunks/cd/{h}"),
            format!("packs/{h}/"),
            format!("packs/../{h}"),
            format!("PACKS/{h}"),
            format!("packs/{}", h.to_uppercase()),
            "packs/".into(),
            format!("manifests/{h}"),
            format!("other/{h}"),
        ] {
            assert!(!is_object_key(&bad), "{bad}");
        }
        let bytes = b"cover";
        let key = format!("img/{}", hex::encode(sha256(bytes)));
        assert!(object_matches(&key, bytes));
        assert!(!object_matches(&key, b"other"));
        assert!(!object_matches(
            &format!("packs/{}", hex::encode(sha256(bytes))),
            bytes
        ));
    }

    #[test]
    fn placement_is_stable_weighted_and_spread() {
        let nodes: Vec<([u8; 32], f64)> = (1..=10u8).map(|n| (pk(&seed(n)), 1.0)).collect();
        let a = holders("packs/x", &nodes, 3);
        assert_eq!(a.len(), 3);
        assert_eq!(a, holders("packs/x", &nodes, 3));
        // Order of the list does not matter.
        let mut rev = nodes.clone();
        rev.reverse();
        assert_eq!(a, holders("packs/x", &rev, 3));
        // Taking a node away moves only what it held.
        let without: Vec<_> = nodes.iter().filter(|(k, _)| *k != a[0]).cloned().collect();
        assert_eq!(holders("packs/x", &without, 2), a[1..].to_vec());
        // Weight: a node with 4x the weight gets about 4x the objects.
        let mut weighted = nodes.clone();
        weighted[0].1 = 4.0;
        let mut first = 0;
        for i in 0..4000 {
            if holders(&format!("packs/{i}"), &weighted, 1)[0] == weighted[0].0 {
                first += 1;
            }
        }
        // 4 of 13 shares: about 1230 of 4000.
        assert!((1000..1450).contains(&first), "{first}");
        // Unusable weights hold nothing.
        assert!(holders("k", &[(pk(&seed(1)), 0.0), (pk(&seed(2)), f64::NAN)], 3).is_empty());
    }

    #[test]
    fn unit_hash_is_strictly_inside() {
        for i in 0..1000 {
            let u = unit_hash(&format!("k{i}"), &[i as u8; 32]);
            assert!(u > 0.0 && u < 1.0);
        }
    }

    #[test]
    fn passes_check_offline() {
        let keys = [pk(&DEV_DIRECTORY_SEED)];
        let env = build::pass(&DEV_DIRECTORY_SEED, &pk(&seed(8)), NOW + 100);
        assert!(Pass::check(&env, &keys, NOW).is_ok());
        assert!(Pass::check(&env, &keys, NOW + 101).is_err());
        assert!(Pass::check(&env, &[pk(&seed(1))], NOW).is_err());
        let header = Pass::header(&env);
        assert_eq!(Pass::from_header(&header), Some(env));
        assert!(Pass::from_header("Bearer x").is_none());
    }

    #[test]
    fn receipts_are_signed_by_the_session() {
        let env = Receipt::sign(
            "ab",
            vec![ReceiptObject {
                key: "packs/x".into(),
                bytes: 5,
            }],
            NOW,
            &seed(8),
        )
        .unwrap();
        let r: Receipt = env.open(&[pk(&seed(8))], "receipt").unwrap();
        assert_eq!(r.objects[0].bytes, 5);
    }

    #[test]
    fn key_bundles_open_only_with_their_key() {
        let key = [7u8; 32];
        let bk = BundleKey {
            id: hex::encode(&sha256(&key)[..8]),
            key: hex::encode(key),
            not_after: NOW,
        };
        let bundle = KeyBundle {
            t: "key-bundle".into(),
            v: 1,
            seq: 3,
            games: [("half-life".to_string(), "1".repeat(64))].into(),
        };
        let sealed = bundle.seal(&key, [1; 24]).unwrap();
        assert_eq!(
            KeyBundle::open(&sealed, std::slice::from_ref(&bk)).unwrap(),
            bundle
        );
        let other = [8u8; 32];
        let wrong = BundleKey {
            id: hex::encode(&sha256(&other)[..8]),
            key: hex::encode(other),
            not_after: NOW,
        };
        assert!(KeyBundle::open(&sealed, &[wrong]).is_err());
        // A key whose id was swapped is not used.
        let lying = BundleKey {
            id: bk.id.clone(),
            key: hex::encode(other),
            not_after: NOW,
        };
        assert!(KeyBundle::open(&sealed, &[lying]).is_err());
        let mut damaged = sealed.clone();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        assert!(KeyBundle::open(&damaged, &[bk]).is_err());
    }

    #[test]
    fn app_updates_backups_and_signers_read() {
        let h = "a".repeat(64);
        for good in [format!("app/{h}"), format!("backup/{h}")] {
            assert!(is_object_key(&good), "{good}");
        }
        assert!(
            !is_object_key(&format!("app/{h}/x"))
                && !is_object_key("backup/")
                && !is_object_key(&format!("apps/{h}"))
        );
        let bytes = b"update";
        let key = format!("app/{}", hex::encode(sha256(bytes)));
        assert!(object_matches(&key, bytes) && !object_matches(&key, b"other"));
        let release = serde_json::json!({"version": "0.5.0", "pub_date": "2026-12-27T00:00:00Z", "notes": "", "object": key, "size": 6, "signature": "sig"});
        let root = Envelope::sign(
            &serde_json::json!({"t": "catalog-root", "v": 1, "seq": 1, "issued": NOW - 50, "index": format!("catalog/{h}"), "images": 0,
                "apps": {"desktop": {"windows-x86_64": release, "linux-x86_64": {"version": "0.5.0", "object": "packs/x"}}}, "backup_index": format!("backup/{h}")}),
            &DEV_DIRECTORY_SEED,
        )
        .unwrap();
        let dir = pk(&DEV_DIRECTORY_SEED);
        let signed = SignedDirectory {
            directory: Envelope::sign(
                &serde_json::json!({"t": "directory", "v": 1, "seq": 2, "issued": NOW - 100, "expires": NOW + 86_400, "replicas": 3, "catalog": root, "signers": ["https://dl.kryo.to/nodes/sign"]}),
                &DEV_DIRECTORY_SEED,
            )
            .unwrap(),
            delegation: build::delegation(&DEV_ROOT_SEED, &dir, NOW - 1000, NOW + 1000),
            delegations: vec![],
        };
        let checked = signed.check(&roots(), NOW).unwrap();
        assert_eq!(
            checked.directory.signers,
            vec!["https://dl.kryo.to/nodes/sign".to_string()]
        );
        let c = checked.catalog.unwrap();
        assert_eq!(
            c.app_release("desktop", "windows-x86_64")
                .map(|r| r.version.as_str()),
            Some("0.5.0")
        );
        // Not an app/ object: not offered.
        assert!(c.app_release("desktop", "linux-x86_64").is_none());
        assert!(c.app_release("forge", "windows-x86_64").is_none());
        assert_eq!(c.backup_index, Some(format!("backup/{h}")));
        // A root without them still reads (older directories).
        let d = signed_with_catalog(None);
        assert!(d.check(&roots(), NOW).unwrap().directory.signers.is_empty());
    }

    fn signed_with_catalog(catalog: Option<Envelope>) -> SignedDirectory {
        let dir = pk(&DEV_DIRECTORY_SEED);
        SignedDirectory {
            directory: build::directory(&DEV_DIRECTORY_SEED, 7, NOW - 100, vec![], vec![], catalog),
            delegation: build::delegation(&DEV_ROOT_SEED, &dir, NOW - 1000, NOW + 1000),
            delegations: vec![],
        }
    }

    #[test]
    fn a_delegation_of_exactly_120_days_holds() {
        let dir = pk(&DEV_DIRECTORY_SEED);
        let ok = build::delegation(&DEV_ROOT_SEED, &dir, NOW - 10, NOW - 10 + 120 * 86_400);
        assert_eq!(delegated_key(&ok, &roots(), NOW), Ok(dir));
        let long = build::delegation(&DEV_ROOT_SEED, &dir, NOW - 10, NOW - 9 + 120 * 86_400);
        assert!(delegated_key(&long, &roots(), NOW).is_err());
        // Backwards is not a delegation either.
        let backwards = build::delegation(&DEV_ROOT_SEED, &dir, NOW + 10, NOW - 10);
        assert!(delegated_key(&backwards, &roots(), NOW).is_err());
    }

    #[test]
    fn the_development_root_is_for_debug_builds_only() {
        // `cargo test --release` runs this with debug assertions off.
        assert_eq!(
            trusted_roots().contains(&pk(&DEV_ROOT_SEED)),
            cfg!(debug_assertions)
        );
        assert_eq!(dev_root_allowed(), cfg!(debug_assertions));
        for k in ROOT_KEYS {
            assert!(trusted_roots().contains(k));
        }
    }

    #[test]
    fn canonical_json_is_javascripts() {
        // Keys by UTF-16 code units (U+FF5E sorts after U+1F600's surrogates),
        // whole floats as integers, no spaces, strings escaped as JSON.stringify does.
        let v = serde_json::json!({"b": 1.0, "a": [2.5, -0.0, 3], "\u{ff5e}": "x", "\u{1f600}": "\n\u{1}/é", "A": null, "t": true});
        assert_eq!(canonical_json(&v), "{\"A\":null,\"a\":[2.5,0,3],\"b\":1,\"t\":true,\"\u{1f600}\":\"\\n\\u0001/é\",\"\u{ff5e}\":\"x\"}");
    }

    #[test]
    fn a_node_cert_without_public_tls_reads_as_false() {
        let d = signed(vec![cert(1, 1.0)], vec![]);
        assert!(!d.check(&roots(), NOW).unwrap().nodes[0].public_tls);
        let public = Envelope::sign(
            &serde_json::json!({"t": "node-cert", "v": 1, "node": hex::encode(pk(&seed(2))), "keeper": "k", "url": "https://n.example.org", "tls_spki_sha256": hex::encode([9u8; 32]), "region": "eu", "weight": 500, "max_players": 8, "not_after": NOW + 86_400, "public_tls": true}),
            &DEV_DIRECTORY_SEED,
        )
        .unwrap();
        let d = signed(vec![public], vec![]);
        let n = &d.check(&roots(), NOW).unwrap().nodes[0];
        assert!(n.public_tls);
        assert_eq!(n.weight, 500.0);
    }

    #[test]
    fn served_reports_and_node_requests_sign_with_the_node_key() {
        let node = seed(4);
        let pass = build::pass(&DEV_DIRECTORY_SEED, &pk(&seed(8)), NOW + 100);
        let id = Pass::id(&pass).unwrap();
        let env = Served::sign(
            &node,
            "2026-12-26",
            vec![ServedPass {
                pass: id.clone(),
                bytes: 10,
                objects: 1,
            }],
        )
        .unwrap();
        let s: Served = env.open(&[pk(&node)], "served").unwrap();
        assert_eq!(
            (s.node, s.passes[0].pass.clone()),
            (hex::encode(pk(&node)), id)
        );
        let header = NodeRequest::header(&node, "POST", "/api/nodes/served", NOW, b"{}").unwrap();
        let env: Envelope = serde_json::from_slice(&b64().decode(header).unwrap()).unwrap();
        let r: NodeRequest = env.open(&[pk(&node)], "node-request").unwrap();
        assert_eq!(r.body_sha256, hex::encode(sha256(b"{}")));
    }

    #[test]
    fn a_guest_pass_says_so() {
        let env = Envelope::sign(&serde_json::json!({"t": "pass", "v": 1, "account": "b".repeat(64), "session": hex::encode(pk(&seed(8))), "not_after": NOW + 10, "guest": true}), &DEV_DIRECTORY_SEED).unwrap();
        assert!(
            Pass::check(&env, &[pk(&DEV_DIRECTORY_SEED)], NOW)
                .unwrap()
                .guest
        );
        // The header is base64url, no JSON in the clear.
        assert!(!Pass::header(&env).contains('{'));
    }

    /// Every envelope kryo.to's tests made (`nodes-envelope-fixture.json`,
    /// copied from `kryo.to/lib/nodes/`), when the file is here: each one's
    /// signature holds over the bytes as received, its payload is the
    /// canonical form this module writes, and a signed directory in it checks
    /// out against the development root.
    #[test]
    fn the_sites_envelopes_open() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/nodes-envelope-fixture.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            eprintln!("tests/nodes-envelope-fixture.json is not here yet: skipped");
            return;
        };
        let file: Value = serde_json::from_str(&text).expect("the fixture is JSON");
        fn walk(v: &Value, found: &mut Vec<Value>) {
            match v {
                Value::Object(m) => {
                    found.push(v.clone());
                    m.values().for_each(|x| walk(x, found));
                }
                Value::Array(a) => a.iter().for_each(|x| walk(x, found)),
                _ => {}
            }
        }
        let mut objects = Vec::new();
        walk(&file, &mut objects);
        let mut envelopes = 0;
        for o in &objects {
            if let Ok(env) = serde_json::from_value::<Envelope>(o.clone()) {
                let Some(signer) = env.signer() else { continue };
                let bytes = env
                    .verified_bytes(&[signer])
                    .unwrap_or_else(|e| panic!("an envelope by {}: {e}", env.key));
                let payload: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(
                    canonical_json(&payload).as_bytes(),
                    &bytes[..],
                    "the site's canonical form differs"
                );
                assert!(payload["t"].is_string() && payload["v"] == 1);
                envelopes += 1;
            }
            if let Ok(env) = serde_json::from_value::<Envelope>(o.clone()) {
                if let Some(signer) = env.signer() {
                    let payload: Value = serde_json::from_slice(&env.verified_bytes(&[signer]).unwrap()).unwrap();
                    if payload["t"] == "node-cert" {
                        let cert: NodeCert = serde_json::from_value(payload.clone()).expect("the site's node-cert reads");
                        assert_eq!(cert.problem(), None, "the site's {} certificate is usable", cert.kind);
                        assert_eq!(cert.is_sharer(), payload["kind"] == "sharer");
                    }
                    if payload["t"] == "sharer-shard" {
                        let shard = SharerShard::check(&env, &[signer]).expect("the site's shard opens");
                        assert!(!shard.releases.is_empty());
                        for r in shard.releases.keys() {
                            assert_eq!(shard.holders(r).len(), shard.releases[r].len());
                        }
                    }
                }
            }
            if let Ok(signed) = serde_json::from_value::<SignedDirectory>(o.clone()) {
                let issued = serde_json::from_slice::<Value>(
                    &b64().decode(&signed.directory.payload).unwrap(),
                )
                .unwrap()["issued"]
                    .as_u64()
                    .unwrap();
                signed
                    .check(&roots(), issued)
                    .expect("the site's directory checks out");
            }
        }
        assert!(envelopes > 0, "no envelope in the fixture");
    }

    /// The vectors file the TypeScript placement must pass too.
    #[test]
    fn vectors_match() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/nodes-vectors.json");
        let text = std::fs::read_to_string(&path).expect("tests/nodes-vectors.json");
        let file: Value = serde_json::from_str(&text).unwrap();
        let cases = file["cases"].as_array().unwrap();
        assert!(cases.len() >= 30);
        for case in cases {
            let nodes: Vec<([u8; 32], f64)> = case["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| {
                    (
                        key_from_hex(n["node"].as_str().unwrap()).unwrap(),
                        n["weight"].as_f64().unwrap(),
                    )
                })
                .collect();
            let replicas = case["replicas"].as_u64().unwrap() as usize;
            let key = case["key"].as_str().unwrap();
            let got: Vec<String> = holders(key, &nodes, replicas)
                .iter()
                .map(hex::encode)
                .collect();
            let want: Vec<String> = case["holders"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            assert_eq!(got, want, "{}", case["name"]);
        }
    }

    /// `KRYOTO_WRITE_NODES_VECTORS=1 cargo test -p kryoto-depot nodes::tests::write_vectors -- --ignored`
    /// writes the vectors file from this implementation.
    #[test]
    #[ignore]
    fn write_vectors() {
        if std::env::var("KRYOTO_WRITE_NODES_VECTORS").is_err() {
            return;
        }
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/nodes-vectors.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vectors()).unwrap();
    }

    /// The cases: node keys are the public halves of seeds `[n; 32]`.
    fn vectors() -> String {
        let h = |s: &str| hex::encode(sha256(s.as_bytes()));
        let keys = [
            format!("packs/{}", h("a")),
            format!("chunks/{}", {
                let n = h("b");
                format!("{}/{}", &n[..2], n)
            }),
            format!("manifests/{}.kdnm", h("c")),
            format!("catalog/{}", h("d")),
            format!("img/{}", h("e")),
            format!("keys/{}", h("f")),
        ];
        let weights: [&[f64]; 6] = [
            &[1.0],
            &[1.0, 1.0],
            &[1.0, 1.0, 1.0],
            &[1.0, 2.0, 3.0, 4.0, 5.0],
            &[0.5, 0.25, 8.0, 1.0, 1.0, 1.0, 2.5],
            &[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        ];
        let mut cases = Vec::new();
        let mut i = 0;
        for (wi, ws) in weights.iter().enumerate() {
            for (ki, key) in keys.iter().enumerate() {
                // Six weight sets by six keys, with replicas varying: 36 cases.
                let replicas = [1usize, 3, 3, 2, 5, 16][(wi + ki) % 6];
                let nodes: Vec<([u8; 32], f64)> = ws
                    .iter()
                    .enumerate()
                    .map(|(n, w)| (pk(&seed(n as u8 + 1 + wi as u8 * 16)), *w))
                    .collect();
                let got = holders(key, &nodes, replicas);
                cases.push(serde_json::json!({
                    "name": format!("case {i}: {} nodes, replicas {replicas}, {}", ws.len(), key.split('/').next().unwrap()),
                    "key": key,
                    "replicas": replicas,
                    "nodes": nodes.iter().map(|(k, w)| serde_json::json!({"node": hex::encode(k), "weight": w})).collect::<Vec<_>>(),
                    "scores": nodes.iter().map(|(k, w)| serde_json::json!({"node": hex::encode(k), "unit": unit_hash(key, k), "score": score(key, k, *w)})).collect::<Vec<_>>(),
                    "holders": got.iter().map(hex::encode).collect::<Vec<_>>(),
                }));
                i += 1;
            }
        }
        let file = serde_json::json!({
            "about": "Kryoto Nodes placement vectors (NODES-SPEC.md). Written by kryoto-depot's nodes::tests::write_vectors from the Rust reference implementation; kryo.to's lib/nodes/place.ts must give the same holders. h = first 8 bytes of SHA-256(UTF-8 key || 32-byte node public key), big-endian; x = h >> 11; unit = (x + 0.5) / 2^53; score = -weight / ln(unit); holders = the `replicas` highest scores, highest first, equal scores by public key (hex) ascending. Node keys are the Ed25519 public halves of seeds [n; 32]. `scores` are informative; compare `holders`.",
            "cases": cases,
        });
        serde_json::to_string_pretty(&file).unwrap() + "\n"
    }
}
