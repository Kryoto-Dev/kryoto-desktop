import { CELL_H, CELL_W, COLS, MARK_H, MARK_PATH, MARK_W, ROWS } from './mark'

/**
 * Kryoto's motion (owner-approved 2026-12-21). Everything is drawn from the
 * clock: the same time always gives the same frame, so it plays, loops, holds
 * still and renders to video alike. No dependencies, no DOM but the canvas it
 * is given. Nothing scatters, flashes or flickers: cells turn over in one
 * diagonal sweep.
 *
 * THE SAME FOLDER LIVES IN EVERY KRYOTO FRONTEND: edit it in kryo.to and copy.
 */
export type Ctx = CanvasRenderingContext2D
export type Ink = { ink: string; bg: string; card: string }

export const clamp = (v: number, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v))
/** How far `t` is from `a` to `b`, 0 to 1. */
export const seg = (t: number, a: number, b: number) => clamp((t - a) / (b - a))
export const easeOut = (p: number) => 1 - (1 - p) ** 3
export const smooth = (p: number) => p * p * (3 - 2 * p)
export const easeInOut = (p: number) => (p < 0.5 ? 4 * p ** 3 : 1 - (-2 * p + 2) ** 3 / 2)

/** A stable pseudo-random number in [0, 1). */
export function rand(a: number, b = 0) {
  const n = Math.sin(a * 127.1 + b * 311.7 + 7.3) * 43758.5453
  return n - Math.floor(n)
}

let path: Path2D | null = null
export const markPath = () => (path ??= new Path2D(MARK_PATH))

/** A shade cell the way the block characters draw one, crisp at any size. Level 1 (light) to 3. */
export function shade(g: Ctx, x: number, y: number, w: number, h: number, level: number) {
  const nx = 6
  const ny = 16
  const pw = w / nx
  const ph = h / ny
  g.beginPath()
  for (let j = 0; j < ny; j++)
    for (let i = 0; i < nx; i++) {
      const on =
        level >= 3 ? (i + j) % 2 === 0 || j % 2 === 0 : level === 2 ? (i + j) % 2 === 0 : j % 2 === 0 && (i + (j >> 1)) % 2 === 0
      if (on) g.rect(x + i * pw, y + j * ph, pw + 0.02, ph + 0.02)
    }
  g.fill()
}

const diagonal = (c: number, r: number, cols: number, rows: number) => (c / cols) * 0.8 + ((rows - 1 - r) / rows) * 0.2

/** How far one cell is through the diagonal sweep at `p`. */
export function sweep(c: number, r: number, cols: number, rows: number, p: number, soft = 0.3) {
  const d = diagonal(c, r, cols, rows) + (rand(c, r) - 0.5) * 0.1
  return clamp((p * (1 + soft + 0.1) - 0.05 - d) / soft)
}

/** The K// turning solid cell by cell, in mark units (415 x 227). */
export function drawMark(g: Ctx, p: number, ink: string) {
  g.save()
  g.fillStyle = ink
  if (p >= 1) {
    g.fill(markPath())
    g.restore()
    return
  }
  g.clip(markPath())
  const solid = new Path2D()
  for (let r = 0; r < ROWS; r++)
    for (let c = 0; c < COLS; c++) {
      const k = sweep(c, r, COLS, ROWS, p)
      if (k <= 0) continue
      const x = c * CELL_W
      const y = r * CELL_H
      if (k >= 0.82) {
        solid.rect(x - 0.05, y - 0.05, CELL_W + 0.1, CELL_H + 0.1)
        continue
      }
      g.globalAlpha = 0.25 + 0.6 * k
      shade(g, x, y, CELL_W, CELL_H, k < 0.35 ? 1 : k < 0.62 ? 2 : 3)
    }
  g.globalAlpha = 1
  g.fill(solid)
  g.restore()
}

/** Scales the mark into a W x H box, centred. */
function inBox(g: Ctx, W: number, H: number, draw: () => void) {
  const s = Math.min(W / MARK_W, H / MARK_H)
  g.save()
  g.clearRect(0, 0, W, H)
  g.translate((W - MARK_W * s) / 2, (H - MARK_H * s) / 2)
  g.scale(s, s)
  draw()
  g.restore()
}

const GHOST = 0.16
export const LOADER_SECONDS = 1.9

/** Waiting: light passes through the K//. */
export function drawLoader(g: Ctx, W: number, H: number, t: number, ink: string) {
  inBox(g, W, H, () => {
    g.fillStyle = ink
    g.globalAlpha = GHOST
    g.fill(markPath())
    g.clip(markPath())
    const q = ((t % LOADER_SECONDS) / LOADER_SECONDS) * 1.75 - 0.375
    for (let r = 0; r < ROWS; r++)
      for (let c = 0; c < COLS; c++) {
        const k = 1 - Math.abs(diagonal(c, r, COLS, ROWS) - q) / 0.34
        if (k <= 0) continue
        g.globalAlpha = smooth(clamp(k * 1.15)) * 0.95
        g.fillRect(c * CELL_W - 0.05, r * CELL_H - 0.05, CELL_W + 0.1, CELL_H + 0.1)
      }
  })
}

/** Known progress: the K// fills up. */
export function drawProgress(g: Ctx, W: number, H: number, p: number, ink: string) {
  inBox(g, W, H, () => {
    g.fillStyle = ink
    g.globalAlpha = GHOST
    g.fill(markPath())
    g.globalAlpha = 1
    drawMark(g, clamp(p), ink)
  })
}

/**
 * The cover over a picture that is arriving: the card colour, taken away cell
 * by cell. The picture itself stays an ordinary <img> underneath.
 */
export function drawVeil(g: Ctx, W: number, H: number, p: number, colors: Ink, seed = 1) {
  g.clearRect(0, 0, W, H)
  if (p >= 1) return
  const cols = Math.max(8, Math.round(W / 22))
  const cw = W / cols
  const rows = Math.max(1, Math.ceil(H / (cw * 1.65)))
  const ch = H / rows
  g.save()
  for (let r = 0; r < rows; r++)
    for (let c = 0; c < cols; c++) {
      const d = diagonal(c, r, cols, rows) + (rand(c + seed, r) - 0.5) * 0.12
      const k = clamp((p * 1.48 - 0.06 - d) / 0.34)
      if (k >= 0.8) continue
      g.globalAlpha = 1
      g.fillStyle = colors.card
      g.fillRect(c * cw - 0.25, r * ch - 0.25, cw + 0.5, ch + 0.5)
      if (k > 0) {
        g.globalAlpha = 0.1 + 0.28 * k
        g.fillStyle = colors.ink
        shade(g, c * cw, r * ch, cw, ch, k < 0.3 ? 1 : k < 0.55 ? 2 : 3)
      }
    }
  g.restore()
}
