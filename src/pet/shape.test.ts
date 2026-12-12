// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { cellRects, windowRects, type Rect } from './shape.ts'

const grid = (rows: string[]) => (x: number, y: number) => rows[y]?.[x] === '#'

/** Which cells the rectangles cover, drawn back as rows. */
function paint(rects: Rect[], w: number, h: number) {
  const rows = Array.from({ length: h }, () => Array<string>(w).fill('.'))
  for (const [x, y, rw, rh] of rects)
    for (let j = y; j < y + rh; j++)
      for (let i = x; i < x + rw; i++) {
        assert.equal(rows[j]![i], '.', `cell ${i},${j} is covered twice`)
        rows[j]![i] = '#'
      }
  return rows.map((r) => r.join(''))
}

test('the rectangles cover the drawn cells and nothing else', () => {
  const pet = [
    '..#..#..',
    '..#..#..',
    '.######.',
    '.#.##.#.',
    '.######.',
    '..#..#..',
    '........',
    '#.......',
  ]
  const rects = cellRects(grid(pet), 8, 8)
  assert.deepEqual(paint(rects, 8, 8), pet)
  // Antennae and legs are one rectangle each over their rows, not one a row.
  assert.ok(rects.some(([x, y, w, h]) => x === 2 && y === 0 && w === 1 && h === 2))
  assert.ok(rects.length <= 11, `${rects.length} rectangles`)
})

test('an empty frame has no rectangles, a full one has one', () => {
  assert.deepEqual(cellRects(() => false, 48, 48), [])
  assert.deepEqual(cellRects(() => true, 48, 48), [[0, 0, 48, 48]])
})

test('cells become window pixels: 3 px a cell at full size, standing at the bottom when smaller', () => {
  // Full size: the 48 cells fill the 144 px window.
  assert.deepEqual(windowRects([[2, 0, 1, 2]], 48, 48, 0, 0, 144), [[6, 0, 3, 6]])
  // Small (108 px, 2.25 px a cell), centred at the bottom of the window.
  const [r] = windowRects([[1, 1, 3, 1]], 48, 48, 18, 36, 108)
  assert.deepEqual(r, [20, 38, 7, 3])
  // Every pixel the cells touch is inside: 18 + 2.25 = 20.25 .. 18 + 9 = 27.
  assert.ok(r![0] <= 20.25 && r![0] + r![2] >= 27)
})
