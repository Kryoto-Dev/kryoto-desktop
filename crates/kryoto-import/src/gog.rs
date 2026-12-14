//! GOG, from what its installers and GOG Galaxy leave behind. Only ever read.
//!
//! Every GOG game folder holds `goggame-<id>.info` (JSON: the game's name and
//! its play tasks, the primary one being the program Galaxy starts), whether
//! it came from Galaxy or an offline installer. Windows also lists installed
//! games in the registry (`HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<id>`:
//! `gameName`, `path`, `exe`, `launchParam`, `dependsOn` for a DLC); the app
//! reads those values and hands them here as [`RegistryGame`]s, and a test
//! folder's `registry.json` stands in for them. On Linux, Heroic lists the GOG
//! games it installed in `gog_store/installed.json`.
//!
//! GOG games have no DRM, so each one starts from its own program.

use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GogGame {
    /// GOG's product id.
    pub id: String,
    pub title: String,
    pub install_dir: PathBuf,
    /// Absolute path of the program its primary play task starts.
    pub executable: Option<PathBuf>,
    pub arguments: Option<String>,
}

/// One game's registry key, by Windows' value names.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct RegistryGame {
    #[serde(rename = "gameID", default)]
    pub game_id: String,
    #[serde(rename = "gameName", default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub exe: String,
    #[serde(rename = "launchParam", default)]
    pub launch_param: String,
    /// The game a DLC belongs to; empty for a game.
    #[serde(rename = "dependsOn", default)]
    pub depends_on: String,
}

/// What a `goggame-<id>.info` says.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Info {
    pub id: String,
    /// The game a DLC's file belongs to; the id itself for a game.
    pub root_id: String,
    pub name: String,
    /// The primary play task's program and arguments, relative to the folder.
    pub path: Option<String>,
    pub arguments: Option<String>,
}

fn text(v: &Value, key: &str) -> Option<String> {
    match v.get(key)? {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn parse_info(text_in: &str) -> Option<Info> {
    let v: Value = serde_json::from_str(text_in.trim_start_matches('\u{feff}')).ok()?;
    let id = text(&v, "gameId")?;
    let tasks = v.get("playTasks").and_then(Value::as_array).cloned().unwrap_or_default();
    let is_file = |t: &&Value| t.get("type").and_then(Value::as_str).is_none_or(|k| k == "FileTask") && text(t, "path").is_some();
    // The primary game task, else the first program of the game's own.
    let task = tasks
        .iter()
        .filter(is_file)
        .find(|t| t.get("isPrimary").and_then(Value::as_bool) == Some(true))
        .or_else(|| tasks.iter().filter(is_file).find(|t| t.get("category").and_then(Value::as_str).is_none_or(|c| c == "game")));
    Some(Info {
        root_id: text(&v, "rootGameId").unwrap_or_else(|| id.clone()),
        name: text(&v, "name").unwrap_or_default(),
        path: task.and_then(|t| text(t, "path")),
        arguments: task.and_then(|t| text(t, "arguments")),
        id,
    })
}

fn joined(install: &Path, relative: &str) -> PathBuf {
    let mut out = install.to_path_buf();
    for part in relative.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        out.push(part);
    }
    out
}

/// The game's own info file in a folder (not a DLC's), `id` when known.
pub fn info_in(dir: &Path, id: Option<&str>) -> Option<Info> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut infos: Vec<Info> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            name.starts_with("goggame-") && name.ends_with(".info")
        })
        .filter_map(|e| std::fs::read(e.path()).ok())
        .filter_map(|b| parse_info(&String::from_utf8_lossy(&b)))
        .collect();
    infos.sort_by(|a, b| a.id.cmp(&b.id));
    match id {
        Some(id) => infos.into_iter().find(|i| i.id == id),
        None => infos.into_iter().find(|i| i.id == i.root_id),
    }
}

fn game_at(dir: &Path, info: Info) -> GogGame {
    GogGame {
        title: if info.name.is_empty() { dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() } else { info.name },
        executable: info.path.as_deref().map(|p| joined(dir, p)),
        arguments: info.arguments,
        install_dir: dir.to_path_buf(),
        id: info.id,
    }
}

/// The games in a folder of GOG games: the folder itself when it is one, and
/// those up to two levels down (`GOG Games\<game>`, `D:\Games\GOG\<game>`).
pub fn scan(root: &Path) -> Vec<GogGame> {
    let mut out = Vec::new();
    let mut look = |dir: &Path| {
        if let Some(info) = info_in(dir, None) {
            out.push(game_at(dir, info));
            return true;
        }
        false
    };
    if !look(root) {
        let subdirs = |d: &Path| -> Vec<PathBuf> { std::fs::read_dir(d).map(|it| it.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default() };
        for one in subdirs(root) {
            if !look(&one) {
                for two in subdirs(&one) {
                    look(&two);
                }
            }
        }
    }
    sorted(out)
}

/// Games from the registry's keys, each with its program from the info file
/// in its folder when that has one (the registry's `exe` otherwise). DLC and
/// keys with no folder are left out.
pub fn from_registry(keys: &[RegistryGame]) -> Vec<GogGame> {
    let games = keys
        .iter()
        .filter(|k| k.depends_on.trim().is_empty() && !k.game_id.trim().is_empty() && !k.path.trim().is_empty())
        .map(|k| {
            let dir = PathBuf::from(k.path.trim());
            match info_in(&dir, Some(k.game_id.trim())) {
                Some(info) => {
                    let mut g = game_at(&dir, info);
                    if !k.name.trim().is_empty() {
                        g.title = k.name.trim().to_string();
                    }
                    g
                }
                None => GogGame {
                    id: k.game_id.trim().to_string(),
                    title: k.name.trim().to_string(),
                    executable: Some(k.exe.trim()).filter(|e| !e.is_empty()).map(PathBuf::from),
                    arguments: Some(k.launch_param.trim().to_string()).filter(|a| !a.is_empty()),
                    install_dir: dir,
                },
            }
        })
        .collect();
    sorted(games)
}

/// Heroic's `gog_store/installed.json`: each game's folder, its info file for
/// the rest. A Linux build of a game starts from its `start.sh`.
pub fn parse_heroic(text_in: &str) -> Vec<GogGame> {
    let Ok(v) = serde_json::from_str::<Value>(text_in) else { return Vec::new() };
    let list = v.get("installed").and_then(Value::as_array).cloned().unwrap_or_default();
    let games = list
        .iter()
        .filter(|g| g.get("is_dlc").and_then(Value::as_bool) != Some(true))
        .filter_map(|g| {
            let id = text(g, "appName")?;
            let dir = PathBuf::from(text(g, "install_path")?);
            let linux = text(g, "platform").is_some_and(|p| p.eq_ignore_ascii_case("linux"));
            let mut game = match info_in(&dir, Some(&id)) {
                Some(info) => game_at(&dir, info),
                None => GogGame { id: id.clone(), title: dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(id), install_dir: dir.clone(), ..Default::default() },
            };
            if linux {
                game.executable = Some(dir.join("start.sh"));
                game.arguments = None;
            }
            Some(game)
        })
        .collect();
    sorted(games)
}

/// Heroic's list in a folder: Heroic's config folder, or the `gog_store` in it.
pub fn heroic_in(dir: &Path) -> Option<PathBuf> {
    [dir.join("installed.json"), dir.join("gog_store").join("installed.json")].into_iter().find(|f| f.is_file() && f.parent().is_some_and(|p| p.ends_with("gog_store")))
}

/// The `registry.json` in a test folder, standing in for Windows' keys.
pub fn registry_file(dir: &Path) -> Option<Vec<RegistryGame>> {
    serde_json::from_slice(&std::fs::read(dir.join("registry.json")).ok()?).ok()
}

/// Heroic's config folders, native and Flatpak.
pub fn heroic_dirs(home: Option<&Path>, xdg_config: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(c) = xdg_config.map(Path::to_path_buf).or_else(|| home.map(|h| h.join(".config"))) {
        out.push(c.join("heroic"));
    }
    if let Some(h) = home {
        out.push(h.join(".var").join("app").join("com.heroicgameslauncher.hgl").join("config").join("heroic"));
    }
    out
}

/// One of each game, by id; the first seen wins.
pub fn merged(lists: Vec<Vec<GogGame>>) -> Vec<GogGame> {
    let mut out: Vec<GogGame> = Vec::new();
    for g in lists.into_iter().flatten() {
        if !out.iter().any(|o| o.id == g.id) {
            out.push(g);
        }
    }
    sorted(out)
}

fn sorted(mut games: Vec<GogGame>) -> Vec<GogGame> {
    games.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then(a.id.cmp(&b.id)));
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(id: &str, root: &str, name: &str, path: &str) -> String {
        format!(
            r#"{{"gameId":"{id}","rootGameId":"{root}","name":"{name}","playTasks":[
                {{"category":"document","isPrimary":false,"type":"URLTask","link":"https://gog.com","name":"Manual"}},
                {{"category":"game","isPrimary":true,"type":"FileTask","path":"{path}","arguments":"-windowed","workingDir":"","name":"{name}"}}
            ]}}"#
        )
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kryoto-gog-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_info_file_names_the_primary_program() {
        let i = parse_info(&info("1207658924", "1207658924", "Fallout 2", "bin\\\\fallout2HR.exe")).unwrap();
        assert_eq!((i.id.as_str(), i.name.as_str(), i.path.as_deref(), i.arguments.as_deref()), ("1207658924", "Fallout 2", Some("bin\\fallout2HR.exe"), Some("-windowed")));
        // Ids as numbers, no tasks: still a game, with nothing to start yet.
        let bare = parse_info(r#"{"gameId":42,"name":"Old"}"#).unwrap();
        assert_eq!((bare.id.as_str(), bare.root_id.as_str(), bare.path), ("42", "42", None));
    }

    #[test]
    fn a_folder_of_games_is_scanned_two_levels_down_without_dlc() {
        let root = scratch("scan");
        let fo = root.join("Fallout 2");
        std::fs::create_dir_all(fo.join("bin")).unwrap();
        std::fs::write(fo.join("goggame-1207658924.info"), info("1207658924", "1207658924", "Fallout 2", "bin/fallout2HR.exe")).unwrap();
        // A DLC's file beside the game's own.
        std::fs::write(fo.join("goggame-99.info"), info("99", "1207658924", "Fallout 2 Soundtrack", "x.exe")).unwrap();
        let deep = root.join("More").join("Lantern Rite");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("goggame-7.info"), info("7", "7", "Lantern Rite", "Lantern.exe")).unwrap();
        let games = scan(&root);
        assert_eq!(games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Fallout 2", "Lantern Rite"]);
        assert_eq!(games[0].executable.as_deref(), Some(fo.join("bin").join("fallout2HR.exe").as_path()));
        // Pointed at the game's own folder, it is the one game.
        assert_eq!(scan(&deep).len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn registry_keys_become_games_with_their_info_file_first() {
        let root = scratch("registry");
        let with_info = root.join("Witcher");
        std::fs::create_dir_all(&with_info).unwrap();
        std::fs::write(with_info.join("goggame-1.info"), info("1", "1", "The Witcher (info)", "bin/x64/witcher.exe")).unwrap();
        let keys = vec![
            RegistryGame { game_id: "1".into(), name: "The Witcher".into(), path: with_info.to_string_lossy().into(), exe: "ignored.exe".into(), ..Default::default() },
            RegistryGame { game_id: "2".into(), name: "Old Offline".into(), path: root.join("Old").to_string_lossy().into(), exe: "C:\\GOG Games\\Old\\old.exe".into(), launch_param: "-x".into(), ..Default::default() },
            RegistryGame { game_id: "3".into(), name: "A DLC".into(), path: root.to_string_lossy().into(), depends_on: "1".into(), ..Default::default() },
        ];
        let games = from_registry(&keys);
        assert_eq!(games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Old Offline", "The Witcher"]);
        assert_eq!((games[0].executable.as_deref(), games[0].arguments.as_deref()), (Some(Path::new("C:\\GOG Games\\Old\\old.exe")), Some("-x")));
        assert!(games[1].executable.as_ref().unwrap().ends_with("witcher.exe"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_test_registry_file_reads_windows_value_names() {
        let root = scratch("regfile");
        std::fs::write(root.join("registry.json"), r#"[{"gameID":"5","gameName":"Five","path":"D:\\GOG\\Five","exe":"D:\\GOG\\Five\\five.exe","launchParam":"","dependsOn":""}]"#).unwrap();
        let keys = registry_file(&root).unwrap();
        assert_eq!((keys[0].game_id.as_str(), keys[0].name.as_str()), ("5", "Five"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn heroic_lists_windows_and_linux_builds() {
        let root = scratch("heroic");
        let win = root.join("Gwent");
        std::fs::create_dir_all(&win).unwrap();
        std::fs::write(win.join("goggame-11.info"), info("11", "11", "Gwent", "Gwent.exe")).unwrap();
        let json = format!(
            r#"{{"installed":[
                {{"platform":"windows","appName":"11","install_path":"{}","is_dlc":false}},
                {{"platform":"linux","appName":"12","install_path":"/home/p/Games/Heroic/Stardew","is_dlc":false}},
                {{"platform":"windows","appName":"13","install_path":"/x","is_dlc":true}}
            ]}}"#,
            win.to_string_lossy().replace('\\', "\\\\")
        );
        let games = parse_heroic(&json);
        assert_eq!(games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Gwent", "Stardew"]);
        assert_eq!(games[1].executable.as_deref(), Some(Path::new("/home/p/Games/Heroic/Stardew/start.sh")));
        let store = root.join("gog_store");
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(store.join("installed.json"), "{}").unwrap();
        assert_eq!(heroic_in(&root), Some(store.join("installed.json")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_game_found_twice_comes_once() {
        let a = GogGame { id: "1".into(), title: "A".into(), ..Default::default() };
        let b = GogGame { id: "1".into(), title: "A again".into(), ..Default::default() };
        let c = GogGame { id: "2".into(), title: "B".into(), ..Default::default() };
        let all = merged(vec![vec![a.clone()], vec![b, c]]);
        assert_eq!(all.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    }
}
