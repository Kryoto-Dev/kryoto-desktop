import { useEffect, useState } from 'react'
import { artSrc, artTint } from '@/lib/art'
import { catalogApiUrl } from '@/lib/endpoint'
import { useStillBackgrounds } from '@/lib/settings'

const KEY = 'kryoto.wall'

/**
 * Columns and covers in one pass of a column: fewer than the home page's
 * fourteen, because this is a 960 by 640 window and not a 4K screen, and every
 * tile is decoded memory.
 */
const COLUMNS = 9
const ROWS = 5
/** Fewer distinct covers than this and there is no wall, as on the site. */
const MIN_COVERS = 12
/**
 * The covers that ship with the app, from the same pool: a first start, or one
 * where kryo.to's do not load, has a wall that moves like any other. It was a
 * still picture of the wall, which read as the animation being broken.
 */
const SHIPPED = Array.from({ length: 20 }, (_, i) => `/brand/wall/${String(i + 1).padStart(2, '0')}.webp`)
const isShipped = (cover: string) => cover.startsWith('/brand/')

function remembered(): string[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]')
    return Array.isArray(value) ? value.filter((c): c is string => typeof c === 'string') : []
  } catch {
    return []
  }
}

/**
 * kryo.to's home page wall (its components/home/landing/backdrop.tsx): the same
 * tilted columns of real covers, neighbours drifting in opposite directions,
 * from the same pool, which holds no adult art (`/api/desktop/wall`).
 *
 * The last covers seen are kept, so it is there at once and offline, and art
 * comes through the client's disk cache. Each column is one CSS animation on
 * the compositor: no JavaScript runs once it has started. Reduced motion holds
 * it still, and so does Still backgrounds (Linux, on by itself while drawing on
 * the CPU, where WebKitGTK repaints every moving frame). With no covers from
 * kryo.to the shipped ones move in their place.
 */
export function CoverWall() {
  const [all] = useState(remembered)
  // A cover that does not load leaves the wall instead of leaving a hole in it.
  const [gone, setGone] = useState<ReadonlySet<string>>(() => new Set())
  const reached = gone.size ? all.filter((c) => !gone.has(c)) : all
  const covers = reached.length < MIN_COVERS ? SHIPPED : reached
  const still = useStillBackgrounds()

  useEffect(() => {
    void catalogApiUrl('/api/desktop/wall')
      .then((url) => fetch(url, { credentials: 'omit' }))
      .then((res) => (res.ok ? (res.json() as Promise<{ covers?: string[] }>) : null))
      .then((wall) => {
        if (!wall?.covers?.length) return
        try {
          // For the next start: this wall stays as it is, nothing swaps under the reader.
          localStorage.setItem(KEY, JSON.stringify(wall.covers.slice(0, COLUMNS * ROWS)))
        } catch {
          /* not important */
        }
      })
      .catch(() => {})
  }, [])

  const columns = Array.from({ length: COLUMNS }, (_, col) => Array.from({ length: ROWS }, (_, row) => covers[(col * 5 + row * 3) % covers.length]!))
  return (
    <div aria-hidden data-still={still || undefined} className="pointer-events-none absolute inset-0 overflow-hidden">
      <div className="kryo-wall absolute left-1/2 top-1/2 flex gap-3">
        {columns.map((tiles, col) => (
          <div key={col} className="w-48 shrink-0" style={{ marginTop: col % 2 ? '2.5rem' : 0 }}>
            <div className="kryo-wall-track" style={{ animationDuration: `${110 + ((col * 37) % 60)}s`, animationDirection: col % 2 ? 'reverse' : 'normal' }}>
              {[0, 1].map((pass) => (
                <div key={pass} className="flex flex-col gap-3 pb-3">
                  {tiles.map((cover, row) => (
                    <img
                      key={row}
                      src={isShipped(cover) ? cover : (artSrc(cover) ?? undefined)}
                      alt=""
                      decoding="async"
                      draggable={false}
                      width={460}
                      height={215}
                      onError={() => setGone((g) => new Set(g).add(cover))}
                      // Its own colour while it loads, when this PC has seen it before.
                      style={{ backgroundColor: isShipped(cover) ? undefined : artTint([cover]) }}
                      className="kryo-radius block h-auto w-full border border-border bg-card object-cover"
                    />
                  ))}
                </div>
              ))}
            </div>
          </div>
        ))}
      </div>
    </div>
  )
}
