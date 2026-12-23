import { useLayoutEffect, useRef } from 'react'
import { reducedMotion } from '@/lib/motion'
import { cn } from '@/lib/utils'
import { KRYO, restWord, type Grid, type Stage } from '@/ui/logo/scenes.mjs'

/**
 * The start screen: the kryo.to logo puts itself together on its own pixel
 * grid. A standby light comes on, its button, D-pad and K land round it, they
 * are pressed on the beat, and the icon unfolds into the word, which stays.
 *
 * `onRevealed` comes as soon as the icon stands complete, so the app never
 * waits for the rest: whatever is ready by then takes over.
 *
 * One canvas, a whole number of screen pixels to a cell, drawn from the clock:
 * the same length on a slow machine as a fast one.
 */

/** The start box (lib/window.ts, `splash`): two CSS pixels to a cell in it. */
const BOX_W = 340
const BOX_H = 380
/** Cells to the icon's unit, and to the word's. */
const S = 3
const s = 2
/** Engine frames: it builds from 24, stands complete at 72, is pressed until 96, and is the word at 137. */
const FROM = 24
const ICON = 72
const UNFOLD = 96
const WORD = 137
/** The finished word, and the frames it folds back up in. */
const STILL = 280
const FOLD = 312
/** Left running, the word holds this many frames (15 s) before it folds up and starts over. */
const HOLD = 450
/** When the icon stands complete. */
export const REVEAL_MS = ((ICON - FROM) * 1000) / KRYO.FPS
/** The logo sits a little above the middle. */
const HEIGHT_SHARE = 0.42

/**
 * `fit` adjusts the logo's share of the window. It is laid out again when the
 * size changes: the scene can start before its window has settled (Big Picture
 * going full screen, a window a compositor sized itself). `onMark` says where
 * the icon ends, for whatever goes under it, and how big the scene is drawn
 * (1 in the start box). `settled` draws the finished word at once (Kryoto
 * Mobile's Welcome after a sign-out). `brisk` leaves out the presses in the
 * middle, 0.8 s. `raised` moves the logo up in the start box, to leave the
 * lower half to a question.
 */
export function SplashScene({
  onRevealed,
  className,
  fit = 1,
  onMark,
  settled = false,
  brisk = false,
  raised = false,
  fps,
}: {
  onRevealed: () => void
  className?: string
  fit?: number
  onMark?: (bottom: number, cell: number) => void
  settled?: boolean
  brisk?: boolean
  raised?: boolean
  /**
   * For a scene left running a long time (Big Picture's screensaver): it plays
   * round and round with a long hold on the word, at most this many frames a
   * second, so the GPU and fans stay quiet (KB-0012).
   */
  fps?: number
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null)

  useLayoutEffect(() => {
    const canvas = canvasRef.current
    const ctx = canvas?.getContext('2d')
    if (!canvas || !ctx) {
      onRevealed()
      return
    }

    let told = false
    const reveal = () => {
      if (told) return
      told = true
      onRevealed()
    }

    const style = getComputedStyle(canvas)
    const inks = ['', style.color, style.getPropertyValue('--muted-foreground').trim(), style.getPropertyValue('--standby').trim()]
    let width = 0
    let height = 0
    let dpr = 0
    let unit = 1
    let left = 0
    let top = 0
    let stage: Stage = { W: 1, H: 1, S, s }

    const measure = () => {
      const box = canvas.getBoundingClientRect()
      width = Math.max(1, box.width)
      height = Math.max(1, box.height)
      dpr = window.devicePixelRatio || 1
      canvas.width = Math.round(width * dpr)
      canvas.height = Math.round(height * dpr)
      const scale = Math.min(width / BOX_W, height / BOX_H) * fit
      unit = Math.max(1, Math.round(2 * dpr * scale))
      // Even numbers of cells, so the logo's middle is on the grid.
      const W = 2 * Math.ceil(canvas.width / unit / 2)
      const H = 2 * Math.ceil((canvas.height * HEIGHT_SHARE) / unit)
      left = Math.round((canvas.width - W * unit) / 2)
      top = Math.round(canvas.height * HEIGHT_SHARE - (H / 2) * unit)
      stage = { W, H, S, s }
      onMark?.((canvas.height * HEIGHT_SHARE + 7 * S * unit) / dpr, unit / dpr / 2)
    }

    const paint = (grid: Grid) => {
      ctx.clearRect(0, 0, canvas.width, canvas.height)
      for (let v = 1; v < 4; v++) {
        ctx.fillStyle = inks[v]!
        for (let y = 0; y < grid.H; y++) {
          for (let x = 0; x < grid.W; x++) {
            if (grid.b[y * grid.W + x] !== v) continue
            const from = x
            while (x + 1 < grid.W && grid.b[y * grid.W + x + 1] === v) x++
            ctx.fillRect(left + from * unit, top + y * unit, (x + 1 - from) * unit, unit)
          }
        }
      }
    }

    const still = settled || reducedMotion()
    const t0 = performance.now()
    let raf = 0
    let wait = 0
    let shown = -1

    /** The engine frame at `n` frames in, or null once the word stands. */
    const at = (n: number): number | null => {
      if (fps) {
        const opening = WORD + 1 - FROM
        const k = n % (opening + HOLD + KRYO.FRAMES - FOLD)
        return k < opening ? FROM + k : k < opening + HOLD ? STILL : FOLD + k - opening - HOLD
      }
      const f = FROM + n + (brisk && FROM + n >= ICON ? UNFOLD - ICON : 0)
      return f <= WORD ? f : null
    }
    const draw = () => {
      const f = still ? null : at(Math.floor(((performance.now() - t0) * KRYO.FPS) / 1000))
      if (f !== shown) {
        shown = f ?? -2
        paint(f === null ? restWord(stage) : KRYO.render(f, stage))
      }
      return f !== null
    }
    // The next frame: at the display's rate, or no sooner than `fps` allows.
    // A hidden window gets no animation frames either way, so it draws nothing.
    const next = () => {
      if (fps) wait = window.setTimeout(() => (raf = requestAnimationFrame(tick)), 1000 / fps)
      else raf = requestAnimationFrame(tick)
    }
    const tick = () => {
      if (draw()) next()
    }

    measure()
    tick()
    // By the clock, not the frames: a hidden window gets none, and the app never waits on them.
    const timer = window.setTimeout(reveal, still ? 0 : REVEAL_MS)

    const follow = () => {
      const box = canvas.getBoundingClientRect()
      if (box.width === width && box.height === height && (window.devicePixelRatio || 1) === dpr) return
      measure()
      shown = -1
      draw()
    }
    const watch = new ResizeObserver(follow)
    watch.observe(canvas)
    // A window moved to a screen with another scale changes no size.
    window.addEventListener('resize', follow)

    return () => {
      cancelAnimationFrame(raf)
      window.clearTimeout(wait)
      window.clearTimeout(timer)
      watch.disconnect()
      window.removeEventListener('resize', follow)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fit, settled, brisk, fps])

  // Raised by whole pixels at 100, 125 and 150%, in steps like the logo's own moves.
  return (
    <canvas
      ref={canvasRef}
      role="img"
      aria-label="kryo.to"
      className={cn('pointer-events-none absolute inset-0 size-full text-foreground transition-transform duration-[400ms] ease-[steps(12,end)]', raised && '-translate-y-15', className)}
    />
  )
}
