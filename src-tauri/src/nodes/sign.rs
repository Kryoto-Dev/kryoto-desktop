//! Mocha links while kryo.to is down (NODES-SPEC.md, "Games not yet on
//! nodes"; CONTRACT.md, decision 19).
//!
//! Mocha gives files only through signed links, and kryo.to signs them. With
//! kryo.to down, a game no node holds could not install. dl.kryo.to (a
//! Cloudflare Worker, up when kryo.to's servers are not) answers
//! `POST /nodes/sign` instead: it checks the player's pass offline and signs
//! links to KDN objects. The directory names where (`signers`, dl.kryo.to
//! first, then the directory Worker's forward for a blocked domain).
//!
//! Asked only for what the nodes did not send, and only for a release taken
//! while kryo.to does not answer (kdn.rs `from_nodes_alone`). What arrives is
//! checked chunk by chunk as always, so whoever signs cannot change a game.

use std::collections::HashMap;
use std::time::Duration;

use kryoto_depot::nodes::{is_object_key, Envelope};
use tauri::{AppHandle, Runtime};

use crate::kdn::Trouble;

/// The most keys in one ask (the route takes 200).
pub const MOST_KEYS: usize = 200;

/// Where links are asked for, and with what.
#[derive(Clone)]
pub struct Signer {
    urls: Vec<String>,
    pass: String,
    delegation: Option<Envelope>,
    client: reqwest::Client,
    local_http: bool,
}

/// Only KDN's own objects are signed: never the catalog's, a bundle or anything else.
pub fn signable(key: &str) -> bool {
    is_object_key(key) && matches!(key.split('/').next(), Some("packs" | "chunks" | "manifests"))
}

impl Signer {
    /// For a download now: the nodes switch on, a directory and a pass held.
    pub fn for_download<R: Runtime>(app: &AppHandle<R>) -> Option<Self> {
        if !super::enabled(app) {
            return None;
        }
        let held = super::directory::current()?;
        let pass = super::pass::header()?;
        let local_http = cfg!(debug_assertions);
        let client = crate::downloads::client_builder().timeout(Duration::from_secs(30)).build().ok()?;
        Some(Signer { urls: held.checked.signers(local_http), pass, delegation: held.delegation.clone(), client, local_http })
    }

    /// For the tests: given addresses, pass and client.
    #[cfg(test)]
    pub fn new(urls: Vec<String>, pass: String, delegation: Option<Envelope>, client: reqwest::Client, local_http: bool) -> Self {
        Signer { urls, pass, delegation, client, local_http }
    }

    /// Links to `keys`, from the first signer that answers. A key with no link
    /// is left out of the answer (Mocha has no file for it).
    pub async fn sign(&self, mut keys: Vec<String>) -> Result<HashMap<String, String>, Trouble> {
        keys.retain(|k| signable(k));
        keys.truncate(MOST_KEYS);
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let body = match &self.delegation {
            Some(d) => serde_json::json!({ "keys": keys, "delegation": d }),
            None => serde_json::json!({ "keys": keys }),
        };
        let mut last = Trouble::Network("no answer".into());
        for url in &self.urls {
            let sent = self.client.post(url).header(reqwest::header::AUTHORIZATION, &self.pass).json(&body).send().await;
            let res = match sent {
                Ok(r) => r,
                Err(e) => {
                    crate::logging::info("nodes", &format!("signing links: {}", crate::logging::why(&e)));
                    last = Trouble::Network("no answer".into());
                    continue;
                }
            };
            let status = res.status().as_u16();
            let answer: serde_json::Value = res.json().await.unwrap_or_default();
            match answer_of(status, &answer, &keys, self.local_http) {
                Ok(links) => return Ok(links),
                // Busy, or one that does not have the route yet: the next.
                Err(Trouble::Network(e)) => {
                    crate::logging::info("nodes", &format!("signing links: {e}"));
                    last = Trouble::Network(e);
                }
                Err(other) => return Err(other),
            }
        }
        Err(last)
    }
}

/// A signer's answer: the links to the keys asked for, every one an HTTPS address.
fn answer_of(status: u16, body: &serde_json::Value, asked: &[String], local_http: bool) -> Result<HashMap<String, String>, Trouble> {
    match status {
        200..=299 => {
            let links: HashMap<String, String> = serde_json::from_value(body["links"].clone()).map_err(|_| Trouble::Network("dl.kryo.to sent no links".into()))?;
            let fine = |u: &str| {
                url::Url::parse(u).is_ok_and(|u| u.scheme() == "https" || (local_http && u.scheme() == "http" && matches!(u.host_str(), Some("127.0.0.1" | "localhost"))))
            };
            if !links.values().all(|u| fine(u)) {
                return Err(Trouble::Refused("dl.kryo.to sent a link that is not an HTTPS address.".into()));
            }
            Ok(links.into_iter().filter(|(k, _)| asked.contains(k)).collect())
        }
        401 | 403 => Err(Trouble::Refused(
            "kryo.to cannot be reached, and your Kryoto pass has ended, so the rest of this game cannot be fetched. What arrived is kept: press Retry once kryo.to is back.".into(),
        )),
        400 => Err(Trouble::Refused(format!("dl.kryo.to refused the request ({}).", body["error"].as_str().unwrap_or("bad request")))),
        code => Err(Trouble::Network(match body["error"].as_str() {
            Some(e) => format!("dl.kryo.to answered {code} ({e})"),
            None => format!("dl.kryo.to answered {code}"),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHUNK: &str = "chunks/ab/ab00000000000000000000000000000000000000000000000000000000000000";

    #[test]
    fn only_kdn_objects_are_signed() {
        assert!(signable(CHUNK));
        assert!(signable(&format!("manifests/{}.kdnm", "c".repeat(64))));
        assert!(signable(&format!("packs/{}", "d".repeat(64))));
        for k in [format!("catalog/{}", "e".repeat(64)), format!("img/{}", "e".repeat(64)), format!("keys/{}", "e".repeat(64)), "chunks/../x".into(), "app/x".into()] {
            assert!(!signable(&k), "{k}");
        }
    }

    #[test]
    fn answers_are_read_as_the_contract_says() {
        let asked = vec![CHUNK.to_string()];
        let ok = serde_json::json!({ "links": { CHUNK: "https://mocha.example/x?sig=1", "packs/zz": "https://mocha.example/y" }, "failed": [] });
        let links = answer_of(200, &ok, &asked, false).unwrap();
        assert_eq!(links.len(), 1, "only what was asked");
        let plain = serde_json::json!({ "links": { CHUNK: "http://mocha.example/x" } });
        assert!(matches!(answer_of(200, &plain, &asked, true), Err(Trouble::Refused(_))));
        let local = serde_json::json!({ "links": { CHUNK: "http://127.0.0.1:9/x" } });
        assert!(answer_of(200, &local, &asked, true).is_ok());
        assert!(matches!(answer_of(200, &local, &asked, false), Err(Trouble::Refused(_))));
        assert!(matches!(answer_of(401, &serde_json::json!({"error": "bad_pass"}), &asked, false), Err(Trouble::Refused(_))));
        assert!(matches!(answer_of(429, &serde_json::json!({"error": "rate_limited", "retry_after": 5}), &asked, false), Err(Trouble::Network(_))));
        assert!(matches!(answer_of(503, &serde_json::json!({"error": "sign_unavailable"}), &asked, false), Err(Trouble::Network(_))));
        assert!(matches!(answer_of(400, &serde_json::json!({"error": "bad_keys"}), &asked, false), Err(Trouble::Refused(_))));
    }
}
