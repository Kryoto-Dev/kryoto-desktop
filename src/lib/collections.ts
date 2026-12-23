import { useEffect, useState } from 'react'
import { call, on } from '@/lib/bridge'
import { accountFetch } from '@/lib/friends'
import { arrange, orderSaver, ownIds, step } from '@/lib/collection-order'

/** Mirrors `src-tauri/src/collections.rs`. */

export type CollectionGame = { slug: string; title: string; cover: string | null; nsfw: boolean; sizeBytes: number | null }

export type Collection = {
  id: string
  name: string
  /** Its page on kryo.to. */
  href: string
  role: 'owner' | 'collaborator' | 'following' | 'visitor'
  games: CollectionGame[]
}

export type CollectionUpdate = { id: string; name: string; href: string; added: CollectionGame[] }

export type CollectionsState = {
  collections: Collection[]
  /** The ids installed on this PC, whose new games are asked about. */
  installed: string[]
  updates: CollectionUpdate[]
}

const EMPTY: CollectionsState = { collections: [], installed: [], updates: [] }

export const collections = {
  state: () => call<CollectionsState>('collections_state'),
  /** Queue these games, and watch the collection from now on. How many were queued. */
  install: (id: string, slugs: string[], folder: string | null) => call<number>('collection_install', { id, slugs, folder }),
  /** Not now: these new games are not asked about again. */
  later: (id: string) => call<void>('collection_later', { id }),
  /** Stop watching it. Its games stay. */
  forget: (id: string) => call<void>('collection_forget', { id }),
  /**
   * Put a game in one of the account's collections, or take it out (suggestion
   * #71). kryo.to's answer comes back, so a refusal is said in its words; the
   * Store page reports the collections again once the request settles. The
   * slug in lowercase, as kryo.to writes it: an older release file may not.
   */
  setItem: async (id: string, slug: string, add: boolean) => {
    const path = `/api/account/collections/${id}/items`
    slug = slug.toLowerCase()
    await accountFetch(add ? { method: 'POST', path, body: { slug } } : { method: 'DELETE', path: `${path}?slug=${slug}` })
  },
  /** Move one of the account's own collections a place up or down (suggestion #184). If kryo.to refuses, the old order comes back and this rejects with its reason. */
  move: async (id: string, by: -1 | 1) => {
    const now = ownIds(current.collections)
    const next = step(now, id, by)
    if (!next) return
    moving += 1
    try {
      await saveOrder(now, next)
    } finally {
      moving -= 1
      settled = Date.now() + SETTLE_MS
    }
  },
}

/** What the native side last said, and the order drawn over it while a move settles. */
let latest = EMPTY
let order: string[] | null = null
let moving = 0
let settled = 0
/**
 * The Store's page reports the collections again a moment after each request,
 * and one from before the move can still be on its way: the new order is drawn
 * over what is heard until this long after the last move.
 */
const SETTLE_MS = 10_000
const saveOrder = orderSaver({
  read: () => accountFetch({ method: 'GET', path: '/api/account/collections' }),
  write: (ids) => accountFetch({ method: 'PATCH', path: '/api/account/collections', body: { ids } }),
  show: (ids) => {
    order = ids
    publish(latest)
  },
})

let current = EMPTY
const subs = new Set<(s: CollectionsState) => void>()
let wired = false
/** The native side's news: once a move has settled, its order is the one to draw. */
function heard(s: CollectionsState) {
  if (!moving && Date.now() > settled) order = null
  publish(s)
}

function publish(s: CollectionsState) {
  latest = s
  current = order ? { ...s, collections: arrange(s.collections, order) } : s
  subs.forEach((fn) => fn(current))
}

function wire() {
  if (wired) return
  wired = true
  const load = () => void collections.state().then(heard).catch(() => {})
  load()
  void on<CollectionsState>('collections-state', heard)
  // A game installed or removed changes what is missing and what is news.
  void on('library-changed', load)
}

export function useCollections(): CollectionsState {
  const [state, setState] = useState(current)
  useEffect(() => {
    wire()
    subs.add(setState)
    setState(current)
    return () => {
      subs.delete(setState)
    }
  }, [])
  return state
}

/** Open the install dialog for a collection (`CollectionInstall.tsx`). */
const asks = new Set<(id: string) => void>()
export const askInstall = (id: string) => asks.forEach((fn) => fn(id))
export function onAskInstall(fn: (id: string) => void) {
  asks.add(fn)
  return () => {
    asks.delete(fn)
  }
}

/**
 * What installing these games takes. Games install one at a time and each
 * archive is deleted once it is unpacked, so a drive holds every game and, at
 * the worst moment, the biggest archive beside them (none with HatchZip).
 */
export function installNeeds(games: Pick<CollectionGame, 'sizeBytes'>[], inPlace: boolean) {
  const sizes = games.map((g) => g.sizeBytes ?? 0)
  const download = sizes.reduce((a, b) => a + b, 0)
  return {
    download,
    free: download + (inPlace ? 0 : Math.max(0, ...sizes)),
    /** Games whose size kryo.to does not list: the figures leave them out. */
    unknown: games.filter((g) => !g.sizeBytes).length,
  }
}
