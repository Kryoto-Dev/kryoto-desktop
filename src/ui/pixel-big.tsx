/**
 * The big drawings `<PixelSplash>` shows for the icons people meet at that
 * size: a monitor, a phone, the two together, a QR code, a controller, a folder
 * being searched, a hard drive, sparkles, a check and a cross. An icon is 14
 * cells across, which is nothing to look at when it is blown up, so these are
 * pictures of their own on a grid of 48: clean outlines, a few flat shades of
 * the text's colour, light from the upper left, one or two details each.
 *
 * Show them at a multiple of 48 pixels (`size-24` is 96). A screen stays dark
 * on a light page: `glass` paints it with the shades turned round.
 *
 * THE SAME FILE LIVES IN EVERY KRYOTO FRONTEND; see `pixel-icons.tsx`.
 */

export const BIG = 48

/** 0 is nothing, 1 the faintest shade, 5 the full colour; a cell of glass is ten more. */
type Pen = {
  rect: (x: number, y: number, w: number, h: number, shade: number) => void
  glass: (x: number, y: number, w: number, h: number, shade: number) => void
  /** A box without its four corner cells. */
  box: (x: number, y: number, w: number, h: number, shade: number) => void
  /** Every cell whose middle is within `r` of (cx, cy). */
  disc: (cx: number, cy: number, r: number, shade: number) => void
  /** A thick line from cell to cell. */
  line: (x0: number, y0: number, x1: number, y1: number, thick: number, shade: number) => void
}

/** The solid cells of the K// mark, 29 by 6, read off the traced mark (lib/kryo-motion/mark.ts; the test compares them). */
export const BIG_MARK = [
  '###....###.........###....###',
  '###...###........###.....###.',
  '########........###....###...',
  '###...###.....####....###....',
  '###....###...###....###......',
  '...........####....###.......',
]
/** Each of its rows is about two and a half cells high. */
const MARK_ROWS = [3, 3, 2, 3, 3, 2]

const drawMark = (p: Pen, x: number, y: number) => {
  let top = y
  BIG_MARK.forEach((row, r) => {
    ;[...row].forEach((on, i) => { if (on === '#') p.glass(x + i, top, 1, MARK_ROWS[r]!, 5) })
    top += MARK_ROWS[r]!
  })
}
/** A game's cover on a screen: a moon over two hills. */
const FAR = [6, 5, 4, 3, 3, 4, 5, 6, 7, 7, 6, 6, 5, 5, 6]
const NEAR = [11, 10, 10, 9, 9, 8, 8, 8, 7, 7, 8, 8, 9, 10, 10]
const drawCover = (p: Pen, x: number, y: number, w: number, h: number) => {
  p.glass(x, y, w, h, 2)
  if (w > 12) {
    p.glass(x + w - 7, y + 2, 3, 5, 5)
    p.glass(x + w - 8, y + 3, 5, 3, 5)
  } else p.glass(x + w - 4, y + 1, 2, 2, 5)
  const low = 14 - h + 3
  for (let i = 0; i < w; i++) {
    const at = Math.floor((i * FAR.length) / w)
    const far = y + Math.max(2, FAR[at]! + 5 - low)
    const near = y + Math.max(3, NEAR[at]! + 5 - low)
    p.glass(x + i, far, 1, y + h - far, 3)
    p.glass(x + i, near, 1, y + h - near, 4)
  }
}
const drawStand = (p: Pen) => {
  p.rect(19, 35, 10, 1, 1)
  p.rect(19, 36, 10, 4, 2)
  p.rect(19, 36, 2, 4, 3)
  p.box(12, 40, 24, 3, 3)
  p.rect(13, 40, 22, 1, 5)
}
const drawMonitor = (p: Pen) => {
  p.box(2, 4, 44, 31, 3)
  p.rect(3, 4, 42, 1, 5)
  p.rect(2, 5, 1, 28, 4)
  p.rect(2, 30, 44, 1, 4)
  p.glass(4, 6, 40, 24, 0)
  p.glass(5, 7, 39, 23, 1)
  p.rect(23, 32, 2, 1, 0)
  p.rect(41, 32, 2, 1, 5)
  drawStand(p)
}
const drawPhone = (p: Pen, x: number, y: number, w: number, h: number) => {
  p.rect(x + w, y + 11, 1, 5, 3)
  p.rect(x + w, y + 18, 1, 3, 3)
  p.box(x, y, w, h, 3)
  p.rect(x + 1, y, w - 2, 1, 5)
  p.rect(x, y + 1, 1, h - 2, 4)
  p.glass(x + 2, y + 2, w - 4, h - 4, 1)
  for (const cx of [x + 2, x + w - 3]) for (const cy of [y + 2, y + h - 3]) p.rect(cx, cy, 1, 1, 3)
}

/** The rows of a controller's left half: how far each reaches from the middle, and where a grip starts. */
const PAD_OUT = [14, 17, 19, 20, 20, 21, 21, 22, 22, 22, 23, 23, 23, 23, 23, 23, 23, 23, 23, 23, 22, 22, 21, 20, 18]
const PAD_IN = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 10, 11, 12, 12, 13, 13, 14, 15, 16]

/** A code's three corner squares, and modules between them that stay the same every time. */
const codeOn = (x: number, y: number) => {
  for (const [cx, cy] of [[0, 0], [14, 0], [0, 14]] as const) {
    const dx = x - cx
    const dy = y - cy
    if (dx >= -1 && dx <= 7 && dy >= -1 && dy <= 7) {
      const ring = Math.max(Math.abs(dx - 3), Math.abs(dy - 3))
      return ring === 3 || ring <= 1
    }
  }
  if (x === 6 || y === 6) return (x + y) % 2 === 0
  const n = (x * 73 + y * 151 + x * y * 37 + (x ^ y) * 11) % 17
  return n < 8
}

const ART = {
  Monitor: (p) => {
    drawMonitor(p)
    drawMark(p, 10, 11)
  },
  Smartphone: (p) => {
    drawPhone(p, 12, 2, 23, 44)
    p.glass(20, 6, 7, 1, 3)
    drawCover(p, 16, 9, 15, 17)
    p.glass(16, 28, 11, 2, 5)
    p.glass(16, 32, 7, 1, 3)
    for (let i = 0; i < 5; i++) p.glass(16 + i * 3, 36, 2, 2, i < 3 ? 5 : 2)
    p.glass(20, 41, 7, 1, 4)
  },
  /** The PC's library, and the same game on the phone in front of it. */
  MonitorSmartphone: (p) => {
    drawMonitor(p)
    p.glass(7, 9, 9, 2, 5)
    for (const y of [13, 22])
      for (const x of [7, 16, 25]) {
        p.glass(x, y, 7, 7, x === 16 && y === 13 ? 5 : 2)
        p.glass(x, y + 5, 7, 2, 3)
      }
    drawCover(p, 7, 13, 7, 7)
    p.rect(28, 15, 20, 33, 0)
    drawPhone(p, 30, 16, 16, 31)
    p.glass(36, 19, 4, 1, 3)
    drawCover(p, 33, 21, 10, 12)
    p.glass(33, 35, 8, 1, 5)
    p.glass(33, 37, 5, 1, 3)
    p.glass(33, 40, 10, 3, 5)
  },
  /** A code in the corners of a camera's view. */
  QrCode: (p) => {
    for (const x of [0, 40]) for (const y of [0, 46]) p.rect(x, y, 8, 2, 3)
    for (const x of [0, 46]) for (const y of [0, 40]) p.rect(x, y, 2, 8, 3)
    for (let y = 0; y < 21; y++) for (let x = 0; x < 21; x++) if (codeOn(x, y)) p.rect(3 + x * 2, 3 + y * 2, 2, 2, 5)
    for (const [x, y] of [[7, 7], [35, 7], [7, 35]] as const) p.rect(x, y, 6, 6, 4)
  },
  Gamepad: (p) => {
    // The shoulder buttons behind, then the body, lit along its top.
    for (const x of [8, 30]) {
      p.box(x, 9, 10, 5, 2)
      p.rect(x + 1, 9, 8, 1, 4)
    }
    PAD_OUT.forEach((out, i) => {
      const y = 12 + i
      const gap = PAD_IN[i]!
      const shade = i === 0 ? 5 : i === PAD_OUT.length - 1 ? 2 : 3
      p.rect(24 - out, y, out - gap, 1, shade)
      p.rect(24 + gap, y, out - gap, 1, shade)
      if (i > 0) {
        p.rect(24 - out, y, 1, 1, 4)
        p.rect(24 + out - 1, y, 1, 1, 2)
      }
    })
    p.rect(15, 26, 18, 1, 2)
    // The arrows, the four buttons, the two sticks, the K button.
    p.rect(9, 17, 8, 2, 5)
    p.rect(12, 14, 2, 8, 5)
    for (const [x, y] of [[34, 14], [31, 17], [37, 17], [34, 20]] as const) p.rect(x, y, 2, 2, 5)
    for (const x of [18, 30]) {
      p.disc(x, 22, 3.6, 1)
      p.disc(x, 22, 2.4, 4)
      p.rect(x - 1, 20, 2, 1, 5)
    }
    p.rect(22, 15, 4, 3, 1)
    p.rect(23, 16, 2, 1, 5)
  },
  FolderSearch: (p) => {
    p.box(2, 7, 17, 8, 2)
    p.rect(3, 7, 15, 1, 4)
    p.box(2, 11, 40, 27, 2)
    // Two game cases looking out of it.
    p.rect(8, 9, 12, 8, 4)
    p.rect(8, 9, 2, 8, 5)
    p.rect(12, 11, 6, 1, 1)
    p.rect(22, 11, 12, 6, 3)
    p.rect(22, 11, 2, 6, 4)
    p.box(2, 16, 42, 24, 3)
    p.rect(3, 16, 40, 1, 5)
    p.rect(2, 17, 1, 22, 4)
    p.rect(3, 39, 40, 1, 2)
    p.rect(6, 34, 9, 2, 2)
    // The glass, with an edge of nothing round it so it stands clear of the folder.
    p.disc(31, 29, 11.2, 0)
    p.line(38, 36, 45, 43, 6, 0)
    p.line(38, 36, 44, 42, 3, 4)
    p.disc(31, 29, 9.8, 5)
    p.disc(31, 29, 7.4, 1)
    p.rect(26, 26, 1, 4, 4)
    p.rect(27, 24, 1, 2, 4)
    p.rect(28, 23, 3, 1, 4)
  },
  /** A drive with its lid off: the disk, and the arm that reads it. */
  HardDrive: (p) => {
    p.box(6, 1, 36, 46, 3)
    p.rect(7, 1, 34, 1, 5)
    p.rect(6, 2, 1, 44, 4)
    p.rect(41, 2, 1, 44, 2)
    p.rect(7, 46, 34, 1, 2)
    p.box(8, 3, 32, 42, 1)
    for (const x of [9, 37]) for (const y of [4, 42]) p.rect(x, y, 2, 2, 4)
    p.disc(24, 19, 14.6, 4)
    p.disc(24, 19, 13.5, 3)
    p.disc(24, 19, 9.6, 2)
    p.disc(24, 19, 8.6, 3)
    // Light lying on it, towards the upper left.
    p.line(15, 11, 19, 15, 2, 4)
    p.line(17, 9, 21, 13, 1, 4)
    p.disc(24, 19, 5, 1)
    p.disc(24, 19, 4, 5)
    p.disc(24, 19, 1.6, 2)
    p.line(34, 37, 29, 23, 5, 1)
    p.line(34, 37, 29, 23, 3, 5)
    p.disc(34, 38, 5, 1)
    p.disc(34, 38, 4, 4)
    p.disc(34, 38, 1.6, 1)
    p.rect(12, 38, 12, 4, 3)
    p.rect(13, 39, 6, 1, 5)
    p.rect(13, 40, 4, 1, 1)
  },
  Sparkles: (p) => {
    const star = (cx: number, cy: number, r: number) => {
      for (let y = -r; y <= r; y++)
        for (let x = -r; x <= r; x++) {
          // Four points: the edge bends in towards the middle.
          const far = Math.sqrt(Math.abs(x) / r) + Math.sqrt(Math.abs(y) / r)
          if (far > 1.06) continue
          const lit = x + y < 0
          const upright = Math.abs(y) > Math.abs(x)
          p.rect(cx + x, cy + y, 1, 1, x === 0 || y === 0 ? 5 : lit ? (upright ? 5 : 4) : upright ? 3 : 2)
        }
    }
    star(20, 26, 19)
    star(39, 9, 8)
    star(40, 40, 6)
  },
  Check: (p) => {
    drawBadge(p)
    p.line(14, 26, 21, 33, 5, 1)
    p.line(21, 33, 34, 18, 5, 1)
    p.line(14, 24, 21, 31, 5, 5)
    p.line(21, 31, 34, 16, 5, 5)
  },
  X: (p) => {
    drawBadge(p)
    p.line(16, 18, 32, 34, 5, 1)
    p.line(32, 18, 16, 34, 5, 1)
    p.line(16, 16, 32, 32, 5, 5)
    p.line(32, 16, 16, 32, 5, 5)
  },
} satisfies Record<string, (p: Pen) => void>

/** A round plate with a lit rim. */
function drawBadge(p: Pen) {
  p.disc(24, 24, 22.4, 3)
  p.disc(23, 23, 21.2, 5)
  p.disc(24, 24, 20.4, 2)
}

export type BigName = keyof typeof ART
export const hasBig = (name: string): name is BigName => Object.hasOwn(ART, name)
export const BIG_NAMES = Object.keys(ART) as BigName[]

/** A drawing as its cells, row by row. */
export function bigCells(name: BigName): number[][] {
  const grid = Array.from({ length: BIG }, () => Array<number>(BIG).fill(0))
  const set = (x: number, y: number, v: number) => {
    const row = grid[y]
    if (row && x >= 0 && x < BIG) row[x] = v
  }
  const rect: Pen['rect'] = (x, y, w, h, v) => {
    for (let j = y; j < y + h; j++) for (let i = x; i < x + w; i++) set(i, j, v)
  }
  const pen: Pen = {
    rect,
    glass: (x, y, w, h, v) => rect(x, y, w, h, v + 10),
    box: (x, y, w, h, v) => {
      rect(x + 1, y, w - 2, h, v)
      rect(x, y + 1, w, h - 2, v)
    },
    disc: (cx, cy, r, v) => {
      for (let y = 0; y < BIG; y++) for (let x = 0; x < BIG; x++) if (Math.hypot(x + 0.5 - cx, y + 0.5 - cy) <= r) set(x, y, v)
    },
    line: (x0, y0, x1, y1, thick, v) => {
      const steps = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0), 1)
      const back = thick >> 1
      for (let i = 0; i <= steps; i++) rect(Math.round(x0 + ((x1 - x0) * i) / steps) - back, Math.round(y0 + ((y1 - y0) * i) / steps) - back, thick, thick, v)
    },
  }
  ART[name](pen)
  return grid
}

/** How many rows rise together. */
const BAND = 2
export type BigBand = { shade: number; d: string }[]
const drawn = new Map<BigName, BigBand[]>()

/** A drawing as paths: one for each shade in each pair of rows, top to bottom. */
export function bigBands(name: BigName): BigBand[] {
  let bands = drawn.get(name)
  if (bands) return bands
  const grid = bigCells(name)
  bands = []
  for (let top = 0; top < BIG; top += BAND) {
    const paths = new Map<number, string>()
    for (let y = top; y < top + BAND; y++) {
      const row = grid[y]!
      for (let x = 0; x < BIG; ) {
        const shade = row[x]!
        let end = x + 1
        while (end < BIG && row[end] === shade) end++
        if (shade) paths.set(shade, `${paths.get(shade) ?? ''}M${x} ${y}h${end - x}v1h-${end - x}z`)
        x = end
      }
    }
    bands.push([...paths].map(([shade, d]) => ({ shade, d })))
  }
  drawn.set(name, bands)
  return bands
}

/** Strength of each shade, and of glass on a dark and on a light page. */
const INK = [0, 0.13, 0.3, 0.52, 0.76, 1]
const LIT = [1, 0.86, 0.7, 0.5, 0.27, 0]
const inkRules = (scope: string, from: number, inks: readonly number[]) => inks.map((o, i) => `${scope}.kb-${from + i} { opacity: ${o} }`).join('\n')

export const PIXEL_BIG_CSS = `
svg.kp-splash > g { animation: kb-rise .3s cubic-bezier(.2,.7,.3,1) backwards; animation-delay: calc(var(--kp-row) * 16ms) }
@keyframes kb-rise { from { opacity: 0; transform: translateY(3px) } }
${inkRules('', 0, INK)}
${inkRules('', 10, INK)}
${inkRules('html:not(.dark) :where(svg:not(.kryo-night *)) ', 10, LIT)}
[data-motion="reduced"] svg.kp-splash > g { animation: none !important }
@media (prefers-reduced-motion: reduce) {
  svg.kp-splash > g:not([data-motion="full"] *) { animation: none !important }
}
`
