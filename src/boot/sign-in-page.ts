/** kryo.to's pages for signing in, where the box stays open. */
export function onSignInPage(url: string): boolean {
  try {
    return /^\/(login|register|signup|link|invite|recover|forgot-password|reset-password|verify-email)(\/|$)/.test(new URL(url).pathname)
  } catch {
    return true
  }
}

/**
 * Where the sign-in box's page has come to rest: on a sign-in page, or
 * `elsewhere` (signed in, and the app taking the account in). Null while it
 * opens, loads or has failed, when it is neither yet.
 */
export function settledOn(page: { url: string; loading: boolean; error: unknown; answered?: boolean }, opened: boolean): 'sign-in' | 'elsewhere' | null {
  // Not until the page has reported itself: a load that finished on the web
  // view's own error page (offline, a cut connection) stands at kryo.to's
  // address too, and showing it was the empty box of KB-0404.
  if (!opened || page.loading || page.error || !page.url || page.answered === false) return null
  return onSignInPage(page.url) ? 'sign-in' : 'elsewhere'
}

/**
 * How long the sign-in box waits for kryo.to's sign-in page before it says
 * so and offers Try again and Sign in in your browser (KB-0404).
 */
export const SIGN_IN_PATIENCE_MS = 8000

/**
 * What the sign-in box shows over the Store's web view:
 * - `page`: kryo.to's sign-in page, which has loaded and reported itself;
 * - `finishing`: signed in on the page, the account on its way;
 * - `loading`: the page is on its way, for up to `SIGN_IN_PATIENCE_MS`;
 * - `stuck`: it failed, or did not arrive in time.
 *
 * The web view only shows for `page`. It used to show from the moment the box
 * opened, so a load that hung, or a page sent somewhere else, left the box an
 * empty frame with only Back and Reload (KB-0404, Desktop 0.4.0).
 */
export function signInShows(settled: 'sign-in' | 'elsewhere' | null, failed: boolean, waitedMs: number): 'page' | 'finishing' | 'loading' | 'stuck' {
  if (failed) return 'stuck'
  if (settled === 'sign-in') return 'page'
  if (settled === 'elsewhere') return 'finishing'
  return waitedMs >= SIGN_IN_PATIENCE_MS ? 'stuck' : 'loading'
}
