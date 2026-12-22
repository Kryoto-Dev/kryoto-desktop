// kryo.to's lib/picture-reveal.ts, copied.

/** How many pictures may resolve at the same moment. */
const AT_ONCE = 6
/** As long as `--kx-ms-resolve` (styles/motion.css), and a frame. */
const RESOLVE_MS = 640
let resolving = 0

/**
 * Whether this picture, just loaded, may resolve out of its cells. The first
 * few on the screen do; the rest of a wall of covers, and one that is not in
 * view, only fade in: the cells are a mask drawn again every frame, and two
 * dozen of them at once is more than a modest computer keeps up with.
 */
export function mayResolve(img: HTMLElement): boolean {
  if (resolving >= AT_ONCE) return false
  const box = img.getBoundingClientRect()
  if (box.bottom < 0 || box.top > window.innerHeight || box.right < 0 || box.left > window.innerWidth) return false
  resolving++
  setTimeout(() => { resolving-- }, RESOLVE_MS)
  return true
}
