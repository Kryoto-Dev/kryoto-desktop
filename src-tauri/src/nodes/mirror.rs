//! The catalog's copy on the nodes (NODES-SPEC.md, "The whole catalog when
//! kryo.to is down"; CONTRACT.md, "Catalog").
//!
//! The directory names the newest catalog root; the root names the index
//! (`catalog/<sha>`), the index names a shard per game and per page and maps
//! every picture's address to an `img/<sha>` object. Every object is named by
//! the SHA-256 of its bytes and checked against it before it is used or kept,
//! whoever served it: the nodes that hold it by placement first, then kryo.to's
//! `GET /api/nodes/o/<key>`.
//!
//! Kept on disk under `<app data>/nodes/objects/`: the index, the shards of
//! the games in the Library and the pages (all fetched by [`sync`]), and any
//! shard opened since; shards the current index no longer names are removed.
//! Pictures are not kept here: they go into the art cache (art.rs), which
//! asks [`image_for_url`] when a picture's own address does not answer.
//!
//! The shell asks the `nodes_catalog_*` commands only when kryo.to does not
//! answer (src/lib/node-catalog.ts); everything here is read-only.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kryoto_depot::nodes::{is_object_key, object_matches};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};

/// A picture with no address of its own (a cover only the index names) is
/// asked for under this host; art.rs sends it here. `.invalid` never resolves.
pub const IMAGE_HOST: &str = "node-img.kryoto.invalid";

/// The biggest object read: a catalog shard or index, a key bundle, a picture.
const MAX_OBJECT: usize = 64 << 20;
/// The biggest JSON a catalog object unpacks to.
const MAX_JSON: usize = 256 << 20;
/// The biggest app update taken.
const MAX_APP: usize = 1 << 30;
/// Holders asked for one object before kryo.to.
const HOLDERS_ASKED: usize = 3;

fn dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("nodes").join("objects"))
}

/// `catalog/<sha>` -> `<dir>/catalog/<sha>`; only hash-named objects.
fn file_of<R: Runtime>(app: &AppHandle<R>, key: &str) -> Option<PathBuf> {
    hash_named(key).then(|| dir(app)).flatten().map(|d| d.join(key))
}

fn hash_named(key: &str) -> bool {
    is_object_key(key) && ["catalog/", "img/", "keys/"].iter().any(|p| key.starts_with(p))
}

/// Whether the object is on this PC.
pub fn has_index<R: Runtime>(app: &AppHandle<R>, key: &str) -> bool {
    file_of(app, key).is_some_and(|f| f.is_file())
}

/// One hash-named object (`catalog/`, `img/`, `keys/`): from this PC, else
/// the nodes, else kryo.to; checked against its name, and kept unless it is a picture.
pub async fn object<R: Runtime>(app: &AppHandle<R>, key: &str) -> Result<Vec<u8>, String> {
    if !hash_named(key) {
        return Err("not an object of the catalog".into());
    }
    let file = file_of(app, key);
    if let Some(f) = file.clone() {
        let k = key.to_string();
        let kept = tauri::async_runtime::spawn_blocking(move || std::fs::read(&f).ok().filter(|b| object_matches(&k, b))).await.ok().flatten();
        if let Some(bytes) = kept {
            return Ok(bytes);
        }
    }
    let bytes = fetch(app, key).await?;
    if !key.starts_with("img/") {
        if let Some(f) = file {
            let b = bytes.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                if let Some(parent) = f.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let tmp = f.with_extension("part");
                if std::fs::write(&tmp, &b).and_then(|()| std::fs::rename(&tmp, &f)).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            })
            .await;
        }
    }
    Ok(bytes)
}

async fn read_capped(res: reqwest::Response, cap: usize) -> Result<Vec<u8>, String> {
    if res.content_length().is_some_and(|n| n > cap as u64) {
        return Err("too big".into());
    }
    let mut res = res;
    let mut out = Vec::new();
    loop {
        match tokio::time::timeout(Duration::from_secs(30), res.chunk()).await {
            Err(_) => return Err("no data".into()),
            Ok(Err(e)) => return Err(crate::logging::why(&e)),
            Ok(Ok(None)) => return Ok(out),
            Ok(Ok(Some(piece))) => out.extend_from_slice(&piece),
        }
        if out.len() > cap {
            return Err("too big".into());
        }
    }
}

/// From the holders, best first, then kryo.to. A holder that sends other
/// bytes is reported and dropped like a damaged chunk.
async fn fetch<R: Runtime>(app: &AppHandle<R>, key: &str) -> Result<Vec<u8>, String> {
    fetch_capped(app, key, MAX_OBJECT).await
}

/// An app update (`app/<sha>`) from the nodes that hold it, checked by its
/// hash; never kept here (the updater takes it from memory).
pub async fn app_file<R: Runtime>(app: &AppHandle<R>, key: &str) -> Result<Vec<u8>, String> {
    if !key.starts_with("app/") || !is_object_key(key) {
        return Err("not an app update".into());
    }
    let from_nodes = match fetch_capped(app, key, MAX_APP).await {
        Ok(bytes) => return Ok(bytes),
        Err(e) => e,
    };
    // No node sent it: a Mocha link from the directory's signers.
    let links = super::sign_links(app, &[key.to_string()]).await.map_err(|_| from_nodes.clone())?;
    let url = links.get(key).ok_or(from_nodes)?;
    let client = crate::net::builder().timeout(Duration::from_secs(600)).build().map_err(|e| e.to_string())?;
    let res = client.get(url).send().await.map_err(|e| crate::logging::why(&e))?;
    if !res.status().is_success() {
        return Err(format!("Kryoto's storage answered {}", res.status().as_u16()));
    }
    let bytes = read_capped(res, MAX_APP).await?;
    if !object_matches(key, &bytes) {
        return Err("Kryoto's storage sent another file than the one asked for".into());
    }
    Ok(bytes)
}

async fn fetch_capped<R: Runtime>(app: &AppHandle<R>, key: &str, cap: usize) -> Result<Vec<u8>, String> {
    if let Some(held) = super::directory::current().filter(|_| super::enabled(app)) {
        let pass = super::pass::header();
        for node in held.checked.holders(key).into_iter().filter(|n| !super::source::is_dropped(&n.node)).take(HOLDERS_ASKED) {
            let Some(client) = super::source::client_of(node) else { continue };
            let mut req = client.get(format!("{}/o/{key}", node.url.trim_end_matches('/'))).timeout(Duration::from_secs(60));
            if let Some(p) = &pass {
                req = req.header(reqwest::header::AUTHORIZATION, p);
            }
            let res = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    super::source::failed(&node.node, &crate::logging::why(&e));
                    continue;
                }
            };
            if res.status().as_u16() != 200 {
                continue;
            }
            match read_capped(res, cap).await {
                Ok(bytes) if object_matches(key, &bytes) => return Ok(bytes),
                Ok(_) => super::source::report_damaged(app, &node.node, key),
                Err(e) => super::source::failed(&node.node, &e),
            }
        }
    }
    let endpoint = crate::settings::catalog_endpoint(&crate::settings::load(app));
    let url = format!("{endpoint}/api/nodes/o/{key}");
    let client = crate::net::kryoto_tls(&url, crate::net::builder()).timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    let res = client.get(&url).send().await.map_err(|e| format!("Could not reach kryo.to: {}", crate::logging::why(&e)))?;
    if !res.status().is_success() {
        return Err(format!("kryo.to answered {}", res.status().as_u16()));
    }
    let bytes = read_capped(res, cap).await?;
    if !object_matches(key, &bytes) {
        return Err("kryo.to sent another object than the one asked for".into());
    }
    Ok(bytes)
}

/// A `catalog/` object as JSON: zstd-compressed UTF-8 JSON.
pub fn unpack(bytes: &[u8]) -> Result<Value, String> {
    let mut out = Vec::new();
    let decoder = zstd::stream::read::Decoder::new(bytes).map_err(|e| e.to_string())?;
    use std::io::Read as _;
    decoder.take(MAX_JSON as u64 + 1).read_to_end(&mut out).map_err(|_| "the catalog's copy does not unpack".to_string())?;
    if out.len() > MAX_JSON {
        return Err("the catalog's copy is too big".into());
    }
    serde_json::from_slice(&out).map_err(|_| "the catalog's copy does not read".to_string())
}

async fn catalog_json<R: Runtime>(app: &AppHandle<R>, key: &str) -> Result<Value, String> {
    if !key.starts_with("catalog/") {
        return Err("not a catalog object".into());
    }
    let bytes = object(app, key).await?;
    tauri::async_runtime::spawn_blocking(move || unpack(&bytes)).await.map_err(|e| e.to_string())?
}

/* ── the index ─────────────────────────────────────────────── */

/// The index in use, read once per root.
struct IndexGameRow {
    slug: String,
    title: String,
    shard: String,
    cover: Option<String>,
    developer: Option<String>,
    year: Option<i64>,
    nsfw: bool,
    adult_blur: bool,
    updated_at: Value,
    size_bytes: Option<u64>,
}

struct Index {
    key: String,
    seq: u64,
    issued: u64,
    games: Vec<IndexGameRow>,
    shards: HashMap<String, String>,
    pages: HashMap<String, String>,
    orderings: Orderings,
    /// address -> `img/<sha>`
    images: HashMap<String, String>,
    /// `img/<sha>` -> the address it stands for.
    urls: HashMap<String, String>,
}

static INDEX: Mutex<Option<Arc<Index>>> = Mutex::new(None);

/// The index the held directory's catalog root names.
async fn index<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<Index>> {
    let held = super::directory::current()?;
    let root = held.checked.catalog.clone()?;
    if let Some(i) = INDEX.lock().unwrap_or_else(|p| p.into_inner()).clone().filter(|i| i.key == root.index) {
        return Some(i);
    }
    let json = match catalog_json(app, &root.index).await {
        Ok(j) if j["t"] == "catalog-index" && j["v"] == 1 => j,
        Ok(_) => {
            crate::logging::warn("nodes", "the catalog's index is not an index");
            return None;
        }
        Err(e) => {
            crate::logging::info("nodes", &format!("the catalog's index: {e}"));
            return None;
        }
    };
    let i = Arc::new(index_from_json(root.index.clone(), root.seq, root.issued, json));
    *INDEX.lock().unwrap_or_else(|p| p.into_inner()) = Some(i.clone());
    Some(i)
}

fn index_from_json(key: String, seq: u64, issued: u64, json: Value) -> Index {
    let urls = json["images"].as_object().map(|m| m.iter().filter_map(|(url, k)| Some((k.as_str()?.to_string(), url.clone()))).collect()).unwrap_or_default();
    let images = json["images"].as_object().map(|m| m.iter().filter_map(|(url, k)| Some((url.clone(), k.as_str()?.to_string()))).collect()).unwrap_or_default();
    let games: Vec<IndexGameRow> = json["games"].as_array().map(|a| a.iter().filter_map(|g| {
        Some(IndexGameRow {
            slug: g["slug"].as_str()?.to_string(),
            title: g["title"].as_str().unwrap_or_default().to_string(),
            shard: g["shard"].as_str().unwrap_or_default().to_string(),
            cover: g["cover"].as_str().map(str::to_string),
            developer: g["developer"].as_str().map(str::to_string),
            year: g["year"].as_i64(),
            nsfw: g["nsfw"].as_bool().unwrap_or(false),
            adult_blur: g["adult_blur"].as_bool().or_else(|| g["adultBlur"].as_bool()).unwrap_or(false),
            updated_at: g.get("updated_at").or_else(|| g.get("updatedAt")).cloned().unwrap_or(Value::Null),
            size_bytes: g["size_bytes"].as_u64().or_else(|| g["sizeBytes"].as_u64()),
        })
    }).collect()).unwrap_or_default();
    let shards = games.iter().filter(|g| g.shard.starts_with("catalog/") && is_object_key(&g.shard)).map(|g| (g.slug.clone(), g.shard.clone())).collect();
    let pages = json["pages"].as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default();
    let o = &json["orderings"];
    let orderings = Orderings { popular: slugs(&o["popular"]), new: slugs(&o["new"]), updated: slugs(&o["updated"]) };
    Index { key, seq, issued, games, shards, pages, orderings, images, urls }
}

fn shard_of<'a>(index: &'a Index, slug: &str) -> Option<&'a str> {
    index.shards.get(slug).map(String::as_str)
}

/// A picture's address for the shell: its own, else one art.rs sends here.
fn picture_url(index: &Index, key: Option<&str>) -> Option<String> {
    let key = key.filter(|k| k.starts_with("img/") && is_object_key(k))?;
    Some(index.urls.get(key).cloned().unwrap_or_else(|| format!("https://{IMAGE_HOST}/{key}")))
}

/// A picture the art cache could not fetch from its own address.
pub async fn image_for_url<R: Runtime>(app: &AppHandle<R>, url: &str) -> Option<Vec<u8>> {
    let parsed = url::Url::parse(url).ok()?;
    let key = if parsed.host_str() == Some(IMAGE_HOST) {
        parsed.path().trim_start_matches('/').to_string()
    } else {
        if !super::enabled(app) {
            return None;
        }
        let index = index(app).await?;
        index.images.get(url)?.clone()
    };
    if !key.starts_with("img/") {
        return None;
    }
    object(app, &key).await.ok()
}

/* ── keeping it up to date ─────────────────────────────────── */

/// The index, the Library's games' shards and the pages, ahead of a day
/// kryo.to is down; what the index no longer names goes.
pub async fn sync<R: Runtime>(app: &AppHandle<R>) {
    let Some(index) = index(app).await else { return };
    let library: HashSet<String> = crate::library::load(app).map(|g| g.iter().filter_map(|g| g.slug.clone()).collect()).unwrap_or_default();
    let mut wanted: Vec<String> = library.iter().filter_map(|s| shard_of(&index, s).map(str::to_string)).collect();
    wanted.extend(index.pages.values().filter(|k| k.starts_with("catalog/") && is_object_key(k)).cloned());
    // The key bundle, when this PC can open it: installs with kryo.to down.
    if let Some(keys) = super::directory::current().and_then(|h| h.checked.catalog.as_ref().and_then(|c| c.keys.clone())) {
        if !super::vault::read().bundle_keys.is_empty() {
            wanted.push(keys);
        }
    }
    for key in &wanted {
        if crate::system::EXITING.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        if !has_index(app, key) {
            if let Err(e) = object(app, key).await {
                crate::logging::info("nodes", &format!("the catalog's copy: {key}: {e}"));
            }
        }
    }
    // Shards and bundles nothing names any more.
    let mut named: HashSet<String> = index.shards.values().cloned().collect();
    named.insert(index.key.clone());
    named.extend(wanted);
    if let Some(d) = dir(app) {
        let _ = tauri::async_runtime::spawn_blocking(move || {
            for prefix in ["catalog", "keys"] {
                for entry in std::fs::read_dir(d.join(prefix)).into_iter().flatten().flatten() {
                    let key = format!("{prefix}/{}", entry.file_name().to_string_lossy());
                    if !named.contains(&key) {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
        })
        .await;
    }
}

/* ── for the shell ─────────────────────────────────────────── */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexGame {
    pub slug: String,
    pub title: String,
    pub cover: Option<String>,
    pub nsfw: bool,
    pub adult_blur: bool,
    pub updated_at: Value,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Orderings {
    pub popular: Vec<String>,
    pub new: Vec<String>,
    pub updated: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogIndex {
    pub seq: u64,
    pub issued: u64,
    pub games: Vec<IndexGame>,
    pub orderings: Orderings,
    pub pages: Vec<String>,
}

fn slugs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn index_out(index: &Index) -> CatalogIndex {
    let games = index.games.iter().map(|g| IndexGame {
        slug: g.slug.clone(),
        title: if g.title.is_empty() { g.slug.clone() } else { g.title.clone() },
        cover: picture_url(index, g.cover.as_deref()),
        nsfw: g.nsfw,
        adult_blur: g.adult_blur,
        updated_at: g.updated_at.clone(),
        size_bytes: g.size_bytes,
    }).collect();
    CatalogIndex {
        seq: index.seq,
        issued: index.issued,
        games,
        orderings: index.orderings.clone(),
        pages: index.pages.keys().cloned().collect(),
    }
}

/// The index for the Store's copy; None when there is no copy (nodes off, no directory).
#[tauri::command]
pub async fn nodes_catalog_index(app: AppHandle) -> Option<CatalogIndex> {
    if !super::enabled(&app) {
        return None;
    }
    index(&app).await.map(|i| index_out(&i))
}

/// One game's page as kryo.to's public routes give it to a guest, from the copy.
#[tauri::command]
pub async fn nodes_catalog_game(app: AppHandle, slug: String) -> Option<Value> {
    if !super::enabled(&app) {
        return None;
    }
    let index = index(&app).await?;
    let key = shard_of(&index, &slug)?.to_string();
    let mut shard = match catalog_json(&app, &key).await {
        Ok(s) => s,
        Err(e) => {
            crate::logging::info("nodes", &format!("the copy of {slug}: {e}"));
            return None;
        }
    };
    if shard["t"] != "catalog-game" || shard["slug"].as_str() != Some(slug.as_str()) {
        crate::logging::warn("nodes", &format!("the copy of {slug} is another game's"));
        return None;
    }
    let obj = shard.as_object_mut()?;
    obj.insert("issued".into(), index.issued.into());
    // The listing Desktop installs from is /downloads; an older copy names it `releases`.
    if !obj.contains_key("downloads") {
        let r = obj.get("releases").cloned().unwrap_or(Value::Null);
        obj.insert("downloads".into(), r);
    }
    Some(shard)
}

/// The game's listing (`/api/games/<slug>/downloads` as a guest) from the copy: installs with kryo.to down.
pub async fn listing<R: Runtime>(app: &AppHandle<R>, slug: &str) -> Option<Value> {
    if !super::enabled(app) {
        return None;
    }
    let index = index(app).await?;
    let key = shard_of(&index, slug)?.to_string();
    let shard = catalog_json(app, &key).await.ok()?;
    if shard["slug"].as_str() != Some(slug) {
        return None;
    }
    let l = shard.get("downloads").filter(|v| !v.is_null()).or_else(|| shard.get("releases")).cloned()?;
    let l = if l.is_array() { serde_json::json!({ "releases": l }) } else { l };
    (l["releases"].is_array() || l["hashes"].is_array()).then_some(l)
}

/// A page (`collections`, `requests`, `faq`, `help`) from the copy.
#[tauri::command]
pub async fn nodes_catalog_page(app: AppHandle, kind: String) -> Option<Value> {
    if !super::enabled(&app) {
        return None;
    }
    let index = index(&app).await?;
    let key = index.pages.get(kind.as_str())?.clone();
    let page = catalog_json(&app, &key).await.ok()?;
    Some(serde_json::json!({ "issued": index.issued, "data": page.get("data").cloned().unwrap_or(page) }))
}

/// One hit, as kryo.to's `/api/games/search` answers (src/lib/catalog-search.ts).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hit {
    pub slug: String,
    pub title: String,
    pub developer: Option<String>,
    pub year: Option<i64>,
    pub cover_vertical: Option<String>,
    pub cover: Option<String>,
    pub nsfw: bool,
}

fn fold(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How well `title` (folded) answers `query` (folded): lower is better.
fn rank(title: &str, slug: &str, query: &str) -> Option<u8> {
    if title == query {
        Some(0)
    } else if title.starts_with(query) {
        Some(1)
    } else if title.split(' ').any(|w| w.starts_with(query)) {
        Some(2)
    } else if title.contains(query) {
        Some(3)
    } else if query.split(' ').all(|w| title.contains(w)) {
        Some(4)
    } else if slug.replace('-', " ").contains(query) {
        Some(5)
    } else {
        None
    }
}

/// Search the copy's index: titles and slugs, best match first, popular before the rest.
fn search(index: &Index, query: &str, limit: usize) -> Vec<Hit> {
    let q = fold(query);
    if q.is_empty() {
        return Vec::new();
    }
    let popular: HashMap<&str, usize> = index.orderings.popular.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let mut hits: Vec<(u8, usize, Hit)> = index.games
        .iter()
        .filter_map(|g| {
            let slug = g.slug.as_str();
            let title = if g.title.is_empty() { slug } else { g.title.as_str() };
            let r = rank(&fold(title), slug, &q)?;
            let cover = picture_url(index, g.cover.as_deref());
            Some((
                r,
                popular.get(slug).copied().unwrap_or(usize::MAX),
                Hit {
                    slug: slug.to_string(),
                    title: title.to_string(),
                    developer: g.developer.clone(),
                    year: g.year,
                    cover_vertical: cover.clone(),
                    cover,
                    nsfw: g.nsfw,
                },
            ))
        })
        .collect();
    hits.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then_with(|| a.2.title.cmp(&b.2.title)));
    hits.into_iter().take(limit.clamp(1, 100)).map(|(_, _, h)| h).collect()
}

#[tauri::command]
pub async fn nodes_catalog_search(app: AppHandle, query: String, limit: Option<usize>) -> Vec<Hit> {
    if !super::enabled(&app) {
        return Vec::new();
    }
    match index(&app).await {
        Some(i) => search(&i, &query, limit.unwrap_or(6)),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(v: &Value) -> Vec<u8> {
        zstd::bulk::compress(serde_json::to_vec(v).unwrap().as_slice(), 3).unwrap()
    }

    fn index() -> Index {
        let cover = format!("img/{}", "c".repeat(64));
        let lone = format!("img/{}", "d".repeat(64));
        let json = serde_json::json!({
            "t": "catalog-index", "v": 1, "seq": 4, "issued": 100,
            "games": [
                {"slug": "half-life", "title": "Half-Life", "cover": cover, "nsfw": false, "adult_blur": false, "updated_at": 5, "size_bytes": 10, "shard": format!("catalog/{}", "a".repeat(64))},
                {"slug": "half-life-2", "title": "Half-Life 2", "cover": lone, "nsfw": false, "shard": format!("catalog/{}", "b".repeat(64))},
                {"slug": "portal", "title": "Portal", "cover": null, "nsfw": true, "shard": format!("catalog/{}", "e".repeat(64))},
            ],
            "orderings": {"popular": ["half-life-2", "portal", "half-life"], "new": [], "updated": []},
            "pages": {"faq": format!("catalog/{}", "f".repeat(64))},
            "images": {"https://kryo.to/covers/hl.jpg": cover},
        });
        index_from_json("catalog/x".into(), 4, 100, json)
    }

    #[test]
    fn catalog_objects_unpack_and_refuse_junk() {
        let v = serde_json::json!({"t": "catalog-game", "v": 1, "slug": "x"});
        assert_eq!(unpack(&pack(&v)).unwrap(), v);
        assert!(unpack(b"not zstd").is_err());
    }

    #[test]
    fn the_index_reads_for_the_shell() {
        let i = index();
        let out = index_out(&i);
        assert_eq!(out.games.len(), 3);
        // A cover with an address keeps it (the art cache knows it); one without gets the nodes' own.
        assert_eq!(out.games[0].cover.as_deref(), Some("https://kryo.to/covers/hl.jpg"));
        assert_eq!(out.games[1].cover, Some(format!("https://{IMAGE_HOST}/img/{}", "d".repeat(64))));
        assert_eq!(out.games[2].cover, None);
        assert!(out.games[2].nsfw);
        assert_eq!(out.pages, vec!["faq".to_string()]);
        assert_eq!(out.orderings.popular[0], "half-life-2");
        assert_eq!(shard_of(&i, "portal"), Some(format!("catalog/{}", "e".repeat(64)).as_str()));
        assert_eq!(shard_of(&i, "nope"), None);
    }

    #[test]
    fn search_finds_titles_best_first() {
        let i = index();
        let hits = search(&i, "half life", 10);
        // The exact title first, though the other is more popular.
        assert_eq!(hits.iter().map(|h| h.slug.as_str()).collect::<Vec<_>>(), vec!["half-life", "half-life-2"]);
        assert_eq!(search(&i, "PORT", 10)[0].slug, "portal");
        assert_eq!(search(&i, "life 2", 10)[0].slug, "half-life-2");
        assert!(search(&i, "", 10).is_empty());
        assert!(search(&i, "zelda", 10).is_empty());
        assert_eq!(search(&i, "half", 1).len(), 1);
    }

    #[test]
    fn only_hash_named_objects_are_kept() {
        assert!(hash_named(&format!("img/{}", "a".repeat(64))));
        assert!(!hash_named(&format!("packs/{}", "a".repeat(64))));
        assert!(!hash_named("catalog/../x"));
    }
}
