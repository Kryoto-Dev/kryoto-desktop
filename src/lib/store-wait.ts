/**
 * The Store was sent to a page and that page has not come yet.
 *
 * The web view keeps showing the page it was on until the next one answers.
 * When kryo.to (or the page the view was on) took its time, a tab pressed in
 * the nav row lit up and the Store went on showing the page before, the home
 * page under "Community", for as long as two minutes (Discord
 * 1580916688566882405). The shell never waits on that: after a moment it
 * covers the old page with its own "Opening kryo.to", and says so when the
 * wait gets long, with Try again and the Library one press away.
 *
 * Pure, for `pnpm test`; the timers are in hooks/useBrowserPage.ts.
 */

/** A page that comes within this is simply a page loading: nothing is covered. */
export const WAIT_SHOW_MS = 1200
/** From here the wait is said in words, with a way on. */
export const WAIT_SLOW_MS = 12_000

export type StoreWait = null | 'opening' | 'slow'

/** What the Store's slot shows for a page asked for `ms` ago that has not come. */
export function waitShown(ms: number | null): StoreWait {
  if (ms === null || ms < WAIT_SHOW_MS) return null
  return ms < WAIT_SLOW_MS ? 'opening' : 'slow'
}

/**
 * Whether the shell waits for this address to come as a page: one of the
 * site's own pages. A file (the app takes those over before the view fetches
 * them), kryo.to's API and other sites never report as a page of the Store
 * the same way, so nothing is held up for them.
 */
export function waitsFor(url: string, site: string): boolean {
  let to: URL
  try {
    to = new URL(url)
    if (to.origin !== new URL(site).origin) return false
  } catch {
    return false
  }
  if (/^\/(api|desktop\/download|install\.sh)(\/|$)/.test(to.pathname)) return false
  return !/\.(7z|zip|rar|exe|msi|appimage|deb|rpm|apk|torrent|kryo|png|jpe?g|webp|gif|mp4|webm)$/i.test(to.pathname)
}

const norm = (u: string) => u.replace(/#.*$/, '').replace(/\/+(\?|$)/, '$1')

/**
 * Whether a report from the view ends the wait for `target`: a load it has
 * begun (the page before is gone from the screen), or its page saying it is at
 * that address (a move inside one page begins no load). The page before
 * finishing its own load, or reporting its title, ends nothing.
 */
export function waitOver(target: string, report: { url?: string; loading?: boolean }): boolean {
  if (report.loading === true) return true
  return !!report.url && norm(report.url) === norm(target)
}
