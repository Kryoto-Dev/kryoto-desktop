/**
 * Automatic game updates start one game after another (library/useAutoUpdates.ts).
 * When one fails for a reason that is not about that game (our file host, or
 * something on the way to it, sent a web page; the connection is down), the
 * next game would fail the same way at once: on 2026-12-05 one install's twelve
 * updates each failed within a second on the same page, twelve failures where
 * one was news. So such a failure holds the chain for a while instead.
 */

/** How long automatic updates wait after a failure that would hit every game. */
export const HOLD_SECS = 30 * 60

/** A failure that says nothing about the game itself, only about the way to the files. */
export function hitsEveryGame(error: string | null | undefined): boolean {
  if (!error) return false
  return (
    error.startsWith("Kryoto's file host") ||
    error.includes('sent a web page instead of the file') ||
    error.startsWith('Could not reach') ||
    error.startsWith('Connection lost') ||
    error.startsWith('The connection kept dropping')
  )
}

type Finished = { slug: string | null; status: string; error: string | null; finishedAt: number | null }

/**
 * Seconds left before automatic updates may start the next game, or 0. Only
 * the failures of updates this run started itself count (`tried`): a download
 * the player started is theirs to retry.
 */
export function updateHoldLeft(downloads: Finished[], tried: ReadonlySet<string>, nowSecs: number): number {
  let left = 0
  for (const d of downloads) {
    if (d.status !== 'failed' || !d.slug || !tried.has(d.slug) || !d.finishedAt || !hitsEveryGame(d.error)) continue
    left = Math.max(left, d.finishedAt + HOLD_SECS - nowSecs)
  }
  return Math.max(0, left)
}
