// `pnpm test`: the frozen cover (frost.ts), drawn onto a stand-in canvas that records its rectangles.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { CELL_H, CELL_W, drawFrost, freeze } from './frost.ts'

function recorder(width: number, height: number) {
  const rects: { x: number; y: number; w: number; h: number; alpha: number }[] = []
  const g = {
    canvas: { width, height },
    globalAlpha: 1,
    fillStyle: '',
    clearRect() {
      rects.length = 0
    },
    fillRect(x: number, y: number, w: number, h: number) {
      rects.push({ x, y, w, h, alpha: this.globalAlpha })
    },
  }
  return { g: g as unknown as CanvasRenderingContext2D, rects }
}

/** The cells covered by an opaque ice background, as "col,row". */
function iced(rects: { x: number; y: number; w: number; h: number; alpha: number }[]) {
  return new Set(rects.filter((r) => r.alpha === 1 && r.w === CELL_W && r.h === CELL_H).map((r) => `${r.x / CELL_W},${r.y / CELL_H}`))
}

test('the cells cover the box in 6 by 10 steps, as in Permafrost', () => {
  const f = freeze(260, 122, null)
  assert.equal(f.cols, 44)
  assert.equal(f.rows, 13)
  assert.equal(f.color.length, 44 * 13)
})

test('at 0 every cell is ice, at 1 there is none', () => {
  const f = freeze(150, 70, null)
  const { g, rects } = recorder(150, 70)
  drawFrost(g, 1, f, 0, 0)
  assert.equal(iced(rects).size, f.cols * f.rows)
  drawFrost(g, 1, f, 1, 0)
  assert.equal(rects.length, 0)
})

test('the ice gives way from the bottom up', () => {
  const f = freeze(150, 70, null)
  const { g, rects } = recorder(150, 70)
  drawFrost(g, 1, f, 0.6, 0)
  const cells = iced(rects)
  const top = [...Array(f.cols).keys()].filter((c) => cells.has(`${c},0`)).length
  const bottom = [...Array(f.cols).keys()].filter((c) => cells.has(`${c},${f.rows - 1}`)).length
  assert.ok(top > bottom, `top row ${top} iced cells, bottom row ${bottom}`)
  assert.ok(cells.size > 0 && cells.size < f.cols * f.rows)
})

test("a cover's colours decide the shades", () => {
  const pixels = new Uint8ClampedArray(2 * 1 * 4).fill(255)
  const f = freeze(12, 10, pixels)
  assert.equal(f.color[0], 0xffffff)
  assert.ok(Math.abs(f.luma[0]! - 1) < 1e-6)
})
