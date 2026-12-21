//! Publish a game folder into a local KDN store, signed with the development
//! key: what Forge and kryo.to will do together, for the local stand-in
//! (`scripts/kdn-standin.mjs`).
//!
//! cargo run --release --example publish -- <game folder> <store folder> <slug> [version] [--objects]

use kryoto_depot::build::{build, Options};
use kryoto_depot::manifest::{Signer, DEV_GAME_KEY, DEV_SEED};
use kryoto_depot::store::{manifest_key, FolderStore, Sink};
use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let objects = args.iter().any(|a| a == "--objects");
    args.retain(|a| a != "--objects");
    if args.len() < 3 {
        eprintln!("usage: publish <game folder> <store folder> <slug> [version] [--objects]");
        std::process::exit(2);
    }
    let (src, root, slug) = (Path::new(&args[0]), &args[1], &args[2]);
    let version = args.get(3).cloned();
    let store = FolderStore::new(root).expect("store folder");
    let mut index = store.load_index();
    let options = Options { pack_target: if objects { None } else { Some(kryoto_depot::pack::TARGET) }, ..Options::default() };
    let (mut manifest, report) = build(src, &options, &index, &store).expect("build");
    manifest.game = Some(slug.clone());
    manifest.version = version.clone();
    manifest.release = Some(format!("{slug}-{}", version.clone().unwrap_or_else(|| "1".into())));
    manifest.created = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let key = Signer::from_seed(&DEV_SEED).expect("dev key");
    let envelope = manifest.sign(&DEV_GAME_KEY, &key).expect("sign");
    let (_, id) = kryoto_depot::Manifest::open(&envelope, &[key.public_key()], &DEV_GAME_KEY).expect("reopen");
    store.put(&manifest_key(&id), &envelope).expect("store manifest");
    index.absorb(&manifest);
    store.save_index(&index).expect("index");
    let release = serde_json::json!({
        "title": src.file_name().map(|n| n.to_string_lossy().into_owned()),
        "release": manifest.release,
        "version": version,
        "manifestId": id,
        "gameKey": DEV_GAME_KEY.hex(),
        "downloadSize": manifest.download_size(),
        "installSize": manifest.install_size(),
    });
    store.put(&format!("releases/{slug}.json"), serde_json::to_string_pretty(&release).unwrap().as_bytes()).expect("release");
    println!("{}", serde_json::to_string_pretty(&release).unwrap());
    eprintln!("{report:#?}");
}
