import { useState } from 'react'
import { useFrostTick } from '@/ui/ascii/FrostCover'
import { cn } from '@/lib/utils'

/**
 * A name that is its own progress bar: the letters arrive left to right with
 * the real progress, and the part still to come is ASCII shade that churns at
 * its edge while the work moves. kryo.to's `components/upload-title-bar.tsx`
 * (the upload page's title), ported; the one copy in Desktop, for anything
 * where a real download, check or unpack runs (the sidebar's downloads, the
 * bottom bar).
 *
 * `progress` is real, 0 to 1. `moving`: the work is going now (not queued,
 * paused or waiting), so the edge churns, on the frost's clock: nine steps a
 * second, nothing while the window is hidden, one still frame with motion
 * reduced. At 1 it is the plain name.
 */
export function NameProgress({
  name,
  progress,
  moving = false,
  maxChars = 18,
  className,
}: {
  name: string
  progress: number
  moving?: boolean
  /** Letters and blocks shown at most; a longer name is cut with "..." once done, whole on hover. */
  maxChars?: number
  className?: string
}) {
  const [hovered, setHovered] = useState(false)
  const chars = [...(name.trim() || 'Untitled')]
  const over = chars.length > maxChars
  const reveal = clamp01(progress)
  const done = reveal >= 1
  const tick = useFrostTick(!done && moving)
  const full = chars.join('')

  if (done) {
    const shown = over && !hovered ? chars.slice(0, Math.max(1, maxChars - 3)).join('').trimEnd() + '...' : full
    return (
      <span
        title={full}
        onMouseEnter={over ? () => setHovered(true) : undefined}
        onMouseLeave={over ? () => setHovered(false) : undefined}
        className={cn('k-nameprogress block font-bold text-foreground', over && hovered ? 'whitespace-normal break-words' : 'whitespace-pre', className)}
      >
        {shown}
      </span>
    )
  }

  const limit = over ? maxChars : chars.length
  const shown = Math.min(Math.ceil(reveal * limit), limit)
  const left = limit - shown
  const glyphs = Array.from({ length: left }, (_, i) => {
    // The first unresolved slots churn; the tail settles into steady shade.
    const depth = i / Math.max(left, 1)
    const edge = depth < 0.35
    const spin = edge ? CHURN : SHADES
    return spin[(shown + i + (edge ? tick : 0)) % spin.length]
  })
  return (
    <span title={full} className={cn('k-nameprogress block whitespace-pre', className)} role="img" aria-label={`${full}, ${Math.round(reveal * 100)}%`}>
      <span aria-hidden className="font-bold text-foreground">
        {chars.slice(0, shown).join('')}
      </span>
      <span aria-hidden className="kryo-ascii-art text-muted-foreground" style={{ opacity: 0.35 + reveal * 0.35 }}>
        {glyphs.join('')}
      </span>
    </span>
  )
}

/** The unsettled edge. No full block: that means "arrived", and a churning cell landing on one read as further along than it was. */
const CHURN = ['░', '▒', '▓', '▒', '░', '▓', '▒', '░']
/** Light to dark, so the tail has texture rather than one flat band. */
const SHADES = ['░', '▒', '░', '▓', '▒', '░']

function clamp01(v: number): number {
  return Math.min(Math.max(Number.isFinite(v) ? v : 0, 0), 1)
}
