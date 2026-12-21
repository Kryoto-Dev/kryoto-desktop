//! Discord's own web pages never open inside Kryoto (KB-0312).
//!
//! A player asked why Kryoto Desktop wanted their Discord password. Nothing of
//! Kryoto's does: Rich Presence talks to the Discord app on this PC
//! (`discord_rpc`), which needs no sign-in. But the Store is kryo.to, and
//! kryo.to's "Continue with Discord" (sign-in, the invite page) and "Link
//! Discord" (Settings > Connections, the donor role) go to Discord's sign-in,
//! as do plain links to discord.com and discord.gg (profiles, suggestion
//! threads, the server invite) when they open in the same tab. The Store has
//! no Discord session, so Discord asked for an email and a password inside a
//! window that is all Kryoto, which is what a fake sign-in looks like too.
//!
//! So the Store never loads them: they open in the browser, where the address
//! bar is Discord's and the player is usually signed in to Discord already.
//! kryo.to's sign-in with Discord opens there from its start (`/api/auth/discord`),
//! so the whole round trip, its state cookie included, is the browser's. The
//! sign-in comes back to Kryoto by itself (`signin_handoff`).
//!
//! Fluxer, where Kryoto's community is since 2026-12-17, is treated the same:
//! "Continue with Fluxer" (`/api/auth/fluxer`) and Fluxer's own pages (its
//! sign-in, the web app, invites) open in the browser too.

use url::Url;

/// What to do with a navigation of the Store.
#[derive(Debug, PartialEq, Eq)]
pub enum Outside {
    /// Not Discord's: the Store's usual rules apply.
    No,
    /// Open this in the browser instead, and say so.
    Browser(Url),
}

/// Discord's web hosts: the site, the web app, invites, its old domain.
/// Pictures (cdn.discordapp.com, media.discordapp.net) are left alone: they
/// carry no sign-in, and pages show them inline.
pub fn is_discord_page(url: &Url) -> bool {
    if url.scheme() != "https" && url.scheme() != "http" {
        return false;
    }
    let Some(host) = url.host_str() else { return false };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if matches!(host.as_str(), "cdn.discordapp.com" | "media.discordapp.net" | "images-ext-1.discordapp.net" | "images-ext-2.discordapp.net") {
        return false;
    }
    ["discord.com", "discordapp.com", "discord.gg", "discord.new", "discord.gift"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// Fluxer's web hosts: its site and sign-in, the web app, invites. Pictures
/// come from fluxerusercontent.com, another domain, and are left alone.
pub fn is_fluxer_page(url: &Url) -> bool {
    if url.scheme() != "https" && url.scheme() != "http" {
        return false;
    }
    let Some(host) = url.host_str() else { return false };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    ["fluxer.com", "fluxer.app", "fluxer.gg"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// The provider a kryo.to sign-in start belongs to, if `url` is one: the start
/// of Fluxer's or Discord's sign-in (`/api/auth/fluxer`, `/api/auth/discord`),
/// not its callback.
pub fn kryoto_sign_in_start(url: &Url) -> Option<&'static str> {
    match url.path().trim_end_matches('/') {
        "/api/auth/fluxer" => Some("Fluxer"),
        "/api/auth/discord" => Some("Discord"),
        _ => None,
    }
}

fn is_kryoto_sign_in_start(url: &Url) -> bool {
    kryoto_sign_in_start(url).is_some()
}

/// Pages where "Continue with Fluxer/Discord" signs in, rather than links an account
/// that is signed in already.
fn is_sign_in_page(url: &Url) -> bool {
    let p = url.path();
    ["/login", "/register", "/signup", "/invite", "/link"].iter().any(|s| p == *s || p.starts_with(&format!("{s}/")))
}

/// Decide a navigation of the Store. `ours` says whether `url` is kryo.to
/// (or the catalog address set in Settings); `from` is the page it leaves.
pub fn route(url: &Url, ours: bool, from: Option<&Url>) -> Outside {
    if ours && is_kryoto_sign_in_start(url) {
        // The sign-in box's own code (`?desktop=`): this is a sign-in whatever
        // page it seems to leave. kryo.to changes page without a load, so the
        // address the webview reports can still be the one before /login, and
        // the player was sent to that page in the browser, signed in nowhere
        // (KB-0348, seen on Ubuntu on 24 November).
        if crate::signin_handoff::code_in(url).is_some() {
            return Outside::Browser(url.clone());
        }
        // Linking from a signed-in page: the browser may be signed out, or
        // someone else, and Discord on its own there signs in (or makes an
        // account) rather than links. The page the button is on opens
        // instead, so the player links there, as whoever the browser is.
        if let Some(page) = from.filter(|p| p.origin() == url.origin() && !is_sign_in_page(p) && !is_kryoto_sign_in_start(p)) {
            return Outside::Browser(page.clone());
        }
        return Outside::Browser(url.clone());
    }
    if is_discord_page(url) || is_fluxer_page(url) {
        return Outside::Browser(url.clone());
    }
    Outside::No
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        s.parse().unwrap()
    }

    #[test]
    fn discord_sign_in_never_loads_in_the_store() {
        // The redirect kryo.to's start sends, and a typed-in Discord page.
        for page in [
            "https://discord.com/api/oauth2/authorize?client_id=1&response_type=code",
            "https://discord.com/oauth2/authorize?client_id=1",
            "https://discord.com/login",
            "https://ptb.discord.com/login",
            "https://discord.gg/Q2S8hRzrep",
            "https://discord.com/users/123",
            "https://discord.com/channels/1/2",
            "https://DISCORDAPP.com/login",
        ] {
            assert_eq!(route(&u(page), false, None), Outside::Browser(u(page)), "{page}");
        }
    }

    #[test]
    fn pictures_and_lookalikes_are_not_discord() {
        for page in [
            "https://cdn.discordapp.com/avatars/1/a.png",
            "https://media.discordapp.net/attachments/1/2/a.png",
            "https://notdiscord.com/login",
            "https://discord.com.evil.example/login",
            "https://kryo.to/discord",
        ] {
            assert_eq!(route(&u(page), page.starts_with("https://kryo.to"), None), Outside::No, "{page}");
        }
    }

    #[test]
    fn signing_in_with_discord_opens_kryotos_start_in_the_browser() {
        let start = u("https://kryo.to/api/auth/discord?next=%2Flibrary");
        assert_eq!(route(&start, true, Some(&u("https://kryo.to/login?next=/library"))), Outside::Browser(start.clone()));
        // The sign-in box's code goes along whole: the browser brings it back.
        let boxed = u("https://kryo.to/api/auth/discord?next=%2F&desktop=ABCDEFGH");
        assert_eq!(route(&boxed, true, Some(&u("https://kryo.to/login?next=/"))), Outside::Browser(boxed.clone()));
        // Also when the webview still reports the page before /login (KB-0348).
        for stale in ["https://kryo.to/", "https://kryo.to/library", "https://kryo.to/settings#connections"] {
            assert_eq!(route(&boxed, true, Some(&u(stale))), Outside::Browser(boxed.clone()), "{stale}");
        }
        // A code that is none is no sign-in: linking keeps its rule.
        let odd = u("https://kryo.to/api/auth/discord?desktop=1");
        assert_eq!(route(&odd, true, Some(&u("https://kryo.to/settings"))), Outside::Browser(u("https://kryo.to/settings")));
        let invite = u("https://kryo.to/api/auth/discord?invite=abc");
        assert_eq!(route(&invite, true, Some(&u("https://kryo.to/invite/abc"))), Outside::Browser(invite.clone()));
        // Its callback is kryo.to's own page and stays.
        assert_eq!(route(&u("https://kryo.to/api/auth/discord/callback?code=1"), true, None), Outside::No);
        // Not kryo.to's start unless it is kryo.to.
        assert_eq!(route(&u("https://example.com/api/auth/discord"), false, None), Outside::No);
    }

    #[test]
    fn fluxer_sign_in_and_pages_open_in_the_browser_too() {
        let start = u("https://kryo.to/api/auth/fluxer?next=%2Flibrary");
        assert_eq!(route(&start, true, Some(&u("https://kryo.to/login?next=/library"))), Outside::Browser(start.clone()));
        assert_eq!(kryoto_sign_in_start(&start), Some("Fluxer"));
        assert_eq!(kryoto_sign_in_start(&u("https://kryo.to/api/auth/discord")), Some("Discord"));
        let boxed = u("https://kryo.to/api/auth/fluxer?next=%2F&desktop=ABCDEFGH");
        assert_eq!(route(&boxed, true, Some(&u("https://kryo.to/"))), Outside::Browser(boxed.clone()));
        // Linking from Settings opens Settings, as for Discord.
        let link = u("https://kryo.to/api/auth/fluxer?next=%2Fsettings%23connections");
        let settings = u("https://kryo.to/settings#connections");
        assert_eq!(route(&link, true, Some(&settings)), Outside::Browser(settings));
        assert_eq!(route(&u("https://kryo.to/api/auth/fluxer/callback?code=1"), true, None), Outside::No);
        for page in ["https://fluxer.com/oauth2/authorize?client_id=1", "https://web.fluxer.app/login", "https://fluxer.gg/vTuvmq9o", "https://FLUXER.com/channels/1/2"] {
            assert_eq!(route(&u(page), false, None), Outside::Browser(u(page)), "{page}");
        }
        for page in ["https://fluxerusercontent.com/avatars/1/a.png", "https://notfluxer.com/login", "https://fluxer.com.evil.example/x", "https://kryo.to/fluxer"] {
            assert_eq!(route(&u(page), page.starts_with("https://kryo.to"), None), Outside::No, "{page}");
        }
    }

    #[test]
    fn linking_opens_the_page_it_was_pressed_on() {
        let start = u("https://kryo.to/api/auth/discord?next=%2Fsettings%23connections");
        let settings = u("https://kryo.to/settings#connections");
        assert_eq!(route(&start, true, Some(&settings)), Outside::Browser(settings));
        // From somewhere that is not kryo.to, or not known: the start itself.
        assert_eq!(route(&start, true, Some(&u("https://example.com/x"))), Outside::Browser(start.clone()));
        assert_eq!(route(&start, true, None), Outside::Browser(start));
    }
}
