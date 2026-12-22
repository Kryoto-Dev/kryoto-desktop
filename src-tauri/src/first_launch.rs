//! A KDN game's first start: the Microsoft runtimes it needs, installed once
//! per PC, as Steam does ("like Steam", plan Q14).
//!
//! What a game needs is read from the game itself: the DLLs its programs and
//! libraries load (their import tables), less the ones it brings in its own
//! folder. Whatever is missing on this PC is installed by runtimes.rs, with
//! Windows' one permission prompt, and then the game starts. It starts however
//! that went: a game that would have run without is never held back.
//!
//! Remembered in `<app data>/first-launch.json`: which build of a game was
//! looked at (its folder is read once per build), and which runtimes the
//! player said no to or that would not install (never asked again by a game;
//! Settings > Game runtimes still has them).
//!
//! Windows only: on Linux, Proton brings its own.

use crate::library::LibraryGame;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};

/// What `first-launch` says while a game waits for its runtimes; null after.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Waiting {
    game_id: String,
    title: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Remembered {
    /// Game id: the manifest of the build looked at.
    games: BTreeMap<String, String>,
    /// Runtimes declined or not installable here, with when.
    declined: BTreeMap<String, u64>,
}

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("first-launch.json"))
}

fn load(app: &AppHandle) -> Remembered {
    file(app).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(app: &AppHandle, r: &Remembered) {
    let Some(path) = file(app) else { return };
    let written = serde_json::to_vec_pretty(r).map_err(std::io::Error::other).and_then(|b| std::fs::write(&path, b));
    if let Err(e) = written {
        crate::logging::warn("first-launch", &format!("what was checked could not be kept: {e}"));
    }
}

/// Before `game` starts: install what it needs and this PC lacks. Runs on the
/// launch's own thread and never fails the launch. `stopped`: Stop was pressed.
pub fn before_launch(app: &AppHandle, game: &LibraryGame, stopped: &(dyn Fn() -> bool + Sync)) {
    let Some(build) = game.kdn_manifest.clone().filter(|_| cfg!(windows)) else { return };
    let mut known = load(app);
    if known.games.get(&game.id) == Some(&build) {
        return;
    }
    let needs = needed_by(Path::new(&game.install_dir));
    let missing: Vec<&str> = crate::runtimes::missing_of(&needs).into_iter().filter(|id| !known.declined.contains_key(*id)).collect();
    crate::logging::info("first-launch", &format!("{}: needs {:?}, to install {missing:?}", game.title, needs));
    if !missing.is_empty() {
        let _ = app.emit("first-launch", Some(Waiting { game_id: game.id.clone(), title: game.title.clone() }));
        let outcome = tauri::async_runtime::block_on(crate::runtimes::install_and_wait(app, &missing, stopped));
        let _ = app.emit("first-launch", None::<Waiting>);
        match outcome {
            // Not reached (no connection): asked again at the next start.
            crate::runtimes::Waited::NotReached => return,
            crate::runtimes::Waited::Finished => {}
        }
        if stopped() {
            return;
        }
        for id in crate::runtimes::missing_of(&needs) {
            known.declined.insert(id.to_string(), crate::downloads::now());
        }
    }
    known.games.insert(game.id.clone(), build);
    save(app, &known);
}

/* ── what a game loads ──────────────────────────────────────── */

/// Folders that hold installers, not the game.
const NOT_THE_GAME: [&str; 6] = ["redist", "_commonredist", "directx", "vcredist", "dotnetfx", "prerequisites"];
/// Programs beside a game that are not the game.
const NOT_A_GAME_EXE: [&str; 6] = ["unins", "setup", "redist", "vcredist", "dxsetup", "dotnet"];
/// Enough of a game to know what it loads; its data files are never opened.
const MOST_FILES: usize = 4000;

/// The runtimes (runtimes.rs ids) the programs in `dir` load and do not bring.
fn needed_by(dir: &Path) -> BTreeSet<&'static str> {
    let skip = |e: &walkdir::DirEntry| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        e.depth() > 0 && e.file_type().is_dir() && NOT_THE_GAME.iter().any(|n| name.contains(n))
    };
    let mut programs = Vec::new();
    let mut brought: HashSet<PathBuf> = HashSet::new();
    let mut exe_dirs: HashSet<PathBuf> = HashSet::new();
    let mut out = BTreeSet::new();
    for e in walkdir::WalkDir::new(dir).max_depth(7).into_iter().filter_entry(|e| !skip(e)).filter_map(Result::ok) {
        let lower = e.file_name().to_string_lossy().to_lowercase();
        let parent = e.path().parent().unwrap_or(dir).to_path_buf();
        if e.file_type().is_dir() {
            // Visual C++ 2005 and 2008 kept beside the game: `Microsoft.VC90.CRT`.
            brought.insert(parent.join(lower));
            continue;
        }
        let exe = lower.ends_with(".exe");
        if lower.ends_with(".runtimeconfig.json") && wants_dotnet8(e.path()) {
            out.insert("dotnet8-desktop");
        }
        if !exe && !lower.ends_with(".dll") {
            continue;
        }
        if exe {
            exe_dirs.insert(parent.clone());
            if NOT_A_GAME_EXE.iter().any(|n| lower.contains(n)) {
                continue;
            }
        }
        brought.insert(parent.join(&lower));
        if programs.len() < MOST_FILES {
            programs.push((e.path().to_path_buf(), parent));
        }
    }
    // Windows looks beside the program and beside the library that asks.
    let has = |from: &Path, name: &str| brought.contains(&from.join(name)) || exe_dirs.iter().any(|d| brought.contains(&d.join(name)));
    for (path, parent) in &programs {
        let Some(image) = std::fs::File::open(path).ok().and_then(|f| Image::read(f).ok()) else { continue };
        for name in &image.imports {
            let Some(id) = runtime_for(name, image.x64) else { continue };
            let private = private_assembly(name).is_some_and(|folder| has(parent, folder));
            if !has(parent, name) && !private {
                out.insert(id);
            }
        }
        if image.dotnet && !has(parent, "microsoft.xna.framework.game.dll") && uses_xna(path) {
            out.insert("xna40");
        }
    }
    out
}

/// The runtime that brings a DLL, for a 64- or 32-bit program. None: Windows
/// has it, or it is the game's own.
fn runtime_for(dll: &str, x64: bool) -> Option<&'static str> {
    let stem = dll.strip_suffix(".dll")?;
    let pick = |a: &'static str, b: &'static str| Some(if x64 { a } else { b });
    let number = |prefix: &str| stem.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok());
    // msvcr120, msvcp120, mfc120u...: the number is the version.
    let visual = ["msvcr", "msvcp", "vcomp", "mfc", "atl"].iter().find_map(|p| stem.strip_prefix(p)).map(|v| v.trim_end_matches('u'));
    match visual {
        Some(v) if v == "140" || v.starts_with("140_") => return pick("vc2015-x64", "vc2015-x86"),
        Some("120") => return pick("vc2013-x64", "vc2013-x86"),
        Some("110") => return pick("vc2012-x64", "vc2012-x86"),
        Some("100") => return pick("vc2010-x64", "vc2010-x86"),
        Some("90") => return pick("vc2008-x64", "vc2008-x86"),
        Some("80") => return pick("vc2005-x64", "vc2005-x86"),
        _ => {}
    }
    if stem.starts_with("vcruntime140") || stem.starts_with("concrt140") {
        return pick("vc2015-x64", "vc2015-x86");
    }
    let directx = ["d3dx9_", "d3dx10_", "d3dx11_", "x3daudio1_", "xapofx1_"].iter().any(|p| stem.starts_with(p))
        || stem == "d3dx10"
        // From 46 on the compiler is part of Windows or brought by the game.
        || number("d3dcompiler_").is_some_and(|n| n <= 43)
        || number("xinput1_").is_some_and(|n| n <= 3)
        || number("xaudio2_").is_some_and(|n| n <= 7);
    directx.then_some("directx")
}

/// The folder a game keeps its own copy of an old Visual C++ in.
fn private_assembly(dll: &str) -> Option<&'static str> {
    Some(match dll {
        "msvcr90.dll" | "msvcp90.dll" => "microsoft.vc90.crt",
        "msvcr80.dll" | "msvcp80.dll" => "microsoft.vc80.crt",
        "mfc90.dll" | "mfc90u.dll" => "microsoft.vc90.mfc",
        "mfc80.dll" | "mfc80u.dll" => "microsoft.vc80.mfc",
        _ => return None,
    })
}

/// A .NET program that refers to XNA's own assembly. The name on its own:
/// MonoGame and FNA games use the same namespaces, but have no assembly
/// called this.
fn uses_xna(path: &Path) -> bool {
    const NAME: &[u8] = b"\0Microsoft.Xna.Framework.Game\0";
    if !std::fs::metadata(path).is_ok_and(|m| m.len() <= 64 << 20) {
        return false;
    }
    std::fs::read(path).is_ok_and(|b| b.windows(NAME.len()).any(|w| w == NAME))
}

/// `Game.runtimeconfig.json` asking for the .NET 8 Desktop Runtime. A game
/// that carries its own .NET has `includedFrameworks` instead.
fn wants_dotnet8(path: &Path) -> bool {
    let Some(json) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return false };
    let options = &json["runtimeOptions"];
    options["frameworks"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(std::iter::once(&options["framework"]))
        .any(|f| f["name"].as_str() == Some("Microsoft.WindowsDesktop.App") && f["version"].as_str().is_some_and(|v| v.starts_with("8.")))
}

/// What a Windows program says about itself, from its headers: only those and
/// the import tables are read, however big the file.
#[derive(Debug)]
struct Image {
    x64: bool,
    dotnet: bool,
    /// The DLLs it loads, at start and later (delay-loaded), lower case.
    imports: Vec<String>,
}

impl Image {
    fn read<F: Read + Seek>(mut f: F) -> std::io::Result<Image> {
        let bad = || std::io::Error::other("not a Windows program");
        let mut head = vec![0u8; 4096];
        let got = read_up_to(&mut f, &mut head)?;
        head.truncate(got);
        let u16_at = |b: &[u8], at: usize| b.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32_at = |b: &[u8], at: usize| b.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if head.get(..2) != Some(b"MZ") {
            return Err(bad());
        }
        let pe = u32_at(&head, 0x3c).ok_or_else(bad)? as usize;
        if pe > 3000 || head.get(pe..pe + 4) != Some(b"PE\0\0") {
            return Err(bad());
        }
        let x64 = match u16_at(&head, pe + 4) {
            Some(0x8664) => true,
            Some(0x14c) => false,
            _ => return Err(bad()),
        };
        let sections = u16_at(&head, pe + 6).ok_or_else(bad)? as usize;
        let optional = pe + 24;
        let table = optional + u16_at(&head, pe + 20).ok_or_else(bad)? as usize;
        // PE32+ has 16 bytes more before its directories.
        let directories = optional + if u16_at(&head, optional) == Some(0x20b) { 112 } else { 96 };
        let count = u32_at(&head, directories - 4).unwrap_or(0) as usize;
        let directory = |n: usize| if n < count { u32_at(&head, directories + n * 8).filter(|&rva| rva != 0) } else { None };
        let map: Vec<(u32, u32, u32)> = (0..sections.min(96))
            .filter_map(|i| {
                let at = table + i * 40;
                let (size, rva, raw_size, raw) = (u32_at(&head, at + 8)?, u32_at(&head, at + 12)?, u32_at(&head, at + 16)?, u32_at(&head, at + 20)?);
                Some((rva, size.max(raw_size), raw))
            })
            .collect();
        let to_file = |rva: u32| map.iter().find(|(start, size, _)| rva >= *start && rva - start < *size).map(|(start, _, raw)| u64::from(rva - start) + u64::from(*raw));
        let mut names = Vec::new();
        // Imports: 20-byte entries, the name's address at 12. Delayed: 32 bytes, at 4.
        for (dir, entry, name_at) in [(directory(1), 20usize, 12usize), (directory(13), 32, 4)] {
            let Some(start) = dir.and_then(to_file) else { continue };
            f.seek(SeekFrom::Start(start))?;
            let mut list = vec![0u8; entry * 512];
            let got = read_up_to(&mut f, &mut list)?;
            names.extend(list[..got].chunks_exact(entry).map_while(|e| u32_at(e, name_at).filter(|&rva| rva != 0)));
        }
        let mut imports = Vec::new();
        for at in names.into_iter().filter_map(to_file) {
            f.seek(SeekFrom::Start(at))?;
            let mut name = [0u8; 128];
            let got = read_up_to(&mut f, &mut name)?;
            let name = name[..got].split(|b| *b == 0).next().unwrap_or_default();
            if let Ok(name) = std::str::from_utf8(name) {
                imports.push(name.to_ascii_lowercase());
            }
        }
        Ok(Image { x64, dotnet: directory(14).is_some(), imports })
    }
}

fn read_up_to<F: Read>(f: &mut F, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match f.read(&mut buf[got..])? {
            0 => break,
            n => got += n,
        }
    }
    Ok(got)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that loads `dlls`: one section, headers and an import table.
    fn program(x64: bool, dlls: &[&str], delayed: &[&str], tail: &[u8]) -> Vec<u8> {
        let mut b = vec![0u8; 0x200];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c] = 0x80;
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let put16 = |b: &mut Vec<u8>, at: usize, v: u16| b[at..at + 2].copy_from_slice(&v.to_le_bytes());
        let put32 = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put16(&mut b, 0x84, if x64 { 0x8664 } else { 0x14c });
        put16(&mut b, 0x86, 1);
        let (optional_size, dirs) = if x64 { (240u16, 112) } else { (224, 96) };
        put16(&mut b, 0x94, optional_size);
        let optional = 0x98;
        put16(&mut b, optional, if x64 { 0x20b } else { 0x10b });
        put32(&mut b, optional + dirs - 4, 16);
        let section = optional + optional_size as usize;
        // The section: at 0x1000 in memory, 0x200 in the file.
        let mut body = vec![0u8; 20 * (dlls.len() + 1) + 32 * (delayed.len() + 1)];
        let delayed_at = 20 * (dlls.len() + 1);
        for (i, (name, at)) in dlls.iter().enumerate().map(|(i, n)| (n, i * 20 + 12)).chain(delayed.iter().enumerate().map(|(i, n)| (n, delayed_at + i * 32 + 4))).enumerate() {
            let _ = i;
            let rva = 0x1000 + body.len() as u32;
            body[at..at + 4].copy_from_slice(&rva.to_le_bytes());
            body.extend_from_slice(name.as_bytes());
            body.push(0);
        }
        body.extend_from_slice(tail);
        put32(&mut b, optional + dirs + 8, 0x1000);
        put32(&mut b, optional + dirs + 13 * 8, 0x1000 + delayed_at as u32);
        if !tail.is_empty() {
            put32(&mut b, optional + dirs + 14 * 8, 0x1000);
        }
        put32(&mut b, section + 8, body.len() as u32);
        put32(&mut b, section + 12, 0x1000);
        put32(&mut b, section + 16, body.len() as u32);
        put32(&mut b, section + 20, 0x200);
        b.extend(body);
        b
    }

    fn put(path: PathBuf, body: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn needs(files: &[(&str, Vec<u8>)]) -> Vec<&'static str> {
        let tmp = tempfile::tempdir().unwrap();
        for (path, body) in files {
            put(tmp.path().join(path), body);
        }
        needed_by(tmp.path()).into_iter().collect()
    }

    #[test]
    fn a_games_runtimes_are_read_from_what_it_loads() {
        assert_eq!(needs(&[("Game.exe", program(true, &["KERNEL32.dll", "VCRUNTIME140_1.dll", "MSVCP140.dll"], &[], b""))]), ["vc2015-x64"]);
        // 32-bit, an old DirectX loaded late, and a library deeper in.
        assert_eq!(
            needs(&[
                ("bin/Game.exe", program(false, &["MSVCR100.dll", "XINPUT1_3.dll"], &["d3dx9_43.dll"], b"")),
                ("bin/plugins/net.dll", program(false, &["msvcr120.dll"], &[], b"")),
            ]),
            ["directx", "vc2010-x86", "vc2013-x86"]
        );
        // What Windows has itself.
        assert!(needs(&[("Game.exe", program(true, &["ucrtbase.dll", "d3dcompiler_47.dll", "XINPUT1_4.dll", "XAudio2_9.dll", "msvcrt.dll", "d3d11.dll"], &[], b""))]).is_empty());
        assert_eq!(needs(&[("Game.exe", program(false, &["msvcr90.dll"], &[], b""))]), ["vc2008-x86"]);
    }

    #[test]
    fn what_the_game_brings_is_not_installed() {
        let exe = || program(true, &["msvcp140.dll", "vcruntime140.dll"], &[], b"");
        assert!(needs(&[("Game.exe", exe()), ("MSVCP140.dll", program(true, &[], &[], b"")), ("vcruntime140.dll", program(true, &[], &[], b""))]).is_empty());
        // Beside the program counts for its plugins too; somewhere else does not.
        assert_eq!(needs(&[("Game.exe", exe()), ("other/msvcp140.dll", vec![]), ("other/vcruntime140.dll", vec![])]), ["vc2015-x64"]);
        assert!(needs(&[("Game.exe", program(false, &["msvcr90.dll"], &[], b"")), ("Microsoft.VC90.CRT/msvcr90.dll", vec![])]).is_empty());
        // The installers shipped with it, and its uninstaller, are not the game.
        assert!(needs(&[("_CommonRedist/vcredist/tool.exe", exe()), ("unins000.exe", exe())]).is_empty());
    }

    #[test]
    fn xna_and_dotnet_games_are_told_from_monogame() {
        let meta = b"\0Microsoft.Xna.Framework\0Microsoft.Xna.Framework.Game\0".as_slice();
        assert_eq!(needs(&[("Terraria.exe", program(false, &["mscoree.dll"], &[], meta))]), ["xna40"]);
        let monogame = b"\0Microsoft.Xna.Framework\0MonoGame.Framework\0".as_slice();
        assert!(needs(&[("Stardew.exe", program(false, &["mscoree.dll"], &[], monogame))]).is_empty());
        let config = |v: &str| format!(r#"{{"runtimeOptions":{{"framework":{{"name":"Microsoft.WindowsDesktop.App","version":"{v}"}}}}}}"#).into_bytes();
        assert_eq!(needs(&[("Game.runtimeconfig.json", config("8.0.0"))]), ["dotnet8-desktop"]);
        assert!(needs(&[("Game.runtimeconfig.json", config("6.0.0"))]).is_empty());
    }

    #[test]
    fn damaged_programs_are_passed_over() {
        let good = program(true, &["msvcp140.dll"], &["d3dx9_43.dll"], b"");
        for cut in [0, 1, 2, 0x3e, 0x90, 0x150, 0x1ff, 0x210] {
            let _ = Image::read(std::io::Cursor::new(&good[..cut]));
        }
        let mut wild = good.clone();
        wild[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Image::read(std::io::Cursor::new(wild)).is_err());
        // Any four bytes of the headers changed to nonsense: refused or empty, never a crash.
        for at in 0x80..0x1fc {
            let mut b = good.clone();
            b[at..at + 4].fill(0xff);
            let _ = Image::read(std::io::Cursor::new(b));
        }
    }

    /// Every id this can answer is a runtime runtimes.rs installs.
    #[test]
    fn every_answer_is_a_runtime_that_can_be_installed() {
        for dll in ["msvcr140.dll", "msvcr120.dll", "msvcr110.dll", "msvcr100.dll", "msvcr90.dll", "msvcr80.dll", "d3dx9_43.dll", "vcruntime140.dll"] {
            for x64 in [true, false] {
                let id = runtime_for(dll, x64).unwrap();
                assert!(crate::runtimes::known(id), "{id}");
            }
        }
        assert!(crate::runtimes::known("xna40") && crate::runtimes::known("dotnet8-desktop"));
    }

    /// Real programs on this PC: `FIRST_LAUNCH_DIR=<a game's folder> cargo test --lib first_launch -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn a_real_game() {
        let Some(dir) = std::env::var_os("FIRST_LAUNCH_DIR") else { return };
        for dir in std::env::split_paths(&dir) {
            let started = std::time::Instant::now();
            let needs = needed_by(&dir);
            println!("{}: {needs:?} in {} ms", dir.display(), started.elapsed().as_millis());
        }
    }
}
