/**
 * Permafrost's frozen cover, for the Downloads list: the game's art locked in
 * cells of ice that give way from the bottom up as the game arrives.
 *
 * This is the setup's own art panel (kryoto-permafrost `crates/setup/src/art.rs`,
 * `Frozen` and `panel`) carried over line for line: the same 6 by 10 cells,
 * the same shades, the same ice tint, the churning melt line and the diagonal
 * shimmer, with the same numbers. Only the drawing surface differs: a 2D
 * canvas over the cover's <img> instead of the setup's pixel buffer, so the
 * thawed part is the real picture underneath. Change the look there first.
 */

/** One character cell, in CSS pixels. The lettering's 3:5 (art.rs CELL_W, CELL_H). */
export const CELL_W = 6
export const CELL_H = 10

/** Permafrost's colours (canvas.rs, and the setup's default accent). */
const ICE_BG = 0x0c0e10
const INK = 0xededed
export const ICE = 0x9fd3ee

type Color = number

function rand(a: number, b: number): number {
  const n = Math.fround(Math.sin(a * 127.1 + b * 311.7 + 7.3) * 43758.547)
  return n - Math.floor(n)
}

/** canvas.rs `mix`, in 1/256 steps like the original. */
function mix(a: Color, b: Color, t: number): Color {
  const k = Math.floor(Math.min(1, Math.max(0, t)) * 256)
  const u = 256 - k
  const rb = (((a & 0xff00ff) * u + (b & 0xff00ff) * k) >>> 8) & 0xff00ff
  const g = (((a & 0x00ff00) * u + (b & 0x00ff00) * k) >>> 8) & 0x00ff00
  return rb | g
}

/** art.rs `Shade`. Plain numbers: Node's type stripping takes no enums. */
const Shade = { Dot: 0, Light: 1, Medium: 2, Dark: 3, Full: 4, Top: 5, Bottom: 6 } as const
type Shade = (typeof Shade)[keyof typeof Shade]

/** Average colour and brightness of each cell of the cover, worked out once. */
export type Frozen = { cols: number; rows: number; color: Uint32Array; luma: Float32Array }

/**
 * The cells for a box `w` by `h` (CSS pixels). `pixels` is the cover drawn at
 * one pixel per cell, centre-cropped like `object-cover` and without
 * smoothing, which is art.rs `sample` at each cell's centre. Without it
 * (no picture, or one that must not be shown) there is only ice.
 */
export function freeze(w: number, h: number, pixels: Uint8ClampedArray | null): Frozen {
  const cols = Math.ceil(w / CELL_W)
  const rows = Math.ceil(h / CELL_H)
  const color = new Uint32Array(cols * rows)
  const luma = new Float32Array(cols * rows)
  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < cols; col++) {
      const at = row * cols + col
      if (pixels) {
        const i = at * 4
        const r = pixels[i]!
        const g = pixels[i + 1]!
        const b = pixels[i + 2]!
        color[at] = (r << 16) | (g << 8) | b
        luma[at] = (r * 0.3 + g * 0.59 + b * 0.11) / 255
      } else {
        // art.rs `empty_cell`.
        const u = (col + 0.5) / cols
        const v = (row + 0.5) / rows
        color[at] = 0x20262c
        luma[at] = 0.05 + 0.1 * rand(u * 41, v * 57)
      }
    }
  }
  return { cols, rows, color, luma }
}

/**
 * Draw the cover at one pixel per cell, as `freeze` wants it. Null when the
 * picture cannot be read back (a host without CORS taints the canvas).
 */
export function cellPixels(image: CanvasImageSource & { naturalWidth: number; naturalHeight: number }, w: number, h: number): Uint8ClampedArray | null {
  const cols = Math.ceil(w / CELL_W)
  const rows = Math.ceil(h / CELL_H)
  const iw = image.naturalWidth
  const ih = image.naturalHeight
  if (!iw || !ih || !cols || !rows) return null
  const aspect = w / h
  const [cw, ch] = iw / ih > aspect ? [ih * aspect, ih] : [iw, iw / aspect]
  try {
    const canvas = document.createElement('canvas')
    canvas.width = cols
    canvas.height = rows
    const g = canvas.getContext('2d', { willReadFrequently: true })
    if (!g) return null
    g.imageSmoothingEnabled = false
    g.drawImage(image, (iw - cw) / 2, (ih - ch) / 2, cw, ch, 0, 0, cols, rows)
    return g.getImageData(0, 0, cols, rows).data
  } catch {
    return null
  }
}

function shadeFor(luma: number): Shade {
  if (luma < 0.08) return Shade.Dot
  if (luma < 0.26) return Shade.Light
  if (luma < 0.5) return Shade.Medium
  if (luma < 0.74) return Shade.Dark
  return Shade.Full
}

const CHURN = [Shade.Top, Shade.Bottom, Shade.Light, Shade.Medium, Shade.Dot] as const

function css(color: Color): string {
  return `#${color.toString(16).padStart(6, '0')}`
}

/** canvas.rs `rect`: snapped to whole device pixels, never less than one. */
function rect(g: CanvasRenderingContext2D, s: number, x: number, y: number, w: number, h: number, color: Color, alpha: number) {
  const px = Math.round(x * s)
  const py = Math.round(y * s)
  const qx = Math.round((x + w) * s)
  const qy = Math.round((y + h) * s)
  g.globalAlpha = alpha
  g.fillStyle = css(color)
  g.fillRect(px, py, Math.max(1, qx - px), Math.max(1, qy - py))
}

function cell(g: CanvasRenderingContext2D, s: number, x: number, y: number, shade: Shade, color: Color) {
  switch (shade) {
    case Shade.Dot:
      return rect(g, s, x + 2.5, y + 4.5, 1, 1, color, 1)
    case Shade.Light:
      return rect(g, s, x, y, CELL_W, CELL_H, color, 0.2)
    case Shade.Medium:
      return rect(g, s, x, y, CELL_W, CELL_H, color, 0.45)
    case Shade.Dark:
      return rect(g, s, x, y, CELL_W, CELL_H, color, 0.72)
    case Shade.Full:
      return rect(g, s, x, y, CELL_W, CELL_H, color, 1)
    case Shade.Top:
      return rect(g, s, x, y, CELL_W, CELL_H / 2, color, 1)
    case Shade.Bottom:
      return rect(g, s, x, y + CELL_H / 2, CELL_W, CELL_H / 2, color, 1)
  }
}

/**
 * art.rs `panel`, without the picture: the canvas is cleared and only the
 * ice is drawn, so the cover shows through where it has thawed. `thaw` runs
 * from 0, all ice, to 1, all cover; `time` is in seconds; `s` is device
 * pixels per CSS pixel.
 */
export function drawFrost(g: CanvasRenderingContext2D, s: number, frozen: Frozen, thaw: number, time: number, accent: Color = ICE) {
  const { cols, rows } = frozen
  g.globalAlpha = 1
  g.clearRect(0, 0, g.canvas.width, g.canvas.height)
  if (thaw >= 1) return

  // The melt line climbs from below the panel to above it, ragged and never
  // quite still. Its swing is the setup panel's (3 rows of wave, 2 of jag)
  // only on a cover that tall; a smaller one gets a share of its own height,
  // or the wave alone carried a sidebar thumbnail (4 rows) from frozen to
  // clear and back at one steady progress. The line runs just far enough
  // past each edge that 0 is all ice and 1 none, so how much has thawed
  // follows the real progress instead of lagging it. Heights are the box's
  // own, in rows: its last row of cells is usually cut off by the box.
  const tall = g.canvas.height / s / CELL_H || rows
  const wave = Math.min(3, tall * 0.1)
  const jag = Math.min(2, tall * 0.06)
  const churnRows = Math.min(2.5, Math.max(1, tall * 0.15))
  const clear = -(wave + jag + 0.6)
  const iced = Math.ceil(tall) - 1.4 + wave
  const line = clear + (1 - thaw) * (iced - clear)
  const sweep = ((time * 0.11) % 1) * 1.8 - 0.4
  const tick = Math.floor(time * 9)
  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < cols; col++) {
      const edge = line + wave * Math.sin(col * 0.21 + time * 0.8) + jag * rand(col, 3)
      const depth = edge - row
      if (depth < -0.5) continue
      const at = row * cols + col
      const color = frozen.color[at]!
      const luma = frozen.luma[at]!
      const px = col * CELL_W
      const py = row * CELL_H
      // Ice is the cover pulled towards the accent, as if seen through it.
      const tint = mix(color, accent, 0.35)
      const base = mix(ICE_BG, tint, 0.55 + luma * 0.45)
      rect(g, s, px, py, CELL_W, CELL_H, ICE_BG, 1)

      // The shimmer that runs across the site's lettering.
      const diagonal = (col / cols + row / rows) / 2
      const glint = Math.min(1, Math.max(0, 1 - Math.abs(diagonal - sweep) / 0.06))

      if (depth < churnRows) {
        // At the line the cells churn, the way the site's text scrambles and settles.
        const churn = rand(col + tick, row)
        cell(g, s, px, py, CHURN[Math.floor(churn * 5) % 5]!, mix(base, accent, 0.6))
        continue
      }
      cell(g, s, px, py, shadeFor(luma), mix(base, INK, glint * 0.5))
    }
  }
  g.globalAlpha = 1
}
