//! Notes: the player's own lines beside a game (a code, a quest step, a
//! server's address) or for everything (Global). Written in the Kryoto
//! Overlay over the game (src/shell/Companion.tsx) and on the game's Library
//! page beside its screenshots (src/notes/).
//!
//! Kept on this PC, in `notes.json` in the app's data folder. An entry goes to
//! the player's Kryoto account only when they say so (`sync`): that note,
//! all of them, or every note from then on (Settings, `notes_sync`). Synced
//! entries are private to the account, come back on every PC it signs in on
//! (kryo.to `/api/account/notes`, src/lib/notes-sync.ts carries them) and
//! show only while that account is signed in here. A game's notes are a list of entries, each
//! stamped with the build of that game installed when it was written (the
//! kryo.to version, the archive it came from, its Steam branch), because one
//! game's notes can span several builds Kryoto installed over time.
//!
//! Before this, the overlay kept one plain text per game (and one general) in
//! the page's own storage; the page brings those over once (`notes_import`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, Runtime};

/// The notes that belong to no game.
pub const GLOBAL: &str = "global";
/// Characters in one entry, as the old note box allowed.
const MAX_TEXT: usize = 10_000;
/// Entries one writer (this PC, or an account) keeps in one game's notes: a
/// new one past it is refused, nothing is dropped. What the account sends
/// back is not counted here (kryo.to holds each account to its own limit).
const MAX_ENTRIES: usize = 500;
/// Matches a search returns.
const MAX_HITS: usize = 60;

/// The build a game had when an entry was written.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Stamp {
    /// kryo.to's version label of the release installed (`v1.4.2`, `Build 17349210`).
    pub version: Option<String>,
    /// The start of the SHA-256 of the archive it was installed from: tells
    /// two uploads of the same version apart.
    pub build: Option<String>,
    /// The Steam branch, when it is not the public one.
    pub branch: Option<String>,
    /// The release's source label on kryo.to ("Steam + Kryoto Online").
    pub source: Option<String>,
    /// A build kept under Versions rather than the current one.
    pub kept: bool,
    /// Installed from the player's own file that matched nothing kryo.to lists.
    pub unverified: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub id: String,
    pub text: String,
    /// Milliseconds since 1970.
    pub created_at: u64,
    pub edited_at: Option<u64>,
    /// None for Global, and for a note brought over from before builds were kept.
    pub stamp: Option<Stamp>,
    /// Brought over from the overlay's old note box: written some time before.
    pub imported: bool,
    /// Shown on the overlay's first screen.
    pub pinned: bool,
    /// Kept on the account too.
    pub sync: bool,
    /// The account (its K// id, which a new username does not change) a synced
    /// entry belongs to; it shows only while that account is signed in here.
    pub owner: Option<String>,
    /// Changed since the account last took it.
    pub dirty: bool,
    /// When anything about it last changed (text, pin), milliseconds: the
    /// later change wins when two PCs changed the same entry.
    pub updated_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Book {
    /// The game's title when last written to, so its notes still have a name
    /// after it leaves the library.
    title: Option<String>,
    /// Oldest first.
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Stored {
    books: BTreeMap<String, Book>,
    /// The overlay's old notes were brought over.
    imported: bool,
    /// Synced entries deleted here that the account has not been told of yet:
    /// `(owner, id)`. Only ids: the words went with the delete.
    gone: Vec<(String, String)>,
    /// Per account, how far the account's changes have been read (its own clock).
    cursors: BTreeMap<String, String>,
}

/// One game's notes (or Global's), newest first.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesBook {
    pub id: String,
    pub title: Option<String>,
    pub entries: Vec<Entry>,
}

/// A notes list in the switcher: which, how many, when last written.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesShelf {
    pub id: String,
    pub title: Option<String>,
    pub count: usize,
    pub updated: u64,
}

/// An entry a search found, with the notes it is in.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesHit {
    pub book: String,
    pub title: Option<String>,
    pub entry: Entry,
}

static STORE: Mutex<Option<Stored>> = Mutex::new(None);
/// The account signed in here (its id), told by the page.
static OWNER: Mutex<Option<String>> = Mutex::new(None);

fn owner() -> Option<String> {
    OWNER.lock().ok().and_then(|o| o.clone())
}

/// An entry the person here may see: their own on this PC, or their account's.
pub fn visible(e: &Entry, owner: Option<&str>) -> bool {
    match e.owner.as_deref() {
        None => true,
        Some(o) => owner == Some(o),
    }
}

fn file<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("notes.json"))
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// What the notes file holds. Only a file that is not there is empty: one
/// that another program holds or that cannot be read for now is an error, so
/// nothing is written over it. A file that is not notes any more is kept
/// aside under its own name first, and only then started over.
fn read_stored(path: &std::path::Path) -> Result<Stored, String> {
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<Stored>(&bytes) {
            Ok(s) => Ok(s),
            Err(e) => {
                let aside = path.with_extension(format!("json.unreadable-{}", now_ms()));
                std::fs::rename(path, &aside).map_err(|re| format!("Your notes file could not be read ({e}) and could not be set aside ({re}). Nothing was changed."))?;
                crate::logging::warn("notes", &format!("notes.json could not be read ({e}); kept as {}", aside.display()));
                Ok(Stored::default())
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(e) => Err(format!("Your notes could not be read just now ({e}). Another program may be using the file; try again in a moment.")),
    }
}

/// Read, change and save under one lock. A change is kept in memory only once
/// it is on disk, so a failed save tried again does not make two of a note.
fn with<R: Runtime, T>(app: &AppHandle<R>, save: bool, change: impl FnOnce(&mut Stored) -> Result<T, String>) -> Result<T, String> {
    let mut slot = STORE.lock().map_err(|_| "notes lock poisoned".to_string())?;
    let path = file(app)?;
    if slot.is_none() {
        *slot = Some(read_stored(&path)?);
    }
    let stored = slot.as_mut().ok_or("notes unavailable")?;
    if !save {
        return change(stored);
    }
    let mut next = stored.clone();
    let out = change(&mut next)?;
    crate::saves::write_json(&path, &next)?;
    *stored = next;
    Ok(out)
}

/// A notes list's name: `global`, or a library game's id.
fn valid_book(book: &str) -> Result<(), String> {
    if book.is_empty() || book.len() > 200 || book.chars().any(char::is_control) {
        return Err("Those notes do not exist.".into());
    }
    Ok(())
}

/// The text as kept: trimmed at the end, at most `MAX_TEXT` characters, and
/// without the private-use characters the rich-text renderer reserves for
/// mentions it resolved (src/rich/mentions.ts).
pub fn clean_text(text: &str) -> String {
    let kept: String = text.chars().filter(|c| *c != '\u{E000}' && *c != '\u{E001}').take(MAX_TEXT).collect();
    kept.trim_end().to_string()
}

/// The build a library game has now.
pub fn stamp_of(game: &crate::library::LibraryGame) -> Stamp {
    let branch = game.steam_branch.clone().filter(|b| !b.is_empty() && !b.eq_ignore_ascii_case("public"));
    Stamp {
        version: game.version.clone().filter(|v| !v.trim().is_empty()),
        build: game.build_sha.as_deref().map(|s| s.chars().take(12).collect::<String>()).filter(|s| !s.is_empty()),
        branch,
        source: game.source.clone().filter(|s| !s.trim().is_empty()),
        kept: game.pinned_version.is_some(),
        unverified: game.unverified,
    }
}

/// Time first, then 8 random bytes: unique across every PC an account syncs from.
fn new_id(entries: &[Entry]) -> String {
    loop {
        let mut b = [0u8; 8];
        let _ = getrandom::fill(&mut b);
        let id = format!("{:x}-{}", now_ms(), hex::encode(b));
        if !entries.iter().any(|e| e.id == id) {
            return id;
        }
    }
}

/// An id a PC made (`new_id`, or the older time-only ones): what the account accepts.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn view(id: &str, book: Option<&Book>, owner: Option<&str>) -> NotesBook {
    NotesBook {
        id: id.to_string(),
        title: book.and_then(|b| b.title.clone()),
        entries: book.map(|b| b.entries.iter().rev().filter(|e| visible(e, owner)).cloned().collect()).unwrap_or_default(),
    }
}

/// A change to an entry: marked for the account when it is kept there.
fn touched(e: &mut Entry) {
    // Always later than the change it follows, also one another PC made with a
    // clock ahead of this one: the account would refuse it as the older change.
    e.updated_at = now_ms().max(e.updated_at + 1);
    if e.sync {
        e.dirty = true;
    }
}

/// What a library game is called and has installed, when it is one.
fn game_of<R: Runtime>(app: &AppHandle<R>, book: &str) -> Option<crate::library::LibraryGame> {
    if book == GLOBAL {
        return None;
    }
    crate::library::load(app).ok()?.iter().find(|g| g.id == book).cloned()
}

/// Whether `text` holds every word of `query`, case aside. Pure, for the tests.
pub fn matches(text: &str, title: Option<&str>, query: &str) -> bool {
    let hay = format!("{} {}", title.unwrap_or(""), text).to_lowercase();
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    !words.is_empty() && words.iter().all(|w| hay.contains(w.as_str()))
}

/// One game's notes, or Global's (`global`), newest first.
#[tauri::command(async)]
pub fn notes_book(app: AppHandle, book: String) -> Result<NotesBook, String> {
    valid_book(&book)?;
    let title = game_of(&app, &book).map(|g| g.title);
    let who = owner();
    with(&app, false, |s| {
        let mut v = view(&book, s.books.get(&book), who.as_deref());
        if title.is_some() {
            v.title = title;
        }
        Ok(v)
    })
}

/// Every game with notes, most recently written first (Global is not listed).
#[tauri::command(async)]
pub fn notes_shelves(app: AppHandle) -> Result<Vec<NotesShelf>, String> {
    let who = owner();
    with(&app, false, |s| {
        let mut list: Vec<NotesShelf> = s
            .books
            .iter()
            .filter(|(id, _)| id.as_str() != GLOBAL)
            .filter_map(|(id, b)| {
                let seen: Vec<&Entry> = b.entries.iter().filter(|e| visible(e, who.as_deref())).collect();
                (!seen.is_empty()).then(|| NotesShelf {
                    id: id.clone(),
                    title: b.title.clone(),
                    count: seen.len(),
                    updated: seen.iter().map(|e| e.edited_at.unwrap_or(e.created_at)).max().unwrap_or(0),
                })
            })
            .collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.updated));
        Ok(list)
    })
}

/// A new entry, stamped with the build installed now. `sync`: kept on the
/// signed-in account too (Settings has every note synced).
#[tauri::command(async)]
pub fn notes_add(app: AppHandle, book: String, text: String, sync: Option<bool>) -> Result<Entry, String> {
    valid_book(&book)?;
    let text = clean_text(&text);
    if text.trim().is_empty() {
        return Err("Write something first.".into());
    }
    let game = game_of(&app, &book);
    let who = owner().filter(|_| sync == Some(true));
    with(&app, true, |s| {
        let b = s.books.entry(book.clone()).or_default();
        // Counted for whoever writes (this PC's own, or the account's): one
        // account's notes never make room by taking another's, and nothing is
        // ever dropped to make room.
        if b.entries.iter().filter(|e| e.owner == who).count() >= MAX_ENTRIES {
            return Err(format!("These notes are full ({MAX_ENTRIES} notes). Delete some to write more."));
        }
        if let Some(g) = &game {
            b.title = Some(g.title.clone());
        }
        let now = now_ms();
        let entry = Entry {
            id: new_id(&b.entries),
            text,
            created_at: now,
            edited_at: None,
            stamp: game.as_ref().map(stamp_of),
            imported: false,
            pinned: false,
            sync: who.is_some(),
            dirty: who.is_some(),
            owner: who.clone(),
            updated_at: now,
        };
        b.entries.push(entry.clone());
        Ok(entry)
    })
}

/// New words for an entry. Its build stays the one it was written for.
#[tauri::command(async)]
pub fn notes_edit(app: AppHandle, book: String, id: String, text: String) -> Result<Entry, String> {
    valid_book(&book)?;
    let text = clean_text(&text);
    if text.trim().is_empty() {
        return Err("Write something first, or delete the note.".into());
    }
    let who = owner();
    with(&app, true, |s| {
        let entry = s
            .books
            .get_mut(&book)
            .and_then(|b| b.entries.iter_mut().find(|e| e.id == id && visible(e, who.as_deref())))
            .ok_or("That note was deleted.")?;
        if entry.text != text {
            entry.text = text;
            entry.edited_at = Some(now_ms());
            touched(entry);
        }
        Ok(entry.clone())
    })
}

/// Pinned to the overlay's first screen, or not any more.
#[tauri::command(async)]
pub fn notes_pin(app: AppHandle, book: String, id: String, pinned: bool) -> Result<Entry, String> {
    valid_book(&book)?;
    let who = owner();
    with(&app, true, |s| {
        let entry = s
            .books
            .get_mut(&book)
            .and_then(|b| b.entries.iter_mut().find(|e| e.id == id && visible(e, who.as_deref())))
            .ok_or("That note was deleted.")?;
        if entry.pinned != pinned {
            entry.pinned = pinned;
            touched(entry);
        }
        Ok(entry.clone())
    })
}

/// The pinned entries of these notes (Global and the game being played), newest first.
#[tauri::command(async)]
pub fn notes_pinned(app: AppHandle, books: Vec<String>) -> Result<Vec<NotesHit>, String> {
    let who = owner();
    with(&app, false, |s| {
        let mut hits: Vec<NotesHit> = books
            .iter()
            .filter_map(|id| s.books.get(id).map(|b| (id, b)))
            .flat_map(|(id, b)| {
                b.entries
                    .iter()
                    .filter(|e| e.pinned && visible(e, who.as_deref()))
                    .map(|e| NotesHit { book: id.clone(), title: b.title.clone(), entry: e.clone() })
            })
            .collect();
        hits.sort_by_key(|h| std::cmp::Reverse(h.entry.created_at));
        Ok(hits)
    })
}

#[tauri::command(async)]
pub fn notes_remove(app: AppHandle, book: String, id: String) -> Result<(), String> {
    valid_book(&book)?;
    let who = owner();
    with(&app, true, |s| {
        if let Some(b) = s.books.get_mut(&book) {
            // A synced entry leaves the account too, at the next sync: only its id waits.
            if let Some(e) = b.entries.iter().find(|e| e.id == id && visible(e, who.as_deref())) {
                if let (true, Some(o)) = (e.sync, e.owner.clone()) {
                    s.gone.push((o, e.id.clone()));
                }
            }
            b.entries.retain(|e| !(e.id == id && visible(e, who.as_deref())));
            if b.entries.is_empty() {
                s.books.remove(&book);
            }
        }
        Ok(())
    })
}

/// Entries holding every word of `query`, in all notes, newest first.
#[tauri::command(async)]
pub fn notes_search(app: AppHandle, query: String) -> Result<Vec<NotesHit>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let who = owner();
    with(&app, false, |s| {
        let mut hits: Vec<NotesHit> = s
            .books
            .iter()
            .flat_map(|(id, b)| {
                b.entries
                    .iter()
                    .filter(|e| visible(e, who.as_deref()) && matches(&e.text, b.title.as_deref(), &query))
                    .map(|e| NotesHit { book: id.clone(), title: b.title.clone(), entry: e.clone() })
            })
            .collect();
        hits.sort_by_key(|h| std::cmp::Reverse(h.entry.created_at));
        hits.truncate(MAX_HITS);
        Ok(hits)
    })
}

/// The overlay's old notes, brought over: `(book, text)`, `global` for the
/// general one. Each becomes the first entry of its notes, unstamped (no one
/// knows which build it was written for). One already there word for word is
/// not brought twice, so the page may hand over whatever it still finds: after
/// going back to an older version and updating again, the notes written
/// meanwhile come over too. Says how many came over; once this answers, every
/// one handed over is here, and the page may remove its copies.
#[tauri::command(async)]
pub fn notes_import(app: AppHandle, notes: Vec<(String, String)>) -> Result<usize, String> {
    let games: Vec<crate::library::LibraryGame> = crate::library::load(&app).map(|g| (*g).clone()).unwrap_or_default();
    with(&app, true, |s| Ok(import(s, notes, &games)))
}

fn import(s: &mut Stored, notes: Vec<(String, String)>, games: &[crate::library::LibraryGame]) -> usize {
    s.imported = true;
    let mut n = 0;
    for (book, text) in notes {
        let text = clean_text(&text);
        if valid_book(&book).is_err() || text.trim().is_empty() {
            continue;
        }
        if s.books.get(&book).is_some_and(|b| b.entries.iter().any(|e| e.text == text)) {
            continue;
        }
        let b = s.books.entry(book.clone()).or_default();
        if b.title.is_none() {
            b.title = games.iter().find(|g| g.id == book).map(|g| g.title.clone());
        }
        let now = now_ms();
        let entry = Entry { id: new_id(&b.entries), text, created_at: now, edited_at: None, stamp: None, imported: true, updated_at: now, ..Default::default() };
        b.entries.insert(0, entry);
        n += 1;
    }
    n
}

/* ── the account's copy ───────────────────────────────────────────── */

/// An account's id, digits only.
fn owner_key(id: &str) -> Option<String> {
    (!id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_string())
}

/// Who is signed in here (`None` signed out or a guest): their synced notes
/// show, nobody else's.
#[tauri::command]
pub fn notes_account(id: Option<String>) {
    if let Ok(mut o) = OWNER.lock() {
        *o = id.as_deref().and_then(owner_key);
    }
}

/// Keep entries on the signed-in account: one (`id`), or every note here
/// (`id` none). Says how many were new to it.
#[tauri::command(async)]
pub fn notes_share(app: AppHandle, book: Option<String>, id: Option<String>) -> Result<usize, String> {
    let who = owner().ok_or("Sign in to keep notes on your account.")?;
    with(&app, true, |s| {
        let mut n = 0;
        for (bid, b) in s.books.iter_mut() {
            if book.as_ref().is_some_and(|x| x != bid) && id.is_some() {
                continue;
            }
            for e in b.entries.iter_mut().filter(|e| e.owner.is_none() && !e.sync) {
                if id.as_ref().is_some_and(|x| x != &e.id) {
                    continue;
                }
                e.sync = true;
                e.dirty = true;
                e.owner = Some(who.clone());
                n += 1;
            }
        }
        Ok(n)
    })
}

/// One entry as the account keeps it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Shared {
    pub id: String,
    pub book: String,
    pub title: Option<String>,
    pub text: String,
    pub stamp: Option<Stamp>,
    pub created_at: u64,
    pub edited_at: Option<u64>,
    pub updated_at: u64,
    pub pinned: bool,
    pub imported: bool,
    /// Deleted on some PC: the words are gone, only the id is left.
    pub deleted: bool,
}

/// What waits to go to the account.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Outbox {
    /// Whose it is; the page hands it back with every step, so notes read for
    /// one account never go to another that signed in meanwhile.
    pub account: Option<String>,
    pub upserts: Vec<Shared>,
    pub deletes: Vec<String>,
    /// Where reading the account's changes goes on from.
    pub cursor: Option<String>,
}

fn shared(book: &str, title: Option<&String>, e: &Entry) -> Shared {
    Shared {
        id: e.id.clone(),
        book: book.to_string(),
        title: title.cloned(),
        text: e.text.clone(),
        stamp: e.stamp.clone(),
        created_at: e.created_at,
        edited_at: e.edited_at,
        updated_at: e.updated_at.max(e.edited_at.unwrap_or(e.created_at)),
        pinned: e.pinned,
        imported: e.imported,
        deleted: false,
    }
}

#[tauri::command(async)]
pub fn notes_outbox(app: AppHandle) -> Result<Outbox, String> {
    let Some(who) = owner() else { return Ok(Outbox::default()) };
    with(&app, false, |s| Ok(outbox_of(s, &who)))
}

fn outbox_of(s: &Stored, who: &str) -> Outbox {
    Outbox {
        account: Some(who.to_string()),
        upserts: s
            .books
            .iter()
            .flat_map(|(id, b)| b.entries.iter().filter(|e| e.dirty && e.owner.as_deref() == Some(who)).map(move |e| shared(id, b.title.as_ref(), e)))
            .collect(),
        deletes: s.gone.iter().filter(|(o, _)| o == who).map(|(_, id)| id.clone()).collect(),
        cursor: s.cursors.get(who).cloned(),
    }
}

/// The account took these: no longer waiting, unless changed again since.
#[tauri::command(async)]
pub fn notes_sent(app: AppHandle, account: String, upserts: Vec<(String, u64)>, deletes: Vec<String>) -> Result<(), String> {
    let Some(who) = owner().filter(|o| *o == account) else { return Ok(()) };
    with(&app, true, |s| {
        sent(s, &who, &upserts, &deletes);
        Ok(())
    })
}

fn sent(s: &mut Stored, who: &str, upserts: &[(String, u64)], deletes: &[String]) {
    for b in s.books.values_mut() {
        for e in b.entries.iter_mut().filter(|e| e.owner.as_deref() == Some(who)) {
            if upserts.iter().any(|(id, at)| *id == e.id && *at >= e.updated_at) {
                e.dirty = false;
            }
        }
    }
    s.gone.retain(|(o, id)| !(o == who && deletes.contains(id)));
}

/// The account's changes since the last read: newer ones replace what is
/// here (unless this PC changed the entry later), deletes remove at once.
/// Says whether anything here changed.
#[tauri::command(async)]
pub fn notes_merge(app: AppHandle, account: String, entries: Vec<Shared>, cursor: Option<String>) -> Result<bool, String> {
    let Some(who) = owner().filter(|o| *o == account) else { return Ok(false) };
    with(&app, true, |s| Ok(merge(s, &who, entries, cursor)))
}

fn merge(s: &mut Stored, who: &str, entries: Vec<Shared>, cursor: Option<String>) -> bool {
    let mut changed = false;
    for r in entries {
        if !valid_id(&r.id) || valid_book(&r.book).is_err() {
            continue;
        }
        // Where it is here, in whichever notes.
        let at = s.books.iter().find_map(|(bid, b)| b.entries.iter().position(|e| e.id == r.id).map(|i| (bid.clone(), i)));
        if r.deleted {
            if let Some((bid, i)) = at {
                let b = s.books.get_mut(&bid).expect("found above");
                if b.entries[i].owner.as_deref() == Some(who) {
                    b.entries.remove(i);
                    if b.entries.is_empty() {
                        s.books.remove(&bid);
                    }
                    changed = true;
                }
            }
            continue;
        }
        let text = clean_text(&r.text);
        // Deleted here a moment ago, the account not told yet: it stays gone.
        if text.trim().is_empty() || s.gone.iter().any(|(o, id)| o == who && *id == r.id) {
            continue;
        }
        if let Some((bid, i)) = &at {
            // The same note, kept here before it was synced from another PC (its
            // folder was copied over): it is the account's from now on.
            let e = &mut s.books.get_mut(bid).expect("found above").entries[*i];
            if e.owner.is_none() {
                e.owner = Some(who.to_string());
                e.sync = true;
                e.dirty = e.updated_at > r.updated_at;
                changed = true;
            }
            // Not this account's, or this PC has it as new or newer: kept as it is
            // (a later change made here goes up at the next sync and wins there too).
            if e.owner.as_deref() != Some(who) || e.updated_at >= r.updated_at {
                continue;
            }
            let b = s.books.get_mut(bid).expect("found above");
            b.entries.remove(*i);
            if b.entries.is_empty() && *bid != r.book {
                s.books.remove(bid);
            }
        }
        let b = s.books.entry(r.book.clone()).or_default();
        if b.title.is_none() {
            b.title = r.title.clone();
        }
        let entry = Entry {
            id: r.id,
            text,
            created_at: r.created_at,
            edited_at: r.edited_at,
            stamp: r.stamp,
            imported: r.imported,
            pinned: r.pinned,
            sync: true,
            owner: Some(who.to_string()),
            dirty: false,
            updated_at: r.updated_at,
        };
        let pos = b.entries.iter().position(|e| e.created_at > entry.created_at).unwrap_or(b.entries.len());
        b.entries.insert(pos, entry);
        changed = true;
    }
    if let Some(c) = cursor {
        s.cursors.insert(who.to_string(), c);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_needs_every_word_in_the_note_or_its_game() {
        assert!(matches("Door code is 4471", Some("Half-Life"), "code 4471"));
        assert!(matches("Door code is 4471", Some("Half-Life"), "half door"));
        assert!(!matches("Door code is 4471", Some("Half-Life"), "code 9999"));
        assert!(!matches("anything", None, "   "));
    }

    #[test]
    fn text_is_kept_without_reserved_characters_or_trailing_space() {
        assert_eq!(clean_text("a \u{E000}b\u{E001}  \n"), "a b");
        assert_eq!(clean_text(&"x".repeat(MAX_TEXT + 5)).chars().count(), MAX_TEXT);
    }

    #[test]
    fn a_stamp_says_which_build_was_installed() {
        let game = crate::library::LibraryGame {
            id: "g".into(),
            title: "Game".into(),
            version: Some("v1.2".into()),
            build_sha: Some("abcdef0123456789abcdef".into()),
            steam_branch: Some("public".into()),
            pinned_version: Some("v1.2".into()),
            ..Default::default()
        };
        let s = stamp_of(&game);
        assert_eq!(s.version.as_deref(), Some("v1.2"));
        assert_eq!(s.build.as_deref(), Some("abcdef012345"));
        assert_eq!(s.branch, None);
        assert!(s.kept && !s.unverified);
    }

    fn note(id: &str, owner: Option<&str>, at: u64) -> Entry {
        Entry { id: id.into(), text: format!("note {id}"), created_at: at, updated_at: at, sync: owner.is_some(), owner: owner.map(str::to_string), ..Default::default() }
    }

    #[test]
    fn synced_notes_show_only_to_their_account() {
        let mine = note("a", Some("7"), 1);
        let local = note("b", None, 1);
        assert!(visible(&mine, Some("7")) && !visible(&mine, Some("8")) && !visible(&mine, None));
        assert!(visible(&local, None) && visible(&local, Some("sam")));
        assert_eq!(owner_key("7351"), Some("7351".into()));
        assert!(owner_key("mira").is_none() && owner_key("").is_none());
        assert!(valid_id("18c2-ab01") && !valid_id("a b") && !valid_id(""));
    }

    #[test]
    fn what_changed_goes_up_once_unless_changed_again() {
        let mut s = Stored::default();
        let mut e = note("a", Some("mira"), 10);
        e.dirty = true;
        s.books.entry("global".into()).or_default().entries.push(e);
        s.gone.push(("mira".into(), "z".into()));
        s.gone.push(("sam".into(), "y".into()));
        let out = outbox_of(&s, "mira");
        assert_eq!((out.upserts.len(), out.deletes.clone()), (1, vec!["z".to_string()]));
        // Sent as it was at 10; edited at 20 meanwhile: still waiting.
        s.books.get_mut("global").unwrap().entries[0].updated_at = 20;
        sent(&mut s, "mira", &[("a".into(), 10)], &["z".into()]);
        assert!(s.books["global"].entries[0].dirty);
        assert_eq!(s.gone, vec![("sam".to_string(), "y".to_string())]);
        sent(&mut s, "mira", &[("a".into(), 20)], &[]);
        assert!(!s.books["global"].entries[0].dirty);
    }

    #[test]
    fn the_later_change_wins_and_deletes_are_at_once() {
        let mut s = Stored::default();
        s.books.entry("g".into()).or_default().entries.push(note("a", Some("mira"), 50));
        let theirs = |id: &str, at: u64, text: &str, deleted: bool| Shared { id: id.into(), book: "g".into(), text: text.into(), created_at: 1, updated_at: at, deleted, ..Default::default() };
        // Older than what is here: kept as it is.
        assert!(!merge(&mut s, "mira", vec![theirs("a", 40, "old", false)], None));
        // Newer: replaces it; a new one arrives; the cursor moves.
        assert!(merge(&mut s, "mira", vec![theirs("a", 60, "new", false), theirs("b", 5, "other pc", false)], Some("c1".into())));
        let g = &s.books["g"].entries;
        assert_eq!(g.iter().find(|e| e.id == "a").unwrap().text, "new");
        assert!(g.iter().all(|e| e.owner.as_deref() == Some("mira") && !e.dirty));
        assert_eq!(s.cursors["mira"], "c1");
        // Another account's delete touches nothing; this one's removes at once.
        assert!(!merge(&mut s, "sam", vec![theirs("b", 70, "", true)], None));
        assert!(merge(&mut s, "mira", vec![theirs("a", 70, "", true), theirs("b", 70, "", true)], None));
        assert!(!s.books.contains_key("g"));
    }

    #[test]
    fn a_note_deleted_here_does_not_come_back_before_the_account_knows() {
        let mut s = Stored::default();
        s.gone.push(("7".into(), "a".into()));
        let r = Shared { id: "a".into(), book: "g".into(), text: "old".into(), updated_at: 9, ..Default::default() };
        assert!(!merge(&mut s, "7", vec![r], None));
        assert!(s.books.is_empty());
    }

    #[test]
    fn a_change_is_always_later_than_the_one_before() {
        // Another PC's clock was an hour ahead when it wrote this.
        let ahead = now_ms() + 3_600_000;
        let mut e = note("a", Some("7"), ahead);
        touched(&mut e);
        assert!(e.updated_at > ahead && e.dirty);
    }

    #[test]
    fn a_copied_note_becomes_the_accounts() {
        let mut s = Stored::default();
        s.books.entry("g".into()).or_default().entries.push(note("a", None, 5));
        let r = Shared { id: "a".into(), book: "g".into(), text: "note a".into(), created_at: 5, updated_at: 5, ..Default::default() };
        assert!(merge(&mut s, "7", vec![r], None));
        let e = &s.books["g"].entries[0];
        assert!(s.books["g"].entries.len() == 1 && e.sync && !e.dirty && e.owner.as_deref() == Some("7"));
    }

    #[test]
    fn old_notes_come_over_again_after_a_downgrade_but_never_twice() {
        let mut s = Stored::default();
        assert_eq!(import(&mut s, vec![("global".into(), "door 4471".into())], &[]), 1);
        // Back on an older version, one more line written there; updated again.
        let again = vec![("global".into(), "door 4471".into()), ("g".into(), "boss at the well".into())];
        assert_eq!(import(&mut s, again, &[]), 1);
        assert_eq!((s.books["global"].entries.len(), s.books["g"].entries.len()), (1, 1));
    }

    #[test]
    fn a_file_held_by_another_program_is_never_taken_for_empty() {
        let dir = std::env::temp_dir().join(format!("kryo-notes-test-{}", now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        // Not there: empty, to be written.
        assert!(read_stored(&dir.join("notes.json")).unwrap().books.is_empty());
        // A folder where the file should be cannot be read: an error, nothing written over it.
        let held = dir.join("held.json");
        std::fs::create_dir_all(&held).unwrap();
        assert!(read_stored(&held).is_err());
        // Not notes: set aside, then started over.
        let broken = dir.join("broken.json");
        std::fs::write(&broken, b"{not json").unwrap();
        assert!(read_stored(&broken).unwrap().books.is_empty());
        assert!(!broken.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_file_and_an_entry_without_a_stamp_still_read() {
        let s: Stored = serde_json::from_str(r#"{"books":{"global":{"entries":[{"id":"1","text":"hi","createdAt":5}]}}}"#).unwrap();
        let e = &s.books["global"].entries[0];
        assert_eq!((e.text.as_str(), e.stamp.clone(), e.imported), ("hi", None, false));
    }
}
