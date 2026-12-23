/**
 * kryo.to's answer to a request the Store's page sent with the player's
 * session (`store-friend-done`, lib/friends.ts `viaStore`): the data it sent
 * back, or its own words when it refused, so the player reads why. Pure, for
 * `pnpm test` and the browser preview.
 */
export type StoreDone = { id: string; ok: boolean; status: number; data?: Record<string, unknown> | null }

export function storeAnswer(r: Omit<StoreDone, 'id'>): Record<string, unknown> {
  const data = r.data ?? {}
  if (r.ok) return data
  if (typeof data.error === 'string' && data.error.trim()) throw new Error(data.error)
  throw new Error(r.status === 0 ? 'Could not reach kryo.to.' : answerWords(r.status))
}

/**
 * A refusal that came without words of its own, said plainly: a status number
 * tells a player nothing they can act on. `host` is who was asked.
 */
export function answerWords(status: number, host = 'kryo.to'): string {
  if (status === 404 || status === 410) return `${host} could not find this. It may have been moved or removed.`
  // The page is there but does not know this request: a kryo.to older than the app.
  if (status === 405) return `${host} cannot do this yet. Try again later.`
  if (status === 401) return 'You are signed out. Sign in and try again.'
  if (status === 403) return `${host} did not allow this.`
  if (status === 429) return 'That was a lot at once. Wait a moment, then try again.'
  if (status >= 500) return `${host} is having trouble right now. Try again in a moment.`
  return `Something went wrong at ${host}. Try again in a moment.`
}
