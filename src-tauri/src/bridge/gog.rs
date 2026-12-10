//! GOG on Bridge. What its installers and GOG Galaxy leave is read by
//! `kryoto-import` (`gog.rs`): Windows' list of installed GOG games (the
//! registry, read here), the `goggame-<id>.info` in each game's folder, and on
//! Linux Heroic's GOG list. Nothing of GOG's is ever written.
//!
//! GOG hands its games over like Playnite: each one is matched on this PC
//! against Kryoto's catalog, a game Kryoto has becomes a Kryoto game, and the
//! rest stay the player's own, never sent anywhere. GOG games have no DRM, so
//! Kryoto starts each from its own program, Galaxy or not.
//!
//! The folder Bridge shows is where the games are (`C:\GOG Games` by
//! default); choosing another one finds games from offline installers too.

use super::{env_path, Incoming, Provider, ReadProblem};
use kryoto_import::gog::{self as gg, GogGame, RegistryGame};
use std::path::{Path, PathBuf};

pub(super) struct Gog;

/// Debug builds only: a test folder of GOG game folders, with `registry.json`
/// standing in for Windows' keys. Set, it is the only thing read: never this
/// PC's registry or Heroic.
fn dev_dir() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    return env_path("KRYOTO_DEV_GOG_DIR");
    #[cfg(not(debug_assertions))]
    None
}

/// Windows' list of installed GOG games, one key per game.
#[cfg(windows)]
fn registry() -> Vec<RegistryGame> {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};
    const GAMES: &str = r"SOFTWARE\GOG.com\Games";
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: a NUL-terminated key name and an out handle, closed below.
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(GAMES).as_ptr(), 0, KEY_READ | KEY_WOW64_32KEY, &mut key) } != 0 {
        return Vec::new();
    }
    let mut ids = Vec::new();
    for i in 0..4096u32 {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: a buffer and its length in characters; the rest unused.
        let r = unsafe { RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        if r != 0 {
            break;
        }
        ids.push(String::from_utf16_lossy(&name[..len as usize]));
    }
    // SAFETY: the key opened above.
    unsafe { RegCloseKey(key) };
    // The 32-bit view, where GOG's installers write (WOW6432Node).
    let value = |id: &str, v: &str| crate::vr::reg_string(HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\WOW6432Node\GOG.com\Games\{id}"), v).unwrap_or_default();
    ids.iter()
        .map(|id| RegistryGame {
            game_id: Some(value(id, "gameID")).filter(|g| !g.is_empty()).unwrap_or_else(|| id.clone()),
            name: value(id, "gameName"),
            path: value(id, "path"),
            exe: value(id, "exe"),
            launch_param: value(id, "launchParam"),
            depends_on: value(id, "dependsOn"),
        })
        .collect()
}

#[cfg(not(windows))]
fn registry() -> Vec<RegistryGame> {
    Vec::new()
}

/// The keys to read: the test folder's stand-in, or Windows' own.
fn keys() -> Vec<RegistryGame> {
    match dev_dir() {
        Some(dev) => gg::registry_file(&dev).unwrap_or_default(),
        None => registry(),
    }
}

/// The folder most of the installed games share, for Bridge to show.
/// Never returns a filesystem / drive root (`C:\`, `/`), which would cause
/// `gg::scan` to walk two levels deep across the whole drive.
fn common_parent(games: &[GogGame]) -> Option<PathBuf> {
    let parents: Vec<&Path> = games.iter().filter_map(|g| g.install_dir.parent()).collect();
    let first = *parents.first()?;
    if first.parent().is_none() {
        return Some(games[0].install_dir.clone());
    }
    let same = |a: &Path, b: &Path| a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase();
    parents.iter().all(|p| same(p, first)).then(|| first.to_path_buf()).or_else(|| Some(games[0].install_dir.clone()))
}

/// One of GOG's games as Bridge takes it. Pure, for the tests.
pub(super) fn incoming(g: GogGame) -> Incoming {
    let cannot = g.executable.is_none().then(|| "GOG has no program on record for it.".to_string());
    Incoming {
        key: g.id,
        title: g.title,
        executable: g.executable.map(|e| e.to_string_lossy().into_owned()),
        folder: Some(g.install_dir.to_string_lossy().into_owned()),
        launch_options: super::arguments_line(g.arguments.as_deref()),
        cannot,
        ..Default::default()
    }
}

impl Provider for Gog {
    fn id(&self) -> &'static str {
        "gog"
    }

    fn name(&self) -> &'static str {
        "GOG"
    }

    /// Galaxy keeps nothing Bridge reads open.
    fn reads_while_open(&self) -> bool {
        true
    }

    /// The folder picked, when it holds GOG games or Heroic's list; else where
    /// the installed games are; else Heroic's folder.
    fn locate(&self, picked: Option<&str>) -> Option<PathBuf> {
        let has_games = |d: &Path| gg::heroic_in(d).is_some() || !gg::scan(d).is_empty();
        if let Some(dir) = picked.map(str::trim).filter(|d| !d.is_empty()) {
            let d = Path::new(dir);
            return has_games(d).then(|| d.to_path_buf());
        }
        if let Some(dev) = dev_dir() {
            return (dev.join("registry.json").is_file() || has_games(&dev)).then_some(dev);
        }
        if let Some(dir) = common_parent(&gg::from_registry(&keys())) {
            return Some(dir);
        }
        let home = env_path("HOME");
        gg::heroic_dirs(home.as_deref(), env_path("XDG_CONFIG_HOME").as_deref()).into_iter().find(|d| gg::heroic_in(d).is_some())
    }

    fn running(&self) -> bool {
        if dev_dir().is_some() {
            return false;
        }
        super::process_running(&["galaxyclient.exe"], |_, _| false)
    }

    /// Windows' list and the folder's games together (Heroic's list instead
    /// when the folder is Heroic's), each game once.
    fn read(&self, dir: &Path) -> Result<Vec<Incoming>, ReadProblem> {
        let games = match gg::heroic_in(dir) {
            Some(list) => gg::parse_heroic(&String::from_utf8_lossy(&std::fs::read(list).map_err(|e| ReadProblem::Other(e.to_string()))?)),
            None => gg::merged(vec![gg::from_registry(&keys()), gg::scan(dir)]),
        };
        if games.is_empty() {
            return Err(ReadProblem::Other("No GOG games in that folder.".into()));
        }
        Ok(games.into_iter().map(incoming).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_comes_with_its_program_and_arguments() {
        let h = incoming(GogGame { id: "1207658924".into(), title: "Fallout 2".into(), install_dir: PathBuf::from(r"C:\GOG Games\Fallout 2"), executable: Some(PathBuf::from(r"C:\GOG Games\Fallout 2\fallout2HR.exe")), arguments: Some("-windowed".into()) });
        assert_eq!((h.key.as_str(), h.executable.as_deref(), h.launch_options.as_deref(), h.cannot.as_deref()), ("1207658924", Some(r"C:\GOG Games\Fallout 2\fallout2HR.exe"), Some("%command% -windowed"), None));
        assert!(Gog.launch_url(&h).is_none());
        let none = incoming(GogGame { id: "2".into(), title: "Old".into(), ..Default::default() });
        assert!(none.cannot.is_some());
    }

    #[test]
    fn the_folder_shown_is_the_one_the_games_share() {
        let g = |dir: &str| GogGame { install_dir: PathBuf::from(dir), ..Default::default() };
        assert_eq!(common_parent(&[g("C:/GOG Games/A"), g("c:/gog games/B")]), Some(PathBuf::from("C:/GOG Games")));
        assert_eq!(common_parent(&[g("C:/GOG Games/A"), g("D:/Other/B")]), Some(PathBuf::from("C:/GOG Games/A")));
        // A game directly under a drive root must never trigger a drive-wide scan.
        assert_eq!(common_parent(&[g(r"D:\Witcher3")]), Some(PathBuf::from(r"D:\Witcher3")));
        assert_eq!(common_parent(&[]), None);
    }
}
