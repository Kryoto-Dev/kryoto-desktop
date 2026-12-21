//! On Linux, the Wine and Proton builds already on this computer, so a game
//! can be played without anyone typing a path.
//!
//! Looked for where Steam, Proton-GE and umu put them, newest Proton first:
//! Proton runs these games best, umu-run is Proton outside Steam, and plain
//! Wine is the last resort. Windows has none of this and gets an empty list.
//!
//! Like Steam, the client can also get them itself: `compat_install` puts the
//! newest Proton-GE and umu-launcher in the app's own `compat` folder, so a
//! Linux player never has to install Wine or Proton by hand. Those come first,
//! and a Proton then runs through umu, inside the Steam Linux Runtime.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, Runtime};

// Several Play presses and Settings can need the same missing runtime.
// Serialize writes so they cannot unpack over one another's download.
static INSTALL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompatTool {
    /// What to call it: the folder name for a Proton, else the program.
    pub name: String,
    pub path: String,
    /// `proton`, `umu` or `wine`.
    pub kind: String,
    /// Put there by Kryoto Desktop, so Settings > Compatibility can remove it.
    #[serde(default)]
    pub managed: bool,
    /// Where it came from, for Settings: Kryoto, Steam, Lutris, Heroic,
    /// Bottles or this computer (`source_of`).
    #[serde(default)]
    pub from: String,
}

impl CompatTool {
    fn new(name: String, path: &Path, kind: &str, managed: bool) -> Self {
        let from = if managed { "Kryoto".to_string() } else { source_of(path).to_string() };
        CompatTool { name, path: path.to_string_lossy().into_owned(), kind: kind.into(), managed, from }
    }
}

/// Which program put a tool where it is, from its path.
pub fn source_of(path: &Path) -> &'static str {
    let p = path.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
    if p.contains("/lutris/") {
        "Lutris"
    } else if p.contains("/heroic/") {
        "Heroic"
    } else if p.contains("/bottles/") {
        "Bottles"
    } else if p.contains("steam") {
        "Steam"
    } else {
        "this computer"
    }
}

/// Where the client keeps the Proton and umu it downloaded.
pub fn managed_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("compat"))
}

#[cfg(unix)]
pub fn on_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let appdir = std::env::var_os("APPDIR").map(PathBuf::from);
    std::env::split_paths(&path).filter(|d| !appdir.as_ref().is_some_and(|root| d.starts_with(root))).map(|d| d.join(program)).find(|p| p.is_file())
}

#[cfg(not(unix))]
pub fn on_path(_program: &str) -> Option<PathBuf> {
    None
}

/// The `compat` folders of the other Kryoto Desktop copies on this computer,
/// with the name each goes by. Kryoto Desktop Preview installs beside the
/// release with its own data folder (channel.rs), so the Proton and umu the
/// release downloaded sat one folder over and the Preview said there was no
/// Proton (Preview report #18). `managed` is this copy's own
/// `<data>/<identifier>/compat`.
pub fn sibling_compat_dirs(managed: &Path) -> Vec<(PathBuf, &'static str)> {
    let Some(own) = managed.parent() else { return Vec::new() };
    let Some(base) = own.parent() else { return Vec::new() };
    [("to.kryo.desktop", "Kryoto Desktop"), ("to.kryo.desktop.preview", "Kryoto Desktop Preview")]
        .into_iter()
        .filter(|(id, _)| own.file_name().is_none_or(|n| n != *id))
        .map(|(id, name)| (base.join(id).join("compat"), name))
        .collect()
}

/// umu-run: the client's own, else another Kryoto Desktop copy's, else one on
/// PATH. Never on Windows.
pub fn umu_run(managed: Option<&Path>) -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    let umu = |dir: &Path| Some(dir.join("umu").join("umu-run")).filter(|p| p.is_file());
    managed
        .and_then(umu)
        .or_else(|| managed.and_then(|m| sibling_compat_dirs(m).iter().find_map(|(dir, _)| umu(dir))))
        .or_else(|| on_path("umu-run"))
}

/// Every `<dir>/*/proton` under the folders Steam and Proton-GE use.
#[cfg_attr(not(unix), allow(dead_code))]
fn protons_in(dirs: &[PathBuf]) -> Vec<CompatTool> {
    let mut out = Vec::new();
    // `~/.steam/steam`, `~/.steam/root` and `~/.local/share/Steam` are usually
    // links to one folder, so the same Proton was listed two or three times
    // (KB-0315): one entry per real file, under the first path that found it.
    let mut seen: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(dir) else { continue };
        for entry in read.flatten() {
            let script = entry.path().join("proton");
            if script.is_file() && proton_matches_arch(&script, std::env::consts::ARCH) {
                let real = std::fs::canonicalize(&script).unwrap_or_else(|_| script.clone());
                if seen.contains(&real) {
                    continue;
                }
                seen.push(real);
                let name = flatpak_tool_name(&script).unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned());
                out.push(CompatTool::new(name, &script, "proton", false));
            }
        }
    }
    // Newest first: "GE-Proton10-3" before "GE-Proton9-27", "Proton 9.0" before "Proton 8.0".
    out.sort_by_key(|t| std::cmp::Reverse(natural_key(&t.name)));
    out
}

/// A sort key that compares the numbers in a name as numbers.
#[cfg_attr(not(unix), allow(dead_code))]
fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let mut num = String::new();
    let mut text = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !text.is_empty() {
                out.push((0, 0, std::mem::take(&mut text).to_lowercase()));
            }
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push((1, num.parse().unwrap_or(0), String::new()));
                num.clear();
            }
            text.push(c);
        }
    }
    if !num.is_empty() {
        out.push((1, num.parse().unwrap_or(0), String::new()));
    }
    if !text.is_empty() {
        out.push((0, 0, text.to_lowercase()));
    }
    out
}

/// Every folder a Proton can sit in, as Steam and the other launchers keep
/// them (KB-0439: a Proton in a second Steam library, a Flatpak extension, or
/// one Lutris or Heroic fetched was not found, and the setup offered Get Proton).
#[cfg_attr(not(unix), allow(dead_code))]
fn proton_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for steam in steam_roots(home) {
        dirs.push(steam.join("compatibilitytools.d"));
        // Valve's Proton installs into whichever library the player picked.
        dirs.push(steam.join("steamapps/common"));
        if let Ok(text) = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")) {
            dirs.extend(crate::vr::vdf_paths(&text).into_iter().map(|lib| PathBuf::from(lib).join("steamapps/common")));
        }
    }
    // Where Steam itself also looks, and the extra folders it is told about.
    dirs.push(PathBuf::from("/usr/share/steam/compatibilitytools.d"));
    dirs.push(PathBuf::from("/usr/local/share/steam/compatibilitytools.d"));
    if let Some(extra) = std::env::var_os("STEAM_EXTRA_COMPAT_TOOLS_PATHS") {
        dirs.extend(std::env::split_paths(&extra));
    }
    // Lutris and Heroic, native and Flatpak; Bottles' runners can be Protons too.
    for data in [home.join(".local/share"), home.join(".var/app/net.lutris.Lutris/data")] {
        dirs.push(data.join("lutris/runners/proton"));
    }
    for config in [home.join(".config"), home.join(".var/app/com.heroicgameslauncher.hgl/config")] {
        dirs.push(config.join("heroic/tools/proton"));
    }
    dirs.extend(bottles_runners(home));
    dirs.extend(flatpak_tool_dirs(home));
    dirs
}

#[cfg_attr(not(unix), allow(dead_code))]
fn bottles_runners(home: &Path) -> [PathBuf; 2] {
    [home.join(".local/share/bottles/runners"), home.join(".var/app/com.usebottles.bottles/data/bottles/runners")]
}

/// Flatpak Steam's compatibility tools installed as extensions
/// (`com.valvesoftware.Steam.CompatibilityTool.Proton-GE`): each one's
/// `files`, holding the tool or a folder of them, system-wide and per user.
#[cfg_attr(not(unix), allow(dead_code))]
fn flatpak_tool_dirs(home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for runtime in [PathBuf::from("/var/lib/flatpak/runtime"), home.join(".local/share/flatpak/runtime")] {
        let Ok(read) = std::fs::read_dir(&runtime) else { continue };
        for ext in read.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("com.valvesoftware.Steam.CompatibilityTool.")) {
            for arch in std::fs::read_dir(ext.path()).into_iter().flatten().flatten() {
                for branch in std::fs::read_dir(arch.path()).into_iter().flatten().flatten() {
                    // `<ext>/<arch>/<branch>/active/files`: the tool itself
                    // (named after the extension), or a folder of them.
                    out.push(branch.path().join("active"));
                    out.push(branch.path().join("active/files"));
                }
            }
        }
    }
    out
}

/// A Proton found as `<ext>/active/files/proton` is named after its extension.
#[cfg_attr(not(unix), allow(dead_code))]
fn flatpak_tool_name(script: &Path) -> Option<String> {
    let files = script.parent()?;
    if files.file_name()? != "files" || files.parent()?.file_name()? != "active" {
        return None;
    }
    let ext = files.parent()?.parent()?.parent()?.parent()?.file_name()?.to_string_lossy().into_owned();
    ext.strip_prefix("com.valvesoftware.Steam.CompatibilityTool.").map(|n| format!("{n} (Flatpak)"))
}

/// Wine builds: on PATH, the usual system folders, and the runners Lutris,
/// Heroic and Bottles download (`<runner>/bin/wine`).
#[cfg_attr(not(unix), allow(dead_code))]
fn wines(home: &Path) -> Vec<CompatTool> {
    let mut out = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut add = |name: String, path: PathBuf| {
        let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if path.is_file() && !seen.contains(&real) {
            seen.push(real);
            out.push(CompatTool::new(name, &path, "wine", false));
        }
    };
    // The system's own: one is enough, PATH first.
    let system = ["wine", "wine64"]
        .into_iter()
        .find_map(on_path)
        .or_else(|| ["/usr/bin/wine", "/usr/local/bin/wine", "/opt/wine-stable/bin/wine", "/opt/wine-staging/bin/wine", "/opt/wine-devel/bin/wine"].into_iter().map(PathBuf::from).find(|p| p.is_file()));
    if let Some(p) = system {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        add(name, p);
    }
    let mut runner_dirs = vec![
        home.join(".local/share/lutris/runners/wine"),
        home.join(".var/app/net.lutris.Lutris/data/lutris/runners/wine"),
        home.join(".config/heroic/tools/wine"),
        home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic/tools/wine"),
    ];
    runner_dirs.extend(bottles_runners(home));
    let mut runners: Vec<(String, PathBuf)> = Vec::new();
    for dir in runner_dirs {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            // A Proton among Bottles' runners is listed as a Proton instead.
            if entry.path().join("proton").is_file() {
                continue;
            }
            let wine = entry.path().join("bin/wine");
            if label_matches_arch(&entry.path(), std::env::consts::ARCH) && elf_matches_arch(&wine, std::env::consts::ARCH) != Some(false) {
                runners.push((entry.file_name().to_string_lossy().into_owned(), wine));
            }
        }
    }
    runners.sort_by_key(|(name, _)| std::cmp::Reverse(natural_key(name)));
    for (name, wine) in runners {
        add(name, wine);
    }
    out
}

/// Steam's own Windows client files, which Proton puts in a prefix so a game
/// can reach the real Steam (`legacycompat/` in the Steam folder).
const STEAM_CLIENT_FILES: [&str; 6] =
    ["steamclient.dll", "steamclient64.dll", "GameOverlayRenderer.dll", "GameOverlayRenderer64.dll", "SteamService.exe", "Steam.dll"];

/// The Steam folder that has the client files Proton copies, if Steam is installed.
pub fn steam_client_root(home: &Path) -> Option<PathBuf> {
    steam_roots(home).into_iter().find(|r| r.join("legacycompat").join("steamclient64.dll").is_file())
}

/// These dll overrides are an online layer's that loads the real Steam's
/// client (Online-Fix, Kryoto Online).
pub fn loads_steam_client(overrides: &str) -> bool {
    let overrides = overrides.to_ascii_lowercase();
    overrides.contains("onlinefix64") || overrides.contains("kryotoo")
}

/// The Proton generation in a tool's folder name: 11 for "GE-Proton11-12",
/// "Proton 11.0" and "proton-cachyos-11.0-20261101". None for one without a
/// number after its name ("Proton - Experimental") and for Wine.
fn proton_major(tool: &Path) -> Option<u32> {
    let dir = tool.parent()?.file_name()?.to_string_lossy().to_ascii_lowercase();
    let after = &dir[dir.find("proton")? + "proton".len()..];
    let digits: String = after.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|n| (3..100).contains(n))
}

/// The Proton generation whose Wine (11.0) crashes inside Steam's own
/// steamclient64.dll outside Steam. The dll unloads again and Online-Fix stops
/// with "Failed to run original Steamclient. Error code 998" (KB-0603; the same
/// game ran under GE-Proton10-34; ValveSoftware/Proton#10282).
const NO_STEAM_CLIENT: u32 = 11;

/// For a game with such an online layer, the newest installed Proton from
/// before that generation instead of `tool`. `None`: `tool` is fine, or there
/// is no other.
pub fn for_steam_client(tool: &Path, tools: &[CompatTool]) -> Option<PathBuf> {
    if proton_major(tool) != Some(NO_STEAM_CLIENT) {
        return None;
    }
    tools
        .iter()
        .filter(|t| t.kind == "proton")
        .map(|t| PathBuf::from(&t.path))
        .find(|p| proton_major(p).is_some_and(|n| (8..NO_STEAM_CLIENT).contains(&n)))
}

/// What the game's log says when it starts on that generation all the same.
pub fn steam_client_warning(tool: &Path) -> Option<String> {
    (proton_major(tool) == Some(NO_STEAM_CLIENT)).then(|| {
        format!(
            "{} cannot load Steam's client files outside Steam, which this game's online layer needs: it can stop with \"Failed to run original Steamclient. Error code 998\". Install a Proton 10 (GE-Proton10-34 works) and pick it for this game under Properties > Compatibility.",
            tool.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy()
        )
    })
}

/// Linux: a game whose online layer talks to the real Steam (Online-Fix,
/// Kryoto Online) under Proton. Proton sets the prefix up with Steam's client
/// files from `STEAM_COMPAT_CLIENT_INSTALL_PATH`, which Steam sets for its own
/// games and a start from Kryoto did not; umu even sets it empty. Without
/// them Online-Fix stops with its error 998 and Kryoto Online cannot reach
/// Steam. This says where Steam is, for a Proton started directly, and puts
/// the files in the prefix where Proton would, for one through umu. A
/// launch options line that sets the variable wins. Returns what it did, for
/// the game's log; None when there is nothing to do or no Steam.
pub fn steam_client_for(env: &mut Vec<(String, String)>, home: &Path) -> Option<String> {
    let overrides = env.iter().find(|(k, _)| k == "WINEDLLOVERRIDES").map(|(_, v)| v.as_str()).unwrap_or_default();
    if !loads_steam_client(overrides) {
        return None;
    }
    let Some(steam) = steam_client_root(home) else {
        return Some("Steam is not installed, so Proton has no Steam client to set up for this game's online layer.".into());
    };
    if !env.iter().any(|(k, _)| k == "STEAM_COMPAT_CLIENT_INSTALL_PATH") {
        env.push(("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), steam.to_string_lossy().into_owned()));
    }
    let prefix = env.iter().find(|(k, _)| k == "WINEPREFIX").map(|(_, v)| PathBuf::from(v));
    let mut copied = 0;
    for drive in prefix.iter().flat_map(|p| [p.join("drive_c"), p.join("pfx").join("drive_c")]).filter(|d| d.is_dir()) {
        let dst = drive.join("Program Files (x86)").join("Steam");
        if std::fs::create_dir_all(&dst).is_err() {
            continue;
        }
        for f in STEAM_CLIENT_FILES {
            let from = steam.join("legacycompat").join(f);
            let to = dst.join(f);
            let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
            if from.is_file() && len(&from) != len(&to) && std::fs::copy(&from, &to).is_ok() {
                copied += 1;
            }
        }
    }
    Some(format!("Steam's client files for Proton come from {}{}.", steam.display(), if copied > 0 { format!(" ({copied} copied into the prefix)") } else { String::new() }))
}

pub fn steam_roots(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".steam/steam"),
        home.join(".steam/root"),
        // Debian and Ubuntu's steam package; ~/.steam/steam usually links here.
        home.join(".steam/debian-installation"),
        home.join(".local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/data/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        home.join("snap/steam/common/.local/share/Steam"),
    ]
}

/// Old clients picked the first archive, which can be ARM on an Intel PC.
/// Check both the directory label and Wine's ELF header for custom installs.
pub fn proton_matches_arch(tool: &Path, arch: &str) -> bool {
    let Some(dir) = tool.parent() else {
        return false;
    };
    if !label_matches_arch(dir, arch) {
        return false;
    }
    for rel in ["files/bin/wine", "files/bin/wine64", "dist/bin/wine", "dist/bin/wine64"] {
        if let Some(ok) = elf_matches_arch(&dir.join(rel), arch) {
            return ok;
        }
    }
    true
}

/// A folder named for another processor (`-aarch64`, `-x86_64`) is not for this one.
fn label_matches_arch(dir: &Path, arch: &str) -> bool {
    let name = dir.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    if (name.contains("aarch64") || name.contains("arm64")) && arch != "aarch64" {
        return false;
    }
    !((name.contains("x86_64") || name.contains("amd64")) && arch != "x86_64")
}

/// Whether a program is built for this processor, by its ELF header; None
/// when it is missing or not ELF (a script).
fn elf_matches_arch(file: &Path, arch: &str) -> Option<bool> {
    use std::io::Read;
    let mut header = [0; 20];
    std::fs::File::open(file).and_then(|mut f| f.read_exact(&mut header)).ok()?;
    if &header[..4] != b"\x7fELF" {
        return None;
    }
    let machine = if header[5] == 2 { u16::from_be_bytes([header[18], header[19]]) } else { u16::from_le_bytes([header[18], header[19]]) };
    Some(matches!((arch, machine), ("x86_64", 62 | 3) | ("aarch64", 183)))
}

/// Recover a missing or wrong-architecture saved pick using a working tool.
pub fn resolve_tool(saved: Option<&str>, tools: &[CompatTool]) -> Result<Option<PathBuf>, String> {
    if let Some(saved) = saved {
        let path = PathBuf::from(saved);
        let resolved = if path.components().count() == 1 { on_path(saved) } else { path.is_file().then_some(path.clone()) };
        if let Some(tool) = resolved {
            if kind_of(&tool) != "proton" || proton_matches_arch(&tool, std::env::consts::ARCH) {
                return Ok(Some(tool));
            }
        }
        // A valid replacement avoids leaving existing installations broken.
        if let Some(tool) = tools.first() {
            return Ok(Some(PathBuf::from(&tool.path)));
        }
        return Err(format!("The compatibility tool {saved} is missing or does not match this computer ({}). Get Proton in Settings > Compatibility, or pick an installed Wine tool.", std::env::consts::ARCH));
    }
    Ok(tools.first().map(|t| PathBuf::from(&t.path)))
}

#[cfg(unix)]
pub fn detect_in(managed: Option<&Path>) -> Vec<CompatTool> {
    let mut out = Vec::new();
    if let Some(m) = managed {
        out.extend(protons_in(&[m.to_path_buf()]).into_iter().map(|t| CompatTool { managed: true, from: "Kryoto".into(), ..t }));
        // What the other Kryoto Desktop copy here downloaded (the release beside
        // the Preview): usable, but only that copy removes it.
        for (dir, name) in sibling_compat_dirs(m) {
            out.extend(protons_in(&[dir]).into_iter().map(|t| CompatTool { from: name.into(), ..t }));
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(home) = &home {
        let real = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
        for t in protons_in(&proton_dirs(home)) {
            if !out.iter().any(|o| o.path == t.path || real(&o.path) == real(&t.path)) {
                out.push(t);
            }
        }
    }
    if let Some(p) = umu_run(managed) {
        let own = managed.is_some_and(|m| p.starts_with(m));
        out.push(CompatTool::new("umu-run".into(), &p, "umu", own));
    }
    out.extend(wines(home.as_deref().unwrap_or(Path::new("/nonexistent"))));
    out
}

#[cfg(not(unix))]
pub fn detect_in(_managed: Option<&Path>) -> Vec<CompatTool> {
    Vec::new()
}

/// Every tool, the client's own first.
pub fn detect<R: Runtime>(app: &AppHandle<R>) -> Vec<CompatTool> {
    detect_in(managed_dir(app).as_deref())
}

/// What a tool is, from its path: Proton's `proton` script, `umu-run`, or Wine.
pub fn kind_of(tool: &Path) -> &'static str {
    match tool.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()) {
        Some(n) if n == "proton" => "proton",
        Some(n) if n == "umu-run" => "umu",
        _ => "wine",
    }
}

#[tauri::command(async)]
pub fn compat_tools(app: AppHandle) -> Vec<CompatTool> {
    detect(&app)
}

/// What Settings > Compatibility shows.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatStatus {
    tools: Vec<CompatTool>,
    /// umu-run, which runs a Proton inside the Steam Linux Runtime.
    umu: Option<String>,
    mangohud: bool,
    gamemode: bool,
}

#[tauri::command(async)]
pub fn compat_status(app: AppHandle) -> CompatStatus {
    let managed = managed_dir(&app);
    CompatStatus {
        tools: detect_in(managed.as_deref()),
        umu: umu_run(managed.as_deref()).map(|p| p.to_string_lossy().into_owned()),
        mangohud: on_path("mangohud").is_some(),
        gamemode: on_path("gamemoderun").is_some(),
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

fn proton_asset<'a>(release: &'a Release, arch: &str) -> Result<&'a Asset, String> {
    let explicit = match arch {
        "x86_64" | "aarch64" => format!("{}-{arch}.tar.gz", release.tag_name),
        _ => return Err(format!("Proton downloads are not available for {arch}.")),
    };
    release
        .assets
        .iter()
        .find(|a| a.name == explicit)
        .or_else(|| (arch == "x86_64").then(|| release.assets.iter().find(|a| a.name == format!("{}.tar.gz", release.tag_name))).flatten())
        .ok_or_else(|| format!("That Proton-GE release has no download for {arch}."))
}

#[derive(Clone, Serialize)]
struct Progress {
    step: String,
    fraction: Option<f64>,
}

fn progress<R: Runtime>(app: &AppHandle<R>, step: &str, fraction: Option<f64>) {
    use tauri::Emitter;
    let _ = app.emit("compat-progress", Progress { step: step.into(), fraction });
}

/// How long a looked-up release is used before GitHub is asked again.
const RELEASE_FRESH_SECS: u64 = 6 * 60 * 60;

#[derive(Serialize, Deserialize)]
struct CachedRelease {
    at: u64,
    release: Release,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn release_cache(dir: &Path, repo: &str) -> PathBuf {
    dir.join(format!(".release-{}.json", repo.replace('/', "--")))
}

/// The newest release of `repo` and its downloads.
///
/// GitHub's API allows 60 unauthenticated requests an hour per address, which
/// players behind one shared address (CGNAT, a VPN) run out of (KB-0252). So
/// an answer is kept for six hours in the `compat` folder, a failed request is
/// tried once more, and when the API still says no, the same facts come from
/// github.com's own pages (the `releases/latest` redirect names the tag, the
/// release's asset list names the files), which that limit does not cover. A
/// kept answer of any age beats failing.
async fn latest(client: &reqwest::Client, repo: &str, dir: &Path) -> Result<Release, String> {
    let cache = release_cache(dir, repo);
    let kept = std::fs::read(&cache).ok().and_then(|b| serde_json::from_slice::<CachedRelease>(&b).ok());
    if let Some(k) = &kept {
        if now_secs().saturating_sub(k.at) < RELEASE_FRESH_SECS && !k.release.assets.is_empty() {
            return Ok(k.release.clone());
        }
    }
    let found = match from_api(client, repo).await {
        Ok(r) => Ok(r),
        Err(api) => {
            crate::logging::warn("compat", &format!("{repo}: GitHub API: {}; reading the release page instead", api.message));
            from_release_page(client, repo).await.map_err(|page| (api, page))
        }
    };
    match found {
        Ok(release) => {
            if let Ok(bytes) = serde_json::to_vec(&CachedRelease { at: now_secs(), release: release.clone() }) {
                let _ = std::fs::write(&cache, bytes);
            }
            Ok(release)
        }
        Err((api, page)) => {
            if let Some(k) = kept.filter(|k| !k.release.assets.is_empty()) {
                crate::logging::warn("compat", &format!("{repo}: using the release looked up earlier ({}): {page}", k.release.tag_name));
                return Ok(k.release);
            }
            Err(if api.limited {
                "GitHub is not answering this network right now: it allows 60 checks an hour without an account, shared by everyone on the same connection or VPN. Try again in an hour, or on another network.".into()
            } else {
                format!("Could not reach GitHub to get the newest version: {}", api.message)
            })
        }
    }
}

struct ApiError {
    /// GitHub's rate limit (403 or 429), as opposed to the network.
    limited: bool,
    message: String,
}

async fn from_api(client: &reqwest::Client, repo: &str) -> Result<Release, ApiError> {
    let mut last = ApiError { limited: false, message: String::new() };
    for attempt in 0..2 {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
        let res = client
            .get(format!("https://api.github.com/repos/{repo}/releases/latest"))
            .header("Accept", "application/vnd.github+json")
            .send()
            .await;
        match res {
            Ok(r) if r.status().is_success() => {
                return r.json().await.map_err(|e| ApiError { limited: false, message: format!("GitHub answered oddly: {e}") });
            }
            Ok(r) => {
                let status = r.status();
                let limited = status.as_u16() == 403 || status.as_u16() == 429;
                last = ApiError { limited, message: format!("HTTP {status}") };
                // A limit does not lift in two seconds; a server hiccup might.
                if status.is_client_error() {
                    break;
                }
            }
            Err(e) => last = ApiError { limited: false, message: e.to_string() },
        }
    }
    Err(last)
}

/// The tag `github.com/<repo>/releases/latest` sends you on to.
fn tag_from_latest_url(repo: &str, url: &str) -> Option<String> {
    let prefix = format!("https://github.com/{repo}/releases/tag/");
    let tag = url.strip_prefix(&prefix)?.split(['?', '#']).next()?;
    (!tag.is_empty() && !tag.contains('/')).then(|| tag.to_string())
}

/// The downloads a release page lists, as `/<repo>/releases/download/<tag>/<file>` links.
fn assets_from_page(repo: &str, tag: &str, html: &str) -> Vec<Asset> {
    let prefix = format!("/{repo}/releases/download/{tag}/");
    let mut out: Vec<Asset> = Vec::new();
    for part in html.split("href=\"").skip(1) {
        let Some(href) = part.split('"').next() else { continue };
        let href = href.replace("&amp;", "&");
        let Some(name) = href.strip_prefix(&prefix) else { continue };
        if name.is_empty() || name.contains('/') || out.iter().any(|a| a.name == name) {
            continue;
        }
        out.push(Asset { name: name.to_string(), browser_download_url: format!("https://github.com{href}") });
    }
    out
}

async fn from_release_page(client: &reqwest::Client, repo: &str) -> Result<Release, String> {
    let res = client
        .get(format!("https://github.com/{repo}/releases/latest"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let tag = tag_from_latest_url(repo, res.url().as_str()).ok_or_else(|| format!("no release tag at {}", res.url()))?;
    let html = client
        .get(format!("https://github.com/{repo}/releases/expanded_assets/{tag}"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let assets = assets_from_page(repo, &tag, &html);
    if assets.is_empty() {
        return Err(format!("{tag} lists no downloads"));
    }
    Ok(Release { tag_name: tag, assets })
}

/// Stream a file to `to`, saying how far along it is.
async fn fetch<R: Runtime>(app: &AppHandle<R>, client: &reqwest::Client, url: &str, to: &Path, step: &str) -> Result<(), String> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;
    let res = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("{step} failed: {e}"))?;
    let total = res.content_length();
    let mut file = tokio::fs::File::create(to).await.map_err(|e| e.to_string())?;
    let mut got = 0u64;
    let mut last = std::time::Instant::now();
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("{step} failed: {e}"))?;
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        got += chunk.len() as u64;
        if last.elapsed().as_millis() > 200 {
            last = std::time::Instant::now();
            progress(app, step, total.map(|t| got as f64 / t.max(1) as f64));
        }
    }
    file.flush().await.map_err(|e| e.to_string())
}

/// Unpack with the system's tar, which every Linux has.
async fn untar(archive: &Path, into: &Path) -> Result<(), String> {
    let (archive, into) = (archive.to_path_buf(), into.to_path_buf());
    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = std::process::Command::new("tar");
        crate::launch::clean_appimage_env(&mut cmd);
        let out = cmd.arg("-xf").arg(&archive).arg("-C").arg(&into).output().map_err(|e| format!("Could not run tar: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!("Could not unpack {}: {}", archive.display(), String::from_utf8_lossy(&out.stderr).trim()))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn sha512_of(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha512};
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha512::new();
    std::io::copy(&mut file, &mut hasher).map_err(|e| e.to_string())?;
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Get the newest Proton-GE and umu-launcher into the app's `compat` folder,
/// the way Steam gets Proton for you. Returns the Proton, ready to pick.
#[tauri::command]
pub async fn compat_install(app: AppHandle) -> Result<CompatTool, String> {
    if cfg!(windows) {
        return Err("Windows runs these games itself.".into());
    }
    let _install = INSTALL.lock().await;
    let dir = managed_dir(&app).ok_or("No app data folder.")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let client = crate::net::builder()
        .user_agent(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(20))
        .timeout(std::time::Duration::from_secs(900))
        .build()
        .map_err(|e| e.to_string())?;

    progress(&app, "Looking for the newest Proton-GE", None);
    let rel = latest(&client, "GloriousEggroll/proton-ge-custom", &dir).await?;
    let tar = proton_asset(&rel, std::env::consts::ARCH)?;
    let folder = tar.name.trim_end_matches(".tar.gz");
    let mut proton = dir.join(folder).join("proton");
    // Some releases use a version-only folder inside an architecture-labelled archive.
    let legacy = dir.join(&rel.tag_name).join("proton");
    if !proton.is_file() && legacy.is_file() && proton_matches_arch(&legacy, std::env::consts::ARCH) {
        proton = legacy;
    }
    if !proton.is_file() || !proton_matches_arch(&proton, std::env::consts::ARCH) {
        let archive = dir.join(format!(".{}", tar.name));
        fetch(&app, &client, &tar.browser_download_url, &archive, &format!("Downloading {}", rel.tag_name)).await?;
        let checksum = format!("{folder}.sha512sum");
        if let Some(sum) = rel.assets.iter().find(|a| a.name == checksum) {
            progress(&app, "Checking the download", None);
            let want = client
                .get(&sum.browser_download_url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|e| e.to_string())?
                .text()
                .await
                .map_err(|e| e.to_string())?;
            let want = want.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
            let file = archive.clone();
            let got = tauri::async_runtime::spawn_blocking(move || sha512_of(&file))
                .await
                .map_err(|e| e.to_string())??;
            if want != got {
                let _ = std::fs::remove_file(&archive);
                return Err("The Proton download was damaged. Try again.".into());
            }
        }
        progress(&app, &format!("Unpacking {}", rel.tag_name), None);
        let unpacked = untar(&archive, &dir).await;
        let _ = std::fs::remove_file(&archive);
        unpacked?;
        if !proton.is_file() {
            proton = dir.join(&rel.tag_name).join("proton");
        }
        if !proton.is_file() {
            return Err(format!("{} unpacked without its proton script.", rel.tag_name));
        }
        if !proton_matches_arch(&proton, std::env::consts::ARCH) {
            return Err("The downloaded Proton does not match this computer's architecture.".into());
        }
        crate::logging::info("compat", &format!("installed {}", rel.tag_name));
    }

    install_umu(&app, &client, &dir).await?;

    progress(&app, "Ready", Some(1.0));
    Ok(CompatTool::new(folder.to_string(), &proton, "proton", true))
}

pub async fn ensure_runtime(app: &AppHandle) -> Result<PathBuf, String> {
    let _install = INSTALL.lock().await;
    let dir = managed_dir(app).ok_or("No app data folder.")?;
    if let Some(path) = umu_run(Some(&dir)) {
        return Ok(path);
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let client = crate::net::builder()
        .user_agent(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(20))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    install_umu(app, &client, &dir).await?;
    umu_run(Some(&dir)).ok_or("The game runtime launcher could not be installed.".into())
}

async fn install_umu(app: &AppHandle, client: &reqwest::Client, dir: &Path) -> Result<(), String> {
    if !dir.join("umu").join("umu-run").is_file() {
        progress(app, "Looking for the Steam runtime launcher (umu)", None);
        let umu = latest(client, "Open-Wine-Components/umu-launcher", dir).await?;
        let tar = umu.assets.iter().find(|a| a.name.ends_with("zipapp.tar")).ok_or("That umu release has no download.")?;
        let archive = dir.join(format!(".{}", tar.name));
        fetch(app, client, &tar.browser_download_url, &archive, &format!("Downloading umu {}", umu.tag_name)).await?;
        let unpacked = untar(&archive, dir).await;
        let _ = std::fs::remove_file(&archive);
        unpacked?;
        if !dir.join("umu").join("umu-run").is_file() {
            return Err("umu unpacked without umu-run.".into());
        }
        crate::logging::info("compat", &format!("installed umu {}", umu.tag_name));
    }

    Ok(())
}

/// Remove a Proton (or umu) the client downloaded. Nothing outside its own
/// `compat` folder can be removed this way.
#[tauri::command]
pub async fn compat_remove(app: AppHandle, path: String) -> Result<(), String> {
    let dir = managed_dir(&app).ok_or("No app data folder.")?;
    let root = std::fs::canonicalize(&dir).map_err(|_| "Nothing to remove.".to_string())?;
    let tool = std::fs::canonicalize(&path).map_err(|_| "That tool is already gone.".to_string())?;
    let folder = tool.parent().ok_or("Not one of Kryoto's tools.")?.to_path_buf();
    if folder.parent() != Some(root.as_path()) {
        return Err("Only tools Kryoto downloaded can be removed here.".into());
    }
    crate::logging::info("compat", &format!("removing {}", folder.display()));
    tauri::async_runtime::spawn_blocking(move || std::fs::remove_dir_all(folder))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Could not remove it: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(names: &[&str]) -> Release {
        Release {
            tag_name: "GE-Proton11-7".into(),
            assets: names.iter().map(|name| Asset { name: (*name).into(), browser_download_url: String::new() }).collect(),
        }
    }

    /// KB-0603: BodyCam with Online-Fix on GE-Proton11-12.
    #[test]
    fn an_online_layer_gets_a_proton_that_can_load_steams_client() {
        let at = |n: &str| PathBuf::from("/tools").join(n).join("proton");
        for (name, major) in [("GE-Proton11-12", Some(11)), ("Proton 11.0", Some(11)), ("proton-cachyos-11.0-20261101-slr", Some(11)), ("GE-Proton10-34-x86_64", Some(10)), ("Proton - Experimental", None), ("wine-11", None)] {
            assert_eq!(proton_major(&at(name)), major, "{name}");
        }
        let tools: Vec<CompatTool> = ["GE-Proton11-12", "Proton 11.0", "GE-Proton10-34", "Proton 9.0"].iter().map(|n| CompatTool::new(n.to_string(), &at(n), "proton", false)).collect();
        assert_eq!(for_steam_client(&at("GE-Proton11-12"), &tools), Some(at("GE-Proton10-34")));
        assert_eq!(for_steam_client(&at("GE-Proton10-34"), &tools), None);
        assert_eq!(for_steam_client(&at("GE-Proton11-12"), &tools[..2]), None);
        assert!(steam_client_warning(&at("GE-Proton11-12")).unwrap().contains("998"));
        assert!(steam_client_warning(&at("GE-Proton10-34")).is_none());
        assert!(loads_steam_client("OnlineFix64=n;winmm=n,b") && !loads_steam_client("steam_api64=n,b"));
    }

    #[test]
    fn release_facts_come_from_github_pages_when_the_api_is_limited() {
        let repo = "Open-Wine-Components/umu-launcher";
        assert_eq!(tag_from_latest_url(repo, "https://github.com/Open-Wine-Components/umu-launcher/releases/tag/1.4.4").as_deref(), Some("1.4.4"));
        assert_eq!(tag_from_latest_url(repo, "https://github.com/Open-Wine-Components/umu-launcher/releases"), None);
        assert_eq!(tag_from_latest_url(repo, "https://github.com/someone/else/releases/tag/1.0"), None);
        let html = r#"<a href="/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar" rel="nofollow">
            <a href="/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar">
            <a href="/Open-Wine-Components/umu-launcher/archive/refs/tags/1.4.4.zip">
            <a href="/evil/repo/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar">"#;
        let assets = assets_from_page(repo, "1.4.4", html);
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].name, "umu-launcher-1.4.4-zipapp.tar");
        assert_eq!(assets[0].browser_download_url, "https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar");
    }

    /// Against the real github.com: `cargo test --lib compat::tests::release_pages_live -- --ignored`.
    #[test]
    #[ignore]
    fn release_pages_live() {
        let client = crate::net::builder().user_agent("KryotoDesktop/test").build().unwrap();
        tauri::async_runtime::block_on(async {
            let proton = from_release_page(&client, "GloriousEggroll/proton-ge-custom").await.unwrap();
            proton_asset(&proton, "x86_64").unwrap();
            assert!(proton.assets.iter().any(|a| a.name.ends_with(".sha512sum")));
            let umu = from_release_page(&client, "Open-Wine-Components/umu-launcher").await.unwrap();
            assert!(umu.assets.iter().any(|a| a.name.ends_with("zipapp.tar")));
        });
    }

    #[test]
    fn download_selection_matches_the_host_even_when_arm_is_first() {
        let rel = release(&["GE-Proton11-7-aarch64.tar.gz", "GE-Proton11-7-x86_64.tar.gz"]);
        assert_eq!(proton_asset(&rel, "x86_64").unwrap().name, "GE-Proton11-7-x86_64.tar.gz");
        assert_eq!(proton_asset(&rel, "aarch64").unwrap().name, "GE-Proton11-7-aarch64.tar.gz");
        assert!(proton_asset(&rel, "x86").is_err());
        assert!(proton_asset(&release(&["GE-Proton11-7-aarch64.tar.gz"]), "x86_64").is_err());
        let legacy = release(&["GE-Proton11-7.tar.gz"]);
        assert!(proton_asset(&legacy, "x86_64").is_ok());
        assert!(proton_asset(&legacy, "aarch64").is_err());
    }

    #[test]
    fn wrong_architecture_is_rejected_by_label_and_elf_header() {
        assert!(!proton_matches_arch(Path::new("/compat/GE-Proton11-7-aarch64/proton"), "x86_64"));
        assert!(!proton_matches_arch(Path::new("/compat/GE-Proton11-7-x86_64/proton"), "aarch64"));
        let root = std::env::temp_dir().join(format!("kryoto-arch-{}", std::process::id()));
        std::fs::create_dir_all(root.join("files/bin")).unwrap();
        let mut header = [0u8; 20];
        header[..4].copy_from_slice(b"\x7fELF");
        header[5] = 1;
        header[18..20].copy_from_slice(&183u16.to_le_bytes());
        std::fs::write(root.join("files/bin/wine"), header).unwrap();
        assert!(!proton_matches_arch(&root.join("proton"), "x86_64"));
        assert!(proton_matches_arch(&root.join("proton"), "aarch64"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn discovery_checks_both_flatpak_steam_layouts() {
        let home = std::env::temp_dir().join(format!("kryoto-steam-roots-{}", std::process::id()));
        for root in steam_roots(&home).into_iter().filter(|p| p.to_string_lossy().contains("com.valvesoftware.Steam")) {
            let proton = root.join("compatibilitytools.d/GE-Proton9-27/proton");
            std::fs::create_dir_all(proton.parent().unwrap()).unwrap();
            std::fs::write(&proton, "#!/bin/sh\n").unwrap();
        }
        assert_eq!(protons_in(&proton_dirs(&home)).len(), 2);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_steam_folder_reached_through_its_links_lists_each_proton_once() {
        // KB-0315: ~/.steam/steam and ~/.steam/root link to ~/.local/share/Steam.
        let home = std::env::temp_dir().join(format!("kryoto-steam-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let real = home.join(".local/share/Steam");
        let proton = real.join("compatibilitytools.d/GE-Proton10-3/proton");
        std::fs::create_dir_all(proton.parent().unwrap()).unwrap();
        std::fs::write(&proton, "#!/bin/sh\n").unwrap();
        std::fs::create_dir_all(home.join(".steam")).unwrap();
        std::os::unix::fs::symlink(&real, home.join(".steam/steam")).unwrap();
        std::os::unix::fs::symlink(&real, home.join(".steam/root")).unwrap();
        let found = protons_in(&proton_dirs(&home));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].name, "GE-Proton10-3");
        std::fs::remove_dir_all(home).unwrap();
    }

    /// KB-0439: the setup said there was no Proton or Wine although there was.
    #[test]
    fn protons_and_wines_are_found_wherever_steam_and_the_other_launchers_keep_them() {
        let home = std::env::temp_dir().join(format!("kryoto-compat-everywhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let script = |p: PathBuf| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "#!/bin/sh\n").unwrap();
        };
        // Valve's Proton in a second Steam library, named in libraryfolders.vdf.
        let games = home.join("Games drive/SteamLibrary");
        let steam = home.join(".local/share/Steam");
        std::fs::create_dir_all(steam.join("steamapps")).unwrap();
        std::fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", steam.display(), games.display()),
        )
        .unwrap();
        script(games.join("steamapps/common/Proton 9.0/proton"));
        // Proton-GE as a Flatpak Steam extension, per user.
        script(home.join(".local/share/flatpak/runtime/com.valvesoftware.Steam.CompatibilityTool.Proton-GE/x86_64/stable/active/files/proton"));
        // Lutris, Heroic (Flatpak) and Bottles.
        script(home.join(".local/share/lutris/runners/proton/GE-Proton10-4/proton"));
        script(home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic/tools/proton/GE-Proton9-20/proton"));
        script(home.join(".local/share/lutris/runners/wine/wine-ge-8-26-x86_64/bin/wine"));
        script(home.join(".config/heroic/tools/wine/Wine-GE-Proton8-26/bin/wine"));
        script(home.join(".local/share/bottles/runners/soda-9.0-1/bin/wine"));
        // A Proton among Bottles' runners is a Proton, not a Wine.
        script(home.join(".local/share/bottles/runners/ge-proton9-1/proton"));
        script(home.join(".local/share/bottles/runners/ge-proton9-1/bin/wine"));

        let protons: Vec<(String, String)> = protons_in(&proton_dirs(&home)).into_iter().map(|t| (t.name, t.from)).collect();
        for want in [
            ("Proton 9.0", "Steam"),
            ("Proton-GE (Flatpak)", "Steam"),
            ("GE-Proton10-4", "Lutris"),
            ("GE-Proton9-20", "Heroic"),
            ("ge-proton9-1", "Bottles"),
        ] {
            assert!(protons.contains(&(want.0.to_string(), want.1.to_string())), "{want:?} not in {protons:?}");
        }
        let mut wines: Vec<(String, String)> = wines(&home).into_iter().filter(|t| t.from != "this computer").map(|t| (t.name, t.from)).collect();
        wines.sort();
        assert_eq!(
            wines,
            [
                ("Wine-GE-Proton8-26".to_string(), "Heroic".to_string()),
                ("soda-9.0-1".to_string(), "Bottles".to_string()),
                ("wine-ge-8-26-x86_64".to_string(), "Lutris".to_string()),
            ]
        );
        let _ = std::fs::remove_dir_all(home);
    }

    /// Preview report #18: Kryoto Desktop Preview keeps its own data folder, so
    /// the Proton and umu the release downloaded were not seen from it.
    #[test]
    fn the_other_kryoto_copys_proton_and_umu_are_used() {
        let data = std::env::temp_dir().join(format!("kryoto-compat-siblings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let script = |p: PathBuf| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "#!/bin/sh\n").unwrap();
        };
        let release = data.join("to.kryo.desktop/compat");
        let preview = data.join("to.kryo.desktop.preview/compat");
        script(release.join("GE-Proton10-4/proton"));
        script(release.join("umu/umu-run"));
        std::fs::create_dir_all(&preview).unwrap();

        assert_eq!(sibling_compat_dirs(&preview), [(release.clone(), "Kryoto Desktop")]);
        assert_eq!(sibling_compat_dirs(&release), [(preview.clone(), "Kryoto Desktop Preview")]);
        // A dev build sees both.
        assert_eq!(sibling_compat_dirs(&data.join("to.kryo.desktop.dev/compat")).len(), 2);

        if cfg!(unix) {
            let tools = detect_in(Some(&preview));
            let proton = tools.iter().find(|t| t.name == "GE-Proton10-4").expect("the release's Proton is listed in the Preview");
            assert_eq!((proton.from.as_str(), proton.managed, proton.kind.as_str()), ("Kryoto Desktop", false, "proton"));
            assert_eq!(umu_run(Some(&preview)), Some(release.join("umu/umu-run")));
            let umu = tools.iter().find(|t| t.kind == "umu").expect("umu is listed");
            assert!(!umu.managed, "another copy's umu is not this copy's to remove");
            // Its own copy still comes first once it has one.
            script(preview.join("umu/umu-run"));
            assert_eq!(umu_run(Some(&preview)), Some(preview.join("umu/umu-run")));
            // And the release never lists its own folder twice.
            assert_eq!(detect_in(Some(&release)).iter().filter(|t| t.name == "GE-Proton10-4").count(), 1);
        }
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn invalid_saved_tool_recovers_to_a_detected_tool_or_explains_the_failure() {
        let tools = vec![CompatTool::new("working".into(), Path::new("/working/proton"), "proton", true)];
        assert_eq!(resolve_tool(Some("/missing/proton"), &tools).unwrap(), Some(PathBuf::from("/working/proton")));
        assert!(resolve_tool(Some("/missing/proton"), &[]).unwrap_err().contains("Get Proton"));
    }

    #[test]
    fn newer_protons_come_first() {
        let root = std::env::temp_dir().join("kryoto-compat-test");
        for name in ["GE-Proton9-27", "GE-Proton10-3", "Proton 8.0", "not-a-proton"] {
            let d = root.join(name);
            std::fs::create_dir_all(&d).unwrap();
            if name != "not-a-proton" {
                std::fs::write(d.join("proton"), "#!/bin/sh\n").unwrap();
            }
        }
        let found: Vec<String> = protons_in(std::slice::from_ref(&root)).into_iter().map(|t| t.name).collect();
        assert_eq!(found, ["Proton 8.0", "GE-Proton10-3", "GE-Proton9-27"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn tools_are_known_by_their_file() {
        assert_eq!(kind_of(Path::new("/opt/GE-Proton10-3/proton")), "proton");
        assert_eq!(kind_of(Path::new("/usr/bin/umu-run")), "umu");
        assert_eq!(kind_of(Path::new("/usr/bin/wine")), "wine");
    }

    #[test]
    fn online_layers_get_steams_client_files_under_proton() {
        let home = std::env::temp_dir().join(format!("kryo-steamclient-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let prefix = home.join("prefix");
        std::fs::create_dir_all(prefix.join("pfx/drive_c")).unwrap();
        let env = |overrides: &str| vec![("WINEDLLOVERRIDES".to_string(), overrides.to_string()), ("WINEPREFIX".to_string(), prefix.to_string_lossy().into_owned())];
        // A plain game is left alone.
        let mut plain = env("steam_api64=n,b");
        assert!(steam_client_for(&mut plain, &home).is_none());
        assert_eq!(plain.len(), 2);
        // No Steam: said, nothing set.
        let mut of = env("OnlineFix64=n;SteamOverlay64=n;winmm=n,b;dnet=n;steam_api64=n");
        assert!(steam_client_for(&mut of, &home).unwrap().contains("not installed"));
        assert!(!of.iter().any(|(k, _)| k == "STEAM_COMPAT_CLIENT_INSTALL_PATH"));
        // Steam installed: where it is, and its files in the prefix.
        let steam = home.join(".local/share/Steam");
        std::fs::create_dir_all(steam.join("legacycompat")).unwrap();
        std::fs::write(steam.join("legacycompat/steamclient64.dll"), b"64").unwrap();
        std::fs::write(steam.join("legacycompat/steamclient.dll"), b"32").unwrap();
        let note = steam_client_for(&mut of, &home).unwrap();
        assert!(note.contains("2 copied"), "{note}");
        assert_eq!(of.iter().find(|(k, _)| k == "STEAM_COMPAT_CLIENT_INSTALL_PATH").map(|(_, v)| PathBuf::from(v)), Some(steam.clone()));
        assert_eq!(std::fs::read(prefix.join("pfx/drive_c/Program Files (x86)/Steam/steamclient64.dll")).unwrap(), b"64");
        // The launch options line's own value wins; files already there are not copied again.
        let mut own = env("kryotoO=n,b");
        own.push(("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), "/mine".into()));
        assert!(!steam_client_for(&mut own, &home).unwrap().contains("copied"));
        assert_eq!(own.iter().filter(|(k, _)| k == "STEAM_COMPAT_CLIENT_INSTALL_PATH").count(), 1);
        let _ = std::fs::remove_dir_all(&home);
    }
}
