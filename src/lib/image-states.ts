/**
 * Every picture in a window that fails to load, whoever drew it: marked
 * `data-failed`, so shelf.css hides it and the box it sits in (its own
 * shape, on the surface's colour) holds the place, never the browser's
 * broken-image icon and alt text. A later load of the same element (a new
 * address, Try again) clears it.
 *
 * One pair of capture listeners per window (error and load do not bubble,
 * but they are captured), installed by each page's entry before the first
 * render. Parts with a designed failed state of their own (Face, Art,
 * GameBanner, the tray) still draw it; this is the floor under the rest:
 * screenshots, achievement icons, chat pictures, search and Add game covers.
 */
export function watchImageStates(doc: Document = document): () => void {
  const failed = (e: Event) => {
    if (e.target instanceof HTMLImageElement) e.target.dataset.failed = ''
  }
  const loaded = (e: Event) => {
    if (e.target instanceof HTMLImageElement && 'failed' in e.target.dataset) delete e.target.dataset.failed
  }
  doc.addEventListener('error', failed, true)
  doc.addEventListener('load', loaded, true)
  return () => {
    doc.removeEventListener('error', failed, true)
    doc.removeEventListener('load', loaded, true)
  }
}
