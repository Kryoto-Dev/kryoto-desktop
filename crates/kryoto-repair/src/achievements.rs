//! Achievements: what a game has (from Steam), what the player has unlocked
//! (from the emulator's save), and the file gbe_fork needs to unlock anything.
//!
//! THE GAP THIS CLOSES. gbe_fork only records an achievement it finds in
//! `steam_settings/achievements.json`. A build without that file runs fine and
//! throws every unlock away - which was every gbe_fork build on kryo.to until
//! October 2026. So:
//!
//!   * Forge writes the file into each new gbe_fork build (`crack_tree`), with
//!     the icons beside it, so the release carries achievements to everyone,
//!     Kryoto Desktop or not.
//!   * Kryoto Desktop writes it into an installed game that lacks it, before
//!     the game starts (`ensure_gbe_schema`), so the existing catalogue gains
//!     achievements without a single rebuild.
//!   * Kryoto Desktop reads the unlocks back from wherever the emulator saved
//!     them (`read_unlocked`), the way Hydra does: every emulator keeps its own
//!     file in a known place, keyed by the Steam AppID.
//!
//! The schema comes from Steam's `IPlayerService/GetGameAchievements`, which
//! needs no key and answers with everything gbe_fork's generator would write:
//! API names, names and descriptions in any language, both icons, the hidden
//! flag and how many players have each one.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

// Kryoto fetches Steam's public schema so a blocked Steam domain cannot prevent
// achievements.json from being generated, or the Desktop list from loading.
pub mod local;

pub const STEAM_API: &str = "https://kryo.to/api/steam/achievements";
/// Where an icon file name from that answer lives.
const ICON_BASE: &str = "https://shared.fastly.steamstatic.com/community_assets/images/apps";
/// Inside `steam_settings`.
pub const GBE_FILE: &str = "achievements.json";
pub const GBE_IMAGES: &str = "achievement_images";

/// One achievement a game has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Achievement {
    /// The API name the game unlocks it by.
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub hidden: bool,
    /// Full icon URLs. `None` when Steam lists none.
    pub icon: Option<String>,
    pub icon_gray: Option<String>,
    /// Share of Steam players who have it, 0-100.
    pub percent: Option<f32>,
}

/// An unlock read from an emulator's save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unlock {
    pub name: String,
    /// Unix seconds, when the emulator recorded one.
    pub time: Option<u64>,
}

#[derive(Deserialize)]
struct SteamAnswer {
    #[serde(default)]
    response: SteamResponse,
}
#[derive(Deserialize, Default)]
struct SteamResponse {
    #[serde(default)]
    achievements: Vec<SteamAchievement>,
}
#[derive(Deserialize)]
struct SteamAchievement {
    internal_name: String,
    #[serde(default)]
    localized_name: String,
    #[serde(default)]
    localized_desc: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    icon_gray: Option<String>,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    player_percent_unlocked: Option<String>,
}

/// Steam's answer, as achievements. Pure, for tests.
pub fn parse_schema(appid: &str, body: &str) -> Result<Vec<Achievement>> {
    let answer: SteamAnswer =
        serde_json::from_str(body).map_err(|e| Error::Tool(format!("Steam's achievement list did not read: {e}")))?;
    let icon = |f: Option<String>| f.filter(|f| !f.trim().is_empty()).map(|f| format!("{ICON_BASE}/{appid}/{f}"));
    Ok(answer
        .response
        .achievements
        .into_iter()
        .filter(|a| !a.internal_name.trim().is_empty())
        .map(|a| Achievement {
            name: a.internal_name,
            display_name: a.localized_name,
            description: a.localized_desc,
            hidden: a.hidden,
            icon: icon(a.icon),
            icon_gray: icon(a.icon_gray),
            percent: a.player_percent_unlocked.and_then(|p| p.parse().ok()),
        })
        .collect())
}

/// What `appid` has, in `language` (Steam's names: "english", "german", ...).
/// Empty for a game with none.
pub async fn fetch_schema(client: &reqwest::Client, appid: &str, language: &str) -> Result<Vec<Achievement>> {
    if appid.is_empty() || !appid.chars().all(|c| c.is_ascii_digit()) {
        return Err(Error::Config(format!("'{appid}' is not a Steam AppID")));
    }
    let res = client
        .get(STEAM_API)
        .query(&[("appid", appid), ("language", language)])
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| Error::Tool(format!("Steam's achievement list: {e}")))?;
    if !res.status().is_success() {
        return Err(Error::Tool(format!("Steam's achievement list answered {}", res.status())));
    }
    let body = res.text().await.map_err(|e| Error::Tool(format!("Steam's achievement list: {e}")))?;
    parse_schema(appid, &body)
}

/// The icon's file name inside `achievement_images`.
fn image_name(url: &str) -> Option<String> {
    let name = url.rsplit('/').next()?.split(['?', '#']).next()?;
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))).then(|| name.to_string())
}

/// gbe_fork's `steam_settings/achievements.json`, in the shape its own
/// generator writes. Icons point into `achievement_images/` when `images`.
pub fn gbe_json(list: &[Achievement], images: bool) -> serde_json::Value {
    serde_json::Value::Array(
        list.iter()
            .map(|a| {
                let img = |u: &Option<String>| {
                    u.as_deref()
                        .filter(|_| images)
                        .and_then(image_name)
                        .map(|n| format!("{GBE_IMAGES}/{n}"))
                        .unwrap_or_default()
                };
                serde_json::json!({
                    "name": a.name,
                    "displayName": a.display_name,
                    "description": a.description,
                    "hidden": if a.hidden { 1 } else { 0 },
                    "icon": img(&a.icon),
                    "icongray": img(&a.icon_gray),
                })
            })
            .collect(),
    )
}

/// An achievement icon still to be fetched into an `achievement_images` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconJob {
    pub url: String,
    pub dest: PathBuf,
}

/// Write `achievements.json` for `list` into a gbe_fork `steam_settings`
/// folder, pointing its icons into `achievement_images/`, and return the icons
/// still to fetch. The list goes on disk first: gbe_fork needs it to record a
/// single unlock, and the pictures only matter for showing them. Returns
/// None when the folder already has a list (a release that shipped its own,
/// or a game this already ran for, is left exactly as it is).
pub fn write_gbe_list(settings: &Path, list: &[Achievement]) -> Result<Option<Vec<IconJob>>> {
    let file = settings.join(GBE_FILE);
    if file.exists() || list.is_empty() {
        return Ok(None);
    }
    let images = settings.join(GBE_IMAGES);
    std::fs::create_dir_all(&images).map_err(|e| Error::Io(format!("creating {}: {e}", images.display())))?;
    let body = serde_json::to_vec_pretty(&gbe_json(list, true)).map_err(|e| Error::Io(e.to_string()))?;
    std::fs::write(&file, body).map_err(|e| Error::Io(format!("writing {}: {e}", file.display())))?;
    let jobs = list
        .iter()
        .flat_map(|a| [a.icon.clone(), a.icon_gray.clone()])
        .flatten()
        .filter_map(|url| {
            let dest = images.join(image_name(&url)?);
            (!dest.exists()).then_some(IconJob { url, dest })
        })
        .collect();
    Ok(Some(jobs))
}

/// Fetch icons (through kryo.to's Steam image proxy), eight at a time. A
/// failed icon is skipped: the achievement still unlocks, it just shows
/// without a picture. Returns the files written.
pub async fn fetch_icons(client: &reqwest::Client, jobs: Vec<IconJob>) -> Vec<PathBuf> {
    use futures_util::StreamExt;
    futures_util::stream::iter(jobs)
        .map(|job| async move {
            if job.dest.exists() {
                return None;
            }
            let mut proxy = url::Url::parse("https://kryo.to/api/steam/image.jpg").ok()?;
            proxy.query_pairs_mut().append_pair("url", &job.url);
            let res = client.get(proxy).timeout(std::time::Duration::from_secs(20)).send().await.ok()?;
            if !res.status().is_success() {
                return None;
            }
            let bytes = res.bytes().await.ok()?;
            std::fs::write(&job.dest, &bytes).ok()?;
            Some(job.dest)
        })
        .buffer_unordered(8)
        .filter_map(|p| async move { p })
        .collect()
        .await
}

/// Write `achievements.json` and its icons into one gbe_fork `steam_settings`
/// folder (Forge, for a build it is making). Returns every path it created,
/// for the caller's record of changes; empty when there was nothing to do.
pub async fn write_gbe_schema(client: &reqwest::Client, settings: &Path, appid: &str) -> Result<Vec<PathBuf>> {
    if settings.join(GBE_FILE).exists() {
        return Ok(Vec::new());
    }
    let list = fetch_schema(client, appid, "english").await?;
    let had_images = settings.join(GBE_IMAGES).exists();
    let Some(jobs) = write_gbe_list(settings, &list)? else { return Ok(Vec::new()) };
    let icons = fetch_icons(client, jobs).await;
    let mut created = Vec::new();
    if had_images {
        created.extend(icons);
    } else {
        created.push(settings.join(GBE_IMAGES));
    }
    created.push(settings.join(GBE_FILE));
    Ok(created)
}

/// gbe_fork's main config, inside `steam_settings`.
pub const GBE_MAIN_INI: &str = "configs.main.ini";

/// Let the game keep the stats it uses.
///
/// gbe_fork only saves or updates stats listed in `steam_settings/stats.json`
/// and rejects every other one (`[main::stats] allow_unknown_stats`, off by
/// default). Steam's keyless API has no stat list, so no Kryoto build had one:
/// every `SetStat` failed and every `GetStat` came back empty. A game that
/// counts towards an achievement through a stat ("kill 100 enemies") never
/// reached the point where it unlocks it, and some games stop asking for
/// achievements altogether once a stat read fails. Checked against gbe_fork
/// on 2026-10-16: an undefined stat was refused, and accepted with this on.
///
/// Adds `allow_unknown_stats=1` to an existing `configs.main.ini` that does not
/// set it (a value someone chose is left alone), or writes a new file with
/// just that. Returns the file when it was created, for the caller's record
/// of changes; None when nothing was created (an edit, or nothing to do).
pub fn ensure_gbe_stats_config(settings: &Path) -> Result<Option<PathBuf>> {
    let file = settings.join(GBE_MAIN_INI);
    let existing = std::fs::read_to_string(&file).ok();
    let Some(text) = existing else {
        std::fs::write(&file, "[main::stats]\nallow_unknown_stats=1\n")
            .map_err(|e| Error::Io(format!("writing {}: {e}", file.display())))?;
        return Ok(Some(file));
    };
    if text.lines().any(|l| l.trim_start().to_ascii_lowercase().starts_with("allow_unknown_stats")) {
        return Ok(None);
    }
    std::fs::write(&file, with_unknown_stats(&text)).map_err(|e| Error::Io(format!("writing {}: {e}", file.display())))?;
    Ok(None)
}

/// `allow_unknown_stats=1` under `[main::stats]`, adding the section if needed. Pure, for tests.
pub fn with_unknown_stats(text: &str) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::new();
    let mut done = false;
    for line in text.split_inclusive('\n') {
        out.push_str(line);
        if !done && line.trim().eq_ignore_ascii_case("[main::stats]") {
            if !line.ends_with('\n') {
                out.push_str(nl);
            }
            out.push_str("allow_unknown_stats=1");
            out.push_str(nl);
            done = true;
        }
    }
    if !done {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(nl);
        }
        out.push_str("[main::stats]");
        out.push_str(nl);
        out.push_str("allow_unknown_stats=1");
        out.push_str(nl);
    }
    out
}

/// What `ensure_gbe_schema` did: how many folders gained something, and the
/// icons it left for later.
#[derive(Debug, Default)]
pub struct GbeFix {
    pub folders: usize,
    pub icons: Vec<IconJob>,
}

/// For an INSTALLED game: give every gbe_fork `steam_settings` folder in it
/// the achievement list and the stats setting it lacks. This is how a build
/// made before Forge wrote them gets working achievements, with nothing
/// re-downloaded.
///
/// Fast on purpose, because it runs before Play: Steam is asked for the list
/// once, and the list and setting are written everywhere straight away; the
/// icons come back in `icons` to fetch after the game has started. Folders
/// inside a macOS `.app` bundle come last, so the copy Windows runs is fixed
/// first. (Cookie Clicker ships both, with 637 achievements: fetching 1,274
/// icons before writing anything ran out of time on the Mac copy and never
/// reached the Windows one, so its achievements were still thrown away.)
pub async fn ensure_gbe_schema(client: &reqwest::Client, game_dir: &Path, appid: &str) -> Result<GbeFix> {
    let mut dirs: Vec<PathBuf> = walkdir::WalkDir::new(game_dir)
        .max_depth(8)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_dir() && e.file_name() == "steam_settings")
        .map(|e| e.into_path())
        // gbe_fork's folder, not a RUNE or Online one: it has gbe's own config files.
        .filter(|d| {
            ["steam_appid.txt", "configs.app.ini", "configs.main.ini", "configs.user.ini", "steam_interfaces.txt"]
                .iter()
                .any(|f| d.join(f).exists())
        })
        .collect();
    dirs.sort_by_key(|d| d.components().any(|c| c.as_os_str().to_string_lossy().ends_with(".app")));
    let mut fix = GbeFix::default();
    let mut list: Option<Vec<Achievement>> = None;
    for dir in &dirs {
        let had_stats_setting = std::fs::read_to_string(dir.join(GBE_MAIN_INI))
            .is_ok_and(|t| t.to_ascii_lowercase().contains("allow_unknown_stats"));
        ensure_gbe_stats_config(dir)?;
        let mut wrote_list = false;
        if !dir.join(GBE_FILE).exists() {
            if list.is_none() {
                list = Some(fetch_schema(client, appid, "english").await?);
            }
            if let Some(jobs) = write_gbe_list(dir, list.as_deref().unwrap_or_default())? {
                wrote_list = true;
                fix.icons.extend(jobs);
            }
        }
        if wrote_list || !had_stats_setting {
            fix.folders += 1;
        }
    }
    Ok(fix)
}

// ---- reading unlocks ---------------------------------------------------------

/// Where an emulator keeps `appid`'s unlocks, and how to read the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    /// gbe_fork, Goldberg, EMPRESS: `{ "NAME": { "earned": true, "earned_time": n } }`.
    GoldbergJson,
    /// RUNE, CODEX: `[NAME]` sections with `Achieved=1` and `UnlockTime=n`.
    CodexIni,
    /// OnlineFix: `[NAME]` sections with `achieved=true` and `timestamp=n`.
    OnlineFixIni,
}

/// Every place an emulator Kryoto ships (or that a player may have used
/// instead) writes unlocks, for this PC. The roots are the folders Windows
/// gives them - `%APPDATA%`, `%PUBLIC%\Documents` - passed in so tests and a
/// Wine prefix can use their own.
fn locations(roots: &Roots, appid: &str) -> Vec<(PathBuf, Format)> {
    let mut out = Vec::new();
    for base in &roots.game_saves {
        out.push((base.join(appid).join("achievements.json"), Format::GoldbergJson));
    }
    if let Some(a) = &roots.app_data {
        out.push((a.join("GSE Saves").join(appid).join("achievements.json"), Format::GoldbergJson));
        out.push((a.join("Goldberg SteamEmu Saves").join(appid).join("achievements.json"), Format::GoldbergJson));
        out.push((a.join("EMPRESS").join("remote").join(appid).join("achievements.json"), Format::GoldbergJson));
        out.push((a.join("Steam").join("CODEX").join(appid).join("achievements.ini"), Format::CodexIni));
    }
    if let Some(p) = &roots.public_documents {
        out.push((p.join("Steam").join("RUNE").join(appid).join("achievements.ini"), Format::CodexIni));
        out.push((p.join("Steam").join("CODEX").join(appid).join("achievements.ini"), Format::CodexIni));
        out.push((p.join("OnlineFix").join(appid).join("Stats").join("Achievements.ini"), Format::OnlineFixIni));
        out.push((p.join("OnlineFix").join(appid).join("Achievements.ini"), Format::OnlineFixIni));
    }
    out
}

/// The folders emulators save under.
#[derive(Debug, Clone, Default)]
pub struct Roots {
    pub app_data: Option<PathBuf>,
    pub public_documents: Option<PathBuf>,
    /// Where this game's own gbe_fork / Goldberg settings send its saves
    /// ([`Roots::with_game`]): each folder holds `<appid>/achievements.json`.
    pub game_saves: Vec<PathBuf>,
}

impl Roots {
    /// This PC's, from the environment Windows sets.
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_dir());
        Roots { app_data: var("APPDATA"), public_documents: var("PUBLIC").map(|p| p.join("Documents")), game_saves: Vec::new() }
    }

    /// Also where the game's own emulator settings say it saves. A gbe_fork
    /// build can keep its saves somewhere of its own choosing, in
    /// `steam_settings/configs.user.ini` (`[user::saves]`): `local_save_path`
    /// (a folder beside the game, or anywhere, for a portable build) or
    /// `saves_folder_name` (another name than `GSE Saves` under AppData).
    /// Older Goldberg builds said the same with `steam_settings/local_save.txt`.
    /// Without this, unlocks from such builds never showed.
    pub fn with_game(mut self, game_dir: &Path) -> Self {
        for settings in emulator_settings_dirs(game_dir) {
            // Relative paths are from the folder the emulator's dll is in,
            // which is where its `steam_settings` is.
            let base = settings.parent().map(Path::to_path_buf).unwrap_or_else(|| game_dir.to_path_buf());
            let resolve = |p: &str| {
                let p = PathBuf::from(p.trim());
                if p.is_absolute() { p } else { base.join(p) }
            };
            let mut found: Vec<PathBuf> = Vec::new();
            if let Ok(raw) = std::fs::read(settings.join("configs.user.ini")) {
                let (local, folder_name) = user_saves(&String::from_utf8_lossy(&raw));
                if let Some(local) = local {
                    found.push(resolve(&local));
                } else if let (Some(name), Some(app)) = (folder_name, &self.app_data) {
                    if name != "GSE Saves" && !name.contains(['/', '\\']) {
                        found.push(app.join(name));
                    }
                }
            }
            if let Ok(raw) = std::fs::read(settings.join("local_save.txt")) {
                let text = String::from_utf8_lossy(&raw);
                let line = text.trim_start_matches('\u{feff}').lines().next().unwrap_or("").trim().to_string();
                if !line.is_empty() {
                    found.push(resolve(&line));
                }
            }
            for f in found {
                if !self.game_saves.contains(&f) {
                    self.game_saves.push(f);
                }
            }
        }
        self
    }
}

/// The `steam_settings` folders of gbe_fork or Goldberg in a game that say
/// where they save.
fn emulator_settings_dirs(game_dir: &Path) -> Vec<PathBuf> {
    walkdir::WalkDir::new(game_dir)
        .max_depth(8)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_dir() && e.file_name() == "steam_settings")
        .map(|e| e.into_path())
        .filter(|d| d.join("configs.user.ini").is_file() || d.join("local_save.txt").is_file())
        .collect()
}

/// `[user::saves]` in gbe_fork's `configs.user.ini`: `local_save_path` and
/// `saves_folder_name`, trimmed, an empty one as none. Pure, for tests.
pub fn user_saves(text: &str) -> (Option<String>, Option<String>) {
    let mut in_saves = false;
    let (mut local, mut name) = (None, None);
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_saves = line.eq_ignore_ascii_case("[user::saves]");
            continue;
        }
        if !in_saves || line.starts_with(['#', ';']) {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().to_string();
        if v.is_empty() {
            continue;
        }
        match k.trim().to_ascii_lowercase().as_str() {
            "local_save_path" => local = Some(v),
            "saves_folder_name" => name = Some(v),
            _ => {}
        }
    }
    (local, name)
}

/// The save files that exist for `appid`, newest first. A watcher polls these.
pub fn save_files(roots: &Roots, appid: &str) -> Vec<PathBuf> {
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = locations(roots, appid)
        .into_iter()
        .filter_map(|(p, _)| std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (p, t)))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.1));
    files.into_iter().map(|(p, _)| p).collect()
}

/// Everything unlocked for `appid`, across every emulator's save on this PC.
/// The same achievement in two saves counts once, at its earliest time.
pub fn read_unlocked(roots: &Roots, appid: &str) -> Vec<Unlock> {
    let mut all: Vec<Unlock> = Vec::new();
    for (path, format) in locations(roots, appid) {
        let Ok(raw) = std::fs::read(&path) else { continue };
        let text = String::from_utf8_lossy(&raw);
        let text = text.trim_start_matches('\u{feff}');
        let found = match format {
            Format::GoldbergJson => parse_goldberg(text),
            Format::CodexIni => parse_ini(text, |k, v| (k.eq_ignore_ascii_case("Achieved") && v.trim() == "1").then_some(()), "UnlockTime"),
            Format::OnlineFixIni => parse_ini(text, |k, v| (k.eq_ignore_ascii_case("achieved") && v.trim().eq_ignore_ascii_case("true")).then_some(()), "timestamp"),
        };
        for u in found {
            match all.iter_mut().find(|x| x.name == u.name) {
                Some(x) => x.time = match (x.time, u.time) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                },
                None => all.push(u),
            }
        }
    }
    all
}

/// gbe_fork's save: an object keyed by name, or (older Goldberg) an array.
pub fn parse_goldberg(text: &str) -> Vec<Unlock> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Vec::new() };
    let one = |name: &str, a: &serde_json::Value| -> Option<Unlock> {
        let earned = a["earned"].as_bool().unwrap_or(false) || a["earned"].as_u64() == Some(1);
        earned.then(|| Unlock { name: name.to_string(), time: a["earned_time"].as_u64().filter(|t| *t > 0) })
    };
    match &v {
        serde_json::Value::Object(map) => map.iter().filter_map(|(k, a)| one(k, a)).collect(),
        serde_json::Value::Array(list) => list.iter().filter_map(|a| one(a["name"].as_str()?, a)).collect(),
        _ => Vec::new(),
    }
}

/// An ini of `[NAME]` sections, unlocked when `unlocked(key, value)` says so
/// for one of its lines.
fn parse_ini(text: &str, unlocked: impl Fn(&str, &str) -> Option<()>, time_key: &str) -> Vec<Unlock> {
    let mut out = Vec::new();
    let mut section: Option<(String, bool, Option<u64>)> = None;
    let flush = |s: Option<(String, bool, Option<u64>)>, out: &mut Vec<Unlock>| {
        if let Some((name, true, time)) = s {
            if !name.eq_ignore_ascii_case("SteamAchievements") && !name.eq_ignore_ascii_case("Steam") {
                out.push(Unlock { name, time });
            }
        }
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            flush(section.take(), &mut out);
            section = Some((line[1..line.len() - 1].to_string(), false, None));
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        if let Some(s) = section.as_mut() {
            if unlocked(k.trim(), v).is_some() {
                s.1 = true;
            }
            if k.trim().eq_ignore_ascii_case(time_key) {
                s.2 = v.trim().parse::<u64>().ok().filter(|t| *t > 0);
            }
        }
    }
    flush(section.take(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEAM: &str = r#"{"response":{"achievements":[
        {"internal_name":"ACH.WAKE_UP","localized_name":"You Monster","localized_desc":"Reunite with GLaDOS","icon":"WAKE_UP.jpg","icon_gray":"WAKE_UP_BW.jpg","hidden":false,"player_percent_unlocked":"64.7"},
        {"internal_name":"SECRET","localized_name":"Secret","localized_desc":"","icon":"a1b2.jpg","icon_gray":"","hidden":true}
    ]}}"#;

    #[test]
    fn steams_list_becomes_achievements() {
        let list = parse_schema("620", STEAM).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "ACH.WAKE_UP");
        assert_eq!(list[0].icon.as_deref(), Some("https://shared.fastly.steamstatic.com/community_assets/images/apps/620/WAKE_UP.jpg"));
        assert_eq!(list[0].percent, Some(64.7));
        assert!(list[1].hidden && list[1].icon_gray.is_none());
        assert!(parse_schema("620", r#"{"response":{}}"#).unwrap().is_empty());
    }

    #[test]
    fn gbe_gets_the_shape_its_own_generator_writes() {
        let list = parse_schema("620", STEAM).unwrap();
        let v = gbe_json(&list, true);
        assert_eq!(v[0]["name"], "ACH.WAKE_UP");
        assert_eq!(v[0]["displayName"], "You Monster");
        assert_eq!(v[0]["icon"], "achievement_images/WAKE_UP.jpg");
        assert_eq!(v[0]["icongray"], "achievement_images/WAKE_UP_BW.jpg");
        assert_eq!(v[1]["hidden"], 1);
        assert_eq!(v[1]["icongray"], "");
    }

    #[test]
    fn the_list_is_written_before_any_icon() {
        let dir = std::env::temp_dir().join(format!("kry-gbe-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let list = parse_schema("620", STEAM).unwrap();
        let jobs = write_gbe_list(&dir, &list).unwrap().expect("a list to write");
        // On disk at once, icons still to come: gbe_fork can record unlocks already.
        assert!(dir.join(GBE_FILE).is_file());
        assert!(dir.join(GBE_IMAGES).is_dir());
        assert_eq!(jobs.len(), 3, "two icons and one grey icon; the hidden one has no grey");
        assert!(jobs.iter().all(|j| j.dest.starts_with(dir.join(GBE_IMAGES))));
        // A folder that has a list is left alone.
        assert!(write_gbe_list(&dir, &list).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_builds_own_save_place_is_read() {
        let (local, name) = user_saves("\u{feff}[user::general]\naccount_name=x\n[user::saves]\n# a comment\nlocal_save_path = ./saves \nsaves_folder_name=\n");
        assert_eq!(local.as_deref(), Some("./saves"));
        assert_eq!(name, None);
        assert_eq!(user_saves("[user::saves]\nsaves_folder_name=My Saves\n").1.as_deref(), Some("My Saves"));
        assert_eq!(user_saves("[user::general]\nlocal_save_path=x\n"), (None, None));

        let root = std::env::temp_dir().join(format!("kryoto-ach-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("Game");
        std::fs::create_dir_all(game.join("bin/steam_settings")).unwrap();
        std::fs::write(game.join("bin/steam_settings/configs.user.ini"), "[user::saves]\nlocal_save_path=../saves\n").unwrap();
        std::fs::create_dir_all(game.join("saves/620")).unwrap();
        std::fs::write(game.join("saves/620/achievements.json"), r#"{"ACH.OWN":{"earned":true,"earned_time":1700000001}}"#).unwrap();
        let app = root.join("AppData");
        std::fs::create_dir_all(&app).unwrap();
        let plain = Roots { app_data: Some(app.clone()), ..Default::default() };
        assert!(read_unlocked(&plain, "620").is_empty(), "nothing in the usual place");
        let roots = plain.with_game(&game);
        assert_eq!(read_unlocked(&roots, "620"), vec![Unlock { name: "ACH.OWN".into(), time: Some(1700000001) }]);
        assert_eq!(save_files(&roots, "620").len(), 1);

        // Another folder name under AppData.
        std::fs::write(game.join("bin/steam_settings/configs.user.ini"), "[user::saves]\nsaves_folder_name=Kryo Saves\n").unwrap();
        std::fs::create_dir_all(app.join("Kryo Saves/620")).unwrap();
        std::fs::write(app.join("Kryo Saves/620/achievements.json"), r#"{"ACH.NAMED":{"earned":true,"earned_time":5}}"#).unwrap();
        let roots = Roots { app_data: Some(app), ..Default::default() }.with_game(&game);
        assert_eq!(read_unlocked(&roots, "620")[0].name, "ACH.NAMED");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unlocks_are_read_from_every_emulators_save() {
        let root = std::env::temp_dir().join(format!("kry-ach-{}", std::process::id()));
        let app = root.join("AppData");
        let public = root.join("Public");
        std::fs::create_dir_all(app.join("GSE Saves/620")).unwrap();
        std::fs::create_dir_all(public.join("Steam/RUNE/620")).unwrap();
        std::fs::write(
            app.join("GSE Saves/620/achievements.json"),
            r#"{"ACH.WAKE_UP":{"earned":true,"earned_time":1700000000},"LOCKED":{"earned":false,"earned_time":0}}"#,
        )
        .unwrap();
        std::fs::write(
            public.join("Steam/RUNE/620/achievements.ini"),
            "\u{feff}[SteamAchievements]\nCount=2\n[ACH.WAKE_UP]\nAchieved=1\nUnlockTime=1600000000\n[ACH.LASER]\nAchieved=1\nUnlockTime=1650000000\n[NOPE]\nAchieved=0\n",
        )
        .unwrap();
        let roots = Roots { app_data: Some(app), public_documents: Some(public), ..Default::default() };
        let mut got = read_unlocked(&roots, "620");
        got.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(
            got,
            vec![
                Unlock { name: "ACH.LASER".into(), time: Some(1650000000) },
                // Two saves, one achievement: the earlier time.
                Unlock { name: "ACH.WAKE_UP".into(), time: Some(1600000000) },
            ]
        );
        assert_eq!(save_files(&roots, "620").len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Against Steam: `cargo test -p kryoto-repair live_schema -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_schema_is_written_for_gbe() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let dir = std::env::temp_dir().join(format!("kry-gbe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let client = reqwest::Client::builder().user_agent("kryoto").build().unwrap();
        let made = rt.block_on(write_gbe_schema(&client, &dir, "620")).unwrap();
        let list: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join(GBE_FILE)).unwrap()).unwrap();
        let images = std::fs::read_dir(dir.join(GBE_IMAGES)).unwrap().count();
        println!("{} achievements, {images} icons, {} paths recorded", list.as_array().unwrap().len(), made.len());
        assert_eq!(list.as_array().unwrap().len(), 51);
        assert!(images >= 51);
        // A second run leaves it alone.
        assert!(rt.block_on(write_gbe_schema(&client, &dir, "620")).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_stats_are_allowed_without_touching_a_chosen_value() {
        assert_eq!(with_unknown_stats(""), "[main::stats]\nallow_unknown_stats=1\n");
        assert_eq!(
            with_unknown_stats("[main::general]\r\nnew_app_ticket=1\r\n[main::stats]\r\ndisable_leaderboards_create_unknown=0\r\n"),
            "[main::general]\r\nnew_app_ticket=1\r\n[main::stats]\r\nallow_unknown_stats=1\r\ndisable_leaderboards_create_unknown=0\r\n"
        );
        assert_eq!(with_unknown_stats("[main::general]\nx=1"), "[main::general]\nx=1\n[main::stats]\nallow_unknown_stats=1\n");
        let dir = std::env::temp_dir().join(format!("kry-gbe-main-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(ensure_gbe_stats_config(&dir).unwrap().is_some());
        std::fs::write(dir.join(GBE_MAIN_INI), "[main::stats]\nallow_unknown_stats=0\n").unwrap();
        assert!(ensure_gbe_stats_config(&dir).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(dir.join(GBE_MAIN_INI)).unwrap(), "[main::stats]\nallow_unknown_stats=0\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn older_goldbergs_array_and_onlinefix_read_too() {
        assert_eq!(parse_goldberg(r#"[{"name":"A","earned":true,"earned_time":5}]"#), vec![Unlock { name: "A".into(), time: Some(5) }]);
        let of = parse_ini("[A]\nachieved=true\ntimestamp=9\n[B]\nachieved=false\n", |k, v| (k.eq_ignore_ascii_case("achieved") && v.trim() == "true").then_some(()), "timestamp");
        assert_eq!(of, vec![Unlock { name: "A".into(), time: Some(9) }]);
    }
}
