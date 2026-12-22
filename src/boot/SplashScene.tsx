import { useLayoutEffect, useRef } from 'react'
import coversUrl from '@/ui/kryo-motion/zoom-covers.webp'
import { coversFromSheet, drawMark, drawZoom, easeOut, MARK_H, MARK_W, seg, smooth, ZOOM, ZOOM_HOLD, type Cover } from '@/ui/kryo-motion'
import { fitCanvas, readInk } from '@/ui/kryo-motion/use-kryo-canvas'
import { reducedMotion } from '@/lib/motion'
import { cn } from '@/lib/utils'

/**
 * Kryoto's opening, the same as the website's (src/ui/kryo-motion): the K//
 * builds up, the camera flies into it, its blocks turn into game covers, and
 * the K// lights up again over the wall of games, which goes on drifting.
 *
 * One canvas, redrawn every frame from the clock, so it is as smooth as the
 * display and the same length on a slow machine as a fast one.
 */

/** The start box (lib/window.ts, `splash`): `cell` is 1 at this size. */
const BOX_W = 340
const BOX_H = 380
/** The mark's width in the start box. */
const MARK_IN_BOX = 200
/** A start screen is waited for, so it runs a little quicker than the website's. */
const PACE = 1.25
/** The K// over the wall is all but drawn this long after the start: `onRevealed`. */
export const LIT_AFTER_MS = Math.round(((ZOOM.sign[1] - 0.2) / PACE) * 1000)
/** How long the K// stands still for covers that have not been read yet, seconds. */
const MAX_HOLD = 1

/**
 * `fit` adjusts the mark's share of the window. `onMark` says where the mark
 * ends, for whatever goes under it, and again when the size changes: the scene
 * can start before its window has settled (Big Picture going full screen).
 * `settled` draws it as the opening leaves it, at once (Kryoto Mobile's
 * Welcome after a sign-out).
 */
export function SplashScene({
  onRevealed,
  className,
  fit = 1,
  onMark,
  settled = false,
  fps,
}: {
  onRevealed: () => void
  className?: string
  fit?: number
  /** The mark's bottom edge in the scene, and the scale it is drawn at. */
  onMark?: (bottom: number, cell: number) => void
  settled?: boolean
  /**
   * At most this many frames a second, for a scene left running a long time
   * (Big Picture's screensaver): the drift reads the same at 20, and the
   * GPU and fans stay quiet (KB-0012). Unset: the display's own rate.
   */
  fps?: number
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null)

  useLayoutEffect(() => {
    const canvas = canvasRef.current
    let told = false
    const reveal = () => {
      if (told) return
      told = true
      onRevealed()
    }
    if (!canvas?.getContext('2d')) {
      reveal()
      return
    }

    const still = settled || reducedMotion()
    const colors = { ...readInk(canvas), bg: '#000', card: '#161616' }
    let covers: Cover[] | null = null
    let clock = 0
    let held = 0
    let last = 0
    let raf = 0
    let wait = 0
    let place = ''

    const paint = () => {
      const size = fitCanvas(canvas)
      if (!size) return
      const { g, w, h, dpr } = size
      const t = still ? ZOOM.end : clock
      drawZoom(g, w, h, t, { colors, covers: covers ?? [], dpr })

      // The wall steps back, darkest where the K// and the words stand.
      const dim = smooth(seg(t, ZOOM.land[0] - 0.3, ZOOM.land[1]))
      if (dim > 0) {
        const shade = g.createRadialGradient(w / 2, h * 0.5, 0, w / 2, h * 0.5, Math.hypot(w, h) * 0.55)
        shade.addColorStop(0, 'rgba(0,0,0,0.94)')
        shade.addColorStop(0.5, 'rgba(0,0,0,0.86)')
        shade.addColorStop(1, 'rgba(0,0,0,0.6)')
        g.globalAlpha = dim
        g.fillStyle = shade
        g.fillRect(0, 0, w, h)
        g.globalAlpha = 1
      }

      // The K// again, a little above the middle.
      const cell = Math.max(0.5, Math.min(w / BOX_W, h / BOX_H) * fit)
      const scale = (MARK_IN_BOX * cell) / MARK_W
      const top = h * 0.42 - (MARK_H * scale) / 2
      const sign = seg(t, ZOOM.sign[0], ZOOM.sign[1])
      if (sign > 0) {
        g.save()
        g.translate((w - MARK_W * scale) / 2, top)
        g.scale(scale, scale)
        drawMark(g, easeOut(sign), colors.ink)
        g.restore()
      }
      const now = `${w}x${h}`
      if (now !== place) {
        place = now
        onMark?.(top + MARK_H * scale, cell)
      }
    }

    // The next frame: at the display's rate, or no sooner than `fps` allows.
    // A hidden window gets no animation frames either way, so it draws nothing.
    const next = () => {
      if (fps && fps > 0) wait = window.setTimeout(() => (raf = requestAnimationFrame(frame)), 1000 / fps)
      else raf = requestAnimationFrame(frame)
    }
    const frame = (now: number) => {
      const dt = last ? Math.min(now - last, 100) / 1000 : 0
      last = now
      if (!covers && clock >= ZOOM_HOLD && held < MAX_HOLD) held += dt
      else clock += dt * PACE
      paint()
      if (clock >= ZOOM.sign[1] - 0.2) reveal()
      next()
    }

    const sheet = new Image()
    sheet.onload = () => {
      covers = coversFromSheet(sheet)
      if (still) paint()
    }
    sheet.src = coversUrl

    paint()
    if (!still) raf = requestAnimationFrame(frame)
    // Whatever happens to the frames (a hidden window gets none), the splash
    // never waits on them past this.
    const late = window.setTimeout(reveal, still ? 0 : LIT_AFTER_MS + 1500)

    const follow = new ResizeObserver(() => {
      if (still) paint()
    })
    follow.observe(canvas)
    return () => {
      sheet.onload = null
      cancelAnimationFrame(raf)
      window.clearTimeout(wait)
      window.clearTimeout(late)
      follow.disconnect()
    }
    // Runs once: the scene is a one-off.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  return (
    <canvas
      ref={canvasRef}
      role="img"
      aria-label="Kryoto"
      className={cn('pointer-events-none absolute inset-0 size-full text-foreground', className)}
    />
  )
}
