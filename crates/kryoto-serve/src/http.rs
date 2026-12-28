//! The HTTP side of serving objects (NODES-SPEC.md, "Node HTTP API").
//!
//! - Answers: [`plain`], [`json`], [`retry`], [`refused`], all with the
//!   [`harden`] headers every answer carries.
//! - [`node_request`]: another node's (or sharer's) signed `GET`, checked.
//! - [`serve_file`]: one object file, one `Range`, throttled by a
//!   [`Ticket`]; [`crate::held::HeldStore::answer`] streams kept ranges the same way.
//! - [`serve_on`] / [`serve_connection`]: the TLS accept loop and one
//!   connection, handing every request to the caller's handler with the
//!   address already turned into an [`IpTag`].
//!
//! The routes themselves (which paths exist, who may have what) are the
//! caller's: Kryoto Node's `server/mod.rs`, Desktop's sharing server.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use bytes::Bytes;
use hyper::header::{HeaderValue, ACCEPT_RANGES, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RETRY_AFTER};
use hyper::{Request, Response, StatusCode};
use kryoto_depot::nodes::{Envelope, NodeRequest};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::keys::Kind;
use crate::limits::{IpTag, Limits, Refusal, Ticket};
use crate::range;

/// Bytes read and sent at a time; the ticket is charged per piece.
pub const PIECE: usize = 64 * 1024;
/// A node's signed request is taken this long either side of now.
pub const NODE_REQUEST_SKEW: u64 = 300;
/// At most this many connections at once; more wait to be accepted.
pub const MAX_CONNECTIONS: usize = 1024;

/// Unix seconds now.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// An empty answer with `status`.
pub fn plain(status: StatusCode) -> Response<Body> {
    let mut r = Response::new(Body::empty());
    *r.status_mut() = status;
    harden(&mut r);
    r
}

/// A JSON answer with `Cache-Control: cache`.
pub fn json(status: StatusCode, v: &serde_json::Value, cache: &'static str) -> Response<Body> {
    let mut r = Response::new(Body::from(serde_json::to_vec(v).unwrap_or_default()));
    *r.status_mut() = status;
    r.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    r.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    harden(&mut r);
    r
}

/// An empty answer with `Retry-After: secs`.
pub fn retry(status: StatusCode, secs: u64) -> Response<Body> {
    let mut r = plain(status);
    if let Ok(v) = HeaderValue::from_str(&secs.to_string()) {
        r.headers_mut().insert(RETRY_AFTER, v);
    }
    r
}

/// The answer for a refusal from [`Limits::admit`]: 429 or 503, with `Retry-After`.
pub fn refused(r: Refusal) -> Response<Body> {
    match r {
        Refusal::TooMany { retry_after } => retry(StatusCode::TOO_MANY_REQUESTS, retry_after),
        Refusal::Full { retry_after } => retry(StatusCode::SERVICE_UNAVAILABLE, retry_after),
    }
}

/// Headers on every answer.
pub fn harden(r: &mut Response<Body>) {
    let h = r.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow, noarchive"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
}

/// What kind of picture an image object is, from its first bytes.
pub fn image_type(head: &[u8]) -> &'static str {
    match head {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f', ..] => "image/avif",
        _ => "application/octet-stream",
    }
}

/// Another node's signed `GET <path>` (CONTRACT.md decision 13): the
/// `X-Kryoto-Node` header value, signed by a key `listed` accepts (hex) that
/// is not `own`, within [`NODE_REQUEST_SKEW`] of `now`, with an empty body.
/// The signer's key when it holds.
pub fn node_request(listed: impl Fn(&str) -> bool, own: &str, header: &str, path: &str, now: u64) -> Option<[u8; 32]> {
    use base64::Engine as _;
    if header.len() > 4096 {
        return None;
    }
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(header.trim()).ok()?;
    let env: Envelope = serde_json::from_slice(&raw).ok()?;
    let signer = env.signer()?;
    let hex = hex::encode(signer);
    if hex == own || !listed(&hex) {
        return None;
    }
    let r: NodeRequest = env.open(&[signer], "node-request").ok()?;
    let empty = hex::encode(ring::digest::digest(&ring::digest::SHA256, b""));
    (r.method == "GET" && r.path == path && r.ts.abs_diff(now) <= NODE_REQUEST_SKEW && r.body_sha256 == empty).then_some(signer)
}

/// Told about an answer's bytes as they go (the node's stats and served
/// report; a sharer's own numbers). Runs on the answer's stream.
pub trait Progress: Send + 'static {
    /// Once, before the first byte: how many bytes the answer promises.
    fn started(&mut self, _count: u64) {}
    /// After each piece went out (and its wait under the ticket's rates).
    fn sent(&mut self, n: u64);
}

/// No numbers kept.
pub struct NoProgress;
impl Progress for NoProgress {
    fn sent(&mut self, _n: u64) {}
}

/// The object file could not be opened: the caller answers 404 and counts it as not held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotHeld;

/// One object file, with the request's `Range` header (one range only; 416
/// for several or one past the end). 200 for no range, 206 for one. `Err`
/// only when the file does not open; a folder or unreadable size is a 404
/// answer. `Cache-Control: immutable` (objects are named by their hash).
pub async fn serve_file(path: &Path, kind: Kind, range_header: Option<&str>, ticket: Ticket, progress: impl Progress) -> Result<Response<Body>, NotHeld> {
    let Ok(mut file) = tokio::fs::File::open(path).await else { return Err(NotHeld) };
    let Ok(meta) = file.metadata().await else { return Ok(plain(StatusCode::NOT_FOUND)) };
    if !meta.is_file() {
        return Ok(plain(StatusCode::NOT_FOUND));
    }
    let len = meta.len();
    let (status, start, end) = match range::wanted(range_header, len) {
        range::Wanted::Whole => (StatusCode::OK, 0, len.saturating_sub(1)),
        range::Wanted::Part { start, end } => (StatusCode::PARTIAL_CONTENT, start, end),
        range::Wanted::Unsatisfiable => {
            let mut r = plain(StatusCode::RANGE_NOT_SATISFIABLE);
            if let Ok(v) = HeaderValue::from_str(&format!("bytes */{len}")) {
                r.headers_mut().insert(CONTENT_RANGE, v);
            }
            return Ok(r);
        }
    };
    let count = if len == 0 { 0 } else { end - start + 1 };
    let content_type = if kind == Kind::Image {
        let mut head = [0u8; 16];
        let n = file.read(&mut head).await.unwrap_or(0);
        image_type(&head[..n])
    } else {
        "application/octet-stream"
    };
    if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return Ok(plain(StatusCode::INTERNAL_SERVER_ERROR));
    }
    let total = (status == StatusCode::PARTIAL_CONTENT).then(|| format!("bytes {start}-{end}/{len}"));
    Ok(streamed(vec![(file, count)], status, content_type, count, total, ticket, progress))
}

/// An answer that sends `parts` (each an open file at its start, and how many
/// bytes to read from it) one after another. `content_range`: the whole
/// `Content-Range` value for a 206.
pub(crate) fn streamed(
    parts: Vec<(tokio::fs::File, u64)>,
    status: StatusCode,
    content_type: &'static str,
    count: u64,
    content_range: Option<String>,
    ticket: Ticket,
    mut progress: impl Progress,
) -> Response<Body> {
    progress.started(count);
    struct Flow<P> {
        parts: std::vec::IntoIter<(tokio::fs::File, u64)>,
        file: Option<(tokio::fs::File, u64)>,
        ticket: Ticket,
        progress: P,
    }
    let mut parts = parts.into_iter();
    let file = parts.next();
    let flow = Flow { parts, file, ticket, progress };
    let stream = futures_util::stream::unfold(flow, |mut f| async move {
        loop {
            let (file, left) = f.file.as_mut()?;
            if *left == 0 {
                f.file = f.parts.next();
                continue;
            }
            let want = (*left as usize).min(PIECE);
            let mut buf = vec![0u8; want];
            let n = match file.read(&mut buf).await {
                Ok(0) | Err(_) => return None,
                Ok(n) => n,
            };
            buf.truncate(n);
            let wait = f.ticket.take(n as u64);
            if wait > Duration::ZERO {
                tokio::time::sleep(wait).await;
            }
            f.progress.sent(n as u64);
            *left -= n as u64;
            return Some((Ok::<Bytes, std::io::Error>(Bytes::from(buf)), f));
        }
    });
    let mut r = Response::new(Body::from_stream(stream));
    *r.status_mut() = status;
    let h = r.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    h.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    if let Ok(v) = HeaderValue::from_str(&count.to_string()) {
        h.insert(CONTENT_LENGTH, v);
    }
    if let Some(v) = content_range.and_then(|v| HeaderValue::from_str(&v).ok()) {
        h.insert(CONTENT_RANGE, v);
    }
    harden(&mut r);
    r
}

/// Serving: TLS on `listener` until `stop` changes, at most
/// [`MAX_CONNECTIONS`] at once. Every connection's address becomes a tag
/// (`limits.tag`) at accept time and is not kept anywhere; each request goes
/// to `handler(tag, request)`.
pub async fn serve_on<H, F>(limits: Limits, tls: Arc<rustls::ServerConfig>, listener: tokio::net::TcpListener, mut stop: tokio::sync::watch::Receiver<bool>, handler: H)
where
    H: Fn(IpTag, Request<Body>) -> F + Clone + Send + Sync + 'static,
    F: Future<Output = Response<Body>> + Send + 'static,
{
    let acceptor = tokio_rustls::TlsAcceptor::from(tls);
    let slots = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    loop {
        let permit = tokio::select! {
            p = slots.clone().acquire_owned() => match p { Ok(p) => p, Err(_) => return },
            _ = stop.changed() => return,
        };
        let accepted = tokio::select! {
            a = listener.accept() => a,
            _ = stop.changed() => return,
        };
        // The address becomes a keyed tag here and is not kept anywhere.
        let Ok((tcp, addr)) = accepted else { continue };
        let tag = limits.tag(addr.ip());
        let _ = tcp.set_nodelay(true);
        let (handler, acceptor, mut stop) = (handler.clone(), acceptor.clone(), stop.clone());
        tokio::spawn(async move {
            let _permit = permit;
            let Ok(Ok(tls)) = tokio::time::timeout(Duration::from_secs(10), acceptor.accept(tcp)).await else { return };
            tokio::select! {
                _ = serve_connection(tag, hyper_util::rt::TokioIo::new(tls), handler) => {}
                _ = stop.changed() => {}
            }
        });
    }
}

/// One connection (HTTP/1.1 or HTTP/2), every request to `handler(tag, request)`.
pub async fn serve_connection<I, H, F>(tag: IpTag, io: I, handler: H)
where
    I: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
    H: Fn(IpTag, Request<Body>) -> F + Clone + Send + Sync + 'static,
    F: Future<Output = Response<Body>> + Send + 'static,
{
    let svc = hyper::service::service_fn(move |req: Request<hyper::body::Incoming>| {
        let handler = handler.clone();
        async move { Ok::<_, std::convert::Infallible>(handler(tag, req.map(Body::new)).await) }
    });
    let mut builder = hyper_util::server::conn::auto::Builder::new(hyper_util::rt::TokioExecutor::new());
    builder.http1().timer(hyper_util::rt::TokioTimer::new()).header_read_timeout(Duration::from_secs(10)).max_buf_size(64 * 1024);
    builder.http2().max_concurrent_streams(32).max_header_list_size(16 * 1024).timer(hyper_util::rt::TokioTimer::new()).keep_alive_interval(Some(Duration::from_secs(30)));
    let _ = builder.serve_connection(io, svc).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use kryoto_depot::nodes::public_key_of;

    #[test]
    fn pictures_are_told_by_their_first_bytes() {
        assert_eq!(image_type(b"\x89PNG\r\n"), "image/png");
        assert_eq!(image_type(b"\xff\xd8\xff\xe0"), "image/jpeg");
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8"), "image/webp");
        assert_eq!(image_type(b"\0\0\0\x1cftypavif"), "image/avif");
        assert_eq!(image_type(b"<svg"), "application/octet-stream");
    }

    #[test]
    fn a_node_request_holds_only_for_its_path_signer_and_time() {
        let seed = [21u8; 32];
        let me = hex::encode(public_key_of(&[22; 32]).unwrap());
        let them = hex::encode(public_key_of(&seed).unwrap());
        let now = 1_800_000_000;
        let header = |path: &str, ts: u64| NodeRequest::header(&seed, "GET", path, ts, b"").unwrap();
        let listed = |k: &str| k == them;
        assert!(node_request(listed, &me, &header("/o/x", now), "/o/x", now).is_some());
        assert!(node_request(listed, &me, &header("/o/x", now), "/o/y", now).is_none(), "another path");
        assert!(node_request(listed, &me, &header("/o/x", now - 301), "/o/x", now).is_none(), "too old");
        assert!(node_request(|_| false, &me, &header("/o/x", now), "/o/x", now).is_none(), "not listed");
        assert!(node_request(listed, &them, &header("/o/x", now), "/o/x", now).is_none(), "itself");
        assert!(node_request(listed, &me, "not base64", "/o/x", now).is_none());
    }
}
