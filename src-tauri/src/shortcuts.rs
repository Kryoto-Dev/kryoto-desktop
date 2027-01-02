//! A game on the desktop: the right-click menu's Create desktop shortcut, and
//! the one made after a first install when Settings > Downloads says so.
//!
//! The shortcut starts Kryoto with `kryoto://library/<id>` (Kryoto Desktop
//! Preview: `kryoto-preview://`, links.rs) rather than the game's own exe, so
//! everything Play does still happens: play time, cloud saves, the in-game
//! name, Proton.
//!
//! It always shows the game's icon, never the app's (the owner, 2026-12-06:
//! "shortcuts use the icons from the app not from the game"):
//!
//! - Windows: a `.url` file on the desktop. Its `IconFile` is the exe Play
//!   starts when that has an icon of its own, else an `.ico` made here from the
//!   game's art (its icon, else its cover) and kept in the app's data folder.
//!   A `.url` is read in the system's code page, so a path with anything but
//!   ASCII in it goes in by its short (8.3) name. Without an `IconFile`,
//!   Windows draws the link handler's icon: the app's. That is what happened
//!   when the shortcut was made before the game's exe was known (an install
//!   whose exe Kryoto could not tell, picked later in Properties), for a
//!   launcher with no icon or a `.bat`, and for a game folder with an accented
//!   name.
//! - Linux: a `.desktop` entry on the desktop and one in the applications menu,
//!   starting this app directly (`xdg-open` fails on some desktops, see
//!   linux_open.rs), with the game's own picture as its icon.
//!
//! A shortcut of ours is written again when what it shows changes: the exe is
//! picked or changes, the art arrives or the player sets their own
//! (`refresh`, from library.rs `update`), and once at start for shortcuts made
//! by earlier versions (`refresh_all`). Only files that carry the game's link
//! are ever replaced or removed.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, Runtime};

use crate::library::LibraryGame;

fn link_to(game: &LibraryGame) -> String {
    crate::links::library_link(&game.id)
}

/// A title as a file name on every system this runs on.
pub(crate) fn file_stem(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c })
        .take(80)
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_matches(['.', ' ']);
    if s.is_empty() { "Game".to_string() } else { s.to_string() }
}

/// The link is the whole value at the end of its line (`URL=<link>`, or
/// `Exec="<app>" <link>`), so `.../hades` is not `.../hades-2`.
fn is_ours(path: &Path, link: &str) -> bool {
    std::fs::read(path).is_ok_and(|bytes| {
        String::from_utf8_lossy(&bytes).lines().any(|l| {
            l.trim_end().strip_suffix(link).is_some_and(|rest| rest.ends_with('=') || rest.ends_with(char::is_whitespace))
        })
    })
}

/// Where to write: the title, or the title and the id when that name is
/// already something else of the player's.
fn free_path(dir: &Path, stem: &str, id: &str, extension: &str, link: &str) -> PathBuf {
    let plain = dir.join(format!("{stem}.{extension}"));
    if !plain.exists() || is_ours(&plain, link) {
        return plain;
    }
    dir.join(format!("{stem} ({id}).{extension}"))
}

fn desktop_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("KRYOTO_DEV_DESKTOP_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let found = app.path().desktop_dir().ok();
    // Linux names it in user-dirs.dirs, which not every desktop has.
    #[cfg(not(windows))]
    let found = found.or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join("Desktop")));
    found.filter(|d| d.is_dir())
}

/// The text of a Windows Internet Shortcut. `icon` is the `IconFile` as
/// written, ASCII only (`ascii_path`); anything else is left out.
#[cfg_attr(not(windows), allow(dead_code))]
fn url_file(link: &str, icon: Option<&str>) -> String {
    let mut text = format!("[InternetShortcut]\r\nURL={link}\r\n");
    if let Some(icon) = icon.filter(|p| p.is_ascii() && !p.is_empty()) {
        text.push_str(&format!("IconIndex=0\r\nIconFile={icon}\r\n"));
    }
    text
}

/// The text of a Linux desktop entry. `Exec` is quoted as the specification
/// asks, and a `%` in a path doubled so it is not read as a field code.
#[cfg_attr(windows, allow(dead_code))]
fn desktop_entry(title: &str, app: &Path, link: &str, icon: Option<&Path>) -> String {
    let name: String = title.chars().filter(|c| !c.is_control()).collect();
    let mut exec = String::new();
    for c in app.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' => exec.extend(['\\', c]),
            '\\' => exec.push_str("\\\\\\\\"),
            '%' => exec.push_str("%%"),
            c => exec.push(c),
        }
    }
    let icon = icon.map_or_else(|| "kryoto-desktop".to_string(), |p| p.to_string_lossy().into_owned());
    format!(
        "[Desktop Entry]\nType=Application\nName={name}\nComment=Start in Kryoto Desktop\nExec=\"{exec}\" {link}\nIcon={icon}\nTerminal=false\nCategories=Game;\n"
    )
}

/// The program Play starts: the picked Steam entry's, else the game's own.
/// None while it is not known yet or not on the disk.
#[cfg_attr(not(windows), allow(dead_code))]
fn play_target(game: &LibraryGame) -> Option<PathBuf> {
    let picked = game.preferred_entry.and_then(|i| game.entries.get(i)).map(|e| e.executable.as_str()).filter(|e| !e.trim().is_empty());
    let rel = picked.unwrap_or(&game.executable);
    if rel.trim().is_empty() || crate::launch::is_url_scheme(rel) || game.install_dir.is_empty() {
        return None;
    }
    let path = crate::launch::inside(Path::new(&game.install_dir), rel).ok()?;
    path.is_file().then_some(path)
}

/// The game's pictures that can stand for its icon, best first. Windows: its
/// square icon before its cover; Linux draws the cover, as before.
fn art_sources(game: &LibraryGame) -> Vec<&str> {
    let order = if cfg!(windows) {
        [&game.custom_icon, &game.icon, &game.custom_cover, &game.cover]
    } else {
        [&game.custom_icon, &game.custom_cover, &game.cover, &game.icon]
    };
    order.into_iter().filter_map(|s| s.as_deref()).filter(|s| !s.trim().is_empty()).collect()
}

/// What a shortcut shows, as one number: when it changes, the shortcut is
/// written again (library.rs `update`).
pub fn look(game: &LibraryGame) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let picked = game.preferred_entry.and_then(|i| game.entries.get(i)).map(|e| e.executable.as_str());
    (&game.install_dir, &game.executable, picked, &game.custom_icon, &game.icon, &game.custom_cover, &game.cover).hash(&mut h);
    h.finish()
}

/// Where the pictures made for shortcuts are kept.
fn icons_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let dir = app.path().app_data_dir().ok()?.join("shortcut-icons");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// A short name for a file of this game's, safe in any path.
fn id_stem(game: &LibraryGame) -> String {
    file_stem(&game.id)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn short_hash(text: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    format!("{:08x}", h.finish() as u32)
}

/* ── Windows ───────────────────────────────────────────────────────── */

#[cfg(windows)]
fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// The path as a `.url` can carry it: as it is when ASCII, else its short
/// (8.3) name when the drive keeps those. None when neither.
#[cfg(windows)]
fn ascii_path(p: &Path) -> Option<String> {
    if let Some(s) = p.to_str().filter(|s| s.is_ascii()) {
        return Some(s.to_string());
    }
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let long = wide(p);
    let mut buf = vec![0u16; 1024];
    // SAFETY: a NUL-terminated path and a buffer of the length given.
    let n = unsafe { GetShortPathNameW(long.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    String::from_utf16(&buf[..n]).ok().filter(|s| s.is_ascii())
}

/// The file carries an icon of its own (an exe's resources; a `.bat` or a
/// launcher without one does not).
#[cfg(windows)]
fn has_icon(p: &Path) -> bool {
    use windows_sys::Win32::UI::Shell::ExtractIconExW;
    let path = wide(p);
    // SAFETY: a NUL-terminated path; index -1 with no outputs only counts.
    unsafe { ExtractIconExW(path.as_ptr(), -1, std::ptr::null_mut(), std::ptr::null_mut(), 0) > 0 }
}

/// Tell Explorer the shortcut changed, so it draws the new icon now.
#[cfg(windows)]
fn notify_changed(p: &Path) {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_UPDATEITEM, SHCNF_PATHW};
    let path = wide(p);
    // SAFETY: a NUL-terminated path, read during the call.
    unsafe { SHChangeNotify(SHCNE_UPDATEITEM as i32, SHCNF_PATHW, path.as_ptr().cast(), std::ptr::null()) };
}

/// An `.ico` of the game's art, made once per picture (the name carries the
/// picture's address, so Explorer's icon cache never shows an older one).
#[cfg(windows)]
async fn art_icon<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Option<PathBuf> {
    let dir = icons_dir(app)?;
    let stem = id_stem(game);
    for source in art_sources(game) {
        let file = dir.join(format!("{stem}-{}.ico", short_hash(source)));
        if file.is_file() {
            return Some(file);
        }
        let Some(bytes) = crate::art::bytes_of(app, source).await else { continue };
        let Ok(Ok(ico)) = tauri::async_runtime::spawn_blocking(move || ico::from_image(&bytes)).await else { continue };
        if std::fs::write(&file, ico).is_err() {
            continue;
        }
        // The game's older pictures go: one icon per game.
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with(&format!("{stem}-")) && name.ends_with(".ico") && e.path() != file {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        return Some(file);
    }
    None
}

/// The `IconFile` for this game's shortcut: its exe's own icon, else one made
/// from its art. None only when neither is there (no exe yet, art not
/// reachable): the next `refresh` tries again.
#[cfg(windows)]
async fn icon_for<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Option<String> {
    if let Some(path) = play_target(game).filter(|p| has_icon(p)).and_then(|p| ascii_path(&p)) {
        return Some(path);
    }
    art_icon(app, game).await.and_then(|p| ascii_path(&p))
}

/// Write the file when its text differs; true when it was written.
fn write_if_changed(file: &Path, text: &str) -> Result<bool, String> {
    if std::fs::read(file).is_ok_and(|b| b == text.as_bytes()) {
        return Ok(false);
    }
    std::fs::write(file, text).map_err(|e| format!("Could not write the shortcut: {e}"))?;
    Ok(true)
}

#[cfg(windows)]
async fn create<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Result<&'static str, String> {
    let dir = desktop_dir(app).ok_or("Could not find your desktop folder.")?;
    let link = link_to(game);
    let icon = icon_for(app, game).await;
    let file = free_path(&dir, &file_stem(&game.title), &game.id, "url", &link);
    if write_if_changed(&file, &url_file(&link, icon.as_deref()))? {
        notify_changed(&file);
    }
    Ok("desktop")
}

#[cfg(windows)]
async fn rewrite<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, files: &[PathBuf]) -> usize {
    let text = url_file(&link_to(game), icon_for(app, game).await.as_deref());
    let mut written = 0;
    for f in files.iter().filter(|f| f.extension().is_some_and(|e| e == "url")) {
        if write_if_changed(f, &text).unwrap_or(false) {
            notify_changed(f);
            written += 1;
        }
    }
    written
}

/* ── Linux ─────────────────────────────────────────────────────────── */

/// The applications menu's folder, for this user.
#[cfg(not(windows))]
fn menu_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share/applications"))
}

#[cfg(not(windows))]
fn menu_entry(game: &LibraryGame) -> Option<PathBuf> {
    Some(menu_dir()?.join(format!("kryoto-game-{}.desktop", game.id)))
}

/// The game's picture, as a file a desktop entry can name, with the extension
/// its bytes are (a WebP named .jpg draws nothing; AVIF/unknown bytes are
/// skipped rather than mislabelled as .jpg).
#[cfg(not(windows))]
async fn icon_file<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Option<PathBuf> {
    let dir = icons_dir(app)?;
    for source in art_sources(game) {
        let Some(bytes) = crate::art::bytes_of(app, source).await else { continue };
        let extension = match crate::managed_art::mime(&bytes) {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "image/svg+xml" => "svg",
            _ => continue,
        };
        for other in ["png", "jpg", "webp", "gif", "svg"].iter().filter(|e| **e != extension) {
            let _ = std::fs::remove_file(dir.join(format!("{}.{other}", game.id)));
        }
        let file = dir.join(format!("{}.{extension}", game.id));
        if std::fs::read(&file).ok().as_deref() != Some(bytes.as_slice()) {
            std::fs::write(&file, &bytes).ok()?;
        }
        return Some(file);
    }
    None
}

#[cfg(not(windows))]
async fn entry_text<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Result<String, String> {
    let exe = crate::links::this_app()?;
    let icon = icon_file(app, game).await;
    Ok(desktop_entry(&game.title, &exe, &link_to(game), icon.as_deref()))
}

#[cfg(not(windows))]
async fn create<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Result<&'static str, String> {
    use std::os::unix::fs::PermissionsExt;
    let link = link_to(game);
    let text = entry_text(app, game).await?;
    let menu = menu_entry(game).ok_or("No home folder.")?;
    if let Some(dir) = menu.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not write the shortcut: {e}"))?;
    }
    write_if_changed(&menu, &text)?;
    let Some(dir) = desktop_dir(app) else { return Ok("menu") };
    let file = free_path(&dir, &file_stem(&game.title), &game.id, "desktop", &link);
    write_if_changed(&file, &text)?;
    // A desktop entry on the desktop only opens when it is executable, and on
    // GNOME when it is also marked trusted.
    let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755));
    trust(&file);
    Ok("desktop")
}

#[cfg(not(windows))]
fn trust(file: &Path) {
    #[cfg(not(target_os = "macos"))]
    {
        let mut gio = std::process::Command::new("gio");
        crate::linux_open::clean(&mut gio);
        let _ = gio.arg("set").arg(file).args(["metadata::trusted", "true"]).output();
    }
}

#[cfg(not(windows))]
async fn rewrite<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame, files: &[PathBuf]) -> usize {
    let Ok(text) = entry_text(app, game).await else { return 0 };
    let mut written = 0;
    for f in files.iter().filter(|f| f.extension().is_some_and(|e| e == "desktop")) {
        if write_if_changed(f, &text).unwrap_or(false) {
            // Rewriting drops GNOME's trust mark on the desktop's copy.
            if menu_entry(game).as_deref() != Some(f.as_path()) {
                trust(f);
            }
            written += 1;
        }
    }
    written
}

/* ── both ──────────────────────────────────────────────────────────── */

/// Make the shortcut. Answers where it went: `desktop`, or `menu` on a Linux
/// desktop with no desktop folder.
#[tauri::command]
pub async fn game_shortcut(app: AppHandle, id: String) -> Result<String, String> {
    let game = crate::library::load(&app)?.iter().find(|g| g.id == id).cloned().ok_or("That game is no longer in the library.")?;
    if crate::links::parse(&link_to(&game)).is_none_or(|l| l.slug != game.id) {
        return Err("This game cannot have a shortcut.".into());
    }
    let place = create(&app, &game).await?;
    crate::logging::info("shortcuts", &format!("{}: shortcut made ({place})", game.title));
    Ok(place.to_string())
}

/// This game's shortcuts of ours that are there now: on the desktop, and on
/// Linux in the applications menu. One made by hand, or an earlier install's.
fn ours<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> Vec<PathBuf> {
    let link = link_to(game);
    let stem = file_stem(&game.title);
    let mut files = Vec::new();
    if let Some(dir) = desktop_dir(app) {
        for extension in ["url", "desktop"] {
            files.push(dir.join(format!("{stem}.{extension}")));
            files.push(dir.join(format!("{stem} ({}).{extension}", game.id)));
        }
    }
    #[cfg(not(windows))]
    files.extend(menu_entry(game));
    files.retain(|f| is_ours(f, &link));
    files
}

/// Whether this game already has a shortcut of ours.
pub fn exists<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) -> bool {
    !ours(app, game).is_empty()
}

/// A game was installed for the first time (Suggestion #129): its shortcut,
/// when Settings > Downloads says so and it has none yet. Never a second one.
pub fn after_install<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) {
    if !crate::settings::load(app).auto_shortcut || exists(app, game) || crate::links::parse(&link_to(game)).is_none_or(|l| l.slug != game.id) {
        return;
    }
    let (app, game) = (app.clone(), game.clone());
    tauri::async_runtime::spawn(async move {
        match create(&app, &game).await {
            Ok(place) => crate::logging::info("shortcuts", &format!("{}: shortcut made after the install ({place})", game.title)),
            Err(e) => crate::logging::warn("shortcuts", &format!("{}: no shortcut after the install: {e}", game.title)),
        }
    });
}

/// What the game's shortcut shows changed (its exe, its art): write its
/// shortcuts of ours again. Nothing when it has none.
pub fn refresh<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) {
    let files = ours(app, game);
    if files.is_empty() {
        return;
    }
    let (app, game) = (app.clone(), game.clone());
    tauri::async_runtime::spawn(async move {
        let n = rewrite(&app, &game, &files).await;
        if n > 0 {
            crate::logging::info("shortcuts", &format!("{}: shortcut shows the game's icon again ({n} file(s))", game.title));
        }
    });
}

/// Once at start: shortcuts made by an earlier version, which may show the
/// app's icon, show the game's.
pub fn refresh_all<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(games) = crate::library::load(&app) else { return };
        for game in games.iter() {
            let files = ours(&app, game);
            if !files.is_empty() {
                let n = rewrite(&app, game, &files).await;
                if n > 0 {
                    crate::logging::info("shortcuts", &format!("{}: shortcut updated to the game's icon ({n} file(s))", game.title));
                }
            }
        }
    });
}

/// The game left the library: its shortcuts would only say so.
pub fn remove<R: Runtime>(app: &AppHandle<R>, game: &LibraryGame) {
    for file in ours(app, game) {
        let _ = std::fs::remove_file(file);
    }
    if let Some(dir) = icons_dir(app) {
        let stem = id_stem(game);
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let mine = name.starts_with(&format!("{stem}-")) && name.ends_with(".ico")
                    || ["png", "jpg", "webp", "gif", "svg"].iter().any(|x| name == format!("{}.{x}", game.id));
                if mine {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
}

/* ── the .ico ──────────────────────────────────────────────────────── */

/// Square BGRA pictures (top row first), each `size` by `size`, as one `.ico`
/// with 32-bit entries. Pure, for the tests.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn ico_bytes(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut bodies: Vec<Vec<u8>> = Vec::new();
    for (size, bgra) in images {
        let s = *size as usize;
        let mask_row = s.div_ceil(32) * 4;
        let mut body = Vec::with_capacity(40 + s * s * 4 + mask_row * s);
        for v in [40u32, *size, size * 2] {
            body.extend_from_slice(&v.to_le_bytes());
        }
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&32u16.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&((s * s * 4 + mask_row * s) as u32).to_le_bytes());
        body.extend_from_slice(&[0u8; 16]);
        // Rows bottom up, as a bitmap keeps them; the mask is all clear (the alpha says it).
        for row in (0..s).rev() {
            body.extend_from_slice(&bgra[row * s * 4..(row + 1) * s * 4]);
        }
        body.extend(std::iter::repeat_n(0u8, mask_row * s));
        bodies.push(body);
    }
    let mut offset = 6 + 16 * images.len();
    for ((size, _), body) in images.iter().zip(&bodies) {
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += body.len();
    }
    for body in bodies {
        out.extend_from_slice(&body);
    }
    out
}

/// Fit `w` by `h` inside a `size` square, keeping its shape: the scaled size
/// and where it starts.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn fit(w: u32, h: u32, size: u32) -> (u32, u32, u32, u32) {
    let (w, h) = (w.max(1), h.max(1));
    let (sw, sh) = if w >= h { (size, (h * size / w).max(1)) } else { ((w * size / h).max(1), size) };
    (sw, sh, (size - sw) / 2, (size - sh) / 2)
}

#[cfg(windows)]
mod ico {
    use windows::core::Result;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

    /// The sizes Explorer picks from: large icons, the desktop, lists, menus.
    const SIZES: [u32; 4] = [256, 48, 32, 16];

    /// Any picture Windows can read (JPEG, PNG, WebP, GIF), as an `.ico`.
    pub fn from_image(bytes: &[u8]) -> std::result::Result<Vec<u8>, String> {
        // SAFETY: COM on this (blocking-pool) thread, undone if this call did it.
        let inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let out = convert(bytes).map_err(|e| e.message().to_string());
        if inited {
            // SAFETY: pairs the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
        out
    }

    fn convert(bytes: &[u8]) -> Result<Vec<u8>> {
        // SAFETY: WIC calls on interfaces this function holds; the stream reads
        // `bytes`, which outlives every use of it here.
        unsafe {
            let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let frame = decoder.GetFrame(0)?;
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let (mut w, mut h) = (0u32, 0u32);
            frame.GetSize(&mut w, &mut h)?;
            let mut images = Vec::new();
            for size in SIZES {
                let (sw, sh, x, y) = super::fit(w, h, size);
                let scaler = factory.CreateBitmapScaler()?;
                scaler.Initialize(&converter, sw, sh, WICBitmapInterpolationModeFant)?;
                let mut part = vec![0u8; (sw * sh * 4) as usize];
                scaler.CopyPixels(std::ptr::null(), sw * 4, &mut part)?;
                let s = size as usize;
                let mut square = vec![0u8; s * s * 4];
                for row in 0..sh as usize {
                    let to = ((y as usize + row) * s + x as usize) * 4;
                    square[to..to + sw as usize * 4].copy_from_slice(&part[row * sw as usize * 4..(row + 1) * sw as usize * 4]);
                }
                images.push((size, square));
            }
            Ok(super::ico_bytes(&images))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_becomes_a_file_name() {
        assert_eq!(file_stem("Hades II"), "Hades II");
        assert_eq!(file_stem("S.T.A.L.K.E.R.: Shadow of Chernobyl?"), "S.T.A.L.K.E.R. Shadow of Chernobyl");
        assert_eq!(file_stem("A/B\\C\n..."), "A B C");
        assert_eq!(file_stem("???"), "Game");
        assert_eq!(file_stem(&"x".repeat(200)).len(), 80);
    }

    #[test]
    fn a_url_file_leaves_out_what_it_cannot_carry() {
        let plain = url_file("kryoto://library/hades", Some(r"C:\Games\Hades\Hades.exe"));
        assert_eq!(plain, "[InternetShortcut]\r\nURL=kryoto://library/hades\r\nIconIndex=0\r\nIconFile=C:\\Games\\Hades\\Hades.exe\r\n");
        let unicode = url_file("kryoto://library/hades", Some(r"C:\Spiele\Müller\Hades.exe"));
        assert_eq!(unicode, "[InternetShortcut]\r\nURL=kryoto://library/hades\r\n");
    }

    #[test]
    fn a_desktop_entry_quotes_its_program() {
        let entry = desktop_entry("Hades\nII", Path::new("/home/a b/100%/$Kryoto.AppImage"), "kryoto://library/hades", None);
        assert!(entry.contains("Name=HadesII\n"));
        assert!(entry.contains("Exec=\"/home/a b/100%%/\\$Kryoto.AppImage\" kryoto://library/hades\n"));
        assert!(entry.contains("Icon=kryoto-desktop\n"));
    }

    #[test]
    fn someone_elses_file_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("kryoto-shortcuts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let link = "kryoto://library/hades";
        assert_eq!(free_path(&dir, "Hades", "hades", "url", link), dir.join("Hades.url"));
        std::fs::write(dir.join("Hades.url"), "[InternetShortcut]\r\nURL=https://example.com\r\n").unwrap();
        assert_eq!(free_path(&dir, "Hades", "hades", "url", link), dir.join("Hades (hades).url"));
        std::fs::write(dir.join("Hades.url"), url_file(link, None)).unwrap();
        assert_eq!(free_path(&dir, "Hades", "hades", "url", link), dir.join("Hades.url"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_whose_id_starts_another_s_leaves_its_shortcut_alone() {
        let dir = std::env::temp_dir().join(format!("kryoto-shortcuts-prefix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (link, other) = ("kryoto://library/hades", "kryoto://library/hades-2");
        std::fs::write(dir.join("Hades.url"), url_file(other, None)).unwrap();
        assert!(!is_ours(&dir.join("Hades.url"), link));
        assert!(is_ours(&dir.join("Hades.url"), other));
        assert_eq!(free_path(&dir, "Hades", "hades", "url", link), dir.join("Hades (hades).url"));
        std::fs::write(dir.join("Hades.desktop"), desktop_entry("Hades", Path::new("/opt/k"), other, None)).unwrap();
        assert!(!is_ours(&dir.join("Hades.desktop"), link));
        assert!(is_ours(&dir.join("Hades.desktop"), other));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn game(dir: &Path) -> LibraryGame {
        let mut g: LibraryGame = serde_json::from_value(serde_json::json!({"id": "hades", "title": "Hades"})).unwrap();
        g.install_dir = dir.to_string_lossy().into_owned();
        g
    }

    #[test]
    fn the_shortcut_follows_the_exe_play_starts() {
        let dir = std::env::temp_dir().join(format!("kryoto-shortcuts-exe-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("Hades.exe"), b"MZ").unwrap();
        std::fs::write(dir.join("bin").join("Hades64.exe"), b"MZ").unwrap();
        let mut g = game(&dir);
        // Not known yet: the install could not tell (an installer, several exes).
        assert_eq!(play_target(&g), None);
        let before = look(&g);
        g.executable = "Hades.exe".into();
        assert_eq!(play_target(&g), Some(dir.join("Hades.exe")));
        assert_ne!(look(&g), before, "picking the exe writes the shortcut again");
        g.entries = vec![serde_json::from_value(serde_json::json!({"executable": "bin\\Hades64.exe"})).unwrap()];
        g.preferred_entry = Some(0);
        assert_eq!(play_target(&g), Some(dir.join("bin").join("Hades64.exe")));
        g.executable = "link2ea://launchgame/1".into();
        g.preferred_entry = None;
        assert_eq!(play_target(&g), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_icon_comes_from_the_games_own_art_first() {
        let mut g = game(Path::new("C:/g"));
        g.cover = Some("https://x/cover.jpg".into());
        g.icon = Some("https://x/icon.jpg".into());
        g.custom_cover = Some("kryoto-art://mine.png".into());
        let order = art_sources(&g);
        if cfg!(windows) {
            assert_eq!(order, ["https://x/icon.jpg", "kryoto-art://mine.png", "https://x/cover.jpg"]);
        } else {
            assert_eq!(order, ["kryoto-art://mine.png", "https://x/cover.jpg", "https://x/icon.jpg"]);
        }
        let before = look(&g);
        g.custom_icon = Some("kryoto-art://own.png".into());
        assert_eq!(art_sources(&g)[0], "kryoto-art://own.png");
        assert_ne!(look(&g), before);
    }

    #[test]
    fn an_ico_holds_each_size_whole() {
        let red = |s: u32| (s, [0u8, 0, 255, 255].repeat((s * s) as usize));
        let bytes = ico_bytes(&[red(256), red(16)]);
        assert_eq!(&bytes[..6], &[0, 0, 1, 0, 2, 0]);
        // 256 is written as 0 in the directory.
        assert_eq!(bytes[6], 0);
        assert_eq!(bytes[22], 16);
        let size0 = u32::from_le_bytes(bytes[14..18].try_into().unwrap()) as usize;
        let off0 = u32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize;
        assert_eq!(off0, 6 + 32);
        assert_eq!(size0, 40 + 256 * 256 * 4 + 256 * 32);
        let off1 = u32::from_le_bytes(bytes[34..38].try_into().unwrap()) as usize;
        assert_eq!(off1, off0 + size0);
        assert_eq!(bytes.len(), off1 + 40 + 16 * 16 * 4 + 16 * 4);
        // The header says twice the height (picture and mask) and 32 bits.
        assert_eq!(u32::from_le_bytes(bytes[off0 + 8..off0 + 12].try_into().unwrap()), 512);
        assert_eq!(u16::from_le_bytes(bytes[off0 + 14..off0 + 16].try_into().unwrap()), 32);
    }

    #[test]
    fn a_cover_fits_the_square_without_stretching() {
        assert_eq!(fit(600, 900, 48), (32, 48, 8, 0));
        assert_eq!(fit(32, 32, 256), (256, 256, 0, 0));
        assert_eq!(fit(460, 215, 16), (16, 7, 0, 4));
    }

    #[cfg(windows)]
    #[test]
    fn a_picture_becomes_an_ico_windows_reads() {
        // Any real picture: WIC decodes it and the result has all four sizes.
        let png = include_bytes!("../icons/32x32.png");
        let ico = ico::from_image(png).unwrap();
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 4, 0]);
        let dir = std::env::temp_dir().join(format!("kryoto-shortcuts-ico-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("game.ico");
        std::fs::write(&file, &ico).unwrap();
        assert!(has_icon(&file), "Windows reads the .ico it made");
        assert!(!has_icon(&dir.join("missing.exe")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// KB-0430, on real files in a desktop folder of the test's own (Tauri's
    /// mock app, no window): a shortcut an earlier version made with the app's
    /// icon shows the game's exe icon once refreshed, and a game whose exe has
    /// no icon gets an .ico made from its art that Windows can read.
    #[cfg(windows)]
    #[test]
    fn shortcuts_on_the_desktop_show_the_games_icon() {
        use sha2::Digest;
        let app = tauri::test::mock_app();
        let data = app.path().app_data_dir().unwrap();
        assert!(!data.to_string_lossy().contains("to.kryo.desktop"), "never the real app's data: {}", data.display());
        let root = std::env::temp_dir().join(format!("kryoto-shortcuts-desktop-{}", std::process::id()));
        let desktop = root.join("Desktop");
        std::fs::create_dir_all(&desktop).unwrap();
        std::env::set_var("KRYOTO_DEV_DESKTOP_DIR", &desktop);
        let app_exe = std::env::current_exe().unwrap();

        // An exe with an icon of its own: the old shortcut named the app's.
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let mut with_icon: LibraryGame = serde_json::from_value(serde_json::json!({"id": "kb-shortcut-exe", "title": "KB Shortcut Exe"})).unwrap();
        with_icon.install_dir = windows.clone();
        with_icon.executable = "explorer.exe".into();
        let old = desktop.join("KB Shortcut Exe.url");
        std::fs::write(&old, url_file(&link_to(&with_icon), Some(app_exe.to_str().unwrap()))).unwrap();
        let files = ours(app.handle(), &with_icon);
        assert_eq!(files, std::slice::from_ref(&old));
        assert_eq!(tauri::async_runtime::block_on(rewrite(app.handle(), &with_icon, &files)), 1);
        let text = std::fs::read_to_string(&old).unwrap();
        let want = Path::new(&windows).join("explorer.exe");
        assert!(text.contains(&format!("IconFile={}\r\n", want.display())), "{text}");
        // Written once: the next start leaves it as it is.
        assert_eq!(tauri::async_runtime::block_on(rewrite(app.handle(), &with_icon, &files)), 0);

        // An exe without one: an .ico of the game's own art.
        let game_dir = root.join("Game");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(game_dir.join("game.exe"), b"MZ").unwrap();
        let png = include_bytes!("../icons/32x32.png");
        let key: String = sha2::Sha256::digest(png).iter().map(|b| format!("{b:02x}")).collect();
        let art = crate::managed_art::store(&data.join("custom-art"), png, &key).unwrap();
        let mut no_icon: LibraryGame = serde_json::from_value(serde_json::json!({"id": "kb-shortcut-art", "title": "KB Shortcut Art"})).unwrap();
        no_icon.install_dir = game_dir.to_string_lossy().into_owned();
        no_icon.executable = "game.exe".into();
        no_icon.custom_icon = Some(art);
        assert_eq!(tauri::async_runtime::block_on(create(app.handle(), &no_icon)), Ok("desktop"));
        let text = std::fs::read_to_string(desktop.join("KB Shortcut Art.url")).unwrap();
        let ico = text.lines().find_map(|l| l.strip_prefix("IconFile=")).expect("an icon").to_string();
        assert!(ico.ends_with(".ico") && ico.contains("shortcut-icons"), "{text}");
        assert!(has_icon(Path::new(&ico)), "Windows reads the shortcut's .ico");

        remove(app.handle(), &with_icon);
        remove(app.handle(), &no_icon);
        assert!(!old.exists() && !Path::new(&ico).exists());
        let _ = std::fs::remove_file(data.join("custom-art").join(&key));
        std::env::remove_var("KRYOTO_DEV_DESKTOP_DIR");
        let _ = std::fs::remove_dir_all(&root);
    }
}
