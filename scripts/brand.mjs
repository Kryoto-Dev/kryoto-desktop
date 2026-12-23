// Render Kryoto Desktop's brand files from code. # yes i used AI to generate this, im not doing this manually.. - Myth.k//
//
//   pnpm brand
//
// Everything comes from src/ui/logo, the same grid the app draws its logo
// from, a whole number of pixels to the unit at every size. Writes:
//
//   src-tauri/icons/   icon.png, 32x32.png, 128x128.png, 128x128@2x.png,
//                      icon.ico (16-256)
//   src-tauri/installer/   header.bmp (150x57), sidebar.bmp (164x314)
//   docs/logo.png          the icon for the README
//   crates/kryoto-repair/assets/account_avatar.png
//
// Deterministic: same code in, same pixels out.

import sharp from 'sharp'
import { mkdirSync, writeFileSync, readFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { icon as iconGrid, word } from '../src/ui/logo/scenes.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const icons = path.join(root, 'src-tauri', 'icons')
const installer = path.join(root, 'src-tauri', 'installer')
const docs = path.join(root, 'docs')
for (const d of [icons, installer, docs]) mkdirSync(d, { recursive: true })

const TILE = '#0b0b0b'
const TILE_RGB = [11, 11, 11]
const INK_RGB = [245, 245, 245]
const ICON = iconGrid()
const WORD = word()

const png = (px, width, height) => sharp(px, { raw: { width, height, channels: 4 } }).png({ compressionLevel: 9 }).toBuffer()

/** Paint a grid's lit cells onto raw RGBA pixels, `u` whole pixels to the cell. */
function put(px, width, grid, x, y, u) {
  for (let j = 0; j < grid.H * u; j++) {
    for (let i = 0; i < grid.W * u; i++) {
      if (grid.b[Math.floor(j / u) * grid.W + Math.floor(i / u)]) px.set([...INK_RGB, 255], ((y + j) * width + x + i) * 4)
    }
  }
}

/** A grid alone on a clear picture just big enough for it. */
function alone(grid, u) {
  const px = Buffer.alloc(grid.W * u * grid.H * u * 4)
  put(px, grid.W * u, grid, 0, 0, u)
  return png(px, grid.W * u, grid.H * u)
}

/** Pixels to the logo's unit: as big as fits up to 48 px (small icons need the size), with room round it above. */
const UNIT = { 16: 1, 20: 1, 24: 1, 32: 2, 40: 2, 48: 3, 64: 3, 128: 5, 256: 10, 1024: 40 }

/**
 * The app icon: the logo's icon on a dark tile with stepped corners, three
 * units of steps on the big ones and one on the small ones, where the K comes
 * close to the corner. kryo.to's public/desktop/icon.png is the 256.
 */
function icon(size) {
  const u = UNIT[size]
  const steps = size <= 48 ? 1 : 3
  const px = Buffer.alloc(size * size * 4)
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const edge = (v) => Math.floor(Math.min(v, size - 1 - v) / u)
      if (edge(x) + edge(y) >= steps) px.set([...TILE_RGB, 255], (y * size + x) * 4)
    }
  }
  put(px, size, ICON, (size - 14 * u) / 2, (size - 14 * u) / 2, u)
  return png(px, size, size)
}

/** A .ico of PNG layers (Vista and later read PNG-in-ICO). */
function ico(layers) {
  const header = Buffer.alloc(6)
  header.writeUInt16LE(0, 0)
  header.writeUInt16LE(1, 2)
  header.writeUInt16LE(layers.length, 4)
  const dir = Buffer.alloc(16 * layers.length)
  let offset = 6 + dir.length
  layers.forEach(({ size, png }, i) => {
    const e = i * 16
    dir.writeUInt8(size >= 256 ? 0 : size, e)
    dir.writeUInt8(size >= 256 ? 0 : size, e + 1)
    dir.writeUInt8(0, e + 2)
    dir.writeUInt8(0, e + 3)
    dir.writeUInt16LE(1, e + 4)
    dir.writeUInt16LE(32, e + 6)
    dir.writeUInt32LE(png.length, e + 8)
    dir.writeUInt32LE(offset, e + 12)
    offset += png.length
  })
  return Buffer.concat([header, dir, ...layers.map((l) => l.png)])
}

/** A 24-bit BMP, which is what NSIS wants for its pictures. */
async function bmp(pngBuffer) {
  const { data, info } = await sharp(pngBuffer).flatten({ background: TILE }).removeAlpha().raw().toBuffer({ resolveWithObject: true })
  const { width, height } = info
  const rowSize = Math.ceil((width * 3) / 4) * 4
  const pixels = Buffer.alloc(rowSize * height)
  for (let y = 0; y < height; y++) {
    const src = (height - 1 - y) * width * 3
    for (let x = 0; x < width; x++) {
      const s = src + x * 3
      const d = y * rowSize + x * 3
      pixels[d] = data[s + 2]
      pixels[d + 1] = data[s + 1]
      pixels[d + 2] = data[s]
    }
  }
  const header = Buffer.alloc(54)
  header.write('BM', 0)
  header.writeUInt32LE(54 + pixels.length, 2)
  header.writeUInt32LE(54, 10)
  header.writeUInt32LE(40, 14)
  header.writeInt32LE(width, 18)
  header.writeInt32LE(height, 22)
  header.writeUInt16LE(1, 26)
  header.writeUInt16LE(24, 28)
  header.writeUInt32LE(pixels.length, 34)
  header.writeInt32LE(2835, 38)
  header.writeInt32LE(2835, 42)
  return Buffer.concat([header, pixels])
}

/* ── App icons ── */
const write = (file, buf) => {
  writeFileSync(file, buf)
  console.log(`${path.relative(root, file)}  ${(buf.length / 1024).toFixed(1)} KB`)
}
write(path.join(icons, 'icon.png'), await icon(1024))
write(path.join(icons, '32x32.png'), await icon(32))
write(path.join(icons, '128x128.png'), await icon(128))
write(path.join(icons, '128x128@2x.png'), await icon(256))
const layers = []
for (const size of [16, 20, 24, 32, 40, 48, 64, 128, 256]) layers.push({ size, png: await icon(size) })
write(path.join(icons, 'icon.ico'), ico(layers))
write(path.join(docs, 'logo.png'), await icon(256))

/* ── The picture a repaired game shows beside the player's name ── */
{
  const px = Buffer.alloc(512 * 512 * 4)
  for (let i = 0; i < px.length; i += 4) px.set([...TILE_RGB, 255], i)
  put(px, 512, ICON, 88, 88, 24)
  write(path.join(root, 'crates', 'kryoto-repair', 'assets', 'account_avatar.png'), await png(px, 512, 512))
}

/* ── Installer pictures ── */
// The sidebar: the app's own wall of covers, dimmed, breaking up into the
// logo's cells round the icon and the word.
{
  const W = 164
  const H = 314
  const CW = 80
  const CH = 37
  const covers = await Promise.all(
    Array.from({ length: 20 }, (_, i) =>
      sharp(readFileSync(path.join(root, 'public', 'brand', 'wall', `${String(i + 1).padStart(2, '0')}.webp`)))
        .resize(CW, CH, { fit: 'cover' })
        .toBuffer(),
    ),
  )
  const wall = await sharp({ create: { width: 3 * (CW + 4), height: 9 * (CH + 4), channels: 3, background: TILE } })
    .composite(Array.from({ length: 27 }, (_, i) => ({ input: covers[(i * 7) % 20], left: (i % 3) * (CW + 4), top: Math.floor(i / 3) * (CH + 4) })))
    .png()
    .toBuffer()
  const px = await sharp(wall).extract({ left: 44, top: 20, width: W, height: H }).ensureAlpha().raw().toBuffer()
  const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5]
  const CELL = 3
  const boxes = [
    { x: 40, y: 88, w: 84, h: 84 },
    { x: 16, y: H - 61, w: 132, h: 33 },
  ]
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const cx = Math.floor(x / CELL)
      const cy = Math.floor(y / CELL)
      const far = Math.min(...boxes.map((b) => Math.hypot(Math.max(b.x / CELL - cx - 1, cx - (b.x + b.w) / CELL, 0), Math.max(b.y / CELL - cy - 1, cy - (b.y + b.h) / CELL, 0))))
      const at = (y * W + x) * 4
      if (1 - (far - 2) / 12 > BAYER[(cy % 4) * 4 + (cx % 4)] / 16) px.set(TILE_RGB, at)
      else for (let k = 0; k < 3; k++) px[at + k] = Math.round(px[at + k] * 0.5)
    }
  }
  put(px, W, ICON, boxes[0].x, boxes[0].y, 6)
  put(px, W, WORD, boxes[1].x, boxes[1].y, 3)
  write(path.join(installer, 'sidebar.bmp'), await bmp(await png(px, W, H)))
}
// The header strip's picture, on the right of every page after the first.
{
  const W = 150
  const H = 57
  const header = await sharp({ create: { width: W, height: H, channels: 3, background: TILE } })
    .composite([{ input: await alone(WORD, 2), top: 17, left: 31 }])
    .png()
    .toBuffer()
  write(path.join(installer, 'header.bmp'), await bmp(header))
}
