//! Notes: the player's own lines beside a game (a code, a quest step, a
//! server's address) or for everything (Global). Written in the Kryoto
//! Overlay over the game (src/shell/Companion.tsx) and on the game's Library
//! page beside its screenshots (src/notes/).
//!
//! Kept on this PC only, in `notes.json` in the app's data folder, and never
//! sent anywhere: no account sync. A game's notes are a list of entries, each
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
/// Entries in one game's notes; the oldest go past it.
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

fn file<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("notes.json"))
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Read, change and save under one lock. A file that cannot be read is kept
/// aside rather than written over.
fn with<R: Runtime, T>(app: &AppHandle<R>, save: bool, change: impl FnOnce(&mut Stored) -> Result<T, String>) -> Result<T, String> {
    let mut slot = STORE.lock().map_err(|_| "notes lock poisoned".to_string())?;
    let path = file(app)?;
    if slot.is_none() {
        let read = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Stored>(&bytes) {
                Ok(s) => s,
                Err(e) => {
                    let aside = path.with_extension("json.unreadable");
                    let _ = std::fs::rename(&path, &aside);
                    crate::logging::warn("notes", &format!("notes.json could not be read ({e}); kept as {}", aside.display()));
                    Stored::default()
                }
            },
            Err(_) => Stored::default(),
        };
        *slot = Some(read);
    }
    let stored = slot.as_mut().ok_or("notes unavailable")?;
    let out = change(stored)?;
    if save {
        crate::saves::write_json(&path, stored)?;
    }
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

fn new_id(entries: &[Entry]) -> String {
    let base = now_ms();
    let mut n = 0u32;
    loop {
        let id = format!("{base:x}{n:x}");
        if !entries.iter().any(|e| e.id == id) {
            return id;
        }
        n += 1;
    }
}

fn view(id: &str, book: Option<&Book>) -> NotesBook {
    NotesBook {
        id: id.to_string(),
        title: book.and_then(|b| b.title.clone()),
        entries: book.map(|b| b.entries.iter().rev().cloned().collect()).unwrap_or_default(),
    }
}

/// What a library game is called and has installed, when it is one.
fn game_of<R: Runtime>(app: &AppHandle<R>, book: &str) -> Option<crate::library::LibraryGame> {
    if book == GLOBAL {
        return None;
    }
    crate::library::load(app).ok()?.into_iter().find(|g| g.id == book)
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
    with(&app, false, |s| {
        let mut v = view(&book, s.books.get(&book));
        if title.is_some() {
            v.title = title;
        }
        Ok(v)
    })
}

/// Every game with notes, most recently written first (Global is not listed).
#[tauri::command(async)]
pub fn notes_shelves(app: AppHandle) -> Result<Vec<NotesShelf>, String> {
    with(&app, false, |s| {
        let mut list: Vec<NotesShelf> = s
            .books
            .iter()
            .filter(|(id, b)| id.as_str() != GLOBAL && !b.entries.is_empty())
            .map(|(id, b)| NotesShelf {
                id: id.clone(),
                title: b.title.clone(),
                count: b.entries.len(),
                updated: b.entries.iter().map(|e| e.edited_at.unwrap_or(e.created_at)).max().unwrap_or(0),
            })
            .collect();
        list.sort_by(|a, b| b.updated.cmp(&a.updated));
        Ok(list)
    })
}

/// A new entry, stamped with the build installed now.
#[tauri::command(async)]
pub fn notes_add(app: AppHandle, book: String, text: String) -> Result<Entry, String> {
    valid_book(&book)?;
    let text = clean_text(&text);
    if text.trim().is_empty() {
        return Err("Write something first.".into());
    }
    let game = game_of(&app, &book);
    with(&app, true, |s| {
        let b = s.books.entry(book.clone()).or_default();
        if let Some(g) = &game {
            b.title = Some(g.title.clone());
        }
        let entry = Entry {
            id: new_id(&b.entries),
            text,
            created_at: now_ms(),
            edited_at: None,
            stamp: game.as_ref().map(stamp_of),
            imported: false,
        };
        b.entries.push(entry.clone());
        if b.entries.len() > MAX_ENTRIES {
            let extra = b.entries.len() - MAX_ENTRIES;
            b.entries.drain(..extra);
        }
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
    with(&app, true, |s| {
        let entry = s.books.get_mut(&book).and_then(|b| b.entries.iter_mut().find(|e| e.id == id)).ok_or("That note was deleted.")?;
        if entry.text != text {
            entry.text = text;
            entry.edited_at = Some(now_ms());
        }
        Ok(entry.clone())
    })
}

#[tauri::command(async)]
pub fn notes_remove(app: AppHandle, book: String, id: String) -> Result<(), String> {
    valid_book(&book)?;
    with(&app, true, |s| {
        if let Some(b) = s.books.get_mut(&book) {
            b.entries.retain(|e| e.id != id);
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
    with(&app, false, |s| {
        let mut hits: Vec<NotesHit> = s
            .books
            .iter()
            .flat_map(|(id, b)| {
                b.entries
                    .iter()
                    .filter(|e| matches(&e.text, b.title.as_deref(), &query))
                    .map(|e| NotesHit { book: id.clone(), title: b.title.clone(), entry: e.clone() })
            })
            .collect();
        hits.sort_by(|a, b| b.entry.created_at.cmp(&a.entry.created_at));
        hits.truncate(MAX_HITS);
        Ok(hits)
    })
}

/// The overlay's old notes, brought over once: `(book, text)`, `global` for
/// the general one. Each becomes the first entry of its notes, unstamped (no
/// one knows which build it was written for). Says how many came over.
#[tauri::command(async)]
pub fn notes_import(app: AppHandle, notes: Vec<(String, String)>) -> Result<usize, String> {
    let games: Vec<crate::library::LibraryGame> = crate::library::load(&app).unwrap_or_default();
    with(&app, true, |s| {
        if s.imported {
            return Ok(0);
        }
        s.imported = true;
        let mut n = 0;
        for (book, text) in notes {
            let text = clean_text(&text);
            if valid_book(&book).is_err() || text.trim().is_empty() {
                continue;
            }
            let b = s.books.entry(book.clone()).or_default();
            if b.title.is_none() {
                b.title = games.iter().find(|g| g.id == book).map(|g| g.title.clone());
            }
            let entry = Entry { id: new_id(&b.entries), text, created_at: now_ms(), edited_at: None, stamp: None, imported: true };
            b.entries.insert(0, entry);
            n += 1;
        }
        Ok(n)
    })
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

    #[test]
    fn an_old_file_and_an_entry_without_a_stamp_still_read() {
        let s: Stored = serde_json::from_str(r#"{"books":{"global":{"entries":[{"id":"1","text":"hi","createdAt":5}]}}}"#).unwrap();
        let e = &s.books["global"].entries[0];
        assert_eq!((e.text.as_str(), e.stamp.clone(), e.imported), ("hi", None, false));
    }
}
