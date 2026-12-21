import { useEffect } from 'react'
import { call } from '@/lib/bridge'
import { accountFetch } from '@/lib/friends'
import { notesChanged, onNotesChanged, type NoteStamp } from '@/lib/notes'
import type { Account } from '@/hooks/useAccount'

/**
 * Notes on the account (kryo.to `/api/account/notes`, accounts/0138): the
 * notes a player chose to keep there go up from this PC, and theirs from the
 * account's other PCs come down. The PC's own file stays the notes; this only
 * carries changes (src-tauri notes.rs keeps what waits and merges what comes:
 * the later change of a note wins, a delete removes it everywhere at once).
 *
 * Signed out or a guest: nothing is sent or read, and notes the account kept
 * do not show here.
 */

/** One note as the account keeps it (notes.rs `Shared`). */
type Shared = {
  id: string
  book: string
  title: string | null
  text: string
  stamp: NoteStamp | null
  createdAt: number
  editedAt: number | null
  updatedAt: number
  pinned: boolean
  imported: boolean
  deleted: boolean
}
type Outbox = { upserts: Shared[]; deletes: string[]; cursor: string | null }
type Page = { entries?: Shared[]; cursor?: string | null; more?: boolean }

/** What `notesChanged` says when the account's copy came in: every view reads again, nothing goes back up. */
const FROM_ACCOUNT = '*account'

/** Read the account's changes this often while Kryoto is open. */
const EVERY_MS = 10 * 60_000
/** Changes here wait this long, so a burst of edits goes up once. */
const SETTLE_MS = 2_000

let running: Promise<void> | null = null
let again = false

/** Send what waits, then read what changed. One at a time; a call meanwhile runs once more after. */
export function syncNotes(): Promise<void> {
  if (running) {
    again = true
    return running
  }
  running = (async () => {
    try {
      do {
        again = false
        await once()
      } while (again)
    } finally {
      running = null
    }
  })()
  return running
}

async function once() {
  const out = await call<Outbox>('notes_outbox')
  if (out.upserts.length || out.deletes.length) {
    // In the route's portions (lib/desktop-notes.ts NOTES_PER_REQUEST).
    for (let i = 0; i < Math.max(out.upserts.length, out.deletes.length); i += 200) {
      const upserts = out.upserts.slice(i, i + 200)
      const deletes = out.deletes.slice(i, i + 200)
      await accountFetch({ method: 'POST', path: '/api/account/notes', body: { upserts, deletes } })
      await call('notes_sent', { upserts: upserts.map((u) => [u.id, u.updatedAt]), deletes })
    }
  }
  let cursor = out.cursor
  let changed = false
  for (let page = 0; page < 20; page++) {
    const path = cursor ? `/api/account/notes?since=${encodeURIComponent(cursor)}` : '/api/account/notes'
    const got = (await accountFetch({ method: 'GET', path })) as Page
    const entries = Array.isArray(got.entries) ? got.entries : []
    const next = typeof got.cursor === 'string' ? got.cursor : cursor
    if (entries.length || next !== cursor) changed = (await call<boolean>('notes_merge', { entries, cursor: next })) || changed
    cursor = next
    if (!got.more) break
  }
  if (changed) notesChanged(FROM_ACCOUNT)
}

/**
 * The shell's part: tell the notes who is signed in, read the account's copy
 * when Kryoto opens and every few minutes, and send a change soon after it is
 * made. Failures wait for the next turn: the notes are safe on the PC.
 */
export function useNotesSync(account: Account | null | undefined) {
  const who = account && !account.guest && account.username ? account.username : null
  useEffect(() => {
    void call('notes_account', { username: who })
      .then(() => notesChanged(FROM_ACCOUNT))
      .catch(() => {})
    if (!who) return
    const run = () => void syncNotes().catch(() => {})
    run()
    const timer = window.setInterval(run, EVERY_MS)
    let settle: number | undefined
    const stop = onNotesChanged((book) => {
      if (book === FROM_ACCOUNT) return
      window.clearTimeout(settle)
      settle = window.setTimeout(run, SETTLE_MS)
    })
    return () => {
      window.clearInterval(timer)
      window.clearTimeout(settle)
      stop()
    }
  }, [who])
}

/** Games the "keep it on your account?" question is not asked for, until when (ms). */
const LATER_KEY = 'kryo:notes-sync-later'
/** "Not now" holds this long for that game's notes. */
const LATER_MS = 14 * 86_400_000

export function askLater(book: string): boolean {
  try {
    const map = JSON.parse(localStorage.getItem(LATER_KEY) ?? '{}') as Record<string, number>
    return (map[book] ?? 0) > Date.now()
  } catch {
    return false
  }
}

export function notNow(book: string) {
  try {
    const map = JSON.parse(localStorage.getItem(LATER_KEY) ?? '{}') as Record<string, number>
    const now = Date.now()
    for (const [k, until] of Object.entries(map)) if (until < now) delete map[k]
    map[book] = now + LATER_MS
    localStorage.setItem(LATER_KEY, JSON.stringify(map))
  } catch {
    /* Asked again next time: no harm. */
  }
}
