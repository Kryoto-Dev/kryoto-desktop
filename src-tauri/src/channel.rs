//! Which Kryoto Desktop this is: the release, or Kryoto Desktop Preview.
//!
//! The preview app is built from the `preview` branch for members of a Kryoto
//! Preview (kryo.to docs/preview.md) by `.github/workflows/preview-release.yml`,
//! with `KRYOTO_CHANNEL=preview` and `src-tauri/tauri.preview.conf.json`. It
//! installs beside the normal app, the way a debug build does: its own
//! identifier (so its own data folder, WebView profile and settings), its own
//! single-instance port, keychain entries and autostart name, it leaves
//! `kryoto://` links to the normal app, and it talks to preview.kryo.to.

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Built as Kryoto Desktop Preview.
pub const PREVIEW: bool = match option_env!("KRYOTO_CHANNEL") {
    Some(c) => same(c, "preview"),
    None => false,
};

/// The name people see for this copy: the tray, the autostart entry.
pub const APP_NAME: &str = if cfg!(debug_assertions) {
    "Kryoto Desktop Dev"
} else if PREVIEW {
    "Kryoto Desktop Preview"
} else {
    "Kryoto Desktop"
};

/// This build's identifier (`to.kryo.desktop`, `.preview`, `.dev`), set at
/// start from the config it was built with (lib.rs `run`).
static IDENTIFIER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn set_identifier(id: &str) {
    let _ = IDENTIFIER.set(id.to_string());
}

pub fn identifier() -> &'static str {
    IDENTIFIER.get().map(String::as_str).unwrap_or("to.kryo.desktop")
}

/// This build's own version, set at start from the config it was built with
/// (lib.rs `run`): a Preview build is `0.4.3-preview.7` there while its
/// Cargo.toml still says `0.4.2`, so reports and crash lines name the build
/// they came from rather than the release before it.
static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn set_version(v: &str) {
    let _ = VERSION.set(v.to_string());
}

pub fn version() -> &'static str {
    VERSION.get().map(String::as_str).unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// The app's data folder, worked out before Tauri exists: the same place
/// Tauri's `app_data_dir` gives later (`%APPDATA%\<identifier>` on Windows,
/// `$XDG_DATA_HOME/<identifier>` on Linux).
pub fn data_dir() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map(PathBuf::from)?
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support"))?
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))?
    };
    Some(base.join(identifier()))
}
