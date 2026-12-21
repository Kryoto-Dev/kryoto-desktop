use crate::{
    crack::{self, EmuIdentity},
    detection::{self, Evidence, GameIdentity},
    hubcap::Dlc,
    journal::{self, Journal},
    release,
    settings::Emulator,
    Cancel,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize)]
pub struct Probe {
    pub game: GameIdentity,
    pub evidence: Vec<String>,
    pub undo_available: bool,
    pub interrupted: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepairReport {
    pub game: GameIdentity,
    pub source: String,
    pub version: String,
    pub archive_sha256: String,
    pub dlls_replaced: usize,
    pub interfaces_generated: usize,
    pub warnings: Vec<String>,
}

pub async fn identify(
    client: &reqwest::Client,
    root: &Path,
    trusted_slug: Option<&str>,
    known: Option<&GameIdentity>,
) -> Result<(GameIdentity, Evidence), String> {
    let evidence = detection::scan(root)?;
    let slug = trusted_slug.or_else(|| evidence.slugs.first().map(String::as_str));
    let game = if let Some(slug) = slug {
        if !detection::safe_slug(slug) {
            return Err("Invalid Kryoto game link.".into());
        }
        let res = client
            .get(format!("https://kryo.to/api/games/{slug}"))
            .send()
            .await
            .map_err(|e| format!("Could not verify this game on Kryoto: {e}"))?;
        match unlisted(
            res.status().as_u16(),
            slug,
            known,
            evidence.appids.first(),
        ) {
            Some(game) => game,
            None => {
                let json: serde_json::Value = res
                    .error_for_status()
                    .map_err(|_| "This game is not available on Kryoto.")?
                    .json()
                    .await
                    .map_err(|_| "Kryoto's game details were unreadable.")?;
                serde_json::from_value::<GameIdentity>(json["game"].clone())
                    .map_err(|_| "Kryoto has no valid Steam identity for this game.")?
            }
        }
    } else if let Some(id) = evidence.appids.first() {
        let json: serde_json::Value = client
            .get("https://kryo.to/api/games/resolve")
            .query(&[("appid", id)])
            .send()
            .await
            .map_err(|e| format!("Could not verify this game on Kryoto: {e}"))?
            .error_for_status()
            .map_err(|_| "Kryoto could not resolve this Steam id.")?
            .json()
            .await
            .map_err(|_| "Kryoto's answer was unreadable.")?;
        let games = json["games"]
            .as_array()
            .ok_or("Kryoto's game lookup was unreadable.")?;
        if games.len() != 1 {
            return Err(
                "This Steam id does not identify exactly one available Kryoto game.".into(),
            );
        }
        serde_json::from_value(games[0].clone())
            .map_err(|_| "Kryoto has no valid Steam identity for this game.")?
    } else {
        let json: serde_json::Value = client
            .get("https://kryo.to/api/games")
            .query(&[("q", evidence.title_hint.as_str()), ("limit", "100")])
            .send()
            .await
            .map_err(|e| format!("Could not search Kryoto: {e}"))?
            .error_for_status()
            .map_err(|_| "Kryoto's game search is unavailable.")?
            .json()
            .await
            .map_err(|_| "Kryoto's search answer was unreadable.")?;
        let games = json["games"]
            .as_array()
            .ok_or("Kryoto's game lookup was unreadable.")?;
        let matches: Vec<_> = games
            .iter()
            .filter(|g| {
                g["title"].as_str().is_some_and(|title| {
                    detection::normalize_title(title)
                        == detection::normalize_title(&evidence.title_hint)
                })
            })
            .collect();
        if matches.len() != 1 {
            return Err("The folder name does not identify exactly one Kryoto game. Keep the game configuration or original DLL backups and try again.".into());
        }
        serde_json::from_value((*matches[0]).clone())
            .map_err(|_| "Kryoto has no valid Steam identity for this game.")?
    };
    detection::verify_identity(&evidence, &game, trusted_slug)?;
    Ok((game, evidence))
}

/// Kryo.to does not list the game: hidden while testers have it, or taken off
/// since. A copy Kryoto Desktop installed itself (`known`) needs no listing to
/// be told apart: its Steam id is the one its own files carry (`found`), else
/// the one Desktop has for it (KB-0615).
fn unlisted(
    status: u16,
    slug: &str,
    known: Option<&GameIdentity>,
    found: Option<&String>,
) -> Option<GameIdentity> {
    let mut game = known
        .filter(|g| matches!(status, 404 | 410) && g.slug == slug)?
        .clone();
    if let Some(id) = found {
        game.steam_appid = id.clone();
    }
    detection::appid(&game.steam_appid).is_some().then_some(game)
}

pub async fn probe(
    root: &Path,
    trusted_slug: Option<&str>,
    known: Option<&GameIdentity>,
) -> Result<Probe, String> {
    let (game, evidence) = identify(&release::client()?, root, trusted_slug, known).await?;
    let record = journal::load(root)?;
    Ok(Probe {
        game,
        evidence: evidence.signals.into_iter().collect(),
        undo_available: record.as_ref().is_some_and(|j| j.state != "undone"),
        interrupted: record.as_ref().is_some_and(|j| j.state == "pending"),
    })
}

fn dlcs(evidence: &Evidence) -> Vec<Dlc> {
    let mut ids = BTreeMap::new();
    for dll in &evidence.dlls {
        if let Some(text) = dll
            .parent()
            .and_then(|p| detection::read_small(&p.join("steam_settings/configs.app.ini")))
        {
            let mut in_dlcs = false;
            for line in text.lines().map(str::trim) {
                if line.starts_with('[') {
                    in_dlcs = line.eq_ignore_ascii_case("[app::dlcs]");
                } else if in_dlcs {
                    if let Some((key, name)) = line.split_once('=') {
                        if let Some(id) = detection::appid(key) {
                            ids.insert(id, name.trim().to_string());
                        }
                    }
                }
            }
        }
    }
    ids.into_iter()
        .map(|(appid, name)| Dlc { appid, name })
        .collect()
}

fn original(dll: &Path, root: &Path) -> Result<Option<PathBuf>, String> {
    let relative = dll
        .strip_prefix(root)
        .map_err(|_| "DLL outside game folder.")?
        .to_string_lossy()
        .replace('\\', "/");
    let candidates = [
        format!("{relative}.kryoto"),
        format!("{relative}.kryoto-original"),
        dll.with_extension("rne")
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/"),
    ];
    for candidate in candidates {
        let path = journal::safe_path(root, &candidate)?;
        if path.is_file() {
            if detection::pe_machine(&path) != detection::pe_machine(dll) {
                return Err("The original Steam API backup has the wrong architecture.".into());
            }
            return Ok(Some(path));
        }
    }
    Ok(None)
}

/// Why a source cannot be set up without Valve's own Steam file, in a player's
/// words. It used to say "The original Steam API backup is missing", which told
/// a player on CoD MW 2019 neither what was missing nor what to do (2026-11-21).
fn missing_original(dll: &Path) -> String {
    let name = dll
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "steam_api64.dll".into());
    format!(
        "This source needs the game's original {name} (the one Steam ships) to set itself up, and this copy of the game no longer has it, only the replaced one. Nothing was changed. Try another source, or install the game again from kryo.to and repair it before changing any files. If it still says this, ask support on the game's page."
    )
}

/// All Forge mutation paths, including its own sidecars, are journalled before use.
fn plan(root: &Path, evidence: &Evidence) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut files = BTreeSet::new();
    let mut directories = BTreeSet::new();
    let mut dirs = evidence.executable_dirs.clone();
    dirs.insert(root.to_owned());
    for dll in &evidence.dlls {
        files.insert(dll.clone());
        files.insert(PathBuf::from(format!("{}.kryoto", dll.display())));
        files.insert(dll.with_extension("rne"));
        dirs.insert(dll.parent().unwrap().to_owned());
    }
    for dir in dirs {
        for name in [
            "steam_appid.txt",
            "kryoto-online.ini",
            "steam_emu.ini",
            "steak_emu.ini",
            "kryotoO.dll",
            "kryotoO32.dll",
            "winmm.dll",
            "steakclient64.dll",
            "rune.dll",
            "rune64.dll",
            "steamclient.dll",
            "steamclient64.dll",
            "GameOverlayRenderer.dll",
            "GameOverlayRenderer64.dll",
        ] {
            files.insert(dir.join(name));
        }
        directories.insert(dir.join("plugins"));
        directories.insert(dir.join("steam_settings"));
        // The achievement list and its icons (`crack_tree`, and `before_launch`
        // later) and the stats setting: without them Undo left gbe_fork's
        // folder behind, and the game still read as emulated.
        directories.insert(dir.join("steam_settings").join(crate::achievements::GBE_IMAGES));
        for name in [
            "steam_appid.txt",
            "steam_interfaces.txt",
            "configs.app.ini",
            "configs.user.ini",
            "configs.main.ini",
            crate::achievements::GBE_FILE,
            "account_avatar.png",
            "account_avatar_default.png",
        ] {
            files.insert(dir.join("steam_settings").join(name));
        }
    }
    files.insert(root.join(crack::CRACK_MANIFEST));
    let base_files = files.clone();
    for path in base_files {
        let relative = path.strip_prefix(root).unwrap();
        let sidecar = root.join(crack::ORIG_DIR).join(relative);
        let mut parent = sidecar.parent();
        while let Some(p) = parent {
            if p == root {
                break;
            }
            directories.insert(p.to_owned());
            parent = p.parent();
        }
        files.insert(sidecar);
    }
    (
        files.into_iter().collect(),
        directories.into_iter().collect(),
    )
}

pub async fn apply<F: Fn(&str, Option<u8>) + Send + Sync>(
    root: &Path,
    cache: &Path,
    trusted_slug: Option<&str>,
    known: Option<&GameIdentity>,
    source: Emulator,
    identity: &EmuIdentity,
    progress: F,
) -> Result<RepairReport, String> {
    progress("Checking if I am inside a game folder", None);
    let root = root
        .canonicalize()
        .map_err(|_| "Place the fixer inside a game folder.")?;
    if journal::load(&root)?.is_some_and(|j| j.state != "undone") {
        return Err(
            "A previous repair has a backup here. Undo it before applying another source.".into(),
        );
    }
    detection::scan(&root)?;
    progress("Verifying the detected game on Kryoto", None);
    let client = release::client()?;
    let (game, evidence) = identify(&client, &root, trusted_slug, known).await?;
    progress(&format!("Checking {} compatibility", source.label()), None);
    let dlc = dlcs(&evidence);
    // A release published DRM-free still has Valve's own dll in place, which
    // is exactly the original every source reads its interfaces from.
    let untouched = crack::untouched_steam_api(&root).is_some();
    let mut originals = vec![];
    for dll in &evidence.dlls {
        let original = original(dll, &root)?;
        if original.is_none()
            && !untouched
            && (source.is_rune()
                || source == Emulator::GbeFork
                    && !dll
                        .parent()
                        .unwrap()
                        .join("steam_settings/steam_interfaces.txt")
                        .is_file())
        {
            return Err(missing_original(dll));
        }
        originals.push((dll.clone(), original));
    }
    let _guard = journal::lock(&root)?;
    let tools = release::install(&client, cache, source, &progress).await?;
    // Reject a plan if Forge would patch a spare DLL that the compatibility scan excluded.
    if crack::find_steam_api_dlls(&root) != evidence.dlls {
        return Err("The Steam DLL layout contains extra SDK or backup copies. Contact support before replacing them.".into());
    }
    progress("Backing up emulator files", None);
    let (files, directories) = plan(&root, &evidence);
    let mut record = Journal::prepare(&root, &files, &directories, source.label(), &tools.version)?;
    let outcome: Result<RepairReport, String> = async {
        for target in &files {
            if target.is_file() {
                journal::make_writable(target)?;
            }
        }
        for (dll, backup) in &originals {
            if let Some(backup) = backup {
                journal::make_writable(dll)?;
                std::fs::copy(backup, dll).map_err(|e| {
                    format!(
                        "Could not restore the original Steam API for interface generation: {e}"
                    )
                })?;
                // Copying an original can carry its readonly attribute too.
                journal::make_writable(dll)?;
                let forge_backup = PathBuf::from(format!("{}.kryoto", dll.display()));
                if !forge_backup.exists() {
                    std::fs::copy(backup, forge_backup).map_err(|e| e.to_string())?;
                }
            }
        }
        progress(
            &format!(
                "Applying {} and configuring Steam interfaces",
                source.label()
            ),
            None,
        );
        // Only the emulator phase. Steamless/acquisition/archive/upload are excluded.
        let result = crack::crack_tree(
            &tools.paths,
            &root,
            &game.steam_appid,
            &dlc,
            &evidence.steamstub_files,
            identity,
            source,
            &Cancel::new(),
        )
        .await
        .map_err(|e| e.to_string())?;
        if result.dlls_replaced == 0 {
            return Err("The emulator did not replace any game files.".into());
        }
        let report = RepairReport {
            game,
            source: source.label().into(),
            version: tools.version,
            archive_sha256: tools.archive_sha256,
            dlls_replaced: result.dlls_replaced,
            interfaces_generated: result.interfaces_generated,
            warnings: result.warnings,
        };
        record.report = Some(report.clone());
        record.state = "applied".into();
        record.save(&root)?;
        Ok(report)
    }
    .await;
    match outcome {
        Ok(report) => {
            progress("Done. Start the game and check whether it works", None);
            Ok(report)
        }
        Err(error) => {
            progress("Repair failed; restoring the backed-up files", None);
            match record.restore(&root) { Ok(()) => Err(format!("{error} The previous files were restored.")), Err(restore) => Err(format!("{error} Undo could not finish: {restore}. Keep .kryoto-repair and contact support.")) }
        }
    }
}

pub fn add_log(logs: &mut Vec<String>, text: &str, percent: Option<u8>) {
    if percent.is_some_and(|n| n % 10 != 0) {
        return;
    }
    let line = format!(
        "{text}{}",
        percent.map(|n| format!(" {n}%")).unwrap_or_default()
    );
    if logs.last() == Some(&line) {
        return;
    }
    if logs.len() >= 300 {
        logs.remove(0);
    }
    logs.push(line);
}

pub fn support_text(game: Option<&GameIdentity>, source: &str, logs: &[String]) -> String {
    let title = game
        .map(|g| g.title.as_str())
        .unwrap_or("an unidentified game");
    let page = game
        .map(|g| format!("https://kryo.to/game/{}", g.slug))
        .unwrap_or_default();
    let mut text = format!("Hello staff, I am having problems with {title}. I tried the Kryoto auto-fixer ({source}) and it did not fix my issue.\nGame: {page}\nSteam id: {}\nSystem: {} / {}\nPlease describe the error or what happens when you launch:\n\nRepair log:\n", game.map(|g| g.steam_appid.as_str()).unwrap_or("unknown"), std::env::consts::OS, std::env::consts::ARCH);
    let user_path = regex::Regex::new(r"(?i)(?:[A-Z]:[\\/]Users[\\/]|/home/)[^\\/\s]+").unwrap();
    for line in logs
        .iter()
        .rev()
        .take(24)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let scrubbed = user_path.replace_all(line, "[user]");
        text.extend(scrubbed.chars().take(140));
        text.push('\n');
    }
    text.chars().take(3900).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_original_says_which_file_and_what_to_do() {
        let text = missing_original(Path::new("C:/Games/MW/steam_api64.dll"));
        assert!(text.contains("steam_api64.dll"));
        assert!(text.contains("Nothing was changed"));
        assert!(text.contains("Try another source"));
    }

    /// The DLC the release already unlocks: Forge writes them into
    /// gbe_fork's `configs.app.ini` beside each dll.
    #[test]
    fn dlc_comes_from_the_release_forge_built() {
        let base = std::env::temp_dir().join(format!("kryoto-repair-dlc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let settings = base.join("bin/steam_settings");
        std::fs::create_dir_all(&settings).unwrap();
        std::fs::write(
            settings.join("configs.app.ini"),
            "[app::general]\nbuild_id=1\n[app::dlcs]\nunlock_all=1\n2001=Soundtrack\n2002 = Artbook\n\n[app::other]\n9=x\n",
        )
        .unwrap();
        let evidence = |dll: PathBuf| Evidence {
            appids: BTreeSet::new(),
            slugs: BTreeSet::new(),
            signals: BTreeSet::new(),
            dlls: vec![dll],
            executable_dirs: BTreeSet::new(),
            title_hint: String::new(),
            steamstub_files: Vec::new(),
        };
        let dlc = |appid: &str, name: &str| Dlc { appid: appid.into(), name: name.into() };
        assert_eq!(
            dlcs(&evidence(base.join("bin/steam_api64.dll"))),
            vec![dlc("2001", "Soundtrack"), dlc("2002", "Artbook")]
        );
        assert!(dlcs(&evidence(base.join("nowhere/steam_api64.dll"))).is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod unlisted_tests {
    use super::*;

    #[test]
    fn a_hidden_game_kryoto_installed_is_still_known() {
        let game = GameIdentity {
            slug: "under-test".into(),
            title: "Under Test".into(),
            steam_appid: "1234".into(),
            source: None,
        };
        let id = "77".to_string();
        for status in [404, 410] {
            let got = unlisted(status, "under-test", Some(&game), None);
            assert_eq!(got.unwrap().steam_appid, "1234");
            let got = unlisted(status, "under-test", Some(&game), Some(&id));
            assert_eq!(got.unwrap().steam_appid, "77");
        }
        // Listed, or kryo.to having trouble: its own answer counts.
        assert!(unlisted(200, "under-test", Some(&game), None).is_none());
        assert!(unlisted(503, "under-test", Some(&game), None).is_none());
        assert!(unlisted(404, "another", Some(&game), None).is_none());
        assert!(unlisted(404, "under-test", None, Some(&id)).is_none());
        let blank = GameIdentity {
            steam_appid: String::new(),
            ..game
        };
        assert!(unlisted(404, "under-test", Some(&blank), None).is_none());
    }
}
