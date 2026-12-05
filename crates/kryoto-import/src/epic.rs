//! Epic Games, from its own files. Only ever read.
//!
//! Windows: the Epic Games Launcher writes one manifest per installed game,
//! `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\<guid>.item` (JSON:
//! `DisplayName`, `InstallLocation`, `LaunchExecutable`, `AppName`, the
//! catalog ids, and whether it may start without Epic).
//!
//! Linux: Legendary keeps `installed.json` (`~/.config/legendary`), and
//! Heroic a Legendary of its own (`~/.config/heroic/legendaryConfig/legendary`,
//! or the Flatpak's copy under `~/.var/app/com.heroicgameslauncher.hgl`).
//!
//! Whether a game can start without Epic follows Legendary's own rule for an
//! offline start: Epic must allow it offline (`bCanRunOffline`) and it must
//! not need an ownership token. Every other game asks Epic who is playing as
//! it starts, so only Epic's launcher (or Heroic) can start it.

use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct EpicGame {
    /// Epic's id for it (`AppName`): stable, and what a launch link names.
    pub app_name: String,
    pub title: String,
    pub install_dir: PathBuf,
    /// Absolute path of the program Epic starts.
    pub executable: Option<PathBuf>,
    /// What Epic adds to its command line.
    pub arguments: Option<String>,
    pub namespace: Option<String>,
    pub catalog_item: Option<String>,
    /// Epic has to start it: it signs in to Epic as it starts.
    pub needs_launcher: bool,
    /// Epic has not finished installing or updating it.
    pub incomplete: bool,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Epic writes some flags as JSON booleans and others as `"true"` strings.
fn flag(v: &Value, key: &str) -> Option<bool> {
    match v.get(key)? {
        Value::Bool(b) => Some(*b),
        Value::String(s) => Some(s.eq_ignore_ascii_case("true")),
        _ => None,
    }
}

/// `install` joined with a launcher's relative path, whichever slashes it used.
fn joined(install: &Path, relative: &str) -> PathBuf {
    let mut out = install.to_path_buf();
    for part in relative.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        out.push(part);
    }
    out
}

/// One `.item` manifest. None for something that is not a game of its own:
/// a DLC or add-on (its main game is another), Unreal Engine and other tools,
/// or a file that is not a manifest.
pub fn parse_item(text_in: &str) -> Option<EpicGame> {
    let v: Value = serde_json::from_str(text_in.trim_start_matches('\u{feff}')).ok()?;
    let app_name = text(&v, "AppName")?;
    let install_dir = PathBuf::from(text(&v, "InstallLocation")?);
    if text(&v, "MainGameAppName").is_some_and(|main| main != app_name) {
        return None;
    }
    let categories: Vec<String> = v.get("AppCategories").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_ascii_lowercase).collect()).unwrap_or_default();
    if categories.iter().any(|c| c == "addons" || c == "engines" || c == "plugins") || (!categories.is_empty() && !categories.iter().any(|c| c == "games")) {
        return None;
    }
    let executable = text(&v, "LaunchExecutable").map(|e| joined(&install_dir, &e));
    let ownership = flag(&v, "OwnershipToken").unwrap_or(false);
    let offline = flag(&v, "bCanRunOffline").unwrap_or(true);
    Some(EpicGame {
        title: text(&v, "DisplayName").unwrap_or_else(|| app_name.clone()),
        app_name,
        install_dir,
        executable,
        arguments: text(&v, "LaunchCommand"),
        namespace: text(&v, "CatalogNamespace"),
        catalog_item: text(&v, "CatalogItemId"),
        needs_launcher: ownership || !offline,
        incomplete: flag(&v, "bIsIncompleteInstall").unwrap_or(false),
    })
}

/// Every game in a folder of `.item` manifests, by title.
pub fn read_manifests(dir: &Path) -> Vec<EpicGame> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<EpicGame> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("item")))
        .filter_map(|p| std::fs::read(&p).ok())
        .filter_map(|b| parse_item(&String::from_utf8_lossy(&b)))
        .collect();
    out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then(a.app_name.cmp(&b.app_name)));
    // One game installed twice has two manifests: the first is enough.
    out.dedup_by(|a, b| a.app_name == b.app_name);
    out
}

/// Legendary's (and Heroic's) `installed.json`: `{ "<app_name>": { ... } }`.
pub fn parse_legendary(text_in: &str) -> Vec<EpicGame> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text_in) else { return Vec::new() };
    let mut out: Vec<EpicGame> = map
        .iter()
        .filter_map(|(key, g)| {
            if flag(g, "is_dlc").unwrap_or(false) {
                return None;
            }
            let app_name = text(g, "app_name").unwrap_or_else(|| key.clone());
            let install_dir = PathBuf::from(text(g, "install_path")?);
            let executable = text(g, "executable").map(|e| joined(&install_dir, &e));
            Some(EpicGame {
                title: text(g, "title").unwrap_or_else(|| app_name.clone()),
                app_name,
                install_dir,
                executable,
                arguments: text(g, "launch_parameters"),
                namespace: None,
                catalog_item: None,
                needs_launcher: flag(g, "requires_ot").unwrap_or(false) || !flag(g, "can_run_offline").unwrap_or(true),
                incomplete: flag(g, "needs_verification").unwrap_or(false),
            })
        })
        .collect();
    out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    out
}

/// Where a folder keeps Epic's list: the manifests folder itself, or one that
/// holds it (`Data\Manifests`, the launcher's folder, `ProgramData\Epic`).
pub fn manifests_in(dir: &Path) -> Option<PathBuf> {
    let has_items = |d: &Path| std::fs::read_dir(d).map(|it| it.flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("item")))).unwrap_or(false);
    [dir.to_path_buf(), dir.join("Manifests"), dir.join("Data").join("Manifests"), dir.join("EpicGamesLauncher").join("Data").join("Manifests"), dir.join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests")]
        .into_iter()
        .find(|d| d.is_dir() && has_items(d))
}

/// Where a folder keeps a Legendary `installed.json`: in it, or in the
/// `legendary` folder in it (Heroic's `legendaryConfig`).
pub fn legendary_in(dir: &Path) -> Option<PathBuf> {
    [dir.join("installed.json"), dir.join("legendary").join("installed.json"), dir.join("legendaryConfig").join("legendary").join("installed.json")].into_iter().find(|f| f.is_file())
}

/// The games in a folder Bridge was pointed at: Epic's manifests, or a
/// Legendary list.
pub fn read_dir(dir: &Path) -> Option<Vec<EpicGame>> {
    if let Some(m) = manifests_in(dir) {
        return Some(read_manifests(&m));
    }
    let file = legendary_in(dir)?;
    Some(parse_legendary(&String::from_utf8_lossy(&std::fs::read(file).ok()?)))
}

/// The usual places, best first: the Epic Games Launcher's manifests
/// (Windows), then Legendary's own and Heroic's (native and Flatpak).
pub fn candidate_dirs(program_data: Option<&Path>, home: Option<&Path>, xdg_config: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(pd) = program_data {
        out.push(pd.join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests"));
    }
    let config = xdg_config.map(Path::to_path_buf).or_else(|| home.map(|h| h.join(".config")));
    if let Some(c) = &config {
        out.push(c.join("legendary"));
        out.push(c.join("heroic").join("legendaryConfig").join("legendary"));
    }
    if let Some(h) = home {
        out.push(h.join(".var").join("app").join("com.heroicgameslauncher.hgl").join("config").join("heroic").join("legendaryConfig").join("legendary"));
    }
    out
}

/// The link Epic's own desktop shortcuts use to start a game: the launcher
/// opens, signs the player in and starts it.
pub fn launch_link(namespace: &str, item: &str, app_name: &str) -> String {
    let part = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect::<String>();
    format!("com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true", part(namespace), part(item), part(app_name))
}

/// Is this one of [`launch_link`]'s links, and nothing more?
pub fn is_launch_link(link: &str) -> bool {
    let Some(rest) = link.strip_prefix("com.epicgames.launcher://apps/") else { return false };
    let Some(ids) = rest.strip_suffix("?action=launch&silent=true") else { return false };
    let parts: Vec<&str> = ids.split("%3A").collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() <= 64 && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = r#"{
        "FormatVersion": 0,
        "bIsIncompleteInstall": false,
        "LaunchCommand": "-nosplash",
        "LaunchExecutable": "Binaries/Win64/Lantern.exe",
        "bCanRunOffline": true,
        "OwnershipToken": "false",
        "AppCategories": ["public", "games", "applications"],
        "DisplayName": "Lantern Rite",
        "InstallLocation": "D:\\Epic Games\\LanternRite",
        "CatalogNamespace": "lantern",
        "CatalogItemId": "4f2c9a",
        "AppName": "Lantern",
        "MainGameAppName": "Lantern"
    }"#;

    #[test]
    fn a_manifest_names_the_game_its_program_and_how_it_starts() {
        let g = parse_item(ITEM).unwrap();
        assert_eq!((g.app_name.as_str(), g.title.as_str(), g.arguments.as_deref()), ("Lantern", "Lantern Rite", Some("-nosplash")));
        let exe = g.executable.unwrap();
        assert!(exe.starts_with("D:\\Epic Games\\LanternRite") && exe.ends_with("Lantern.exe") && exe.to_string_lossy().contains("Win64"));
        assert!(!g.needs_launcher && !g.incomplete);
        assert_eq!((g.namespace.as_deref(), g.catalog_item.as_deref()), (Some("lantern"), Some("4f2c9a")));
    }

    #[test]
    fn a_game_that_signs_in_to_epic_needs_its_launcher() {
        let token = ITEM.replace(r#""OwnershipToken": "false""#, r#""OwnershipToken": "true""#);
        assert!(parse_item(&token).unwrap().needs_launcher);
        let online = ITEM.replace(r#""bCanRunOffline": true"#, r#""bCanRunOffline": false"#);
        assert!(parse_item(&online).unwrap().needs_launcher);
    }

    #[test]
    fn dlc_tools_and_strangers_are_not_games() {
        assert!(parse_item(&ITEM.replace(r#""MainGameAppName": "Lantern""#, r#""MainGameAppName": "Other""#)).is_none());
        assert!(parse_item(&ITEM.replace(r#""games", "applications""#, r#""addons""#)).is_none());
        assert!(parse_item(&ITEM.replace(r#""public", "games", "applications""#, r#""engines""#)).is_none());
        assert!(parse_item("not json").is_none());
        // A byte-order mark, as Notepad leaves one.
        assert!(parse_item(&format!("\u{feff}{ITEM}")).is_some());
    }

    #[test]
    fn legendary_lists_its_games_and_their_rules() {
        let json = r#"{
            "Sugar": { "app_name": "Sugar", "title": "RiME", "install_path": "/home/p/Games/Heroic/RiME", "executable": "RiME.exe", "launch_parameters": "", "can_run_offline": true, "requires_ot": false, "is_dlc": false },
            "Fortress": { "app_name": "Fortress", "title": "Fortress", "install_path": "/home/p/Games/Fortress", "executable": "bin/Fortress.exe", "can_run_offline": false, "is_dlc": false },
            "SugarDLC": { "app_name": "SugarDLC", "title": "RiME Soundtrack", "install_path": "/x", "is_dlc": true }
        }"#;
        let games = parse_legendary(json);
        assert_eq!(games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Fortress", "RiME"]);
        assert!(games[0].needs_launcher && !games[1].needs_launcher);
        assert_eq!(games[1].executable.as_deref(), Some(Path::new("/home/p/Games/Heroic/RiME/RiME.exe")));
        assert_eq!(games[1].arguments, None);
    }

    #[test]
    fn a_folder_is_found_from_the_one_above_it() {
        let root = std::env::temp_dir().join(format!("kryoto-epic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let manifests = root.join("Data").join("Manifests");
        std::fs::create_dir_all(&manifests).unwrap();
        std::fs::write(manifests.join("A1.item"), ITEM).unwrap();
        std::fs::write(manifests.join("A2.item"), ITEM).unwrap();
        std::fs::write(manifests.join("notes.txt"), "x").unwrap();
        assert_eq!(manifests_in(&root).as_deref(), Some(manifests.as_path()));
        // The same game twice comes once.
        assert_eq!(read_dir(&root).unwrap().len(), 1);
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(read_dir(&empty).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn launch_links_are_epics_own_and_nothing_else() {
        let link = launch_link("lantern", "4f2c9a", "Lantern");
        assert_eq!(link, "com.epicgames.launcher://apps/lantern%3A4f2c9a%3ALantern?action=launch&silent=true");
        assert!(is_launch_link(&link));
        // Nothing can ride along in a name.
        assert_eq!(launch_link("a&b", "c d", "e?f"), "com.epicgames.launcher://apps/ab%3Acd%3Aef?action=launch&silent=true");
        assert!(!is_launch_link("com.epicgames.launcher://apps/a%3Ab?action=launch&silent=true"));
        assert!(!is_launch_link("com.epicgames.launcher://store/a%3Ab%3Ac?action=launch&silent=true"));
        assert!(!is_launch_link("https://evil.example/apps/a%3Ab%3Ac?action=launch&silent=true"));
    }

    #[test]
    fn the_usual_places_follow_each_system() {
        let dirs = candidate_dirs(Some(Path::new("C:\\ProgramData")), Some(Path::new("/home/p")), None);
        assert!(dirs[0].ends_with("Manifests"));
        assert!(dirs.iter().any(|d| d.ends_with(Path::new(".config/heroic/legendaryConfig/legendary"))));
        assert!(dirs.iter().any(|d| d.to_string_lossy().contains("com.heroicgameslauncher.hgl")));
    }
}
