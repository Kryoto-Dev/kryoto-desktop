/* What Kryoto draws besides the engine's own animation, on the same pixel grid: the finished logo,
 * the corner's own move, the Kryos coin and the donate page's hearts. Cells as in engine.mjs:
 * 0 empty, 1 ink, 2 key side, 3 standby red. No DOM: the site, the apps and the scripts all read it. */
import { KRYO } from './engine.mjs'

const { GL, buf, render, paths } = KRYO

/** The logo's layouts, in units: glyph, left, top. */
const WORD = [['k', 0, 0], ['r', 7, 2], ['y', 13, 2], ['o', 20, 2], ['dot', 28, 6], ['t', 31, 1], ['o', 38, 2]]
const ICON = [['K', 0, 0], ['dot', 10, 2], ['p', 0, 8], ['o', 8, 8]]
export const WORD_SIZE = [44, 11]
export const ICON_SIZE = [14, 14]

/** Stamp rows of 'X' at (x, y), `u` cells to the unit. */
export function stamp(B, rows, x, y, u = 1, v = 1) {
  rows.forEach((row, j) => {
    for (let i = 0; i < row.length; i++) {
      if (row[i] !== 'X') continue
      for (let b = 0; b < u; b++) for (let a = 0; a < u; a++) {
        const px = x + i * u + a, py = y + j * u + b
        if (px >= 0 && py >= 0 && px < B.W && py < B.H) B.b[py * B.W + px] = v
      }
    }
  })
  return B
}
const lay = (B, list, x, y, u) => { for (const [g, gx, gy] of list) stamp(B, GL[g], x + gx * u, y + gy * u, u); return B }

/** The finished wordmark or icon, alone, with `pad` units round it. */
export const word = (u = 1, pad = 0) => lay(buf((44 + pad * 2) * u, (11 + pad * 2) * u), WORD, pad * u, pad * u, u)
export const icon = (u = 1, pad = 0) => lay(buf((14 + pad * 2) * u, (14 + pad * 2) * u), ICON, pad * u, pad * u, u)

/** The finished logo where the animation leaves it, so a scene can stop on it. */
export const restWord = (o) => render(280, { ...o, still: true })
export const restIcon = ({ W, H, S }) => lay(buf(W, H), ICON, Math.round(W / 2) - 7 * S, Math.floor(H / 2) - 7 * S, S)

/* ---------- The corner's own move: the dot wakes, hops onto the button and presses it ---------- */
/** Its frames follow the engine's own, so a scene can mix the two: draw both with `frame`. */
export const POKE = 400
export const POKE_FRAMES = 26
/** Where the dot is, in units under its place (it touches the button at 4), and how far the button is up (its side shows) or down. */
const DOT_Y = [0, 0, 0, 0.5, -1, -1.5, -1, 0.5, 2.5, 4, 5, 5, 3, 0.5, -1, -1.5, -1, 0, 0.5, 0, 0, 0, 0, 0, 0, 0]
const BUTTON = [0, 0, 0, 0, 0, 0, 0, 0, 0, -0.5, -1, -1, 1.5, 1, 0.5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
const REST = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0.5, 0.5, 0, -0.5, -0.5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
export function poke(f, o) {
  const { W, H, S } = o, B = buf(W, H), x = Math.round(W / 2) - 7 * S, y = Math.floor(H / 2) - 7 * S
  const at = (list) => Math.round(list[f] * S), up = at(BUTTON), nudge = at(REST)
  stamp(B, GL.K, x, y + nudge, S)
  stamp(B, GL.p, x, y + 8 * S + nudge, S)
  for (let q = 0; q < up; q++) stamp(B, GL.o, x + 8 * S, y + 8 * S - q, S, 2)
  stamp(B, GL.o, x + 8 * S, y + 8 * S - up, S)
  // Flat as it lands and before it leaves, tall on the way. Red while it is awake, but for one blink.
  const flat = f === 3 || f === 10 || f === 11 || f === 18, tall = f === 4 || f === 8 || f === 12
  const w = 2 * S + (flat ? S : tall ? -S / 2 : 0), h = 2 * S + (flat ? -S : tall ? S : 0)
  const left = Math.round(x + 11 * S - w / 2), foot = y + 4 * S + at(DOT_Y)
  for (let b = 0; b < h; b++) for (let a = 0; a < w; a++) {
    const px = left + a, py = foot - 1 - b
    if (px >= 0 && py >= 0 && px < W && py < H) B.b[py * W + px] = f < 22 && f !== 1 ? 3 : 1
  }
  return B
}
/** Any frame: the engine's, or from POKE on the corner's move. */
export const frame = (f, o) => (f >= POKE ? poke(f - POKE, o) : render(f, o))

/* ---------- The Kryos coin: a stepped round face, the logo's K, a key side under it ---------- */
const KIP = ['.XXXXXX.', 'XX.XX.XX', 'XX.XX.XX', '.XXXXXX.', '........', '..XXXX..', '...XX...']
const inDisc = (d, x, y) => (x + 0.5 - d / 2) ** 2 + (y + 0.5 - d / 2) ** 2 <= (d / 2) ** 2 + 0.3

/** The coin in a `box` square, `d` cells across. `width` narrows it as it turns, `turn` (-1, 0, 1)
 * is the side that shows. Values: 1 face, 2 side, 3 the K. */
export function coin({ d = 14, box = 16, width = d, turn = 0, face = 'kryo' } = {}) {
  const B = buf(box, box), top = Math.floor((box - d - 1) / 2), deep = turn ? 2 : 0
  const x0 = Math.floor((box - width - deep) / 2) + (turn < 0 ? deep : 0), art = face === 'kip' ? KIP : GL.K
  const ax = (d - art[0].length) / 2, ay = Math.floor((d - art.length) / 2)
  const col = (i) => Math.min(d - 1, Math.floor(((i + 0.5) * d) / width))
  const put = (x, y, v) => { if (x >= 0 && y >= 0 && x < box && y < box) B.b[y * box + x] = v }
  for (let q = deep; q >= 0; q--) for (let k = 1; k >= 0; k--) for (let y = 0; y < d; y++) for (let i = 0; i < width; i++) {
    const c = col(i)
    if (inDisc(d, c, y)) put(x0 + i + turn * q, top + y + k, q || k ? 2 : art[y - ay]?.[c - ax] === 'X' ? 3 : 1)
  }
  return B
}
/** One turn in eight steps: [width, side]. The first is the face, and the one to rest on. */
export const COIN_TURN = [[14, 0], [12, 1], [8, 1], [4, 1], [2, 1], [4, -1], [8, -1], [12, -1]]

/* ---------- Hearts for the donate page, round the finished word ---------- */
const HEART = ['XX.XX', 'XXXXX', 'XXXXX', '.XXX.', '..X..']
const HEART_SMALL = ['X.X', 'XXX', '.X.']
export const HEARTS_FRAMES = 72
/** Each heart beats twice on the beat, then steps upward and breaks up. `x`, `y` from the middle, in cells. */
const HEARTS = [[-56, 8, 0], [54, 2, 14], [60, 14, 30], [-60, -4, 44], [4, -14, 58]]
export function hearts(f, o) {
  const B = restWord(o), cx = o.W / 2, cy = Math.floor(o.H / 2)
  for (const [x, y, at] of HEARTS) {
    const t = (((f - at) % HEARTS_FRAMES) + HEARTS_FRAMES) % HEARTS_FRAMES
    if (t >= 54) continue
    const big = (t >= 2 && t < 8) || (t >= 12 && t < 48), art = big ? HEART : HEART_SMALL, up = t < 24 ? 0 : Math.floor((t - 24) / 5)
    const h = stamp(buf(o.W, o.H), art, Math.round(cx + x - art[0].length / 2), Math.round(cy + y - art.length / 2 - up))
    for (let i = 0; i < h.b.length; i++) {
      if (!h.b[i] || B.b[i]) continue
      const px = i % o.W, py = Math.floor(i / o.W)
      if (t < 42 || (t < 48 ? (px + py) % 2 === 0 : px % 2 === 0 && py % 2 === 0)) B.b[i] = t < 36 ? 1 : 2
    }
  }
  return B
}

/** A grid as SVG path data: { ink, side, red }. */
export function toPaths(B) {
  const [, ink, side, red] = paths(B)
  return { ink, side, red }
}

/** The grid as terminal text, two rows to a line. */
export function toText(B) {
  const out = []
  for (let y = 0; y < B.H; y += 2) {
    let line = ''
    for (let x = 0; x < B.W; x++) {
      const a = B.b[y * B.W + x], b = y + 1 < B.H ? B.b[(y + 1) * B.W + x] : 0
      line += a && b ? '█' : a ? '▀' : b ? '▄' : ' '
    }
    out.push(line.trimEnd())
  }
  return out.join('\n')
}

export { KRYO }
