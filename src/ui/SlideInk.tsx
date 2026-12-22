import { useLayoutEffect, useRef } from 'react'
import { cn } from '@/lib/utils'

/** The rows it marks: every choice in one, and the chosen one. */
const ROWS = {
  /** A segmented control (`Segmented`). */
  seg: { item: '.k-seg__opt', chosen: '.k-seg__opt[aria-checked="true"]' },
  /** A list of sections down the side (Settings, Properties). */
  rail: { item: '.k-rail__item', chosen: '.k-rail__item:is([aria-current="true"], [aria-current="page"])' },
  /** The tabs in the title bar. */
  nav: { item: '.k-nav__tab', chosen: '.k-nav__tab[aria-current="page"]' },
} as const

type Edges = { l: number; r: number; t: number; b: number }

/** Where `el` is inside `row`, in the page's own pixels: an opening dialog's scale does not count. */
function boxIn(el: HTMLElement, row: HTMLElement) {
  let l = 0
  let t = 0
  for (let at: HTMLElement | null = el; at && at !== row; at = at.offsetParent as HTMLElement | null) {
    l += at.offsetLeft
    t += at.offsetTop
  }
  return { l, r: l + el.offsetWidth, t, b: t + el.offsetHeight }
}

/**
 * The one light of a row, which slides to what was chosen instead of each
 * choice drawing its own: kryo.to's `SlideInk` (components/shelf/tab-ink.tsx),
 * for Desktop's rows. Put it first inside the row, which must be positioned
 * and each choice in it too. It finds the chosen one by its aria state and
 * follows it as it changes or the row resizes. Only the light moves (`.kx-ink`,
 * styles/motion.css); until it has measured, the choices keep their own mark.
 */
export function SlideInk({ of, className }: { of: keyof typeof ROWS; className?: string }) {
  const ref = useRef<HTMLSpanElement>(null)

  useLayoutEffect(() => {
    const ink = ref.current
    const row = ink?.parentElement
    if (!ink || !row) return
    const { item, chosen } = ROWS[of]
    let at: Edges | null = null

    const place = (slide: boolean) => {
      const el = row.querySelector<HTMLElement>(chosen)
      if (!el || el.offsetWidth === 0) {
        ink.style.opacity = '0'
        at = null
        return
      }
      ink.style.opacity = ''
      // As big as what the row holds: one that scrolls holds more than it shows.
      let width = row.clientWidth
      let height = row.clientHeight
      for (const one of row.querySelectorAll<HTMLElement>(item)) {
        const box = boxIn(one, row)
        width = Math.max(width, box.r)
        height = Math.max(height, box.b)
      }
      const box = boxIn(el, row)
      const to: Edges = { l: box.l, r: box.r, t: box.t, b: height - box.b }
      if (at && to.l === at.l && to.r === at.r && to.t === at.t && to.b === at.b) return
      if (slide && at) {
        const across = to.l + to.r - at.l - at.r
        const down = to.t - at.t
        const way = Math.abs(down) > Math.abs(across) / 2 ? (down > 0 ? 'down' : 'up') : across > 0 ? 'right' : 'left'
        ink.dataset.slide = way
        // The pane beside a rail comes in from the same side.
        if (of === 'rail') document.documentElement.dataset.kxDir = way
      } else delete ink.dataset.slide
      at = to
      ink.style.width = `${width}px`
      ink.style.height = `${height}px`
      ink.style.setProperty('--kx-ink-l', `${to.l}px`)
      ink.style.setProperty('--kx-ink-r', `${to.r}px`)
      ink.style.setProperty('--kx-ink-t', `${to.t}px`)
      ink.style.setProperty('--kx-ink-b', `${to.b}px`)
    }
    place(false)
    ink.dataset.ready = ''

    // A row that changes size is followed at once; only a choice slides, and a
    // size that changes under it is caught up with when it has landed. On the
    // next frame, as every observer here does (KB-0251).
    let frame = 0
    let late = 0
    let landsAt = 0
    const follow = () => {
      const left = landsAt - performance.now()
      window.clearTimeout(late)
      if (left > 0) late = window.setTimeout(follow, left)
      else place(false)
    }
    const sizes = new ResizeObserver(() => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(follow)
    })
    const watch = () => {
      sizes.disconnect()
      sizes.observe(row)
      // What stands above a choice moves it too.
      for (const one of [...row.children, ...row.querySelectorAll(item)]) if (one !== ink) sizes.observe(one)
    }
    watch()
    const changes = new MutationObserver((records) => {
      if (records.some((r) => r.type === 'childList')) watch()
      landsAt = performance.now() + 400
      place(true)
    })
    changes.observe(row, { subtree: true, childList: true, attributes: true, attributeFilter: ['aria-current', 'aria-checked'] })
    return () => {
      cancelAnimationFrame(frame)
      window.clearTimeout(late)
      sizes.disconnect()
      changes.disconnect()
      delete ink.dataset.ready
      delete ink.dataset.slide
    }
  }, [of])

  return <span ref={ref} aria-hidden="true" className={cn('kx-ink', `kx-ink--${of}`, className)} />
}
