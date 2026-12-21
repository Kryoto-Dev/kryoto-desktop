import type { Stage } from './engine.ts'

/**
 * What the screensaver shows besides its picture (SaverInfo.tsx draws it):
 * the time and date in a band at the top, and along the bottom whichever of
 * the rest have something to say. The player picks which in Settings >
 * Devices > Controller > Big Picture; all of them unless they say otherwise.
 *
 * A screensaver plays on a TV in a shared room, so what it names follows
 * titles.ts: never a hidden game, never an adult one unless the reader shows
 * adult art and does not hide adult games, never a game a friend plays that
 * kryo.to marks adult under the same rule.
 *
 * Kept free of imports from the app so `pnpm test` can load it; the bits
 * that need the page (storage) are only touched when called.
 */

export const INFO_IDS = ['time', 'downloads', 'updates', 'friends', 'played', 'store'] as const
export type InfoId = (typeof INFO_IDS)[number]

const INFO_KEY = 'kryo:bp-screensaver-info'
const LOOKED_KEY = 'kryo:store-looked-at'

function read(key: string): string | null {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}
function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value)
  } catch {
    /* storage unavailable: the default again next time */
  }
}

/** The pieces of information picked: all of them until the player turns some off. */
export function saverInfo(): Set<InfoId> {
  const raw = read(INFO_KEY)
  if (raw === null) return new Set(INFO_IDS)
  try {
    const list = JSON.parse(raw) as unknown
    if (!Array.isArray(list)) return new Set(INFO_IDS)
    return new Set(INFO_IDS.filter((id) => list.includes(id)))
  } catch {
    return new Set(INFO_IDS)
  }
}
export function setSaverInfo(ids: ReadonlySet<InfoId>) {
  write(INFO_KEY, JSON.stringify(INFO_IDS.filter((id) => ids.has(id))))
}

/**
 * The bands kept for the information, as shares of the screen's height: the
 * same at the top and the bottom, so the picture between them sits in the
 * screen's middle. None when nothing is picked: then the picture has it all.
 */
export const INFO_BAND = 0.2
export function stageFor(info: ReadonlySet<InfoId>): Stage | null {
  return info.size ? { top: INFO_BAND, bottom: INFO_BAND } : null
}

/**
 * The information never sits on the same pixels for long: once a minute it
 * steps to the next of nine places, a few pixels apart (in shares of the
 * screen's shorter side), and back round. A step, never a slide.
 */
export const SHIFT_MS = 60_000
const SHIFTS: readonly [number, number][] = [
  [0, 0],
  [1, 1],
  [-1, 0],
  [0, -1],
  [1, -1],
  [-1, 1],
  [1, 0],
  [0, 1],
  [-1, -1],
]
/** The `n`-th place, in CSS pixels, for a screen whose shorter side is `short` pixels. */
export function shiftAt(n: number, short: number): { x: number; y: number } {
  const [a, b] = SHIFTS[((n % SHIFTS.length) + SHIFTS.length) % SHIFTS.length]!
  const step = Math.max(2, Math.round(short * 0.006))
  return { x: a * step, y: b * step }
}

/** Whether an adult game may be named: the reader shows adult art and does not hide adult games. */
export const adultOk = (adult: { show: boolean; hide: boolean }) => adult.show && !adult.hide

/* ── Friends ───────────────────────────────────────────────── */

export type FriendSource = {
  id: string
  name: string
  favourite?: boolean
  muted?: boolean
  online?: boolean
  playing?: { title: string; nsfw?: boolean } | null
}
/** A friend as the screensaver names them: what they play, or null when online and not playing (or the game may not be named). */
export type FriendLine = { id: string; name: string; game: string | null; masked: boolean }

/**
 * Friends online: those playing first, then favourites, then by name. A game
 * kryo.to marks adult is not named unless the reader allows it; they are
 * "in a game" instead.
 */
export function friendsOnline(friends: readonly FriendSource[], adult: { show: boolean; hide: boolean }): FriendLine[] {
  const ok = adultOk(adult)
  return friends
    .filter((f) => f.online || f.playing)
    .map((f) => {
      const masked = !!f.playing && !!f.playing.nsfw && !ok
      return { id: f.id, name: f.name, game: f.playing && !masked ? quietTitle(f.playing.title) : null, masked, fav: !!f.favourite }
    })
    .sort((a, b) => Number(!!(b.game || b.masked)) - Number(!!(a.game || a.masked)) || Number(b.fav) - Number(a.fav) || a.name.localeCompare(b.name))
    .map(({ fav: _fav, ...line }) => line)
}

/**
 * A title as the screensaver sets it: its words, without the emoji some
 * listings carry ("Road 96 🛣️"), which would be the one spot of colour on a
 * monochrome screen.
 */
export function quietTitle(title: string): string {
  const plain = title.replace(/\p{Extended_Pictographic}(\uFE0F|\u200D\p{Extended_Pictographic})*/gu, '').replace(/\s+/g, ' ').trim()
  return plain || title.trim()
}

/* ── Updates ───────────────────────────────────────────────── */

let updatesKnown: readonly string[] = []
/**
 * The library games kryo.to has a newer build of, as the shell knows them
 * (Shell.tsx `updateFor`, learnt from game pages and the automatic update
 * check): their ids. Nothing is asked of kryo.to for the screensaver.
 */
export function noteUpdates(ids: readonly string[]) {
  updatesKnown = ids
}
export const knownUpdates = (): readonly string[] => updatesKnown

/* ── New in the store ──────────────────────────────────────── */

/** When the Store was last on screen (ms), as the shell notes it; null before the first time. */
export function storeLookedAt(): number | null {
  const n = Number(read(LOOKED_KEY))
  return Number.isFinite(n) && n > 0 ? n : null
}
/** Note that the Store is on screen now (the shell, as it shows it and as it leaves it). */
export function markStoreLooked(now = Date.now()) {
  write(LOOKED_KEY, String(now))
}

export type CatalogNew = { slug: string; title: string; nsfw?: boolean | null; created_at?: string | null; published_at?: string | null }

/**
 * Games kryo.to added since `since` (ms), newest first, from its newest-first
 * list: when each went live (published, else created), never an adult one on
 * a TV, as kryo.to's own greeting leaves them out.
 */
export function newSince(games: readonly CatalogNew[], since: number): { slug: string; title: string }[] {
  return games
    .filter((g) => !g.nsfw && g.title?.trim())
    .filter((g) => {
      const at = Date.parse(g.published_at || g.created_at || '')
      return Number.isFinite(at) && at > since
    })
    .map((g) => ({ slug: g.slug, title: quietTitle(g.title) }))
}

/* ── Last played ───────────────────────────────────────────── */

/** Whole days between `then` and `now` (ms), by the calendar, not by 24-hour blocks. */
export function daysAgo(then: number, now: number): number {
  const a = new Date(then)
  const b = new Date(now)
  const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate())
  return Math.max(0, Math.round((day(b) - day(a)) / 86_400_000))
}

/** Time played, as the screensaver says it: minutes under two hours, else hours to one decimal. */
export function playedAmount(seconds: number): { unit: 'minutes' | 'hours'; count: number } | null {
  if (!seconds || seconds < 60) return null
  const minutes = Math.round(seconds / 60)
  if (minutes < 120) return { unit: 'minutes', count: minutes }
  return { unit: 'hours', count: Math.round(seconds / 360) / 10 }
}
