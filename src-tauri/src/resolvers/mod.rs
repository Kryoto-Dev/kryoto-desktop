//! Mirror resolvers: from a filehost's link to a file the download manager
//! can fetch.
//!
//! Ported from Union.Manifold's resolvers (MIT, github.com/fyiel/Union.Manifold),
//! which do this for the same hosts kryo.to mirrors to. Two kinds:
//!
//!  * API hosts answer a plain HTTP client with the file's real address:
//!    Pixeldrain, Gofile, Buzzheavier, MediaFire, FuckingFast. Catbox and
//!    FileDitch-style direct links need nothing at all.
//!  * Page hosts (Mocha, 1fichier, ...) only hand the file to a
//!    real browser, often after a check. Their page is opened in a hidden
//!    window of our own, the host's own download button is pressed, and the
//!    download it starts is taken over. If the check wants a person, the
//!    window is shown and waits for them. See `browser.rs`.
//!  * Any other web link: a file is fetched as it is; a page opens in that
//!    same window, shown, for the person to start the download there, and the
//!    download it starts is taken over the same way. See `web.rs`.
//!
//! Whatever comes back carries the headers the file wants (cookies, user
//! agent, referer) and how many connections the host tolerates.

mod browser;
pub mod filez;
#[cfg(windows)]
pub(crate) mod ublock;
mod buzzheavier;
pub(crate) mod gofile;
mod mediafire;
mod mocha;
mod pixeldrain;
mod simple;
mod web;

use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;
use tauri::{AppHandle, Runtime};

pub use browser::cancel as cancel_browser;
pub use browser::save_in_window;

/// The user agent resolvers present, a current desktop Chrome: hosts that
/// sniff for a browser get one, and it is replayed on the download itself.
pub const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// A file a mirror resolved to.
#[derive(Debug, Clone, Default)]
pub struct Resolved {
    pub url: String,
    pub file_name: Option<String>,
    pub size: Option<u64>,
    /// Sent with every request for the file.
    pub headers: HashMap<String, String>,
    /// How many connections the host is happy with.
    pub connections: u32,
}

/// What a mirror link is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A plain HTTP client can resolve it.
    Api,
    /// Only a browser can: a hidden window does it.
    Page,
    /// Already the file.
    Direct,
    /// A link no resolver knows: the file itself, or a page the person
    /// starts the download on.
    Web,
}

pub(crate) fn host_matches(url: &str, re: &Regex) -> bool {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).is_some_and(|h| re.is_match(&h))
}

pub(crate) fn hostname(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase())).unwrap_or_default()
}

/// Last non-empty path segment, percent-decoded.
pub(crate) fn last_segment(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    u.path_segments()?
        .rfind(|s| !s.is_empty())
        .map(|s| percent_encoding::percent_decode_str(s).decode_utf8_lossy().to_string())
}

/// A JSON number, or a number in a string.
pub(crate) fn num(v: Option<&serde_json::Value>) -> Option<u64> {
    let v = v?;
    let n = v
        .as_u64()
        .or_else(|| v.as_f64().map(|f| f as u64))
        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()).map(|f| f as u64))?;
    (n != 0).then_some(n)
}

/// Direct file hosts: the link is the file.
static DIRECT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(^|\.)(files\.catbox\.moe|litter\.catbox\.moe)$").unwrap());

/// Page hosts, by domain, and what stands in the way.
const PAGE_HOSTS: &[(&str, &str)] = &[
    #[cfg(windows)]
    ("vikingfile.com", "VikingFile"),
    #[cfg(windows)]
    ("vik1ngfile.site", "VikingFile"),
    ("mocha.my", "Mocha"),
    ("dropdrive.org", "DropDrive"),
    // DropDrive's API and pages while dropdrive.org is suspended.
    ("dropdrive.qsnetwork.dev", "DropDrive"),
    ("fileditch.com", "FileDitch"),
    ("fileditchfiles.me", "FileDitch"),
    ("fileditchfiles.st", "FileDitch"),
    ("1fichier.com", "1fichier"),
    ("akirabox.com", "AkiraBox"),
    ("qiwi.gg", "Qiwi"),
    ("datanodes.to", "DataNodes"),
    ("krakenfiles.com", "KrakenFiles"),
    ("send.cm", "Send.cm"),
];

pub(crate) fn domain_match(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|rest| rest.ends_with('.'))
}

fn page_host(url: &str) -> Option<&'static str> {
    let host = hostname(url);
    PAGE_HOSTS.iter().find(|(d, _)| domain_match(&host, d)).map(|(_, name)| *name)
}

/// Whether a link is one host's.
type LinkTest = fn(&str) -> bool;

/// The hosts a resolver answers for by their links, in the order `classify`
/// checks them, before the page hosts. `known_hosts` reads the names from
/// here too, so a host added or renamed here is one a player can rank.
const RESOLVED_HOSTS: &[(LinkTest, Kind, &str)] = &[
    // filez.stream: a file link with its key, fetched and decrypted here
    // (filez.rs). Without the key nothing can open it (see `never_opened`).
    (filez_link, Kind::Api, "filez.stream"),
    (pixeldrain::matches, Kind::Api, "Pixeldrain"),
    (gofile::matches, Kind::Api, "Gofile"),
    (buzzheavier::matches, Kind::Api, "Buzzheavier"),
    (mediafire::matches, Kind::Api, "MediaFire"),
    (simple::fuckingfast_matches, Kind::Api, "FuckingFast"),
    // Our own Mocha shares: dl.kryo.to signs a direct link (mocha.rs). Any
    // other Mocha link is a page host below.
    (mocha_share, Kind::Api, "Mocha"),
    (direct_link, Kind::Direct, "catbox"),
];

fn filez_link(url: &str) -> bool {
    filez::matches(url) && filez::parse(url).is_some()
}

fn mocha_share(url: &str) -> bool {
    mocha::share_token(url).is_some()
}

fn direct_link(url: &str) -> bool {
    host_matches(url, &DIRECT_RE) || dev_direct(url)
}

/// Every host name `classify` can give, once each, in the order it checks
/// them: what a player can rank in Settings > Downloads (suggestion #110).
pub fn known_hosts() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = Vec::new();
    for name in RESOLVED_HOSTS.iter().map(|(_, _, n)| *n).chain(PAGE_HOSTS.iter().map(|(_, n)| *n)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// What kind of mirror `url` is, and the host's name. `None` for a link no
/// resolver knows (MEGA's encrypted transfers, torrents, unknown sites).
pub fn classify(url: &str) -> Option<(Kind, &'static str)> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return None;
    }
    if let Some(&(_, kind, name)) = RESOLVED_HOSTS.iter().find(|(matches, _, _)| matches(url)) {
        return Some((kind, name));
    }
    page_host(url).map(|name| (Kind::Page, name))
}

/// Debug builds only: a local file server standing in for a direct mirror
/// host (`KRYOTO_DEV_DIRECT_ORIGIN`), so a mirror taking over a download our
/// own server keeps cutting can be run for real. Compiled out of releases.
fn dev_direct(url: &str) -> bool {
    #[cfg(debug_assertions)]
    {
        std::env::var("KRYOTO_DEV_DIRECT_ORIGIN").is_ok_and(|o| {
            let o = o.trim().trim_end_matches('/');
            !o.is_empty() && url.strip_prefix(o).is_some_and(|rest| rest.starts_with('/'))
        })
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = url;
        false
    }
}

/// Links never opened for a download. MEGA decrypts its files inside its own
/// page and hands the browser a `blob:`, which nothing outside the page can
/// fetch; a filez.stream address without its key (a file link with one is
/// `classify`'s, filez.rs) is the same. 0807.st has shut down; links to it
/// can still sit in old downloads, and a dead host's domain is never opened.
fn never_opened(url: &str) -> bool {
    let host = hostname(url);
    ["mega.nz", "mega.io", "mega.co.nz", "filez.stream", "0807.st"].iter().any(|d| domain_match(&host, d))
}

/// What kind of link `url` is and who it is from, for any web link: the
/// mirror hosts by name (`classify`), anything else by its address.
pub fn classify_any(url: &str) -> Option<(Kind, String)> {
    if let Some((kind, name)) = classify(url) {
        return Some((kind, name.to_string()));
    }
    let host = hostname(url);
    let web = (url.starts_with("https://") || url.starts_with("http://")) && !host.is_empty() && !never_opened(url);
    web.then(|| (Kind::Web, host.strip_prefix("www.").unwrap_or(&host).to_string()))
}

/// Resolve a mirror link to its file.
///
/// An API host that fails falls through to the browser, which is how a
/// person would get past whatever the API would not do (a Cloudflare check
/// in front of Buzzheavier, say).
pub async fn resolve<R: Runtime>(app: &AppHandle<R>, url: &str) -> Result<Resolved, String> {
    resolve_with(app, url, true).await
}

/// A mirror that hands its file over without a page: an API host or a direct
/// link. Any other opens its page for a check, which is shown and takes the
/// focus when it wants a person.
pub fn opens_no_page(url: &str) -> bool {
    matches!(classify(url), Some((Kind::Api | Kind::Direct, name)) if name != "filez.stream")
}

/// `resolve`, never opening a page: only a mirror that `opens_no_page`, and an
/// API that fails is a failure. For a mirror taking over a download already
/// going (downloads.rs `take_over_from_mirror`), which nobody asked for: a
/// page shown then took the focus from whatever was in front, a game too.
pub async fn resolve_without_page<R: Runtime>(app: &AppHandle<R>, url: &str) -> Result<Resolved, String> {
    resolve_with(app, url, false).await
}

async fn resolve_with<R: Runtime>(app: &AppHandle<R>, url: &str, pages: bool) -> Result<Resolved, String> {
    let (kind, name) = classify_any(url).ok_or_else(|| format!("Kryoto can't download from {}. Open it in your browser instead.", hostname(url)))?;
    if !pages && !opens_no_page(url) {
        return Err(format!("{name}: opens its page for a check"));
    }
    let started = std::time::Instant::now();
    // filez.stream has a way of its own end to end (its key, its check, its
    // grants), and no page button to fall back to.
    if name == "filez.stream" {
        let result = filez::resolve(app, url).await;
        match &result {
            Ok(_) => crate::logging::info("resolver", &format!("filez.stream ready in {}ms", started.elapsed().as_millis())),
            Err(e) => crate::logging::error("resolver", &format!("filez.stream: {e}")),
        }
        return result.map_err(|e| format!("filez.stream: {e}"));
    }
    // Patchbay: the player's debrid service first, for a host it supports.
    // Whatever it can't do, the usual way below still can.
    if kind != Kind::Direct {
        match crate::patchbay::debrid::try_resolve(app, url).await {
            Some((service, Ok(r))) => {
                crate::logging::info("resolver", &format!("{name} through {service} in {}ms", started.elapsed().as_millis()));
                return Ok(r);
            }
            Some((service, Err(e))) => crate::logging::warn("resolver", &format!("{name}: {service}: {e}; the usual way instead")),
            None => {}
        }
    }
    let result = match kind {
        Kind::Direct => Ok(Resolved {
            url: url.to_string(),
            file_name: last_segment(url),
            headers: HashMap::from([("User-Agent".into(), UA.into())]),
            connections: 8,
            ..Default::default()
        }),
        Kind::Api => {
            let api = if pixeldrain::matches(url) {
                pixeldrain::resolve(url).await
            } else if gofile::matches(url) {
                gofile::resolve(url).await
            } else if buzzheavier::matches(url) {
                buzzheavier::resolve(url).await
            } else if mediafire::matches(url) {
                mediafire::resolve(url).await
            } else if mocha::share_token(url).is_some() {
                mocha::hotlink(url).await
            } else {
                simple::fuckingfast(url).await
            };
            match api {
                Ok(r) => Ok(r),
                Err(e) if !pages => Err(e),
                // Gofile's page lets a guest do no more than its API does now
                // (KB-0412): it showed the paywall, or asked for a guest
                // session it would not give, until the player closed it.
                Err(e) if gofile::matches(url) => Err(gofile::without_page(e)),
                Err(e) => {
                    crate::logging::info("resolver", &format!("{name}: {e}; trying its page"));
                    browser::solve(app, url, &name, browser::Mode::Host).await.map_err(|b| format!("{e}; {b}"))
                }
            }
        }
        Kind::Page => browser::solve(app, url, &name, browser::Mode::Host).await,
        Kind::Web => web::resolve(app, url, &name).await,
    };
    match &result {
        Ok(r) => crate::logging::info(
            "resolver",
            &format!("{name} resolved in {}ms ({} connections)", started.elapsed().as_millis(), r.connections),
        ),
        Err(e) => crate::logging::error("resolver", &format!("{name}: {e}")),
    }
    result.map_err(|e| format!("{name}: {e}"))
}

/// A client that looks like a browser, with a cookie jar of its own.
pub(crate) fn client(redirects: bool) -> reqwest::Client {
    let mut b = crate::net::builder()
        .user_agent(UA)
        .cookie_store(true)
        .timeout(std::time::Duration::from_secs(30));
    if !redirects {
        b = b.redirect(reqwest::redirect::Policy::none());
    }
    b.build().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Suggestion #110: the hosts a player can rank are exactly the names
    /// `classify` gives, once each. A link of every host's, by the name it
    /// must come back as: a host renamed in `classify` and not here fails.
    #[test]
    fn every_host_classify_names_can_be_ranked_once() {
        let mut seen: Vec<&str> = Vec::new();
        for (url, want) in [
            ("https://filez.stream/Ab12Cd34#AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "filez.stream"),
            ("https://pixeldrain.com/u/abcd1234", "Pixeldrain"),
            ("https://gofile.io/d/dc1V9W", "Gofile"),
            ("https://buzzheavier.com/AbCd1234", "Buzzheavier"),
            ("https://www.mediafire.com/file/abc/x.7z/file", "MediaFire"),
            ("https://fuckingfast.co/abc123", "FuckingFast"),
            ("https://mocha.my/share/pvpgaoYk-6So_SEvo", "Mocha"),
            ("https://files.catbox.moe/x.7z", "catbox"),
        ] {
            assert_eq!(classify(url).map(|c| c.1), Some(want), "{url}");
            seen.push(want);
        }
        for &(domain, want) in PAGE_HOSTS {
            assert_eq!(classify(&format!("https://{domain}/f/abc")).map(|c| c.1), Some(want), "{domain}");
            seen.push(want);
        }
        // Mocha is both an API host (our shares) and a page host.
        let mut once: Vec<&str> = Vec::new();
        for name in seen {
            if !once.contains(&name) {
                once.push(name);
            }
        }
        assert_eq!(known_hosts(), once);
    }

    #[test]
    fn classifies_the_hosts_kryo_mirrors_to() {
        assert_eq!(classify("https://pixeldrain.com/u/abcd1234").map(|c| c.1), Some("Pixeldrain"));
        assert_eq!(classify("https://gofile.io/d/dc1V9W").map(|c| c.0), Some(Kind::Api));
        assert_eq!(classify("https://buzzheavier.com/AbCd1234").map(|c| c.1), Some("Buzzheavier"));
        assert_eq!(classify("https://mocha.my/share/pvpgaoYk-6So_SEvo").map(|c| c.0), Some(Kind::Api));
        assert_eq!(classify("https://mocha.my/share/tok").map(|c| c.0), Some(Kind::Page));
        assert_eq!(classify("https://files.catbox.moe/x.7z").map(|c| c.0), Some(Kind::Direct));
        assert_eq!(classify("https://dropdrive.org/d/YIJaPhMI"), Some((Kind::Page, "DropDrive")));
        assert_eq!(classify("https://dropdrive.qsnetwork.dev/d/YIJaPhMI"), Some((Kind::Page, "DropDrive")));
        assert_eq!(classify("https://mega.nz/file/abc"), None);
        assert_eq!(classify("magnet:?xt=urn:btih:abc"), None);
    }

    #[test]
    fn vikingfile_opens_its_real_page_in_the_browser() {
        for url in [
            "https://vikingfile.com/f/xyz",
            "https://www.vikingfile.com/f/xyz",
            "https://vik1ngfile.site/f/xyz",
        ] {
            #[cfg(windows)]
            assert_eq!(classify(url), Some((Kind::Page, "VikingFile")), "Windows mirror pages use uBlock");
            #[cfg(not(windows))]
            assert_eq!(classify(url), None, "VikingFile opens externally without extension support");
        }
    }

    #[test]
    fn any_other_web_link_is_a_page_to_open() {
        assert_eq!(
            classify_any("https://github.com/Kryoto-Dev/kryoto-minecraft-launcher/releases/latest"),
            Some((Kind::Web, "github.com".into()))
        );
        assert_eq!(classify_any("https://www.example.org/get"), Some((Kind::Web, "example.org".into())));
        assert_eq!(classify_any("https://pixeldrain.com/u/abcd1234"), Some((Kind::Api, "Pixeldrain".into())));
        // Never opened: MEGA's files only exist inside its page.
        assert_eq!(classify_any("https://mega.nz/file/abc#key"), None);
        // filez.stream: a file link with its key is Kryoto's to fetch; anything else there is not.
        assert_eq!(classify_any("https://filez.stream/Ab12Cd34#AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"), Some((Kind::Api, "filez.stream".into())));
        assert_eq!(classify_any("https://filez.stream/Ab12Cd34"), None);
        assert_eq!(classify_any("https://0807.st/Ab3dEfG.7z"), None);
        assert_eq!(classify_any("magnet:?xt=urn:btih:abc"), None);
        assert_eq!(classify_any("file:///C:/Windows"), None);
    }

    /// A mirror taking over a download asks only these: a page host's check
    /// window used to pop up over a fullscreen game mid-download.
    #[test]
    fn only_a_mirror_with_no_page_takes_over_quietly() {
        for url in ["https://pixeldrain.com/u/abcd1234", "https://gofile.io/d/dc1V9W", "https://mocha.my/share/pvpgaoYk-6So_SEvo", "https://files.catbox.moe/x.7z"] {
            assert!(opens_no_page(url), "{url}");
        }
        for url in [
            "https://1fichier.com/?abc",
            "https://mocha.my/share/tok",
            "https://dropdrive.org/d/YIJaPhMI",
            "https://filez.stream/Ab12Cd34#AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "https://www.example.org/get",
            "https://mega.nz/file/abc",
        ] {
            assert!(!opens_no_page(url), "{url}");
        }
    }

    #[test]
    fn lookalike_domains_are_not_hosts() {
        assert_eq!(classify("https://vikingfile.com.evil.net/f/x"), None);
        assert_eq!(classify("https://notmocha.my/share/x"), None);
        assert_eq!(classify("https://www.mocha.my/share/x").map(|c| c.1), Some("Mocha"));
    }
}

/// Against the real hosts: `KRYOTO_LIVE_MIRRORS="url url" cargo test --lib live_api -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    #[test]
    #[ignore]
    fn live_api_hosts_resolve() {
        tauri::async_runtime::block_on(run())
    }

    async fn run() {
        for url in std::env::var("KRYOTO_LIVE_MIRRORS").unwrap_or_default().split_whitespace() {
            let r = if super::pixeldrain::matches(url) {
                super::pixeldrain::resolve(url).await
            } else if super::gofile::matches(url) {
                super::gofile::resolve(url).await
            } else if super::buzzheavier::matches(url) {
                super::buzzheavier::resolve(url).await
            } else {
                super::mediafire::resolve(url).await
            };
            println!("{url} -> {r:?}");
            let r = r.expect("resolves");
            let mut req = crate::net::builder().build().unwrap_or_default().get(&r.url).header("Range", "bytes=0-0");
            for (k, v) in &r.headers {
                req = req.header(k, v);
            }
            let res = req.send().await.expect("file answers");
            println!("  file: {} {:?}", res.status(), res.headers().get("content-range"));
            assert!(res.status().as_u16() == 206 || res.status().as_u16() == 200);
        }
    }
}
