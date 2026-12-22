/**
 * The account's shelves (Favorite, Playing...) as kryo.to last sent them, kept
 * for the next start: the Library drew none until the Store's page had loaded
 * and reported them, so a favorite dropped back among the other games after
 * every restart, and for good without a connection (KB-0619).
 *
 * Kept with the account they belong to, and only ever given back to that one.
 */
type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>
export type SavedMemory<E> = { entries: E[]; hidden: string[] }

const KEY = 'kryoto.saved'

export function rememberSaved<E>(store: Store, username: string | null, saved: SavedMemory<E>) {
  try {
    if (username) store.setItem(KEY, JSON.stringify({ username, ...saved }))
    else store.removeItem(KEY)
  } catch {
    /* no room to keep it: the Store's page still reports it */
  }
}

export function recallSaved<E extends { slug: string; status: string }>(store: Store, username: string | null): SavedMemory<E> {
  const none = { entries: [], hidden: [] }
  try {
    const kept = JSON.parse(store.getItem(KEY) ?? 'null') as (Partial<SavedMemory<E>> & { username?: string }) | null
    if (!kept || !username || kept.username !== username) return none
    return {
      entries: Array.isArray(kept.entries) ? kept.entries.filter((e) => typeof e?.slug === 'string' && typeof e.status === 'string') : [],
      hidden: Array.isArray(kept.hidden) ? kept.hidden.filter((s) => typeof s === 'string') : [],
    }
  } catch {
    return none
  }
}
