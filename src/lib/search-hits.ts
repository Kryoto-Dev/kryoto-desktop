/**
 * What the row's search shows of kryo.to's answer. Pure, for the tests.
 *
 * It lists a few games and used to stop there: nothing said there were more,
 * so a search for "simulator" looked as if kryo.to had five (KB-0614).
 */
export type StoreHits<T> = {
  /** The games to list. */
  shown: T[]
  /** kryo.to has more that match than are listed. */
  more: boolean
}

/**
 * `found` as kryo.to answered, asked for at most `asked`. `leaveOut` drops a
 * game listed elsewhere already, or an adult one the account hides; at most
 * `max` of the rest are listed.
 */
export function storeHits<T>(found: readonly T[], { asked, max, leaveOut }: { asked: number; max: number; leaveOut: (hit: T) => boolean }): StoreHits<T> {
  const rest = found.filter((hit) => !leaveOut(hit))
  return { shown: rest.slice(0, max), more: rest.length > max || found.length >= asked }
}
