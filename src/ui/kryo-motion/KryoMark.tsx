import { useRef, useState } from 'react'
import { cn } from '@/lib/utils'
import { drawLoader, drawMark, drawProgress, easeOut, LOADER_SECONDS, MARK_H, MARK_PATH, MARK_W, seg } from '@/ui/kryo-motion'
import { useKryoCanvas } from './use-kryo-canvas'

const SHAPE = { aspectRatio: `${MARK_W} / ${MARK_H}` }

/** The real K// mark, in the current text colour. Size it by height. */
export function KryoMark({ className }: { className?: string }) {
  return (
    <svg viewBox={`0 0 ${MARK_W} ${MARK_H}`} aria-hidden className={cn('block w-auto fill-current', className)} style={SHAPE}>
      <path d={MARK_PATH} />
    </svg>
  )
}

/** The mark turning solid cell by cell, once; then the plain mark, which follows the page's colours and size. */
export function KryoMarkReveal({ className, seconds = 0.85 }: { className?: string; seconds?: number }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const [whole, setWhole] = useState(false)
  useKryoCanvas(
    ref,
    (g, w, h, t, { ink }) => {
      const p = seg(t, 0, seconds)
      g.clearRect(0, 0, w, h)
      g.save()
      g.scale(w / MARK_W, h / MARK_H)
      drawMark(g, easeOut(p), ink)
      g.restore()
      if (p >= 1) setWhole(true)
      return p >= 1
    },
    { still: seconds },
  )
  if (whole) return <KryoMark className={className} />
  return <canvas ref={ref} aria-hidden className={cn('block w-auto', className)} style={SHAPE} />
}

/** Waiting for something of a screen's size. In a row or a button, use `Busy`. */
export function KryoLoader({ className, label }: { className?: string; label?: string }) {
  const ref = useRef<HTMLCanvasElement>(null)
  useKryoCanvas(ref, (g, w, h, t, { ink }) => drawLoader(g, w, h, t, ink), { still: LOADER_SECONDS / 2 })
  return (
    <span role={label ? 'status' : undefined} aria-label={label} aria-hidden={label ? undefined : true} className="inline-block text-foreground">
      <canvas ref={ref} className={cn('block h-10 w-auto', className)} style={SHAPE} />
    </span>
  )
}

/** Progress that is known, 0 to 1: the K// fills up. */
export function KryoProgress({ value, className, label }: { value: number; className?: string; label?: string }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const shown = useRef(value)
  useKryoCanvas(
    ref,
    (g, w, h, _t, { ink }) => {
      shown.current += (value - shown.current) * 0.12
      if (Math.abs(value - shown.current) < 0.002) shown.current = value
      drawProgress(g, w, h, shown.current, ink)
      return shown.current === value
    },
    { still: 0, playKey: value },
  )
  return (
    <span
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(value * 100)}
      className="inline-block text-foreground"
    >
      <canvas ref={ref} className={cn('block h-10 w-auto', className)} style={SHAPE} />
    </span>
  )
}
