import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { SplashScene } from '@/boot/SplashScene'
import { reducedMotion } from '@/lib/motion'
import { cn } from '@/lib/utils'
import { mountSaver, STILL_MS, type Stage } from './engine'
import { saverSpec, type SaverId } from './index'

/** In the page server only: frames drawn and their cost, read from the console as `__kryoSaverFrames`. */
function countFrame(ms: number) {
  const w = window as unknown as { __kryoSaverFrames?: { n: number; total: number; longest: number } }
  const s = (w.__kryoSaverFrames ??= { n: 0, total: 0, longest: 0 })
  s.n++
  s.total += ms
  s.longest = Math.max(s.longest, ms)
}

/**
 * Field's start-screen scene starts over somewhere else this often, in whole
 * pixels. With motion reduced, only as often as the cells' still changes.
 */
const SPLASH_MOVE_MS = 90_000
/**
 * Where it starts over: the middle, then a step off it on each diagonal, in
 * turn (shares of the shorter side, in percent): the mark stays in the
 * middle to the eye, never on the same pixels. Field's names sit in the bands
 * above and below, clear of the mark wherever it is.
 */
const SPLASH_PLACES: readonly [number, number][] = [
  [0, 0],
  [-1, -1],
  [1, 1],
  [1, -1],
  [-1, 1],
]
/**
 * As a screensaver, the start screen's scene draws half as often as the
 * cells around it: it redraws its whole picture each frame, and its shimmer
 * reads the same at 10. The start screen itself is unchanged.
 */
const SPLASH_FPS_SHARE = 0.5

/**
 * One screensaver drawn into the box it is put in: full screen in Big Picture,
 * or small and slow as a thumbnail in Settings. The cell engine draws it on
 * one canvas; Field also asks for the start screen's own scene underneath.
 * Titles are read when needed, so a library that changes never restarts it.
 */
export function SaverCanvas({
  id,
  fps,
  titles,
  lastPlayed,
  thumb = false,
  stage = null,
  onShowing,
  className,
}: {
  id: SaverId
  fps: number
  titles: readonly string[]
  lastPlayed: string | null
  thumb?: boolean
  /** Bands kept for the information (SaverInfo.tsx): the picture is centred between them. */
  stage?: Stage | null
  /** Which one is drawing: `id`, or with Shuffle the one whose turn it is. */
  onShowing?: (id: SaverId) => void
  className?: string
}) {
  const canvas = useRef<HTMLCanvasElement | null>(null)
  const data = useRef({ titles, lastPlayed })
  data.current = { titles, lastPlayed }
  const showing = useRef(onShowing)
  showing.current = onShowing
  const [underlay, setUnderlay] = useState<'splash' | null>(null)

  useLayoutEffect(() => {
    const el = canvas.current
    if (!el) return
    showing.current?.(id)
    return mountSaver(el, saverSpec(id), {
      fps,
      thumb,
      titles: () => data.current.titles,
      lastPlayed: () => data.current.lastPlayed,
      onUnderlay: setUnderlay,
      onShowing: (shown) => showing.current?.(shown as SaverId),
      stage,
      // The page server only: what each frame cost, for checking it stays cheap.
      onFrame: import.meta.env.DEV && !thumb ? countFrame : undefined,
    })
  }, [id, fps, thumb, stage])

  return (
    <div className={cn('absolute inset-0 overflow-hidden', className)}>
      {underlay === 'splash' ? <Splash fps={Math.max(1, Math.round(fps * SPLASH_FPS_SHARE))} moves={!thumb} stage={stage} /> : null}
      <canvas ref={canvas} aria-hidden className="pointer-events-none text-foreground" />
    </div>
  )
}

/** The start screen's scene, dimmed, in the stage's middle, starting over a step off it now and then. */
function Splash({ fps, moves, stage }: { fps: number; moves: boolean; stage: Stage | null }) {
  const [turn, setTurn] = useState(0)
  useEffect(() => {
    if (!moves) return
    const t = window.setInterval(() => setTurn((n) => n + 1), reducedMotion() ? STILL_MS : SPLASH_MOVE_MS)
    return () => window.clearInterval(t)
  }, [moves])
  const [x, y] = SPLASH_PLACES[turn % SPLASH_PLACES.length]!
  const step = Math.min(window.innerWidth, window.innerHeight) / 100
  return (
    <div
      className="absolute inset-x-0 opacity-45"
      style={{
        top: `${(stage?.top ?? 0) * 100}%`,
        bottom: `${(stage?.bottom ?? 0) * 100}%`,
        transform: `translate(${Math.round(x * step)}px, ${Math.round(y * step)}px)`,
      }}
    >
      <SplashScene key={turn} fps={fps} fit={0.7} onRevealed={() => {}} />
    </div>
  )
}
