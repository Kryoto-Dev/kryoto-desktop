//! What a node allows: players at once, rates per pass and per address, the
//! keeper's upload cap (NODES-SPEC.md, "Node HTTP API").
//!
//! Addresses are never kept, not even here in memory: each is turned into a
//! tag (HMAC-SHA256 under a key made fresh at every start, IPv6 by its /64)
//! the moment a connection arrives, and only the tag is counted. Nothing in
//! this module is written to disk or to a log.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ring::hmac;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IpTag([u8; 16]);

/// Who is asking: a player with a pass (by its session key), another node
/// filling its share (by its node key; not a player, never refused as full),
/// or an address with neither.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Who {
    Pass {
        session: [u8; 32],
        guest: bool,
    },
    Node {
        key: [u8; 32],
    },
    Anonymous,
    /// An `app/` object without a pass (decision 30): signed public updates at
    /// full speed. Only the per-address limits and the keeper's upload cap apply.
    Update,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimitConfig {
    pub max_players: u32,
    /// The keeper's upload cap, all players together.
    pub upload_bytes_per_sec: u64,
    pub pass_bytes_per_sec: u64,
    pub guest_bytes_per_sec: u64,
    /// The directory's anonymous rate, per address.
    pub anonymous_bytes_per_sec: u64,
    pub requests_per_minute_per_ip: u32,
    pub pass_concurrency: u32,
    pub anonymous_concurrency: u32,
}

impl Default for LimitConfig {
    fn default() -> Self {
        LimitConfig {
            max_players: 4,
            upload_bytes_per_sec: 20_000_000 / 8,
            pass_bytes_per_sec: 100_000_000,
            guest_bytes_per_sec: 2_000_000,
            anonymous_bytes_per_sec: 256 * 1024,
            requests_per_minute_per_ip: 600,
            pass_concurrency: 16,
            anonymous_concurrency: 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Too many requests from one address (429).
    TooMany { retry_after: u64 },
    /// `max_players` players already (503).
    Full { retry_after: u64 },
}

#[derive(Debug)]
struct Bucket {
    rate: f64,
    cap: f64,
    tokens: f64,
    at: Instant,
}

impl Bucket {
    fn new(rate: u64, now: Instant) -> Self {
        let rate = rate.max(1) as f64;
        let cap = rate.max(256.0 * 1024.0);
        Bucket { rate, cap, tokens: cap, at: now }
    }
    fn refill(&mut self, now: Instant) {
        let dt = now.saturating_duration_since(self.at).as_secs_f64();
        self.tokens = (self.tokens + dt * self.rate).min(self.cap);
        self.at = now;
    }
    /// Take `n`; how long the taker waits to stay within the rate.
    fn take(&mut self, n: u64, now: Instant) -> Duration {
        self.refill(now);
        self.tokens -= n as f64;
        if self.tokens >= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_secs_f64((-self.tokens / self.rate).min(60.0))
        }
    }
    fn set_rate(&mut self, rate: u64) {
        self.rate = rate.max(1) as f64;
        self.cap = self.rate.max(256.0 * 1024.0);
        self.tokens = self.tokens.min(self.cap);
    }
}

struct PassState {
    bytes: Bucket,
    inflight: u32,
    seen: Instant,
    /// Another node, not a player.
    node: bool,
}

struct IpState {
    requests: Bucket,
    bytes: Bucket,
    inflight: u32,
    seen: Instant,
}

struct Inner {
    cfg: LimitConfig,
    global: Bucket,
    passes: HashMap<[u8; 32], PassState>,
    ips: HashMap<IpTag, IpState>,
    pruned: Instant,
}

/// A player counts as connected for this long after their last request.
const ACTIVE: Duration = Duration::from_secs(120);
const FORGET: Duration = Duration::from_secs(600);

#[derive(Clone)]
pub struct Limits {
    inner: Arc<Mutex<Inner>>,
    salt: Arc<hmac::Key>,
}

/// Held while a request is answered; gives its place back when dropped.
pub struct Ticket {
    limits: Limits,
    who: Who,
    ip: IpTag,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut g = self.limits.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if let Who::Pass { session, .. } | Who::Node { key: session } = &self.who {
            if let Some(p) = g.passes.get_mut(session) {
                p.inflight = p.inflight.saturating_sub(1);
                p.seen = now;
            }
        }
        if let Some(s) = g.ips.get_mut(&self.ip) {
            s.inflight = s.inflight.saturating_sub(1);
            s.seen = now;
        }
    }
}

impl Ticket {
    /// Take `n` bytes from every bucket this request draws on; the wait before sending them.
    pub fn take(&self, n: u64) -> Duration {
        self.limits.take(&self.who, self.ip, n, Instant::now())
    }
}

impl Limits {
    pub fn new(cfg: LimitConfig) -> Self {
        let rng = ring::rand::SystemRandom::new();
        let salt = hmac::Key::generate(hmac::HMAC_SHA256, &rng).expect("system randomness");
        let now = Instant::now();
        Limits { inner: Arc::new(Mutex::new(Inner { cfg, global: Bucket::new(cfg.upload_bytes_per_sec, now), passes: HashMap::new(), ips: HashMap::new(), pruned: now })), salt: Arc::new(salt) }
    }

    pub fn set_config(&self, cfg: LimitConfig) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.cfg = cfg;
        g.global.set_rate(cfg.upload_bytes_per_sec);
    }

    pub fn config(&self) -> LimitConfig {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).cfg
    }

    /// The address's tag. IPv4 by address, IPv6 by its /64 (one line, many addresses).
    pub fn tag(&self, ip: IpAddr) -> IpTag {
        let bytes: Vec<u8> = match ip {
            IpAddr::V4(v4) => v4.octets().to_vec(),
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => v4.octets().to_vec(),
                None => v6.octets()[..8].to_vec(),
            },
        };
        let tag = hmac::sign(&self.salt, &bytes);
        let mut out = [0u8; 16];
        out.copy_from_slice(&tag.as_ref()[..16]);
        IpTag(out)
    }

    /// Players connected now (passes seen in the last two minutes).
    pub fn players(&self) -> u32 {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        g.passes.values().filter(|p| !p.node && (p.inflight > 0 || now.saturating_duration_since(p.seen) < ACTIVE)).count() as u32
    }

    pub fn admit(&self, who: Who, ip: IpTag) -> Result<Ticket, Refusal> {
        self.admit_at(who, ip, Instant::now())
    }

    fn admit_at(&self, who: Who, ip: IpTag, now: Instant) -> Result<Ticket, Refusal> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = g.cfg;
        if now.saturating_duration_since(g.pruned) > Duration::from_secs(60) {
            g.passes.retain(|_, p| p.inflight > 0 || now.saturating_duration_since(p.seen) < FORGET);
            g.ips.retain(|_, s| s.inflight > 0 || now.saturating_duration_since(s.seen) < FORGET);
            g.pruned = now;
        }
        // Every request, pass or not, counts against its address.
        let per_min = cfg.requests_per_minute_per_ip.max(1) as u64;
        let anon_rate = cfg.anonymous_bytes_per_sec;
        let ipst = g.ips.entry(ip).or_insert_with(|| IpState {
            requests: Bucket { rate: per_min as f64 / 60.0, cap: per_min as f64, tokens: per_min as f64, at: now },
            bytes: Bucket::new(anon_rate, now),
            inflight: 0,
            seen: now,
        });
        ipst.requests.refill(now);
        if ipst.requests.tokens < 1.0 {
            let wait = ((1.0 - ipst.requests.tokens) / ipst.requests.rate).ceil() as u64;
            return Err(Refusal::TooMany { retry_after: wait.clamp(1, 60) });
        }
        if matches!(who, Who::Anonymous | Who::Update) && ipst.inflight >= cfg.anonymous_concurrency.max(1) {
            return Err(Refusal::TooMany { retry_after: 2 });
        }
        ipst.requests.tokens -= 1.0;
        match &who {
            Who::Anonymous | Who::Update => {}
            Who::Pass { session, guest } => {
                let active = g.passes.iter().filter(|(k, p)| *k != session && !p.node && (p.inflight > 0 || now.saturating_duration_since(p.seen) < ACTIVE)).count() as u32;
                let known_active = g.passes.get(session).is_some_and(|p| p.inflight > 0 || now.saturating_duration_since(p.seen) < ACTIVE);
                if !known_active && active >= cfg.max_players.max(1) {
                    return Err(Refusal::Full { retry_after: 30 });
                }
                let rate = if *guest { cfg.guest_bytes_per_sec } else { cfg.pass_bytes_per_sec };
                let p = g.passes.entry(*session).or_insert_with(|| PassState { bytes: Bucket::new(rate, now), inflight: 0, seen: now, node: false });
                if p.inflight >= cfg.pass_concurrency.max(1) {
                    return Err(Refusal::TooMany { retry_after: 1 });
                }
                p.inflight += 1;
                p.seen = now;
            }
            Who::Node { key } => {
                let p = g.passes.entry(*key).or_insert_with(|| PassState { bytes: Bucket::new(cfg.pass_bytes_per_sec, now), inflight: 0, seen: now, node: true });
                if p.inflight >= cfg.pass_concurrency.max(1) {
                    return Err(Refusal::TooMany { retry_after: 1 });
                }
                p.inflight += 1;
                p.seen = now;
            }
        }
        let ipst = g.ips.get_mut(&ip).expect("inserted above");
        ipst.inflight += 1;
        ipst.seen = now;
        Ok(Ticket { limits: self.clone(), who, ip })
    }

    fn take(&self, who: &Who, ip: IpTag, n: u64, now: Instant) -> Duration {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut wait = g.global.take(n, now);
        let own = match who {
            Who::Pass { session, .. } | Who::Node { key: session } => g.passes.get_mut(session).map(|p| p.bytes.take(n, now)),
            Who::Anonymous => g.ips.get_mut(&ip).map(|s| s.bytes.take(n, now)),
            Who::Update => None,
        };
        wait = wait.max(own.unwrap_or_default());
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> LimitConfig {
        LimitConfig { max_players: 2, requests_per_minute_per_ip: 5, ..LimitConfig::default() }
    }
    fn pass(n: u8) -> Who {
        Who::Pass { session: [n; 32], guest: false }
    }

    #[test]
    fn addresses_become_tags_and_v6_counts_by_its_64() {
        let l = Limits::new(cfg());
        let a: IpAddr = "2001:db8:1:2::1".parse().unwrap();
        let b: IpAddr = "2001:db8:1:2:ffff::9".parse().unwrap();
        let c: IpAddr = "2001:db8:1:3::1".parse().unwrap();
        assert_eq!(l.tag(a), l.tag(b));
        assert_ne!(l.tag(a), l.tag(c));
        let v4: IpAddr = "203.0.113.5".parse().unwrap();
        let mapped: IpAddr = "::ffff:203.0.113.5".parse().unwrap();
        assert_eq!(l.tag(v4), l.tag(mapped));
        // A new start makes new tags: nothing links one run's counters to the next.
        assert_ne!(Limits::new(cfg()).tag(v4), l.tag(v4));
    }

    #[test]
    fn no_more_players_than_the_keeper_allows() {
        let l = Limits::new(LimitConfig { requests_per_minute_per_ip: 1000, ..cfg() });
        let ip = l.tag("203.0.113.5".parse().unwrap());
        let t1 = l.admit(pass(1), ip).unwrap();
        let _t2 = l.admit(pass(2), ip).unwrap();
        assert_eq!(l.admit(pass(3), ip).err(), Some(Refusal::Full { retry_after: 30 }));
        // A player already connected keeps getting in.
        drop(t1);
        assert!(l.admit(pass(1), ip).is_ok());
        assert_eq!(l.players(), 2);
        // Anonymous requests and other nodes are not players.
        assert!(l.admit(Who::Anonymous, ip).is_ok());
        assert!(l.admit(Who::Node { key: [9; 32] }, ip).is_ok());
        assert_eq!(l.players(), 2);
    }

    #[test]
    fn app_updates_skip_the_anonymous_rate_but_not_the_address_limit() {
        let l = Limits::new(LimitConfig { anonymous_bytes_per_sec: 1000, requests_per_minute_per_ip: 3, ..LimitConfig::default() });
        let ip = l.tag("198.51.100.9".parse().unwrap());
        let anon = l.admit(Who::Anonymous, ip).unwrap();
        let update = l.admit(Who::Update, ip).unwrap();
        // A megabyte: the anonymous rate makes it wait, an update does not (the upload cap is far above).
        assert_eq!(update.take(1_000_000), Duration::ZERO);
        assert!(anon.take(1_000_000) >= Duration::from_secs(10));
        drop((anon, update));
        drop(l.admit(Who::Update, ip).unwrap());
        assert!(matches!(l.admit(Who::Update, ip), Err(Refusal::TooMany { .. })));
        assert_eq!(l.players(), 0);
    }

    #[test]
    fn one_address_cannot_flood() {
        let l = Limits::new(cfg());
        let ip = l.tag("198.51.100.7".parse().unwrap());
        let other = l.tag("198.51.100.8".parse().unwrap());
        for _ in 0..5 {
            drop(l.admit(Who::Anonymous, ip).unwrap());
        }
        assert!(matches!(l.admit(Who::Anonymous, ip), Err(Refusal::TooMany { .. })));
        assert!(l.admit(Who::Anonymous, other).is_ok());
    }

    #[test]
    fn anonymous_concurrency_is_small() {
        let l = Limits::new(LimitConfig { requests_per_minute_per_ip: 1000, anonymous_concurrency: 2, ..cfg() });
        let ip = l.tag("198.51.100.7".parse().unwrap());
        let _a = l.admit(Who::Anonymous, ip).unwrap();
        let _b = l.admit(Who::Anonymous, ip).unwrap();
        assert!(l.admit(Who::Anonymous, ip).is_err());
    }

    #[test]
    fn bytes_wait_once_the_rate_is_used() {
        let now = Instant::now();
        let mut b = Bucket::new(1_000_000, now);
        assert_eq!(b.take(1_000_000, now), Duration::ZERO);
        let w = b.take(500_000, now);
        assert!(w >= Duration::from_millis(499) && w <= Duration::from_millis(501), "{w:?}");
        // After the wait the debt is paid.
        assert_eq!(b.take(0, now + Duration::from_millis(500)), Duration::ZERO);
    }

    #[test]
    fn the_upload_cap_holds_across_players() {
        let l = Limits::new(LimitConfig { upload_bytes_per_sec: 1_000_000, requests_per_minute_per_ip: 1000, ..cfg() });
        let ip = l.tag("203.0.113.5".parse().unwrap());
        let a = l.admit(pass(1), ip).unwrap();
        let b = l.admit(pass(2), ip).unwrap();
        assert_eq!(a.take(1_000_000), Duration::ZERO);
        assert!(b.take(1_000_000) >= Duration::from_millis(900));
    }
}
