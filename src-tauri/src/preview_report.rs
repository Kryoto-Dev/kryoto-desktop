//! The Report button in Kryoto Desktop Preview (src/shell/PreviewReport.tsx;
//! kryo.to docs/preview.md): a picture of the window taken when it is pressed,
//! and the report sent to the Kryoto Preview as the account signed in to the
//! Store, with its files.
//!
//! Through here rather than from the page because the shell cannot reach
//! preview.kryo.to with the Store's sign-in, and the picture has to include the
//! Store, which is a web view of its own that only the window's own drawing has.

use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::AppHandle;
#[cfg(windows)]
use tauri::Manager;

use crate::community_offer::Kryo;

const MAX_FILE: usize = 25 * 1024 * 1024;

/// The window as it is now, as a base64 PNG. Windows only (`PrintWindow`, which
/// draws the Store's web view too); elsewhere `None` and the reporter adds their own.
#[tauri::command(async)]
pub fn preview_report_screenshot(app: AppHandle) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        if crate::system::EXITING.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(None);
        }
        let Some(window) = app.get_window("main") else { return Ok(None) };
        let Some(hwnd) = crate::logging::quietly(|| window.hwnd().ok()).flatten() else {
            return Ok(None);
        };
        Ok(kryoto_repair::window_capture::capture_window_png(hwnd.0 as usize).map(|png| base64::engine::general_purpose::STANDARD.encode(png)))
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Ok(None)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportFile {
    name: String,
    mime: String,
    /// The file, base64.
    data: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewReport {
    kind: String,
    what: String,
    steps: Option<String>,
    /// Where in the app it happened: the tab, or the Store page.
    page: Option<String>,
    files: Vec<ReportFile>,
}

#[derive(Debug, PartialEq, Eq)]
enum SendError {
    /// Permanent validation failure (bad/empty/oversized file): never retry.
    Permanent(String),
    /// Auth, network or server-side failure: keep queued for the next sign-in.
    Transient(String),
}

impl SendError {
    fn message(self) -> String {
        match self {
            Self::Permanent(m) | Self::Transient(m) => m,
        }
    }
}

/// Validate one report's attachments before touching the network. Pure, for tests.
fn decode_attachments(files: &[ReportFile]) -> Result<Vec<(&ReportFile, Vec<u8>)>, SendError> {
    let mut out = Vec::new();
    for f in files.iter().take(5) {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(f.data.as_bytes())
            .map_err(|_| SendError::Permanent(format!("{} could not be read.", f.name)))?;
        if bytes.is_empty() {
            return Err(SendError::Permanent(format!("{} is empty.", f.name)));
        }
        if bytes.len() > MAX_FILE {
            return Err(SendError::Permanent(format!("{} is larger than 25 MB.", f.name)));
        }
        out.push((f, bytes));
    }
    Ok(out)
}

/// Send a report: each file up first (kryo.to hands out an upload address,
/// as for a comment's attachments), then the report naming them.
#[tauri::command(async)]
pub async fn preview_report_send(app: AppHandle, report: NewReport) -> Result<serde_json::Value, String> {
    send(&app, report).await.map_err(SendError::message)
}

async fn send(app: &AppHandle, report: NewReport) -> Result<serde_json::Value, SendError> {
    let decoded = decode_attachments(&report.files)?;
    let kryo = Kryo::new(app).map_err(SendError::Transient)?;
    let put = crate::net::builder().timeout(Duration::from_secs(120)).build().map_err(|e| SendError::Transient(e.to_string()))?;
    let mut ids = Vec::new();
    for (f, bytes) in decoded {
        let prepared = kryo
            .call(reqwest::Method::POST, "/api/preview/reports/attachments", Some(json!({ "name": f.name, "type": f.mime, "size": bytes.len() })))
            .await
            .map_err(SendError::Transient)?
            .ok_or_else(|| SendError::Transient("Reports are not open on this site.".into()))?;
        let (Some(id), Some(url)) = (prepared["id"].as_str(), prepared["uploadUrl"].as_str()) else {
            return Err(SendError::Transient("kryo.to did not give an upload address.".into()));
        };
        let res = put
            .put(url)
            .header("content-type", f.mime.as_str())
            .body(bytes)
            .send()
            .await
            .map_err(|e| SendError::Transient(format!("Uploading {} failed: {e}", f.name)))?;
        if !res.status().is_success() {
            return Err(SendError::Transient(format!("Uploading {} failed ({}).", f.name, res.status())));
        }
        ids.push(id.to_string());
    }
    let context = json!({
        "app": "desktop",
        "version": crate::channel::version(),
        "os": match std::env::consts::OS { "windows" => "Windows", "linux" => "Linux", "macos" => "macOS", other => other },
        "page": report.page.unwrap_or_default(),
        "build": option_env!("KRYOTO_BUILD").unwrap_or(""),
    });
    kryo.call(
        reqwest::Method::POST,
        "/api/preview/reports",
        Some(json!({ "kind": report.kind, "what": report.what, "steps": report.steps.unwrap_or_default(), "attachments": ids, "context": context })),
    )
    .await
    .map_err(SendError::Transient)?
    .ok_or_else(|| SendError::Transient("Reports are not open on this site.".to_string()))
}

/* ── Signed out ──────────────────────────────────────────── */

/// Where reports made while signed out wait for a sign-in.
fn queue_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    use tauri::Manager as _;
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("preview-reports"))
}

/// The one line kryo.to's error reports keep of a report made signed out.
pub fn signed_out_line(report: &NewReport, contact: Option<&str>) -> String {
    let clip = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    let mut line = format!("Preview {} while signed out: {}", if report.kind == "idea" { "idea" } else { "bug" }, clip(report.what.trim(), 1200));
    if let Some(steps) = report.steps.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        line.push_str(&format!(" | steps: {}", clip(steps, 800)));
    }
    if let Some(page) = report.page.as_deref().filter(|s| !s.is_empty()) {
        line.push_str(&format!(" | page: {}", clip(page, 120)));
    }
    if let Some(contact) = contact.map(str::trim).filter(|s| !s.is_empty()) {
        line.push_str(&format!(" | contact: {}", clip(contact, 120)));
    }
    if !report.files.is_empty() {
        line.push_str(&format!(" | {} file(s) kept on the PC, sent with the account once signed in", report.files.len()));
    }
    line
}

/// A report from someone who is not signed in (sign-in itself may be what is
/// broken). The Preview's report queue takes only accounts, so: the words go
/// at once to kryo.to's error reports (Admin > Desktop reports, scope
/// `preview-report`) with this PC's diagnostic id and the contact line given,
/// and the whole report, pictures included, waits on this PC and goes to
/// Admin > Preview by itself after the next sign-in (`preview_report_flush`).
/// Answers the diagnostic id, which the form shows.
#[tauri::command(async)]
pub async fn preview_report_signed_out(app: AppHandle, report: NewReport, contact: Option<String>) -> Result<serde_json::Value, String> {
    let dir = queue_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let line = signed_out_line(&report, contact.as_deref());
    std::fs::write(dir.join(format!("{at}.json")), serde_json::to_vec(&report).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let id = crate::logging::install_id(&app);
    // kryo.to itself: preview.kryo.to lets nothing in without a member's
    // sign-in. The same database either way.
    let body = json!({
        "installId": id,
        "version": crate::channel::version(),
        "os": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        "account": null,
        "entries": [{ "at": (at / 1000) as u64, "level": "error", "scope": "preview-report", "message": line }],
    });
    let sent = async {
        let client = crate::net::builder()
            .user_agent(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| e.to_string())?;
        let res = client.post(format!("{}/api/desktop/reports", crate::logging::REPORTS_ORIGIN)).json(&body).send().await.map_err(|e| e.to_string())?;
        if res.status().is_success() { Ok(()) } else { Err(format!("kryo.to answered {}", res.status().as_u16())) }
    }
    .await;
    if let Err(e) = &sent {
        crate::logging::warn("preview", &format!("a signed-out report could not be sent yet ({e}); it waits for the next sign-in"));
    }
    Ok(json!({ "id": id, "sent": sent.is_ok() }))
}

/// Serialises `preview_report_flush` so concurrent calls never submit the same
/// queued report twice before the first unlinks it.
static FLUSH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// After a sign-in: the reports made while signed out go to Admin > Preview
/// as this account, pictures included. Answers how many went.
#[tauri::command(async)]
pub async fn preview_report_flush(app: AppHandle) -> Result<u32, String> {
    let _guard = FLUSH_LOCK.lock().await;
    let Ok(dir) = queue_dir(&app) else { return Ok(0) };
    let Ok(list) = std::fs::read_dir(&dir) else { return Ok(0) };
    let mut files: Vec<_> = list.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    let mut sent = 0;
    for file in files {
        let Some(report) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<NewReport>(&b).ok()) else {
            let _ = std::fs::remove_file(&file);
            continue;
        };
        match send(&app, report).await {
            Ok(_) => {
                let _ = std::fs::remove_file(&file);
                sent += 1;
            }
            // Permanently unsendable (corrupt/empty/oversized attachment): drop
            // it so later queued reports are not blocked forever.
            Err(SendError::Permanent(e)) => {
                crate::logging::warn("preview", &format!("dropping unsendable queued report ({e})"));
                let _ = std::fs::remove_file(&file);
            }
            // Not signed in after all, or kryo.to busy: the next sign-in tries again.
            Err(SendError::Transient(e)) => {
                crate::logging::warn("preview", &format!("a report made while signed out is still waiting: {e}"));
                break;
            }
        }
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signed_out_report_says_what_and_how_to_reach_them() {
        let r = NewReport { kind: "bug".into(), what: "Sign in shows nothing".into(), steps: Some("Open the app".into()), page: Some("sign-in".into()), files: vec![ReportFile { name: "screenshot.png".into(), mime: "image/png".into(), data: String::new() }] };
        let line = signed_out_line(&r, Some("discord: tester"));
        assert_eq!(line, "Preview bug while signed out: Sign in shows nothing | steps: Open the app | page: sign-in | contact: discord: tester | 1 file(s) kept on the PC, sent with the account once signed in");
        let idea = NewReport { kind: "idea".into(), what: "x".repeat(5000), steps: None, page: None, files: vec![] };
        assert!(signed_out_line(&idea, None).chars().count() < 1300);
    }

    #[test]
    fn empty_and_corrupt_attachments_are_permanent_errors_with_clear_messages() {
        let empty = [ReportFile { name: "blank.png".into(), mime: "image/png".into(), data: String::new() }];
        assert_eq!(decode_attachments(&empty).unwrap_err(), SendError::Permanent("blank.png is empty.".into()));
        let bad = [ReportFile { name: "bad.png".into(), mime: "image/png".into(), data: "%%%".into() }];
        assert_eq!(decode_attachments(&bad).unwrap_err(), SendError::Permanent("bad.png could not be read.".into()));
        let ok = [ReportFile { name: "ok.png".into(), mime: "image/png".into(), data: base64::engine::general_purpose::STANDARD.encode(b"hi") }];
        assert_eq!(decode_attachments(&ok).unwrap()[0].1, b"hi");
    }
}

/// The Kryoto Preview round this account is in now (`/api/preview/me`), for
/// the Preview welcome (src/shell/PreviewWelcome.tsx): its id, title, page,
/// what to test (staff's rich text from Admin > Preview) and the Kryos an
/// accepted report earns. `null` when there is none, or nobody
/// is signed in (the welcome then goes by the app's version, without a number).
#[tauri::command(async)]
pub async fn preview_round(app: AppHandle) -> Result<serde_json::Value, String> {
    let Ok(kryo) = Kryo::new(&app) else { return Ok(serde_json::Value::Null) };
    let me = kryo.call(reqwest::Method::GET, "/api/preview/me", None).await?.unwrap_or(serde_json::Value::Null);
    let live = me["campaigns"].as_array().and_then(|list| list.iter().find(|c| c["live"].as_bool() == Some(true)).cloned());
    Ok(live
        .map(|c| json!({ "id": c["id"], "slug": c["slug"], "title": c["title"], "body": c["body"], "rewardKryos": c["rewardKryos"], "endsAt": c["endsAt"] }))
        .unwrap_or(serde_json::Value::Null))
}

/// What this account sent and what staff decided, for the Yours tab.
#[tauri::command(async)]
pub async fn preview_reports_mine(app: AppHandle) -> Result<serde_json::Value, String> {
    let kryo = Kryo::new(&app)?;
    Ok(kryo.call(reqwest::Method::GET, "/api/preview/reports", None).await?.unwrap_or(json!({ "reports": [] })))
}
