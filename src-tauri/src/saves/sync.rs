//! Backing saves up and putting them back.
//!
//! - **When a game closes** (a little after, as games write on the way out):
//!   what the tracer saw is learned from, then the saves are backed up if they
//!   changed since this PC last synced.
//! - **Before a game starts**: if another PC backed up since, and nothing
//!   changed here, its saves are put here; if both changed, the player picks.
//!   Offline, or slow: the game starts as it is.
//! - **Every restore** first packs what is on this PC into a local backup, so
//!   nothing a restore replaces is lost.
//!
//! kryo.to checks every backup: the account's perk and space, the bytes'
//! size and MD5, and that this PC had the newest version as its parent
//! (otherwise it answers with a conflict rather than overwrite another PC's).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use kryoto_saves::bundle::{self, BundleFile, Manifest, Packing, RegValue};
use kryoto_saves::decide::{decide, Action, Base};
use kryoto_saves::fit::{self, Fit, Limits};
use kryoto_saves::scan::{collect, Collected, HashCache, MAX_FILES};
use kryoto_saves::Rule;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::api::{self, Api, ApiError};
use super::{account, game_data, identity, load_rules, load_state, locations, now, roots, save_rules, save_state, update_account, GameState};
use crate::library::LibraryGame;

/// A backup's size limit before kryo.to has said the account's.
pub const DEFAULT_MAX_BACKUP: u64 = 100 << 20;
/// How long Play waits to hear from kryo.to before starting the game anyway.
const LAUNCH_CHECK: Duration = Duration::from_secs(6);
/// How long a question waits for the player before the game starts as it is.
const ASK_FOR: Duration = Duration::from_secs(600);
/// How long community rules are kept before asking kryo.to again.
const COMMUNITY_FRESH: u64 = 7 * 24 * 3600;

/// Games busy backing up or restoring: one thing at a time each.
static BUSY: Mutex<Option<HashSet<String>>> = Mutex::new(None);

struct Busy(String);

impl Busy {
    fn take(id: &str) -> Result<Busy, String> {
        let mut set = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        let set = set.get_or_insert_with(HashSet::new);
        if !set.insert(id.to_string()) {
            return Err("This game's saves are already being synced.".into());
        }
        Ok(Busy(id.to_string()))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        if let Some(set) = BUSY.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            set.remove(&self.0);
        }
    }
}

/// How far a backup or restore is, for the game page (`cloud-saves-progress`):
/// the phase (`scanning`, `packing`, `uploading`, `checking`, `downloading`,
/// `restoring`, then `done`) and bytes done of bytes in all, 0 of 0 when it
/// cannot be counted. A big backup takes minutes; without this it looked stuck.
/// Sent at most about eight times a second, at once when the phase changes,
/// and `done` when it is dropped, however the work ended.
pub(crate) struct Progress<R: Runtime> {
    app: AppHandle<R>,
    id: String,
    last: std::sync::Arc<Mutex<(&'static str, Option<std::time::Instant>)>>,
    owner: bool,
}

impl<R: Runtime> Progress<R> {
    fn new(app: &AppHandle<R>, id: &str) -> Self {
        Progress { app: app.clone(), id: id.to_string(), last: Default::default(), owner: true }
    }

    /// A copy to hand to other threads; only the first says `done`.
    fn share(&self) -> Self {
        Progress { app: self.app.clone(), id: self.id.clone(), last: self.last.clone(), owner: false }
    }

    fn report(&self, phase: &'static str, done: u64, total: u64) {
        let now = std::time::Instant::now();
        {
            let Ok(mut last) = self.last.lock() else { return };
            let due = last.0 != phase || (total > 0 && done >= total) || last.1.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(125));
            if !due {
                return;
            }
            *last = (phase, Some(now));
        }
        let _ = self.app.emit("cloud-saves-progress", json!({ "gameId": self.id, "phase": phase, "done": done, "total": total }));
    }
}

impl<R: Runtime> Drop for Progress<R> {
    fn drop(&mut self) {
        if self.owner {
            let _ = self.app.emit("cloud-saves-progress", json!({ "gameId": self.id, "phase": "done", "done": 0, "total": 0 }));
        }
    }
}

fn game<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<LibraryGame, String> {
    crate::library::load(app)?.iter().find(|g| g.id == id).cloned().ok_or_else(|| "That game is no longer in the library.".to_string())
}

fn running<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> bool {
    let ours = app.try_state::<crate::library::Running>().is_some_and(|r| r.0.lock().map(|m| m.contains_key(&game.id)).unwrap_or(false));
    ours || crate::handoff::find_in_folder(Path::new(&game.install_dir), 0, &HashSet::new()).is_some()
}

fn notice<R: Runtime>(app: &AppHandle<R>, title: &str, body: &str, game: &LibraryGame) {
    let _ = app.emit("notify", crate::downloads::Notice::new(title, body, Some(game.id.clone())));
}

/* ── this PC's saves ────────────────────────────────────────────────── */

pub(crate) struct Local {
    pub rules: Vec<Rule>,
    pub found: Collected,
    pub files: Vec<BundleFile>,
    pub registry: Vec<RegValue>,
    /// None when the game has no saves here.
    pub hash: Option<String>,
    /// Who made it, when not this PC (a backup another launcher left).
    pub machine: Option<String>,
}

/// What the game's saves are on this PC right now. Reads files (hashing only
/// changed ones), so call it off the main thread.
pub(crate) fn local<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, roots: &kryoto_saves::SaveRoots) -> Local {
    let (rules, found) = measure(app, game, roots);
    local_from(app, game, rules, found)
}

/// The game's save files on this PC and their sizes, from the folders'
/// listings alone (nothing is read). Blocking.
fn measure<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, roots: &kryoto_saves::SaveRoots) -> (Vec<Rule>, Collected) {
    let (rules, _) = locations(app, game, roots);
    let found = collect(&rules, roots, MAX_FILES);
    (rules, found)
}

/// [`local`] from what [`measure`] found: hashes changed files and reads
/// the registry values. Blocking.
///
/// A save that is there and cannot be read still counts, as one unlike any
/// backed up: taken for missing it would let kryo.to's copy go over it, and
/// the saves would pass for backed up (`bundle::write_packed` then says why not).
fn local_from<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, rules: Vec<Rule>, found: Collected) -> Local {
    let cache_file = game_data(app, &game.id).map(|d| d.join("hashes.json"));
    let mut cache: HashCache = cache_file.as_ref().map(|f| super::read_json(f)).unwrap_or_default();
    let files: Vec<BundleFile> = found
        .files
        .iter()
        .filter_map(|f| {
            let sha256 = match cache.hash(f) {
                Ok(sha) => sha,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
                Err(_) => "unreadable".to_string(),
            };
            Some(BundleFile { root: f.root, path: f.path.clone(), size: f.size, sha256, mtime: f.mtime, rule: f.rule.clone() })
        })
        .collect();
    cache.retain(&found.files);
    if let Some(f) = &cache_file {
        let _ = super::write_json(f, &cache);
    }
    #[cfg(windows)]
    let registry = kryoto_saves::registry::read(&rules);
    #[cfg(not(windows))]
    let registry: Vec<RegValue> = Vec::new();
    let hash = (!files.is_empty() || !registry.is_empty()).then(|| bundle::content_hash(&files, &registry));
    Local { rules, found, files, registry, hash, machine: None }
}

/// This PC's name, as backups and cloud screenshots are labelled with it.
pub(crate) fn machine() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "This PC".into()).chars().take(60).collect()
}

fn template(game: &LibraryGame, local: &Local, parent: Option<String>) -> Manifest {
    let ident = identity(game);
    Manifest {
        game_key: ident.key,
        aliases: ident.aliases,
        title: game.title.clone(),
        rules: local.rules.clone(),
        registry: local.registry.clone(),
        steam_id: None,
        machine: local.machine.clone().unwrap_or_else(machine),
        created_at: now(),
        parent_version: parent,
        ..Default::default()
    }
}

/* ── the account ─────────────────────────────────────────────────────── */

pub(crate) fn remember_list<R: Runtime>(app: &AppHandle<R>, list: &api::List) {
    update_account(app, |a| {
        a.perk = Some(list.perk);
        a.perk_checked = now();
        a.allowance = Some(list.allowance.clone());
        a.usage = Some(list.usage.clone());
    });
}

pub(crate) async fn refresh_account<R: Runtime>(app: &AppHandle<R>) -> Result<(), ApiError> {
    let api = Api::new(app)?;
    match api.list().await {
        Ok(list) => {
            remember_list(app, &list);
            Ok(())
        }
        Err(ApiError::Off) => {
            update_account(app, |a| a.feature = false);
            Err(ApiError::Off)
        }
        Err(e) => Err(e),
    }
}

/// What kryo.to's answer means for this game's state and the account.
fn note_error<R: Runtime>(app: &AppHandle<R>, state: &mut GameState, e: &ApiError) {
    match e {
        ApiError::NoPerk => update_account(app, |a| {
            a.perk = Some(false);
            a.perk_checked = now();
        }),
        ApiError::Off => update_account(app, |a| a.feature = false),
        ApiError::Conflict(head) => {
            state.conflict = true;
            if let Some(h) = head {
                state.cloud_head = Some((**h).clone());
            }
        }
        ApiError::TooBig(_) => state.too_big = true,
        _ => {}
    }
    state.error = Some(e.to_string());
}

/* ── will it fit ─────────────────────────────────────────────────────── */

/// What one backup may be where the saves are kept.
pub(crate) fn limits<R: Runtime>(app: &AppHandle<R>) -> Limits {
    let a = account(app).allowance;
    let packed = a.as_ref().map(|a| a.max_backup_bytes).filter(|m| *m > 0).unwrap_or(DEFAULT_MAX_BACKUP);
    // A server that does not say (kryo.to before it took saves that pack
    // small) holds the save data to the packed cap as well.
    let raw = a.as_ref().map(|a| a.max_raw_bytes).filter(|m| *m > 0).unwrap_or(packed).max(packed);
    Limits { packed, raw }
}

/// Before anything is hashed or packed: whether these saves can fit. Only
/// saves over the cap are read, a few MB of them (fit::estimate); blocking.
fn size_check(found: &Collected, limits: Limits, state: &GameState) -> Fit {
    let raw = found.bytes;
    fit::judge(raw, limits, || {
        let guess = fit::estimate(&found.files);
        // Never kinder than what packing this game's saves small really did.
        match state.packed_small {
            Some((was, packed)) if was > 0 => guess.max((u128::from(raw) * u128::from(packed) / u128::from(was)) as u64),
            _ => guess,
        }
    })
}

/// How to pack, or why not to: saves that fit only packed small are packed
/// so once the player has said so for this game (`compress`). Pure.
fn packing(fit: Fit, compress: bool) -> Result<Packing, Fit> {
    match fit {
        Fit::Fits => Ok(Packing::Normal),
        Fit::Compress { .. } if compress => Ok(Packing::Small),
        other => Err(other),
    }
}

/// What the player reads when a backup was not started. Pure.
pub(crate) fn too_big_text(raw: u64, limits: Limits, fit: Fit) -> String {
    let size = crate::storage::human_size;
    match fit {
        Fit::Fits => String::new(),
        Fit::Compress { estimate } => format!("These saves are {}, over the {} a backup can be. Packed small they come to about {}, so they fit.", size(raw), size(limits.packed), size(estimate)),
        Fit::TooBig { estimate: Some(estimate) } => {
            format!("These saves are {}, over the {} a backup can be, and still about {} packed small. Nothing was packed or uploaded.", size(raw), size(limits.packed), size(estimate))
        }
        Fit::TooBig { estimate: None } => format!("These saves are {}. A backup holds at most {} of saves, even packed small. Nothing was packed or uploaded.", size(raw), size(limits.raw)),
    }
}

/// A backup not started because of its size: the game page says why and
/// offers what helps. A backup the player did not ask for says it once, as
/// a notice, until something changes.
fn stopped<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, state: &mut GameState, raw: u64, limits: Limits, fit: Fit, manual: bool) -> String {
    let compressible = matches!(fit, Fit::Compress { .. });
    let new = !state.too_big || state.compressible != compressible;
    let text = too_big_text(raw, limits, fit);
    state.too_big = true;
    state.compressible = compressible;
    state.packed_estimate = match fit {
        Fit::Compress { estimate } | Fit::TooBig { estimate: Some(estimate) } => Some(estimate),
        _ => None,
    };
    state.error = Some(text.clone());
    if !manual && new {
        let body = if compressible {
            format!("{}'s saves fit only packed small. Compress and back up on its page.", game.title)
        } else {
            format!("{}: {text}", game.title)
        };
        notice(app, "Saves too big to back up", &body, game);
    }
    crate::logging::info("saves", &format!("{}: not backed up, {raw} bytes of saves ({fit:?})", game.title));
    text
}

/* ── backing up ──────────────────────────────────────────────────────── */

/// Back a game's saves up. `manual` is the player pressing Back up now (it
/// always asks kryo.to); otherwise unchanged saves are left alone.
/// `compress` is the player pressing Compress and back up: this game's saves
/// are packed small from then on whenever only that fits.
///
/// Their size is checked first, from the folders' listings: saves that would
/// be refused are not hashed, packed or uploaded.
pub async fn backup<R: Runtime>(app: &AppHandle<R>, id: &str, manual: bool, compress: bool) -> Result<String, String> {
    if !super::enabled(app) {
        return Err("Cloud saves are off.".into());
    }
    let _busy = Busy::take(id)?;
    let game = game(app, id)?;
    let mut state = load_state(app, id);
    if compress && !state.compress {
        state.compress = true;
        save_state(app, id, &state);
    }
    let progress = Progress::new(app, id);
    progress.report("scanning", 0, 0);
    let roots = roots(app, &game);
    let limits = limits(app);
    let app2 = app.clone();
    let game2 = game.clone();
    let roots2 = roots.clone();
    let state2 = state.clone();
    let checked = tauri::async_runtime::spawn_blocking(move || {
        let (rules, found) = measure(&app2, &game2, &roots2);
        if found.truncated {
            return Err(None);
        }
        match packing(size_check(&found, limits, &state2), state2.compress) {
            Ok(packing) => Ok((local_from(&app2, &game2, rules, found), packing)),
            Err(fit) => Err(Some((found.bytes, fit))),
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    let (local, packing) = match checked {
        Ok(go) => go,
        Err(None) => {
            state.too_big = true;
            state.error = Some(format!("More than {MAX_FILES} save files. Take off a location that is not saves."));
            save_state(app, id, &state);
            return Err(state.error.clone().unwrap_or_default());
        }
        Err(Some((raw, fit))) => {
            let text = stopped(app, &game, &mut state, raw, limits, fit, manual);
            save_state(app, id, &state);
            let _ = app.emit("cloud-saves", super::status_of(app, &account(app)));
            return Err(text);
        }
    };
    let Some(hash) = local.hash.clone() else {
        return Ok("No saves found for this game yet.".into());
    };
    if !manual && state.base_hash.as_deref() == Some(hash.as_str()) && state.base_version.is_some() {
        return Ok("Already backed up.".into());
    }
    let result = upload(app, &game, &local, &mut state, &progress, packing).await;
    match &result {
        Ok(_) => {
            state.error = None;
            state.too_big = false;
            state.compressible = false;
            state.packed_estimate = None;
            state.conflict = false;
        }
        Err(e) => {
            note_error(app, &mut state, e);
            if matches!(e, ApiError::Conflict(_)) {
                notice(app, "Saves differ", &format!("{} has newer saves from another PC in {}. Pick which to keep on its page.", game.title, super::where_kept(app)), &game);
            }
        }
    }
    save_state(app, id, &state);
    let _ = app.emit("cloud-saves", super::status_of(app, &account(app)));
    match result {
        Ok(()) => {
            if manual {
                notice(app, "Saves backed up", &format!("{}'s saves are in {}.", game.title, super::where_kept(app)), &game);
            }
            Ok("Backed up.".into())
        }
        Err(e) => Err(e.to_string()),
    }
}

async fn upload<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, local: &Local, state: &mut GameState, progress: &Progress<R>, how: Packing) -> Result<(), ApiError> {
    let api = Api::new(app)?;
    refresh_community(app, game, &api).await;
    let dir = game_data(app, &game.id).ok_or_else(|| ApiError::Other("No app data folder.".into()))?;
    let out = dir.join("out.ksave");
    let tpl = template(game, local, state.base_version.clone());
    let files = local.found.files.clone();
    let out2 = out.clone();
    let packing = progress.share();
    let (manifest, written) = tauri::async_runtime::spawn_blocking(move || bundle::write_packed(&tpl, &files, &out2, how, &mut |done, total| packing.report("packing", done, total)))
        .await
        .map_err(|e| ApiError::Other(e.to_string()))?
        .map_err(ApiError::Other)?;
    if how == Packing::Small {
        // What packing small really did, for the next size check.
        state.packed_small = Some((local.found.bytes, written.size));
    }
    // Checked before anything is sent: a backup over the cap is not uploaded.
    let max = limits(app).packed;
    if written.size > max {
        let _ = std::fs::remove_file(&out);
        let size = crate::storage::human_size;
        return Err(ApiError::TooBig(match how {
            Packing::Small => format!("Packed small these saves still come to {}, over the {} a backup can be. Nothing was uploaded.", size(written.size), size(max)),
            Packing::Normal => format!("This game's saves are {} MB packed, over the {} MB a backup can be.", written.size.div_ceil(1 << 20), max >> 20),
        }));
    }
    let body = json!({
        "gameKey": manifest.game_key,
        "aliases": manifest.aliases,
        "slug": game.slug,
        "title": game.title,
        "size": written.size,
        "md5": written.md5,
        "sha256": written.sha256,
        "manifest": {
            "files": manifest.files.iter().map(|f| json!({ "root": f.root, "path": f.path, "size": f.size })).collect::<Vec<_>>(),
            "registry": manifest.registry.iter().map(|r| json!({ "root": "HKCU", "path": r.path, "name": r.name, "size": r.data.len() + r.name.len() + r.path.len() + 64 })).collect::<Vec<_>>(),
            "rules": manifest.rules,
            "contentHash": manifest.content_hash,
        },
        "machine": manifest.machine,
        "parentVersion": state.base_version,
    });
    progress.report("uploading", 0, written.size);
    let prepared = api.prepare(body).await?;
    let (uploading, size) = (progress.share(), written.size);
    let sent = api.upload(&prepared.url, &prepared.headers, &out, written.size, move |done| uploading.report("uploading", done, size)).await;
    let _ = std::fs::remove_file(&out);
    sent.map_err(ApiError::Other)?;
    progress.report("checking", 0, 0);
    let version = api.claim(&prepared.upload_id).await?;
    state.base_version = Some(version.id.clone());
    state.base_hash = Some(manifest.content_hash.clone());
    state.last_backup_at = Some(now());
    state.cloud_head = Some(version);
    update_account(app, |a| {
        a.perk = Some(true);
        a.last_sync = Some(now());
    });
    crate::logging::info("saves", &format!("{}: backed up ({} files, {} bytes)", game.title, manifest.files.len(), written.size));
    Ok(())
}

/* ── a game brought over from Hydra ─────────────────────────────────── */

/// Right after a game is brought over from Hydra: its saves become versions
/// here at once. First the backup Hydra left (Ludusavi's, under
/// `hydralauncher/Backups/<shop>-<objectId>`), as an older version of its own,
/// then the saves on this PC now, found the way every backup finds them.
/// Everything of Hydra's is only read. Returns how many versions were made.
pub async fn bring_from_hydra<R: Runtime>(app: &AppHandle<R>, id: &str, hydra_backup: Option<PathBuf>) -> Result<usize, String> {
    if !super::enabled(app) {
        return Ok(0);
    }
    let game = game(app, id)?;
    let roots = roots(app, &game);
    let mut made = 0;
    if let Some(dir) = hydra_backup.filter(|d| d.is_dir()) {
        let app2 = app.clone();
        let game2 = game.clone();
        let roots2 = roots.clone();
        let (limits, state) = (limits(app), load_state(app, id));
        let local = tauri::async_runtime::spawn_blocking(move || -> Option<(Local, Packing)> {
            let found: Vec<kryoto_saves::scan::Found> = kryoto_saves::ludusavi::game_folders(&dir).iter().flat_map(|f| kryoto_saves::ludusavi::files(f, &roots2).0).collect();
            if found.is_empty() {
                return None;
            }
            // Where Hydra's backup says the game saves becomes one of its
            // locations here, so every later backup includes it too.
            learn_folders(&app2, &game2.id, &found);
            let bytes = found.iter().map(|f| f.size).sum();
            let found = Collected { files: found, bytes, ..Default::default() };
            // Too big to keep as it is: the backup of the saves here now
            // (below) says so on the game's page.
            let packing = match packing(size_check(&found, limits, &state), state.compress) {
                Ok(p) => p,
                Err(fit) => {
                    crate::logging::warn("saves", &format!("{}: Hydra's backup is too big to keep ({bytes} bytes, {fit:?})", game2.title));
                    return None;
                }
            };
            let found = found.files;
            let files: Vec<BundleFile> = found
                .iter()
                .filter_map(|f| Some(BundleFile { root: f.root, path: f.path.clone(), size: f.size, sha256: kryoto_saves::scan::sha256_file(&f.abs).ok()?, mtime: f.mtime, rule: f.rule.clone() }))
                .collect();
            let hash = Some(bundle::content_hash(&files, &[]));
            let (rules, _) = locations(&app2, &game2, &roots2);
            Some((Local { rules, found: Collected { files: found, bytes, ..Default::default() }, files, registry: Vec::new(), hash, machine: Some("Hydra's backup".into()) }, packing))
        })
        .await
        .map_err(|e| e.to_string())?;
        if let Some((local, packing)) = local {
            let _busy = Busy::take(id)?;
            let progress = Progress::new(app, id);
            let mut state = load_state(app, id);
            match upload(app, &game, &local, &mut state, &progress, packing).await {
                Ok(()) => made += 1,
                Err(e) => crate::logging::warn("saves", &format!("{}: Hydra's backup was not kept: {e}", game.title)),
            }
            save_state(app, id, &state);
        }
    }
    // The saves here now; nothing new when they are what Hydra's backup held.
    if backup(app, id, false, false).await.is_ok_and(|m| m == "Backed up.") {
        made += 1;
    }
    let _ = app.emit("cloud-saves", super::status_of(app, &account(app)));
    Ok(made)
}

/// The folders a backup another launcher made holds files in, as locations
/// of the game (the innermost folders; one inside another counts once).
fn learn_folders<R: Runtime>(app: &AppHandle<R>, id: &str, found: &[kryoto_saves::scan::Found]) {
    let rules = folder_rules(found);
    if rules.is_empty() {
        return;
    }
    let mut stored = load_rules(app, id);
    for rule in rules {
        if !stored.player.iter().any(|r| r.key() == rule.key() || r.contains(&rule)) {
            stored.ignored.retain(|k| *k != rule.key());
            stored.player.push(rule);
        }
    }
    save_rules(app, id, &stored);
}

/// Each file's folder, as a rule, without folders inside another's. Pure.
pub(crate) fn folder_rules(found: &[kryoto_saves::scan::Found]) -> Vec<Rule> {
    let mut rules: Vec<Rule> = Vec::new();
    for f in found {
        let parent = f.path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
        if parent.is_empty() {
            continue;
        }
        let rule = Rule::files(f.root, parent, kryoto_saves::Source::Known);
        if rule.problem().is_none() && !rules.iter().any(|r| r.key() == rule.key()) {
            rules.push(rule);
        }
    }
    let all = rules.clone();
    rules.retain(|r| !all.iter().any(|o| o.key() != r.key() && o.contains(r)));
    rules
}

/* ── putting saves back ──────────────────────────────────────────────── */

/// Pack what is on this PC now into a local backup (kept `cloud_saves_keep_local`).
fn keep_local<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, local: &Local) -> Result<(), String> {
    if local.hash.is_none() {
        return Ok(());
    }
    let dir = game_data(app, &game.id).ok_or("No app data folder.")?.join("backups");
    let out = dir.join(format!("{}.ksave", now()));
    bundle::write(&template(game, local, None), &local.found.files, &out)?;
    super::prune_backups(app, &game.id, crate::settings::load(app).cloud_saves_keep_local as usize);
    Ok(())
}

/// Put a backup file's saves on this PC. Blocking.
fn put_back<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, file: &Path) -> Result<Manifest, String> {
    let manifest = bundle::verify(file)?;
    let roots = roots(app, game);
    // The rules it came with, so the next backup from here covers them too.
    let mut stored = load_rules(app, &game.id);
    for r in bundle::file_rules(&manifest).into_iter().chain(manifest.rules.iter().filter(|r| r.kind == kryoto_saves::Kind::Registry).cloned()) {
        if r.problem().is_none() && !stored.carried.iter().any(|c| c.key() == r.key()) && !stored.ignored.contains(&r.key()) {
            stored.carried.push(r);
        }
    }
    save_rules(app, &game.id, &stored);
    let now_here = local(app, game, &roots);
    keep_local(app, game, &now_here)?;
    let done = bundle::restore(file, &manifest, &roots, &now_here.found.files)?;
    crate::logging::info("saves", &format!("{}: restored {} files ({} removed, {} registry values)", game.title, done.written, done.removed, done.registry));
    Ok(manifest)
}

/// Download one of the account's backups and put it here.
async fn fetch_and_put<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, version_id: &str, progress: &Progress<R>) -> Result<Manifest, String> {
    progress.report("downloading", 0, 0);
    let api = Api::new(app).map_err(|e| e.to_string())?;
    let link = api.link(version_id).await.map_err(|e| e.to_string())?;
    let dir = game_data(app, &game.id).ok_or("No app data folder.")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("in.ksave");
    let max = account(app).allowance.map(|a| a.max_backup_bytes).filter(|m| *m > 0).unwrap_or(DEFAULT_MAX_BACKUP).max(link.size) + (1 << 20);
    let size = link.size;
    api.download(&link.url, &file, max, |done, total| progress.report("downloading", done, if size > 0 { size } else { total })).await?;
    progress.report("checking", 0, 0);
    let got = bundle::digest(&file)?;
    if !link.sha256.is_empty() && got.sha256 != link.sha256 {
        let _ = std::fs::remove_file(&file);
        return Err("The backup that came back is not the one that was kept. Nothing was changed.".into());
    }
    progress.report("restoring", 0, 0);
    let (app2, game2, file2) = (app.clone(), game.clone(), file.clone());
    let result = tauri::async_runtime::spawn_blocking(move || put_back(&app2, &game2, &file2)).await.map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&file);
    result
}

pub async fn restore_version<R: Runtime>(app: &AppHandle<R>, id: &str, version_id: &str) -> Result<String, String> {
    restore_checked(app, id, version_id, false).await
}

/// `prelaunch`: Play itself is asking, before the game starts. Play has
/// already marked the game as running then, so only a copy started outside
/// Kryoto counts.
async fn restore_checked<R: Runtime>(app: &AppHandle<R>, id: &str, version_id: &str, prelaunch: bool) -> Result<String, String> {
    if !super::account(app).feature {
        return Err("Cloud saves are not available on your account yet.".into());
    }
    let _busy = Busy::take(id)?;
    let game = game(app, id)?;
    let busy = if prelaunch { crate::handoff::find_in_folder(Path::new(&game.install_dir), 0, &HashSet::new()).is_some() } else { running(app, &game) };
    if busy {
        return Err("Close the game first.".into());
    }
    let progress = Progress::new(app, id);
    let manifest = fetch_and_put(app, &game, version_id, &progress).await?;
    // An older version put back is what this PC has now, but the next backup
    // still goes on top of the newest one: its parent is the head, not the
    // version restored (every place refuses a parent that is not the newest).
    let head = match Api::new(app) {
        Ok(api) => api.head(&identity(&game).key).await.ok().and_then(|h| h.head).map(|h| h.id),
        Err(_) => None,
    };
    let mut state = load_state(app, id);
    state.base_version = Some(head.unwrap_or_else(|| version_id.to_string()));
    state.base_hash = Some(manifest.content_hash);
    state.last_restore_at = Some(now());
    state.conflict = false;
    state.error = None;
    save_state(app, id, &state);
    Ok("Saves restored. What was here before is kept under Versions, On this PC.".into())
}

pub async fn restore_local<R: Runtime>(app: &AppHandle<R>, id: &str, file: &str) -> Result<String, String> {
    let _busy = Busy::take(id)?;
    let game = game(app, id)?;
    if running(app, &game) {
        return Err("Close the game first.".into());
    }
    if file.contains(['/', '\\']) || !file.ends_with(".ksave") {
        return Err("That is not one of this game's local backups.".into());
    }
    let path = game_data(app, id).ok_or("No app data folder.")?.join("backups").join(file);
    if !path.is_file() {
        return Err("That local backup is gone.".into());
    }
    let progress = Progress::new(app, id);
    progress.report("restoring", 0, 0);
    // Keep it out of the pruning a restore does, then put it back.
    let keep = path.with_extension("restoring");
    std::fs::copy(&path, &keep).map_err(|e| e.to_string())?;
    let (app2, game2, keep2) = (app.clone(), game.clone(), keep.clone());
    let result = tauri::async_runtime::spawn_blocking(move || put_back(&app2, &game2, &keep2)).await.map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&keep);
    result?;
    let _ = app.emit("cloud-saves-game", json!({ "gameId": id }));
    Ok("Saves put back from this PC's backup.".into())
}

/* ── questions for the player ────────────────────────────────────────── */

static PROMPTS: Mutex<Option<HashMap<String, mpsc::Sender<String>>>> = Mutex::new(None);

pub fn answer(id: &str, choice: &str) -> Result<(), String> {
    if !matches!(choice, "cloud" | "local" | "later") {
        return Err("Unknown choice.".into());
    }
    let tx = PROMPTS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(id)).ok_or("That question was already answered.")?;
    tx.send(choice.to_string()).map_err(|_| "That question was already answered.".to_string())
}

/// Ask the player (the shell shows it) and wait for the answer.
fn ask<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, kind: &str, head: &api::Version, local: &Local, state: &GameState) -> String {
    ask_with(
        app,
        game,
        json!({
            "gameId": game.id,
            "title": game.title,
            "kind": kind,
            "cloud": { "machine": head.machine, "createdAt": head.created_at, "size": head.size, "files": head.file_count },
            "local": { "files": local.files.len(), "bytes": local.found.bytes, "lastBackupAt": state.last_backup_at, "changedAt": local.files.iter().map(|f| f.mtime).max() },
        }),
    )
}

/// Show `prompt` (CloudSavesPrompt.tsx) and wait for the answer.
fn ask_with<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, prompt: serde_json::Value) -> String {
    let (tx, rx) = mpsc::channel();
    PROMPTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(game.id.clone(), tx);
    let _ = app.emit("cloud-saves-prompt", prompt);
    if let Some(w) = app.get_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    let choice = rx.recv_timeout(ASK_FOR).unwrap_or_else(|_| "later".into());
    if let Some(m) = PROMPTS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&game.id);
    }
    let _ = app.emit("cloud-saves-prompt-done", json!({ "gameId": game.id }));
    choice
}

/* ── before a game starts ────────────────────────────────────────────── */

/// The game's save folders as its rules name them, with every Steam id left
/// open: where saves filed under an id are looked for (steam_id.rs).
fn save_dirs<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> (Vec<PathBuf>, kryoto_saves::SaveRoots) {
    let mut r = roots(app, game);
    r.steam_id = None;
    let (rules, _) = locations(app, game, &r);
    let mut dirs: Vec<PathBuf> = rules.iter().flat_map(|rule| kryoto_saves::rules::expand(rule, &r)).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs.dedup();
    (dirs, r)
}

/// Where the account's Steam id is worth pinning: saves that follow the
/// player to other PCs (a supporter's account, a folder or own server of
/// theirs). A guest, or a player without the perk, keeps gbe_fork's own id.
fn pins_steam_id<R: Runtime>(app: &AppHandle<R>) -> bool {
    match super::target(app) {
        super::Target::Account => account(app).perk == Some(true),
        _ => true,
    }
}

/// Give gbe_fork the account's Steam id where the game has none set, so a game
/// that ties saves to the player's id finds them on every PC.
///
/// KB-0376: a game already played under the id gbe_fork made on this PC has
/// its saves under that id. They are copied across first (never moved); when
/// Kryoto cannot find the game's saves at all, the game keeps the id it has.
fn pin_steam_id<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, steam_id: &str) {
    let unpinned: Vec<PathBuf> = kryoto_saves::emulator::steam_settings_dirs(Path::new(&game.install_dir))
        .into_iter()
        .map(|dir| dir.join("configs.user.ini"))
        .filter(|file| {
            let text = std::fs::read(file).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            kryoto_saves::emulator::ini_get(&text, "user::general", "account_steamid").is_none()
        })
        .collect();
    if unpinned.is_empty() {
        return;
    }
    let (dirs, r) = save_dirs(app, game);
    let current = r.app_data.as_deref().and_then(super::steam_id::emulator_default);
    if let Some(old) = current.as_deref().filter(|old| *old != steam_id) {
        let played = game.playtime_seconds > 0 || game.last_played.is_some() || !super::steam_id::id_folders(&dirs).is_empty();
        if played && dirs.is_empty() {
            crate::logging::info("saves", &format!("{}: keeps the Steam id it plays as: its saves were not found, so they could not come along", game.title));
            return;
        }
        if played {
            match super::steam_id::carry(&dirs, old, steam_id) {
                Ok(0) => {}
                Ok(n) => {
                    crate::logging::info("saves", &format!("{}: copied {n} save folder(s) to the account's Steam id; the earlier ones are kept", game.title));
                    notice(app, &format!("{} saves came along", game.title), "They were copied to your account's Steam id, so the game finds them on every PC. The earlier copy is kept.", game);
                }
                Err(e) => {
                    crate::logging::warn("saves", &format!("{}: keeps the Steam id it plays as: {e}", game.title));
                    return;
                }
            }
        }
    }
    for file in unpinned {
        let text = std::fs::read(&file).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let next = crate::player_name::set_ini(&text, Some("user::general"), "account_steamid", steam_id, true);
        let _ = std::fs::write(&file, next);
    }
}

/// KB-0376, for players it already happened to: Kryoto pinned the game to the
/// account's id and its saves stayed under the earlier one. Play asks once
/// (until answered) whether to bring them over, backing up both folders first.
fn offer_stranded<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, steam_id: &str) {
    if super::steam_id::pinned(Path::new(&game.install_dir)).as_deref() != Some(steam_id) {
        return;
    }
    let mut state = load_state(app, &game.id);
    if state.id_moved_answered {
        return;
    }
    let (dirs, _) = save_dirs(app, game);
    let Some((from, to)) = super::steam_id::stranded(&dirs, steam_id) else { return };
    let side = |dir: &Path| {
        let (files, bytes, newest) = super::steam_id::measure(dir);
        json!({ "path": dir.display().to_string(), "files": files, "bytes": bytes, "changedAt": (newest > 0).then_some(newest) })
    };
    let choice = ask_with(app, game, json!({ "gameId": game.id, "title": game.title, "kind": "idMoved", "earlier": side(&from), "current": side(&to) }));
    match choice.as_str() {
        "bring" => {
            let Some(backup) = game_data(app, &game.id).map(|d| d.join(format!("id-backup-{}", now()))) else { return };
            match super::steam_id::bring_over(&from, &to, &backup) {
                Ok(()) => {
                    crate::logging::info("saves", &format!("{}: brought the earlier saves over from {}; both kept in {}", game.title, from.display(), backup.display()));
                    state.id_moved_answered = true;
                }
                Err(e) => crate::logging::warn("saves", &format!("{}: {e}", game.title)),
            }
        }
        "never" => state.id_moved_answered = true,
        _ => {}
    }
    save_state(app, &game.id, &state);
}

async fn refresh_community<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, api: &Api) {
    let mut stored = load_rules(app, &game.id);
    if now().saturating_sub(stored.community_at) < COMMUNITY_FRESH {
        return;
    }
    let ident = identity(game);
    if let Ok(map) = api.rules(&ident.aliases).await {
        stored.community = map.into_values().flatten().filter(|r| r.problem().is_none() && matches!(r.source, kryoto_saves::Source::Community | kryoto_saves::Source::Staff)).collect();
        stored.community_at = now();
        save_rules(app, &game.id, &stored);
    }
}

/// Run on Play, before the game starts (blocking; the launch thread waits).
pub fn before_launch<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) {
    if !super::enabled(app) {
        return;
    }
    if let Some(user) = account(app).username {
        let id = super::steam_id_for(&user);
        offer_stranded(app, game, &id);
        if pins_steam_id(app) {
            pin_steam_id(app, game, &id);
        }
    }
    let checked = tauri::async_runtime::block_on(async { tokio::time::timeout(LAUNCH_CHECK, check(app, game)).await });
    let (head, local) = match checked {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => return,
        Ok(Err(e)) => {
            if !matches!(e, ApiError::SignedOut | ApiError::Off | ApiError::NoPerk) {
                crate::logging::warn("saves", &format!("{}: could not check the cloud: {e}", game.title));
            }
            return;
        }
        Err(_) => {
            crate::logging::warn("saves", &format!("{}: kryo.to was too slow; starting with this PC's saves", game.title));
            return;
        }
    };
    let mut state = load_state(app, &game.id);
    let base = Base { version: state.base_version.clone(), hash: state.base_hash.clone() };
    let action = decide(local.hash.as_deref(), &base, Some(&head.id), head.content_hash().as_deref());
    state.cloud_head = Some(head.clone());
    let choice = match action {
        Action::Nothing => {
            // The same saves on both sides: remember the account's version.
            if state.base_version.as_deref() != Some(head.id.as_str()) && local.hash.is_some() && local.hash == head.content_hash() {
                state.base_version = Some(head.id.clone());
                state.base_hash = local.hash.clone();
            }
            save_state(app, &game.id, &state);
            return;
        }
        Action::Upload => {
            save_state(app, &game.id, &state);
            return;
        }
        Action::FastForward if crate::settings::load(app).cloud_saves_restore != "ask" => "cloud".to_string(),
        Action::FastForward => ask(app, game, "restore", &head, &local, &state),
        Action::Conflict => {
            state.conflict = true;
            save_state(app, &game.id, &state);
            ask(app, game, "conflict", &head, &local, &state)
        }
    };
    match choice.as_str() {
        "cloud" => {
            let result = tauri::async_runtime::block_on(restore_checked(app, &game.id, &head.id, true));
            match result {
                Ok(_) => notice(app, "Saves restored", &format!("{} has the saves from {}.", game.title, head.machine.as_deref().unwrap_or("your other PC")), game),
                Err(e) => {
                    let mut s = load_state(app, &game.id);
                    s.error = Some(e.clone());
                    save_state(app, &game.id, &s);
                    notice(app, "Saves could not be restored", &format!("{}: {e}", game.title), game);
                }
            }
        }
        "local" => {
            // This PC's become the newest: the next backup goes on top of the account's.
            let mut s = load_state(app, &game.id);
            s.base_version = Some(head.id.clone());
            s.conflict = false;
            save_state(app, &game.id, &s);
            let app2 = app.clone();
            let id = game.id.clone();
            tauri::async_runtime::spawn(async move {
                let _ = backup(&app2, &id, false, false).await;
            });
        }
        _ => {}
    }
}

/// The account's newest backup and this PC's saves, or None when the
/// account has none and there is nothing to compare.
async fn check<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Result<Option<(api::Version, Local)>, ApiError> {
    let api = Api::new(app)?;
    let ident = identity(game);
    let head = match api.head(&ident.key).await {
        Ok(h) => h,
        Err(ApiError::Off) => {
            update_account(app, |a| a.feature = false);
            return Err(ApiError::Off);
        }
        Err(e) => return Err(e),
    };
    update_account(app, |a| {
        a.perk = Some(head.perk);
        a.perk_checked = now();
        a.allowance = Some(head.allowance.clone());
    });
    refresh_community(app, game, &api).await;
    let Some(version) = head.head else { return Ok(None) };
    let roots = roots(app, game);
    let (app2, game2) = (app.clone(), game.clone());
    let local = tauri::async_runtime::spawn_blocking(move || local(&app2, &game2, &roots)).await.map_err(|e| ApiError::Other(e.to_string()))?;
    Ok(Some((version, local)))
}

/* ── after a game closes ─────────────────────────────────────────────── */

/// What the game's own files were found to mention, kept so the same folder
/// names are not searched for again until the game changes.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Mentions {
    fingerprint: String,
    found: Vec<String>,
    missing: Vec<String>,
}

/// Which of the folder names the session wrote in are named in the game's
/// own files (kryoto_saves::mentions): what ties a folder to the game when
/// nothing else does, with no administrator needed.
fn mentioned<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, names: Vec<String>) -> HashSet<String> {
    let files = kryoto_saves::mentions::game_files(Path::new(&game.install_dir));
    let fingerprint = {
        let newest = files.iter().filter_map(|(p, _)| std::fs::metadata(p).ok()?.modified().ok()).max().map(|t| t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)).unwrap_or(0);
        format!("{}:{}:{newest}", files.len(), files.iter().map(|(_, s)| s).sum::<u64>())
    };
    let cache_file = super::game_data(app, &game.id).map(|d| d.join("mentions.json"));
    let mut cache: Mentions = cache_file.as_ref().map(|f| super::read_json(f)).unwrap_or_default();
    if cache.fingerprint != fingerprint {
        cache = Mentions { fingerprint, ..Default::default() };
    }
    let unknown: Vec<String> = names.iter().filter(|n| !cache.found.contains(n) && !cache.missing.contains(n)).cloned().collect();
    if !unknown.is_empty() {
        let found = kryoto_saves::mentions::find(&files, &unknown, Duration::from_secs(25));
        for n in unknown {
            if found.contains(&n) {
                cache.found.push(n);
            } else {
                cache.missing.push(n);
            }
        }
        // Bounded: the oldest misses go first.
        let extra = cache.missing.len().saturating_sub(5_000);
        cache.missing.drain(..extra);
        if let Some(f) = &cache_file {
            let _ = super::write_json(f, &cache);
        }
    }
    let found: Vec<String> = names.into_iter().filter(|n| cache.found.contains(n)).collect();
    specific(app, game, found).into_iter().collect()
}

/// For each folder name, which other installed games' files were searched for
/// it and which of them mention it too. Kept for the PC: a name is looked up
/// once, not every session.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Baseline {
    names: BTreeMap<String, Seen>,
}

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Seen {
    checked: Vec<String>,
    mentioned_by: Vec<String>,
}

/// Other games searched per name, and how many of them may mention it before
/// it is a common word, not one game's folder.
const CONTROL_GAMES: usize = 8;
const COMMON_IN: usize = 2;

/// The names that belong to this game: a word other games' files contain
/// too (`client`, `cache`, `signal`) is in every game and says nothing.
fn specific<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, names: Vec<String>) -> Vec<String> {
    if names.is_empty() {
        return names;
    }
    let file = super::base_dir(app).map(|d| d.join("mention-baseline.json"));
    let mut base: Baseline = file.as_ref().map(|f| super::read_json(f)).unwrap_or_default();
    let others: Vec<LibraryGame> =
        crate::library::load(app).unwrap_or_else(|_| std::sync::Arc::new(Vec::new())).iter().filter(|g| g.id != game.id && !g.install_dir.is_empty() && Path::new(&g.install_dir).is_dir()).cloned().collect();
    let mut changed = false;
    for other in others.iter().take(CONTROL_GAMES * 2) {
        let todo: Vec<String> = names
            .iter()
            .filter(|n| base.names.get(*n).is_none_or(|s| s.checked.len() < CONTROL_GAMES && !s.checked.contains(&other.id) && s.mentioned_by.len() < COMMON_IN))
            .cloned()
            .collect();
        if todo.is_empty() {
            continue;
        }
        let files = kryoto_saves::mentions::game_files(Path::new(&other.install_dir));
        let found = kryoto_saves::mentions::find(&files, &todo, Duration::from_secs(6));
        for n in todo {
            let seen = base.names.entry(n.clone()).or_default();
            seen.checked.push(other.id.clone());
            if found.contains(&n) {
                seen.mentioned_by.push(other.id.clone());
            }
        }
        changed = true;
    }
    if changed {
        while base.names.len() > 20_000 {
            let Some(k) = base.names.keys().next().cloned() else { break };
            base.names.remove(&k);
        }
        if let Some(f) = &file {
            let _ = super::write_json(f, &base);
        }
    }
    names.into_iter().filter(|n| base.names.get(n).is_none_or(|s| s.mentioned_by.len() < COMMON_IN)).collect()
}

/// Learn where the game saved from what the tracer saw.
fn learn<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, obs: &kryoto_saves::trace::Observation, roots: &kryoto_saves::SaveRoots) {
    let ident = identity(game);
    let hints = super::hints(game, ident.appid.clone());
    let ignore = super::ignore_dirs(app, game);
    let precise = obs.traced.is_some();
    let mut obs = obs.clone();
    if !precise {
        let names = kryoto_saves::trace::names_to_check(&obs, roots, &hints, &ignore);
        if !names.is_empty() {
            obs.mentioned = mentioned(app, game, names);
        }
    }
    let obs = &obs;
    let raw = kryoto_saves::trace::candidates(obs, roots, &hints, &ignore, &|_| false);
    let noise_path = super::noise_file(app);
    let mut noise: super::Noise = noise_path.as_ref().map(|p| super::read_json(p)).unwrap_or_default();
    for c in &raw {
        let ids = noise.0.entry(c.rule.key()).or_default();
        if !ids.contains(&game.id) {
            ids.push(game.id.clone());
        }
    }
    while noise.0.len() > 20_000 {
        let Some(k) = noise.0.keys().next().cloned() else { break };
        noise.0.remove(&k);
    }
    if let Some(p) = &noise_path {
        let _ = super::write_json(p, &noise);
    }
    let noisy = |r: &Rule| noise.0.get(&r.key()).is_some_and(|ids| ids.iter().any(|g| *g != game.id));
    let mut stored = load_rules(app, &game.id);
    // A location Windows saw this game write is its own, whatever other
    // games did: noise only ever drops what the smart tracer guessed.
    stored.detected.retain(|d| !noisy(&d.rule) || d.accepted || d.traced);
    let t = now();
    let kept: Vec<_> = raw.into_iter().filter(|c| (precise && c.rule.kind == kryoto_saves::Kind::Files) || !noisy(&c.rule)).collect();
    if precise {
        stored.precise_sessions += 1;
        stored.precise_next = false;
        stored.precise_found |= kept.iter().any(|c| c.rule.kind == kryoto_saves::Kind::Files);
    }
    for c in kept {
        let reasons: Vec<String> = c.reasons.iter().map(|r| r.to_string()).collect();
        let traced = precise && c.rule.kind == kryoto_saves::Kind::Files;
        match stored.detected.iter_mut().find(|d| d.rule.key() == c.rule.key()) {
            Some(d) => {
                d.traced |= traced;
                d.sessions += 1;
                // Seen again in another session: more sure each time, up to twice.
                d.score = d.score.max(c.score) + if d.sessions <= 3 { 10 } else { 0 };
                d.files = c.files;
                d.last_seen = t;
                for r in reasons {
                    if !d.reasons.contains(&r) {
                        d.reasons.push(r);
                    }
                }
            }
            None => stored.detected.push(super::Detected { rule: c.rule, score: c.score, sessions: 1, files: c.files, last_seen: t, reasons, accepted: false, reported: false, traced }),
        }
    }
    stored.detected.sort_by_key(|d| std::cmp::Reverse((d.traced, d.score)));
    stored.detected.truncate(40);
    let fresh: Vec<(Rule, bool)> =
        stored.detected.iter().filter(|d| d.trusted() && !d.reported && kryoto_saves::trace::shareable(&d.rule)).map(|d| (d.rule.clone(), d.traced)).collect();
    save_rules(app, &game.id, &stored);
    crate::logging::info(
        "saves",
        &format!("{}: {} save location(s) seen this session{}", game.title, stored.detected.iter().filter(|d| d.last_seen == t).count(), if precise { " (precise)" } else { "" }),
    );
    if !fresh.is_empty() && crate::settings::load(app).cloud_saves_share {
        let app2 = app.clone();
        let id = game.id.clone();
        let key = ident.key.clone();
        tauri::async_runtime::spawn(async move {
            let Ok(api) = Api::new(&app2) else { return };
            // Found precisely counts for more on kryo.to: sent on its own.
            let mut sent: Vec<String> = Vec::new();
            for traced in [true, false] {
                let rules: Vec<Rule> = fresh.iter().filter(|(_, t)| *t == traced).map(|(r, _)| r.clone()).collect();
                if !rules.is_empty() && api.report_rules(&key, &rules, traced).await.is_ok() {
                    sent.extend(rules.iter().map(Rule::key));
                }
            }
            let mut stored = load_rules(&app2, &id);
            for d in stored.detected.iter_mut() {
                if sent.contains(&d.rule.key()) {
                    d.reported = true;
                }
            }
            save_rules(&app2, &id, &stored);
        });
    }
}

/// Run when a game has closed: learn from the session, then back up.
pub fn after_exit<R: Runtime>(app: AppHandle<R>, game_id: String, tracer: Option<super::tracer::Tracer>) {
    tauri::async_runtime::spawn(async move {
        let app2 = app.clone();
        let prepared = tauri::async_runtime::spawn_blocking(move || {
            let Ok(game) = game(&app2, &game_id) else { return None };
            match tracer {
                Some(t) => {
                    let roots = t.roots.clone();
                    let obs = t.finish(Duration::from_secs(20));
                    learn(&app2, &game, &obs, &roots);
                }
                // Games often write their save on the way out.
                None => std::thread::sleep(Duration::from_secs(5)),
            }
            Some(game)
        })
        .await
        .ok()
        .flatten();
        let Some(game) = prepared else { return };
        let _ = app.emit("cloud-saves-game", json!({ "gameId": game.id }));
        if !super::enabled(&app) || !crate::settings::load(&app).cloud_saves_on_exit || account(&app).perk == Some(false) {
            return;
        }
        // Started again in the meantime: the next close backs it up.
        if running(&app, &game) {
            return;
        }
        if let Err(e) = backup(&app, &game.id, false, false).await {
            crate::logging::warn("saves", &format!("{}: {e}", game.title));
            let mut state = load_state(&app, &game.id);
            state.owed = true;
            save_state(&app, &game.id, &state);
        }
    });
}

/// Backups that did not get through when their game closed, now that kryo.to
/// answers (health.rs). A conflict or a save too big waits for the player.
pub fn catch_up<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        if !super::enabled(&app) || !crate::settings::load(&app).cloud_saves_on_exit || account(&app).perk == Some(false) {
            return;
        }
        let Ok(games) = crate::library::load(&app) else { return };
        for game in games.iter() {
            let state = load_state(&app, &game.id);
            if !state.owed || state.conflict || state.too_big || running(&app, game) {
                continue;
            }
            match backup(&app, &game.id, false, false).await {
                Ok(_) => {
                    let mut state = load_state(&app, &game.id);
                    state.owed = false;
                    save_state(&app, &game.id, &state);
                    crate::logging::info("saves", &format!("{}: caught up", game.title));
                    let _ = app.emit("cloud-saves-game", json!({ "gameId": game.id }));
                }
                Err(e) => crate::logging::warn("saves", &format!("{}: still owed: {e}", game.title)),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::folder_rules;
    use kryoto_saves::scan::Found;
    use kryoto_saves::Root;

    fn found(root: Root, path: &str) -> Found {
        Found { root, path: path.into(), abs: Default::default(), size: 1, mtime: 0, rule: String::new() }
    }

    #[test]
    fn a_launchers_backup_teaches_the_folders_once() {
        let rules = folder_rules(&[
            found(Root::SavedGames, "Hades/Profile1.sav"),
            found(Root::SavedGames, "Hades/Profile2.sav"),
            found(Root::SavedGames, "Hades/Backups/Profile1.bak"),
            found(Root::GameDir, "saves/slot1.sav"),
            // A file straight in a root names no folder of the game's own.
            found(Root::Documents, "loose.sav"),
        ]);
        let got: Vec<(Root, &str)> = rules.iter().map(|r| (r.root, r.path.as_str())).collect();
        assert_eq!(got, vec![(Root::SavedGames, "Hades"), (Root::GameDir, "saves")]);
    }

    mod size {
        use super::super::{packing, size_check, too_big_text, GameState};
        use kryoto_saves::bundle::Packing;
        use kryoto_saves::fit::{Fit, Limits};
        use kryoto_saves::scan::{Collected, Found};
        use kryoto_saves::Root;

        const MB: u64 = 1 << 20;
        const LIMITS: Limits = Limits { packed: 100 * MB, raw: 400 * MB };

        #[test]
        fn saves_that_fit_only_packed_small_wait_for_the_player_once() {
            assert_eq!(packing(Fit::Fits, false), Ok(Packing::Normal));
            assert_eq!(packing(Fit::Fits, true), Ok(Packing::Normal), "saves that fit are never slowed down");
            let small = Fit::Compress { estimate: 80 * MB };
            assert_eq!(packing(small, false), Err(small), "asked first, nothing packed");
            assert_eq!(packing(small, true), Ok(Packing::Small), "remembered for this game");
            for no in [Fit::TooBig { estimate: None }, Fit::TooBig { estimate: Some(150 * MB) }] {
                assert_eq!(packing(no, true), Err(no), "never packed, even when the player said compress");
            }
        }

        #[test]
        fn a_check_never_reads_saves_that_fit_or_cannot_fit() {
            // Files that do not exist: reading any would count as not packing.
            let files = |n: u64, each: u64| Collected {
                files: (0..n).map(|i| Found { root: Root::Documents, path: format!("G/{i}.sav"), abs: "Z:/nowhere".into(), size: each, mtime: 0, rule: String::new() }).collect(),
                bytes: n * each,
                ..Default::default()
            };
            let state = GameState::default();
            assert_eq!(size_check(&files(10, 10 * MB), LIMITS, &state), Fit::Fits);
            assert_eq!(size_check(&files(10, 41 * MB), LIMITS, &state), Fit::TooBig { estimate: None });
            // Unreadable, so taken as not packing at all: too big, honestly.
            assert!(matches!(size_check(&files(10, 20 * MB), LIMITS, &state), Fit::TooBig { estimate: Some(e) } if e >= 200 * MB));
        }

        #[test]
        fn a_real_pack_small_bounds_the_next_estimate() {
            let d = std::env::temp_dir().join(format!("kryo-size-check-{}", std::process::id()));
            std::fs::create_dir_all(&d).unwrap();
            // 1 MB of zeros samples as packing to almost nothing...
            std::fs::write(d.join("a.sav"), vec![0u8; MB as usize]).unwrap();
            let found = Collected {
                files: vec![Found { root: Root::Documents, path: "G/a.sav".into(), abs: d.join("a.sav"), size: 200 * MB, mtime: 0, rule: String::new() }],
                bytes: 200 * MB,
                ..Default::default()
            };
            assert!(matches!(size_check(&found, LIMITS, &GameState::default()), Fit::Compress { .. }));
            // ...but packing it small last time came to 60%: over the cap.
            let packed_before = GameState { packed_small: Some((100 * MB, 60 * MB)), ..Default::default() };
            assert_eq!(size_check(&found, LIMITS, &packed_before), Fit::TooBig { estimate: Some(120 * MB) });
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn the_player_reads_the_sizes() {
            let ask = too_big_text(260 * MB, LIMITS, Fit::Compress { estimate: 70 * MB });
            assert_eq!(ask, "These saves are 260 MB, over the 100 MB a backup can be. Packed small they come to about 70 MB, so they fit.");
            let no = too_big_text(300 * MB, LIMITS, Fit::TooBig { estimate: Some(150 * MB) });
            assert!(no.contains("300 MB") && no.contains("150 MB") && no.contains("Nothing was packed or uploaded"), "{no}");
            let far = too_big_text(2048 * MB, LIMITS, Fit::TooBig { estimate: None });
            assert_eq!(far, "These saves are 2.0 GB. A backup holds at most 400 MB of saves, even packed small. Nothing was packed or uploaded.");
        }
    }
}
