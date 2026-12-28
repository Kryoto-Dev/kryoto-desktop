//! Object keys a node serves, parsed strictly (NODES-SPEC.md, "Node HTTP API").
//!
//! Only these shapes exist; anything else is a 404 before a file is looked at:
//!
//! - `packs/<64 hex>`
//! - `chunks/<2 hex>/<64 hex>`, the folder being the name's first two characters
//! - `manifests/<64 hex>.kdnm`
//! - `catalog/<64 hex>`, `img/<64 hex>`, `keys/<64 hex>`
//! - `app/<64 hex>` (a signed app update) and `backup/<64 hex>` (Kryoto's own
//!   code, encrypted to the owner's backup key; CONTRACT.md decision 19)
//!
//! Lowercase hex only, no percent-encoding, no dots beyond `.kdnm`, no empty
//! parts. A parsed key is turned into a path from its own parts, never from
//! the request's text.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// The catalog's index and per-game shards.
    Catalog,
    /// The encrypted game-key bundle (nodes never open it).
    Keys,
    Image,
    /// A signed app update file (decision 20). On every node.
    App,
    Manifest,
    Pack,
    Chunk,
    /// An encrypted code backup (decision 22). By placement; nodes never open it.
    Backup,
}

impl Kind {
    /// Whether every node keeps it regardless of placement (spec: the catalog,
    /// its images and the key bundle are on every node).
    pub fn everywhere(self) -> bool {
        matches!(self, Kind::Catalog | Kind::Keys | Kind::Image | Kind::App)
    }
    /// Part of "the whole catalog": named by the catalog, served by kryo.to's
    /// `/api/nodes/o/` too (app updates are on every node but are not this).
    pub fn catalog(self) -> bool {
        matches!(self, Kind::Catalog | Kind::Keys | Kind::Image)
    }
    /// Whether it is game data (shown as "your share of the games").
    pub fn game(self) -> bool {
        matches!(self, Kind::Manifest | Kind::Pack | Kind::Chunk)
    }
    /// Fill order (decision 19): catalog, images, key bundle, app updates, game data, then code backups.
    pub fn rank(self) -> u8 {
        match self {
            Kind::Catalog => 0,
            Kind::Image => 1,
            Kind::Keys => 2,
            Kind::App => 3,
            Kind::Manifest => 4,
            Kind::Pack | Kind::Chunk => 5,
            Kind::Backup => 6,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectKey {
    pub kind: Kind,
    /// The 64-hex name (for a chunk, its object name).
    pub name: String,
}

fn hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ObjectKey {
    pub fn parse(key: &str) -> Option<ObjectKey> {
        if key.len() > 100 {
            return None;
        }
        let (head, rest) = key.split_once('/')?;
        let (kind, name) = match head {
            "packs" => (Kind::Pack, rest),
            "catalog" => (Kind::Catalog, rest),
            "img" => (Kind::Image, rest),
            "keys" => (Kind::Keys, rest),
            "app" => (Kind::App, rest),
            "backup" => (Kind::Backup, rest),
            "manifests" => (Kind::Manifest, rest.strip_suffix(".kdnm")?),
            "chunks" => {
                let (dir, name) = rest.split_once('/')?;
                if dir.len() != 2 || !hex64(name) || !name.starts_with(dir) {
                    return None;
                }
                (Kind::Chunk, name)
            }
            _ => return None,
        };
        // kryoto-depot's own check decides too, so Desktop and the node never disagree.
        (hex64(name) && kryoto_depot::nodes::is_object_key(key)).then(|| ObjectKey { kind, name: name.to_string() })
    }

    /// The key as KDN writes it (the inverse of `parse`).
    pub fn as_key(&self) -> String {
        match self.kind {
            Kind::Pack => format!("packs/{}", self.name),
            Kind::Catalog => format!("catalog/{}", self.name),
            Kind::Image => format!("img/{}", self.name),
            Kind::Keys => format!("keys/{}", self.name),
            Kind::App => format!("app/{}", self.name),
            Kind::Backup => format!("backup/{}", self.name),
            Kind::Manifest => format!("manifests/{}.kdnm", self.name),
            Kind::Chunk => format!("chunks/{}/{}", &self.name[..2], self.name),
        }
    }

    /// Where it lives under the store's root (the same layout as kryoto-depot's FolderStore).
    pub fn path_in(&self, root: &Path) -> PathBuf {
        let mut p = root.to_path_buf();
        match self.kind {
            Kind::Pack => p.push("packs"),
            Kind::Catalog => p.push("catalog"),
            Kind::Image => p.push("img"),
            Kind::Keys => p.push("keys"),
            Kind::App => p.push("app"),
            Kind::Backup => p.push("backup"),
            Kind::Manifest => {
                p.push("manifests");
                p.push(format!("{}.kdnm", self.name));
                return p;
            }
            Kind::Chunk => {
                p.push("chunks");
                p.push(&self.name[..2]);
            }
        }
        p.push(&self.name);
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn every_real_shape_round_trips() {
        for k in
            [format!("packs/{H}"), format!("catalog/{H}"), format!("img/{H}"), format!("keys/{H}"), format!("app/{H}"), format!("backup/{H}"), format!("manifests/{H}.kdnm"), format!("chunks/01/{H}")]
        {
            let parsed = ObjectKey::parse(&k).unwrap_or_else(|| panic!("{k}"));
            assert_eq!(parsed.as_key(), k);
        }
    }

    #[test]
    fn nothing_else_parses() {
        let up = H.to_ascii_uppercase();
        let bad = [
            String::new(),
            "packs".into(),
            "packs/".into(),
            format!("packs/{up}"),
            format!("packs/{H}/"),
            format!("/packs/{H}"),
            format!("packs/{H}0"),
            format!("packs/{}", &H[1..]),
            format!("packs/../{H}"),
            format!("packs/%2e%2e/{H}"),
            format!("manifests/{H}"),
            format!("manifests/{H}.kdnm.x"),
            format!("chunks/02/{H}"),
            format!("chunks/0/{H}"),
            format!("chunks/{H}"),
            format!("chunks/01/{H}/x"),
            format!("index.json/{H}"),
            format!("img\\{H}"),
            format!("img/{H}\0"),
            format!("img/{H} "),
            format!("Img/{H}"),
            format!("apps/{H}"),
            format!("backups/{H}"),
            format!("app/{H}.exe"),
        ];
        for k in bad {
            assert_eq!(ObjectKey::parse(&k), None, "{k:?}");
        }
    }

    /// Fuzz-ish: random bytes and mutations of good keys never parse into a
    /// key whose path leaves the root or whose text differs from the input.
    #[test]
    fn random_input_never_escapes() {
        let root = Path::new("/store");
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let alphabet: Vec<u8> = b"0123456789abcdefABCDEF/._-%\\:\0 packschunksimgkeyscatalogmanifests.kdnm".to_vec();
        let goods = [format!("packs/{H}"), format!("chunks/01/{H}"), format!("manifests/{H}.kdnm")];
        for i in 0..200_000 {
            let input: String = if i % 2 == 0 {
                let len = (next() % 90) as usize;
                (0..len).map(|_| alphabet[(next() % alphabet.len() as u64) as usize] as char).collect()
            } else {
                let mut b = goods[(next() % 3) as usize].clone().into_bytes();
                for _ in 0..(next() % 3 + 1) {
                    let at = (next() as usize) % b.len();
                    match next() % 3 {
                        0 => b[at] = alphabet[(next() % alphabet.len() as u64) as usize],
                        1 => {
                            b.remove(at);
                        }
                        _ => b.insert(at, alphabet[(next() % alphabet.len() as u64) as usize]),
                    }
                }
                String::from_utf8_lossy(&b).into_owned()
            };
            if let Some(k) = ObjectKey::parse(&input) {
                assert_eq!(k.as_key(), input);
                let p = k.path_in(root);
                assert!(p.starts_with(root));
                assert!(p.components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::RootDir)), "{p:?}");
            }
        }
    }

    #[test]
    fn fill_order_puts_the_catalog_first() {
        // Decision 19: catalog, images, key bundle, app updates, game data, code backups.
        let mut kinds = [Kind::Backup, Kind::Chunk, Kind::App, Kind::Image, Kind::Keys, Kind::Catalog, Kind::Manifest];
        kinds.sort_by_key(|k| k.rank());
        assert_eq!(kinds[..4], [Kind::Catalog, Kind::Image, Kind::Keys, Kind::App]);
        assert_eq!(kinds[6], Kind::Backup);
        assert!(Kind::Image.everywhere() && Kind::Keys.everywhere() && Kind::App.everywhere() && !Kind::Pack.everywhere() && !Kind::Backup.everywhere());
        assert!(!Kind::App.catalog() && !Kind::App.game() && !Kind::Backup.game() && Kind::Chunk.game());
    }
}
