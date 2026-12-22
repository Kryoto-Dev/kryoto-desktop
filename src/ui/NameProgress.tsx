import { useState } from 'react'
import { PixelBar } from '@/ui/pixel-scene'
import { cn } from '@/lib/utils'

/**
 * A name that is its own progress bar: the letters arrive left to right with
 * the real progress, and the part still to come is quiet cells of the letters'
 * height with one light running along them while the work moves. kryo.to's `components/upload-title-bar.tsx`
 * (the upload page's title), ported; the one copy in Desktop, for anything
 * where a real download, check or unpack runs (the sidebar's downloads, the
 * bottom bar).
 *
 * `progress` is real, 0 to 1. `moving`: the work is going now (not queued,
 * paused or waiting), so the light runs. At 1 it is the plain name.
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
  /** Letters and cells shown at most; a longer name is cut with "..." once done, whole on hover. */
  maxChars?: number
  className?: string
}) {
  const [hovered, setHovered] = useState(false)
  const chars = [...(name.trim() || 'Untitled')]
  const over = chars.length > maxChars
  const reveal = clamp01(progress)
  const done = reveal >= 1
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
  return (
    <span title={full} className={cn('k-nameprogress block whitespace-pre', className)} role="img" aria-label={`${full}, ${Math.round(reveal * 100)}%`}>
      <span aria-hidden className="font-bold text-foreground">
        {chars.slice(0, shown).join('')}
      </span>
      {left > 0 ? <PixelBar at={moving ? null : 0} cells={left} className="ml-px text-muted-foreground" /> : null}
    </span>
  )
}

function clamp01(v: number): number {
  return Math.min(Math.max(Number.isFinite(v) ? v : 0, 0), 1)
}
