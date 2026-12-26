import { catalogApiUrl } from '@/lib/endpoint'
import { copySearch, noteSiteAnswered, siteFetch } from '@/lib/node-catalog'
import { failedToReach, siteDown } from '@/lib/node-copy'

/** One game, as kryo.to's search answers with it (as Add a game reads it). */
export type CatalogHit = {
  slug: string
  title: string
  developer: string | null
  year: number | null
  cover_vertical: string | null
  cover: string | null
  nsfw: boolean
}

/**
 * kryo.to's catalogue search, as Add a game asks it. The row's search asks the
 * same way, so both find the same games and draw a hit alike.
 */
export async function searchCatalog(query: string, limit = 6): Promise<CatalogHit[]> {
  const unavailable = new Error('Search is unavailable right now. Try again.')
  // kryo.to not reached, or failing: the Kryoto Nodes' copy is searched instead (lib/node-catalog.ts).
  const fromCopy = async () => {
    const hits = await copySearch<CatalogHit>(query, limit)
    if (!hits) throw unavailable
    return hits
  }
  let res: Response
  try {
    res = await siteFetch(await catalogApiUrl(`/api/games/search?q=${encodeURIComponent(query)}&limit=${limit}`))
  } catch (e) {
    if (failedToReach(e)) return fromCopy()
    throw e
  }
  if (siteDown(res.status)) return fromCopy()
  noteSiteAnswered()
  if (!res.ok) throw unavailable
  return ((await res.json()) as { results?: CatalogHit[] }).results ?? []
}
