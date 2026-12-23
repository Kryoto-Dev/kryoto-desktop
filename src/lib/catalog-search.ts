import { catalogApiUrl } from '@/lib/endpoint'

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
  const res = await fetch(await catalogApiUrl(`/api/games/search?q=${encodeURIComponent(query)}&limit=${limit}`))
  if (!res.ok) throw new Error('Search is unavailable right now. Try again.')
  return ((await res.json()) as { results?: CatalogHit[] }).results ?? []
}
