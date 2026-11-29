//! Turning a library entry into a process: which exe, from where, with what.
//!
//! Pure on purpose - everything here is a function of the saved game and the
//! host, so the exact command a Play press runs can be previewed in the
//! Properties window and tested without starting anything.
//!
//! ## The launch options line
//!
//! The same grammar Steam uses in a game's LAUNCH OPTIONS box, so a line
//! copied from a guide works unchanged:
//!
//! ```text
//! WINEDLLOVERRIDES="steam_api64=n,b" gamemoderun %command% -nohmd
//! ^ environment                      ^ wrapper   ^ the game ^ its arguments
//! ```
//!
//! Without `%command%` the whole line is extra arguments, as in Steam - except
//! that leading `NAME=value` words are still read as environment, because a
//! pasted override with the `%command%` forgotten should not become arguments
//! the game chokes on.

use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// One of Steam's launch entries, as kryo.to stores it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LaunchEntry {
    pub executable: String,
    #[serde(default)]
    pub arguments: String,
    #[serde(default)]
    pub workingdir: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub oslist: String,
    /// Steam's kind: `default`, `vr`, `config`... Empty when unknown.
    #[serde(default, rename = "type")]
    pub kind: String,
}

impl LaunchEntry {
    /// An entry this app can start: for Windows, and a file rather than a
    /// launcher link. Steam lists `link2ea://launchgame/...` entries for EA
    /// games; stored as the exe, they made Play "close again straight away"
    /// (1,252 reports in two weeks), since nothing at that path can run.
    ///
    /// And a program: Steam opens anything with the system, so a game can
    /// list a page (`Cosplay DLC/index.html`, a DLC's artbook) as an entry.
    /// Started as the game it failed with "%1 is not a valid Win32
    /// application" (KB-0263).
    pub fn is_windows(&self) -> bool {
        let os = self.oslist.to_ascii_lowercase();
        (os.is_empty() || os.contains("windows")) && !is_url_scheme(&self.executable) && is_program(&self.executable)
    }
}

/// A file Play can start: an `.exe`, or a batch file a game ships to be
/// started with. Not a page, a document or a picture.
pub fn is_program(executable: &str) -> bool {
    Path::new(executable.trim()).extension().is_some_and(|e| ["exe", "bat", "cmd", "com"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// A launcher link (`link2ea://`, `steam://`, `com.epicgames.launcher://`)
/// rather than a file in the game's folder.
pub fn is_url_scheme(executable: &str) -> bool {
    let e = executable.trim();
    e.split_once("://").is_some_and(|(scheme, _)| !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
}

/// A shell script: started by this system's shell, never through Wine.
pub fn is_shell_script(executable: &str) -> bool {
    Path::new(executable.trim()).extension().is_some_and(|e| e.eq_ignore_ascii_case("sh"))
}

/// What a Play press runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchPlan {
    /// The program started: the game, or Wine/Proton, or a wrapper.
    pub program: PathBuf,
    /// Arguments before the game's own (a wrapper's rest, `run` for Proton,
    /// the exe for Wine).
    pub lead_args: Vec<String>,
    /// The game's arguments as one string. Handed to Windows as a raw command
    /// line, exactly as Steam does, and split like a shell elsewhere.
    pub game_args: String,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub exe: PathBuf,
}

impl LaunchPlan {
    /// The whole thing on one line, for the Properties preview.
    pub fn display(&self) -> String {
        let quote = |s: &str| {
            if s.contains(' ') {
                format!("\"{s}\"")
            } else {
                s.to_string()
            }
        };
        let mut parts: Vec<String> = self.env.iter().map(|(k, v)| format!("{k}={}", quote(v))).collect();
        parts.push(quote(&self.program.to_string_lossy()));
        parts.extend(self.lead_args.iter().map(|a| quote(a)));
        if !self.game_args.is_empty() {
            parts.push(self.game_args.clone());
        }
        parts.join(" ")
    }
}

/// A launch options line, taken apart.
#[derive(Debug, Default, PartialEq)]
pub struct ParsedLine {
    pub env: Vec<(String, String)>,
    pub wrappers: Vec<String>,
    /// Raw text after `%command%` (or the whole line), quoting kept.
    pub extra_args: String,
}

fn is_env_word(word: &str) -> Option<(String, String)> {
    let (name, value) = word.split_once('=')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    if !(first.is_ascii_alphabetic() || first == '_') || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some((name.to_string(), value.to_string()))
}

/// Read one word and its byte length, removing only its grouping quotes.
fn read_word(text: &str) -> (String, usize) {
    let mut word = String::new();
    let mut quote = None;
    for (i, c) in text.char_indices() {
        match c {
            '\'' | '"' if quote.is_none() => quote = Some(c),
            c if quote == Some(c) => quote = None,
            c if c.is_whitespace() && quote.is_none() => return (word, i),
            c => word.push(c),
        }
    }
    (word, text.len())
}

/// Split on whitespace with single or double quotes grouping, quotes removed.
pub fn split_words(mut text: &str) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        text = text.trim_start();
        if text.is_empty() {
            break;
        }
        let (word, len) = read_word(text);
        out.push(word);
        text = &text[len..];
    }
    out
}

/// Byte length of the leading `NAME=value` words, quotes respected.
fn leading_env_len(text: &str) -> usize {
    let mut end = 0;
    let mut rest = text;
    loop {
        let trimmed = rest.trim_start();
        let skipped = rest.len() - trimmed.len();
        let (word, len) = read_word(trimmed);
        if len == 0 {
            return end;
        }
        if is_env_word(&word).is_none() {
            return end;
        }
        end += skipped + len;
        rest = &trimmed[len..];
    }
}

pub fn parse_line(line: &str) -> ParsedLine {
    let line = line.trim();
    let mut parsed = ParsedLine::default();
    let (prefix, extra) = match line.find("%command%") {
        Some(at) => (&line[..at], line[at + "%command%".len()..].trim()),
        None => {
            let env_len = leading_env_len(line);
            (&line[..env_len], line[env_len..].trim())
        }
    };
    for word in split_words(prefix) {
        match is_env_word(&word) {
            Some(pair) if parsed.wrappers.is_empty() => parsed.env.push(pair),
            _ => parsed.wrappers.push(word),
        }
    }
    parsed.extra_args = extra.to_string();
    parsed
}

/// DLL overrides Wine needs for the online layer a release ships with - keyed
/// off the release's source label, where kryo.to records the layer.
pub fn wine_overrides_for(source: Option<&str>) -> Option<&'static str> {
    let s = source.unwrap_or("").to_ascii_lowercase();
    if s.contains("kryoto online") {
        Some("steam_api64=n,b;steam_api=n,b;kryotoO=n,b;kryotoO32=n,b;photon_universal=n,b")
    } else if s.contains("steakclient") {
        Some("steam_api64=n,b;steam_api=n,b;winmm=n,b;steakclient64=n,b")
    } else if s.contains("rune") && s.contains("steamclient") {
        Some("steam_api64=n,b;steam_api=n,b;steamclient64=n,b;steamclient=n,b;rune64=n,b;rune=n,b;GameOverlayRenderer64=n,b;GameOverlayRenderer=n,b")
    } else if s.contains("online-fix") || s.contains("onlinefix") || s.split_whitespace().any(|w| w == "ofme") {
        Some("OnlineFix64=n;SteamOverlay64=n;winmm=n,b;dnet=n;steam_api64=n")
    } else {
        None
    }
}

/// The online layer's overrides from the game's own files, for a release
/// whose source label does not name it (kryoto-bugs KB-0010: an online-fix
/// build labelled only "Steam" launched without them and never started).
/// Looks beside the exe and at the top of the folder.
pub fn wine_overrides_from_files(install_dir: &Path, exe: &Path) -> Option<&'static str> {
    let dirs = [exe.parent(), Some(install_dir)];
    let has = |name: &str| dirs.iter().flatten().any(|d| d.join(name).is_file());
    if has("OnlineFix64.dll") || has("OnlineFix.dll") || has("OnlineFix.ini") {
        return wine_overrides_for(Some("online-fix"));
    }
    None
}

/// Join a relative path from Steam or the user onto the install folder,
/// refusing anything that climbs out of it.
pub fn inside(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let rel = relative.replace('\\', "/");
    let rel = rel.trim_matches('/');
    let path = Path::new(rel);
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err(format!("{relative} points outside the game's folder."));
    }
    Ok(if rel.is_empty() { root.to_path_buf() } else { root.join(path) })
}

/// Everything `plan` needs from a saved game.
pub struct PlanInput<'a> {
    pub install_dir: &'a Path,
    /// The exe to use when no Steam entry is picked, relative to the folder.
    pub executable: &'a str,
    /// Arguments the release is set up with (kryo.to's pick), used with
    /// `executable` when no entry is picked.
    pub default_args: &'a str,
    pub entry: Option<&'a LaunchEntry>,
    pub launch_options: &'a str,
    /// Linux/macOS: Wine or Proton to run the Windows exe with.
    pub compat_tool: Option<&'a Path>,
    /// Where this game's Wine prefix lives.
    pub prefix_dir: &'a Path,
    /// macOS Sikarugir renderer id. Ignored by other compatibility tools.
    pub renderer: Option<&'a str>,
    pub source: Option<&'a str>,
    pub apply_overrides: bool,
    pub windows_host: bool,
    /// Linux: umu-run, when there is one. A Proton then runs through it, inside
    /// the Steam Linux Runtime, the way Steam runs it.
    pub umu: Option<&'a Path>,
    /// Linux: wrappers from Settings (gamemoderun, mangohud), before the line's own.
    pub wrappers: Vec<String>,
    /// Linux: environment from Settings; the launch options line still wins.
    pub env: Vec<(String, String)>,
    /// Linux: DLL overrides for files the release did not ship, joined with
    /// the release's rather than set through `env`, where the first value
    /// would replace the online layer's. Used whether or not
    /// `apply_overrides`, which is about the release's own; the launch
    /// options line still replaces everything.
    pub extra_overrides: Option<String>,
}

pub fn plan(input: &PlanInput) -> Result<LaunchPlan, String> {
    let (exe_rel, entry_args, workdir) = match input.entry {
        Some(e) => (e.executable.as_str(), e.arguments.trim(), e.workingdir.as_str()),
        None => (input.executable, input.default_args.trim(), ""),
    };
    if exe_rel.trim().is_empty() {
        return Err("No executable is set for this game. Pick one in Properties.".into());
    }
    if is_url_scheme(exe_rel) {
        return Err("This game is set to start through a launcher link, which Kryoto cannot run. Pick the game's own .exe in Properties.".into());
    }
    let exe = inside(input.install_dir, exe_rel)?;
    let cwd = if workdir.trim().is_empty() {
        exe.parent().map(Path::to_path_buf).unwrap_or_else(|| input.install_dir.to_path_buf())
    } else {
        inside(input.install_dir, workdir)?
    };

    let line = parse_line(input.launch_options);
    let existing_prefix = input.prefix_dir.join("pfx");
    let wine_prefix = if existing_prefix.is_dir() { existing_prefix.as_path() } else { input.prefix_dir };
    let game_args = [entry_args, line.extra_args.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    let mut env = line.env.clone();

    let mut chain: Vec<String> = Vec::new();
    if !input.windows_host {
        // Wrappers (gamemoderun, mangohud) are a Linux idea; Windows has no
        // use for them and would fail trying to start one.
        let base = |w: &str| Path::new(w).file_name().map(|n| n.to_os_string());
        for w in &input.wrappers {
            if !line.wrappers.iter().any(|l| base(l) == base(w)) {
                chain.push(w.clone());
            }
        }
        chain.extend(line.wrappers.iter().cloned());
        for (k, v) in &input.env {
            set_default(&mut env, k, v);
        }
        if is_shell_script(exe_rel) {
            // A game's own start script: Wine could only fail on it.
            chain.push("sh".to_string());
        } else {
        let tool = input.compat_tool.ok_or_else(|| {
            if cfg!(target_os = "macos") {
                "This is a Windows game. Get Sikarugir Wine in Settings > Compatibility, or select a Sikarugir wrapper in Settings > Compatibility or Properties > Compatibility.".to_string()
            } else {
                "This is a Windows game. Get Proton in Settings, Compatibility, or pick Wine or Proton under Properties, Compatibility.".to_string()
            }
        })?;
        let kind = crate::compat::kind_of(tool);
        let through_umu = kind == "proton" && input.umu.is_some();
        if through_umu {
            chain.push(input.umu.unwrap_or(tool).to_string_lossy().into_owned());
        } else {
            chain.push(tool.to_string_lossy().into_owned());
        }
        if through_umu {
            // Steam's way: the Proton picked, run by umu inside the runtime.
            let proton_dir = tool.parent().unwrap_or(tool);
            set_default(&mut env, "PROTONPATH", &proton_dir.to_string_lossy());
            set_default(&mut env, "WINEPREFIX", &wine_prefix.to_string_lossy());
            set_default(&mut env, "GAMEID", "umu-default");
        } else if kind == "umu" {
            // umu-run is Proton outside Steam: a prefix and a game id is all it needs.
            set_default(&mut env, "WINEPREFIX", &wine_prefix.to_string_lossy());
            set_default(&mut env, "GAMEID", "umu-default");
        } else if kind == "proton" {
            return Err("Proton needs its game runtime. Get Proton in Settings > Compatibility to set it up, or pick Wine.".into());
        } else if kind == "sikarugir" {
            let prefix = crate::compat::sikarugir_prefix(tool).ok_or("The Sikarugir launcher is not a valid wrapper launcher.")?;
            if !exe.is_absolute() {
                return Err("Sikarugir needs an absolute path to the Windows executable.".into());
            }
            // Sikarugir's wrapper launcher owns the Wine engine, renderer and
            // prefix. Its CLI takes the Windows executable as its first
            // argument; unlike Wine and Proton it must not receive Linux-only
            // setup variables. Keep the wrapper-owned prefix visible to the
            // log, achievements and lobby consumers as well.
            set_default(&mut env, "WINEPREFIX", &prefix.to_string_lossy());
        } else {
            if cfg!(target_os = "macos") && crate::compat::is_sikarugir_engine(tool) {
                for (key, value) in crate::compat::sikarugir_engine_environment(tool, input.renderer)? {
                    set_default(&mut env, &key, &value);
                }
            }
            set_default(&mut env, "WINEPREFIX", &wine_prefix.to_string_lossy());
        }
            let release = if input.apply_overrides {
                wine_overrides_for(input.source).or_else(|| wine_overrides_from_files(input.install_dir, &exe))
            } else {
                None
            };
            if let Some(o) = join_overrides(release, input.extra_overrides.as_deref()) {
                set_default(&mut env, "WINEDLLOVERRIDES", &o);
            }
        }
        chain.push(exe.to_string_lossy().into_owned());
    }

    let (program, lead_args) = if chain.is_empty() {
        (exe.clone(), Vec::new())
    } else {
        (PathBuf::from(&chain[0]), chain[1..].to_vec())
    };
    Ok(LaunchPlan { program, lead_args, game_args, env, cwd, exe })
}

/// The release's overrides followed by the extra ones it does not already
/// name. For a dll both name the release's entry is kept: the online layer
/// stops working without its own setting, and `compat::steam_client_for`
/// looks for its names in the result. An entry with no `=` is left out:
/// Wine skips it, but written back as `name=` it would turn that dll off.
/// None when neither has any.
fn join_overrides(release: Option<&str>, extra: Option<&str>) -> Option<String> {
    let mut taken: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for part in [release, extra].into_iter().flatten().flat_map(|v| v.split(';')) {
        let Some((names, mode)) = part.trim().split_once('=') else {
            continue;
        };
        // Wine takes several dlls before one `=`: keep the ones not set yet.
        let names: Vec<&str> = names
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty() && !taken.contains(&n.to_ascii_lowercase()))
            .collect();
        if names.is_empty() {
            continue;
        }
        taken.extend(names.iter().map(|n| n.to_ascii_lowercase()));
        out.push(format!("{}={mode}", names.join(",")));
    }
    (!out.is_empty()).then(|| out.join(";"))
}

/// An explicit value in the launch options line wins over ours.
fn set_default(env: &mut Vec<(String, String)>, key: &str, value: &str) {
    if !env.iter().any(|(k, _)| k == key) {
        env.push((key.to_string(), value.to_string()));
    }
}

/// Build the `Command` for a plan.
pub fn command(plan: &LaunchPlan) -> std::process::Command {
    let mut cmd = std::process::Command::new(&plan.program);
    clean_appimage_env(&mut cmd);
    cmd.args(&plan.lead_args);
    if !plan.game_args.is_empty() {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.raw_arg(&plan.game_args);
        }
        #[cfg(not(windows))]
        {
            cmd.args(split_words(&plan.game_args));
        }
    }
    cmd.envs(plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    // An inherited DYLD_LIBRARY_PATH can make the child x86_64 wineserver
    // resolve the wrong @rpath library. The official Sikarugir launcher does
    // not pass it; keep an explicit launch-option override intact, but remove
    // the ambient value for managed engine launches.
    if cfg!(target_os = "macos")
        && crate::compat::is_sikarugir_engine(&plan.program)
        && !plan.env.iter().any(|(key, _)| key == "DYLD_LIBRARY_PATH")
    {
        cmd.env_remove("DYLD_LIBRARY_PATH");
    }
    cmd.current_dir(&plan.cwd);
    // Its own process group, so Stop ends Wine/Proton and everything they
    // started, not just the wrapper.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
        // Nothing types into a game. A Run Me.bat under Wine reads what it was
        // handed instead of its script, and on an open pipe it waits for good.
        cmd.stdin(std::process::Stdio::null());
    }
    cmd
}

/// Keep the AppImage's Python and libraries out of external programs. Only
/// entries under its mount are removed; host paths and explicit launch options
/// survive. Never mutate Kryoto's own environment while other threads use it.
pub fn clean_appimage_env(cmd: &mut std::process::Command) {
    crate::display_env::remove_font_shim(cmd);
    #[cfg(target_os = "linux")]
    if let Some(root) = std::env::var_os("APPDIR").map(PathBuf::from) {
        apply_appimage_env(cmd, &root, std::env::vars_os());
    }
    #[cfg(not(target_os = "linux"))]
    let _ = cmd;
}

/// The variables an AppImage's start script points into itself.
pub const APPIMAGE_VARS: [&str; 24] = [
    "PATH",
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "PYTHONHOME",
    "PYTHONPATH",
    "PERLLIB",
    "PERL5LIB",
    "GIO_EXTRA_MODULES",
    "GIO_MODULE_DIR",
    "GI_TYPELIB_PATH",
    "GSETTINGS_SCHEMA_DIR",
    "GDK_PIXBUF_MODULE_FILE",
    "QT_PLUGIN_PATH",
    "QT_QPA_PLATFORM_PLUGIN_PATH",
    "GTK_PATH",
    "GTK_EXE_PREFIX",
    "GTK_DATA_PREFIX",
    "XDG_DATA_DIRS",
    "GST_PLUGIN_PATH",
    "GST_PLUGIN_SYSTEM_PATH",
    // The AppImage's own GStreamer plugins (bundleMediaFramework, KB-0292):
    // Wine and Proton play game videos through the system's.
    "GST_PLUGIN_PATH_1_0",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "GST_PLUGIN_SCANNER",
    "GST_PLUGIN_SCANNER_1_0",
];

/// A folder inside some AppImage as it runs: its FUSE mount
/// (`/tmp/.mount_Kryoto1a2B3c`), or where it unpacked itself on a PC without
/// FUSE (`/tmp/appimage_extracted_<hash>`, `squashfs-root`).
pub fn in_an_appimage(path: &Path) -> bool {
    path.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        name.starts_with(".mount_") || name.starts_with("appimage_extracted_") || name == "squashfs-root"
    })
}

/// One of `APPIMAGE_VARS` without what another copy of the AppImage left in
/// it. `None`: nothing of the kind in it. `Some(None)`: nothing else in it.
///
/// After an in-app update the new copy is started by the old one and takes
/// its environment with it: the new AppImage puts its own folders in front,
/// and the old copy's stay behind them (its bundled libraries, Python and
/// Perl). Everything this app cleans for a game or a tool is "under this
/// AppImage's folder", so the old copy's entries passed straight through to
/// Wine, Proton and umu, which do not start on another distro's libraries
/// and Python (KB-0311 measured that for curl and python3): every game ended
/// with exit code 1 until Kryoto was started fresh (KB-0327).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn without_old_copies(value: &std::ffi::OsStr, current: Option<&Path>) -> Option<Option<std::ffi::OsString>> {
    let paths: Vec<_> = std::env::split_paths(value).collect();
    let old = |p: &PathBuf| in_an_appimage(p) && !current.is_some_and(|root| p.starts_with(root));
    if !paths.iter().any(old) {
        return None;
    }
    let kept: Vec<_> = paths.into_iter().filter(|p| !old(p)).collect();
    Some(if kept.is_empty() { None } else { std::env::join_paths(kept).ok() })
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn apply_appimage_env(cmd: &mut std::process::Command, root: &Path, vars: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>) {
    if !root.is_absolute() {
        return;
    }
    for (key, value) in vars {
        if !key.to_str().is_some_and(|k| APPIMAGE_VARS.contains(&k)) {
            continue;
        }
        let paths: Vec<_> = std::env::split_paths(&value).collect();
        let kept: Vec<_> = paths.iter().filter(|p| !p.starts_with(root) && !crate::appimage_tls::is_ours(p) && !in_an_appimage(p)).collect();
        if kept.len() == paths.len() {
            continue;
        }
        if kept.is_empty() {
            cmd.env_remove(&key);
        } else if let Ok(clean) = std::env::join_paths(kept) {
            cmd.env(&key, clean);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(exe: &str, args: &str) -> LaunchEntry {
        LaunchEntry { executable: exe.into(), arguments: args.into(), ..Default::default() }
    }

    fn input<'a>(entry: Option<&'a LaunchEntry>, line: &'a str, windows: bool) -> PlanInput<'a> {
        PlanInput {
            install_dir: Path::new("/games/Captain Hardcore"),
            executable: "Captain Hardcore.exe",
            default_args: "",
            entry,
            launch_options: line,
            compat_tool: if windows { None } else { Some(Path::new("/usr/bin/wine")) },
            prefix_dir: Path::new("/data/prefixes/captain-hardcore"),
            renderer: None,
            source: Some("Steam + Kryoto Online"),
            apply_overrides: true,
            windows_host: windows,
            umu: None,
            wrappers: Vec::new(),
            env: Vec::new(),
            extra_overrides: None,
        }
    }

    #[test]
    fn steam_lines_come_apart_like_steam_reads_them() {
        let p = parse_line(r#"WINEDLLOVERRIDES="steam_api64=n,b;kryotoO=n,b" gamemoderun %command% -nohmd --mod "My Mod""#);
        assert_eq!(p.env, vec![("WINEDLLOVERRIDES".into(), "steam_api64=n,b;kryotoO=n,b".into())]);
        assert_eq!(p.wrappers, vec!["gamemoderun".to_string()]);
        assert_eq!(p.extra_args, r#"-nohmd --mod "My Mod""#);

        // No %command%: arguments, as in Steam...
        assert_eq!(parse_line("-windowed -novid").extra_args, "-windowed -novid");
        // ...but a pasted override is still not handed to the game.
        let forgot = parse_line(r#"DXVK_HUD=1 A="b c" -x"#);
        assert_eq!(forgot.env.len(), 2);
        assert_eq!(forgot.env[1], ("A".into(), "b c".into()));
        assert_eq!(forgot.extra_args, "-x");
        assert_eq!(parse_line("   "), ParsedLine::default());
    }

    #[test]
    fn single_quotes_group_arguments_and_preserve_other_quotes() {
        for (line, expected) in [
            ("--profile 'My save'", vec!["--profile", "My save"]),
            ("--profile='My save'", vec!["--profile=My save"]),
            (r#"--profile 'My "save"'"#, vec!["--profile", "My \"save\""]),
            (r#"--profile "O'Brien save""#, vec!["--profile", "O'Brien save"]),
            (r#"'' "" 'My 'save"#, vec!["", "", "My save"]),
            ("--profile 'Mý save'\t-novid", vec!["--profile", "Mý save", "-novid"]),
            (r#"--path 'C:\My saves\slot 1'"#, vec!["--path", r"C:\My saves\slot 1"]),
            ("--profile 'My save", vec!["--profile", "My save"]),
        ] {
            assert_eq!(split_words(line), expected, "{line}");
        }
    }

    #[test]
    fn single_quotes_group_environment_and_wrappers() {
        let prefix = r#"PROFILE='My "save"' LABEL="O'Brien save" EMPTY=''"#;
        let env = vec![("PROFILE".into(), "My \"save\"".into()), ("LABEL".into(), "O'Brien save".into()), ("EMPTY".into(), "".into())];
        let p = parse_line(&format!("{prefix} --profile 'My save'"));
        assert_eq!(p.env, env);
        assert!(p.wrappers.is_empty());
        assert_eq!(p.extra_args, "--profile 'My save'");

        let p = parse_line(&format!("{prefix} '/opt/My wrapper/run' %command% --profile 'My save'"));
        assert_eq!(p.env, env);
        assert_eq!(p.wrappers, vec!["/opt/My wrapper/run"]);
        assert_eq!(p.extra_args, "--profile 'My save'");
    }

    #[cfg(not(windows))]
    #[test]
    #[ignore = "child process for the argument forwarding test"]
    fn quoted_arguments_child_process() {
        if let Ok(expected) = std::env::var("KRYOTO_LAUNCH_TEST_ARGS") {
            let expected: Vec<String> = serde_json::from_str(&expected).unwrap();
            assert_eq!(std::env::args().skip(1).collect::<Vec<_>>(), expected);
        }
    }

    #[cfg(not(windows))]
    fn check_forwarded_args(line: &str, expected: &[&str]) {
        // The handoff tests' Stop ends anything new run from this folder.
        let _turn = crate::handoff::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let exe = std::env::current_exe().unwrap();
        // libtest's --skip takes a value just like a game's --profile. Using
        // it lets the same executable inspect the actual child process argv.
        let options = "--exact launch::tests::quoted_arguments_child_process --ignored --test-threads=1";
        let p = LaunchPlan {
            cwd: exe.parent().unwrap().to_path_buf(),
            program: exe.clone(),
            exe,
            lead_args: Vec::new(),
            game_args: format!("{options} {line}"),
            env: Vec::new(),
        };
        let mut args = vec!["--exact", "launch::tests::quoted_arguments_child_process", "--ignored", "--test-threads=1"];
        args.extend_from_slice(expected);
        let output = command(&p).env("KRYOTO_LAUNCH_TEST_ARGS", serde_json::to_string(&args).unwrap()).output().unwrap();
        assert!(output.status.success(), "{line}\n{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"), "the child argument check must run");
    }

    #[cfg(not(windows))]
    #[test]
    fn single_quoted_arguments_reach_the_child_process() {
        check_forwarded_args(
            r#"--skip 'My save' --skip '"Night" save' --skip "O'Brien save" --skip 'Save\Slot 1' --skip slot' two' --skip 'Mý save'"#,
            &["--skip", "My save", "--skip", "\"Night\" save", "--skip", "O'Brien save", "--skip", r"Save\Slot 1", "--skip", "slot two", "--skip", "Mý save"],
        );
    }

    #[test]
    fn a_picked_entry_brings_its_arguments_and_the_line_adds_to_them() {
        let desktop = entry("Captain Hardcore.exe", "-nohmd");
        let p = plan(&input(Some(&desktop), "-screen-fullscreen 0", true)).unwrap();
        assert_eq!(p.program, Path::new("/games/Captain Hardcore").join("Captain Hardcore.exe"));
        assert_eq!(p.game_args, "-nohmd -screen-fullscreen 0");
        assert_eq!(p.cwd, Path::new("/games/Captain Hardcore"));
        assert!(p.env.is_empty(), "no Wine on Windows, so no overrides");
    }

    #[test]
    fn without_an_entry_the_release_default_is_used() {
        let mut i = input(None, "", true);
        i.default_args = "-nohmd";
        assert_eq!(plan(&i).unwrap().game_args, "-nohmd");
    }

    #[test]
    fn linux_runs_it_through_wine_with_the_release_overrides() {
        let desktop = entry("Captain Hardcore.exe", "-nohmd");
        let p = plan(&input(Some(&desktop), "gamemoderun %command%", false)).unwrap();
        assert_eq!(p.program, PathBuf::from("gamemoderun"));
        assert_eq!(p.lead_args[0], "/usr/bin/wine");
        assert!(p.lead_args[1].ends_with("Captain Hardcore.exe"));
        assert_eq!(p.game_args, "-nohmd");
        let env: std::collections::HashMap<_, _> = p.env.iter().cloned().collect();
        // Kryoto Online covers 32-bit games too (steam_api, kryotoO32).
        assert_eq!(env["WINEDLLOVERRIDES"], "steam_api64=n,b;steam_api=n,b;kryotoO=n,b;kryotoO32=n,b;photon_universal=n,b");
        assert_eq!(env["WINEPREFIX"], "/data/prefixes/captain-hardcore");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sikarugir_runs_the_exe_through_the_wrapper_prefix() {
        let root = std::env::temp_dir().join(format!("kryoto-sikarugir-launch-{}", std::process::id()));
        let launcher = root.join("Captain Hardcore.app/Contents/MacOS/Sikarugir");
        std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        std::fs::write(&launcher, "wrapper").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&launcher).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&launcher, permissions).unwrap();
        }
        let mut i = input(None, "", false);
        i.compat_tool = Some(launcher.as_path());
        let p = plan(&i).unwrap();
        assert_eq!(p.program, launcher);
        assert!(p.lead_args[0].ends_with("Captain Hardcore.exe"));
        assert_eq!(p.cwd, Path::new("/games/Captain Hardcore"));
        let env: std::collections::HashMap<_, _> = p.env.iter().cloned().collect();
        assert_eq!(env["WINEPREFIX"], root.join("Captain Hardcore.app/Contents/SharedSupport/prefix").to_string_lossy());
        assert!(env["WINEDLLOVERRIDES"].contains("kryotoO"));
        assert!(!env.contains_key("PROTON_PREFER_SDL"));
        assert!(!env.contains_key("SDL_JOYSTICK_HIDAPI"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn managed_sikarugir_wine_runs_the_exe_with_kryoto_prefix() {
        let root = std::env::temp_dir().join(format!("kryoto-managed-sikarugir-launch-{}", std::process::id()));
        let wine = root.join("sikarugir/WS12WineSikarugir11.0_1/wswine.bundle/bin/wine");
        std::fs::create_dir_all(wine.parent().unwrap()).unwrap();
        std::fs::write(&wine, "engine").unwrap();
        let runtime = root.join("sikarugir/WS12WineSikarugir11.0_1/runtime/Template-1.0.24.app");
        std::fs::create_dir_all(runtime.join("Contents/Frameworks")).unwrap();
        std::fs::write(runtime.join("Contents/Frameworks/libinotify.0.dylib"), "runtime").unwrap();
        std::fs::create_dir_all(runtime.join("Contents/SharedSupport/renderer/dxvk/wine")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&wine).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&wine, permissions).unwrap();
        }
        let mut i = input(None, "", false);
        i.compat_tool = Some(wine.as_path());
        let p = plan(&i).unwrap();
        assert_eq!(p.program, wine);
        assert!(p.lead_args[0].ends_with("Captain Hardcore.exe"));
        let env: std::collections::HashMap<_, _> = p.env.iter().cloned().collect();
        assert_eq!(env["WINEPREFIX"], "/data/prefixes/captain-hardcore");
        assert!(!env.contains_key("DYLD_LIBRARY_PATH"));
        assert!(env["WINEDLLPATH"].contains("lib/wine/x86_64-windows"));
        assert!(env["WINEDLLPATH"].contains("lib/wine/i386-windows"));
        assert!(env["WINEDLLPATH"].contains("lib/wine/x86_64-unix"));
        assert_eq!(env["WINEDLLDIR0"], wine.parent().unwrap().parent().unwrap().join("lib/wine/x86_64-windows").to_string_lossy());
        assert_eq!(env["WINEDLLDIR1"], wine.parent().unwrap().parent().unwrap().join("lib/wine/i386-windows").to_string_lossy());
        assert_eq!(env["WINEDLLDIR2"], wine.parent().unwrap().parent().unwrap().join("lib/wine/x86_64-unix").to_string_lossy());
        assert!(env["DYLD_FALLBACK_LIBRARY_PATH"].contains("Template-1.0.24.app/Contents/Frameworks"));
        assert!(env["DYLD_FALLBACK_LIBRARY_PATH"].contains("/usr/libexec"));
        assert_eq!(env["WINEBOOT_HIDE_DIALOG"], "1");
        assert_eq!(env["WINEMSYNC"], "1");
        assert_eq!(env["SikarugirAppWine11"], "1");
        assert!(env["CX_ROOT"].ends_with("wswine.bundle"));
        assert!(env["WINEDLLOVERRIDES"].contains("kryotoO"));
        assert!(command(&p)
            .get_envs()
            .any(|(key, value)| key == std::ffi::OsStr::new("DYLD_LIBRARY_PATH") && value.is_none()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn managed_sikarugir_wine_can_select_a_renderer() {
        let root = std::env::temp_dir().join(format!("kryoto-managed-sikarugir-renderer-{}", std::process::id()));
        let wine = root.join("sikarugir/WS12WineSikarugir11.0_1/wswine.bundle/bin/wine");
        std::fs::create_dir_all(wine.parent().unwrap()).unwrap();
        std::fs::write(&wine, "engine").unwrap();
        let runtime = root.join("sikarugir/WS12WineSikarugir11.0_1/runtime/Template-1.0.24.app");
        std::fs::create_dir_all(runtime.join("Contents/Frameworks")).unwrap();
        std::fs::write(runtime.join("Contents/Frameworks/libinotify.0.dylib"), "runtime").unwrap();
        let renderer = runtime.join("Contents/SharedSupport/renderer/dxvk/wine");
        std::fs::create_dir_all(&renderer).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&wine).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&wine, permissions).unwrap();
        }
        let mut i = input(None, "", false);
        i.compat_tool = Some(wine.as_path());
        i.renderer = Some("dxvk");
        let env: std::collections::HashMap<_, _> = plan(&i).unwrap().env.into_iter().collect();
        assert_eq!(env["WINEDLLPATH_DXVK"], renderer.to_string_lossy());
        assert_eq!(env["WINEDLLPATH_PREPEND"], renderer.to_string_lossy());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn invalid_sikarugir_launcher_is_rejected() {
        let mut i = input(None, "", false);
        i.compat_tool = Some(Path::new("/tmp/not-a-wrapper/Sikarugir"));
        assert!(plan(&i).is_err());
    }

    #[test]
    fn a_users_own_override_wins_and_proton_gets_its_variables() {
        let mut i = input(None, r#"WINEDLLOVERRIDES="winmm=n,b" %command%"#, false);
        i.compat_tool = Some(Path::new("/opt/GE-Proton9/proton"));
        i.umu = Some(Path::new("/usr/bin/umu-run"));
        let p = plan(&i).unwrap();
        assert_eq!(p.program, Path::new("/usr/bin/umu-run"));
        let env: std::collections::HashMap<_, _> = p.env.iter().cloned().collect();
        assert_eq!(env["WINEDLLOVERRIDES"], "winmm=n,b");
        assert_eq!(env["WINEPREFIX"], "/data/prefixes/captain-hardcore");
        assert_eq!(env["GAMEID"], "umu-default");
        assert_eq!(env["PROTONPATH"], "/opt/GE-Proton9");
    }

    #[test]
    fn extra_overrides_join_the_release_ones_and_the_release_keeps_its_dlls() {
        let mut i = input(None, "", false);
        i.extra_overrides = Some("winhttp=n,b;STEAM_API64=b".into());
        let p = plan(&i).unwrap();
        let env: std::collections::HashMap<_, _> = p.env.iter().cloned().collect();
        assert_eq!(env["WINEDLLOVERRIDES"], "steam_api64=n,b;steam_api=n,b;kryotoO=n,b;kryotoO32=n,b;photon_universal=n,b;winhttp=n,b");
        // Proton still gets Steam's client files for the online layer.
        let mut env = p.env.clone();
        assert!(crate::compat::steam_client_for(&mut env, Path::new("/nonexistent-home")).is_some());
        // A release with none: the extra ones alone, also with the switch off.
        i.source = Some("Steam + gbe_fork");
        i.extra_overrides = Some("winhttp,version=n,b;winhttp=b".into());
        let env: std::collections::HashMap<_, _> = plan(&i).unwrap().env.into_iter().collect();
        assert_eq!(env["WINEDLLOVERRIDES"], "winhttp,version=n,b");
        // An entry with no `=` is dropped, not turned into one that turns the dll off.
        i.extra_overrides = Some("dinput8;winhttp=n,b;".into());
        let env: std::collections::HashMap<_, _> = plan(&i).unwrap().env.into_iter().collect();
        assert_eq!(env["WINEDLLOVERRIDES"], "winhttp=n,b");
        i.extra_overrides = Some("dinput8".into());
        assert!(!plan(&i).unwrap().env.iter().any(|(k, _)| k == "WINEDLLOVERRIDES"));
        i.extra_overrides = Some("winhttp,version=n,b;winhttp=b".into());
        i.source = Some("Steam + Kryoto Online");
        i.apply_overrides = false;
        let env: std::collections::HashMap<_, _> = plan(&i).unwrap().env.into_iter().collect();
        assert_eq!(env["WINEDLLOVERRIDES"], "winhttp,version=n,b");
        // The player's own line still replaces everything.
        i.apply_overrides = true;
        i.launch_options = r#"WINEDLLOVERRIDES="winmm=n,b" %command%"#;
        let env: std::collections::HashMap<_, _> = plan(&i).unwrap().env.into_iter().collect();
        assert_eq!(env["WINEDLLOVERRIDES"], "winmm=n,b");
    }

    #[test]
    fn a_proton_runs_through_umu_with_the_settings_wrappers() {
        let mut i = input(None, "gamemoderun %command%", false);
        i.compat_tool = Some(Path::new("/data/compat/GE-Proton10-3/proton"));
        i.umu = Some(Path::new("/data/compat/umu/umu-run"));
        i.wrappers = vec!["/usr/bin/gamemoderun".into(), "/usr/bin/mangohud".into()];
        i.env = vec![("WINE_FULLSCREEN_FSR".into(), "1".into())];
        let p = plan(&i).unwrap();
        // gamemoderun only once: the line already has it.
        assert_eq!(p.program, PathBuf::from("/usr/bin/mangohud"));
        assert_eq!(p.lead_args[0], "gamemoderun");
        assert_eq!(p.lead_args[1], "/data/compat/umu/umu-run");
        let env: std::collections::HashMap<_, _> = p.env.iter().cloned().collect();
        assert_eq!(env["PROTONPATH"], "/data/compat/GE-Proton10-3");
        assert_eq!(env["WINE_FULLSCREEN_FSR"], "1");
        assert!(!env.contains_key("STEAM_COMPAT_DATA_PATH"));
    }

    #[test]
    fn a_start_script_runs_in_the_shell_and_needs_no_wine() {
        let mut i = input(None, "", false);
        i.executable = "start.sh";
        i.compat_tool = None;
        let p = plan(&i).unwrap();
        assert_eq!(p.program, PathBuf::from("sh"));
        assert!(p.lead_args[0].ends_with("start.sh"));
        assert!(!p.env.iter().any(|(k, _)| k == "WINEPREFIX"));
        // A .bat is Windows' and goes through Wine like any .exe.
        let mut i = input(None, "", false);
        i.executable = "Run Me.bat";
        let p = plan(&i).unwrap();
        assert_eq!(p.program, PathBuf::from("/usr/bin/wine"));
    }

    #[test]
    fn linux_without_a_tool_says_what_to_do() {
        let mut i = input(None, "", false);
        i.compat_tool = None;
        let error = plan(&i).unwrap_err();
        assert!(if cfg!(target_os = "macos") { error.contains("Sikarugir") } else { error.contains("Wine or Proton") });
    }

    #[test]
    fn proton_without_its_runtime_is_not_started_bare() {
        let mut i = input(None, "", false);
        i.compat_tool = Some(Path::new("/opt/GE-Proton/proton"));
        assert!(plan(&i).unwrap_err().contains("game runtime"));
    }

    #[test]
    fn switching_to_umu_or_wine_preserves_an_existing_proton_prefix() {
        let root = std::env::temp_dir().join(format!("kryoto-prefix-{}", std::process::id()));
        std::fs::create_dir_all(root.join("pfx/drive_c")).unwrap();
        let mut i = input(None, "", false);
        i.prefix_dir = &root;
        for tool in ["/usr/bin/wine", "/opt/proton/proton"] {
            i.compat_tool = Some(Path::new(tool));
            i.umu = Some(Path::new("/usr/bin/umu-run"));
            let p = plan(&i).unwrap();
            assert_eq!(p.env.iter().find(|(k, _)| k == "WINEPREFIX").unwrap().1, root.join("pfx").to_string_lossy());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn appimage_environment_is_removed_without_losing_host_paths_or_overrides() {
        let root = std::env::temp_dir().join(".mount_kryoto-test");
        let host = std::env::temp_dir().join("host-python");
        let vars = vec![
            ("PYTHONHOME".into(), root.join("usr").into_os_string()),
            ("PYTHONPATH".into(), std::env::join_paths([root.join("usr/share/pyshared"), host.clone()]).unwrap()),
            ("PATH".into(), std::env::join_paths([root.join("usr/bin"), host.clone()]).unwrap()),
            ("LD_LIBRARY_PATH".into(), std::env::join_paths([std::path::Path::new("/tmp/kryoto-ca-1000"), &root.join("usr/lib")]).unwrap()),
            ("DISPLAY".into(), ":0".into()),
            // The AppImage's GStreamer plugins (KB-0292) stay with Kryoto, not the game.
            ("GST_PLUGIN_SYSTEM_PATH_1_0".into(), root.join("usr/lib/gstreamer-1.0").into_os_string()),
            ("GST_PLUGIN_SCANNER_1_0".into(), root.join("usr/lib/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner").into_os_string()),
        ];
        let mut cmd = std::process::Command::new("unused");
        apply_appimage_env(&mut cmd, &root, vars);
        let env: std::collections::HashMap<_, _> = cmd.get_envs().collect();
        assert_eq!(env[std::ffi::OsStr::new("GST_PLUGIN_SYSTEM_PATH_1_0")], None);
        assert_eq!(env[std::ffi::OsStr::new("GST_PLUGIN_SCANNER_1_0")], None);
        assert_eq!(env[std::ffi::OsStr::new("PYTHONHOME")], None);
        assert_eq!(env[std::ffi::OsStr::new("LD_LIBRARY_PATH")], None);
        assert_eq!(env[std::ffi::OsStr::new("PYTHONPATH")], Some(host.as_os_str()));
        assert_eq!(env[std::ffi::OsStr::new("PATH")], Some(host.as_os_str()));
        assert!(!env.contains_key(std::ffi::OsStr::new("DISPLAY")));
        cmd.env("PYTHONHOME", "explicit-player-setting");
        assert_eq!(cmd.get_envs().find(|(k, _)| *k == "PYTHONHOME").unwrap().1, Some(std::ffi::OsStr::new("explicit-player-setting")));
    }

    /// KB-0327: an update's relaunch hands the old AppImage's folders to the
    /// new copy; they are dropped at the start and never reach a game.
    #[test]
    fn another_copys_appimage_folders_are_dropped() {
        // Under the temp folder, so the paths are absolute on every system.
        let tmp = std::env::temp_dir();
        let (new, old, unpacked, system) = (tmp.join(".mount_KryotoNEW"), tmp.join(".mount_KryotoOLD"), tmp.join("appimage_extracted_0a1b2c"), tmp.join("usr"));
        let join = |parts: &[PathBuf]| std::env::join_paths(parts).unwrap();
        // The old copy's entries go, the current copy's and the system's stay.
        let value = join(&[new.join("usr/lib"), old.join("usr/lib"), system.join("lib")]);
        assert_eq!(without_old_copies(&value, Some(&new)), Some(Some(join(&[new.join("usr/lib"), system.join("lib")]))));
        // A PC without FUSE unpacks the AppImage instead of mounting it.
        let value = join(&[unpacked.join("usr/bin"), system.join("bin")]);
        assert_eq!(without_old_copies(&value, Some(&new)), Some(Some(join(&[system.join("bin")]))));
        // A single path into the old copy (PYTHONHOME): the variable goes.
        assert_eq!(without_old_copies(old.join("usr").as_os_str(), Some(&new)), Some(None));
        // Nothing of the kind: left exactly as it is.
        assert_eq!(without_old_copies(&join(&[system.join("local/bin"), system.join("bin"), tmp.join("me/.mount/bin")]), Some(&new)), None);
        assert_eq!(without_old_copies(&join(&[new.join("usr/bin"), system.join("bin")]), Some(&new)), None);
        // The .deb or .rpm started by an AppImage: no folder of its own.
        assert_eq!(without_old_copies(&join(&[old.join("usr/lib")]), None), Some(None));

        // And whatever is still there when a game starts is dropped then too.
        let mut cmd = std::process::Command::new("unused");
        let vars = vec![
            ("LD_LIBRARY_PATH".into(), join(&[new.join("usr/lib"), old.join("usr/lib")])),
            ("PYTHONHOME".into(), old.join("usr").into_os_string()),
            ("PATH".into(), join(&[unpacked.join("usr/bin"), system.join("bin")])),
        ];
        apply_appimage_env(&mut cmd, &new, vars);
        let env: std::collections::HashMap<_, _> = cmd.get_envs().collect();
        assert_eq!(env[std::ffi::OsStr::new("LD_LIBRARY_PATH")], None);
        assert_eq!(env[std::ffi::OsStr::new("PYTHONHOME")], None);
        assert_eq!(env[std::ffi::OsStr::new("PATH")], Some(system.join("bin").as_os_str()));
    }

    #[test]
    fn launcher_links_are_never_an_exe() {
        assert!(is_url_scheme("link2ea://launchgame/1234?theme=fifa"));
        assert!(is_url_scheme(" steam://rungameid/620"));
        assert!(!is_url_scheme("bin/win64/Game.exe"));
        assert!(!is_url_scheme("C:\\Games\\Game.exe"));
        assert!(!is_url_scheme("http.exe"));
        let ea = LaunchEntry { executable: "link2ea://launchgame/1234".into(), oslist: "windows".into(), ..Default::default() };
        assert!(!ea.is_windows(), "an EA launcher link is not something this app starts");
        let mut i = input(None, "", true);
        i.executable = "link2ea://launchgame/1234";
        assert!(plan(&i).unwrap_err().contains("launcher link"));
    }

    /// KB-0263: Living With Sister lists its Cosplay DLC's artbook page as a
    /// Steam entry; Play started it as the game (os error 193).
    #[test]
    fn a_page_listed_as_an_entry_is_never_started() {
        let page = LaunchEntry { executable: "Cosplay DLC/index.html".into(), description: "Cosplay DLC".into(), ..Default::default() };
        assert!(!page.is_windows());
        assert!(LaunchEntry { executable: "Game.exe".into(), ..Default::default() }.is_windows());
        assert!(LaunchEntry { executable: "Run Me.BAT".into(), ..Default::default() }.is_windows());
        for not in ["manual.pdf", "readme.txt", "Soundtrack/cover.png", ""] {
            assert!(!is_program(not), "{not}");
        }
    }

    #[test]
    fn paths_cannot_climb_out_of_the_game_folder() {
        let root = Path::new("/games/x");
        assert!(inside(root, "../../etc/passwd").is_err());
        assert!(inside(root, "/abs.exe").is_ok(), "a leading slash is trimmed, not obeyed");
        assert_eq!(inside(root, "bin\\win64\\G.exe").unwrap(), root.join("bin/win64/G.exe"));
        let mut i = input(None, "", true);
        i.executable = "..\\evil.exe";
        assert!(plan(&i).is_err());
    }

    /// A real process, started the way Play starts it. Run by hand against a
    /// stand-in game that writes its arguments and folder to `launch-log.txt`:
    ///
    /// `KRYOTO_STAND_IN=<folder with "Captain Hardcore.exe"> cargo test -- --ignored`
    #[test]
    #[ignore]
    fn captain_hardcore_desktop_mode_really_gets_nohmd() {
        let dir = PathBuf::from(std::env::var("KRYOTO_STAND_IN").expect("KRYOTO_STAND_IN"));
        let log = dir.join("launch-log.txt");
        let _ = std::fs::remove_file(&log);
        // Captain Hardcore's entries as kryo.to serves them.
        let vr = LaunchEntry { executable: "Captain Hardcore.exe".into(), kind: "vr".into(), oslist: "windows".into(), ..Default::default() };
        let desktop = LaunchEntry {
            executable: "Captain Hardcore.exe".into(),
            arguments: "-nohmd".into(),
            description: "Captain Hardcore Desktop Mode".into(),
            oslist: "windows".into(),
            kind: "default".into(),
            ..Default::default()
        };
        let run = |entry: &LaunchEntry, line: &str| {
            let p = plan(&PlanInput {
                install_dir: &dir,
                executable: "Captain Hardcore.exe",
                default_args: "",
                entry: Some(entry),
                launch_options: line,
                compat_tool: None,
                prefix_dir: Path::new("unused"),
                renderer: None,
                source: Some("Steam (DRM-free)"),
                apply_overrides: true,
                windows_host: cfg!(windows),
                umu: None,
                wrappers: Vec::new(),
                env: Vec::new(),
                extra_overrides: None,
            })
            .unwrap();
            let mut child = command(&p).spawn().unwrap();
            // The stand-in writes first and then waits; do not wait for it.
            for _ in 0..50 {
                if std::fs::read_to_string(&log).map(|s| s.lines().count()).unwrap_or(0) > 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let _ = child.kill();
            let _ = child.wait();
            let text = std::fs::read_to_string(&log).unwrap();
            let _ = std::fs::remove_file(&log);
            text
        };
        let flat = run(&desktop, "");
        assert!(flat.contains(r#"args=["-nohmd"]"#), "{flat}");
        assert!(flat.to_lowercase().contains(&dir.to_string_lossy().to_lowercase()), "started in its own folder: {flat}");
        let headset = run(&vr, "");
        assert!(headset.contains("args=[]"), "{headset}");
        let extra = run(&desktop, r#"-screen-width 1280 --name "Big Boss""#);
        assert!(extra.contains(r#"args=["-nohmd", "-screen-width", "1280", "--name", "Big Boss"]"#), "{extra}");
    }

    #[test]
    fn overrides_follow_the_release_source() {
        assert!(wine_overrides_for(Some("Steam + Kryoto Online + Steamless")).unwrap().contains("kryotoO"));
        assert!(wine_overrides_for(Some("Steam + online-fix")).unwrap().contains("OnlineFix64"));
        assert!(wine_overrides_for(Some("OFME")).unwrap().contains("OnlineFix64"));
    }

    #[test]
    fn online_fix_is_found_by_its_files_when_the_label_does_not_say() {
        let dir = std::env::temp_dir().join(format!("kryo-of-{}", std::process::id()));
        let bin = dir.join("Game").join("Binaries");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("Game.exe");
        assert!(wine_overrides_from_files(&dir, &exe).is_none());
        std::fs::write(bin.join("OnlineFix64.dll"), b"").unwrap();
        assert!(wine_overrides_from_files(&dir, &exe).unwrap().contains("OnlineFix64=n"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(wine_overrides_for(Some("Steam + gbe_fork")), None);
        assert_eq!(wine_overrides_for(None), None);
        assert!(wine_overrides_for(Some("Steam + RUNE steakclient")).unwrap().contains("winmm=n,b"));
        assert!(wine_overrides_for(Some("Steam + RUNE steamclient")).unwrap().contains("rune64=n,b"));
    }
}
