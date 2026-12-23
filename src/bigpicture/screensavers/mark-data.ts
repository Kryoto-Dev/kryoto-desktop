import { icon } from '../../ui/logo/scenes.mjs'

/**
 * The logo's icon as matrix dots, two by two to its unit: `#` a lit dot, `.`
 * a trace, the grid showing through. Its dots are square, so a grid that shows
 * it sets its rows as far apart as its columns (MARK_ROW_PITCH).
 */
const grid = icon(2, 0)

export const MARK_COLS = grid.W
export const MARK_ROWS = grid.H
export const MARK_ROW_PITCH = 1
export const MARK_DOTS: readonly string[] = Array.from({ length: MARK_ROWS }, (_, y) =>
  Array.from(grid.b.subarray(y * MARK_COLS, (y + 1) * MARK_COLS), (v) => (v ? '#' : '.')).join(''),
)
