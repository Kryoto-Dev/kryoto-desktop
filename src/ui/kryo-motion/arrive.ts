import { clamp, rand, smooth, type Ctx, type Ink } from './engine'

/**
 * A picture that is still on its way. What has not arrived is the picture
 * itself in large plain blocks, without its colour; along the line where it
 * is arriving the blocks break into smaller ones and take their colour, and
 * behind the line stands the real picture. The line crosses on the K//'s own
 * diagonal, and while something is coming a soft light passes over the blocks.
 *
 * Drawn from numbers alone: the same progress and time give the same frame.
 */

/** Blocks across a picture, and how many of the smallest cells make one block's side. */
const ACROSS = 18
const FINE = 4

export type ArriveGrid = { cols: number; rows: number }
/** The picture's own colours, one per smallest cell (`cols * FINE` by `rows * FINE`, four bytes each); null draws neutral blocks. */
export type ArriveCells = Uint8ClampedArray | null

export function arriveGrid(w: number, h: number): ArriveGrid {
  const cols = clamp(Math.round(w / 12), 6, ACROSS)
  return { cols, rows: Math.max(2, Math.round((h / w) * cols)) }
}

/** The smallest cells of a picture cropped to the box, as `object-fit: cover` crops it. Null when the picture may not be read. */
export function sampleArrive(image: CanvasImageSource, iw: number, ih: number, { cols, rows }: ArriveGrid, aspect: number): ArriveCells {
  if (typeof document === 'undefined' || !iw || !ih) return null
  try {
    const probe = document.createElement('canvas')
    probe.width = cols * FINE
    probe.height = rows * FINE
    const p = probe.getContext('2d', { willReadFrequently: true })
    if (!p) return null
    const [cw, ch] = iw / ih > aspect ? [ih * aspect, ih] : [iw, iw / aspect]
    p.imageSmoothingQuality = 'high'
    p.drawImage(image, (iw - cw) / 2, (ih - ch) / 2, cw, ch, 0, 0, probe.width, probe.height)
    return p.getImageData(0, 0, probe.width, probe.height).data
  } catch {
    return null
  }
}

type Rgb = [number, number, number]
const parsed = new Map<string, Rgb>()
/** Any CSS colour as numbers, through a one-pixel canvas. */
function rgbOf(css: string): Rgb {
  let hit = parsed.get(css)
  if (!hit) {
    const c = document.createElement('canvas')
    c.width = c.height = 1
    const g = c.getContext('2d', { willReadFrequently: true })
    if (!g) return [128, 128, 128]
    g.fillStyle = css
    g.fillRect(0, 0, 1, 1)
    const d = g.getImageData(0, 0, 1, 1).data
    hit = [d[0]!, d[1]!, d[2]!]
    if (parsed.size > 40) parsed.clear()
    parsed.set(css, hit)
  }
  return hit
}

/** How the line leans: it climbs more than it crosses. */
const ACROSS_W = 0.35
const UP_W = 0.65

/** How far the arrival is past one block at progress `p`: 0 not yet, 1 there. */
export function arrived(col: number, row: number, { cols, rows }: ArriveGrid, p: number): number {
  const at = ((col + 0.5) / cols) * ACROSS_W + ((rows - row - 0.5) / rows) * UP_W
  // The share of the picture that is nearer the start than this block, so half the progress is half the picture.
  const near = (v: number) => (v < ACROSS_W ? (v * v) / (2 * ACROSS_W * UP_W) : (v - ACROSS_W / 2) / UP_W)
  const d = at <= 0.5 ? near(at) : 1 - near(1 - at)
  const soft = 0.2
  return clamp((p * (1 + soft) - d) / soft)
}

/** One slow pass of the light, and the rest before the next. */
export const LIGHT_SECONDS = 3.6

/** Draws what covers the picture; the picture itself is an ordinary image underneath. `t` null: no light. */
export function drawArrive(g: Ctx, W: number, H: number, p: number, t: number | null, grid: ArriveGrid, cells: ArriveCells, ink: Ink) {
  g.clearRect(0, 0, W, H)
  if (p >= 1) return
  const { cols, rows } = grid
  const card = rgbOf(ink.card)
  const lit = rgbOf(ink.ink)
  const stride = cols * FINE
  const light = t === null ? -9 : ((t % LIGHT_SECONDS) / LIGHT_SECONDS) * 2.2 - 0.5
  // Edges on whole numbers, so neighbours meet without a seam.
  const px = (i: number, n: number, size: number) => Math.round((i / n) * size)
  for (let r = 0; r < rows; r++)
    for (let c = 0; c < cols; c++) {
      const k = arrived(c, r, grid, p)
      if (k >= 0.9) continue
      // Whole blocks, then halves, then quarters: the picture comes into focus.
      const parts = k < 0.2 ? 1 : k < 0.55 ? 2 : FINE
      const step = FINE / parts
      const colour = smooth(clamp((k - 0.1) / 0.6))
      const glow = 1 - Math.abs((c / cols) * 0.65 + ((rows - r) / rows) * 0.35 - light) / 0.28
      const lift = glow > 0 ? smooth(glow) * 0.13 * (1 - colour) : 0
      for (let j = 0; j < parts; j++)
        for (let i = 0; i < parts; i++) {
          let red = 0, green = 0, blue = 0
          if (cells) {
            for (let y = 0; y < step; y++)
              for (let x = 0; x < step; x++) {
                const at = ((r * FINE + j * step + y) * stride + c * FINE + i * step + x) * 4
                red += cells[at]!
                green += cells[at + 1]!
                blue += cells[at + 2]!
              }
            const n = step * step
            red /= n
            green /= n
            blue /= n
          }
          // Without a picture to show, blocks a shade apart that say nothing about it.
          const luma = cells ? (red * 0.3 + green * 0.59 + blue * 0.11) / 255 : 0.12 + 0.2 * rand(c * 3.1 + i, r * 2.7 + j)
          const mono = 0.04 + 0.5 * luma + lift
          const mix = (a: number, b: number, own: number) => {
            const plain = a + (b - a) * mono
            return cells ? plain + (own - plain) * colour : plain
          }
          g.fillStyle = `rgb(${mix(card[0], lit[0], red) | 0} ${mix(card[1], lit[1], green) | 0} ${mix(card[2], lit[2], blue) | 0})`
          const x0 = px(c * parts + i, cols * parts, W)
          const y0 = px(r * parts + j, rows * parts, H)
          g.fillRect(x0, y0, px(c * parts + i + 1, cols * parts, W) - x0, px(r * parts + j + 1, rows * parts, H) - y0)
        }
    }
}
