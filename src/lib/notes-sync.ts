import { useEffect } from 'react'
import { call } from '@/lib/bridge'
import { accountFetch } from '@/lib/friends'
import { notes, notesChanged, onNotesChanged, type NoteStamp } from '@/lib/notes'
import { PER_REQUEST, portions } from '@/lib/notes-portions'
import type { Account } from '@/hooks/useAccount'
import { settingsApi, type Settings } from '@/lib/settings'

/**
 * Notes on the account (kryo.to `/api/account/notes`, accounts/0138): the
 * notes a player chose to keep there go up from this PC, and theirs from the
 * account's other PCs come down. The PC's own file stays the notes; this only
 * carries changes (src-tauri notes.rs keeps what waits and merges what comes:
 * the later change of a note wins, a delete removes it everywhere at once).
 *
 * Everything names the account it is for (`as`): right after somebody switches
 * accounts, one person's notes must not go up under the other's session, and
 * kryo.to refuses when the two differ.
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
type Outbox = { account: string | null; upserts: Shared[]; deletes: string[]; cursor: string | null }
type Page = { entries?: Shared[]; cursor?: string | null; more?: boolean }

/** What `notesChanged` says when the account's copy came in: every view reads again, nothing goes back up. */
const FROM_ACCOUNT = '*account'

/** Read the account's changes this often while Kryoto is open. */
const EVERY_MS = 10 * 60_000
/** And when Kryoto or its overlay comes in front, unless read this recently (an account with notes; others at the slow pace). */
const FRONT_MS = 60_000
/** Changes here wait this long, so a burst of edits goes up once. A delete does not wait. */
const SETTLE_MS = 2_000

let running: Promise<void> | null = null
let lastRead = 0
/** The account keeps notes, so its other PCs may have changed some: worth asking more often. */
let keepsNotes = false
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
  const account = out.account
  if (!account) return
  // What could not go up waits for the next turn; what others changed is read all the same.
  let failed: unknown = null
  const send = async (upserts: Shared[], deletes: string[]) => {
    const got = await accountFetch({ method: 'POST', path: '/api/account/notes', body: { as: account, upserts, deletes } })
    // Refused (the account is full): on this PC only, and shown as still waiting.
    const refused = new Set(Array.isArray(got?.refused) ? (got.refused as string[]) : [])
    await call('notes_sent', { account, upserts: upserts.filter((u) => !refused.has(u.id)).map((u) => [u.id, u.updatedAt]), deletes })
    if (upserts.length) sent = true
  }
  let sent = false
  try {
    // Deletes first: they are to be gone at once, and they make room.
    for (let i = 0; i < out.deletes.length; i += PER_REQUEST) await send([], out.deletes.slice(i, i + PER_REQUEST))
    for (const some of portions(out.upserts)) await send(some, [])
  } catch (e) {
    failed = e
  }
  let cursor = out.cursor
  let changed = false
  for (let page = 0; page < 20; page++) {
    const path = `/api/account/notes?as=${account}${cursor ? `&since=${cursor}` : ''}`
    const got = (await accountFetch({ method: 'GET', path })) as Page
    const entries = Array.isArray(got.entries) ? got.entries : []
    const next = typeof got.cursor === 'string' ? got.cursor : cursor
    if (entries.length || next !== cursor) changed = (await call<boolean>('notes_merge', { account, entries, cursor: next })) || changed
    cursor = next
    if (!got.more) break
  }
  lastRead = Date.now()
  keepsNotes = !!cursor
  // Sent ones too: they no longer say "waiting".
  if (changed || sent) notesChanged(FROM_ACCOUNT)
  if (failed) throw failed
}

/**
 * The shell's part: tell the notes who is signed in, read the account's copy
 * when Kryoto opens, when it or its overlay comes in front, when the PC is back
 * online and every few minutes, and send a change soon after it is made (a
 * delete at once). Failures wait for the next turn: the notes are safe on the PC.
 */
export function useNotesSync(account: Account | null | undefined) {
  const who = notesAccount(account)
  useEffect(() => {
    void call('notes_account', { id: who })
      .then(() => {
        notesChanged(FROM_ACCOUNT)
        if (who) run()
      })
      .catch(() => {})
    const run = () => void syncNotes().catch(() => {})
    if (!who) return
    const front = () => {
      if (Date.now() - lastRead > (keepsNotes ? FRONT_MS : EVERY_MS)) run()
    }
    window.addEventListener('focus', front)
    window.addEventListener('online', run)
    const timer = window.setInterval(run, EVERY_MS)
    let settle: number | undefined
    const stop = onNotesChanged((book, now) => {
      if (book === FROM_ACCOUNT) return
      window.clearTimeout(settle)
      if (now) run()
      else settle = window.setTimeout(run, SETTLE_MS)
    })
    return () => {
      window.removeEventListener('focus', front)
      window.removeEventListener('online', run)
      window.clearInterval(timer)
      window.clearTimeout(settle)
      stop()
    }
  }, [who])
}

/** The signed-in account's id; none for a guest. */
export const notesAccount = (account: Account | null | undefined): string | null => (account && !account.guest && account.id ? account.id : null)

/** Whether every note of this account is synced (Settings > Cloud). */
export const syncsAll = (s: Settings | null | undefined, who: string | null): boolean => !!who && !!s?.notesSync?.includes(who)

/** `notesSync` with this account's switch on or off. */
export const withSyncAll = (s: Settings, who: string, on: boolean): string[] => [...(s.notesSync ?? []).filter((x) => x !== who), ...(on ? [who] : [])]

/**
 * Every note from now on goes to the account ("Yes, always"; Settings has the
 * same switch): every note already here goes too.
 */
export async function syncAlways(who: string) {
  // The notes first: when they cannot go, the switch is not left saying they do.
  await notes.share(null, null)
  const s = await settingsApi.get()
  await settingsApi.save({ ...s, notesSync: withSyncAll(s, who, true) })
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
