import { useEffect, useMemo, useRef, useState } from 'react'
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

/**
 * When the wall's drift began, taken once per run: every column's place is
 * counted from it, so a wall drawn again (the box closed and opened, another
 * screen) stands where this one would, and kryo.to's sign-in page can draw the
 * same wall at the same moment ("## Wall sync" in the design hand-off's
 * CONTRACT.md; Boot.tsx `SignInPanel` sends it on Linux).
 */
export const WALL_START = Date.now()
/** Seconds for one pass of column `col`: kryo.to's formula, which the page draws with too. */
export const wallSeconds = (col: number) => 110 + ((col * 37) % 60)
/**
 * The wall's shape in CSS px, as the markup below draws it (`w-48` columns,
 * `gap-3`, every other column 2.5rem lower), for kryo.to's page to draw the same.
 */
export const WALL_SHAPE = { columns: COLUMNS, rows: ROWS, tile: 192, gap: 12, step: 40, seconds: Array.from({ length: COLUMNS }, (_, col) => wallSeconds(col)) }

/** What the wall shows now, for the sign-in page to draw the same: kryo.to's covers only. */
export type WallShown = { covers: string[]; still: boolean; box: DOMRect | null }
let shown: { covers: string[] | null; still: boolean; el: HTMLElement | null } = { covers: null, still: false, el: null }
const watchers = new Set<() => void>()
/** The wall's kryo.to covers (null while it shows the shipped ones), whether it stands still, and its box. */
export function wallShown(): WallShown | null {
  if (!shown.covers || !shown.el) return null
  return { covers: shown.covers, still: shown.still, box: shown.el.getBoundingClientRect() }
}
export function onWallShown(fn: () => void): () => void {
  watchers.add(fn)
  return () => watchers.delete(fn)
}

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
  const reached = useMemo(() => (gone.size ? all.filter((c) => !gone.has(c)) : all), [all, gone])
  const covers = reached.length < MIN_COVERS ? SHIPPED : reached
  const still = useStillBackgrounds()
  const root = useRef<HTMLDivElement>(null)
  const real = covers === SHIPPED ? null : covers
  useEffect(() => {
    shown = { covers: real, still, el: root.current }
    watchers.forEach((fn) => fn())
    return () => {
      shown = { covers: null, still: false, el: null }
      watchers.forEach((fn) => fn())
    }
  }, [real, still])
  // Each column's place now, counted from the run's start: set once, at mount.
  const [since] = useState(() => Date.now() - WALL_START)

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
    <div ref={root} aria-hidden data-still={still || undefined} className="pointer-events-none absolute inset-0 overflow-hidden">
      <div className="kryo-wall absolute left-1/2 top-1/2 flex gap-3">
        {columns.map((tiles, col) => (
          <div key={col} className="w-48 shrink-0" style={{ marginTop: col % 2 ? '2.5rem' : 0 }}>
            <div
              className="kryo-wall-track"
              style={{ animationDuration: `${wallSeconds(col)}s`, animationDelay: `-${since % (wallSeconds(col) * 1000)}ms`, animationDirection: col % 2 ? 'reverse' : 'normal' }}
            >
              {[0, 1].map((pass) => (
                <div key={pass} className="flex flex-col gap-3 pb-3">
                  {tiles.map((cover, row) => (
                    <img
                      key={row}
                      src={isShipped(cover) ? cover : (artSrc(cover) ?? undefined)}
                      alt=""
                      decoding="async"
                      loading="lazy"
                      draggable={false}
                      width={460}
                      height={215}
                      onError={() => setGone((g) => new Set(g).add(cover))}
                      // Its own colour while it loads, when this PC has seen it before.
                      style={{ backgroundColor: isShipped(cover) ? undefined : artTint([cover]) }}
                      // A Steam header inside a 1px border, every tile the same height: kryo.to's
                      // wall measures its covers so (globals.css .kryo-landing-wall), and the page
                      // drawing this wall in the sign-in box has to drift by the same lengths.
                      className="kryo-radius block h-[calc((12rem-2px)*215/460+2px)] w-full border border-border bg-card object-cover"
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
