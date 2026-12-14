//! Epic Games on Bridge. Its list is read by `kryoto-import` (`epic.rs`): the
//! Epic Games Launcher's install manifests on Windows, Legendary's or
//! Heroic's `installed.json` on Linux. Nothing of Epic's is ever written.
//!
//! Epic hands its games over like Playnite: each one is matched on this PC
//! against Kryoto's catalog, a game Kryoto has becomes a Kryoto game, and the
//! rest stay the player's own, never sent anywhere. Kryoto starts each from
//! its own program, which works for a game Epic lets start offline.
//!
//! A game that signs in to Epic as it starts (an ownership token, or no
//! offline start: Legendary's own rule) cannot start that way. On Windows it
//! stays in Epic, like a Steam game: it shows in the Library and Play opens
//! Epic's own launch link, so Epic signs the player in and starts it. On
//! Linux the review says to start it from Heroic or Legendary.

use super::{env_path, Incoming, Provider, ReadProblem};
use kryoto_import::epic::{self as ep, EpicGame};
use std::path::{Path, PathBuf};

pub(super) struct Epic;

/// Debug builds only: a test folder of `.item` manifests (or a Legendary
/// `installed.json`) instead of this PC's Epic. Set, it is the only one read.
fn dev_dir() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    return env_path("KRYOTO_DEV_EPIC_DIR");
    #[cfg(not(debug_assertions))]
    None
}

/// Epic's own launch link for a game it has to start, when it can start it
/// from here: the Epic Games Launcher on Windows, with the game's catalog ids.
fn link_for(g: &EpicGame) -> Option<String> {
    if !g.needs_launcher || !(cfg!(windows) || dev_dir().is_some()) {
        return None;
    }
    Some(ep::launch_link(g.namespace.as_deref()?, g.catalog_item.as_deref()?, &g.app_name))
}

/// One of Epic's games as Bridge takes it. Pure, for the tests.
pub(super) fn incoming(g: EpicGame) -> Incoming {
    let link = link_for(&g);
    let cannot = if g.incomplete {
        Some("Epic is still installing or updating it.".to_string())
    } else if g.needs_launcher && link.is_none() {
        Some("It signs in to Epic as it starts: play it from Heroic or Legendary.".to_string())
    } else if g.executable.is_none() {
        Some("Epic has no program on record for it.".to_string())
    } else {
        None
    };
    Incoming {
        key: g.app_name,
        title: g.title,
        executable: g.executable.map(|e| e.to_string_lossy().into_owned()),
        folder: Some(g.install_dir.to_string_lossy().into_owned()),
        launch_options: super::arguments_line(g.arguments.as_deref()),
        launch: link,
        cannot,
        ..Default::default()
    }
}

impl Provider for Epic {
    fn id(&self) -> &'static str {
        "epic"
    }

    fn name(&self) -> &'static str {
        "Epic Games"
    }

    /// Its list is plain files Epic rewrites whole, safe to read while it runs.
    fn reads_while_open(&self) -> bool {
        true
    }

    /// The folder picked (the manifests folder or one above it, or a folder
    /// holding Legendary's list), else Epic's own, else Legendary's or Heroic's.
    fn locate(&self, picked: Option<&str>) -> Option<PathBuf> {
        let found = |d: &Path| (ep::manifests_in(d).is_some() || ep::legendary_in(d).is_some()).then(|| d.to_path_buf());
        if let Some(dir) = picked.map(str::trim).filter(|d| !d.is_empty()) {
            return found(Path::new(dir));
        }
        if let Some(dev) = dev_dir() {
            return found(&dev);
        }
        let home = env_path("HOME").or_else(|| env_path("USERPROFILE"));
        let program_data = env_path("ProgramData").or_else(|| env_path("PROGRAMDATA"));
        ep::candidate_dirs(program_data.as_deref(), home.as_deref(), env_path("XDG_CONFIG_HOME").as_deref()).into_iter().find_map(|d| found(&d))
    }

    fn running(&self) -> bool {
        if dev_dir().is_some() {
            return false;
        }
        super::process_running(&["epicgameslauncher.exe", "heroic", "legendary"], |_, exe| exe.contains("com.heroicgameslauncher.hgl"))
    }

    fn read(&self, dir: &Path) -> Result<Vec<Incoming>, ReadProblem> {
        let games = ep::read_dir(dir).ok_or_else(|| ReadProblem::Other("No Epic Games list in that folder.".into()))?;
        Ok(games.into_iter().map(incoming).collect())
    }

    /// For a game that signs in to Epic: Epic's own launch link.
    fn launch_url(&self, game: &Incoming) -> Option<String> {
        game.launch.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(needs: bool) -> EpicGame {
        EpicGame {
            app_name: "Lantern".into(),
            title: "Lantern Rite".into(),
            install_dir: PathBuf::from(r"D:\Epic Games\LanternRite"),
            executable: Some(PathBuf::from(r"D:\Epic Games\LanternRite\Lantern.exe")),
            arguments: Some("-nosplash".into()),
            namespace: Some("lantern".into()),
            catalog_item: Some("4f2c9a".into()),
            needs_launcher: needs,
            incomplete: false,
        }
    }

    #[test]
    fn a_game_that_starts_offline_comes_with_its_program() {
        let h = incoming(game(false));
        assert_eq!((h.key.as_str(), h.executable.as_deref(), h.launch_options.as_deref()), ("Lantern", Some(r"D:\Epic Games\LanternRite\Lantern.exe"), Some("%command% -nosplash")));
        assert_eq!((h.launch, h.cannot), (None, None));
        assert!(Epic.launch_url(&incoming(game(false))).is_none());
    }

    #[test]
    fn a_game_that_signs_in_stays_in_epic_on_windows_and_says_so_elsewhere() {
        let h = incoming(game(true));
        if cfg!(windows) {
            assert_eq!(h.launch.as_deref(), Some("com.epicgames.launcher://apps/lantern%3A4f2c9a%3ALantern?action=launch&silent=true"));
            assert!(h.cannot.is_none());
            assert!(super::super::launcher_link(h.launch.as_deref().unwrap()));
        } else {
            assert!(h.launch.is_none());
            assert!(h.cannot.unwrap().contains("Heroic"));
        }
        // Legendary's list has no catalog ids: no link to make, so it says why.
        let mut legendary = game(true);
        legendary.namespace = None;
        let h = incoming(legendary);
        assert!(h.launch.is_none() && h.cannot.is_some());
    }

    #[test]
    fn an_unfinished_install_waits() {
        let mut g = game(false);
        g.incomplete = true;
        assert!(incoming(g).cannot.unwrap().contains("still installing"));
    }
}
