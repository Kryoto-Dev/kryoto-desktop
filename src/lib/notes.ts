import { call } from '@/lib/bridge'

/**
 * Notes: the player's own lines for a game or for everything (src-tauri
 * notes.rs). Kept on this PC, in the app's data folder; a note goes to the
 * player's Kryoto account too only when they say so (lib/notes-sync.ts). Each
 * entry of a game's notes is stamped with the build that was installed when it
 * was written.
 */

/** The notes that belong to no game. */
export const GLOBAL_NOTES = 'global'

export type NoteStamp = {
  /** kryo.to's version label of the release installed. */
  version: string | null
  /** The start of the archive's SHA-256: two uploads of one version apart. */
  build: string | null
  /** The Steam branch, when not the public one. */
  branch: string | null
  source: string | null
  /** A build kept under Versions. */
  kept: boolean
  /** Installed from the player's own file that matched nothing kryo.to lists. */
  unverified: boolean
}

export type NoteEntry = {
  id: string
  text: string
  createdAt: number
  editedAt: number | null
  /** None for Global, and for a note from before builds were kept. */
  stamp: NoteStamp | null
  /** Brought over from the overlay's old note box. */
  imported: boolean
  /** On the overlay's first screen. */
  pinned: boolean
  /** Kept on the account too. */
  sync: boolean
  /** The account has not got its latest change yet. */
  dirty: boolean
}

export type NotesBook = { id: string; title: string | null; entries: NoteEntry[] }
export type NotesShelf = { id: string; title: string | null; count: number; updated: number }
export type NotesHit = { book: string; title: string | null; entry: NoteEntry }

const listeners = new Set<(book: string, now: boolean) => void>()

/** Something changed in `book`: every open view of it reads it again (the overlay and the game page share it). */
export function onNotesChanged(f: (book: string, now: boolean) => void): () => void {
  listeners.add(f)
  return () => listeners.delete(f)
}

/** `book` changed; one starting with `*` is about every book (lib/notes-sync.ts). `now`: the account hears of it at once (a delete). */
export function notesChanged(book: string, now = false) {
  listeners.forEach((f) => f(book, now))
}
const changed = notesChanged

export const notes = {
  book: (book: string) => call<NotesBook>('notes_book', { book }),
  shelves: () => call<NotesShelf[]>('notes_shelves'),
  search: (query: string) => call<NotesHit[]>('notes_search', { query }),
  pinned: (books: string[]) => call<NotesHit[]>('notes_pinned', { books }),
  /** `sync`: kept on the signed-in account too. */
  add: async (book: string, text: string, sync = false) => {
    const e = await call<NoteEntry>('notes_add', { book, text, sync })
    changed(book)
    return e
  },
  pin: async (book: string, id: string, pinned: boolean) => {
    const e = await call<NoteEntry>('notes_pin', { book, id, pinned })
    changed(book)
    return e
  },
  /** Kept on the account from now on: one note, or (no `id`) every note here. */
  share: async (book: string | null, id: string | null) => {
    const n = await call<number>('notes_share', { book, id })
    changed('*')
    return n
  },
  edit: async (book: string, id: string, text: string) => {
    const e = await call<NoteEntry>('notes_edit', { book, id, text })
    changed(book)
    return e
  },
  remove: async (book: string, id: string) => {
    await call('notes_remove', { book, id })
    changed(book, true)
  },
}

/** Where the overlay kept its one note per game before (Companion.tsx, until this update). */
const LEGACY_PREFIX = 'kryoto.overlay.note.'
let importing: Promise<void> | null = null

/**
 * The overlay's old notes, brought over once into the new ones: the general
 * note into Global, each game's into that game's (src-tauri notes.rs
 * `notes_import`, which keeps a mark so it happens only once). The old copies
 * are removed once they are safely over.
 */
export function importLegacyNotes(): Promise<void> {
  importing ??= (async () => {
    let found: [string, string, string][] = []
    try {
      for (let i = 0; i < localStorage.length; i++) {
        const key = localStorage.key(i)
        if (!key?.startsWith(LEGACY_PREFIX)) continue
        const text = localStorage.getItem(key) ?? ''
        const id = key.slice(LEGACY_PREFIX.length)
        found.push([key, id === 'general' ? GLOBAL_NOTES : id, text])
      }
    } catch {
      found = []
    }
    try {
      const n = await call<number>('notes_import', { notes: found.map(([, book, text]) => [book, text]) })
      if (n > 0) found.forEach(([, book]) => changed(book))
      for (const [key] of found) localStorage.removeItem(key)
    } catch {
      /* Tried again next time the notes open: nothing is lost. */
      importing = null
    }
  })()
  return importing
}
