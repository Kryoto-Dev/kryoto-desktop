import { drawMark, easeInOut, easeOut, rand, seg, smooth, clamp, markPath, type Ctx, type Ink } from './engine'
import { COLS, inkedTiles, MARK_H, MARK_W, TILE_H, TILE_ROWS, TILE_W } from './mark'

/**
 * The K// zoom: the mark builds up, the camera goes in, and its blocks turn
 * out to be games. The mark stays whole the entire way; a block becomes one
 * whole cover, never a piece of one. It ends on the wall of covers.
 */
export const ZOOM = {
  build: [0.1, 1.0],
  fly: [1.0, 3.0],
  land: [2.75, 3.55],
  /** Where the K// FREE PC GAMES line comes in. */
  sign: [2.95, 3.75],
  end: 4.1,
} as const

/** The time a zoom may wait at, for covers to arrive: the mark stands whole and still. */
export const ZOOM_HOLD = ZOOM.fly[0]

const TILT = (-6.2 * Math.PI) / 180
/** The point of the mark the camera goes towards: the K's arm. */
const FOCUS = { x: 76, y: 95 }

/** A cover at full size and three halvings, so a tiny one is not a shimmer of pixels. */
export type Cover = CanvasImageSource[]

export function prepareCover(img: CanvasImageSource & { width: number; height: number }): Cover {
  const levels: Cover = []
  let w = 460
  let h = 215
  let from: CanvasImageSource = img
  const nw = (img as HTMLImageElement).naturalWidth || img.width
  const nh = (img as HTMLImageElement).naturalHeight || img.height
  for (let i = 0; i < 4; i++) {
    const c = document.createElement('canvas')
    c.width = w
    c.height = h
    const g = c.getContext('2d')
    if (!g) return levels
    g.imageSmoothingQuality = 'high'
    if (i === 0) {
      // Any shape of art fills the tile, cropped around its middle, never squashed.
      const s = Math.max(w / nw, h / nh)
      g.drawImage(from, (w - nw * s) / 2, (h - nh * s) / 2, nw * s, nh * s)
    } else g.drawImage(from, 0, 0, w, h)
    levels.push(c)
    from = c
    w >>= 1
    h >>= 1
  }
  return levels
}

/** One place on a real wall, in that wall's own upright pixels from the screen's middle. */
export type Place = { x: number; y: number; w: number; h: number; cover: number }

/**
 * A wall already on the page that the zoom ends on exactly, tile for tile.
 * `at(c, r)` is asked in the wall's own columns and rows.
 */
export type Landing = {
  tilt: number
  /** From one column to the next, px. */
  pitch: number
  /** Where column 0 starts, px from the screen's middle. */
  left: number
  radius: number
  row: (col: number, y: number) => number
  at: (col: number, row: number) => Place | null
}

export type ZoomScene = {
  colors: Ink
  /** The covers, null while one is still loading. */
  covers: readonly (Cover | null)[]
  /** Device pixels per CSS pixel, for choosing a cover's size. */
  dpr: number
  landing?: Landing
}

let ink: Set<string> | null = null

/** Draws the moment `t` (seconds). The caller has cleared or covered the canvas. */
export function drawZoom(g: Ctx, W: number, H: number, t: number, scene: ZoomScene) {
  const { colors, covers, landing } = scene
  g.save()
  g.fillStyle = colors.bg
  g.fillRect(0, 0, W, H)
  const tilt = landing?.tilt ?? TILT
  const s0 = Math.min(Math.max(W * 0.3, Math.min(W * 0.55, 230)), H * 0.62, 620) / MARK_W
  const s1 = (landing?.pitch ?? Math.max(W / 6.4, (H / 4.2) * 2, 150)) / TILE_W
  const p = seg(t, ZOOM.fly[0], ZOOM.fly[1])
  const f = easeInOut(p)
  const s = s0 * (s1 / s0) ** f * (1 + 0.03 * seg(t, 0, 1) * (1 - f))
  const roll = tilt * smooth(seg(f, 0.1, 1))

  // The focus moves by less than a tile so the wall's columns are the mark's.
  let focusX = FOCUS.x
  let col0 = 0
  if (landing) {
    const start = (focusX + landing.left / s1) / TILE_W
    col0 = Math.round(start)
    focusX += (col0 - start) * TILE_W
  }
  // All the way there at the end, or the covers would land beside the wall's.
  const moved = (1 - (s0 / s) ** 0.9) / (1 - (s0 / s1) ** 0.9)
  const fx = MARK_W / 2 + (focusX - MARK_W / 2) * moved
  const fy = MARK_H / 2 + (FOCUS.y - MARK_H / 2) * moved

  g.translate(W / 2, H / 2)
  g.rotate(roll)
  g.scale(s, s)
  g.translate(-fx, -fy)

  if (f < 0.1) drawMark(g, easeOut(seg(t, ZOOM.build[0], ZOOM.build[1])), colors.ink)
  if (f > 0.02) {
    ink ??= inkedTiles()
    const lines = 1 - seg(f, 0.04, 0.22)
    if (lines > 0) {
      g.globalAlpha = lines
      g.fillStyle = colors.ink
      g.fill(markPath())
    }
    const reach = Math.hypot(W, H) / 2 / s
    const others = smooth(seg(f, 0.42, 0.86))
    const open = seg(f, 0.12, 0.6)
    const px = TILE_W * s * scene.dpr
    const level = px > 300 ? 0 : px > 150 ? 1 : px > 70 ? 2 : 3
    const arrive = landing ? smooth(seg(f, 0.5, 1)) : 0
    // Without a wall to land on, the columns start drifting by themselves.
    const since = landing ? 0 : Math.max(0, t - ZOOM.fly[0] - 1.2)
    const drift = (since * since) / (since + 0.9)
    const c0 = Math.max(Math.floor((fx - reach) / TILE_W) - 1, others ? -90 : 0)
    const c1 = Math.min(Math.ceil((fx + reach) / TILE_W) + 1, others ? 120 : COLS - 1)
    const focusRow = Math.round(FOCUS.y / TILE_H)
    for (let c = c0; c <= c1; c++) {
      const off = ((20 + 6 * rand(c, 3)) / 241) * TILE_H * (c & 1 ? 1 : -1) * drift
      // The wall's tile that stands nearest the focus in this column.
      const near = landing ? landing.row(c - col0, 0) : 0
      const r0 = Math.max(Math.floor((fy - reach - off) / TILE_H) - 2, others ? -400 : 0)
      const r1 = Math.min(Math.ceil((fy + reach - off) / TILE_H) + 2, others ? 400 : TILE_ROWS - 1)
      for (let r = r0; r <= r1; r++) {
        const on = ink.has(`${c}:${r}`)
        if (!on && !others) continue
        const gapX = (TILE_W * 0.055 * open) / 2
        const gapY = (TILE_H * 0.11 * open) / 2
        let x = c * TILE_W + gapX
        let y = r * TILE_H + off + gapY
        let w = TILE_W - gapX * 2
        let h = TILE_H - gapY * 2
        let radius = TILE_W * 0.034 * open
        const place = landing?.at(c - col0, near + r - focusRow)
        let id = r + c * 13
        if (landing) {
          if (place) {
            id = place.cover
            const mix = (a: number, b: number) => a + (b - a) * arrive
            x = mix(x, focusX + place.x / s1)
            y = mix(y, FOCUS.y + place.y / s1)
            w = mix(w, place.w / s1)
            h = mix(h, place.h / s1)
            radius = mix(radius, landing.radius / s1)
          }
        }
        const away = Math.hypot(x + w / 2 - fx, y + h / 2 - fy) / reach
        const alpha = on ? 1 : smooth(clamp(others * 1.7 - away * 0.7))
        if (alpha < 0.01) continue
        const wait = 0.12 * away + 0.14 * rand(c, r)
        const shown = on ? smooth(seg(f, 0.16 + wait, 0.4 + wait)) : 1
        const cover = covers.length ? covers[((id % covers.length) + covers.length) % covers.length] : null
        const round = radius * s > 1
        if (shown > 0) {
          g.globalAlpha = alpha
          if (round) {
            g.save()
            g.beginPath()
            g.roundRect(x, y, w, h, radius)
            g.clip()
          }
          const art = cover?.[Math.min(level, cover.length - 1)]
          if (art) g.drawImage(art, x, y, w, h)
          else {
            g.fillStyle = colors.card
            g.fillRect(x, y, w, h)
          }
          if (round) g.restore()
        }
        if (shown < 1) {
          g.globalAlpha = 1 - shown
          g.fillStyle = colors.ink
          const seam = open < 0.05 ? 0.06 : 0
          if (round) {
            g.beginPath()
            g.roundRect(x, y, w, h, radius)
            g.fill()
          } else g.fillRect(x - seam, y - seam, w + seam * 2, h + seam * 2)
        }
      }
    }
  }
  g.restore()
}

/** public/brand/zoom-covers.webp: 35 covers from the catalog, seven across, for a zoom without a page's own wall. */
export const COVER_SHEET = { src: '/brand/zoom-covers.webp', across: 7, down: 5, w: 276, h: 129 }

export function coversFromSheet(sheet: CanvasImageSource): Cover[] {
  const { across, down, w, h } = COVER_SHEET
  return Array.from({ length: across * down }, (_, i) => {
    const c = document.createElement('canvas')
    c.width = w
    c.height = h
    c.getContext('2d')?.drawImage(sheet, (i % across) * w, Math.floor(i / across) * h, w, h, 0, 0, w, h)
    return prepareCover(c)
  })
}
