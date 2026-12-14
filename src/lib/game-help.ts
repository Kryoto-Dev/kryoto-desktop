/**
 * The two ways out of the app to kryo.to's help with a game, opened in the
 * Store view (Shell's `openWeb`). Both are the site's own flows, not copies:
 *
 * - **A broken game**: the game's page with its help open (`?help=1`, kryo.to
 *   components/game/game-problem-menu.tsx), the game already filled in.
 * - **A game we do not have**: Request a game with the title typed in
 *   (`/requests?q=`), from a search that found nothing.
 */

/** The label every "this game has a problem" entry in the app uses. */
export const PROBLEM_LABEL = 'Problem with this game?'

/** kryo.to's help for `slug`, with the game filled in. */
export function problemPath(slug: string): string {
  return `/game/${encodeURIComponent(slug)}?help=1`
}

/** Request a game, with `title` (what was searched for) typed in. */
export function requestPath(title: string): string {
  const q = title.trim().slice(0, 200)
  return q ? `/requests?q=${encodeURIComponent(q)}` : '/requests'
}
