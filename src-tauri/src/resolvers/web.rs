//! Any other web link. Asked once, like a browser would: when what comes back
//! is a file, that is the download; when it is a page (a GitHub release, a
//! developer's site), the page opens in the mirror window, shown, and the
//! download the person starts there is taken over (`browser.rs`).

use super::{browser, Resolved, UA};
use reqwest::header::{HeaderMap, CONTENT_DISPOSITION, CONTENT_RANGE, CONTENT_TYPE};
use std::collections::HashMap;
use tauri::{AppHandle, Runtime};

pub async fn resolve<R: Runtime>(app: &AppHandle<R>, url: &str, host: &str) -> Result<Resolved, String> {
    // A GitHub release page lists every system's file, the Linux ones first
    // (alphabetical): players on Windows took the AppImage, which Windows
    // then would not start (KB-0413). The file for this system is picked
    // from the release itself; only when none fits does the page open.
    if let Some(api) = github_release_api(url) {
        match github_asset(&api).await {
            Ok(file) => return Ok(file),
            Err(e) => crate::logging::warn("resolver", &format!("GitHub release: {e}; opening its page")),
        }
    }
    match file_at(url).await {
        Some(file) => Ok(file),
        None => browser::solve(app, url, host, browser::Mode::Open).await,
    }
}

/// The GitHub API address of the release a `github.com/<owner>/<repo>/releases`
/// page shows: `/releases`, `/releases/latest` or `/releases/tag/<tag>`.
fn github_release_api(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    if !u.host_str()?.eq_ignore_ascii_case("github.com") {
        return None;
    }
    let parts: Vec<&str> = u.path_segments()?.filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        [owner, repo, "releases"] | [owner, repo, "releases", "latest"] => Some(format!("https://api.github.com/repos/{owner}/{repo}/releases/latest")),
        [owner, repo, "releases", "tag", tag] => Some(format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{tag}")),
        _ => None,
    }
}

async fn github_asset(api: &str) -> Result<Resolved, String> {
    let res = super::client(true)
        .get(api)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("no answer ({})", crate::logging::why(&e)))?;
    if !res.status().is_success() {
        return Err(format!("answered {}", res.status().as_u16()));
    }
    let json: serde_json::Value = res.json().await.map_err(|_| "unreadable answer".to_string())?;
    let assets: Vec<(String, String, Option<u64>)> = json["assets"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| Some((x["name"].as_str()?.to_string(), x["browser_download_url"].as_str()?.to_string(), super::num(x.get("size")))))
                .collect()
        })
        .unwrap_or_default();
    let names: Vec<&str> = assets.iter().map(|(n, _, _)| n.as_str()).collect();
    let i = pick_asset(&names, cfg!(windows)).ok_or_else(|| format!("no file for this system among {}", names.join(", ")))?;
    let (name, link, size) = assets[i].clone();
    Ok(Resolved {
        url: link,
        file_name: Some(name),
        size,
        headers: HashMap::from([("User-Agent".into(), UA.into())]),
        connections: 4,
    })
}

/// The release file for this system: on Windows its installer (`-setup.exe`,
/// then `.msi`, then any `.exe`), on Linux the AppImage, which runs on every
/// distribution. Checksums and signatures are never the file.
fn pick_asset(names: &[&str], windows: bool) -> Option<usize> {
    let lower: Vec<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
    let arm = |n: &str| n.contains("arm64") || n.contains("aarch64");
    let wanted: &[&str] = if windows { &["-setup.exe", ".msi", ".exe"] } else { &[".appimage"] };
    wanted.iter().find_map(|end| lower.iter().position(|n| n.ends_with(end) && !arm(n)))
}

/// The file at `url`, when it is one. A page, an error or no answer is `None`:
/// the page is opened instead, where whatever went wrong can be seen.
async fn file_at(url: &str) -> Option<Resolved> {
    let res = super::client(true).get(url).header("Range", "bytes=0-0").send().await.ok()?;
    if !res.status().is_success() || !is_file(res.headers()) {
        return None;
    }
    let headers = res.headers();
    let size = headers
        .get(CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit('/').next())
        .and_then(|total| total.trim().parse::<u64>().ok())
        .or_else(|| (res.status().as_u16() == 200).then(|| res.content_length()).flatten());
    let file_name = headers
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(disposition_name)
        .or_else(|| super::last_segment(res.url().as_str()));
    Some(Resolved {
        // The link as given, not where it led: a redirect to a signed address
        // runs out, and the link is asked again when the download resumes.
        url: url.to_string(),
        file_name,
        size: size.filter(|s| *s > 0),
        headers: HashMap::from([("User-Agent".into(), UA.into())]),
        connections: 4,
    })
}

/// Whether an answer is a file rather than something for a browser to show.
fn is_file(headers: &HeaderMap) -> bool {
    let header = |name: reqwest::header::HeaderName| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if header(CONTENT_DISPOSITION).starts_with("attachment") {
        return true;
    }
    let kind = header(CONTENT_TYPE);
    let kind = kind.split(';').next().unwrap_or("").trim();
    // No type says nothing either way, and a page shows what it is.
    !(kind.is_empty()
        || kind.starts_with("text/")
        || matches!(kind, "application/json" | "application/xml" | "application/xhtml+xml" | "application/javascript"))
}

/// The file name a `Content-Disposition` gives, `filename*=` first.
fn disposition_name(value: &str) -> Option<String> {
    let mut plain = None;
    for part in value.split(';').map(str::trim) {
        let Some((key, val)) = part.split_once('=') else { continue };
        let val = val.trim().trim_matches('"');
        match key.trim().to_ascii_lowercase().as_str() {
            "filename*" => {
                let encoded = val.split_once("''").map_or(val, |(_, rest)| rest);
                let name = percent_encoding::percent_decode_str(encoded).decode_utf8_lossy().to_string();
                if !name.is_empty() {
                    return Some(name);
                }
            }
            "filename" if !val.is_empty() => plain = Some(val.to_string()),
            _ => {}
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    fn headers(pairs: &[(reqwest::header::HeaderName, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(k.clone(), HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn files_are_told_from_pages() {
        assert!(is_file(&headers(&[(CONTENT_TYPE, "application/octet-stream")])));
        assert!(is_file(&headers(&[(CONTENT_TYPE, "application/x-msdownload")])));
        assert!(is_file(&headers(&[(CONTENT_TYPE, "text/html"), (CONTENT_DISPOSITION, "attachment; filename=a.zip")])));
        assert!(!is_file(&headers(&[(CONTENT_TYPE, "text/html; charset=utf-8")])));
        assert!(!is_file(&headers(&[(CONTENT_TYPE, "application/json")])));
        assert!(!is_file(&headers(&[])));
    }

    /// KB-0413: the Minecraft launcher's release, as GitHub lists it.
    #[test]
    fn a_github_release_gives_the_file_for_this_system() {
        let names = [
            "Kryoto-Minecraft-Launcher_0.1.6_amd64.AppImage",
            "Kryoto-Minecraft-Launcher_0.1.6_amd64.AppImage.sha256",
            "Kryoto-Minecraft-Launcher_0.1.6_amd64.AppImage.sig",
            "Kryoto-Minecraft-Launcher_0.1.6_amd64.deb",
            "Kryoto-Minecraft-Launcher_0.1.6_x64-setup.exe",
            "Kryoto-Minecraft-Launcher_0.1.6_x64-setup.exe.sig",
            "Kryoto-Minecraft-Launcher_0.1.6_x86_64.rpm",
            "latest.json",
        ];
        assert_eq!(pick_asset(&names, true), Some(4));
        assert_eq!(pick_asset(&names, false), Some(0));
        assert_eq!(pick_asset(&["a.msi", "a_arm64-setup.exe", "a_x64-setup.exe"], true), Some(2));
        assert_eq!(pick_asset(&["only.deb", "only.AppImage.sig"], false), None);
        assert_eq!(pick_asset(&["notes.txt"], true), None);
    }

    #[test]
    fn github_release_pages_are_known() {
        let api = |u: &str| github_release_api(u);
        assert_eq!(api("https://github.com/Kryoto-Dev/kryoto-minecraft-launcher/releases/latest").as_deref(), Some("https://api.github.com/repos/Kryoto-Dev/kryoto-minecraft-launcher/releases/latest"));
        assert_eq!(api("https://github.com/o/r/releases/").as_deref(), Some("https://api.github.com/repos/o/r/releases/latest"));
        assert_eq!(api("https://github.com/o/r/releases/tag/v1.2").as_deref(), Some("https://api.github.com/repos/o/r/releases/tags/v1.2"));
        assert_eq!(api("https://github.com/o/r/releases/download/v1/a.exe"), None);
        assert_eq!(api("https://github.com/o/r"), None);
        assert_eq!(api("https://example.com/o/r/releases/latest"), None);
    }

    #[test]
    fn disposition_names() {
        assert_eq!(disposition_name("attachment; filename=Setup.exe").as_deref(), Some("Setup.exe"));
        assert_eq!(disposition_name(r#"attachment; filename="My Game.zip""#).as_deref(), Some("My Game.zip"));
        assert_eq!(
            disposition_name("attachment; filename=\"x.zip\"; filename*=UTF-8''Caf%C3%A9.zip").as_deref(),
            Some("Café.zip")
        );
        assert_eq!(disposition_name("inline"), None);
    }
}
