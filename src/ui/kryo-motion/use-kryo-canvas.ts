import { useCallback, useEffect, useRef, type RefObject } from 'react'
import type { Ctx, Ink } from '@/ui/kryo-motion'
import { reducedMotion } from '@/lib/motion'

/** The page's own colours, read off an element, so the art follows every palette. */
export function readInk(el: Element): Ink {
  const own = getComputedStyle(el)
  const root = getComputedStyle(document.documentElement)
  const of = (name: string, or: string) => root.getPropertyValue(name).trim() || or
  return { ink: own.color, bg: of('--background', '#0a0a0a'), card: of('--card', '#161616') }
}

/** Sizes a canvas to its box in device pixels; at most two per CSS pixel, and never past 4K. */
export function fitCanvas(canvas: HTMLCanvasElement): { g: Ctx; w: number; h: number; dpr: number } | null {
  const w = canvas.clientWidth
  const h = canvas.clientHeight
  const g = canvas.getContext('2d')
  if (!g || !w || !h) return null
  const dpr = Math.min(window.devicePixelRatio || 1, 2, Math.max(1, 3840 / w))
  const pw = Math.round(w * dpr)
  const ph = Math.round(h * dpr)
  if (canvas.width !== pw || canvas.height !== ph) {
    canvas.width = pw
    canvas.height = ph
  }
  g.setTransform(dpr, 0, 0, dpr, 0, 0)
  return { g, w, h, dpr }
}

/**
 * Draws a canvas from a clock (seconds since it first came into view) for as
 * long as it is on screen and the tab is showing. `draw` returns true when it
 * is finished. With motion reduced it is drawn once, at `still`. Returns a
 * function that draws again now, for a picture whose facts changed while it
 * was standing still.
 */
export function useKryoCanvas(
  ref: RefObject<HTMLCanvasElement | null>,
  draw: (g: Ctx, w: number, h: number, t: number, ink: Ink, dpr: number) => boolean | void,
  { still, playKey }: { still: number; playKey?: unknown },
) {
  const latest = useRef(draw)
  latest.current = draw
  const again = useRef<(() => void) | null>(null)
  useEffect(() => {
    const canvas = ref.current
    if (!canvas) return
    let raf = 0
    let seen = false
    let clock = 0
    let last = 0
    let done = false
    let ink = readInk(canvas)
    let inkAt = 0
    const paint = (t: number) => {
      const fit = fitCanvas(canvas)
      if (!fit) return false
      return latest.current(fit.g, fit.w, fit.h, t, ink, fit.dpr) === true
    }
    const stop = () => {
      cancelAnimationFrame(raf)
      raf = 0
      last = 0
    }
    const tick = (now: number) => {
      raf = 0
      // A long gap is a tab that was away: the clock waits rather than jumps.
      if (last) clock += Math.min(now - last, 100) / 1000
      last = now
      if (now - inkAt > 1000) {
        ink = readInk(canvas)
        inkAt = now
      }
      done = paint(clock)
      if (!done) raf = requestAnimationFrame(tick)
    }
    const run = () => {
      stop()
      if (reducedMotion()) {
        ink = readInk(canvas)
        paint(still)
      } else if (done) paint(clock)
      else if (seen && document.visibilityState === 'visible') raf = requestAnimationFrame(tick)
    }
    again.current = () => {
      done = false
      if (!raf) run()
    }
    const view = new IntersectionObserver(([entry]) => {
      seen = entry?.isIntersecting ?? false
      run()
    })
    view.observe(canvas)
    const size = new ResizeObserver(() => {
      if (!raf) run()
    })
    size.observe(canvas)
    document.addEventListener('visibilitychange', run)
    return () => {
      stop()
      again.current = null
      view.disconnect()
      size.disconnect()
      document.removeEventListener('visibilitychange', run)
    }
  }, [ref, still, playKey])
  return useCallback(() => again.current?.(), [])
}
