import { useEffect, useRef } from 'react'
import { reducedMotion } from '@/lib/motion'
import { arriveGrid, drawArrive, sampleArrive, type ArriveCells, type ArriveGrid } from '@/ui/kryo-motion'
import { useKryoCanvas } from '@/ui/kryo-motion/use-kryo-canvas'

/**
 * A cover that is still arriving, laid on top of its <img>: what has come is
 * the picture, what has not is the same picture in plain blocks without its
 * colour, coming into focus along one diagonal line (`kryo-motion/arrive.ts`;
 * kryo.to's components/arriving-art.tsx draws its upload cards the same way).
 *
 * `at` is the real progress, 0 to 1. With `live` (the work is going now) a
 * soft light passes over what is still to come; otherwise, and with reduced
 * motion, it is a still picture, drawn again only when `at` moves. `masked`
 * (an adult cover that is blurred): plain blocks that hold no trace of the
 * picture, so they never show what the blur hides.
 */
export function ArrivingCover({ src, at, live, masked }: { src: string; at: number; live: boolean; masked: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const image = useRef<HTMLImageElement | null>(null)
  const sampled = useRef<{ key: string; grid: ArriveGrid; cells: ArriveCells } | null>(null)
  const target = Math.min(1, Math.max(0, Number.isFinite(at) ? at : 0))
  const shown = useRef(target)
  const last = useRef(0)

  const repaint = useKryoCanvas(
    canvas,
    (g, w, h, t, ink) => {
      const moves = live && !reducedMotion()
      // Eases to each new figure: reports arrive in steps.
      const dt = Math.min(Math.max(t - last.current, 0), 0.1)
      last.current = t
      shown.current = moves ? shown.current + (target - shown.current) * (1 - Math.exp(-dt * 4)) : target
      const img = image.current
      const key = `${Math.round(w)}x${Math.round(h)}:${img?.src ?? ''}`
      if (sampled.current?.key !== key) {
        const grid = arriveGrid(w, h)
        sampled.current = { key, grid, cells: img ? sampleArrive(img, img.naturalWidth, img.naturalHeight, grid, w / h) : null }
      }
      drawArrive(g, w, h, shown.current, moves ? t : null, sampled.current.grid, sampled.current.cells, ink)
      return !moves
    },
    { still: 0 },
  )

  useEffect(() => repaint(), [target, live, repaint])
  useEffect(() => {
    image.current = null
    repaint()
    if (masked) return
    // Read back through the art cache, which answers with CORS (art.rs).
    const img = new Image()
    let current = true
    img.crossOrigin = 'anonymous'
    img.decoding = 'async'
    img.onload = () => {
      if (!current) return
      image.current = img
      repaint()
    }
    img.src = src
    return () => {
      current = false
    }
  }, [src, masked, repaint])

  return <canvas ref={canvas} aria-hidden className="pointer-events-none absolute inset-0 size-full text-foreground" />
}
