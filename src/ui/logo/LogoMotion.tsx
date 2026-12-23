import { useEffect, useRef } from 'react'
import { cn } from '@/lib/utils'
import { reducedMotion } from '@/lib/motion'
import { KRYO, POKE, POKE_FRAMES, frame, restIcon, restWord, toPaths, type Grid, type Stage } from '@/ui/logo/scenes.mjs'

/**
 * The logo in motion, drawn frame by frame from scenes.mjs as SVG, so it takes
 * the page's own colours. 30 frames a second and nothing in between: no fades,
 * no easing.
 *
 * `scene` is what to play; it starts again when the scene changes. It stops
 * while off screen or in a hidden tab, and with reduced motion it goes
 * straight to the finished logo.
 */
export type Scene = {
  /** Engine frames in the order to show them. */
  frames: readonly number[]
  /** What it stops on, and shows with reduced motion. */
  end: 'word' | 'icon'
  /** After the last frame: stop on `end` (default), go round again. */
  then?: 'loop'
}

export const span = (from: number, to: number, step = 1): number[] =>
  Array.from({ length: Math.ceil((to - from) / step) }, (_, i) => from + i * step)

/** The parts of the animation the app uses. */
export const SCENES = {
  /** All of it, round and round (About). */
  all: { frames: span(24, 336), end: 'word', then: 'loop' },
  load: { frames: span(72, 96), end: 'icon', then: 'loop' },
  press: { frames: span(72, 96), end: 'icon' },
  /** The corner's own move: the light hops onto the button and back. */
  poke: { frames: span(POKE, POKE + POKE_FRAMES), end: 'icon' },
  unfold: { frames: span(96, 138), end: 'word' },
  icon: { frames: [], end: 'icon' },
  word: { frames: [], end: 'word' },
} satisfies Record<string, Scene>

export function LogoMotion({
  scene,
  stage,
  unit = 1,
  view,
  className,
  title,
}: {
  scene: Scene
  /** The scene's size in cells, and the icon's (S) and word's (s) cells to the unit. */
  stage: Stage
  /** CSS pixels to a cell. */
  unit?: number
  /** The part of the stage the picture's own box covers; the rest spills over it. */
  view?: [x: number, y: number, w: number, h: number]
  className?: string
  title?: string
}) {
  const svg = useRef<SVGSVGElement>(null)
  const { W, H, S, s } = stage

  useEffect(() => {
    const root = svg.current
    if (!root) return
    const box: Stage = { W, H, S, s }
    const [side, ink, red] = Array.from(root.querySelectorAll<SVGPathElement>('path')) as [SVGPathElement, SVGPathElement, SVGPathElement]
    const draw = (grid: Grid) => {
      const p = toPaths(grid)
      side.setAttribute('d', p.side)
      ink.setAttribute('d', p.ink)
      red.setAttribute('d', p.red)
    }
    const rest = () => draw(scene.end === 'word' ? restWord(box) : restIcon(box))
    const count = scene.frames.length
    let raf = 0
    let last = 0
    let played = 0
    let shown = -1
    let seen = false

    const tick = (now: number) => {
      // Time only passes while it is on screen, so nothing plays unseen.
      played += Math.min(250, last ? now - last : 0)
      last = now
      const n = Math.floor((played * KRYO.FPS) / 1000)
      if (n !== shown) {
        shown = n
        if (n < count) draw(frame(scene.frames[n]!, box))
        else if (scene.then === 'loop') draw(frame(scene.frames[n % count]!, box))
        else return rest()
      }
      raf = requestAnimationFrame(tick)
    }
    const start = () => {
      cancelAnimationFrame(raf)
      last = 0
      if (reducedMotion() || !count) rest()
      else if (seen) raf = requestAnimationFrame(tick)
    }
    const watch = new IntersectionObserver(([entry]) => {
      if (!entry || entry.isIntersecting === seen) return
      seen = entry.isIntersecting
      if (seen) start()
      else cancelAnimationFrame(raf)
    })
    if (!count) rest()
    watch.observe(root)
    return () => {
      cancelAnimationFrame(raf)
      watch.disconnect()
    }
  }, [scene, W, H, S, s])

  // The first frame, so nothing finished flashes by before it.
  const [from] = scene.frames
  const first = toPaths(from !== undefined && !reducedMotion() ? frame(from, stage) : scene.end === 'word' ? restWord(stage) : restIcon(stage))
  const [vx, vy, vw, vh] = view ?? [0, 0, W, H]
  return (
    <svg
      ref={svg}
      viewBox={`${vx} ${vy} ${vw} ${vh}`}
      width={vw * unit}
      height={vh * unit}
      shapeRendering="crispEdges"
      className={cn('shrink-0 overflow-visible text-foreground', className)}
      {...(title ? { role: 'img', 'aria-label': title } : { 'aria-hidden': true })}
    >
      <path d={first.side} className="text-muted-foreground" fill="currentColor" />
      <path d={first.ink} fill="currentColor" />
      <path d={first.red} className="text-standby" fill="currentColor" />
    </svg>
  )
}
