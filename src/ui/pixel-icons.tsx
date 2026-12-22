/**
 * Kryoto's icons, in two styles the reader picks between (Appearance, Icons):
 *
 * - **Pixel**: solid pixel pictures, cut from the same blocks as the K// mark.
 *   Each is drawn twice, at 14 cells and at 12, as a font has a cut for small
 *   sizes; an icon shows whichever fills its box best in whole screen pixels
 *   (`fitOf`), so no cell is ever wider than the next.
 * - **Classic**: Kryoto's line icons, for anyone who prefers thin lines.
 *
 * In both, hovering or focusing the button or link around an icon moves it
 * once (`pixel-icons-motion.tsx`): the arrow goes where it points, the lid
 * lifts, the bell swings. With reduced motion it is the still picture, always.
 *
 * Every icon's SVG carries the pixel picture and a `<use>` of its classic one.
 * `data-icons="classic"` on <html> (`lib/icon-style.ts` stamps it before first
 * paint) makes `pixel-icons-motion.tsx` load the classic shapes
 * (`pixel-icons-classic.ts`) into one sprite on the page, and CSS shows the
 * classic pictures once it is there. Readers on Pixel never download them.
 *
 * Names and props match lucide-react's, so call sites read the same:
 * `<Download className="size-3.5" />`. `size`, `color`, `className` and
 * `strokeWidth` (Classic) work; a `fill-*` class picks the solid picture
 * where an icon has one (a rated star, a liked heart); `animate-spin` turns
 * either style.
 *
 * TO DRAW OR CHANGE AN ICON: `design/icons/` in kryo.to, then
 * `pnpm icons:build`. `art-14.mjs` and `art-12.mjs` are the pixel pictures,
 * `classic.mjs` the lines. Hold a new one to all of these:
 *
 * 1. Solid, then cut. An object is one solid shape, and its details are cut
 *    out of it. Never an outline of 1-cell lines. Hollow means something: a
 *    screen or a ring that is empty in life, or the "off" of an icon with a
 *    solid "on" (`FILLED`: heart, star, bookmark, vote, square).
 * 2. Marks are 2 cells thick (arrows, chevrons, check, cross, plus, rings),
 *    and a diagonal is a staircase whose cells share edges. Cells that only
 *    touch at a corner read as dust. Cuts and small badges may be 1 cell.
 * 3. Use the whole grid, in even widths, so the centre is a whole line.
 * 4. One idea an icon. If it needs a third detail, drop the second.
 * 5. An "off" icon is its own picture with a 2-cell slash from the top left,
 *    clear of it on both sides.
 * 6. One tone.
 * 7. A movement says what the icon does, in under half a second, and starts
 *    and ends on the still picture.
 *
 * THE SAME FILE LIVES IN EVERY KRYOTO FRONTEND. The copy in kryo.to
 * (`components/pixel-icons.tsx`) is the source: `pnpm sync:pixel-icons` copies
 * it and the files beside it into the other apps, and `pnpm check:pixel-icons`
 * fails when a copy has drifted.
 */

import type { CSSProperties, ReactElement, SVGProps } from 'react'
import { ART, FILLED } from './pixel-icons-art'

export type PixelIconName = keyof typeof ART

/**
 * How an icon moves when it is pointed at: once. The part marked in its
 * drawing moves (a lid, an arrow) and the rest stays put; with nothing
 * marked, the whole picture moves. Distances are in cells.
 */
export type IconAnim =
  | /** Slide this many cells and back. */ { k: 'move'; x: number; y: number }
  /** Leave the box this way and come back in from the other side. */
  | { k: 'pass'; x: number; y: number }
  /** Tip by `deg` about a point, given as a fraction of the picture, and settle. */
  | { k: 'swing'; deg: number; at: [number, number] }
  /** Turn by `deg`, ending on the same picture: a full turn, or less where the picture repeats. */
  | { k: 'turn'; deg: number }
  /** Grow a little (or shrink, under 1) and come back. */
  | { k: 'beat'; to?: number }
  /** Stretch from its foot (bars, a flame) by this much and come back. */
  | { k: 'grow'; to: number }
  /** Close and open, as an eye does. */
  | { k: 'blink' }
  /** Turn over about its upright middle, as a coin or a page does. */
  | { k: 'flip' }
  /** Fade out and back in: sound, a signal. */
  | { k: 'fade' }

/** The motion of every icon not in `ANIM`: up one cell and back. */
export const LIFT: IconAnim = { k: 'move', x: 0, y: -1 }

const UP: IconAnim = LIFT
const DOWN: IconAnim = { k: 'move', x: 0, y: 1 }
const LEFT: IconAnim = { k: 'move', x: -1, y: 0 }
const RIGHT: IconAnim = { k: 'move', x: 1, y: 0 }
const RISE: IconAnim = { k: 'move', x: 1, y: -1 }
const BEAT: IconAnim = { k: 'beat' }
const FADE: IconAnim = { k: 'fade' }
const FLIP: IconAnim = { k: 'flip' }
const QUARTER: IconAnim = { k: 'turn', deg: 90 }
/** Hung from the top, or standing on its foot. */
const hang = (deg: number): IconAnim => ({ k: 'swing', deg, at: [0.5, 0] })
const stand = (deg: number): IconAnim => ({ k: 'swing', deg, at: [0.5, 1] })

/** Icons whose motion says what they do. */
// prettier-ignore
export const ANIM: Partial<Record<PixelIconName, IconAnim>> = {
  // Arrows go where they point: a bare arrow leaves and comes back in, one with a tray or a line pushes.
  ArrowUp: { k: 'pass', x: 0, y: -1 }, ArrowDown: { k: 'pass', x: 0, y: 1 },
  ArrowLeft: { k: 'pass', x: -1, y: 0 }, ArrowRight: { k: 'pass', x: 1, y: 0 },
  ArrowUpRight: { k: 'pass', x: 1, y: -1 }, Send: { k: 'pass', x: 1, y: -1 },
  ArrowDownUp: { k: 'turn', deg: 180 },
  ChevronDown: DOWN, ChevronUp: UP, ChevronLeft: LEFT, ChevronRight: RIGHT,
  Download: DOWN, Upload: UP, CloudUpload: UP, ArrowUpFromLine: UP, ArrowUpToLine: UP, MonitorDown: DOWN,
  CornerDownRight: RIGHT, ExternalLink: RISE, LogIn: RIGHT, LogOut: RIGHT, FolderInput: RIGHT,
  Play: RIGHT, SkipForward: RIGHT, Reply: LEFT, Undo: LEFT, TrendingUp: RISE, Truck: LEFT,
  Maximize: BEAT, Expand: BEAT, Shrink: { k: 'beat', to: 0.82 }, ScanLine: { k: 'move', x: 0, y: 3 }, ScanSearch: { k: 'move', x: 1, y: 1 },
  // Things that turn.
  CircleDashed: QUARTER, LifeBuoy: QUARTER, Plus: QUARTER, X: QUARTER, Settings: QUARTER, Sun: QUARTER, Snowflake: QUARTER,
  PlusCircle: QUARTER, CircleX: BEAT,
  RefreshCw: { k: 'turn', deg: 180 }, Repeat: { k: 'turn', deg: 180 }, RotateCcw: { k: 'turn', deg: -360 }, RotateCw: { k: 'turn', deg: 360 },
  Hourglass: { k: 'swing', deg: 16, at: [0.5, 0.5] }, Compass: { k: 'swing', deg: 24, at: [0.5, 0.5] }, History: FADE,
  // Things that hang, stand or are held.
  Bell: hang(14), BellOff: hang(8), Lock: hang(6), Tag: { k: 'swing', deg: 12, at: [0.2, 0.2] }, Scale: hang(6), Unlink: BEAT, Key: { k: 'swing', deg: 12, at: [0.25, 0.5] },
  FlaskConical: stand(10), Wine: stand(8), Trophy: stand(8), Flower: stand(8), Signpost: stand(6), Skull: stand(8), Bot: stand(6), Apple: hang(10), Ghost: UP,
  Gamepad: { k: 'swing', deg: 8, at: [0.5, 0.5] }, Phone: { k: 'swing', deg: 12, at: [0.5, 0.5] }, Smile: { k: 'swing', deg: 12, at: [0.5, 0.5] },
  Hammer: { k: 'swing', deg: -16, at: [0.4, 1] }, Pickaxe: { k: 'swing', deg: -16, at: [0.1, 1] }, Megaphone: { k: 'swing', deg: -10, at: [0, 0.6] },
  Pencil: { k: 'swing', deg: 12, at: [0, 1] }, Wrench: { k: 'swing', deg: 16, at: [0.8, 0.2] }, KeyRound: { k: 'swing', deg: 14, at: [0.75, 0.3] },
  Library: { k: 'swing', deg: 6, at: [1, 1] }, Puzzle: { k: 'swing', deg: 8, at: [0.5, 0.5] }, PawPrint: { k: 'swing', deg: 10, at: [0.5, 1] },
  Search: { k: 'move', x: -1, y: -1 }, FolderSearch: BEAT, PackageSearch: BEAT, Paperclip: { k: 'move', x: 1, y: -1 },
  // Things that beat, blink, burn or sound.
  Heart: BEAT, Star: BEAT, Bookmark: DOWN, FolderHeart: BEAT, HeartHandshake: BEAT, Sparkles: { k: 'fade' }, Wand: FADE, Activity: BEAT, Diamond: FLIP, Crown: UP,
  Check: { k: 'swing', deg: -10, at: [0.35, 1] }, CheckCheck: RIGHT, CircleCheck: BEAT, BadgeCheck: BEAT, CheckSquare: BEAT, ShieldCheck: BEAT, PackageCheck: BEAT, MonitorCheck: BEAT, UserCheck: BEAT, SmilePlus: BEAT, UserPlus: QUARTER, ImagePlus: QUARTER,
  CircleAlert: hang(10), TriangleAlert: stand(8), ShieldAlert: hang(8), FileWarning: hang(6), CircleHelp: { k: 'swing', deg: 14, at: [0.5, 0.5] }, MessageCircleQuestion: { k: 'swing', deg: 8, at: [0.2, 1] },
  Eye: { k: 'blink' }, EyeOff: { k: 'blink' }, Glasses: DOWN, Camera: { k: 'beat', to: 0.9 }, Flame: { k: 'grow', to: 1.14 }, BarChart: { k: 'grow', to: 0.7 }, BatteryMedium: FADE, BatteryCharging: FADE, Zap: { k: 'beat', to: 1.12 },
  Radio: FADE, Volume: FADE, VolumeX: BEAT, BellRing: FADE, Vibrate: FADE, MonitorDot: BEAT, Power: DOWN, PhoneMissed: BEAT, Network: BEAT, Timer: DOWN,
  // Lids lift, a pin goes in, a page turns.
  Pin: DOWN, MapPin: DOWN, PenLine: RIGHT, NotebookPen: { k: 'move', x: -1, y: 1 }, Trash: UP, UserMinus: LEFT, Minus: { k: 'beat', to: 0.7 },
  Vote: DOWN, HandCoins: UP, Rocket: { k: 'move', x: 0, y: 1 }, Flag: { k: 'move', x: 1, y: 0 }, SlidersHorizontal: LEFT, FolderOpen: DOWN, MessagesSquare: { k: 'move', x: 0, y: -1 },
  BookOpen: FLIP, FlipHorizontal: FLIP, Copy: { k: 'move', x: 1, y: 1 }, CopyPlus: { k: 'move', x: 1, y: 1 }, Files: { k: 'move', x: 1, y: -1 }, ToggleRight: RIGHT,
}

/** Pictures that keep moving while they are on screen, as a spinner does. */
const LOOPING: ReadonlySet<string> = new Set(['Loader'])

// --- drawing -----------------------------------------------------------------

/** The two sizes every picture is drawn at, in cells. */
export type Grid = 14 | 12
/** The size a picture has when nothing says otherwise. */
export const GRID: Grid = 14

const cellCache = new globalThis.Map<string, number[][]>()
/** A picture's cells, row by row: 0 empty, 1 ink that stays, 2 ink that moves. */
export function cellsOf(name: PixelIconName, grid: Grid = GRID, filled = false): number[][] {
  const key = `${name}${grid}${filled}`
  let hit = cellCache.get(key)
  if (!hit) {
    const packed = ((filled && FILLED[name]) || ART[name]).split(' ')[grid === 14 ? 0 : 1] ?? ''
    const [stays = '', moves = ''] = packed.split('.')
    const digits = Math.ceil(grid / 4)
    const row = (hex: string, y: number) => parseInt(hex.slice(y * digits, (y + 1) * digits) || '0', 16)
    hit = Array.from({ length: grid }, (_, y) => {
      const [a, b] = [row(stays, y), row(moves, y)]
      return Array.from({ length: grid }, (_, x) => ((b >> (grid - 1 - x)) & 1 ? 2 : (a >> (grid - 1 - x)) & 1))
    })
    cellCache.set(key, hit)
  }
  return hit
}

/** One path per tone, each row's runs merged: `[tone 1, tone 2]`. */
export function gridPaths(grid: number[][]): [string, string] {
  const out: [string, string] = ['', '']
  grid.forEach((row, y) => {
    for (const tone of [1, 2] as const) {
      let x = 0
      while (x < row.length) {
        if (row[x] !== tone) {
          x++
          continue
        }
        const start = x
        while (x < row.length && row[x] === tone) x++
        out[tone - 1] += `M${start} ${y}h${x - start}v1h-${x - start}z`
      }
    }
  })
  return out
}

// `globalThis.Map`: this module exports an icon called `Map`.
const offsetCache = new globalThis.Map<string, [number, number]>()
/**
 * How far a picture's drawn cells sit from the grid's centre, in cells. The
 * grids are even, so a drawing an odd number of cells wide can only sit half
 * a cell to one side. Drawn with this offset, every picture is centred on
 * what it shows.
 */
export function artOffset(name: PixelIconName, grid: Grid = GRID): [number, number] {
  const key = `${name}${grid}`
  let hit = offsetCache.get(key)
  if (!hit) {
    let x0 = 99, x1 = -1, y0 = 99, y1 = -1
    cellsOf(name, grid).forEach((row, y) =>
      row.forEach((v, x) => {
        if (!v) return
        x0 = Math.min(x0, x)
        x1 = Math.max(x1, x)
        y0 = Math.min(y0, y)
        y1 = Math.max(y1, y)
      }),
    )
    hit = x1 < 0 ? [0, 0] : [(x0 + x1 + 1 - grid) / 2, (y0 + y1 + 1 - grid) / 2]
    offsetCache.set(key, hit)
  }
  return hit
}

/** How strong the spinner's track is. */
export const DIM = 0.3

const pathCache = new globalThis.Map<string, [string, string]>()
/** An icon as the two paths its SVG draws: what stays put, and what moves. Together they are the still picture. */
export function iconPaths(name: PixelIconName, filled = false, grid: Grid = GRID): [string, string] {
  const key = `${name}${grid}${filled}`
  let hit = pathCache.get(key)
  if (!hit) pathCache.set(key, (hit = gridPaths(cellsOf(name, grid, filled))))
  return hit
}

/** Tailwind's size steps, so a `size-3.5` icon knows it is 14 px across. */
const STEP = /(?:^|\s)(?:size|h|w)-(\d+(?:\.5)?)(?=\s|$)/
const PX = /(?:^|\s)(?:size|h|w)-\[(\d+(?:\.\d+)?)px\](?=\s|$)/

export function boxOf(size: number | string | undefined, className: string): number | undefined {
  if (typeof size === 'number') return size
  if (typeof size === 'string' && /^\d+(\.\d+)?(px)?$/.test(size)) return parseFloat(size)
  const px = className.match(PX)
  if (px?.[1]) return parseFloat(px[1])
  const step = className.match(STEP)
  if (step?.[1]) return parseFloat(step[1]) * 4
  return size === undefined ? 24 : undefined
}

/**
 * The picture for a box `across` device pixels wide, and how many device
 * pixels each of its cells is: the largest that fits the box with whole
 * pixels. 12 to 13 pixels show the 12, 14 to 23 the 14, 24 the 12 at two
 * pixels a cell, 28 the 14 at two, and so on up. A box under 12 pixels
 * shows the 12 whole rather than blurred.
 */
export function fitOf(across: number): { grid: Grid; cell: number } {
  const px = Math.floor(across + 0.05)
  const [a, b] = [Math.floor(px / 14), Math.floor(px / 12)]
  if (a && a * 14 >= b * 12) return { grid: 14, cell: a }
  return { grid: 12, cell: Math.max(1, b) }
}

/**
 * The pixel picture's viewBox for a box of `px` CSS pixels on an ordinary
 * screen, the picture centred so its edges never fall between two pixels. The
 * page fits it again to the screen's real device pixels (`snapIcon` in
 * `pixel-icons-motion.tsx`).
 */
export function pixelViewBox(px: number | undefined, [dx, dy]: [number, number] = [0, 0]): string {
  if (!px) return `${dx} ${dy} ${GRID} ${GRID}`
  const { grid, cell } = fitOf(px)
  const span = px / cell
  const pad = (span - grid) / 2
  return `${dx - pad} ${dy - pad} ${span} ${span}`
}

// --- the component -------------------------------------------------------------

export type LucideProps = Omit<SVGProps<SVGSVGElement>, 'stroke' | 'strokeWidth'> & {
  size?: number | string
  color?: string
  strokeWidth?: number | string
  absoluteStrokeWidth?: boolean
  title?: string
}
export type LucideIcon = ((props: LucideProps) => ReactElement) & { displayName?: string }
export type PixelIcon = LucideIcon

const SPIN = /(^|\s)animate-spin(?=\s|$)/g
const HAS_SPIN = /(^|\s)animate-spin(\s|$)/
const FILL = /(^|\s)fill-(?!none(\s|$))[\w-]+/

/** The spinner is a whole dim ring until its arc starts to turn. */
const pathsFor = (name: PixelIconName, filled: boolean, grid: Grid): [string, string] => {
  const [stays, moves] = iconPaths(name, filled, grid)
  return LOOPING.has(name) ? [moves, ''] : [stays, moves]
}

/**
 * An icon as an HTML string, for the rare markup React does not draw (a card
 * appended straight to the page). The same SVG the components render, so
 * the page fits it to the screen, plays its motion and swaps in the classic
 * picture like any other: `pixelIconHtml('X', 'x', 16)`.
 */
export function pixelIconHtml(name: PixelIconName, classic: string, px: number): string {
  const { grid } = fitOf(px)
  const [rest, moving] = pathsFor(name, false, grid)
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="${px}" height="${px}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square" stroke-linejoin="miter" aria-hidden="true" focusable="false" class="kp-icon" data-kp="${name}">` +
    `<svg class="kp-p" viewBox="${pixelViewBox(px, artOffset(name, grid))}" data-kp-g="${grid}" width="24" height="24" fill="currentColor" stroke="none" shape-rendering="crispEdges"><path d="${rest}"${LOOPING.has(name) ? ` opacity="${DIM}"` : ''}/><path class="kp-m" d="${moving}"/></svg>` +
    `<use class="kp-l" display="none" href="#kp-c-${classic}"/><use class="kp-l kp-m" display="none" href="#kp-m-${classic}"/></svg>`
  )
}

function makeIcon(name: PixelIconName, classic: string): LucideIcon {
  const Icon = ({
    size,
    color,
    className,
    style,
    strokeWidth = 2,
    absoluteStrokeWidth: _absolute,
    title,
    children,
    ...rest
  }: LucideProps) => {
    let classes = className ?? ''
    let loop: string | undefined = LOOPING.has(name) ? 'loop' : undefined
    if (HAS_SPIN.test(classes)) {
      classes = classes.replace(SPIN, ' ') + ' kp-spin'
      loop = loop ?? 'spin'
    }
    const filled = FILL.test(classes) && Boolean(FILLED[name])
    const box = boxOf(size, classes)
    const { grid } = box ? fitOf(box) : { grid: GRID }
    const [stays, moving] = pathsFor(name, filled, grid)
    const labelled = Boolean(rest['aria-label'] || rest['aria-labelledby'] || title)
    const sized = size ?? 24
    const merged: CSSProperties | undefined = color ? { ...style, color } : style
    return (
      <svg
        xmlns="http://www.w3.org/2000/svg"
        viewBox="0 0 24 24"
        width={sized}
        height={sized}
        fill="none"
        stroke="currentColor"
        strokeWidth={strokeWidth}
        strokeLinecap="square"
        strokeLinejoin="miter"
        aria-hidden={labelled ? undefined : true}
        role={labelled ? 'img' : undefined}
        focusable="false"
        {...rest}
        className={`kp-icon ${classes}`.trim().replace(/\s+/g, ' ')}
        style={merged}
        data-kp={name}
        data-kp-filled={filled ? '' : undefined}
        data-kp-loop={loop}
      >
        {title ? <title>{title}</title> : null}
        {/* suppressHydrationWarning: pixel-icons-motion.tsx fits the picture to the
            device pixels as soon as the icon is in the page, which for streamed
            HTML can be before React hydrates it. The key: a picture that turns
            solid is a new one, so it is fitted again too. */}
        <svg key={filled ? 'on' : 'off'} suppressHydrationWarning className="kp-p" viewBox={pixelViewBox(box, artOffset(name, grid))} data-kp-g={grid} width="24" height="24" fill="currentColor" stroke="none" shapeRendering="crispEdges">
          <path suppressHydrationWarning d={stays} opacity={LOOPING.has(name) ? DIM : undefined} />
          <path suppressHydrationWarning className="kp-m" d={moving} />
        </svg>
        {/* The classic picture, from the sprite pixel-icons-motion.tsx adds in the Classic style. */}
        <use className="kp-l" display="none" href={`#kp-c-${classic}`} />
        <use className="kp-l kp-m" display="none" href={`#kp-m-${classic}`} />
        {children}
      </svg>
    )
  }
  Icon.displayName = name
  return Icon
}

// --- every name the apps use ---------------------------------------------------
// lucide-react's names, old spellings included, so a call site changes only
// its import path. Names that meant the same thing share one picture: Box is
// Package, MoreHorizontal is Ellipsis, Settings2 is SlidersHorizontal and Code2
// is Code.

export const Activity = /*#__PURE__*/ makeIcon('Activity', 'activity')
export const AlertCircle = /*#__PURE__*/ makeIcon('CircleAlert', 'circle-alert')
export const AlertTriangle = /*#__PURE__*/ makeIcon('TriangleAlert', 'triangle-alert')
export const Apple = /*#__PURE__*/ makeIcon('Apple', 'apple')
export const Archive = /*#__PURE__*/ makeIcon('Archive', 'archive')
export const ArrowDown = /*#__PURE__*/ makeIcon('ArrowDown', 'arrow-down')
export const ArrowDownUp = /*#__PURE__*/ makeIcon('ArrowDownUp', 'arrow-down-up')
export const ArrowLeft = /*#__PURE__*/ makeIcon('ArrowLeft', 'arrow-left')
export const ArrowRight = /*#__PURE__*/ makeIcon('ArrowRight', 'arrow-right')
export const ArrowUp = /*#__PURE__*/ makeIcon('ArrowUp', 'arrow-up')
export const ArrowUpFromLine = /*#__PURE__*/ makeIcon('ArrowUpFromLine', 'arrow-up-from-line')
export const ArrowUpRight = /*#__PURE__*/ makeIcon('ArrowUpRight', 'arrow-up-right')
export const ArrowUpToLine = /*#__PURE__*/ makeIcon('ArrowUpToLine', 'arrow-up-to-line')
export const AtSign = /*#__PURE__*/ makeIcon('AtSign', 'at-sign')
export const BadgeCheck = /*#__PURE__*/ makeIcon('BadgeCheck', 'badge-check')
export const Ban = /*#__PURE__*/ makeIcon('Ban', 'ban')
export const BarChart3 = /*#__PURE__*/ makeIcon('BarChart', 'chart-column')
export const BatteryCharging = /*#__PURE__*/ makeIcon('BatteryCharging', 'battery-charging')
export const BatteryMedium = /*#__PURE__*/ makeIcon('BatteryMedium', 'battery-medium')
export const Bell = /*#__PURE__*/ makeIcon('Bell', 'bell')
export const BellOff = /*#__PURE__*/ makeIcon('BellOff', 'bell-off')
export const BellRing = /*#__PURE__*/ makeIcon('BellRing', 'bell-ring')
export const Bold = /*#__PURE__*/ makeIcon('Bold', 'bold')
export const BookOpen = /*#__PURE__*/ makeIcon('BookOpen', 'book-open')
export const Bookmark = /*#__PURE__*/ makeIcon('Bookmark', 'bookmark')
export const BookmarkPlus = /*#__PURE__*/ makeIcon('BookmarkPlus', 'bookmark-plus')
export const Bot = /*#__PURE__*/ makeIcon('Bot', 'bot')
export const Box = /*#__PURE__*/ makeIcon('Package', 'package')
export const Boxes = /*#__PURE__*/ makeIcon('Boxes', 'boxes')
export const CalendarClock = /*#__PURE__*/ makeIcon('CalendarClock', 'calendar-clock')
export const Camera = /*#__PURE__*/ makeIcon('Camera', 'camera')
export const ChartColumn = /*#__PURE__*/ makeIcon('BarChart', 'chart-column')
export const Check = /*#__PURE__*/ makeIcon('Check', 'check')
export const CheckCheck = /*#__PURE__*/ makeIcon('CheckCheck', 'check-check')
export const CheckCircle2 = /*#__PURE__*/ makeIcon('CircleCheck', 'circle-check')
export const CheckSquare = /*#__PURE__*/ makeIcon('CheckSquare', 'square-check-big')
export const ChevronDown = /*#__PURE__*/ makeIcon('ChevronDown', 'chevron-down')
export const ChevronLeft = /*#__PURE__*/ makeIcon('ChevronLeft', 'chevron-left')
export const ChevronRight = /*#__PURE__*/ makeIcon('ChevronRight', 'chevron-right')
export const ChevronUp = /*#__PURE__*/ makeIcon('ChevronUp', 'chevron-up')
export const CircleAlert = /*#__PURE__*/ makeIcon('CircleAlert', 'circle-alert')
export const CircleCheck = /*#__PURE__*/ makeIcon('CircleCheck', 'circle-check')
export const CircleDashed = /*#__PURE__*/ makeIcon('CircleDashed', 'circle-dashed')
export const CircleHelp = /*#__PURE__*/ makeIcon('CircleHelp', 'circle-question-mark')
export const CircleX = /*#__PURE__*/ makeIcon('CircleX', 'circle-x')
export const Clock = /*#__PURE__*/ makeIcon('Clock', 'clock')
export const Cloud = /*#__PURE__*/ makeIcon('Cloud', 'cloud')
export const CloudUpload = /*#__PURE__*/ makeIcon('CloudUpload', 'cloud-upload')
export const Code = /*#__PURE__*/ makeIcon('Code', 'code')
export const Code2 = /*#__PURE__*/ makeIcon('Code', 'code')
export const Coffee = /*#__PURE__*/ makeIcon('Coffee', 'coffee')
export const Compass = /*#__PURE__*/ makeIcon('Compass', 'compass')
export const Copy = /*#__PURE__*/ makeIcon('Copy', 'copy')
export const CopyPlus = /*#__PURE__*/ makeIcon('CopyPlus', 'copy-plus')
export const CornerDownRight = /*#__PURE__*/ makeIcon('CornerDownRight', 'corner-down-right')
export const Crown = /*#__PURE__*/ makeIcon('Crown', 'crown')
export const Diamond = /*#__PURE__*/ makeIcon('Diamond', 'diamond')
export const Download = /*#__PURE__*/ makeIcon('Download', 'download')
export const Ellipsis = /*#__PURE__*/ makeIcon('Ellipsis', 'ellipsis')
export const Expand = /*#__PURE__*/ makeIcon('Expand', 'expand')
export const ExternalLink = /*#__PURE__*/ makeIcon('ExternalLink', 'external-link')
export const Eye = /*#__PURE__*/ makeIcon('Eye', 'eye')
export const EyeOff = /*#__PURE__*/ makeIcon('EyeOff', 'eye-off')
export const FileArchive = /*#__PURE__*/ makeIcon('FileArchive', 'file-archive')
export const FileAudio = /*#__PURE__*/ makeIcon('FileAudio', 'file-headphone')
export const FileCode = /*#__PURE__*/ makeIcon('FileCode', 'file-code')
export const FilePlus2 = /*#__PURE__*/ makeIcon('FilePlus', 'file-plus-corner')
export const FileText = /*#__PURE__*/ makeIcon('FileText', 'file-text')
export const FileVideo = /*#__PURE__*/ makeIcon('FileVideo', 'file-play')
export const FileWarning = /*#__PURE__*/ makeIcon('FileWarning', 'file-exclamation-point')
export const Files = /*#__PURE__*/ makeIcon('Files', 'files')
export const Fingerprint = /*#__PURE__*/ makeIcon('Fingerprint', 'fingerprint-pattern')
export const Flag = /*#__PURE__*/ makeIcon('Flag', 'flag')
export const Flame = /*#__PURE__*/ makeIcon('Flame', 'flame')
export const FlaskConical = /*#__PURE__*/ makeIcon('FlaskConical', 'flask-conical')
export const FlipHorizontal2 = /*#__PURE__*/ makeIcon('FlipHorizontal', 'flip-horizontal-2')
export const Flower2 = /*#__PURE__*/ makeIcon('Flower', 'flower-2')
export const Folder = /*#__PURE__*/ makeIcon('Folder', 'folder')
export const FolderArchive = /*#__PURE__*/ makeIcon('FolderArchive', 'folder-archive')
export const FolderHeart = /*#__PURE__*/ makeIcon('FolderHeart', 'folder-heart')
export const FolderInput = /*#__PURE__*/ makeIcon('FolderInput', 'folder-input')
export const FolderOpen = /*#__PURE__*/ makeIcon('FolderOpen', 'folder-open')
export const FolderPlus = /*#__PURE__*/ makeIcon('FolderPlus', 'folder-plus')
export const FolderSearch = /*#__PURE__*/ makeIcon('FolderSearch', 'folder-search')
export const Gamepad2 = /*#__PURE__*/ makeIcon('Gamepad', 'gamepad-2')
export const Gauge = /*#__PURE__*/ makeIcon('Gauge', 'gauge')
export const Ghost = /*#__PURE__*/ makeIcon('Ghost', 'ghost')
export const Gift = /*#__PURE__*/ makeIcon('Gift', 'gift')
export const GitBranch = /*#__PURE__*/ makeIcon('GitBranch', 'git-branch')
export const GitCommit = /*#__PURE__*/ makeIcon('GitCommit', 'git-commit-horizontal')
export const GitFork = /*#__PURE__*/ makeIcon('GitFork', 'git-fork')
export const Glasses = /*#__PURE__*/ makeIcon('Glasses', 'glasses')
export const Globe = /*#__PURE__*/ makeIcon('Globe', 'globe')
export const GripVertical = /*#__PURE__*/ makeIcon('GripVertical', 'grip-vertical')
export const Hammer = /*#__PURE__*/ makeIcon('Hammer', 'hammer')
export const HandCoins = /*#__PURE__*/ makeIcon('HandCoins', 'hand-coins')
export const HardDrive = /*#__PURE__*/ makeIcon('HardDrive', 'hard-drive')
export const Heading2 = /*#__PURE__*/ makeIcon('Heading', 'heading-2')
export const HeadphoneOff = /*#__PURE__*/ makeIcon('HeadphoneOff', 'headphone-off')
export const Headphones = /*#__PURE__*/ makeIcon('Headphones', 'headphones')
export const Heart = /*#__PURE__*/ makeIcon('Heart', 'heart')
export const HeartHandshake = /*#__PURE__*/ makeIcon('HeartHandshake', 'heart-handshake')
export const HelpCircle = /*#__PURE__*/ makeIcon('CircleHelp', 'circle-question-mark')
export const History = /*#__PURE__*/ makeIcon('History', 'rotate-ccw-clock')
export const Home = /*#__PURE__*/ makeIcon('House', 'house')
export const Hourglass = /*#__PURE__*/ makeIcon('Hourglass', 'hourglass')
export const House = /*#__PURE__*/ makeIcon('House', 'house')
export const Image = /*#__PURE__*/ makeIcon('Image', 'image')
export const ImageIcon = /*#__PURE__*/ makeIcon('Image', 'image')
export const ImageOff = /*#__PURE__*/ makeIcon('ImageOff', 'image-off')
export const ImagePlay = /*#__PURE__*/ makeIcon('ImagePlay', 'image-play')
export const ImagePlus = /*#__PURE__*/ makeIcon('ImagePlus', 'image-plus')
export const Images = /*#__PURE__*/ makeIcon('Images', 'images')
export const Inbox = /*#__PURE__*/ makeIcon('Inbox', 'inbox')
export const Info = /*#__PURE__*/ makeIcon('Info', 'info')
export const Italic = /*#__PURE__*/ makeIcon('Italic', 'italic')
export const Key = /*#__PURE__*/ makeIcon('Key', 'key')
export const KeyRound = /*#__PURE__*/ makeIcon('KeyRound', 'key-round')
export const Laptop = /*#__PURE__*/ makeIcon('Laptop', 'laptop')
export const Layers = /*#__PURE__*/ makeIcon('Layers', 'layers')
export const LayoutDashboard = /*#__PURE__*/ makeIcon('LayoutDashboard', 'layout-dashboard')
export const LayoutGrid = /*#__PURE__*/ makeIcon('LayoutGrid', 'layout-grid')
export const LayoutPanelTop = /*#__PURE__*/ makeIcon('LayoutPanelTop', 'layout-panel-top')
export const Library = /*#__PURE__*/ makeIcon('Library', 'library')
export const LifeBuoy = /*#__PURE__*/ makeIcon('LifeBuoy', 'life-buoy')
export const Link2 = /*#__PURE__*/ makeIcon('Link', 'link-2')
export const List = /*#__PURE__*/ makeIcon('List', 'list')
export const ListChecks = /*#__PURE__*/ makeIcon('ListChecks', 'list-checks')
export const ListOrdered = /*#__PURE__*/ makeIcon('ListOrdered', 'list-ordered')
export const Loader2 = /*#__PURE__*/ makeIcon('Loader', 'loader-circle')
export const Lock = /*#__PURE__*/ makeIcon('Lock', 'lock')
export const LockOpen = /*#__PURE__*/ makeIcon('LockOpen', 'lock-open')
export const LogIn = /*#__PURE__*/ makeIcon('LogIn', 'log-in')
export const LogOut = /*#__PURE__*/ makeIcon('LogOut', 'log-out')
export const Mail = /*#__PURE__*/ makeIcon('Mail', 'mail')
export const Map = /*#__PURE__*/ makeIcon('Map', 'map')
export const MapPin = /*#__PURE__*/ makeIcon('MapPin', 'map-pin')
export const Maximize2 = /*#__PURE__*/ makeIcon('Maximize', 'maximize-2')
export const Megaphone = /*#__PURE__*/ makeIcon('Megaphone', 'megaphone')
export const Menu = /*#__PURE__*/ makeIcon('Menu', 'menu')
export const MessageCircle = /*#__PURE__*/ makeIcon('MessageCircle', 'message-circle')
export const MessageCircleQuestion = /*#__PURE__*/ makeIcon('MessageCircleQuestion', 'message-circle-question-mark')
export const MessageSquare = /*#__PURE__*/ makeIcon('MessageSquare', 'message-square')
export const MessageSquarePlus = /*#__PURE__*/ makeIcon('MessageSquarePlus', 'message-square-plus')
export const MessagesSquare = /*#__PURE__*/ makeIcon('MessagesSquare', 'messages-square')
export const Mic = /*#__PURE__*/ makeIcon('Mic', 'mic')
export const MicOff = /*#__PURE__*/ makeIcon('MicOff', 'mic-off')
export const Minus = /*#__PURE__*/ makeIcon('Minus', 'minus')
export const Monitor = /*#__PURE__*/ makeIcon('Monitor', 'monitor')
export const MonitorCheck = /*#__PURE__*/ makeIcon('MonitorCheck', 'monitor-check')
export const MonitorCog = /*#__PURE__*/ makeIcon('MonitorCog', 'monitor-cog')
export const MonitorDot = /*#__PURE__*/ makeIcon('MonitorDot', 'monitor-dot')
export const MonitorDown = /*#__PURE__*/ makeIcon('MonitorDown', 'monitor-down')
export const MonitorOff = /*#__PURE__*/ makeIcon('MonitorOff', 'monitor-off')
export const MonitorSmartphone = /*#__PURE__*/ makeIcon('MonitorSmartphone', 'monitor-smartphone')
export const Moon = /*#__PURE__*/ makeIcon('Moon', 'moon')
export const MoreHorizontal = /*#__PURE__*/ makeIcon('Ellipsis', 'ellipsis')
export const Music = /*#__PURE__*/ makeIcon('Music', 'music')
export const Network = /*#__PURE__*/ makeIcon('Network', 'network')
export const Newspaper = /*#__PURE__*/ makeIcon('Newspaper', 'newspaper')
export const NotebookPen = /*#__PURE__*/ makeIcon('NotebookPen', 'notebook-pen')
export const Package = /*#__PURE__*/ makeIcon('Package', 'package')
export const PackageCheck = /*#__PURE__*/ makeIcon('PackageCheck', 'package-check')
export const PackageOpen = /*#__PURE__*/ makeIcon('PackageOpen', 'package-open')
export const PackagePlus = /*#__PURE__*/ makeIcon('PackagePlus', 'package-plus')
export const PackageSearch = /*#__PURE__*/ makeIcon('PackageSearch', 'package-search')
export const Palette = /*#__PURE__*/ makeIcon('Palette', 'palette')
export const Paperclip = /*#__PURE__*/ makeIcon('Paperclip', 'paperclip')
export const Pause = /*#__PURE__*/ makeIcon('Pause', 'pause')
export const PauseCircle = /*#__PURE__*/ makeIcon('PauseCircle', 'circle-pause')
export const PawPrint = /*#__PURE__*/ makeIcon('PawPrint', 'paw-print')
export const PenLine = /*#__PURE__*/ makeIcon('PenLine', 'pen-line')
export const Pencil = /*#__PURE__*/ makeIcon('Pencil', 'pencil')
export const Phone = /*#__PURE__*/ makeIcon('Phone', 'phone')
export const PhoneMissed = /*#__PURE__*/ makeIcon('PhoneMissed', 'phone-missed')
export const PhoneOff = /*#__PURE__*/ makeIcon('PhoneOff', 'phone-off')
export const Pickaxe = /*#__PURE__*/ makeIcon('Pickaxe', 'pickaxe')
export const Pin = /*#__PURE__*/ makeIcon('Pin', 'pin')
export const PinOff = /*#__PURE__*/ makeIcon('PinOff', 'pin-off')
export const Play = /*#__PURE__*/ makeIcon('Play', 'play')
export const Plus = /*#__PURE__*/ makeIcon('Plus', 'plus')
export const PlusCircle = /*#__PURE__*/ makeIcon('PlusCircle', 'circle-plus')
export const Power = /*#__PURE__*/ makeIcon('Power', 'power')
export const Puzzle = /*#__PURE__*/ makeIcon('Puzzle', 'puzzle')
export const QrCode = /*#__PURE__*/ makeIcon('QrCode', 'qr-code')
export const Quote = /*#__PURE__*/ makeIcon('Quote', 'quote')
export const Radio = /*#__PURE__*/ makeIcon('Radio', 'radio')
export const RefreshCw = /*#__PURE__*/ makeIcon('RefreshCw', 'refresh-cw')
export const Repeat = /*#__PURE__*/ makeIcon('Repeat', 'repeat')
export const Reply = /*#__PURE__*/ makeIcon('Reply', 'reply')
export const Rocket = /*#__PURE__*/ makeIcon('Rocket', 'rocket')
export const RotateCcw = /*#__PURE__*/ makeIcon('RotateCcw', 'rotate-ccw')
export const RotateCw = /*#__PURE__*/ makeIcon('RotateCw', 'rotate-cw')
export const Save = /*#__PURE__*/ makeIcon('Save', 'save')
export const Scale = /*#__PURE__*/ makeIcon('Scale', 'scale')
export const ScanLine = /*#__PURE__*/ makeIcon('ScanLine', 'scan-line')
export const ScanSearch = /*#__PURE__*/ makeIcon('ScanSearch', 'scan-search')
export const ScrollText = /*#__PURE__*/ makeIcon('ScrollText', 'scroll-text')
export const Search = /*#__PURE__*/ makeIcon('Search', 'search')
export const Send = /*#__PURE__*/ makeIcon('Send', 'send')
export const Server = /*#__PURE__*/ makeIcon('Server', 'server')
export const Settings = /*#__PURE__*/ makeIcon('Settings', 'settings')
export const Settings2 = /*#__PURE__*/ makeIcon('SlidersHorizontal', 'sliders-horizontal')
export const Share2 = /*#__PURE__*/ makeIcon('Share', 'share-2')
export const Shield = /*#__PURE__*/ makeIcon('Shield', 'shield')
export const ShieldAlert = /*#__PURE__*/ makeIcon('ShieldAlert', 'shield-alert')
export const ShieldCheck = /*#__PURE__*/ makeIcon('ShieldCheck', 'shield-check')
export const ShieldBan = /*#__PURE__*/ makeIcon('ShieldBan', 'shield-ban')
export const ShieldOff = /*#__PURE__*/ makeIcon('ShieldOff', 'shield-off')
export const ShoppingBag = /*#__PURE__*/ makeIcon('ShoppingBag', 'shopping-bag')
export const Shrink = /*#__PURE__*/ makeIcon('Shrink', 'shrink')
export const Signpost = /*#__PURE__*/ makeIcon('Signpost', 'signpost')
export const SkipForward = /*#__PURE__*/ makeIcon('SkipForward', 'skip-forward')
export const Skull = /*#__PURE__*/ makeIcon('Skull', 'skull')
export const SlidersHorizontal = /*#__PURE__*/ makeIcon('SlidersHorizontal', 'sliders-horizontal')
export const Smartphone = /*#__PURE__*/ makeIcon('Smartphone', 'smartphone')
export const Smile = /*#__PURE__*/ makeIcon('Smile', 'face-slightly-smiling')
export const SmilePlus = /*#__PURE__*/ makeIcon('SmilePlus', 'face-slightly-smiling-plus')
export const Snowflake = /*#__PURE__*/ makeIcon('Snowflake', 'snowflake')
export const Sparkles = /*#__PURE__*/ makeIcon('Sparkles', 'sparkles')
export const Square = /*#__PURE__*/ makeIcon('Square', 'square')
export const Star = /*#__PURE__*/ makeIcon('Star', 'star')
export const Store = /*#__PURE__*/ makeIcon('Store', 'store')
export const Strikethrough = /*#__PURE__*/ makeIcon('Strikethrough', 'strikethrough')
export const Sun = /*#__PURE__*/ makeIcon('Sun', 'sun')
export const TabletSmartphone = /*#__PURE__*/ makeIcon('TabletSmartphone', 'tablet-smartphone')
export const Tag = /*#__PURE__*/ makeIcon('Tag', 'tag')
export const Terminal = /*#__PURE__*/ makeIcon('Terminal', 'terminal')
export const Timer = /*#__PURE__*/ makeIcon('Timer', 'timer')
export const ToggleRight = /*#__PURE__*/ makeIcon('ToggleRight', 'toggle-right')
export const Trash2 = /*#__PURE__*/ makeIcon('Trash', 'trash-2')
export const TrendingUp = /*#__PURE__*/ makeIcon('TrendingUp', 'trending-up')
export const Triangle = /*#__PURE__*/ makeIcon('Triangle', 'triangle')
export const TriangleAlert = /*#__PURE__*/ makeIcon('TriangleAlert', 'triangle-alert')
export const Trophy = /*#__PURE__*/ makeIcon('Trophy', 'trophy')
export const Truck = /*#__PURE__*/ makeIcon('Truck', 'truck')
export const Type = /*#__PURE__*/ makeIcon('Type', 'type')
export const Undo2 = /*#__PURE__*/ makeIcon('Undo', 'undo-2')
export const Unlink = /*#__PURE__*/ makeIcon('Unlink', 'unlink')
export const Upload = /*#__PURE__*/ makeIcon('Upload', 'upload')
export const User = /*#__PURE__*/ makeIcon('User', 'user')
export const UserCheck = /*#__PURE__*/ makeIcon('UserCheck', 'user-check')
export const UserMinus = /*#__PURE__*/ makeIcon('UserMinus', 'user-minus')
export const UserPlus = /*#__PURE__*/ makeIcon('UserPlus', 'user-plus')
export const UserRound = /*#__PURE__*/ makeIcon('UserRound', 'user-round')
export const Users = /*#__PURE__*/ makeIcon('Users', 'users')
export const Vibrate = /*#__PURE__*/ makeIcon('Vibrate', 'vibrate')
export const Volume2 = /*#__PURE__*/ makeIcon('Volume', 'volume-2')
export const VolumeX = /*#__PURE__*/ makeIcon('VolumeX', 'volume-x')
export const Vote = /*#__PURE__*/ makeIcon('Vote', 'vote')
export const Wallet = /*#__PURE__*/ makeIcon('Wallet', 'wallet')
export const Wand2 = /*#__PURE__*/ makeIcon('Wand', 'wand-sparkles')
export const WifiOff = /*#__PURE__*/ makeIcon('WifiOff', 'wifi-off')
export const Wine = /*#__PURE__*/ makeIcon('Wine', 'wine')
export const Wrench = /*#__PURE__*/ makeIcon('Wrench', 'wrench')
export const X = /*#__PURE__*/ makeIcon('X', 'x')
export const XCircle = /*#__PURE__*/ makeIcon('CircleX', 'circle-x')
export const Zap = /*#__PURE__*/ makeIcon('Zap', 'zap')
