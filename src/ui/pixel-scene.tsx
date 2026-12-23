import type { CSSProperties } from 'react'

/**
 * The small pixel drawings above an empty page: a shelf with a gap, a tray, a
 * chat, a search that came back with nothing, a camera, a cable that came
 * loose. One
 * drawing says what the page is for and why it is empty.
 *
 * A drawing comes in from the left in one sweep, then its one moving piece
 * does its one move (a case is set on the shelf), and then it holds still.
 * With reduced motion it is the finished drawing from the start.
 *
 * Solid shapes in the text's colour at a few strengths, on a grid of 48 by 24
 * cells: the same cells as the pixel icons. The CSS travels with the icons'
 * (`pixel-icons-motion.tsx` puts it on the page).
 *
 * THE SAME FILE LIVES IN EVERY KRYOTO FRONTEND; see `pixel-icons.tsx`.
 */

export const SCENE_W = 48
export const SCENE_H = 24

/** `[x, y, width, height]` in cells. */
type Block = readonly [number, number, number, number]
type Layer = { blocks: readonly Block[]; /** How strong, 0 to 1. */ ink: number; /** What this layer does once the drawing is in. */ move?: string }

/** A game case standing up: its cover, a spine and a title cut out of it. */
const gameCase = (x: number, y: number, w: number, h: number): Block[] => [
  [x, y, 1, h],
  [x + 2, y, w - 2, 2],
  [x + 2, y + 3, w - 2, h - 3],
]
/** A bubble with a tail, `side` left or right, and a hole for each of its dots. */
const bubble = (x: number, y: number, w: number, h: number, side: 'left' | 'right', dots: number): Block[] => {
  const mid = y + (h >> 1) - 1
  const first = x + ((w - (dots * 4 - 2)) >> 1)
  const row: Block[] = []
  let at = x
  for (let i = 0; i < dots; i++) {
    row.push([at, mid, first + i * 4 - at, 2])
    at = first + i * 4 + 2
  }
  row.push([at, mid, x + w - at, 2])
  const tail = side === 'left' ? [[x + 2, y + h, 4, 1], [x + 2, y + h + 1, 2, 1]] : [[x + w - 6, y + h, 4, 1], [x + w - 4, y + h + 1, 2, 1]]
  return [[x + 1, y, w - 2, 1], [x, y + 1, w, mid - y - 1], ...row, [x, mid + 2, w, y + h - mid - 3], [x + 1, y + h - 1, w - 2, 1], ...(tail as unknown as Block[])]
}
/** The outline of a place where something could stand. */
const slot = (x: number, y: number, w: number, h: number): Block[] => {
  const out: Block[] = []
  for (let i = 0; i < w; i += 3) out.push([x + i, y, Math.min(2, w - i), 1], [x + i, y + h - 1, Math.min(2, w - i), 1])
  for (let j = 3; j < h - 2; j += 3) out.push([x, y + j, 1, 2], [x + w - 1, y + j, 1, 2])
  return out
}

export const SCENES = {
  /** Nothing kept here yet. */
  shelf: [
    { blocks: [[1, 21, 46, 2]], ink: 1 },
    { blocks: gameCase(3, 6, 9, 14), ink: 0.55 },
    { blocks: gameCase(14, 4, 9, 16), ink: 0.3 },
    { blocks: slot(36, 6, 9, 14), ink: 0.3 },
    { blocks: gameCase(25, 5, 9, 15), ink: 1, move: 'set' },
  ],
  /** Nothing has come in yet. */
  tray: [
    { blocks: [[8, 12, 2, 10], [38, 12, 2, 10], [8, 20, 32, 2], [10, 15, 5, 5], [33, 15, 5, 5], [15, 18, 18, 2]], ink: 0.5 },
    { blocks: [[22, 1, 4, 6], [18, 7, 12, 2], [20, 9, 8, 2], [22, 11, 4, 2]], ink: 1, move: 'drop' },
  ],
  /** Nobody has said anything yet. */
  chat: [
    { blocks: bubble(3, 1, 24, 9, 'left', 3), ink: 0.4 },
    { blocks: bubble(21, 11, 24, 9, 'right', 3), ink: 1, move: 'answer' },
  ],
  /** Looked, and found nothing. */
  search: [
    { blocks: [...slot(3, 6, 9, 14), ...slot(14, 6, 9, 14), ...slot(25, 6, 9, 14), ...slot(36, 6, 9, 14)], ink: 0.35 },
    { blocks: [[20, 3, 6, 2], [18, 5, 2, 2], [26, 5, 2, 2], [17, 7, 2, 5], [27, 7, 2, 5], [18, 12, 2, 2], [26, 12, 2, 2], [20, 14, 6, 2], [28, 14, 2, 2], [29, 15, 3, 2], [31, 17, 3, 2], [33, 19, 2, 2]], ink: 1, move: 'look' },
  ],
  /** No pictures taken yet: a camera, its flash still to come. */
  camera: [
    { blocks: [[8, 6, 9, 1], [18, 3, 11, 4], [8, 7, 32, 2], [8, 9, 10, 2], [29, 9, 11, 2], [8, 11, 9, 5], [30, 11, 10, 5], [8, 16, 10, 2], [29, 16, 11, 2], [8, 18, 32, 4]], ink: 0.5 },
    { blocks: [[20, 9, 7, 2], [18, 11, 2, 5], [27, 11, 2, 5], [20, 16, 7, 2], [21, 12, 2, 2]], ink: 1, move: 'open' },
    { blocks: [[33, 11, 4, 2]], ink: 1 },
  ],
  /** Something did not come through. */
  loose: [
    { blocks: [[0, 11, 9, 2], [9, 8, 3, 8], [12, 6, 6, 12], [18, 8, 4, 2], [18, 14, 4, 2]], ink: 1, move: 'loose' },
    { blocks: [[39, 11, 9, 2], [36, 8, 3, 8], [28, 6, 8, 2], [28, 16, 8, 2], [31, 8, 5, 8], [28, 10, 3, 4]], ink: 0.55 },
  ],
} satisfies Record<string, readonly Layer[]>

export type SceneName = keyof typeof SCENES

const paths = new Map<readonly Block[], string>()
function pathOf(blocks: readonly Block[]): string {
  let d = paths.get(blocks)
  if (d === undefined) paths.set(blocks, (d = blocks.map(([x, y, w, h]) => (w > 0 && h > 0 ? `M${x} ${y}h${w}v${h}h-${w}z` : '')).join('')))
  return d
}

export function PixelScene({ name, className, style }: { name: SceneName; className?: string; style?: CSSProperties }) {
  return (
    <svg
      viewBox={`0 0 ${SCENE_W} ${SCENE_H}`}
      width={SCENE_W * 2}
      height={SCENE_H * 2}
      className={`kp-scene ${className ?? ''}`.trim()}
      style={style}
      fill="currentColor"
      shapeRendering="crispEdges"
      aria-hidden
      focusable="false"
    >
      {(SCENES[name] as readonly Layer[]).map((layer, i) => (
        <path key={i} d={pathOf(layer.blocks)} opacity={layer.ink} className={layer.move ? `kp-scene-${layer.move}` : undefined} />
      ))}
    </svg>
  )
}

/**
 * How far along, in square cells of the text's own size and colour: `at` from
 * 0 to 1, or null when nobody knows how long it takes, and then one light runs
 * along the empty cells. `quick` for a figure that changes many times a second
 * (a microphone's level). Decorative: the caller says the figure.
 */
export function PixelBar({ at, cells = 24, quick = false, className }: { at: number | null; cells?: number; quick?: boolean; className?: string }) {
  const known = at !== null && Number.isFinite(at)
  return (
    <span
      aria-hidden
      className={`kp-bar ${known ? '' : 'kp-bar-run'} ${quick ? 'kp-bar-quick' : ''} ${className ?? ''}`.replace(/ +/g, ' ').trim()}
      style={{ '--n': cells, '--p': known ? Math.max(0, Math.min(1, at)) : 0 } as CSSProperties}
    >
      <i />
    </span>
  )
}

/** The sweep the drawing comes in on, and each scene's one move. */
export const PIXEL_SCENE_CSS = `
svg.kp-scene { display: block; overflow: visible; animation: kp-scene-in .6s cubic-bezier(.3,0,.2,1) backwards }
@keyframes kp-scene-in { from { clip-path: polygon(-30% -40%, -30% -40%, -60% 140%, -60% 140%) } to { clip-path: polygon(-30% -40%, 160% -40%, 130% 140%, -60% 140%) } }
.kp-scene-set { animation: kp-scene-set .55s cubic-bezier(.3,0,.2,1) .55s backwards }
@keyframes kp-scene-set { from { transform: translate(11px, -3px) } 55% { transform: translate(0, -3px) } }
.kp-scene-drop { animation: kp-scene-drop .5s cubic-bezier(.3,0,.2,1) .5s backwards }
@keyframes kp-scene-drop { from { transform: translateY(-3px) } }
.kp-scene-answer { transform-origin: 40px 20px; animation: kp-scene-answer .4s cubic-bezier(.2,.7,.3,1) .5s backwards }
@keyframes kp-scene-answer { from { transform: scale(0) } }
.kp-scene-open { transform-origin: 23.5px 13.5px; animation: kp-scene-open .45s cubic-bezier(.2,.7,.3,1) .5s backwards }
@keyframes kp-scene-open { from { transform: scale(0) } }
.kp-scene-look { animation: kp-scene-look 1.5s cubic-bezier(.45,0,.3,1) .5s backwards }
@keyframes kp-scene-look { from { transform: translateX(-15px) } 60% { transform: translateX(12px) } }
.kp-scene-loose { animation: kp-scene-loose .7s cubic-bezier(.3,0,.2,1) .55s backwards }
@keyframes kp-scene-loose { from { transform: translateX(6px) } }
.kp-bar { --c: .6em; position: relative; display: inline-block; flex: none; max-width: 100%; width: calc(var(--n) * var(--c)); height: .72em; overflow: hidden; vertical-align: -.02em; -webkit-mask: repeating-linear-gradient(90deg, #000 0 calc(var(--c) - 1px), transparent calc(var(--c) - 1px) var(--c)); mask: repeating-linear-gradient(90deg, #000 0 calc(var(--c) - 1px), transparent calc(var(--c) - 1px) var(--c)) }
@supports (width: round(1em, 1px)) { .kp-bar { --c: round(.6em, 1px) } }
.kp-bar::before { content: ""; position: absolute; inset: 0; background: currentColor; opacity: .18 }
.kp-bar > i { position: absolute; inset: 0; background: currentColor; transform: translateX(calc((var(--p) - 1) * 100%)); transition: transform .6s cubic-bezier(.3,0,.2,1) }
.kp-bar-quick > i { transition-duration: .09s }
.kp-bar-run > i { right: auto; width: 40%; background: linear-gradient(90deg, transparent, currentColor 85%); opacity: .7; animation: kp-bar-run 1.9s cubic-bezier(.45,.05,.55,.95) infinite }
@keyframes kp-bar-run { from { transform: translateX(-100%) } to { transform: translateX(260%) } }
[data-motion="reduced"] .kp-bar-run > i { transform: translateX(75%) }
[data-motion="reduced"] :is(svg.kp-scene, svg.kp-scene > path, .kp-bar > i) { animation: none !important; transition: none !important }
@media (prefers-reduced-motion: reduce) { .kp-bar-run > i:not([data-motion="full"] *) { transform: translateX(75%) } :is(svg.kp-scene, svg.kp-scene > path, .kp-bar > i):not([data-motion="full"] *) { animation: none !important; transition: none !important } }
`
