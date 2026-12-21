/**
 * Kryoto's real K// mark, traced from public/brand/kryo-mark-ascii.png (the
 * same trace as Kryoto Desktop's src/ui/ascii/mark.ts). Never redrawn by hand.
 */
export const MARK_W = 415
export const MARK_H = 227
export const MARK_PATH =
  'M103 0h43v15h-43zM0 0h43v16h-43zM103 15h44v1h-44zM0 16h57v3h-57zM103 16h57v3h-57zM103 19h43v2h-43zM0 19h43v3h-43zM103 21h44v1h-44zM0 22h51v3h-51zM103 22h51v3h-51zM269 0h43v36h-43zM83 36h1v1h-1zM103 25h43v12h-43zM268 36h44v1h-44zM352 36h1v1h-1zM372 0h43v37h-43zM83 37h63v7h-63zM248 37h64v7h-64zM352 37h63v7h-63zM151 25h3v27h-3zM131 52h23v3h-23zM157 19h3v39h-3zM137 58h23v1h-23zM136 59h24v2h-24zM0 25h43v48h-43zM48 25h3v48h-3zM54 19h3v54h-3zM83 44h42v29h-42zM248 44h43v29h-43zM352 44h42v29h-42zM0 73h125v7h-125zM227 73h64v7h-64zM331 73h63v7h-63zM0 80h123v1h-123zM124 80h1v1h-1zM227 80h44v1h-44zM272 80h16v1h-16zM289 80h1v1h-1zM375 80h17v1h-17zM393 80h1v1h-1zM131 55h3v33h-3zM130 88h4v1h-4zM110 89h24v3h-24zM136 61h4v34h-4zM116 95h24v2h-24zM116 97h23v1h-23zM110 92h3v17h-3zM116 98h3v11h-3zM331 80h43v29h-43zM0 81h105v29h-105zM109 109h5v1h-5zM115 109h4v1h-4zM124 109h1v1h-1zM207 109h1v1h-1zM227 81h43v29h-43zM330 109h44v1h-44zM0 110h125v7h-125zM207 110h63v7h-63zM310 110h64v7h-64zM83 117h42v8h-42zM48 125h91v1h-91zM48 126h92v2h-92zM48 128h4v1h-4zM82 128h44v1h-44zM83 129h42v2h-42zM54 131h80v3h-80zM82 134h44v1h-44zM130 134h4v1h-4zM83 135h42v11h-42zM131 135h3v11h-3zM136 128h4v18h-4zM207 117h43v29h-43zM310 117h43v29h-43zM83 146h63v7h-63zM186 146h64v7h-64zM289 146h64v7h-64zM83 153h1v1h-1zM85 153h17v1h-17zM186 153h61v1h-61zM248 153h1v1h-1zM289 153h44v1h-44zM334 153h16v1h-16zM351 153h1v1h-1zM103 153h43v8h-43zM103 161h44v1h-44zM103 162h57v3h-57zM103 165h43v2h-43zM103 167h44v1h-44zM103 168h51v3h-51zM166 182h1v1h-1zM186 154h43v29h-43zM289 154h43v29h-43zM0 117h43v73h-43zM103 171h43v19h-43zM165 183h64v7h-64zM269 183h63v7h-63zM12 190h3v8h-3zM48 129h3v69h-3zM116 190h3v8h-3zM151 171h3v27h-3zM12 198h39v3h-39zM116 198h38v3h-38zM6 190h4v14h-4zM54 134h3v70h-3zM110 190h3v14h-3zM157 165h3v39h-3zM6 204h51v3h-51zM110 204h50v3h-50zM165 190h43v36h-43zM269 190h43v36h-43zM166 226h1v1h-1zM168 226h40v1h-40zM269 226h40v1h-40zM310 226h1v1h-1z'

/** The mark's character cells: 29 across, 6 down. */
export const COLS = 29
export const ROWS = 6
export const CELL_W = MARK_W / COLS
export const CELL_H = MARK_H / ROWS

/**
 * The K// as tiles of a wall: each character cell holds five covers, so a tile
 * has nearly a Steam header's shape and the zoom can go from one to the other.
 */
export const TILE_W = CELL_W
export const TILE_H = CELL_H / 5
export const TILE_ROWS = ROWS * 5

type Rect = [x: number, y: number, w: number, h: number]

export function markRects(): Rect[] {
  return [...MARK_PATH.matchAll(/M(\d+) (\d+)h(\d+)v(\d+)h-\d+z/g)].map(([, x, y, w, h]) => [Number(x), Number(y), Number(w), Number(h)])
}

/**
 * The tiles that are solid ink. Worked out from the rectangles rather than by
 * reading a canvas back: some browsers add noise to canvas reads.
 */
export function inkedTiles(): Set<string> {
  const rects = markRects()
  const out = new Set<string>()
  for (let r = 0; r < TILE_ROWS; r++)
    for (let c = 0; c < COLS; c++) {
      // A pixel in from the sides: the trace rounds to whole pixels.
      const x0 = c * TILE_W + 1
      const x1 = (c + 1) * TILE_W - 1
      const y0 = r * TILE_H
      const y1 = y0 + TILE_H
      let area = 0
      for (const [x, y, w, h] of rects)
        area += Math.max(0, Math.min(x1, x + w) - Math.max(x0, x)) * Math.max(0, Math.min(y1, y + h) - Math.max(y0, y))
      if (area / ((x1 - x0) * (y1 - y0)) > 0.8) out.add(`${c}:${r}`)
    }
  return out
}
