//! Preload: a game that is coming to Kryoto downloads from Steam before
//! Kryoto's release is out, and installs by itself when it is
//! (PLAN-CHUNKED-DOWNLOADS.md, "Preload"; kryo.to lib/preload.ts).
//!
//!   * kryo.to hands out Steam's build the way it does for community updates
//!     (its shared source pool: depots, keys, manifests), and the files come
//!     from Steam's CDN through the same DepotDownloader runner
//!     (community_update.rs), into the folder the game will install to.
//!   * Pause stops DepotDownloader; Resume runs it again, and it skips what is
//!     already there. A preload going when the app closed carries on at start.
//!   * kryo.to is asked now and then (`GET /api/account/preloads`): when
//!     Steam's build moved on the preload fetches it again; when Kryoto's
//!     release is out as KDN it is queued like any download, and the KDN
//!     install takes the folder over (`take_folder`, then
//!     `kryoto_depot::local::adopt` in kdn.rs), so only the chunks that differ
//!     come down: the crack and whatever Kryoto changed. Installed, kryo.to is
//!     told (`installed`) and the preload is done.
//!   * A folder the preload made carries `.kryoto-preload`; only such a folder
//!     is ever deleted (Cancel). A folder that was there before is kept.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::community_offer::Kryo;
use crate::community_update::{Depot, Tool};

/// What the Downloads page shows for a preload.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Downloading,
    Paused,
    /// Every depot is in: waiting for Kryoto's release.
    Ready,
    /// Kryoto's release is out and installing over the files.
    Installing,
    Failed,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preload {
    pub slug: String,
    pub title: String,
    pub appid: String,
    pub build_id: String,
    pub dir: String,
    pub state: State,
    pub depots: u32,
    pub depots_done: u32,
    /// Steam's size of the build, when kryo.to knows it.
    pub size: Option<u64>,
    pub error: Option<String>,
    pub started_at: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Build {
    title: Option<String>,
    appid: String,
    build_id: String,
    depots: Vec<Depot>,
    manifests: BTreeMap<String, String>,
    tool: Option<Tool>,
    size: Option<u64>,
}

/// The folder a preload made, so Cancel may delete it.
const MARKER: &str = ".kryoto-preload";
/// How often kryo.to is asked whether a release is out.
const EVERY: Duration = Duration::from_secs(20 * 60);
pub const EVENT: &str = "preloads";

static FILE: Mutex<()> = Mutex::new(());
static RUNNING: Mutex<BTreeMap<String, Arc<AtomicBool>>> = Mutex::new(BTreeMap::new());

fn path<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    crate::game_update::data_dir(app).join("preloads.json")
}

fn load<R: Runtime>(app: &AppHandle<R>) -> Vec<Preload> {
    std::fs::read(path(app)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Read, change and write the list under one lock; tells the window.
fn change<R: Runtime, T>(app: &AppHandle<R>, f: impl FnOnce(&mut Vec<Preload>) -> T) -> T {
    let _one = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = load(app);
    let out = f(&mut list);
    let file = path(app);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = file.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(&list).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &file);
    }
    let _ = app.emit(EVENT, &list);
    out
}

fn edit<R: Runtime>(app: &AppHandle<R>, slug: &str, f: impl FnOnce(&mut Preload)) {
    change(app, |list| {
        if let Some(p) = list.iter_mut().find(|p| p.slug == slug) {
            f(p);
        }
    });
}

fn running(slug: &str) -> bool {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).contains_key(slug)
}

/// Stops DepotDownloader for this preload, if it runs, and waits a moment for it to let go of the files.
fn stop(slug: &str) {
    let flag = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).get(slug).cloned();
    let Some(flag) = flag else { return };
    flag.store(true, Ordering::SeqCst);
    for _ in 0..50 {
        if !running(slug) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn slug_ok(slug: &str) -> bool {
    !slug.is_empty() && slug.len() <= 160 && slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

// ---- Commands ----------------------------------------------------------------

#[tauri::command]
pub fn preload_list(app: AppHandle) -> Vec<Preload> {
    load(&app)
}

/// Start a preload (from the game page's link, `kryoto://preload/<slug>`), or
/// carry one on after Pause or a failure.
#[tauri::command(async)]
pub async fn preload_start(app: AppHandle, slug: String) -> Result<Vec<Preload>, String> {
    if !slug_ok(&slug) {
        return Err("That is not a game on kryo.to.".into());
    }
    crate::required::refuse()?;
    begin(&app, &slug).await?;
    Ok(load(&app))
}

#[tauri::command(async)]
pub fn preload_pause(app: AppHandle, slug: String) -> Vec<Preload> {
    stop(&slug);
    edit(&app, &slug, |p| {
        if matches!(p.state, State::Downloading | State::Failed) {
            p.state = State::Paused;
        }
    });
    load(&app)
}

/// Stop for good: kryo.to is told (it no longer counts as going), and the
/// files go if this preload made their folder.
#[tauri::command(async)]
pub async fn preload_cancel(app: AppHandle, slug: String) -> Result<Vec<Preload>, String> {
    stop(&slug);
    if let Ok(kryo) = Kryo::new(&app) {
        if let Err(e) = kryo.call(reqwest::Method::DELETE, &format!("/api/games/{slug}/preload"), None).await {
            crate::logging::warn("preload", &format!("{slug}: {e}"));
        }
    }
    let gone = change(&app, |list| {
        let at = list.iter().position(|p| p.slug == slug)?;
        Some(list.remove(at))
    });
    if let Some(p) = gone.filter(|p| p.state != State::Installing) {
        let dir = PathBuf::from(&p.dir);
        let _ = tauri::async_runtime::spawn_blocking(move || remove_own(&dir)).await;
    }
    Ok(load(&app))
}

/// Deletes a folder only when this preload made it, and never one that has
/// become an installed game.
fn remove_own(dir: &Path) {
    if dir.join(MARKER).is_file() && !dir.join(crate::library::MARKER).exists() && dir.components().count() > 2 {
        let _ = std::fs::remove_dir_all(dir);
    }
}

// ---- Running -----------------------------------------------------------------

/// The library's game whose files are in `dir`, or in a folder of it.
fn installed_in<'a>(games: &'a [crate::library::LibraryGame], dir: &Path) -> Option<&'a crate::library::LibraryGame> {
    let dir = dir.to_string_lossy();
    games.iter().find(|g| Path::new(&g.install_dir).ancestors().any(|a| !a.as_os_str().is_empty() && crate::settings::same_path(&a.to_string_lossy(), &dir)))
}

/// Ask kryo.to for Steam's current build and run DepotDownloader for it.
async fn begin<R: Runtime>(app: &AppHandle<R>, slug: &str) -> Result<(), String> {
    if running(slug) {
        return Ok(());
    }
    let kryo = Kryo::new(app)?;
    let got = kryo
        .call(reqwest::Method::POST, &format!("/api/games/{slug}/preload"), Some(json!({})))
        .await?
        .ok_or("Preloading is not on for your account.")?;
    let build: Build = serde_json::from_value(got["build"].clone()).map_err(|_| "kryo.to's answer could not be read.".to_string())?;
    let known = load(app).into_iter().find(|p| p.slug == slug);
    let title = build.title.clone().filter(|t| !t.trim().is_empty()).or_else(|| known.as_ref().map(|p| p.title.clone())).unwrap_or_else(|| slug.to_string());
    let settings = crate::settings::load(app);
    let dir = known
        .as_ref()
        .map(|p| PathBuf::from(&p.dir))
        .unwrap_or_else(|| Path::new(&settings.library_dir).join(crate::downloads::plain_name(&title, Some(slug))));
    if known.is_none() {
        // Steam's files go straight into the folder: never over a game that is there.
        if let Some(game) = installed_in(crate::library::load(app)?.as_slice(), &dir) {
            return Err(format!("{} is already installed in {}. Uninstall it or move it to another folder, then preload.", game.title, dir.display()));
        }
        if let Some(size) = build.size {
            crate::storage::check_room(dir.parent().unwrap_or(&dir), size, &title)?;
        }
        if !dir.exists() {
            std::fs::create_dir_all(&dir).map_err(|e| format!("Making the game's folder failed: {e}"))?;
            std::fs::write(dir.join(MARKER), slug).map_err(|e| e.to_string())?;
        }
    }
    let moved_on = known.as_ref().is_some_and(|p| p.build_id != build.build_id);
    change(app, |list| {
        let p = match list.iter().position(|p| p.slug == slug) {
            Some(at) => &mut list[at],
            None => {
                list.push(Preload { slug: slug.to_string(), started_at: now(), ..Default::default() });
                list.last_mut().expect("just pushed")
            }
        };
        p.title = title.clone();
        p.appid = build.appid.clone();
        p.dir = dir.to_string_lossy().into_owned();
        p.state = State::Downloading;
        p.depots = build.depots.len() as u32;
        if moved_on || p.depots_done > p.depots {
            p.depots_done = 0;
        }
        p.build_id = build.build_id.clone();
        p.size = build.size;
        p.error = None;
    });
    let flag = Arc::new(AtomicBool::new(false));
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).insert(slug.to_string(), flag.clone());
    let (app, slug) = (app.clone(), slug.to_string());
    tauri::async_runtime::spawn(async move {
        let result = fetch(&app, &slug, &dir, &build, &flag).await;
        RUNNING.lock().unwrap_or_else(|e| e.into_inner()).remove(&slug);
        if flag.load(Ordering::SeqCst) {
            return;
        }
        edit(&app, &slug, |p| match result {
            Ok(()) => p.state = State::Ready,
            Err(e) => {
                crate::logging::warn("preload", &format!("{slug}: {e}"));
                p.state = State::Failed;
                p.error = Some(e);
            }
        });
    });
    Ok(())
}

/// Every depot of the build into `dir`, one after another, from where it stopped.
async fn fetch<R: Runtime>(app: &AppHandle<R>, slug: &str, dir: &Path, build: &Build, flag: &Arc<AtomicBool>) -> Result<(), String> {
    use base64::Engine as _;
    let dll = crate::community_update::depotdownloader(app, build.tool.as_ref()).await?;
    let dotnet = tauri::async_runtime::spawn_blocking(crate::community_update::dotnet).await.map_err(|e| e.to_string())??;
    // Keys and manifests only while DepotDownloader runs, then gone.
    let work = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("preload").join(crate::community_offer::safe(slug));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    struct Gone(PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _gone = Gone(work.clone());
    let keys = work.join("depotkeys.txt");
    let mut text = String::new();
    for d in &build.depots {
        if !d.key.chars().all(|c| c.is_ascii_hexdigit()) || !d.depot_id.chars().all(|c| c.is_ascii_digit()) || !d.manifest_id.chars().all(|c| c.is_ascii_digit()) {
            return Err("kryo.to's answer had a depot it should not.".into());
        }
        text.push_str(&format!("{};{}\n", d.depot_id, d.key));
    }
    if !build.appid.chars().all(|c| c.is_ascii_digit()) {
        return Err("kryo.to's answer had an app it should not.".into());
    }
    std::fs::write(&keys, text).map_err(|e| e.to_string())?;
    let from = load(app).iter().find(|p| p.slug == slug).map_or(0, |p| p.depots_done as usize);
    for (i, d) in build.depots.iter().enumerate().skip(from) {
        let name = format!("{}_{}.manifest", d.depot_id, d.manifest_id);
        let data = build.manifests.get(&name).ok_or("kryo.to's answer is missing a manifest.")?;
        let file = work.join(&name);
        std::fs::write(&file, base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let mut cmd = std::process::Command::new(&dotnet);
        cmd.arg(&dll)
            .arg("-dir")
            .arg(dir)
            .args(["-max-downloads", "4"])
            .arg("-depotkeys")
            .arg(&keys)
            .args(["-app", &build.appid, "-depot", &d.depot_id, "-manifest", &d.manifest_id])
            .arg("-manifestfile")
            .arg(&file)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        crate::community_update::no_window(&mut cmd);
        crate::launch::clean_appimage_env(&mut cmd);
        let stop = flag.clone();
        let ok = tauri::async_runtime::spawn_blocking(move || -> Result<bool, String> {
            let mut child = cmd.spawn().map_err(|e| format!("DepotDownloader did not start: {e}"))?;
            loop {
                if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                    if status.success() {
                        return Ok(true);
                    }
                    let mut err = String::new();
                    if let Some(mut e) = child.stderr.take() {
                        use std::io::Read as _;
                        let _ = e.read_to_string(&mut err);
                    }
                    let tail: String = err.lines().rev().take(3).collect::<Vec<_>>().join(" / ");
                    return Err(tail);
                }
                if stop.load(Ordering::SeqCst) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(false);
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|tail| format!("Steam's files for depot {} did not download ({tail}).", d.depot_id))?;
        if !ok {
            return Ok(());
        }
        edit(app, slug, |p| p.depots_done = (i + 1) as u32);
    }
    Ok(())
}

// ---- Following kryo.to --------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Remote {
    slug: String,
    steam_build_id: Option<String>,
    release: Option<String>,
}

/// A preload whose release was queued: what became of that install.
#[derive(Debug, PartialEq, Eq)]
enum Handed {
    /// Its row is still in Downloads.
    Going,
    /// It is in the library.
    Installed,
    /// The row is gone without the game (removed by the player): the preload
    /// is as it was before, with its Cancel, and is queued again next time.
    Dropped,
}

fn handed(row: bool, in_library: bool) -> Handed {
    match (row, in_library) {
        (true, _) => Handed::Going,
        (false, true) => Handed::Installed,
        (false, false) => Handed::Dropped,
    }
}

/// At start: carry on what was going, then ask kryo.to now and then.
pub fn start<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(90)).await;
        for p in load(&app).into_iter().filter(|p| p.state == State::Downloading) {
            if let Err(e) = begin(&app, &p.slug).await {
                edit(&app, &p.slug, |p| {
                    p.state = State::Failed;
                    p.error = Some(e);
                });
            }
        }
        loop {
            if !load(&app).is_empty() {
                follow(&app).await;
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

async fn follow<R: Runtime>(app: &AppHandle<R>) {
    let Ok(kryo) = Kryo::new(app) else { return };
    let answer = match kryo.call(reqwest::Method::GET, "/api/account/preloads", None).await {
        Ok(Some(a)) => a,
        // Off for this account (or kryo.to out of reach): nothing changes.
        Ok(None) => return,
        Err(e) => {
            crate::logging::warn("preload", &e);
            return;
        }
    };
    let Ok(remote) = serde_json::from_value::<Vec<Remote>>(answer["preloads"].clone()) else { return };
    for p in load(app) {
        if p.state == State::Installing {
            let in_library = crate::library::load(app).is_ok_and(|games| games.iter().any(|g| g.slug.as_deref() == Some(&p.slug)));
            match handed(crate::downloads::has_open_row(app, &p.slug), in_library) {
                Handed::Going => {}
                Handed::Installed => installed(app, &p.slug),
                Handed::Dropped => edit(app, &p.slug, |q| q.state = State::Ready),
            }
            continue;
        }
        match remote.iter().find(|r| r.slug == p.slug) {
            Some(r) if r.release.is_some() => {
                let (app2, slug) = (app.clone(), p.slug.clone());
                let _ = tauri::async_runtime::spawn_blocking(move || stop(&slug)).await;
                edit(app, &p.slug, |q| q.state = State::Installing);
                if let Err(e) = crate::downloads::enqueue_url(&app2, format!("kdn:{}", p.slug), Some(p.slug.clone()), Some(p.title.clone())) {
                    edit(app, &p.slug, |q| {
                        q.state = State::Failed;
                        q.error = Some(e);
                    });
                }
            }
            Some(r) if r.steam_build_id.is_some() && matches!(p.state, State::Ready | State::Downloading) => {
                let slug = p.slug.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || stop(&slug)).await;
                if let Err(e) = begin(app, &p.slug).await {
                    crate::logging::warn("preload", &format!("{}: {e}", p.slug));
                }
            }
            Some(_) => {}
            // kryo.to no longer has it going (stopped on the site): it goes here too.
            None => {
                let slug = p.slug.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || stop(&slug)).await;
                change(app, |list| list.retain(|q| q.slug != p.slug));
                let dir = PathBuf::from(&p.dir);
                let _ = tauri::async_runtime::spawn_blocking(move || remove_own(&dir)).await;
            }
        }
    }
}

// ---- The KDN install's side ------------------------------------------------------

/// Before a KDN install of `slug` decides what to fetch: a preload's folder
/// becomes the install's (`dest`), so adoption finds Steam's files there.
/// DepotDownloader is stopped first; its own bookkeeping goes.
pub fn take_folder<R: Runtime>(app: &AppHandle<R>, slug: &str, dest: &Path) {
    let Some(p) = load(app).into_iter().find(|p| p.slug == slug) else { return };
    stop(slug);
    let dir = PathBuf::from(&p.dir);
    if !dir.is_dir() {
        return;
    }
    if !crate::settings::same_path(&p.dir, &dest.to_string_lossy()) {
        if dest.exists() {
            return;
        }
        if let Err(e) = std::fs::rename(&dir, dest) {
            crate::logging::warn("preload", &format!("{slug}: moving {} to {} failed: {e}", dir.display(), dest.display()));
            return;
        }
    }
    let _ = std::fs::remove_dir_all(dest.join(".DepotDownloader"));
    // `.kryoto-preload` stays until the game is installed: an install that is
    // given up leaves a folder Cancel may still delete.
    edit(app, slug, |q| {
        q.state = State::Installing;
        q.dir = dest.to_string_lossy().into_owned();
    });
}

/// Kryoto's release is installed over the preload: kryo.to is told, and it is done.
pub fn installed<R: Runtime>(app: &AppHandle<R>, slug: &str) {
    let Some(p) = load(app).into_iter().find(|p| p.slug == slug) else { return };
    let _ = std::fs::remove_file(Path::new(&p.dir).join(MARKER));
    change(app, |list| list.retain(|p| p.slug != slug));
    let (app, slug) = (app.clone(), slug.to_string());
    tauri::async_runtime::spawn(async move {
        let Ok(kryo) = Kryo::new(&app) else { return };
        if let Err(e) = kryo.call(reqwest::Method::POST, &format!("/api/games/{slug}/preload"), Some(json!({ "done": true }))).await {
            crate::logging::warn("preload", &format!("{slug}: {e}"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A demo or an earlier build under the same name is not written over.
    #[test]
    fn a_preload_sees_the_game_already_in_its_folder() {
        let at = |dir: &str| crate::library::LibraryGame { title: "Coming Soon".into(), install_dir: dir.into(), ..Default::default() };
        let dir = Path::new("lib/Coming Soon");
        assert!(installed_in(&[at("lib/Coming Soon")], dir).is_some());
        assert!(installed_in(&[at("lib/Coming Soon/bin/win64")], dir).is_some());
        assert!(installed_in(&[at("lib/Coming Soon 2"), at("lib"), at("")], dir).is_none());
    }

    #[test]
    fn only_a_folder_the_preload_made_is_ever_deleted() {
        let base = std::env::temp_dir().join(format!("kry-preload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (ours, theirs) = (base.join("games").join("ours"), base.join("games").join("theirs"));
        std::fs::create_dir_all(&ours).unwrap();
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(ours.join(MARKER), "ours").unwrap();
        std::fs::write(theirs.join("save.dat"), "keep").unwrap();
        remove_own(&ours);
        remove_own(&theirs);
        assert!(!ours.exists());
        assert!(theirs.join("save.dat").is_file());
        // One that became a game stays, whatever is left in it.
        std::fs::write(theirs.join(MARKER), "theirs").unwrap();
        std::fs::write(theirs.join(crate::library::MARKER), "{}").unwrap();
        remove_own(&theirs);
        assert!(theirs.join("save.dat").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_dropped_install_gives_the_preload_back() {
        assert_eq!(handed(true, false), Handed::Going);
        assert_eq!(handed(true, true), Handed::Going);
        assert_eq!(handed(false, true), Handed::Installed);
        assert_eq!(handed(false, false), Handed::Dropped);
    }

    /// The hand-over in an app of its own: Steam's folder becomes the
    /// install's and stays the preload's until the game is in.
    #[test]
    fn the_install_takes_the_preloads_folder() {
        let app = tauri::test::mock_builder().manage(crate::downloads::Downloads::new()).build(tauri::test::mock_context(tauri::test::noop_assets())).unwrap();
        let app = app.handle();
        let base = std::env::temp_dir().join(format!("kry-preload-take-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (steam, dest) = (base.join("lib").join("coming-soon"), base.join("lib").join("Coming Soon"));
        std::fs::create_dir_all(steam.join(".DepotDownloader")).unwrap();
        std::fs::write(steam.join(MARKER), "coming-soon-test").unwrap();
        std::fs::write(steam.join("game.pak"), "steam").unwrap();
        let slug = "coming-soon-test";
        change(app, |list| {
            list.retain(|p| p.slug != slug);
            list.push(Preload { slug: slug.into(), dir: steam.to_string_lossy().into_owned(), state: State::Ready, ..Default::default() })
        });
        take_folder(app, slug, &dest);
        assert!(!steam.exists() && dest.join("game.pak").is_file() && !dest.join(".DepotDownloader").exists());
        assert!(dest.join(MARKER).is_file());
        let p = load(app).into_iter().find(|p| p.slug == slug).unwrap();
        assert_eq!((p.state, p.dir.as_str()), (State::Installing, &*dest.to_string_lossy()));
        assert!(!crate::downloads::has_open_row(app, slug));
        installed(app, slug);
        assert!(!dest.join(MARKER).exists() && dest.join("game.pak").is_file());
        assert!(!load(app).iter().any(|p| p.slug == slug));
        let _ = std::fs::remove_file(path(app));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_slug_is_checked_before_it_reaches_a_path() {
        assert!(slug_ok("hades-ii"));
        for bad in ["", "../x", "a/b", "A", "a b", "a\\b"] {
            assert!(!slug_ok(bad), "{bad}");
        }
    }
}
