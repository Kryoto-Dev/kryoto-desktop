import { useSyncExternalStore } from 'react'
import { call, isTauri, isWeb } from '@/lib/bridge'
import { failedToReach, shardAnswer, siteDown, type CatalogIndex, type GameRoute, type GameShard, type NodesStatus } from '@/lib/node-copy'

export type { CatalogIndex, CopyGame, CopyPageKind, GameShard, NodesStatus } from '@/lib/node-copy'

/**
 * kryo.to's public catalog from the Kryoto Nodes, when kryo.to does not answer
 * (kryoto-node docs/NODES-SPEC.md). src-tauri fetches, checks and keeps the
 * copy (nodes_catalog_*); this side reads it in kryo.to's place:
 *
 *   - `siteFetch` asks kryo.to as before, only with a time limit;
 *   - when that fails to reach it (or a server error comes back), `copyAnswer`
 *     answers the same route from the copy, as a Response of the same shape,
 *     so every screen draws it unchanged;
 *   - `useSiteCopy` says when such an answer is in use (the copy's time), for
 *     the plain line "kryo.to is unreachable" and for posting, which waits.
 *
 * Nodes turned off (Settings > Downloads) or no copy yet: nothing changes.
 */

/** Marks a Response answered from the copy: its `issued` time. */
const COPY_HEADER = 'x-kryoto-copy'

/** A kryo.to API answer that takes longer than this is treated as kryo.to not answering. */
const SITE_TIMEOUT_MS = 15_000
/** Once kryo.to was found unreachable, it is given less time before the copy answers. */
const SITE_TIMEOUT_DOWN_MS = 5_000

/* ── "kryo.to unreachable": the copy's time while it stands in ─────────── */

let copyIssued: number | null = null
const listeners = new Set<() => void>()
const publish = (next: number | null) => {
  if (copyIssued === next) return
  copyIssued = next
  listeners.forEach((l) => l())
}

/** An answer came from the copy made at `issued`. */
export function noteCopyUsed(issued: number) {
  publish(issued)
}

/** kryo.to answered (any answer of its own, a 404 too): its pages are its own again. */
export function noteSiteAnswered() {
  publish(null)
}

/** When the copy in use was made (unix seconds), or null while kryo.to answers. */
export function useSiteCopy(): number | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l)
      return () => listeners.delete(l)
    },
    () => copyIssued,
  )
}

/* ── The commands ──────────────────────────────────────────────────────── */

/** Only the desktop app keeps a copy; the browser preview and the web chat have none. */
const hasNodes = () => isTauri() && !isWeb()

export const nodesApi = {
  status: () => call<NodesStatus>('nodes_status'),
  refresh: () => call<NodesStatus>('nodes_refresh'),
  index: () => call<CatalogIndex | null>('nodes_catalog_index'),
  game: (slug: string) => call<GameShard | null>('nodes_catalog_game', { slug }),
  page: (kind: string) => call<{ issued: number; data: unknown } | null>('nodes_catalog_page', { kind }),
  search: <T>(query: string, limit: number) => call<T[]>('nodes_catalog_search', { query, limit }),
}

// Whether nodes are on (the setting), asked at most every half minute.
let setting: { at: number; enabled: Promise<boolean> } | null = null
function nodesOn(): Promise<boolean> {
  if (!hasNodes()) return Promise.resolve(false)
  if (setting && Date.now() - setting.at < 30_000) return setting.enabled
  setting = { at: Date.now(), enabled: nodesApi.status().then((s) => !!s?.enabled, () => false) }
  return setting.enabled
}

/** The setting changed: ask again. */
export function forgetNodesState() {
  setting = null
  shards.clear()
}

// One game's page is asked for by several routes at once (the game, its
// downloads, its write-ups...): one IPC per game per minute.
const shards = new Map<string, { at: number; shard: Promise<GameShard | null> }>()
const SHARD_KEPT_MS = 60_000

/** The copy of one game's page, or null (nodes off, no copy, not in it). */
export function copyShard(slug: string): Promise<GameShard | null> {
  if (!hasNodes()) return Promise.resolve(null)
  const kept = shards.get(slug)
  if (kept && Date.now() - kept.at < SHARD_KEPT_MS) return kept.shard
  const shard = nodesOn().then((enabled) => (enabled ? nodesApi.game(slug).catch(() => null) : null))
  shards.set(slug, { at: Date.now(), shard })
  return shard
}

/** `GET /api/games/<slug><route>` from the copy, as kryo.to would answer it; null when the copy cannot. */
export async function copyAnswer(slug: string, route: GameRoute): Promise<Response | null> {
  const shard = await copyShard(slug)
  const body = shardAnswer(shard, route)
  if (!shard || body === null || body === undefined) return null
  noteCopyUsed(shard.issued)
  return new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json', [COPY_HEADER]: String(shard.issued) } })
}

/** When the copy behind this answer was made, or null for kryo.to's own answer. */
export function copyIssuedOf(res: Response): number | null {
  const v = res.headers.get(COPY_HEADER)
  const n = v ? Number(v) : NaN
  return Number.isFinite(n) ? n : null
}

/** A fetch of kryo.to's API with a time limit: a dead connection is not waited on for minutes. */
export function siteFetch(url: string, init: RequestInit = {}): Promise<Response> {
  const limit = AbortSignal.timeout(copyIssued === null ? SITE_TIMEOUT_MS : SITE_TIMEOUT_DOWN_MS)
  return fetch(url, { ...init, signal: init.signal ? AbortSignal.any([init.signal, limit]) : limit })
}

/**
 * kryo.to's answer for a game route, or the copy's when kryo.to cannot be
 * reached or fails with a server error. `ask` gets kryo.to's answer (it may
 * throw); what it got decides whether the copy is asked.
 */
export async function orCopy(slug: string, route: GameRoute, ask: () => Promise<Response>): Promise<Response> {
  let res: Response
  try {
    res = await ask()
  } catch (e) {
    if (!failedToReach(e)) throw e
    const copy = await copyAnswer(slug, route)
    if (copy) return copy
    throw e
  }
  if (siteDown(res.status)) return (await copyAnswer(slug, route)) ?? res
  noteSiteAnswered()
  return res
}

/**
 * The copy's search, for when kryo.to's cannot be reached. Null when there is
 * no copy to search (nodes off, the browser preview): the caller says kryo.to
 * did not answer, as before.
 */
export async function copySearch<T>(query: string, limit: number): Promise<T[] | null> {
  if (!(await nodesOn())) return null
  const index = await nodesApi.index().catch(() => null)
  if (!index) return null
  const hits = await nodesApi.search<T>(query, limit).catch(() => null)
  if (!hits) return null
  noteCopyUsed(index.issued)
  return hits
}

/**
 * The copy's index for the Store's slot, when nodes are on and a copy is
 * there. Null otherwise: the Store says what it always said. With no copy
 * yet, the nodes are asked for one once.
 */
export async function copyIndex(): Promise<CatalogIndex | null> {
  forgetNodesState()
  if (!(await nodesOn())) return null
  const index = await nodesApi.index().catch(() => null)
  if (index) return index
  await nodesApi.refresh().catch(() => null)
  return nodesApi.index().catch(() => null)
}
