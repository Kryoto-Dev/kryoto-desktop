/**
 * The client window's size kept inside the screen it opens on, as a plain
 * function (no app imports) so `pnpm test` runs it. At 150% a 1920 by 1080
 * screen is 1280 by 720 in the window's own pixels, less the taskbar: the
 * client's 1280 by 800 opened past its bottom edge, where nothing could
 * reach the edge to resize it (KB-0321).
 */
export type Size = { width: number; height: number }

/** Room left around the window on each side, so its edges stay in reach. */
export const SCREEN_MARGIN = 16

/**
 * `size` and `min`, both no larger than `room` (the work area, in logical
 * pixels, or null when the screen is unknown) less the margin.
 */
export function fitWindow(size: Size, min: Size, room: Size | null): { size: Size; min: Size } {
  if (!room) return { size, min }
  const width = Math.max(1, Math.floor(room.width - 2 * SCREEN_MARGIN))
  const height = Math.max(1, Math.floor(room.height - 2 * SCREEN_MARGIN))
  const fitMin = { width: Math.min(min.width, width), height: Math.min(min.height, height) }
  return {
    size: { width: Math.round(Math.min(size.width, width)), height: Math.round(Math.min(size.height, height)) },
    min: fitMin,
  }
}

/** A screen's work area, in physical pixels (one space across all monitors). */
export type Area = { x: number; y: number; width: number; height: number; scale: number }

/**
 * Where a saved window goes back to: on the screen its title bar was on,
 * moved in so all of it is on that screen. Null when that screen is gone
 * (unplugged, or the layout changed): the window is centred instead. `x`/`y`
 * are the outer top-left in physical pixels, `size` the inner size in logical
 * pixels. A maximized window's corner sits a few pixels off its screen, so a
 * point inside the title bar decides, not the corner.
 */
export function placeOnScreen(at: { x: number; y: number }, size: Size, areas: Area[]): { x: number; y: number; area: Area } | null {
  const probe = { x: at.x + 100, y: at.y + 20 }
  const area = areas.find((a) => probe.x >= a.x && probe.x < a.x + a.width && probe.y >= a.y && probe.y < a.y + a.height)
  if (!area) return null
  const w = Math.min(size.width * area.scale, area.width)
  const h = Math.min(size.height * area.scale, area.height)
  const clamp = (v: number, lo: number, hi: number) => Math.round(Math.max(lo, Math.min(v, hi)))
  return { x: clamp(at.x, area.x, area.x + area.width - w), y: clamp(at.y, area.y, area.y + area.height - h), area }
}
