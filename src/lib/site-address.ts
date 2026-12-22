/** Pinned sites' addresses (lib/sites.ts), pure so node --test can check them. */

/** Kryoto's own web chat: on a Kryoto account with chat, its link opens the app's own chat instead. */
export const KRYOTO_CHAT_HOST = 'chat.kryo.to'

const hostOf = (url: string) => {
  try {
    return new URL(url).hostname.toLowerCase().replace(/\.$/, '')
  } catch {
    return ''
  }
}
const isHost = (url: string, domains: string[]) => {
  const h = hostOf(url)
  return domains.some((d) => h === d || h.endsWith(`.${d}`))
}
export const isMedia = (url: string) => isHost(url, ['youtube.com', 'youtu.be', 'youtube-nocookie.com', 'twitch.tv'])
export const isFluxer = (url: string) => isHost(url, ['fluxer.app', 'fluxer.com', 'fluxer.gg'])
export const isKryotoChat = (url: string) => hostOf(url) === KRYOTO_CHAT_HOST

/** What the address box makes of what was typed: an address, or null. */
export function siteAddress(typed: string): string | null {
  const text = typed.trim()
  if (!text || /\s/.test(text)) return null
  const withScheme = /^[a-z][a-z0-9+.-]*:/i.test(text) ? text : `https://${text}`
  try {
    const u = new URL(withScheme)
    if (u.protocol !== 'https:' && u.protocol !== 'http:') return null
    if (!u.hostname.includes('.') && u.hostname !== 'localhost') return null
    // The app's own addresses (sites.rs `is_app_origin`).
    if (u.hostname.endsWith('.localhost') && !u.port) return null
    u.username = u.password = ''
    return u.toString()
  } catch {
    return null
  }
}

/** A short name for a page with no title: its host, without `www.`. */
export const siteName = (url: string) => hostOf(url).replace(/^www\./, '') || url

/** One letter for a site with no icon of its own. */
export const monogram = (site: { title: string; url: string }) => ([...(site.title.trim() || siteName(site.url))][0] ?? '').toUpperCase()

