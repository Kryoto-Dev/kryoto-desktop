import { useEffect, useState } from 'react'
import { call, isTauri, on } from '@/lib/bridge'
import { fetchCatalogGame, saysGone, type LibraryGame } from '@/lib/library'
import { recallSaved, rememberSaved } from '@/lib/saved-memory'
import { rememberedUsername } from '@/hooks/useAccount'

/**
 * The signed-in account's kryo.to library - the games marked Playing, Plan to
 * Play, Favorite and so on, on the site - as the Store's page reports it.
 * Shown as collections in the client's sidebar, and set from a game's page.
 */

export type SavedStatus = 'playing' | 'plan' | 'completed' | 'onhold' | 'dropped' | 'favorite' | 'notinterested'
export type SavedEntry = {
  slug: string
  status: SavedStatus
  title: string
  /** kryo.to's wide cover. */
  cover: string
  /** The tall library cover, when kryo.to has one: what a 2:3 card draws. */
  coverVertical?: string | null
  updatedAt: string
}

/** Each place's name, as a message's key: `t(STATUS_LABEL[status])`. */
export const STATUS_LABEL: Record<SavedStatus, string> = {
  playing: 'library.status.playing',
  plan: 'library.status.plan',
  completed: 'library.status.completed',
  onhold: 'library.status.onhold',
  dropped: 'library.status.dropped',
  favorite: 'library.status.favorite',
  notinterested: 'library.status.notinterested',
}
export const STATUSES = Object.keys(STATUS_LABEL) as SavedStatus[]

/** "Not interested" keeps a game out of rolls and picks; it is not something they play, so no list or count shows it as played. */
export const isPlayStatus = (status: SavedStatus) => status !== 'notinterested'

const PREVIEW: SavedEntry[] = [
  location.search.includes('shots') ? { slug: 'hollow-knight', status: 'playing', title: 'Hollow Knight', cover: '', updatedAt: '' } : { slug: 'captain-hardcore', status: 'playing', title: 'Captain Hardcore', cover: '', updatedAt: '' },
  { slug: 'hades-ii', status: 'plan', title: 'Hades II', cover: 'https://cdn.cloudflare.steamstatic.com/steam/apps/1145350/library_600x900.jpg', updatedAt: '' },
  { slug: 'celeste', status: 'favorite', title: 'Celeste', cover: '', updatedAt: '' },
]

/** Whose shelves these are: the account the client opened as, then the one the Store reports. */
let owner: string | null = isTauri() ? rememberedUsername() : null
const start = isTauri() ? recallSaved<SavedEntry>(localStorage, owner) : { entries: PREVIEW, hidden: [] }
let current: SavedEntry[] = start.entries
const subs = new Set<(e: SavedEntry[]) => void>()
let hiddenNow: string[] = start.hidden
const hiddenSubs = new Set<(slugs: string[]) => void>()
let wired = false
function show(entries: SavedEntry[], hidden: string[]) {
  current = entries
  subs.forEach((fn) => fn(current))
  hiddenNow = hidden
  hiddenSubs.forEach((fn) => fn(hiddenNow))
}
function wire() {
  if (wired) return
  wired = true
  void on<{ username?: string } | null>('account-state', (a) => {
    const username = a?.username ?? null
    if (username === owner) return
    owner = username
    // Signed out, or somebody else: the shelves shown were the last account's.
    if (!username) rememberSaved(localStorage, null, { entries: [], hidden: [] })
    const kept = recallSaved<SavedEntry>(localStorage, username)
    show(kept.entries, kept.hidden)
  })
  void on<{ entries?: SavedEntry[]; hidden?: string[] }>('saved-state', (p) => {
    show(p.entries ?? [], p.hidden ?? [])
    rememberSaved(localStorage, owner, { entries: current, hidden: hiddenNow })
  })
}

/** The games the account keeps to itself, on this PC or not. */
export function useHiddenSlugs(): string[] {
  const [slugs, setSlugs] = useState(hiddenNow)
  useEffect(() => {
    wire()
    hiddenSubs.add(setSlugs)
    setSlugs(hiddenNow)
    return () => {
      hiddenSubs.delete(setSlugs)
    }
  }, [])
  return slugs
}

export function useSaved(): SavedEntry[] {
  const [entries, setEntries] = useState(current)
  useEffect(() => {
    wire()
    subs.add(setEntries)
    setEntries(current)
    return () => {
      subs.delete(setEntries)
    }
  }, [])
  return entries
}

/** Change a game's status on kryo.to (`null` takes it out of the library). */
export function setSavedStatus(
  slug: string,
  status: SavedStatus | null,
  game?: Pick<LibraryGame, 'title' | 'cover'>,
) {
  if (!isTauri()) {
    current = status
      ? [...current.filter((e) => e.slug !== slug), {
          slug,
          status,
          title: game?.title || slug,
          cover: game?.cover || '',
          updatedAt: '',
        }]
      : current.filter((e) => e.slug !== slug)
    subs.forEach((fn) => fn(current))
    return Promise.resolve()
  }
  return call<void>('store_set_status', {
    slug,
    status,
    title: game?.title ?? '',
    cover: game?.cover ?? '',
  })
}

/**
 * Move many games on kryo.to to one status, or take them all out with `null`
 * (suggestion #70). Only games already on a shelf move.
 */
export function setSavedStatusMany(slugs: string[], status: SavedStatus | null) {
  if (!slugs.length) return Promise.resolve()
  if (!isTauri()) {
    const chosen = new Set(slugs)
    current = status
      ? current.map((e) => (chosen.has(e.slug) ? { ...e, status } : e))
      : current.filter((e) => !chosen.has(e.slug))
    subs.forEach((fn) => fn(current))
    return Promise.resolve()
  }
  return call<void>('store_set_status_many', { slugs, status })
}

/* Saved entries carry a cover but not whether the game is adult, so their
   art stays blurred until the catalog has said. One answer per game, kept
   for the session. */
const nsfwBySlug = new Map<string, boolean>()
const pending = new Set<string>()
/** Taken off kryo.to: not asked again this session, and stays blurred. */
const gone = new Set<string>()
/**
 * Failed for now (offline, kryo.to busy): asked again after a wait that
 * doubles each time, so one blip does not blur a game for the session and a
 * kryo.to that stays down is not asked over and over.
 */
const failed = new Map<string, { tries: number; at: number }>()
const RETRY_MS = 10_000
const RETRY_MAX_MS = 10 * 60_000
const dueAt = (slug: string) => {
  const f = failed.get(slug)
  return f ? f.at + Math.min(RETRY_MS * 2 ** (f.tries - 1), RETRY_MAX_MS) : 0
}

/**
 * Every mounted hook, woken when a batch of lookups settles. The hook that
 * asked may have moved on (its list changed while the lookups were out), so
 * whichever hooks are still showing those games look again and set the retry.
 */
const settled = new Set<() => void>()

export function useAdultFlags(slugs: string[]) {
  const [tick, setTick] = useState(0)
  useEffect(() => {
    const wake = () => setTick((n) => n + 1)
    settled.add(wake)
    return () => {
      settled.delete(wake)
    }
  }, [])
  useEffect(() => {
    const now = Date.now()
    const todo = slugs.filter((s) => !nsfwBySlug.has(s) && !pending.has(s) && !gone.has(s) && dueAt(s) <= now).slice(0, 40)
    if (todo.length) {
      todo.forEach((s) => pending.add(s))
      void Promise.all(
        todo.map((s) =>
          fetchCatalogGame(s)
            .then((g) => {
              nsfwBySlug.set(s, !!g.nsfw)
              failed.delete(s)
            })
            .catch((e: unknown) => {
              if (saysGone(e, s)) {
                gone.add(s)
                failed.delete(s)
              } else failed.set(s, { tries: (failed.get(s)?.tries ?? 0) + 1, at: Date.now() })
            })
            .finally(() => pending.delete(s)),
        ),
      ).then(() => settled.forEach((wake) => wake()))
      return
    }
    // Nothing to ask now: wake when the first failed one is due again.
    const next = Math.min(...slugs.filter((s) => failed.has(s) && !pending.has(s) && !gone.has(s)).map(dueAt))
    if (!Number.isFinite(next)) return
    const timer = setTimeout(() => setTick((n) => n + 1), Math.max(0, next - now))
    return () => clearTimeout(timer)
  }, [slugs, tick])
  /** Unknown counts as adult: blurred until proven otherwise. */
  return (slug: string) => nsfwBySlug.get(slug) ?? true
}
