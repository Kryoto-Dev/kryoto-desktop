//! From a game folder to a store and back to a finished install, every file hashed.

use kryoto_depot::build::{build, Options};
use kryoto_depot::diff::diff;
use kryoto_depot::install::{Install, PROGRESS_FILE};
use kryoto_depot::local::LocalChunks;
use kryoto_depot::manifest::{Manifest, Part, Signer, DEV_GAME_KEY, DEV_SEED};
use kryoto_depot::store::{FolderStore, Index, Source};
use kryoto_depot::{verify, Error};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

fn text(len: usize, seed: u64) -> Vec<u8> {
    let words = ["texture", "mesh", "level", "player", "spawn", "quest", "shader", "audio", "\n", "=", "1.0"];
    let mut out = Vec::with_capacity(len);
    let mut x = seed | 1;
    while out.len() < len {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        out.extend_from_slice(words[(x >> 33) as usize % words.len()].as_bytes());
        out.push(b' ');
    }
    out.truncate(len);
    out
}

fn write(root: &Path, rel: &str, data: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

/// A small game: a big packed data file, many small files, repeats, an empty
/// file and folder, and a DLC.
fn game(root: &Path) {
    write(root, "Game.exe", &noise(3 << 20, 1));
    write(root, "Data/pak0.pak", &[noise(9 << 20, 2), text(6 << 20, 3)].concat());
    for i in 0..300 {
        write(root, &format!("Data/Scripts/s{i:03}.lua"), &text(200 + i * 37, 100 + i as u64));
    }
    write(root, "Redist/vcredist.exe", &noise(700 << 10, 9));
    write(root, "Engine/vcredist_copy.exe", &noise(700 << 10, 9));
    write(root, "Data/empty.cfg", b"");
    std::fs::create_dir_all(root.join("Saves")).unwrap();
    write(root, "DLC/Expansion/pak1.pak", &noise(2 << 20, 77));
}

fn options() -> Options<'static> {
    Options {
        pack_target: Some(4 << 20),
        threads: 4,
        parts: vec![Part { id: "dlc:1".into(), name: "Expansion".into(), default: true }],
        part_of: &|p: &str| p.starts_with("DLC/").then(|| "dlc:1".to_string()),
        ..Options::default()
    }
}

fn hashes(root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for e in walkdir::WalkDir::new(root).min_depth(1) {
        let e = e.unwrap();
        if e.file_type().is_file() {
            let rel = e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if rel == PROGRESS_FILE {
                continue;
            }
            out.insert(rel, hex::encode(ring::digest::digest(&ring::digest::SHA256, &std::fs::read(e.path()).unwrap()).as_ref()));
        }
    }
    out
}

/// Counts what is fetched.
struct Counting<'a> {
    inner: &'a FolderStore,
    requests: AtomicU64,
    bytes: AtomicU64,
}

impl<'a> Counting<'a> {
    fn new(inner: &'a FolderStore) -> Self {
        Counting { inner, requests: AtomicU64::new(0), bytes: AtomicU64::new(0) }
    }
}

impl Source for Counting<'_> {
    fn get(&self, key: &str, offset: u64, len: u64) -> kryoto_depot::Result<Vec<u8>> {
        let out = self.inner.get(key, offset, len)?;
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.bytes.fetch_add(out.len() as u64, Ordering::SeqCst);
        Ok(out)
    }
}

/// Built, signed, and opened again as the app would.
fn publish(src: &Path, store: &FolderStore, opts: &Options) -> (Arc<Manifest>, String) {
    let mut index = store.load_index();
    let (manifest, _report) = build(src, opts, &index, store).unwrap();
    index.absorb(&manifest);
    store.save_index(&index).unwrap();
    let key = Signer::from_seed(&DEV_SEED).unwrap();
    let envelope = manifest.sign(&DEV_GAME_KEY, &key).unwrap();
    let (opened, id) = Manifest::open(&envelope, &[key.public_key()], &DEV_GAME_KEY).unwrap();
    (Arc::new(opened), id)
}

fn all_files(m: &Manifest, parts: &[String]) -> Vec<u32> {
    m.files_of(parts)
}

#[test]
fn installs_byte_for_byte_from_packs_and_from_objects() {
    for packs in [Some(4 << 20), None] {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        game(&src);
        let store = FolderStore::new(tmp.path().join("store")).unwrap();
        let opts = Options { pack_target: packs, ..options() };
        let (m, id) = publish(&src, &store, &opts);
        let dest = tmp.path().join("dest");
        let install = Install::begin(m.clone(), &id, &dest, all_files(&m, &m.default_parts())).unwrap();
        install.run(&store, 4, None).unwrap();
        assert_eq!(hashes(&dest), hashes(&src), "packs: {packs:?}");
        assert!(dest.join("Saves").is_dir(), "empty folders come too");
        assert!(!dest.join(PROGRESS_FILE).exists());
    }
}

#[test]
fn repeats_are_stored_once_across_games() {
    let tmp = tempfile::tempdir().unwrap();
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
    game(&a);
    write(&b, "Other.exe", &noise(1 << 20, 500));
    write(&b, "Redist/vcredist.exe", &noise(700 << 10, 9));
    let mut index = Index::default();
    let (ma, _) = build(&a, &options(), &index, &store).unwrap();
    index.absorb(&ma);
    let (mb, report) = build(&b, &options(), &index, &store).unwrap();
    assert!(report.known_chunks >= 1, "the shared redistributable is not stored again");
    assert!(report.new_plain <= (1 << 20) + 4096, "only the other game's own exe is new: {report:?}");
    // The second game installs from chunks the first one uploaded.
    let dest = tmp.path().join("dest");
    let key = Signer::from_seed(&DEV_SEED).unwrap();
    let (mb, id) = Manifest::open(&mb.sign(&DEV_GAME_KEY, &key).unwrap(), &[key.public_key()], &DEV_GAME_KEY).unwrap();
    let mb = Arc::new(mb);
    Install::begin(mb.clone(), &id, &dest, all_files(&mb, &[])).unwrap().run(&store, 2, None).unwrap();
    assert_eq!(hashes(&dest), hashes(&b));
}

#[test]
fn a_damaged_chunk_is_refused_then_fetched_again() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &Options { pack_target: None, ..options() });
    // Damage the stored object of the exe's first chunk.
    let exe = m.files.iter().find(|f| f.path == "Game.exe").unwrap();
    let chunk = m.chunks[exe.chunks[0] as usize];
    let object = store.path(&kryoto_depot::store::chunk_key(&chunk.id));
    let good = std::fs::read(&object).unwrap();
    let mut bad = good.clone();
    bad[40] ^= 0x10;
    std::fs::write(&object, &bad).unwrap();

    let dest = tmp.path().join("dest");
    let files = all_files(&m, &m.default_parts());
    let install = Install::begin(m.clone(), &id, &dest, files.clone()).unwrap();
    match install.run(&store, 4, None) {
        Err(Error::BadChunk(hex)) => assert_eq!(hex, chunk.id.hex()),
        other => panic!("expected the damaged chunk to be refused, got {other:?}"),
    }
    assert_eq!(install.remaining(), vec![exe.chunks[0]], "everything else went in");
    drop(install);

    // Storage fixed: a resume fetches that one chunk and nothing else.
    std::fs::write(&object, &good).unwrap();
    let counting = Counting::new(&store);
    let install = Install::begin(m.clone(), &id, &dest, files).unwrap();
    install.run(&counting, 4, None).unwrap();
    assert_eq!(counting.requests.load(Ordering::SeqCst), 1);
    assert_eq!(hashes(&dest), hashes(&src));
}

#[test]
fn a_cut_short_pack_fails_cleanly_and_resumes() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    assert!(m.packs.len() > 2);
    let pack = store.path(&kryoto_depot::store::pack_key(&m.packs[1]));
    let whole = std::fs::read(&pack).unwrap();
    std::fs::write(&pack, &whole[..whole.len() / 2]).unwrap();

    let dest = tmp.path().join("dest");
    let files = all_files(&m, &m.default_parts());
    let install = Install::begin(m.clone(), &id, &dest, files.clone()).unwrap();
    assert!(install.run(&store, 4, None).is_err(), "half a pack cannot finish the install");
    let missing = install.remaining().len();
    assert!(missing > 0);
    let in_cut_pack = m.chunks.iter().filter(|c| c.pack.is_some_and(|(p, _)| p == 1)).count();
    assert!(missing <= in_cut_pack, "only chunks of the cut pack are missing ({missing} of {in_cut_pack})");
    drop(install);

    std::fs::write(&pack, &whole).unwrap();
    let counting = Counting::new(&store);
    let install = Install::begin(m.clone(), &id, &dest, files).unwrap();
    assert_eq!(install.remaining().len(), missing, "the progress file kept what was done");
    install.run(&counting, 4, None).unwrap();
    assert!(counting.bytes.load(Ordering::SeqCst) <= whole.len() as u64);
    assert_eq!(hashes(&dest), hashes(&src));
}

#[test]
fn resume_after_a_stop_fetches_only_what_is_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    let dest = tmp.path().join("dest");
    let files = all_files(&m, &m.default_parts());
    let first = Install::begin(m.clone(), &id, &dest, files.clone()).unwrap();
    let plan = first.plan(32 << 20, 256 << 10);
    // Half the requests land, then the app is closed after a checkpoint, and
    // one more lands without one (a crash): that one must be fetched again.
    let half = plan.len() / 2;
    for f in &plan[..half] {
        first.accept_range(f, &store.get(&f.key, f.offset, f.len).unwrap()).unwrap();
    }
    first.checkpoint().unwrap();
    let f = &plan[half];
    first.accept_range(f, &store.get(&f.key, f.offset, f.len).unwrap()).unwrap();
    let left_in_memory = first.remaining().len();
    drop(first);

    let second = Install::begin(m.clone(), &id, &dest, files).unwrap();
    assert!(second.remaining().len() > left_in_memory, "the unconfirmed request is fetched again");
    let fetched_before: u64 = plan[..half].iter().map(|f| f.len).sum();
    let counting = Counting::new(&store);
    second.run(&counting, 4, None).unwrap();
    let total: u64 = plan.iter().map(|f| f.len).sum();
    assert!(counting.bytes.load(Ordering::SeqCst) <= total - fetched_before);
    assert_eq!(hashes(&dest), hashes(&src));
}

#[test]
fn another_signers_manifest_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, _) = build(&src, &options(), &Index::default(), &store).unwrap();
    let stranger = Signer::from_seed(&[9u8; 32]).unwrap();
    let ours = Signer::from_seed(&DEV_SEED).unwrap();
    assert!(matches!(Manifest::open(&m.sign(&DEV_GAME_KEY, &stranger).unwrap(), &[ours.public_key()], &DEV_GAME_KEY), Err(Error::BadSignature)));
}

#[test]
fn an_update_fetches_only_changed_chunks_and_matches_the_new_build() {
    let tmp = tempfile::tempdir().unwrap();
    let v1 = tmp.path().join("v1");
    game(&v1);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m1, id1) = publish(&v1, &store, &options());
    let dest = tmp.path().join("Game");
    let parts = m1.default_parts();
    Install::begin(m1.clone(), &id1, &dest, all_files(&m1, &parts)).unwrap().run(&store, 4, None).unwrap();
    // The player's own file, which an update leaves alone.
    write(&dest, "Saves/slot1.sav", b"my progress");

    // v2: bytes inserted early in the big data file, one script changed, one
    // file added, one removed.
    let v2 = tmp.path().join("v2");
    game(&v2);
    let pak = std::fs::read(v2.join("Data/pak0.pak")).unwrap();
    let mut pak2 = pak[..1 << 20].to_vec();
    pak2.extend_from_slice(&noise(5000, 4242));
    pak2.extend_from_slice(&pak[1 << 20..]);
    write(&v2, "Data/pak0.pak", &pak2);
    write(&v2, "Data/Scripts/s007.lua", &text(9000, 999));
    write(&v2, "Data/new_level.dat", &noise(300 << 10, 31));
    std::fs::remove_file(v2.join("Data/Scripts/s100.lua")).unwrap();
    let (m2, id2) = publish(&v2, &store, &options());

    let d = diff(&m1, &parts, &m2, &parts);
    assert_eq!(d.removed, vec!["Data/Scripts/s100.lua".to_string()]);
    assert_eq!(d.added.len(), 1);
    assert_eq!(d.changed.len(), 2);
    assert!(d.download < (2 << 20), "an update is small: {} bytes to download", d.download);
    assert!(d.reused > (12 << 20), "most of the big file comes from the installed build");

    // Staged beside the game (it stays playable), filled from the installed
    // build, the rest fetched.
    let staging = tmp.path().join(".Game.installing");
    let install = Install::begin(m2.clone(), &id2, &staging, d.to_write()).unwrap();
    let local = LocalChunks::from_manifest(&m1, &dest);
    install.fill_from(&local, None, &|_| {}).unwrap();
    let counting = Counting::new(&store);
    install.run(&counting, 4, None).unwrap();
    let fetched = counting.bytes.load(Ordering::SeqCst);
    assert!(fetched <= d.download + (1 << 20), "fetched {fetched}, the diff said {}", d.download);
    // Swap in: the staged files over the game, the removed ones deleted.
    for &fi in &d.to_write() {
        let rel = &m2.files[fi as usize].path;
        let to = dest.join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::rename(staging.join(rel), to).unwrap();
    }
    for rel in &d.removed {
        std::fs::remove_file(dest.join(rel)).unwrap();
    }
    let mut want = hashes(&v2);
    want.insert("Saves/slot1.sav".into(), hex::encode(ring::digest::digest(&ring::digest::SHA256, b"my progress").as_ref()));
    assert_eq!(hashes(&dest), want);
}

#[test]
fn verify_finds_and_repairs_only_broken_chunks() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    let dest = tmp.path().join("dest");
    let parts = m.default_parts();
    Install::begin(m.clone(), &id, &dest, all_files(&m, &parts)).unwrap().run(&store, 4, None).unwrap();
    assert!(verify::check(&m, &dest, &all_files(&m, &parts), None, &|_| {}).unwrap().damaged.is_empty());

    // One flipped byte deep in the big file, a deleted script, a cut exe, a grown config.
    let pak = dest.join("Data/pak0.pak");
    let mut bytes = std::fs::read(&pak).unwrap();
    bytes[10 << 20] ^= 0xff;
    std::fs::write(&pak, bytes).unwrap();
    std::fs::remove_file(dest.join("Data/Scripts/s042.lua")).unwrap();
    let exe = std::fs::read(dest.join("Game.exe")).unwrap();
    std::fs::write(dest.join("Game.exe"), &exe[..exe.len() - 1000]).unwrap();
    write(&dest, "Data/empty.cfg", b"not empty any more");
    write(&dest, "Mods/mine.txt", b"the player's own");

    let report = verify::check(&m, &dest, &all_files(&m, &parts), None, &|_| {}).unwrap();
    assert_eq!(report.damaged.len(), 4, "{:?}", report.damaged);
    let pak_entry = report.damaged.iter().find(|d| m.files[d.file as usize].path == "Data/pak0.pak").unwrap();
    assert_eq!(pak_entry.chunks.len(), 1, "one chunk of the big file, not all of it");
    let to_fetch = report.damaged_bytes(&m);
    assert!(to_fetch < (5 << 20));

    let repair = Install::repair(m.clone(), &id, &dest, &report.to_repair()).unwrap();
    let counting = Counting::new(&store);
    repair.run(&counting, 4, None).unwrap();
    let mut want = hashes(&src);
    want.insert("Mods/mine.txt".into(), hex::encode(ring::digest::digest(&ring::digest::SHA256, b"the player's own").as_ref()));
    assert_eq!(hashes(&dest), want);
    assert!(verify::check(&m, &dest, &all_files(&m, &parts), None, &|_| {}).unwrap().damaged.is_empty());
}

#[test]
fn files_already_on_disk_are_matched_by_chunk_id() {
    // Preload, or a game installed from an archive before KDN: the same files
    // cut the release's way give the release's chunk ids, so nothing is fetched.
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    let preload = tmp.path().join("preload");
    game(&preload);
    // Kryoto's crack changed the exe after the preload.
    write(&src, "Game.exe", &noise(3 << 20, 2024));
    let (m2, id2) = publish(&src, &store, &options());
    let _ = (m, id);
    let local = LocalChunks::scan(&preload, m2.chunking, None, None).unwrap();
    let dest = tmp.path().join("dest");
    let install = Install::begin(m2.clone(), &id2, &dest, all_files(&m2, &m2.default_parts())).unwrap();
    install.fill_from(&local, None, &|_| {}).unwrap();
    let counting = Counting::new(&store);
    install.run(&counting, 4, None).unwrap();
    let exe = m2.files.iter().find(|f| f.path == "Game.exe").unwrap();
    let exe_sealed: u64 = exe.chunks.iter().map(|&c| u64::from(m2.chunks[c as usize].sealed)).sum();
    assert!(counting.bytes.load(Ordering::SeqCst) <= exe_sealed + (512 << 10), "only the changed exe is fetched");
    assert_eq!(hashes(&dest), hashes(&src));
}

#[test]
fn unticked_parts_are_not_installed() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    let dest = tmp.path().join("dest");
    Install::begin(m.clone(), &id, &dest, all_files(&m, &[])).unwrap().run(&store, 4, None).unwrap();
    assert!(!dest.join("DLC/Expansion/pak1.pak").exists());
    assert!(dest.join("Game.exe").exists());
    // Ticking the DLC later is an update that adds its files.
    let d = diff(&m, &[], &m, &["dlc:1".to_string()]);
    assert_eq!(d.to_write().len(), 1);
    assert!(d.changed.is_empty() && d.removed.is_empty());
}

/// Bytes the store serves instead of its own, once per key.
struct Wrong<'a> {
    inner: &'a FolderStore,
    /// The range asked for is answered with another chunk's sealed bytes.
    swap: std::sync::Mutex<Option<(String, Vec<u8>)>>,
}

impl Source for Wrong<'_> {
    fn get(&self, key: &str, offset: u64, len: u64) -> kryoto_depot::Result<Vec<u8>> {
        let mut swap = self.swap.lock().unwrap();
        if swap.as_ref().is_some_and(|(k, _)| k == key) {
            return Ok(swap.take().unwrap().1);
        }
        self.inner.get(key, offset, len)
    }
}

#[test]
fn another_chunk_served_under_the_right_name_is_refused_and_asked_for_again() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &Options { pack_target: None, ..options() });
    let key_of = |i: usize| kryoto_depot::store::chunk_key(&m.chunks[i].id);
    let other = std::fs::read(store.path(&key_of(1))).unwrap();
    let wrong = Wrong { inner: &store, swap: std::sync::Mutex::new(Some((key_of(0), other))) };
    let dest = tmp.path().join("dest");
    Install::begin(m.clone(), &id, &dest, all_files(&m, &m.default_parts())).unwrap().run(&wrong, 4, None).unwrap();
    assert!(wrong.swap.lock().unwrap().is_none(), "the wrong chunk was served");
    assert_eq!(hashes(&dest), hashes(&src));
}

#[test]
fn after_the_pc_went_down_small_files_are_checked_before_they_are_trusted() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    let dest = tmp.path().join("dest");
    let files = all_files(&m, &m.default_parts());
    let install = Install::begin(m.clone(), &id, &dest, files.clone()).unwrap();
    for f in install.plan(8 << 20, 0) {
        install.accept_range(&f, &store.get(&f.key, f.offset, f.len).unwrap()).unwrap();
    }
    install.checkpoint().unwrap();
    assert!(install.is_complete());
    drop(install);
    // A power cut left a small file at its full size but empty, as NTFS does.
    let script = dest.join("Data/Scripts/s200.lua");
    let len = std::fs::metadata(&script).unwrap().len() as usize;
    std::fs::write(&script, vec![0u8; len]).unwrap();
    // The app only restarted: nothing is read again.
    assert!(Install::resumes(&m, &id, &dest, &files));
    // The PC restarted: the empty file is found out.
    let path = dest.join(PROGRESS_FILE);
    let mut saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    saved["boot"] = "another start".into();
    std::fs::write(&path, saved.to_string()).unwrap();
    let again = Install::begin(m.clone(), &id, &dest, files.clone()).unwrap();
    assert_eq!(again.remaining().len(), 1);
    again.run(&store, 2, None).unwrap();
    assert_eq!(hashes(&dest), hashes(&src));
    // Another selection of files is another install.
    assert!(!Install::resumes(&m, &id, &dest, &files[1..]));
}

#[test]
fn a_game_installed_before_kdn_is_taken_over_where_it_is() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    let old = tmp.path().join("Game");
    game(&old);
    // The player modded one script, and the big file lost its middle.
    write(&old, "Data/Scripts/s010.lua", b"modded");
    let mut pak = std::fs::read(old.join("Data/pak0.pak")).unwrap();
    pak[5 << 20] ^= 1;
    write(&old, "Data/pak0.pak", &pak);
    let all = all_files(&m, &m.default_parts());
    let seen = AtomicU64::new(0);
    let adopted = kryoto_depot::local::adopt(&m, &old, &all, None, &|n| seen.store(n, Ordering::SeqCst)).unwrap();
    assert!(seen.load(Ordering::SeqCst) > 0);
    let left: Vec<u32> = all.iter().copied().filter(|f| !adopted.same.contains(f)).collect();
    let names: Vec<&str> = left.iter().map(|&f| m.files[f as usize].path.as_str()).collect();
    assert_eq!(names, vec!["Data/Scripts/s010.lua", "Data/pak0.pak"]);
    let staging = tmp.path().join(".Game.installing");
    let install = Install::begin(m.clone(), &id, &staging, left).unwrap();
    install.fill_from(&adopted.chunks, None, &|_| {}).unwrap();
    assert_eq!(install.remaining().len(), 2, "one chunk of the big file and the modded script");
    install.run(&store, 2, None).unwrap();
    assert_eq!(hashes(&staging)["Data/pak0.pak"], hashes(&src)["Data/pak0.pak"]);
}

#[test]
fn a_skipped_folder_is_not_read_into() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let opts = Options { skip: &|p| p == "Data/Scripts", ..options() };
    let (m, _) = build(&src, &opts, &Index::default(), &store).unwrap();
    assert!(!m.files.iter().any(|f| f.path.starts_with("Data/Scripts")));
    assert!(m.files.iter().any(|f| f.path == "Data/pak0.pak"));
}

#[test]
fn a_failing_store_fails_the_build() {
    struct Full;
    impl kryoto_depot::store::Sink for Full {
        fn put(&self, _: &str, _: &[u8]) -> kryoto_depot::Result<()> {
            Err(Error::Other("storage is full".into()))
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let e = build(&src, &options(), &Index::default(), &Full).unwrap_err();
    assert_eq!(e.to_string(), "storage is full");
}

/// The game `a_killed_install_...` kills this in the middle of: the test
/// program started again, told by its environment what to install where.
#[test]
fn installs_until_it_is_killed() {
    let Some(at) = std::env::var_os("KDN_TEST_KILL").map(std::path::PathBuf::from) else { return };
    struct Slow(FolderStore);
    impl Source for Slow {
        fn get(&self, key: &str, offset: u64, len: u64) -> kryoto_depot::Result<Vec<u8>> {
            std::thread::sleep(std::time::Duration::from_millis(80));
            self.0.get(key, offset, len)
        }
    }
    let store = Slow(FolderStore::new(at.join("store")).unwrap());
    let key = Signer::from_seed(&DEV_SEED).unwrap();
    let (m, id) = Manifest::open(&std::fs::read(at.join("manifest")).unwrap(), &[key.public_key()], &DEV_GAME_KEY).unwrap();
    let m = Arc::new(m);
    let install = Install::begin(m.clone(), &id, &at.join("dest"), all_files(&m, &m.default_parts())).unwrap();
    for f in install.plan(1 << 20, 0) {
        install.accept_range(&f, &store.get(&f.key, f.offset, f.len).unwrap()).unwrap();
        install.checkpoint().unwrap();
        std::fs::write(at.join("requests"), f.key).unwrap();
    }
    panic!("nobody killed it");
}

#[test]
fn a_killed_install_carries_on_and_comes_out_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (built, _) = build(&src, &options(), &Index::default(), &store).unwrap();
    let key = Signer::from_seed(&DEV_SEED).unwrap();
    let envelope = built.sign(&DEV_GAME_KEY, &key).unwrap();
    std::fs::write(tmp.path().join("manifest"), &envelope).unwrap();
    let (m, id) = Manifest::open(&envelope, &[key.public_key()], &DEV_GAME_KEY).unwrap();
    let m = Arc::new(m);
    let (dest, files) = (tmp.path().join("dest"), all_files(&m, &m.default_parts()));
    let mut left = usize::MAX;
    // Killed twice, at whatever it is doing then.
    for _ in 0..2 {
        let _ = std::fs::remove_file(tmp.path().join("requests"));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "installs_until_it_is_killed", "--nocapture"])
            .env("KDN_TEST_KILL", tmp.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        while !tmp.path().join("requests").exists() {
            assert!(started.elapsed().as_secs() < 60 && child.try_wait().unwrap().is_none(), "it did not get going");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(Install::resumes(&m, &id, &dest, &files), "what was done is on record");
        let now = Install::begin(m.clone(), &id, &dest, files.clone()).unwrap().remaining().len();
        assert!(now > 0 && now < left, "each go got further: {now} left, {left} before");
        left = now;
    }
    let counting = Counting::new(&store);
    let install = Install::begin(m.clone(), &id, &dest, files).unwrap();
    let missing = install.to_download();
    install.run(&counting, 4, None).unwrap();
    assert!(missing < m.download_size());
    assert!(counting.bytes.load(Ordering::SeqCst) <= missing + (1 << 20), "only what was missing was fetched");
    assert_eq!(hashes(&dest), hashes(&src));
}

#[test]
fn a_file_made_again_after_it_was_lost_is_not_taken_for_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    let (dest, files) = (tmp.path().join("dest"), all_files(&m, &m.default_parts()));
    let first = Install::begin(m.clone(), &id, &dest, files.clone()).unwrap();
    for f in first.plan(8 << 20, 0) {
        first.accept_range(&f, &store.get(&f.key, f.offset, f.len).unwrap()).unwrap();
    }
    first.checkpoint().unwrap();
    drop(first);
    std::fs::remove_file(dest.join("Game.exe")).unwrap();
    // Closed again right after the file was made at its full size, empty.
    let missing = Install::begin(m.clone(), &id, &dest, files.clone()).unwrap().remaining();
    assert!(!missing.is_empty());
    let again = Install::begin(m.clone(), &id, &dest, files).unwrap();
    assert_eq!(again.remaining(), missing);
    again.run(&store, 2, None).unwrap();
    assert_eq!(hashes(&dest), hashes(&src));
}

/// More than any disk here has: refused by the disk itself, at the start.
#[test]
fn a_game_that_does_not_fit_fails_before_anything_downloads() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    let mut huge = (*m).clone();
    huge.files.iter_mut().find(|f| f.path == "Data/pak0.pak").unwrap().size = 12 << 40;
    let e = Install::begin(Arc::new(huge), &id, &tmp.path().join("dest"), all_files(&m, &[])).err().expect("12 TB do not fit").to_string();
    assert!(e.contains("Data/pak0.pak"), "{e}");
}

/// A disk that really is full: `KDN_SMALL_DISK=<a folder on a disk with less
/// than 21 MB free>`, for example a tmpfs of 16 MB. The install stops before a
/// byte is fetched, says so, and once there is room it goes in whole.
#[test]
#[ignore = "needs a small disk: KDN_SMALL_DISK"]
fn a_disk_that_is_full_stops_the_install_before_it_starts() {
    let Some(disk) = std::env::var_os("KDN_SMALL_DISK").map(std::path::PathBuf::from) else { return };
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    game(&src);
    let store = FolderStore::new(tmp.path().join("store")).unwrap();
    let (m, id) = publish(&src, &store, &options());
    let dest = disk.join(".Game.installing");
    let e = Install::begin(m.clone(), &id, &dest, all_files(&m, &m.default_parts())).err().expect("the disk is too small for the game");
    let said = e.to_string().to_lowercase();
    assert!(said.contains("space"), "{said}");
    // The base game without its DLC is no smaller than the disk either; its scripts alone are.
    std::fs::remove_dir_all(&dest).unwrap();
    let small: Vec<u32> = (0..m.files.len() as u32).filter(|&f| m.files[f as usize].path.starts_with("Data/Scripts/")).collect();
    let install = Install::begin(m.clone(), &id, &dest, small.clone()).unwrap();
    install.run(&store, 4, None).unwrap();
    drop(install);
    for f in small {
        let f = &m.files[f as usize];
        assert_eq!(std::fs::read(dest.join(&f.path)).unwrap(), std::fs::read(src.join(&f.path)).unwrap(), "{}", f.path);
    }
    std::fs::remove_dir_all(&dest).unwrap();
}
