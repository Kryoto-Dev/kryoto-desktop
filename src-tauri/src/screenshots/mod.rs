//! Screenshots of games started from Kryoto, kept per game on this PC.
//!
//! While a game Kryoto started is running (and only then), a key the player
//! picks (F12 unless they change it, Settings > Running games) takes a picture
//! of the game's window when that window is in front, and saves it in the
//! game's own folder under the screenshots folder:
//! `<library folder>\Screenshots\<game>\<game> 2026-11-29 14-03-22.png`.
//! The game's page in the Library shows them, newest first, and the Library
//! has one Screenshots page for every game.
//!
//! - **Capture** (Windows, `windows.rs`): the foreground window of the game's
//!   process tree, through the same safe copy as a community update's
//!   playtest (kryoto_repair `window_capture`: the window's own drawing, else
//!   the screen while it is in front and uncovered), cropped to its client
//!   area; else the monitor it is on. A black frame (a game in exclusive full
//!   screen, which only it can draw) is never saved: the player is told once.
//!   Nothing is injected into the game and nothing is drawn over it.
//! - **The key** (`windows.rs`): a low-level keyboard hook, installed when the
//!   first Kryoto-started game starts and removed when the last one ends. It
//!   takes the key from the game only when it takes the picture.
//! - **Linux**: not yet. X11 and Wayland need different capture paths, and
//!   Wayland asks through a portal each time; Settings says so.
//! - **On the account** (`cloud.rs`, a supporter perk): pictures taken once
//!   the perk is seen here also go to the player's kryo.to account, and the
//!   ones from their other PCs show on the Screenshots page. For everyone
//!   else nothing here is sent anywhere. ([`Shot`] is also the seam a "share
//!   to the game's page" would start from.)
//!
//! Each game's folder name is kept in `screenshot-folders.json`, so renaming a
//! game does not lose its pictures. Uninstalling leaves the folder, unless the
//! player ticks "Also delete its screenshots", which moves it to the Recycle
//! Bin (`screenshots_forget_game`).

// Taking and saving pictures is Windows only for now; listing, showing and
// deleting them are the same everywhere.
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod windows;
pub(crate) mod cloud;
#[cfg(windows)]
pub use windows::game_window_in_front;

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, Runtime};

/// The prefix of a screenshot's address in the `kimg` scheme (art.rs).
pub const SERVE_PREFIX: &str = "kryoto-shot://";
const FOLDERS_FILE: &str = "screenshot-folders.json";
const THUMB_WIDTH: u32 = 480;

/* ── settings ──────────────────────────────────────────────────────── */

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShotSettings {
    /// The key, as `parse_key` reads it: `F12`, `Ctrl+Shift+S`, `PrintScreen`.
    pub key: String,
    /// `png` or `jpeg`.
    pub format: String,
    /// Where the per-game folders go. Empty: `Screenshots` in the library folder.
    pub dir: String,
}

impl Default for ShotSettings {
    fn default() -> Self {
        Self { key: "F12".into(), format: "png".into(), dir: String::new() }
    }
}

impl ShotSettings {
    /// What a saved page may hold: a key that is not one, or one that is a
    /// game's own (Alt+F4), goes back to what it was.
    pub fn clean(&mut self, before: &ShotSettings) {
        if parse_key(&self.key).is_err() {
            self.key = if parse_key(&before.key).is_ok() { before.key.clone() } else { "F12".into() };
        }
        self.key = parse_key(&self.key).map(|k| k.name()).unwrap_or_else(|_| "F12".into());
        if !matches!(self.format.as_str(), "png" | "jpeg") {
            self.format = "png".into();
        }
        self.dir = self.dir.trim().to_string();
    }
}

/// Taking screenshots works on this system.
pub fn supported() -> bool {
    cfg!(windows)
}

/* ── the key ───────────────────────────────────────────────────────── */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    /// The Windows virtual-key code.
    pub vk: u32,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// Keys that work on their own: nobody types with them.
const NAMED: &[(&str, u32)] = &[
    ("PrintScreen", 0x2C),
    ("Pause", 0x13),
    ("ScrollLock", 0x91),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Home", 0x24),
    ("End", 0x23),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
];

/// Keys games are played with, which need Ctrl or Alt, like a letter. The
/// same on every keyboard layout (punctuation is not: its Windows code moves
/// with the layout, so the key pressed in Settings would not be the one the
/// game hears).
const PLAYED: &[(&str, u32)] = &[
    ("Space", 0x20),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Backspace", 0x08),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Num0", 0x60),
    ("Num1", 0x61),
    ("Num2", 0x62),
    ("Num3", 0x63),
    ("Num4", 0x64),
    ("Num5", 0x65),
    ("Num6", 0x66),
    ("Num7", 0x67),
    ("Num8", 0x68),
    ("Num9", 0x69),
    ("NumMultiply", 0x6A),
    ("NumAdd", 0x6B),
    ("NumSubtract", 0x6D),
    ("NumDecimal", 0x6E),
    ("NumDivide", 0x6F),
];

impl Hotkey {
    /// As Settings shows it and the settings file keeps it.
    pub fn name(&self) -> String {
        let key = match self.vk {
            0x70..=0x87 => format!("F{}", self.vk - 0x6F),
            0x41..=0x5A | 0x30..=0x39 => char::from_u32(self.vk).map(String::from).unwrap_or_default(),
            vk => NAMED.iter().chain(PLAYED).find(|(_, v)| *v == vk).map(|(n, _)| n.to_string()).unwrap_or_default(),
        };
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".into());
        }
        if self.alt {
            parts.push("Alt".into());
        }
        if self.shift {
            parts.push("Shift".into());
        }
        parts.push(key);
        parts.join("+")
    }
}

/// A key as Settings writes it. Refused: anything a game is played with (a
/// letter or digit alone), keys Windows keeps (the Windows key, Alt+Tab,
/// Ctrl+Alt+Delete) and Alt+F4, which closes the game. The same rules as
/// `src/lib/screenshots.ts`'s `keyFromEvent`. Pure, for the tests.
pub fn parse_key(text: &str) -> Result<Hotkey, String> {
    let mut k = Hotkey { vk: 0, ctrl: false, alt: false, shift: false };
    let mut key: Option<&str> = None;
    for part in text.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => k.ctrl = true,
            "alt" => k.alt = true,
            "shift" => k.shift = true,
            "" => return Err("Pick a key.".into()),
            "win" | "meta" | "super" => return Err("Windows keeps the Windows key for itself. Pick another key.".into()),
            _ if key.is_some() => return Err("One key at a time, with Ctrl, Alt or Shift if you like.".into()),
            _ => key = Some(part),
        }
    }
    let key = key.ok_or("Pick a key, not only Ctrl, Alt or Shift.")?;
    let upper = key.to_ascii_uppercase();
    k.vk = if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) {
        0x6F + n
    } else if let Some((_, vk)) = NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(key)) {
        *vk
    } else if upper.len() == 1 && upper.chars().all(|c| c.is_ascii_alphanumeric()) {
        if !k.ctrl && !k.alt {
            return Err("A letter or digit alone is what games are played with. Add Ctrl or Alt, or pick F12.".into());
        }
        upper.chars().next().map(u32::from).unwrap_or(0)
    } else if let Some((name, vk)) = PLAYED.iter().find(|(n, _)| n.eq_ignore_ascii_case(key)) {
        if !k.ctrl && !k.alt {
            return Err(format!("{name} alone is what games are played with. Add Ctrl or Alt, or pick F12."));
        }
        *vk
    } else {
        return Err(format!("{key} cannot be the screenshot key. Pick a function key such as F12, Print Screen, or a letter with Ctrl or Alt."));
    };
    if k.alt && k.vk == 0x73 {
        return Err("Alt+F4 closes the game. Pick another key.".into());
    }
    if k.ctrl && k.alt && k.vk == 0x2E {
        return Err("Windows keeps Ctrl+Alt+Delete for itself. Pick another key.".into());
    }
    if k.alt && k.vk == 0x09 {
        return Err("Windows keeps Alt+Tab for itself. Pick another key.".into());
    }
    if k.alt && !k.ctrl && !k.shift && k.vk == 0x0D {
        return Err("Alt+Enter switches many games between full screen and a window. Pick another key.".into());
    }
    if k.ctrl && k.shift && !k.alt && k.vk == 0x09 {
        return Err("Ctrl+Shift+Tab opens the Kryoto Overlay. Pick another key.".into());
    }
    Ok(k)
}

/* ── names and folders ─────────────────────────────────────────────── */

/// A game's title as a folder or file name on any system: no characters
/// Windows refuses, no trailing dots or spaces, no device names (`CON`),
/// at most 80 characters. Pure, for the tests.
pub fn safe_name(title: &str) -> String {
    let cleaned: String = title.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let words = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut name: String = words.chars().take(80).collect();
    name = name.trim_end_matches(['.', ' ']).trim_start().to_string();
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if name.is_empty() {
        "Game".into()
    } else if reserved {
        format!("{name} game")
    } else {
        name
    }
}

/// A local date and time, as a file name carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// `Hades II 2026-11-29 14-03-22.png`: the game, the day, the time. Pure.
pub fn file_name(title: &str, at: Stamp, ext: &str) -> String {
    format!("{} {:04}-{:02}-{:02} {:02}-{:02}-{:02}.{ext}", safe_name(title), at.year, at.month, at.day, at.hour, at.minute, at.second)
}

/// Unix seconds as a UTC date and time (Howard Hinnant's civil date).
fn civil(secs: u64) -> Stamp {
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Stamp { year: y as u32, month: m as u32, day: d as u32, hour: (rem / 3600) as u32, minute: (rem % 3600 / 60) as u32, second: (rem % 60) as u32 }
}

/// Now, in this PC's own time zone (Windows); UTC elsewhere.
fn local_now() -> Stamp {
    #[cfg(windows)]
    if let Some(s) = windows::local_now() {
        return s;
    }
    civil(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}

fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

/// Where the per-game folders are.
pub fn root(settings: &crate::settings::Settings) -> PathBuf {
    let own = settings.screenshots.dir.trim();
    if own.is_empty() {
        Path::new(&settings.library_dir).join("Screenshots")
    } else {
        PathBuf::from(own)
    }
}

type Folders = BTreeMap<String, String>;

/// Serialises read-modify-write of `screenshot-folders.json` between the
/// capture thread (`save`) and async commands (`screenshots_forget_game`).
static FOLDERS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn load_folders<R: Runtime>(app: &AppHandle<R>) -> Folders {
    data_dir(app).ok().and_then(|d| std::fs::read(d.join(FOLDERS_FILE)).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_folders<R: Runtime>(app: &AppHandle<R>, folders: &Folders) -> Result<(), String> {
    let dir = data_dir(app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FOLDERS_FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec_pretty(folders).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(FOLDERS_FILE)).map_err(|e| e.to_string())
}

/// The folder name a game gets: its title, or with a number when another game
/// has that name already. Pure, for the tests.
pub fn new_folder(folders: &Folders, id: &str, title: &str) -> String {
    if let Some(f) = folders.get(id) {
        return f.clone();
    }
    let base = safe_name(title);
    let taken = |n: &str| folders.values().any(|f| f.eq_ignore_ascii_case(n));
    let mut name = base.clone();
    let mut n = 2;
    while taken(&name) {
        name = format!("{base} ({n})");
        n += 1;
    }
    name
}

/// The game's folder name, made and remembered the first time.
fn folder_for<R: Runtime>(app: &AppHandle<R>, id: &str, title: &str) -> Result<String, String> {
    let _guard = FOLDERS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut folders = load_folders(app);
    if let Some(f) = folders.get(id) {
        return Ok(f.clone());
    }
    let name = new_folder(&folders, id, title);
    folders.insert(id.to_string(), name.clone());
    save_folders(app, &folders)?;
    Ok(name)
}

/* ── one picture ───────────────────────────────────────────────────── */

/// One screenshot as the window lists it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    /// Its file name.
    pub name: String,
    /// Names it to the commands below and to the `kimg` scheme.
    pub token: String,
    /// Unix seconds, from the file.
    pub taken: u64,
    pub bytes: u64,
}

fn is_image(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg")
}

/// `<folder>/<file>` as an address-safe token. Pure.
pub fn token(folder: &str, file: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{folder}/{file}"))
}

/// A token back to the folder and file it names, or None for anything else:
/// one folder, one image file, nothing that climbs out. Pure, for the tests.
pub fn untoken(token: &str) -> Option<(String, String)> {
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(token.as_bytes()).ok()?;
    let text = String::from_utf8(raw).ok()?;
    let (folder, file) = text.split_once('/')?;
    let plain = |s: &str| !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', ':', '\0']) && !s.starts_with(' ') && s.trim_end_matches(['.', ' ']) == s;
    (plain(folder) && plain(file) && is_image(file)).then(|| (folder.to_string(), file.to_string()))
}

/// Every picture in one game's folder, newest first.
fn list_folder(root: &Path, folder: &str) -> Vec<Shot> {
    let Ok(entries) = std::fs::read_dir(root.join(folder)) else { return Vec::new() };
    let mut shots: Vec<Shot> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            if !is_image(&name) {
                return None;
            }
            let taken = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            Some(Shot { token: token(folder, &name), name, taken, bytes: meta.len() })
        })
        .collect();
    shots.sort_by(|a, b| b.taken.cmp(&a.taken).then(b.name.cmp(&a.name)));
    shots
}

/// The file a token names, if it is a picture in the screenshots folder now.
fn path_of<R: Runtime>(app: &AppHandle<R>, token: &str) -> Result<PathBuf, String> {
    let (folder, file) = untoken(token).ok_or("That is not one of your screenshots.")?;
    let path = root(&crate::settings::load(app)).join(folder).join(file);
    if !path.is_file() {
        return Err("That screenshot is not there any more.".into());
    }
    Ok(path)
}

/// RGBA without its alpha, smaller: at most `max_w` wide, by averaging each
/// block of pixels (a screenshot's thumbnail). Pure, for the tests.
pub fn shrink(w: u32, h: u32, rgba: &[u8], max_w: u32) -> (u32, u32, Vec<u8>) {
    let step = w.div_ceil(max_w.max(1)).max(1);
    let (tw, th) = (w / step, h / step);
    let mut out = Vec::with_capacity((tw * th * 3) as usize);
    for ty in 0..th {
        for tx in 0..tw {
            let mut sum = [0u32; 3];
            for y in ty * step..(ty + 1) * step {
                for x in tx * step..(tx + 1) * step {
                    let i = ((y * w + x) * 4) as usize;
                    sum[0] += u32::from(rgba[i]);
                    sum[1] += u32::from(rgba[i + 1]);
                    sum[2] += u32::from(rgba[i + 2]);
                }
            }
            let n = step * step;
            out.extend(sum.iter().map(|s| (s / n) as u8));
        }
    }
    (tw, th, out)
}

/// Nearly nothing but black: a game that drew where Kryoto cannot see.
/// Pure, for the tests.
pub fn mostly_black(rgba: &[u8]) -> bool {
    let (mut sum, mut n) = (0u64, 0u64);
    for px in rgba.as_chunks::<4>().0.iter().step_by(97) {
        sum += u64::from(px[0]) + u64::from(px[1]) + u64::from(px[2]);
        n += 1;
    }
    n == 0 || sum / n < 12
}

/// One rectangle of an RGBA picture. Pure, for the tests.
pub fn crop(w: u32, h: u32, rgba: &[u8], x: u32, y: u32, cw: u32, ch: u32) -> Option<(u32, u32, Vec<u8>)> {
    if cw == 0 || ch == 0 || x.checked_add(cw)? > w || y.checked_add(ch)? > h || rgba.len() < (w * h * 4) as usize {
        return None;
    }
    let mut out = Vec::with_capacity((cw * ch * 4) as usize);
    for row in y..y + ch {
        let start = ((row * w + x) * 4) as usize;
        out.extend_from_slice(&rgba[start..start + (cw * 4) as usize]);
    }
    Some((cw, ch, out))
}

fn jpeg(w: u32, h: u32, pixels: &[u8], color: jpeg_encoder::ColorType, quality: u8) -> Result<Vec<u8>, String> {
    let (w, h) = (u16::try_from(w).map_err(|_| "too wide")?, u16::try_from(h).map_err(|_| "too tall")?);
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality).encode(pixels, w, h, color).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The picture as the file it is saved as.
fn encode(w: u32, h: u32, rgba: &[u8], format: &str) -> Result<(Vec<u8>, &'static str), String> {
    if format == "jpeg" {
        Ok((jpeg(w, h, rgba, jpeg_encoder::ColorType::Rgba, 92)?, "jpg"))
    } else {
        Ok((kryoto_repair::window_capture::encode(w, h, rgba).ok_or("The picture could not be made into a PNG.")?, "png"))
    }
}

/// Why a write failed, in the player's words.
fn write_problem(e: &std::io::Error, folder: &Path) -> String {
    // ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL, ENOSPC.
    let full = matches!(e.raw_os_error(), Some(112) | Some(39)) || (cfg!(unix) && e.raw_os_error() == Some(28)) || e.kind() == std::io::ErrorKind::StorageFull;
    if full {
        format!("The drive with your screenshots is full, so it was not saved. Free some space, or choose another folder in Settings, Running games. ({})", folder.display())
    } else if e.kind() == std::io::ErrorKind::PermissionDenied {
        format!("Kryoto may not write to {}. Choose another folder in Settings, Running games.", folder.display())
    } else {
        format!("Kryoto could not write in {}: {e}", folder.display())
    }
}

/// A file name not in use yet: `name.png`, else `name (2).png`.
fn free_name(dir: &Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    (2..1000).map(|n| format!("{stem} ({n}).{ext}")).find(|n| !dir.join(n).exists()).unwrap_or_else(|| format!("{stem} {}.{ext}", std::process::id()))
}

fn thumbs_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    Some(app.path().app_cache_dir().ok()?.join("shot-thumbs"))
}

fn thumb_key(token: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(token.as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// What the window hears when one is saved.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    pub id: String,
    pub title: String,
    pub shot: Shot,
    /// The game's folder, to show.
    pub folder: String,
}

/// Save a picture for a game: the file in its folder, a thumbnail in the
/// cache. Runs on the capture thread, never the window's.
pub(crate) fn save<R: Runtime>(app: &AppHandle<R>, id: &str, title: &str, w: u32, h: u32, rgba: &[u8]) -> Result<Taken, String> {
    let settings = crate::settings::load(app);
    let (bytes, ext) = encode(w, h, rgba, &settings.screenshots.format)?;
    let folder = folder_for(app, id, title)?;
    let dir = root(&settings).join(&folder);
    std::fs::create_dir_all(&dir).map_err(|e| write_problem(&e, &dir))?;
    let name = free_name(&dir, &file_name(title, local_now(), ext));
    let part = dir.join(format!("{name}.part"));
    let path = dir.join(&name);
    if let Err(e) = std::fs::write(&part, &bytes).and_then(|_| std::fs::rename(&part, &path)) {
        let _ = std::fs::remove_file(&part);
        return Err(write_problem(&e, &dir));
    }
    let token = token(&folder, &name);
    if let Some(thumbs) = thumbs_dir(app) {
        let (tw, th, rgb) = shrink(w, h, rgba, THUMB_WIDTH);
        if let Ok(small) = jpeg(tw, th, &rgb, jpeg_encoder::ColorType::Rgb, 80) {
            let _ = std::fs::create_dir_all(&thumbs).and_then(|_| std::fs::write(thumbs.join(format!("{}.jpg", thumb_key(&token))), small));
        }
    }
    let taken = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    Ok(Taken { id: id.to_string(), title: title.to_string(), shot: Shot { name, token, taken, bytes: bytes.len() as u64 }, folder: dir.to_string_lossy().into_owned() })
}

/// Answer a `kimg` request for `kryoto-shot://full/<token>` or `.../thumb/<token>`.
pub(crate) fn serve<R: Runtime>(app: &AppHandle<R>, rest: &str) -> Option<Vec<u8>> {
    let (kind, token) = rest.split_once('/')?;
    // One on the account, from another PC (cloud.rs).
    if token.starts_with(cloud::CLOUD_TOKEN) {
        return cloud::serve(app, kind, token);
    }
    // One that goes with a community update.
    if let Some(name) = token.strip_prefix("offer:") {
        return crate::community_offer::shot_bytes(app, name);
    }
    let path = path_of(app, token).ok()?;
    if kind == "thumb" {
        if let Some(bytes) = thumbs_dir(app).and_then(|d| std::fs::read(d.join(format!("{}.jpg", thumb_key(token)))).ok()) {
            return Some(bytes);
        }
        if let Some(bytes) = make_thumb(app, token, &path) {
            return Some(bytes);
        }
        return None;
    } else if kind != "full" {
        return None;
    }
    std::fs::read(path).ok()
}

fn make_thumb<R: Runtime>(app: &AppHandle<R>, token: &str, path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    let (w, h, rgba) = decode_rgba(&bytes)?;
    let (tw, th, rgb) = shrink(w, h, &rgba, THUMB_WIDTH);
    let small = jpeg(tw, th, &rgb, jpeg_encoder::ColorType::Rgb, 80).ok()?;
    if let Some(thumbs) = thumbs_dir(app) {
        let _ = std::fs::create_dir_all(&thumbs).and_then(|_| std::fs::write(thumbs.join(format!("{}.jpg", thumb_key(token))), &small));
    }
    Some(small)
}

#[cfg(windows)]
fn decode_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    use ::windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
        WICDecodeMetadataCacheOnDemand,
    };
    use ::windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    let inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let out = unsafe {
        (|| -> ::windows::core::Result<(u32, u32, Vec<u8>)> {
            let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let frame = decoder.GetFrame(0)?;
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(&frame, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let (mut w, mut h) = (0u32, 0u32);
            frame.GetSize(&mut w, &mut h)?;
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            converter.CopyPixels(std::ptr::null(), w * 4, &mut rgba)?;
            Ok((w, h, rgba))
        })()
        .ok()
    };
    if inited {
        unsafe { CoUninitialize() };
    }
    out
}

#[cfg(not(windows))]
fn decode_rgba(_bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    None
}

/* ── commands ──────────────────────────────────────────────────────── */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameShots {
    /// The game's folder, whether or not it exists yet.
    pub folder: String,
    pub shots: Vec<Shot>,
}

/// One game's screenshots, newest first.
#[tauri::command(async)]
pub fn screenshots_list(app: AppHandle, id: String) -> GameShots {
    let root = root(&crate::settings::load(&app));
    let folder = game_folder(&app, &id);
    GameShots { folder: root.join(&folder).to_string_lossy().into_owned(), shots: list_folder(&root, &folder) }
}

/// The game's folder name: the one remembered for it, else its title, the
/// name a new picture would get (one left from before the name was kept).
fn game_folder<R: Runtime>(app: &AppHandle<R>, id: &str) -> String {
    let folders = load_folders(app);
    if let Some(f) = folders.get(id) {
        return f.clone();
    }
    let title = crate::library::load(app).ok().and_then(|g| g.iter().find(|g| g.id == id).cloned()).map(|g| g.title).unwrap_or_default();
    new_folder(&folders, id, &title)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShotGroup {
    /// The library game it belongs to, when it is still in the library.
    pub id: Option<String>,
    pub title: String,
    pub folder: String,
    pub shots: Vec<Shot>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllShots {
    /// Where the per-game folders are.
    pub root: String,
    /// The key, as Settings shows it.
    pub key: String,
    /// Taking screenshots works on this system.
    pub supported: bool,
    /// Every game folder with pictures, the newest first.
    pub games: Vec<ShotGroup>,
}

/// Every game's screenshots, for the Library's Screenshots page.
#[tauri::command(async)]
pub fn screenshots_all(app: AppHandle) -> AllShots {
    let settings = crate::settings::load(&app);
    let root = root(&settings);
    let folders = load_folders(&app);
    let library = crate::library::load(&app).unwrap_or_else(|_| std::sync::Arc::new(Vec::new()));
    let mut games: Vec<ShotGroup> = std::fs::read_dir(&root)
        .map(|it| it.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|folder| {
            let shots = list_folder(&root, &folder);
            if shots.is_empty() {
                return None;
            }
            let id = folders.iter().find(|(_, f)| f.eq_ignore_ascii_case(&folder)).map(|(id, _)| id.clone()).filter(|id| library.iter().any(|g| &g.id == id));
            let title = id.as_ref().and_then(|id| library.iter().find(|g| &g.id == id)).map(|g| g.title.clone()).unwrap_or_else(|| folder.clone());
            Some(ShotGroup { id, title, folder: root.join(&folder).to_string_lossy().into_owned(), shots })
        })
        .collect();
    games.sort_by(|a, b| b.shots[0].taken.cmp(&a.shots[0].taken));
    AllShots { root: root.to_string_lossy().into_owned(), key: settings.screenshots.key.clone(), supported: supported(), games }
}

/// Into the Recycle Bin (Trash on Linux), as Explorer's Delete does.
#[tauri::command(async)]
pub fn screenshot_delete(app: AppHandle, token: String) -> Result<(), String> {
    let path = path_of(&app, &token)?;
    crate::safe_delete::trash(std::slice::from_ref(&path)).map_err(|e| format!("It could not go to the {} ({e}).", crate::safe_delete::BIN_NAME))?;
    if let Some(thumbs) = thumbs_dir(&app) {
        let _ = std::fs::remove_file(thumbs.join(format!("{}.jpg", thumb_key(&token))));
    }
    // Its copy on the account, if it has one, goes at once too.
    cloud::deleted_here(&app, std::slice::from_ref(&token));
    Ok(())
}

/// Open it in the system's picture viewer.
#[tauri::command(async)]
pub fn screenshot_open(app: AppHandle, token: String) -> Result<(), String> {
    let path = path_of(&app, &token)?;
    crate::open_with_system(&path.to_string_lossy())
}

/// Show it in its folder, picked out.
#[tauri::command(async)]
pub fn screenshot_reveal(app: AppHandle, token: String) -> Result<(), String> {
    let path = path_of(&app, &token)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut arg = std::ffi::OsString::from("/select,\"");
        arg.push(path.as_os_str());
        arg.push("\"");
        std::process::Command::new("explorer").raw_arg(arg).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        crate::library::open_folder(path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(), None)
    }
}

/// A game is leaving the Library and the player asked for its screenshots to
/// go too: its folder into the Recycle Bin, and its name forgotten. Without
/// that, the folder stays and the Screenshots page still lists it.
#[tauri::command(async)]
pub fn screenshots_forget_game(app: AppHandle, id: String) -> Result<usize, String> {
    let _guard = FOLDERS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut folders = load_folders(&app);
    let folder = game_folder(&app, &id);
    let root = root(&crate::settings::load(&app));
    let dir = root.join(&folder);
    let tokens: Vec<String> = list_folder(&root, &folder).into_iter().map(|s| s.token).collect();
    if dir.is_dir() {
        crate::safe_delete::trash(std::slice::from_ref(&dir)).map_err(|e| format!("Its screenshots could not go to the {} ({e}).", crate::safe_delete::BIN_NAME))?;
    }
    folders.remove(&id);
    save_folders(&app, &folders)?;
    // Their copies on the account go at once too, as when one is deleted.
    cloud::deleted_here(&app, &tokens);
    Ok(tokens.len())
}

/// Every file in `from` into `to`, renamed where a name is taken; `from`
/// goes when it is empty. A rename where both are on one drive, else a copy
/// and then the original's removal. Pure filesystem work, for the tests.
pub fn move_tree(from: &Path, to: &Path) -> Result<usize, String> {
    let mut moved = 0;
    let Ok(entries) = std::fs::read_dir(from) else { return Ok(0) };
    std::fs::create_dir_all(to).map_err(|e| write_problem(&e, to))?;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let (src, is_dir) = (e.path(), e.file_type().map(|t| t.is_dir()).unwrap_or(false));
        if is_dir {
            moved += move_tree(&src, &to.join(&name))?;
            continue;
        }
        let dest = to.join(free_name(to, &name));
        if std::fs::rename(&src, &dest).is_err() {
            std::fs::copy(&src, &dest).map_err(|e| write_problem(&e, to))?;
            std::fs::remove_file(&src).map_err(|e| format!("{} was copied but could not be removed: {e}", src.display()))?;
        }
        moved += 1;
    }
    let _ = std::fs::remove_dir(from);
    Ok(moved)
}

/// Whether `to` is the same folder as `from`, or strictly inside it, using
/// canonicalized paths (so Windows case differences, forward slashes, or `..`
/// segments cannot bypass the guard and trigger an infinite copy loop). Pure.
pub fn relation(from: &Path, to: &Path) -> (bool, bool) {
    if let (Ok(a), Ok(b)) = (dunce::canonicalize(from), dunce::canonicalize(to)) {
        let same = a == b;
        let inside = !same && b.starts_with(&a);
        return (same, inside);
    }
    let norm = |p: &Path| {
        let s = p.to_string_lossy().replace('\\', "/");
        let s = s.trim_end_matches('/').to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    let (a, b) = (norm(from), norm(to));
    let same = a == b;
    let inside = !same && b.starts_with(&format!("{a}/"));
    (same, inside)
}

/// Choose where screenshots go: every game's folder moves there with its
/// pictures, then the setting changes. Answers how many pictures moved.
#[tauri::command(async)]
pub fn screenshots_set_dir(app: AppHandle, dir: String) -> Result<usize, String> {
    let mut settings = crate::settings::load(&app);
    let (from, to) = (root(&settings), PathBuf::from(dir.trim()));
    if dir.trim().is_empty() {
        return Err("Choose a folder.".into());
    }
    std::fs::create_dir_all(&to).map_err(|e| write_problem(&e, &to))?;
    let (same, inside) = relation(&from, &to);
    if inside {
        return Err("Choose a folder outside the screenshots folder itself.".into());
    }
    let mut moved = 0;
    if !same {
        let folders = {
            let _guard = FOLDERS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            load_folders(&app)
        };
        for folder in folders.values() {
            if from.join(folder).is_dir() {
                moved += move_tree(&from.join(folder), &to.join(folder))?;
            }
        }
        // The folder Kryoto made goes too once it is empty; one the player
        // chose stays.
        if settings.screenshots.dir.is_empty() {
            let _ = std::fs::remove_dir(&from);
        }
    }
    settings.screenshots.dir = dunce::simplified(&to).to_string_lossy().into_owned();
    crate::settings::write(&app, &settings)?;
    Ok(moved)
}

/* ── while games run ───────────────────────────────────────────────── */

/// The app started, games started or ended, or a key changed: the screenshot
/// key is listened for while a Kryoto-started game runs, the overlay's while
/// the overlay is on.
pub fn sync(app: &AppHandle) {
    #[cfg(windows)]
    windows::sync(app);
    #[cfg(not(windows))]
    let _ = app;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_and_written_the_same_way() {
        let k = parse_key("F12").unwrap();
        assert_eq!((k.vk, k.ctrl, k.alt, k.shift, k.name()), (0x7B, false, false, false, "F12".to_string()));
        assert_eq!(parse_key("shift + ctrl + s").unwrap().name(), "Ctrl+Shift+S");
        assert_eq!(parse_key("PrintScreen").unwrap().vk, 0x2C);
        assert_eq!(parse_key("Alt+F24").unwrap().name(), "Alt+F24");
        assert_eq!(parse_key("pageup").unwrap().name(), "PageUp");
        // Report #13: more than F-keys and letters, with Ctrl or Alt.
        assert_eq!(parse_key("Ctrl+Num5").unwrap().vk, 0x65);
        assert_eq!(parse_key("alt+space").unwrap().name(), "Alt+Space");
        assert_eq!(parse_key("Ctrl+Shift+Down").unwrap().name(), "Ctrl+Shift+Down");
        assert_eq!(parse_key("Ctrl+Enter").unwrap().vk, 0x0D);
    }

    #[test]
    fn played_keys_need_ctrl_or_alt_and_windows_keys_stay_refused() {
        assert!(parse_key("Space").unwrap_err().contains("Ctrl or Alt"));
        assert!(parse_key("Shift+Num5").unwrap_err().contains("Ctrl or Alt"));
        assert!(parse_key("Alt+Tab").unwrap_err().contains("Alt+Tab"));
        assert!(parse_key("Ctrl+Alt+Tab").is_err());
        assert!(parse_key("Alt+Enter").unwrap_err().contains("full screen"));
        assert!(parse_key("Ctrl+Shift+Tab").unwrap_err().contains("Kryoto Overlay"));
        assert!(parse_key("Ctrl+Tab").is_ok());
    }

    #[test]
    fn keys_a_game_or_windows_needs_are_refused() {
        for bad in ["S", "7", "Alt+F4", "Ctrl+Alt+Delete", "Win+S", "Ctrl", "", "F25", "Enter", "Ctrl+A+B", "Tab"] {
            assert!(parse_key(bad).is_err(), "{bad}");
        }
        assert!(parse_key("S").unwrap_err().contains("Ctrl or Alt"));
        assert!(parse_key("Alt+F4").unwrap_err().contains("closes the game"));
    }

    #[test]
    fn a_bad_key_in_a_saved_page_goes_back() {
        let before = ShotSettings::default();
        let mut s = ShotSettings { key: "Alt+F4".into(), format: "gif".into(), dir: "  D:\\Shots ".into() };
        s.clean(&before);
        assert_eq!((s.key.as_str(), s.format.as_str(), s.dir.as_str()), ("F12", "png", "D:\\Shots"));
        let mut s = ShotSettings { key: "ctrl+f12".into(), format: "jpeg".into(), dir: String::new() };
        s.clean(&before);
        assert_eq!((s.key.as_str(), s.format.as_str()), ("Ctrl+F12", "jpeg"));
    }

    #[test]
    fn names_are_safe_on_every_system() {
        assert_eq!(safe_name("Hades II"), "Hades II");
        assert_eq!(safe_name("S.T.A.L.K.E.R.: Shadow of Chernobyl"), "S.T.A.L.K.E.R. Shadow of Chernobyl");
        assert_eq!(safe_name("What?  <Now>/\\ |*"), "What Now");
        assert_eq!(safe_name("Trailing dots..."), "Trailing dots");
        assert_eq!(safe_name("CON"), "CON game");
        assert_eq!(safe_name("com1.x"), "com1.x game");
        assert_eq!(safe_name("Command"), "Command");
        assert_eq!(safe_name("   "), "Game");
        assert_eq!(safe_name(&"x".repeat(200)).len(), 80);
        let at = Stamp { year: 2026, month: 11, day: 9, hour: 4, minute: 3, second: 2 };
        assert_eq!(file_name("Hades: II", at, "png"), "Hades II 2026-11-09 04-03-02.png");
    }

    #[test]
    fn the_clock_reads_civil_dates() {
        assert_eq!(civil(0), Stamp { year: 1970, month: 1, day: 1, hour: 0, minute: 0, second: 0 });
        // 2026-11-29 14:03:22 UTC.
        assert_eq!(civil(1_795_961_002), Stamp { year: 2026, month: 11, day: 29, hour: 14, minute: 3, second: 22 });
    }

    #[test]
    fn each_game_gets_a_folder_of_its_own() {
        let mut f = Folders::new();
        f.insert("a".into(), "Hades".into());
        assert_eq!(new_folder(&f, "a", "Renamed"), "Hades", "a renamed game keeps its folder");
        assert_eq!(new_folder(&f, "b", "hades"), "hades (2)");
        assert_eq!(new_folder(&f, "c", "Celeste"), "Celeste");
    }

    #[test]
    fn tokens_name_only_pictures_in_a_game_folder() {
        let t = token("Hades II", "Hades II 2026-11-29 14-03-22.png");
        assert!(t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_eq!(untoken(&t), Some(("Hades II".into(), "Hades II 2026-11-29 14-03-22.png".into())));
        for bad in [token("..", "x.png"), token("a", "../x.png"), token("a/b", "x.png"), token("a", "x.exe"), token("C:", "x.png"), token("a", ""), "%%%".to_string()] {
            assert!(untoken(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn pictures_are_cropped_shrunk_and_judged() {
        // 4x2: left half red, right half white.
        let mut px = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                px.extend_from_slice(if x < 2 { &[200, 0, 0, 255] } else { &[255, 255, 255, 255] });
            }
        }
        let (w, h, right) = crop(4, 2, &px, 2, 0, 2, 2).unwrap();
        assert_eq!((w, h, &right[..4]), (2, 2, &[255u8, 255, 255, 255][..]));
        assert!(crop(4, 2, &px, 3, 0, 2, 2).is_none());
        let (tw, th, rgb) = shrink(4, 2, &px, 2);
        assert_eq!((tw, th, rgb), (2, 1, vec![200, 0, 0, 255, 255, 255]));
        assert!(!mostly_black(&px));
        assert!(mostly_black(&vec![3u8; 4 * 500]));
        assert!(mostly_black(&[]));
    }

    #[test]
    fn both_formats_encode() {
        let px = vec![120u8; 16 * 8 * 4];
        let (png, ext) = encode(16, 8, &px, "png").unwrap();
        assert_eq!((ext, &png[..4]), ("png", &[0x89, b'P', b'N', b'G'][..]));
        let (jpg, ext) = encode(16, 8, &px, "jpeg").unwrap();
        assert_eq!((ext, &jpg[..2]), ("jpg", &[0xFF, 0xD8][..]));
    }

    #[test]
    fn moving_the_folder_keeps_every_picture() {
        let root = std::env::temp_dir().join(format!("kryoto-shots-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (from, to) = (root.join("old").join("Hades"), root.join("new").join("Hades"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(from.join("a.png"), b"1").unwrap();
        std::fs::write(from.join("b.png"), b"2").unwrap();
        std::fs::write(to.join("a.png"), b"there already").unwrap();
        assert_eq!(move_tree(&from, &to).unwrap(), 2);
        assert!(!from.exists());
        assert_eq!(std::fs::read(to.join("a.png")).unwrap(), b"there already");
        assert_eq!(std::fs::read(to.join("a (2).png")).unwrap(), b"1");
        let listed = list_folder(&root.join("new"), "Hades");
        assert_eq!(listed.len(), 3);
        assert!(listed.iter().all(|s| untoken(&s.token).is_some()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_full_drive_is_said_plainly() {
        let dir = Path::new("D:/Shots");
        let full = std::io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 });
        assert!(write_problem(&full, dir).contains("is full"));
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(write_problem(&denied, dir).contains("may not write"));
    }

    #[test]
    fn moving_into_a_subfolder_is_caught_even_with_different_casing_or_dotdot() {
        let root = std::env::temp_dir().join(format!("kryoto-shots-rel-{}", std::process::id()));
        let sub = root.join("Hades");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(relation(&root, &root), (true, false));
        assert_eq!(relation(&root, &sub), (false, true));
        let dotdot = sub.join("..").join("Hades");
        assert_eq!(relation(&root, &dotdot), (false, true));
        #[cfg(windows)]
        {
            let lower = PathBuf::from(sub.to_string_lossy().to_lowercase());
            assert_eq!(relation(&root, &lower), (false, true));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
