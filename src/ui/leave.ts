import { useLayoutEffect, type RefObject } from 'react'
import { reducedMotion } from '@/lib/motion'

/** Longer than any way out in styles.css, in case its end is never told. */
const GONE_MS = 320

/**
 * Plays the way out of something React is taking off the page: a menu, a
 * dialog, a notice. Whoever opened it says "closed" and carries on at once; a
 * lifeless copy of what was there plays the exit and is gone. Call it from a
 * layout effect's cleanup, while the element is still on the page.
 *
 * The copy can be neither focused, pressed nor read out, and carries no id or
 * role, so nothing that looks for the open menu or dialog finds it. Nothing is
 * left behind with motion reduced or the window hidden.
 */
export function leaveBehind(el: HTMLElement) {
  if (reducedMotion() || document.hidden || !el.isConnected) return
  const copy = el.cloneNode(true) as HTMLElement
  const from = el.querySelectorAll<HTMLElement>('*')
  const to = copy.querySelectorAll<HTMLElement>('*')
  const scrolled: [HTMLElement, number, number][] = [[copy, el.scrollTop, el.scrollLeft]]
  from.forEach((one, i) => {
    const same = to[i]!
    same.removeAttribute('id')
    if (one.scrollTop || one.scrollLeft) scrolled.push([same, one.scrollTop, one.scrollLeft])
    if (one instanceof HTMLInputElement || one instanceof HTMLTextAreaElement) (same as HTMLInputElement).value = one.value
    else if (one instanceof HTMLCanvasElement && one.width && one.height) (same as HTMLCanvasElement).getContext('2d')?.drawImage(one, 0, 0)
    // A page or a film in it would start again: its place is kept, empty.
    else if (one instanceof HTMLIFrameElement || one instanceof HTMLMediaElement) {
      same.removeAttribute('src')
      same.removeAttribute('autoplay')
    }
  })
  for (const name of ['id', 'role', 'data-kryo-float', 'aria-modal', 'aria-label', 'tabindex']) copy.removeAttribute(name)
  copy.setAttribute('aria-hidden', 'true')
  copy.inert = true
  copy.dataset.leaving = ''
  if (getComputedStyle(el).position !== 'fixed') {
    const box = el.getBoundingClientRect()
    Object.assign(copy.style, { position: 'fixed', left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px`, margin: '0', zIndex: '600' })
  }
  queueMicrotask(() => {
    // Still there: React only ran the effect again (StrictMode).
    if (el.isConnected) return
    document.body.append(copy)
    for (const [one, top, left] of scrolled) one.scrollTo(left, top)
    copy.addEventListener('animationend', (e) => { if (e.target === copy) copy.remove() })
    window.setTimeout(() => copy.remove(), GONE_MS)
  })
}

/** `ref={leaves}` on a card or a notice: it plays its way out when it goes. */
export const leaves = (el: HTMLElement | null) => {
  if (el) return () => leaveBehind(el)
}

/** The same for an element that has a ref of its own. */
export function useLeave(ref: RefObject<HTMLElement | null>) {
  useLayoutEffect(() => {
    const el = ref.current
    if (el) return () => leaveBehind(el)
  }, [ref])
}

/** Where the last press was, and when: what a dialog grows from. */
let press: { x: number; y: number; at: number } | null = null
if (typeof document !== 'undefined') {
  document.addEventListener('pointerdown', (e) => { press = { x: e.clientX, y: e.clientY, at: performance.now() } }, true)
  // Opened from the keyboard, it grows from its own middle.
  document.addEventListener('keydown', () => { press = null }, true)
}

/** A dialog grows from the press that opened it. Call it before its first paint. */
export function growFromPress(panel: HTMLElement) {
  if (!press || performance.now() - press.at > 1500) return
  panel.style.transformOrigin = `${press.x - panel.offsetLeft}px ${press.y - panel.offsetTop}px`
}
