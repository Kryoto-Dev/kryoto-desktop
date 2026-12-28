//! Serving KDN objects to players over HTTPS, shared by Kryoto Node and
//! Kryoto Desktop's sharing (kryoto-node/docs/SHARING.md, NODES-SPEC.md,
//! CONTRACT.md) so the two never serve differently.
//!
//! - [`keys`]: the object keys that exist, parsed strictly, and their paths.
//! - [`range`]: the one `Range` a request may carry.
//! - [`limits`]: players at once, rates per pass and per address, the upload
//!   cap; addresses only as keyed tags.
//! - [`pass`]: a player's pass, checked offline against the directory's keys.
//! - [`http`]: answers, another node's signed request, one object file
//!   streamed under a ticket, and the TLS accept loop.
//! - [`tls`]: the self-signed certificate, its pinned SPKI, the server and
//!   pinned client configs.
//! - [`upnp`]: port forwarding on the router and this PC's home address.
//! - [`held`]: a sharer's store: kept pack ranges by release, under a size cap.
//!
//! What only a keeper's node does (placement, filling its share, the served
//! report, Kryos, the mirror app) stays in Kryoto Node.

pub mod held;
pub mod http;
pub mod keys;
pub mod limits;
pub mod pass;
pub mod range;
pub mod tls;
pub mod upnp;
