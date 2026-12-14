/**
 * `/app/...` in words staff wrote (a Preview round's "What to test", edited in
 * kryo.to's Admin > Preview): a place inside Kryoto Desktop instead of a page
 * on kryo.to, so a tester lands on the new thing itself. Only places, never an
 * action: nothing here starts a game, installs or deletes anything.
 *
 *   /app/settings/<section>[/<setting>]   Settings, lit at that setting
 *   /app/game/<slug>                      the game's page (the Library's own when installed)
 *   /app/chat/<username>                  a conversation in Friends
 *   /app/library, /app/downloads, /app/screenshots, /app/friends, /app/bridge,
 *   /app/store, /app/setup, /app/whats-new, /app/big-picture
 *
 * The same grammar as `kryoto://` links (src-tauri/src/links.rs) where they
 * overlap. Shell.tsx acts on them; RichText's links hand them over.
 */

export const APP_PLACES = ['library', 'downloads', 'screenshots', 'friends', 'bridge', 'store', 'setup', 'whats-new', 'big-picture'] as const
export type AppPlace = (typeof APP_PLACES)[number]

export type AppLink = { action: 'settings'; slug: string } | { action: 'game'; slug: string } | { action: 'chat'; slug: string } | { action: 'place'; slug: AppPlace }

const KRYO_HOSTS = new Set(['kryo.to', 'www.kryo.to', 'preview.kryo.to'])
const isPlace = (s: string): s is AppPlace => (APP_PLACES as readonly string[]).includes(s)

/** The place an `/app/...` link names, or null for any other link (it opens as it would anyway). */
export function parseAppLink(href: string): AppLink | null {
  let url: URL
  try {
    url = new URL(href, 'https://kryo.to')
  } catch {
    return null
  }
  if (!KRYO_HOSTS.has(url.hostname.toLowerCase()) || !url.pathname.startsWith('/app/')) return null
  let parts: string[]
  try {
    parts = url.pathname.slice('/app/'.length).split('/').filter(Boolean).map(decodeURIComponent)
  } catch {
    return null
  }
  const [kind = '', ...rest] = parts
  if (kind === 'settings') {
    const address = rest.join('/').toLowerCase()
    return /^[a-z-]{1,32}(\/[a-z0-9-]{1,64})?$/.test(address) ? { action: 'settings', slug: address } : null
  }
  if (kind === 'game') return rest.length === 1 && /^[a-z0-9][a-z0-9-]{0,127}$/i.test(rest[0]!) ? { action: 'game', slug: rest[0]! } : null
  if (kind === 'chat') return rest.length === 1 && /^[A-Za-z0-9_.-]{1,64}$/.test(rest[0]!) ? { action: 'chat', slug: rest[0]! } : null
  return rest.length === 0 && isPlace(kind) ? { action: 'place', slug: kind } : null
}

/** Shell.tsx takes this and goes there. */
export const OPEN_APP_LINK_EVENT = 'kryo:app-link'

/** Go to an `/app/...` link's place; false when `href` is not one. */
export function followAppLink(href: string): boolean {
  const link = parseAppLink(href)
  if (!link) return false
  window.dispatchEvent(new CustomEvent<AppLink>(OPEN_APP_LINK_EVENT, { detail: link }))
  return true
}
