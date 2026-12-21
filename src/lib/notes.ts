import { call } from '@/lib/bridge'

/**
 * Notes: the player's own lines for a game or for everything (src-tauri
 * notes.rs). Kept on this PC only, in the app's data folder; nothing is sent
 * to kryo.to. Each entry of a game's notes is stamped with the build that was
 * installed when it was written.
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
}

export type NotesBook = { id: string; title: string | null; entries: NoteEntry[] }
export type NotesShelf = { id: string; title: string | null; count: number; updated: number }
export type NotesHit = { book: string; title: string | null; entry: NoteEntry }

const listeners = new Set<(book: string) => void>()

/** Something changed in `book`: every open view of it reads it again (the overlay and the game page share it). */
export function onNotesChanged(f: (book: string) => void): () => void {
  listeners.add(f)
  return () => listeners.delete(f)
}

function changed(book: string) {
  listeners.forEach((f) => f(book))
}

export const notes = {
  book: (book: string) => call<NotesBook>('notes_book', { book }),
  shelves: () => call<NotesShelf[]>('notes_shelves'),
  search: (query: string) => call<NotesHit[]>('notes_search', { query }),
  add: async (book: string, text: string) => {
    const e = await call<NoteEntry>('notes_add', { book, text })
    changed(book)
    return e
  },
  edit: async (book: string, id: string, text: string) => {
    const e = await call<NoteEntry>('notes_edit', { book, id, text })
    changed(book)
    return e
  },
  remove: async (book: string, id: string) => {
    await call('notes_remove', { book, id })
    changed(book)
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
