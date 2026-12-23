//! Which AppImage an installed AppImage updates to (KB-0438).
//!
//! Since 0.4.3 each release has two AppImages:
//!   - the one for newer systems, built on Ubuntu 24.04: WebKitGTK 2.52 (no desktop-pet
//!     trails, page full screen works), needs glibc 2.39 (Ubuntu 24.04, Debian 13,
//!     Fedora 40, current SteamOS and Arch, or later);
//!   - the one for older systems ("older-systems" in its name), built on Ubuntu 22.04
//!     as every AppImage up to 0.4.2 was: WebKitGTK 2.50, glibc 2.35.
//!
//! latest.json keeps the key every AppImage up to 0.4.2 asks for,
//! `linux-x86_64-appimage`, on the older-systems file, so a copy that cannot know there
//! are two (0.4.2 and before) is never handed one its system cannot start. The file for
//! newer systems has a key of its own, [`NEWER_KEY`], which only this code asks for, and
//! only on an AppImage whose system has glibc 2.39 or later, read when the app starts
//! (gnu_get_libc_version), so a system upgraded later moves over and an older one stays.
//!
//! The older-systems build (`KRYOTO_APPIMAGE_BUILD=older` at build time) on such a
//! system also takes the newer-systems file of its OWN version: the move happens at once,
//! not a release later. Only while the manifest has [`NEWER_KEY`] and the check asked for
//! it: a manifest without it (a release from before the split) is asked for the usual key,
//! where the same version is never an update, so nothing reinstalls itself in a loop.
//! The .deb and .rpm are not touched: they keep their own keys.

use tauri_plugin_updater::{RemoteRelease, RemoteReleaseInner};

/// The newer-systems AppImage in latest.json. Written by the release and Preview
/// workflows; src/lib/updates.ts falls back from it by this name.
pub const NEWER_KEY: &str = "linux-x86_64-appimage-glibc2.39";
/// The key every AppImage asks for without a target of its own: the older-systems file.
pub const USUAL_KEY: &str = "linux-x86_64-appimage";
/// The oldest glibc the newer-systems AppImage starts on.
pub const NEWER_GLIBC: (u32, u32) = (2, 39);

/// This binary was built for the older-systems AppImage.
pub fn is_older_build() -> bool {
    option_env!("KRYOTO_APPIMAGE_BUILD") == Some("older")
}

/// "2.39" (or "2.39.1", "2.40-rc1") as (2, 39).
#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
pub fn parse_glibc(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.trim().split('.');
    let major = parts.next()?.parse().ok()?;
    let minor: String = parts.next()?.chars().take_while(char::is_ascii_digit).collect();
    Some((major, minor.parse().ok()?))
}

/// The C library this process runs on: None without glibc (musl) or off Linux.
pub fn running_glibc() -> Option<(u32, u32)> {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: gnu_get_libc_version returns a static, NUL-terminated string.
        let version = unsafe { std::ffi::CStr::from_ptr(libc::gnu_get_libc_version()) };
        version.to_str().ok().and_then(parse_glibc)
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    {
        None
    }
}

/// This copy runs as an AppImage (the bundle type the updater installs by).
pub fn is_appimage() -> bool {
    matches!(tauri::utils::platform::bundle_type(), Some(tauri::utils::config::BundleType::AppImage))
}

/// The key to ask for: the newer-systems AppImage where it starts, else the usual one (None).
pub fn choose(appimage: bool, glibc: Option<(u32, u32)>) -> Option<&'static str> {
    (appimage && glibc.is_some_and(|g| g >= NEWER_GLIBC)).then_some(NEWER_KEY)
}

/// The manifest has the newer-systems AppImage.
pub fn has_newer(release: &RemoteRelease) -> bool {
    matches!(&release.data, RemoteReleaseInner::Static { platforms } if platforms.contains_key(NEWER_KEY))
}

/// Whether a release found is an update. Newer always is; the same version only for the
/// older-systems build that asked for the newer-systems file and found it.
pub fn is_update<V: PartialOrd>(current: &V, found: &V, has_newer: bool, older_build: bool, asks_newer: bool) -> bool {
    found > current || (older_build && asks_newer && has_newer && found == current)
}

/// Only the two apps players install update themselves. For a dev build, or a
/// release build with a test identity, the installer is still the released app's:
/// it was put over the one installed on that PC and started it with the dev run's
/// environment, debug port included (2026-12-23).
pub fn may_update(debug: bool, identifier: &str) -> bool {
    !debug && matches!(identifier, "to.kryo.desktop" | "to.kryo.desktop.preview")
}

/// The updater plugin with this copy's target and comparator (an AppImage's only).
/// A copy that may not update finds nothing, from GitHub or kryo.to (update_mirror.rs).
pub fn updater_plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R, tauri_plugin_updater::Config> {
    let mut builder = tauri_plugin_updater::Builder::new();
    if !may_update(cfg!(debug_assertions), crate::channel::identifier()) {
        return builder.default_version_comparator(|_, _| false).build();
    }
    if !is_appimage() {
        return builder.build();
    }
    let target = choose(true, running_glibc());
    if let Some(target) = target {
        builder = builder.target(target);
    }
    let (older, asks_newer) = (is_older_build(), target.is_some());
    builder
        .default_version_comparator(move |current, release| is_update(&current, &release.version, has_newer(&release), older, asks_newer))
        .build()
}

/// One log line at start: which AppImage this is and which one it updates to.
pub fn describe() -> Option<String> {
    if !is_appimage() {
        return None;
    }
    let glibc = running_glibc();
    Some(format!(
        "AppImage for {} systems, glibc {}: updates from {}",
        if is_older_build() { "older" } else { "newer" },
        glibc.map(|(a, b)| format!("{a}.{b}")).unwrap_or_else(|| "unknown".into()),
        choose(true, glibc).unwrap_or(USUAL_KEY)
    ))
}

/// Asked for [`NEWER_KEY`] and the manifest has no such entry (a release from before the split).
pub fn newer_key_missing(error: &str) -> bool {
    error.contains(NEWER_KEY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use tauri_plugin_updater::ReleaseManifestPlatform;

    fn release(version: &str, keys: &[&str]) -> RemoteRelease {
        let platforms: HashMap<String, ReleaseManifestPlatform> = keys
            .iter()
            .map(|k| (k.to_string(), ReleaseManifestPlatform { url: "https://example.com/f".parse().unwrap(), signature: "s".into() }))
            .collect();
        RemoteRelease { version: version.parse().unwrap(), notes: None, pub_date: None, data: RemoteReleaseInner::Static { platforms } }
    }

    #[test]
    fn reads_glibc_versions() {
        assert_eq!(parse_glibc("2.39"), Some((2, 39)));
        assert_eq!(parse_glibc("2.35"), Some((2, 35)));
        assert_eq!(parse_glibc("2.41.9000"), Some((2, 41)));
        assert_eq!(parse_glibc("2.40-rc1"), Some((2, 40)));
        assert_eq!(parse_glibc("garbage"), None);
    }

    #[test]
    fn only_an_appimage_on_glibc_2_39_or_later_asks_for_the_newer_build() {
        assert_eq!(choose(true, Some((2, 39))), Some(NEWER_KEY));
        assert_eq!(choose(true, Some((2, 41))), Some(NEWER_KEY));
        assert_eq!(choose(true, Some((3, 0))), Some(NEWER_KEY));
        // Ubuntu 22.04, Debian 12, Leap 15: the usual key, the older-systems file.
        assert_eq!(choose(true, Some((2, 35))), None);
        assert_eq!(choose(true, Some((2, 36))), None);
        assert_eq!(choose(true, Some((2, 38))), None);
        // Unknown C library: never the build that may not start.
        assert_eq!(choose(true, None), None);
        // A .deb or .rpm keeps its own key.
        assert_eq!(choose(false, Some((2, 41))), None);
    }

    /// What the plugin's comparator does with `current` and a manifest.
    fn update(current: &str, found: &RemoteRelease, older: bool, asks: bool) -> bool {
        let current = release(current, &[]).version;
        is_update(&current, &found.version, has_newer(found), older, asks)
    }

    #[test]
    fn a_newer_release_is_always_an_update() {
        for (older, asks) in [(false, false), (false, true), (true, false), (true, true)] {
            assert!(update("0.4.3", &release("0.4.4", &[USUAL_KEY, NEWER_KEY]), older, asks));
            assert!(update("0.4.3", &release("0.4.4", &[USUAL_KEY]), older, asks));
            assert!(!update("0.4.3", &release("0.4.2", &[USUAL_KEY, NEWER_KEY]), older, asks));
        }
    }

    #[test]
    fn the_older_build_on_a_newer_system_moves_over_at_its_own_version() {
        assert!(update("0.4.3", &release("0.4.3", &[USUAL_KEY, NEWER_KEY]), true, true));
        // Preview versions too.
        assert!(update("0.4.3-preview.11", &release("0.4.3-preview.11", &[USUAL_KEY, NEWER_KEY]), true, true));
    }

    #[test]
    fn nothing_reinstalls_its_own_version() {
        let both = release("0.4.3", &[USUAL_KEY, NEWER_KEY]);
        // The newer build itself, on any system.
        assert!(!update("0.4.3", &both, false, true));
        // The older build on an older system: it asked for the usual key.
        assert!(!update("0.4.3", &both, true, false));
        // A manifest from before the split, asked again by the usual key after the newer
        // one was not there.
        assert!(!update("0.4.3", &release("0.4.3", &[USUAL_KEY]), true, true));
        // A .deb (no AppImage at all).
        assert!(!update("0.4.3", &both, false, false));
    }

    /// The shell falls back by these names (src/lib/updates.ts); the workflows write them.
    #[test]
    fn the_shell_and_the_workflows_use_the_same_keys() {
        let shell = include_str!("../../src/lib/updates.ts");
        assert!(shell.contains(&format!("NEWER_APPIMAGE_KEY = '{NEWER_KEY}'")));
        assert!(shell.contains(&format!("USUAL_APPIMAGE_KEY = '{USUAL_KEY}'")));
        for workflow in [include_str!("../../.github/workflows/preview-release.yml"), include_str!("../../.github/workflows/release.yml")] {
            assert!(workflow.contains(&format!("\"{NEWER_KEY}\"")), "a workflow does not write {NEWER_KEY}");
            assert!(workflow.contains(&format!("\"{USUAL_KEY}\"")));
        }
    }

    #[test]
    fn only_the_released_apps_update_themselves() {
        for (config, id) in [(include_str!("../tauri.conf.json"), "to.kryo.desktop"), (include_str!("../tauri.preview.conf.json"), "to.kryo.desktop.preview")] {
            assert!(config.contains(&format!("\"identifier\": \"{id}\"")), "{id} is not what is released any more");
            assert!(may_update(false, id));
            assert!(!may_update(true, id));
        }
        for id in ["to.kryo.desktop.dev", "to.kryo.desktop.devkdn", "to.kryo.desktop.perf035", ""] {
            assert!(!may_update(false, id), "{id}");
        }
    }

    /// Its installer would go over the released app on this PC.
    #[cfg(debug_assertions)]
    #[test]
    fn a_dev_build_never_finds_an_update() {
        use std::io::{Read, Write};
        use tauri_plugin_updater::UpdaterExt;
        let found = |plugin| {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url: url::Url = format!("http://{}/latest.json", listener.local_addr().unwrap()).parse().unwrap();
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                let _ = socket.read(&mut [0u8; 8192]).unwrap();
                let body = r#"{"version":"99.0.0","platforms":{"test":{"url":"https://example.com/f","signature":"s"}}}"#;
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            });
            let mut context = tauri::test::mock_context(tauri::test::noop_assets());
            context.config_mut().plugins.0.insert("updater".into(), serde_json::json!({ "pubkey": "unused" }));
            let app = tauri::test::mock_builder().plugin(plugin).build(context).unwrap();
            let updater = app.updater_builder().target("test").endpoints(vec![url]).unwrap().build().unwrap();
            let found = tauri::async_runtime::block_on(updater.check()).unwrap();
            server.join().unwrap();
            found.map(|u| u.version)
        };
        // The same answer is an update to the plugin as it comes.
        assert_eq!(found(tauri_plugin_updater::Builder::new().build()).as_deref(), Some("99.0.0"));
        assert_eq!(found(updater_plugin()), None);
    }

    #[test]
    fn a_missing_newer_entry_is_recognised_by_its_key() {
        let e = format!("the platform `{NEWER_KEY}` was not found in the response `platforms` object");
        assert!(newer_key_missing(&e));
        assert!(!newer_key_missing("the platform `linux-x86_64-appimage` was not found"));
        assert!(!newer_key_missing("error sending request"));
    }
}
