//! The client's log, and the error reports that go to kryo.to.
//!
//! Everything notable goes to `logs/kryoto-desktop.log` in the app's data
//! folder - one line each, `time LEVEL scope message` - which Settings > Logs
//! shows and can open. Errors and crashes are also queued and sent to
//! kryo.to's `/api/desktop/reports` every minute (unless the player turned
//! that off), where staff see them grouped by version and message.
//!
//! A panic writes itself to the log and to `last-crash.txt` before the process
//! goes; the next start reports it, since a crashing process cannot be trusted
//! to finish a network request.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, Runtime};

const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
const MAX_QUEUED: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub at: u64,
    pub level: String,
    pub scope: String,
    pub message: String,
}

struct Logger {
    dir: PathBuf,
    queue: Mutex<Vec<Entry>>,
    account: Mutex<Option<String>>,
    file_lock: Mutex<()>,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// `2026-09-25 14:03:07Z` from unix seconds, without a date crate.
pub fn stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", rem / 3600, (rem % 3600) / 60, rem % 60)
}

fn log_path(dir: &std::path::Path) -> PathBuf {
    dir.join("kryoto-desktop.log")
}

/// The last few things the window loop handled (a window event, a tray
/// click, a menu pick), for a crash report: short labels, never content.
static TRAIL: Mutex<std::collections::VecDeque<&'static str>> = Mutex::new(std::collections::VecDeque::new());
const TRAIL_LEN: usize = 8;

/// Note one step of the window loop, for the next crash report.
pub fn step(what: &'static str) {
    if let Ok(mut t) = TRAIL.try_lock() {
        if t.len() == TRAIL_LEN {
            t.pop_front();
        }
        t.push_back(what);
    }
}

fn trail() -> String {
    TRAIL.try_lock().map(|t| t.iter().copied().collect::<Vec<_>>().join(" > ")).unwrap_or_default()
}

/// Start logging. Call once, first thing in `setup`.
pub fn init<R: Runtime>(app: &AppHandle<R>) {
    let dir = app
        .path()
        .app_data_dir()
        .map(|d| d.join("logs"))
        .unwrap_or_else(|_| std::env::temp_dir().join("kryoto-desktop-logs"));
    let _ = std::fs::create_dir_all(&dir);
    let _ = LOGGER.set(Logger {
        dir: dir.clone(),
        queue: Mutex::new(Vec::new()),
        account: Mutex::new(None),
        file_lock: Mutex::new(()),
    });

    // A crash from last time, reported now that there is a process to do it.
    let crash = dir.join("last-crash.txt");
    if let Ok(text) = std::fs::read_to_string(&crash) {
        queue(Entry { at: now(), level: "crash".into(), scope: "panic".into(), message: text });
        let _ = std::fs::remove_file(crash);
    }

    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A panic `quietly` catches is not a crash: logged, never reported as one.
        if QUIET.with(|q| q.get()) {
            write_line("warn", "panic", &format!("caught: {info}"));
            return;
        }
        let location = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into());
        // What the window loop was doing just before (KB-0370: tao's
        // "event handler is re-entrant" comes with no stack of ours).
        let trail = trail();
        let text = if trail.is_empty() {
            format!("v{} {payload}{location}", crate::channel::version())
        } else {
            format!("v{} {payload}{location} (just before: {trail})", crate::channel::version())
        };
        write_line("crash", "panic", &text);
        if let Some(l) = LOGGER.get() {
            let _ = std::fs::write(l.dir.join("last-crash.txt"), &text);
        }
        previous(info);
    }));

    info("app", &format!("Kryoto Desktop {} started on {}", crate::channel::version(), std::env::consts::OS));
    // What a report about this PC needs to be read without asking the player:
    // the system, the web view the Store runs in, and whether a proxy is set
    // (the app follows the system's, as the web view does).
    let proxy = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
        .iter()
        .find(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()))
        .map(|k| format!("{k} set"))
        .unwrap_or_else(|| "no proxy variable".into());
    info(
        "app",
        &format!(
            "system: {} {} ({}), web view {}, {proxy}",
            sysinfo::System::name().unwrap_or_default(),
            sysinfo::System::long_os_version().unwrap_or_default(),
            std::env::consts::ARCH,
            tauri::webview_version().unwrap_or_else(|e| format!("unknown ({e})")),
        ),
    );
    // Which of the two AppImages this is, and which one it updates to (update_target.rs).
    if let Some(line) = crate::update_target::describe() {
        info("update", &line);
    }
}

thread_local! {
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f`, and a panic inside it is `None` instead of the app going down.
/// For Tauri calls that panic rather than fail when the event loop is gone
/// (`cookies_for_url` unwraps its answer: KB-0419's RecvError while closing).
pub fn quietly<T>(f: impl FnOnce() -> T) -> Option<T> {
    QUIET.with(|q| q.set(true));
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok();
    QUIET.with(|q| q.set(false));
    out
}

fn write_line(level: &str, scope: &str, message: &str) {
    let Some(l) = LOGGER.get() else { return };
    let _guard = l.file_lock.lock();
    let path = log_path(&l.dir);
    if std::fs::metadata(&path).map(|m| m.len() > MAX_LOG_BYTES).unwrap_or(false) {
        let _ = std::fs::rename(&path, l.dir.join("kryoto-desktop.1.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let one_line = message.replace('\n', " | ");
        let _ = writeln!(f, "{} {:<5} {scope}: {one_line}", stamp(now()), level.to_uppercase());
    }
}

fn queue(mut entry: Entry) {
    entry.message = redact_report(&entry.message).chars().take(4000).collect();
    if let Some(l) = LOGGER.get() {
        if let Ok(mut q) = l.queue.lock() {
            if q.len() < MAX_QUEUED {
                q.push(entry);
            }
        }
    }
}

/// Redact at the outbound queue boundary, including recovered panic records.
pub(crate) fn redact_report(message: &str) -> String {
    static URLS: OnceLock<regex::Regex> = OnceLock::new();
    static FIELDS: OnceLock<regex::Regex> = OnceLock::new();
    static BEARER: OnceLock<regex::Regex> = OnceLock::new();
    static COOKIES: OnceLock<regex::Regex> = OnceLock::new();
    let urls = URLS.get_or_init(|| regex::Regex::new(r#"(?i)https?://[^\s<>\"']+"#).expect("report URL regex"));
    let fields = FIELDS.get_or_init(|| regex::Regex::new(r#"(?i)\b(password|token|secret|api[_-]?key|authorization)"?\s*[:=]\s*(?:"[^"]*"|'[^']*'|[^\s,;]+)"#).expect("report field regex"));
    let bearer = BEARER.get_or_init(|| regex::Regex::new(r"(?i)\bbearer\s+[^\s,;]+").expect("report bearer regex"));
    let cookies = COOKIES.get_or_init(|| regex::Regex::new(r#"(?i)\bcookie"?\s*[:=][^\r\n]*"#).expect("report cookie regex"));
    let mut text = urls.replace_all(message, |captures: &regex::Captures<'_>| {
        let Ok(mut url) = url::Url::parse(&captures[0]) else { return "[redacted URL]".to_string() };
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_query(None);
        url.set_fragment(None);
        if url.path().starts_with("/d/") { url.set_path("/d/[redacted]"); }
        url.to_string()
    }).into_owned();
    text = bearer.replace_all(&text, "Bearer [redacted]").into_owned();
    text = fields.replace_all(&text, "$1=[redacted]").into_owned();
    text = cookies.replace_all(&text, "Cookie: [redacted]").into_owned();
    // The player's own games (not on kryo.to) by name and folder: longest
    // first, so a folder goes before the title inside it.
    if let Ok(private) = PRIVATE.lock() {
        for value in private.iter() {
            text = text.replace(value.as_str(), "[own game]").replace(&value.replace('\\', "/"), "[own game]");
        }
    }
    for name in ["USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA"] {
        if let Ok(value) = std::env::var(name) {
            if !value.is_empty() {
                text = text.replace(&value, "~").replace(&value.replace('\\', "/"), "~");
            }
        }
    }
    text
}

static PRIVATE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Names and folders of games kryo.to does not list, kept out of error
/// reports: a game Kryoto does not know stays on the PC (library.rs keeps
/// this current).
pub(crate) fn keep_private(mut values: Vec<String>) {
    values.retain(|v| v.chars().count() >= 3);
    values.sort_by_key(|v| std::cmp::Reverse(v.len()));
    values.dedup();
    if let Ok(mut private) = PRIVATE.lock() {
        *private = values;
    }
}

pub fn info(scope: &str, message: &str) {
    write_line("info", scope, message);
}

pub fn warn(scope: &str, message: &str) {
    write_line("warn", scope, message);
}

/// An error with every cause under it, and what it usually means in plain
/// words. reqwest says only "error sending request for url (...)" on its own;
/// the reason (a firewall closing the connection, a certificate an antivirus
/// put in, a name that did not resolve, a timeout) is in its sources, and
/// without it a report cannot say why kryo.to "could not be reached".
pub fn why<E: std::error::Error + ?Sized>(e: &E) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(cause) = source {
        let next = cause.to_string();
        if !text.contains(&next) {
            text.push_str(": ");
            text.push_str(&next);
        }
        source = cause.source();
    }
    match hint(&text) {
        Some(h) => format!("{text} [{h}]"),
        None => text,
    }
}

/// What a network or disk failure usually means on a player's PC.
fn hint(text: &str) -> Option<&'static str> {
    let t = text.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| t.contains(n));
    if has(&["os error 10053", "os error 10013", "os error 10054", "connection reset", "connection aborted", "forcibly closed"]) {
        Some("the connection was cut on the way: a network that blocks the site (internet provider, router, VPN) or security software")
    } else if has(&["unknownissuer", "handshakefailure", "handshake failure", "invalid peer certificate", "certificate verify failed", "invalidcertificate", "self signed", "self-signed"]) {
        Some("the secure connection was refused or not trusted: a network filter, HTTPS scanning or a company proxy in between")
    } else if has(&["dns error", "no such host", "failed to lookup", "name or service not known", "os error 11001", "temporary failure in name resolution"]) {
        Some("the name could not be looked up: DNS blocking by the internet provider, or no internet")
    } else if has(&["os error 10061", "connection refused"]) {
        Some("the server refused the connection")
    } else if has(&["timed out", "os error 10060", "deadline has elapsed"]) {
        Some("no answer in time: a slow connection or a network that drops the site")
    } else if has(&["os error 112", "no space left", "not enough space"]) {
        Some("the drive is full")
    } else if has(&["os error 5)", "access is denied", "permission denied"]) {
        Some("access denied: an antivirus or folder permissions")
    } else {
        None
    }
}

/// The browser's notice that a resize was carried to the next frame
/// ("ResizeObserver loop completed with undelivered notifications"): no
/// script failed and nothing was lost. It drowned out real crash reports
/// (KB-0251: 318 from 143 PCs in half a day), so it stays on this PC.
fn benign(message: &str) -> bool {
    message.trim_start().starts_with("ResizeObserver loop")
}

/// A network that blocks or filters kryo.to, as `hint` reads it: the
/// connection cut on the way, a certificate that is not the site's (a block
/// page answering in its place), or the name not looked up. Not a fault in this
/// app: the player is shown what to do (the Store's blocked screen, health.rs),
/// and it stays in this PC's log rather than being reported as an app error.
pub fn network_block(message: &str) -> bool {
    let t = message.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| t.contains(n));
    has(&["os error 10053", "os error 10054", "connection reset", "connection aborted", "forcibly closed"])
        || has(&["unknownissuer", "invalid peer certificate", "certificate verify failed", "invalidcertificate", "self signed", "self-signed"])
        || has(&["dns error", "no such host", "failed to lookup", "name or service not known", "os error 11001", "temporary failure in name resolution"])
}

/// Where error reports go: kryo.to, also from Kryoto Desktop Preview, whose
/// preview.kryo.to lets no request in without a member's sign-in (its
/// reports were refused with 403 and lost). The same database either way.
pub const REPORTS_ORIGIN: &str = "https://kryo.to";

fn reports_endpoint(settings: &crate::settings::Settings) -> String {
    let endpoint = crate::settings::catalog_endpoint(settings);
    if crate::channel::PREVIEW && endpoint == crate::settings::DEFAULT_CATALOG_ENDPOINT {
        REPORTS_ORIGIN.to_string()
    } else {
        endpoint
    }
}

/// Written to the log, and queued for kryo.to.
pub fn error(scope: &str, message: &str) {
    if benign(message) || network_block(message) {
        write_line("warn", scope, message);
        return;
    }
    write_line("error", scope, message);
    queue(Entry { at: now(), level: "error".into(), scope: scope.into(), message: message.into() });
}

/// Send what is queued. Keeps it on failure for the next attempt.
async fn flush<R: Runtime>(app: &AppHandle<R>) {
    let Some(l) = LOGGER.get() else { return };
    // Development builds do not report to kryo.to.
    let settings = crate::settings::load(app);
    if cfg!(debug_assertions) || !settings.send_reports {
        if let Ok(mut q) = l.queue.lock() {
            q.clear();
        }
        return;
    }
    let batch: Vec<Entry> = match l.queue.lock() {
        Ok(q) if !q.is_empty() => q.clone(),
        _ => return,
    };
    let body = serde_json::json!({
        "installId": install_id(app),
        "version": crate::channel::version(),
        "os": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        "account": l.account.lock().ok().and_then(|a| a.clone()),
        "entries": batch,
    });
    let endpoint = reports_endpoint(&settings);
    // kryo.to's name encrypted where that works (net.rs `kryoto_tls`, KB-0347):
    // a network that cuts the app's own requests would cut its reports too.
    let Ok(client) = crate::net::kryoto_tls(&endpoint, crate::net::builder())
        .user_agent(concat!("KryotoDesktop/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
        .build()
    else {
        return;
    };
    if let Ok(res) = client.post(format!("{endpoint}/api/desktop/reports")).json(&body).send().await {
        if res.status().is_success() {
            if let Ok(mut q) = l.queue.lock() {
                let sent = batch.len().min(q.len());
                q.drain(..sent);
            }
        }
    }
}

/// Every minute, and once shortly after start (for last run's crash).
pub fn start_reporter<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        loop {
            flush(&app).await;
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });
}

/// A random id for this install, so reports from one machine group together
/// without saying whose machine it is.
pub(crate) fn install_id<R: Runtime>(app: &AppHandle<R>) -> String {
    let Ok(dir) = app.path().app_data_dir() else { return "unknown".into() };
    let file = dir.join("install-id");
    if let Ok(id) = std::fs::read_to_string(&file) {
        if id.trim().len() >= 16 {
            return id.trim().to_string();
        }
    }
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        ^ ((std::process::id() as u128) << 64);
    let id = format!("{:032x}", seed.wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835));
    let _ = std::fs::write(&file, &id);
    id
}

/* ── commands ─────────────────────────────────────────────── */

/// The window's own errors: `window.onerror`, rejected promises, and the
/// failures the shell catches and wants on record.
#[tauri::command]
pub fn log_write(level: String, scope: String, message: String) {
    let scope: String = scope.chars().take(60).collect();
    match level.as_str() {
        "error" => error(&scope, &message),
        "warn" => warn(&scope, &message),
        _ => info(&scope, &message),
    }
}

/// Who is signed in, for the reports (so a problem can be followed up).
/// Set from what kryo.to itself reports, never from the shell.
pub fn set_account(account: Option<String>) {
    if let Some(l) = LOGGER.get() {
        if let Ok(mut a) = l.account.lock() {
            *a = account;
        }
    }
}

/// The last `lines` lines of the log, for Settings > Logs.
#[tauri::command(async)]
pub fn logs_tail(lines: usize) -> String {
    let Some(l) = LOGGER.get() else { return String::new() };
    let text = std::fs::read_to_string(log_path(&l.dir)).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines.clamp(1, 2000))..].join("\n")
}

#[tauri::command(async)]
pub fn logs_folder() -> String {
    LOGGER.get().map(|l| l.dir.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Send the queue now (Settings > Logs > Send report).
#[tauri::command]
pub async fn logs_send(app: AppHandle) -> Result<usize, String> {
    let queued = LOGGER.get().and_then(|l| l.queue.lock().ok().map(|q| q.len())).unwrap_or(0);
    flush(&app).await;
    let left = LOGGER.get().and_then(|l| l.queue.lock().ok().map(|q| q.len())).unwrap_or(0);
    if left > 0 && crate::settings::load(&app).send_reports {
        return Err("The selected endpoint did not take the report. It stays queued and is tried again every minute.".into());
    }
    Ok(queued - left)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// KB-0419: a Tauri call that panics while the app closes is caught, and
    /// the thread carries on reporting real panics afterwards.
    #[test]
    fn a_caught_panic_is_no_crash() {
        assert_eq!(quietly(|| 7), Some(7));
        assert_eq!(quietly(|| -> u32 { panic!("RecvError") }), None);
        assert!(!QUIET.with(|q| q.get()));
    }

    /// A network failure says its whole cause and what it usually means (2026-11-15:
    /// a player's log showed only "error sending request" while their network blocked kryo.to).
    #[test]
    fn a_failure_carries_its_causes_and_a_plain_hint() {
        #[derive(Debug)]
        struct E(&'static str, Option<Box<E>>);
        impl std::fmt::Display for E {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.0)
            }
        }
        impl std::error::Error for E {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                self.1.as_deref().map(|e| e as &(dyn std::error::Error + 'static))
            }
        }
        let cut = E("error sending request for url (https://kryo.to/api/health)", Some(Box::new(E("client error (Connect)", Some(Box::new(E("aborted (os error 10053)", None)))))));
        let text = super::why(&cut);
        assert!(text.starts_with("error sending request for url (https://kryo.to/api/health): client error (Connect): aborted (os error 10053)"));
        assert!(text.contains("a network that blocks the site"));
        assert!(super::why(&E("received fatal alert: HandshakeFailure", None)).contains("secure connection was refused"));
        assert!(super::why(&E("dns error: No such host is known. (os error 11001)", None)).contains("DNS blocking"));
        assert_eq!(super::why(&E("something else", None)), "something else");
    }

    /// A network that blocks kryo.to is the player's network, not an app error
    /// (46 installs on 0.3.11 reported these as errors): kept in the log only.
    #[test]
    fn a_blocked_network_is_not_an_app_error() {
        for message in [
            "kryo.to answers the Store but not this app's own requests: error sending request: invalid peer certificate: UnknownIssuer",
            "could not reach kryo.to: An existing connection was forcibly closed by the remote host. (os error 10054)",
            "dns error: No such host is known. (os error 11001)",
            "error trying to connect: failed to lookup address information: Name or service not known",
        ] {
            assert!(super::network_block(message), "{message}");
        }
        for message in ["TypeError: x is undefined", "operation timed out", "could not write the library: Access is denied. (os error 5)"] {
            assert!(!super::network_block(message), "{message}");
        }
    }

    /// KB-0251: from any window, however the page words its report.
    #[test]
    fn a_resize_carried_to_the_next_frame_is_not_reported() {
        assert!(super::benign("ResizeObserver loop completed with undelivered notifications. (:0:0)"));
        assert!(super::benign("ResizeObserver loop limit exceeded"));
        assert!(!super::benign("TypeError: x is undefined (index.js:1:2)"));
        assert!(!super::benign("unhandled: ResizeObserver loop in a promise is still a failure of ours"));
    }

    #[test]
    fn reports_never_name_the_players_own_games() {
        super::keep_private(vec![r"D:\Games\Lantern Rite".into(), "Lantern Rite".into(), "ab".into()]);
        let out = super::redact_report(r"Could not start D:\Games\Lantern Rite\LanternRite.exe: Lantern Rite failed (D:/Games/Lantern Rite) ab");
        assert!(!out.contains("Lantern Rite"), "{out}");
        assert!(out.contains("[own game]") && out.ends_with(" ab"), "{out}");
        super::keep_private(Vec::new());
    }

    #[test]
    fn outbound_reports_redact_credentials_and_signed_links() {
        let input = "GET https://user:pw@dl.kryo.to/d/signed-secret?token=query-secret#fragment Authorization: Bearer abc123 password=hunter2 api_key=secret456";
        let result = super::redact_report(input);
        for secret in ["user:pw", "signed-secret", "query-secret", "fragment", "abc123", "hunter2", "secret456"] {
            assert!(!result.contains(secret), "report retained {secret}: {result}");
        }
        assert!(result.contains("dl.kryo.to"));
        let result = super::redact_report(r#"{"password":"a secret with spaces", "token":"json-secret"}
Cookie: session=first-secret; refresh=second-secret"#);
        for secret in ["a secret", "json-secret", "first-secret", "second-secret"] { assert!(!result.contains(secret), "{result}"); }
    }
    #[test]
    fn stamps_read_as_dates() {
        assert_eq!(super::stamp(0), "1970-01-01 00:00:00Z");
        assert_eq!(super::stamp(1_790_345_000), "2026-09-25 14:03:20Z");
    }
}
