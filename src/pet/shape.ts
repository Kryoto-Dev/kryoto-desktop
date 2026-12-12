/**
 * The pet's outline as rectangles, for the shape of its window on Linux
 * (pet.rs `pet_shape`).
 *
 * The pet's window there is see-through, and WebKitGTK does not always wipe a
 * see-through window between frames: every earlier frame stayed on screen
 * around the pet, a dark smeared square (KB-0438, Preview report #19). A
 * window cut to the pet's drawn cells shows nothing outside them, whatever is
 * left in the rest of it, and clicks beside the pet reach what is under it.
 *
 * Pure, for `pnpm test`.
 */

/** x, y, width, height. */
export type Rect = [number, number, number, number]

/**
 * The drawn cells of a `w` by `h` grid as rectangles, in cells: each row's
 * runs, with a run that repeats on the next rows grown downwards.
 */
export function cellRects(drawn: (x: number, y: number) => boolean, w: number, h: number): Rect[] {
  const out: Rect[] = []
  // Runs still growing from the row above, by "x:width".
  let open = new Map<string, Rect>()
  for (let y = 0; y < h; y++) {
    const next = new Map<string, Rect>()
    let x = 0
    while (x < w) {
      if (!drawn(x, y)) {
        x++
        continue
      }
      const start = x
      while (x < w && drawn(x, y)) x++
      const key = `${start}:${x - start}`
      const above = open.get(key)
      if (above) {
        above[3]++
        next.set(key, above)
      } else {
        const rect: Rect = [start, y, x - start, 1]
        out.push(rect)
        next.set(key, rect)
      }
    }
    open = next
  }
  return out
}

/**
 * Those rectangles in the window's own pixels: the grid is drawn `size` wide
 * and high with its top left corner at `left`, `top`. Whole pixels that cover
 * each cell, so a pet drawn at a size its cells do not divide loses no edge.
 */
export function windowRects(cells: Rect[], cols: number, rows: number, left: number, top: number, size: number): Rect[] {
  const sx = size / cols
  const sy = size / rows
  return cells.map(([x, y, w, h]) => {
    const x0 = Math.floor(left + x * sx)
    const y0 = Math.floor(top + y * sy)
    return [x0, y0, Math.ceil(left + (x + w) * sx) - x0, Math.ceil(top + (y + h) * sy) - y0]
  })
}
