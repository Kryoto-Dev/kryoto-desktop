import type { MentionIdentity } from '../rich/mentions.ts'

/**
 * The public catalog as Kryoto Nodes keep it (kryoto-node docs/NODES-SPEC.md,
 * "The whole catalog when kryo.to is down"): what kryo.to's public routes
 * answer a guest, copied, checked and kept by src-tauri (nodes_catalog_*).
 * When kryo.to does not answer, Desktop reads this copy instead, read-only.
 *
 * Pure, for `pnpm test`: the commands and the "kryo.to unreachable" state are
 * in lib/node-catalog.ts.
 */

/** `nodes_status`. */
export type NodesStatus = {
  /** Settings > Downloads > Kryoto Nodes, How Kryoto connects: Automatic (`connect`). */
  enabled: boolean
  directory: null | { seq: number; issued: number; expires: number; stale: boolean; from: string; nodes: number }
  /** `issued`: unix seconds the copy was made. */
  catalog: null | { seq: number; issued: number; cached: boolean }
  pass: null | { notAfter: number; guest: boolean }
  /** Bundle keys held: installs while kryo.to is down. */
  bundleKeys: number
  /** Keys of installed or started games kept. */
  keptGameKeys: number
  /** Nodes left out this run, and why. */
  dropped: { node: string; why: string }[]
}

/** One game in the copy's index. `cover` draws through artSrc(). */
export type CopyGame = {
  slug: string
  title: string
  cover: string | null
  nsfw: boolean
  adultBlur: boolean
  updatedAt: number | string | null
  sizeBytes: number | null
}

export type CopyPageKind = 'collections' | 'requests' | 'faq' | 'help'

/** `nodes_catalog_index`. */
export type CatalogIndex = {
  seq: number
  issued: number
  games: CopyGame[]
  orderings: { popular: string[]; new: string[]; updated: string[] }
  pages: string[]
}

/** `nodes_catalog_game`: one game's public page, each part as its kryo.to route answers a guest. */
export type GameShard = {
  issued: number
  slug: string
  /** `GET /api/games/<slug>`. */
  game: unknown
  /** `GET /api/games/<slug>/downloads`. */
  downloads?: unknown
  /** The contract's older name for the same. */
  releases?: unknown
  screenshots?: unknown
  compatibility?: unknown
  /** `GET /api/games/<slug>/writeups`. */
  writeups?: unknown
  /** `GET /api/games/<slug>/comments`. */
  comments?: unknown
  dlc?: unknown
  /** Mentions in shown text, resolved by the site: id to who, anonymity masked. */
  mentions?: unknown
}

/** The game routes Desktop reads, by what follows `/api/games/<slug>`. */
export type GameRoute = '' | '/downloads' | '/compatibility' | '/writeups' | '/comments' | '/screenshots'

/**
 * Whether kryo.to's answer means it is not there (the copy stands in): a
 * server error, a gateway's (Cloudflare's 52x) or a timeout. A 404 is
 * kryo.to answering; so is 429 and every other 4xx.
 */
export function siteDown(status: number): boolean {
  return status === 0 || status === 408 || (status >= 500 && status <= 599)
}

/** Whether a fetch failed before any answer: no connection to kryo.to, a refused or reset one, a timeout. */
export function failedToReach(e: unknown): boolean {
  if (e instanceof TypeError) return true
  const name = (e as { name?: unknown } | null)?.name
  return name === 'TimeoutError' || name === 'AbortError' || name === 'NetworkError'
}

/** The copy's answer for one route, or null when the copy has none. */
export function shardAnswer(shard: GameShard | null, route: GameRoute): unknown {
  if (!shard) return null
  switch (route) {
    case '':
      return shard.game ?? null
    case '/downloads': {
      const d = shard.downloads ?? shard.releases ?? null
      // A bare list of releases: the shape `/downloads` answers it in.
      return Array.isArray(d) ? { releases: d } : d
    }
    case '/compatibility':
      return shard.compatibility ?? null
    case '/writeups':
      return Array.isArray(shard.writeups) ? { writeups: shard.writeups } : (shard.writeups ?? null)
    case '/comments':
      return Array.isArray(shard.comments) ? { comments: shard.comments } : (shard.comments ?? null)
    case '/screenshots':
      return Array.isArray(shard.screenshots) ? { shots: shard.screenshots } : (shard.screenshots ?? null)
  }
}

export type CopyOrder = 'popular' | 'new' | 'updated' | 'title'

const titles = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })

/**
 * The copy's games in one of kryo.to's orders: those the order names first,
 * as it names them, then every other game by title, so browsing shows them all.
 */
export function orderedGames(index: Pick<CatalogIndex, 'games' | 'orderings'>, order: CopyOrder): CopyGame[] {
  const byTitle = [...index.games].sort((a, b) => titles.compare(a.title, b.title))
  if (order === 'title') return byTitle
  const bySlug = new Map(index.games.map((g) => [g.slug, g]))
  const seen = new Set<string>()
  const out: CopyGame[] = []
  for (const slug of index.orderings[order] ?? []) {
    const g = bySlug.get(slug)
    if (g && !seen.has(slug)) {
      seen.add(slug)
      out.push(g)
    }
  }
  for (const g of byTitle) if (!seen.has(g.slug)) out.push(g)
  return out
}

/** One of kryo.to's orders as a row: only the games it names, at most `max`. */
export function rowOf(index: Pick<CatalogIndex, 'games' | 'orderings'>, order: Exclude<CopyOrder, 'title'>, max: number): CopyGame[] {
  const bySlug = new Map(index.games.map((g) => [g.slug, g]))
  const out: CopyGame[] = []
  for (const slug of index.orderings[order] ?? []) {
    const g = bySlug.get(slug)
    if (g && !out.includes(g)) out.push(g)
    if (out.length >= max) break
  }
  return out
}

/** A game of the copy as kryo.to's search answers one (lib/catalog-search.ts `CatalogHit`). */
export function copyHit(g: CopyGame) {
  return { slug: g.slug, title: g.title, developer: null, year: null, cover_vertical: g.cover, cover: g.cover, nsfw: g.nsfw }
}

const fold = (s: string) => s.normalize('NFKD').replace(/[\u0300-\u036f]/g, '').toLowerCase()

/**
 * The copy's own search over its index, for when `nodes_catalog_search` has
 * nothing to say: titles that start with the words first, then those that
 * have them anywhere.
 */
export function searchCopy(games: readonly CopyGame[], query: string, limit: number): CopyGame[] {
  const words = fold(query).split(/\s+/).filter(Boolean)
  if (!words.length) return []
  const scored: { g: CopyGame; score: number }[] = []
  for (const g of games) {
    const title = fold(g.title)
    const slug = g.slug.toLowerCase()
    if (!words.every((w) => title.includes(w) || slug.includes(w))) continue
    scored.push({ g, score: title.startsWith(words[0]!) ? 0 : title.split(/[^a-z0-9]+/).some((part) => part.startsWith(words[0]!)) ? 1 : 2 })
  }
  return scored
    .sort((a, b) => a.score - b.score || titles.compare(a.g.title, b.g.title))
    .slice(0, limit)
    .map((s) => s.g)
}

/**
 * Who a raw mention (`<@id>`) names, from the copy's map. Text the site
 * resolved already carries its names (RichText draws those as they are);
 * an entry without a username is someone anonymous, never named.
 */
export function copyPeople(map: unknown): (id: string) => MentionIdentity | null {
  const entries = map && typeof map === 'object' && !Array.isArray(map) ? (map as Record<string, unknown>) : {}
  return (id) => {
    const who = entries[id] as { username?: unknown; display_name?: unknown; displayName?: unknown; anonymous?: unknown; deleted?: unknown } | null | undefined
    if (who === undefined) return null
    if (who === null || who.deleted === true) return { state: 'deleted' }
    if (who.anonymous === true || typeof who.username !== 'string' || !who.username) return { state: 'anonymous' }
    const display = typeof who.display_name === 'string' ? who.display_name : typeof who.displayName === 'string' ? who.displayName : null
    return { state: 'user', id, username: who.username, displayName: display || null }
  }
}

/** A comment's or write-up's author, as the site's public routes give one (anonymity already masked). */
export type CopyAuthor = { id?: string | null; username?: string | null; displayName?: string | null; avatarUrl?: string | null }

/** The profile a shown author opens: only an account the site named. Anonymous and deleted authors have none. */
export function authorProfile(author: CopyAuthor | null | undefined): string | null {
  if (!author?.id || !author.username) return null
  return author.username
}

/** One comment or write-up of the copy, with its replies. */
export type CopyComment = {
  id: string
  body: string
  createdAt: string
  deleted: boolean
  pinned: boolean
  author: CopyAuthor
  writeup?: { recommends?: boolean | null; topOfWeek?: boolean } | null
  helpful?: { count?: number } | null
  replies: CopyComment[]
}

function asComment(raw: unknown): CopyComment | null {
  if (!raw || typeof raw !== 'object') return null
  const c = raw as Record<string, unknown>
  const id = typeof c.id === 'string' || typeof c.id === 'number' ? String(c.id) : null
  if (!id) return null
  const author = c.author && typeof c.author === 'object' ? (c.author as CopyAuthor) : {}
  return {
    id,
    body: typeof c.body === 'string' ? c.body : '',
    createdAt: typeof c.createdAt === 'string' ? c.createdAt : '',
    deleted: c.deleted === true,
    pinned: c.pinned === true,
    author,
    writeup: c.writeup && typeof c.writeup === 'object' ? (c.writeup as CopyComment['writeup']) : null,
    helpful: c.helpful && typeof c.helpful === 'object' ? (c.helpful as CopyComment['helpful']) : null,
    replies: Array.isArray(c.replies) ? c.replies.map(asComment).filter((r): r is CopyComment => !!r) : [],
  }
}

/** A thread from the copy (`{comments}`, `{writeups}` or a bare list), pinned first, as the site lists it otherwise. */
export function copyThread(answer: unknown, key: 'comments' | 'writeups'): CopyComment[] {
  const list = Array.isArray(answer) ? answer : answer && typeof answer === 'object' ? (answer as Record<string, unknown>)[key] : null
  if (!Array.isArray(list)) return []
  const all = list.map(asComment).filter((c): c is CopyComment => !!c)
  return [...all.filter((c) => c.pinned), ...all.filter((c) => !c.pinned)]
}

/** One entry of a page of the copy (FAQ, help, collections, requests), whatever its route named the fields. */
export type CopyPageItem = { key: string; title: string; body: string | null; slugs: string[] }

const firstString = (o: Record<string, unknown>, keys: string[]) => {
  for (const k of keys) if (typeof o[k] === 'string' && (o[k] as string).trim()) return (o[k] as string).trim()
  return null
}

/** The entries of a page of the copy: its own list, or the first list it holds. */
export function copyPageItems(data: unknown): CopyPageItem[] {
  let list: unknown = data
  if (list && typeof list === 'object' && !Array.isArray(list)) list = Object.values(list as Record<string, unknown>).find(Array.isArray) ?? null
  if (!Array.isArray(list)) return []
  const out: CopyPageItem[] = []
  list.forEach((raw, i) => {
    if (!raw || typeof raw !== 'object') return
    const o = raw as Record<string, unknown>
    const title = firstString(o, ['title', 'name', 'question', 'heading', 'game_title', 'gameTitle'])
    if (!title) return
    const games = Array.isArray(o.games) ? o.games : Array.isArray(o.slugs) ? o.slugs : []
    const slugs = games.map((g) => (typeof g === 'string' ? g : g && typeof g === 'object' && typeof (g as { slug?: unknown }).slug === 'string' ? (g as { slug: string }).slug : null)).filter((s): s is string => !!s)
    out.push({ key: firstString(o, ['id', 'slug']) ?? String(i), title, body: firstString(o, ['body', 'answer', 'description', 'text', 'content', 'summary']), slugs })
  })
  return out
}
