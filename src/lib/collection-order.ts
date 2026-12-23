/**
 * The order an account keeps its collections in (suggestion #184), moved up
 * and down in Desktop's sidebar and on Mobile's Collections. kryo.to stores it
 * (`PATCH /api/account/collections`, the whole order at once) and answers every
 * list in it: the ones the account owns first, one never placed on top.
 * No imports, for `pnpm test`.
 */

type Listed = { id: string; role: string }

/** The account's own collections, in the order they are listed. */
export const ownIds = (list: readonly Listed[]): string[] => list.filter((c) => c.role === 'owner').map((c) => c.id)

/** The order with one collection a place up (-1) or down (1), or null at the end of the list. */
export function step(ids: readonly string[], id: string, by: -1 | 1): string[] | null {
  const from = ids.indexOf(id)
  const to = from + by
  if (from < 0 || to < 0 || to >= ids.length) return null
  const next = [...ids]
  next[from] = next[to]!
  next[to] = id
  return next
}

/** A list with the account's own collections in this order. Everyone else's stay put; one the order does not name stands on top. */
export function arrange<T extends Listed>(list: readonly T[], ids: readonly string[]): T[] {
  const place = new Map(ids.map((id, i) => [id, i]))
  const own = list.filter((c) => c.role === 'owner').sort((a, b) => (place.get(a.id) ?? -1) - (place.get(b.id) ?? -1))
  let at = 0
  return list.map((c) => (c.role === 'owner' ? own[at++]! : c))
}

/**
 * The whole order to send. The app is shown at most 60 collections of the 100
 * an account can have, so the ones it does not show keep their places between
 * the ones it moved, and one deleted elsewhere is left out.
 */
export function wholeOrder(all: readonly string[], shown: readonly string[]): string[] {
  const there = new Set(all)
  const next = shown.filter((id) => there.has(id))
  const moved = new Set(next)
  let at = 0
  return all.map((id) => (moved.has(id) ? next[at++]! : id))
}

type Site = {
  /** `GET /api/account/collections`: every collection the account can add to; another person's carries `ownerName`. */
  read: () => Promise<unknown>
  /** `PATCH /api/account/collections` with the whole order. */
  write: (ids: string[]) => Promise<unknown>
  /** Draw this order. */
  show: (ids: string[]) => void
}

/** The ids of the account's own collections in what `read` answered. */
function owned(answer: unknown): string[] {
  const list = (answer as { collections?: unknown } | null)?.collections
  if (!Array.isArray(list)) throw new Error('kryo.to did not list your collections. Try again in a moment.')
  return (list as { id?: unknown; ownerName?: unknown }[]).filter((c) => typeof c?.id === 'string' && !c.ownerName).map((c) => c.id as string)
}

/**
 * Show a move at once and save it. Moves made while one is being saved wait
 * and go up together as the newest order, so an older order never lands on top
 * of a newer one. When kryo.to refuses, the last order it has comes back and
 * the first move's promise rejects with the reason, once.
 */
export function orderSaver({ read, write, show }: Site): (before: string[], next: string[]) => Promise<void> {
  let wanted: string[] = []
  let saving = false
  return async (before, next) => {
    wanted = next
    show(next)
    if (saving) return
    saving = true
    let kept = before
    try {
      while (kept !== wanted) {
        const going = wanted
        const all = owned(await read())
        const whole = wholeOrder(all, going)
        if (whole.some((id, i) => id !== all[i])) await write(whole)
        kept = going
      }
    } catch (e) {
      show(kept)
      throw e
    } finally {
      saving = false
    }
  }
}
