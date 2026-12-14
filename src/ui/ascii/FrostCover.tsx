import { useEffect, useRef, useState } from 'react'
import { reducedMotion } from '@/lib/motion'
import { cellPixels, drawFrost, freeze, type Frozen } from '@/ui/ascii/frost'

/**
 * One clock for every frozen cover on the page. The ice changes in steps of
 * Permafrost's churn (nine a second), so it is drawn at that rate and no
 * faster: a timer, not a frame loop. It stops when no cover is moving, and
 * while the window is hidden (minimised, in the tray, another tab).
 */
const FRAME_MS = 1000 / 9
const moving = new Set<() => void>()
let timer = 0

function schedule() {
  if (timer || !moving.size || document.hidden) return
  timer = window.setTimeout(() => {
    timer = 0
    moving.forEach((draw) => draw())
    schedule()
  }, FRAME_MS)
}

if (typeof document !== 'undefined') document.addEventListener('visibilitychange', schedule)

function start(draw: () => void) {
  moving.add(draw)
  schedule()
}

function stop(draw: () => void) {
  moving.delete(draw)
  if (!moving.size && timer) {
    window.clearTimeout(timer)
    timer = 0
  }
}

/**
 * A step counter on the same clock, for other ASCII progress that churns with
 * the ice (ui/NameProgress.tsx): it advances nine times a second while
 * `active`, never while the window is hidden, and not at all with motion
 * reduced (the caller then draws one still frame).
 */
export function useFrostTick(active: boolean): number {
  const [tick, setTick] = useState(0)
  useEffect(() => {
    if (!active || reducedMotion()) return
    const step = () => setTick((t) => (t + 1) % 1_000_000)
    start(step)
    return () => stop(step)
  }, [active])
  return tick
}

/**
 * Permafrost's frozen cover (`frost.ts`) over a picture: laid on top of the
 * <img>, it covers the part still frozen and leaves the thawed part clear.
 * `thaw` is the real progress, 0 to 1. With `live` (the download is working)
 * the melt line churns and the shimmer runs; otherwise, and with reduced
 * motion, it is one still frame, drawn again only when `thaw` moves.
 * `masked` (an adult cover that is blurred) freezes plain ice instead of the
 * picture's colours, so the cells never show what the blur hides.
 */
export function Frost({ src, thaw, live, masked }: { src: string; thaw: number; live: boolean; masked: boolean }) {
  const canvas = useRef<HTMLCanvasElement | null>(null)
  const target = useRef(thaw)
  target.current = Math.min(1, Math.max(0, thaw))
  // Everything the drawing needs between renders.
  const state = useRef<{ frozen: Frozen | null; image: HTMLImageElement | null; w: number; h: number; shown: number; at: number }>({
    frozen: null,
    image: null,
    w: 0,
    h: 0,
    shown: target.current,
    at: 0,
  })
  // Set by the effect below: draws one frame now.
  const paint = useRef<(animate: boolean) => void>(() => {})

  useEffect(() => {
    const el = canvas.current
    if (!el) return
    const g = el.getContext('2d')
    if (!g) return
    const s = state.current
    let cancelled = false
    let onScreen = true

    const refreeze = () => {
      if (!s.w || !s.h) return
      s.frozen = freeze(s.w, s.h, !masked && s.image ? cellPixels(s.image, s.w, s.h) : null)
    }

    const draw = (animate: boolean) => {
      if (!s.frozen) return
      const ratio = window.devicePixelRatio || 1
      const now = performance.now() / 1000
      if (animate && s.at) {
        // art.rs eases 12% a frame at about 60 a second; the same pace here.
        s.shown += (target.current - s.shown) * (1 - Math.pow(0.88, (now - s.at) * 60))
      } else {
        s.shown = target.current
      }
      s.at = now
      // Still frames are drawn at time 0: no shimmer, the melt line at rest.
      drawFrost(g, ratio, s.frozen, s.shown, animate ? now : 0)
    }
    const tick = () => draw(true)

    const shouldMove = () => live && onScreen && !reducedMotion() && target.current < 1
    const update = () => {
      if (shouldMove()) start(tick)
      else {
        stop(tick)
        s.at = 0
        draw(false)
      }
    }
    paint.current = () => update()

    const size = new ResizeObserver(() => {
      const r = el.getBoundingClientRect()
      const ratio = window.devicePixelRatio || 1
      if (!r.width || !r.height) return
      el.width = Math.round(r.width * ratio)
      el.height = Math.round(r.height * ratio)
      s.w = r.width
      s.h = r.height
      refreeze()
      update()
    })
    size.observe(el)
    // Scrolled out of the list, or on a page not shown: nothing to draw.
    const seen = new IntersectionObserver((entries) => {
      onScreen = entries.some((e) => e.isIntersecting)
      update()
    })
    seen.observe(el)

    if (!masked) {
      // Read back through the art cache, which answers with CORS (art.rs).
      const img = new Image()
      img.crossOrigin = 'anonymous'
      img.decoding = 'async'
      img.onload = () => {
        if (cancelled) return
        s.image = img
        refreeze()
        update()
      }
      img.src = src
    } else {
      s.image = null
    }

    return () => {
      cancelled = true
      stop(tick)
      size.disconnect()
      seen.disconnect()
      paint.current = () => {}
    }
  }, [src, live, masked])

  // Progress moved: a still cover is drawn again; a moving one picks it up on its next frame.
  useEffect(() => {
    paint.current(false)
  }, [thaw])

  return <canvas ref={canvas} aria-hidden className="pointer-events-none absolute inset-0 size-full" />
}
