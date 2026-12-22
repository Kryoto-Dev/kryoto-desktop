'use client'

/**
 * The motion for Kryoto's pixel icons (`pixel-icons.tsx`), and the Classic
 * style: it loads the classic shapes (`pixel-icons-classic.ts`) only on a page
 * in that style, fills them into the icons, and its CSS switches the pictures.
 *
 * `<PixelIconMotion />` is mounted once per app. From then on, hovering or
 * focusing a button, link, tab or menu item moves the icons inside it once, in
 * either style: up a cell and back (`LIFT`), or the icon's own motion where
 * that says what it does (`ANIM`). It is one short eased movement of the
 * picture itself, or of the part its drawing marks, and it ends exactly where
 * it began. Nothing in the markup changes: the browser animates what is
 * already there.
 *
 * An icon with `animate-spin` turns while it spins; the spinner (`Loader2`)
 * runs an arc around a dim ring, cell by cell. Nothing plays with reduced
 * motion (the system's setting, or `data-motion="reduced"`).
 *
 * `<PixelSplash icon="Download" />` is the big variant, for empty states,
 * setups and splash screens: the picture rises into place row by row, with
 * the thin double line of the K// mark behind it, and then holds still. It
 * stays pixel art in the Classic style too.
 *
 * THE SAME FILE LIVES IN EVERY KRYOTO FRONTEND; see `pixel-icons.tsx`.
 */

import { useEffect, type CSSProperties, type ReactElement } from 'react'
import { BIG, PIXEL_BIG_CSS, bigBands, hasBig } from './pixel-big'
import { PIXEL_SCENE_CSS } from './pixel-scene'
import { ANIM, GRID, LIFT, artOffset, boxOf, cellsOf, fitOf, gridPaths, iconPaths, type Grid, type IconAnim, type LucideIcon, type PixelIconName } from './pixel-icons'

type Motion = { frames: Keyframe[]; ms: number }

const OUT = 'cubic-bezier(.2,.7,.3,1)'
const BACK = 'cubic-bezier(.45,0,.3,1)'

/** One hover's movement as keyframes. `unit` is a cell in the picture's own units. It starts and ends on the still picture. */
export function motionOf(anim: IconAnim, unit = 1, grid: number = GRID): Motion {
  // Smooth edges while it moves; the crisp ones are back the moment it ends.
  const smooth = (frames: Keyframe[]): Keyframe[] => frames.map((f) => ({ shapeRendering: 'auto', ...f }))
  const outAndBack = (away: Keyframe, home: Keyframe, ms: number): Motion => ({
    frames: smooth([{ ...home, easing: OUT }, { ...away, offset: 0.4, easing: BACK }, home]),
    ms,
  })
  const slide = (x: number, y: number) => `translate(${+(x * unit).toFixed(2)}px, ${+(y * unit).toFixed(2)}px)`
  switch (anim.k) {
    case 'move':
      return outAndBack({ transform: slide(anim.x, anim.y) }, { transform: slide(0, 0) }, 280)
    case 'pass': {
      // Out past the edge of the box, and in again from the other side.
      const far = grid + 1
      return {
        frames: smooth([
          { transform: slide(0, 0), offset: 0, easing: 'cubic-bezier(.5,0,.9,.6)' },
          { transform: slide(anim.x * far, anim.y * far), offset: 0.42, easing: 'steps(1, end)' },
          { transform: slide(-anim.x * far, -anim.y * far), offset: 0.43, easing: 'cubic-bezier(.1,.6,.2,1)' },
          { transform: slide(0, 0), offset: 1 },
        ]),
        ms: 440,
      }
    }
    case 'swing': {
      const transformOrigin = `${anim.at[0] * 100}% ${anim.at[1] * 100}%`
      const to = (deg: number, offset: number) => ({ transform: `rotate(${deg}deg)`, transformOrigin, offset, easing: 'ease-in-out' })
      return { frames: smooth([to(0, 0), to(anim.deg, 0.28), to(-anim.deg / 2, 0.64), to(0, 1)]), ms: 380 }
    }
    case 'turn':
      return { frames: smooth([{ transform: 'rotate(0deg)', easing: BACK }, { transform: `rotate(${anim.deg}deg)` }]), ms: Math.abs(anim.deg) > 180 ? 440 : 340 }
    case 'beat':
      return outAndBack({ transform: `scale(${anim.to ?? 1.16})` }, { transform: 'scale(1)' }, 280)
    case 'grow':
      return outAndBack({ transform: `scaleY(${anim.to})`, transformOrigin: '50% 100%' }, { transform: 'scaleY(1)', transformOrigin: '50% 100%' }, 320)
    case 'blink':
      return outAndBack({ transform: 'scaleY(0.15)' }, { transform: 'scaleY(1)' }, 260)
    case 'flip':
      return outAndBack({ transform: 'scaleX(0.12)' }, { transform: 'scaleX(1)' }, 340)
    case 'fade':
      return outAndBack({ opacity: 0.2 }, { opacity: 1 }, 340)
  }
}

/** The spinner: an arc around the ring its picture draws, `TURN` steps to a full turn. */
const TURN = 24
const TURN_STEP = 45
const ARC = 135
const spinner: Partial<Record<Grid, Array<[string, string]>>> = {}
export function spinnerFrames(grid: Grid = GRID): Array<[string, string]> {
  const ring = cellsOf('Loader', grid)
  const mid = (grid - 1) / 2
  const angle = (x: number, y: number) => ((Math.atan2(x - mid, mid - y) * 180) / Math.PI + 360) % 360
  return (spinner[grid] ??= Array.from({ length: TURN }, (_, i) => {
    const from = (i * 360) / TURN
    return gridPaths(ring.map((row, y) => row.map((v, x) => (!v ? 0 : (angle(x, y) - from + 360) % 360 < ARC ? 2 : 1))))
  }))
}

// --- playing -------------------------------------------------------------------

/** Whether `el` holds still, for a reader who asked for less motion. */
function still(el: Element): boolean {
  if (el.closest('[data-motion="reduced"]')) return true
  if (el.closest('[data-motion="full"]')) return false
  return typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches
}

/** Move one icon once. It is on its still picture before and after. */
export function playIcon(svg: SVGSVGElement, force = false): void {
  if (svg.hasAttribute('data-kp-loop')) return
  if (!force && still(svg)) return
  const name = svg.getAttribute('data-kp') as PixelIconName | null
  const inner = svg.querySelector<SVGSVGElement>(':scope > svg.kp-p')
  if (!name || !inner) return
  const lines = document.documentElement.hasAttribute('data-kp-classic') && inClassic()
  const part = svg.querySelector<SVGGraphicsElement>(lines ? ':scope > use.kp-m' : ':scope > svg.kp-p > path.kp-m')
  // Pointed at again while it is still moving: let it finish.
  if (!part?.animate || part.getAnimations().length) return
  // Measured again where it stands now: a pop-in may have been mid-scale before.
  if (!lines) snapIcon(svg)
  const anim = ANIM[name] ?? LIFT
  const grid = Number(inner.dataset.kpG) || GRID
  const { frames, ms } = lines ? motionOf(anim, 24 / GRID) : motionOf(anim, 1, grid)
  const play = part.animate(frames, ms)
  if (anim.k !== 'pass') return
  // It leaves through the edge of its box, so nothing shows outside that meanwhile.
  const box = lines ? svg : inner
  box.style.overflow = 'hidden'
  const done = () => box.style.removeProperty('overflow')
  play.finished.then(done, done)
}

/** Play every icon under `root` (the gallery and the recordings use this). */
export function playIcons(root: ParentNode, force = false, limit = Infinity): void {
  const icons =
    root instanceof SVGSVGElement && root.matches('.kp-icon') ? [root] : Array.from(root.querySelectorAll<SVGSVGElement>('svg.kp-icon'))
  icons.slice(0, limit).forEach((svg) => playIcon(svg, force))
}

const HOST =
  'a[href], button, summary, label, [role="button"], [role="link"], [role="menuitem"], [role="menuitemradio"], [role="menuitemcheckbox"], [role="tab"], [role="option"], [role="switch"], [data-kp-host]'

let installed = 0
let current: Element | null = null
let loopTimer: ReturnType<typeof setInterval> | null = null
/** The spinners on the page. Their timer runs only while there is one. */
const spinners = new Set<SVGSVGElement>()
const SPINNER = 'svg.kp-icon[data-kp-loop="loop"]'

function syncLoopTimer() {
  if (spinners.size && !loopTimer) loopTimer = setInterval(loopTick, TURN_STEP)
  else if (!spinners.size && loopTimer) {
    clearInterval(loopTimer)
    loopTimer = null
  }
}

function trackSpinners(node: Element, add: boolean) {
  const found = node.matches(SPINNER) ? [node] : node.querySelectorAll(SPINNER)
  found.forEach((svg) => (add ? spinners.add(svg as SVGSVGElement) : spinners.delete(svg as SVGSVGElement)))
}

function onOver(e: PointerEvent) {
  const target = e.target as Element | null
  if (!target?.closest) return
  const host = target.closest(HOST) ?? target.closest('svg.kp-icon')
  if (!host || host === current) return
  current = host
  playIcons(host, false, 4)
}

function onOut(e: PointerEvent) {
  const next = e.relatedTarget as Node | null
  if (current && (!next || !current.contains(next))) current = null
}

function onFocus(e: FocusEvent) {
  const target = e.target as Element | null
  if (!target?.matches) return
  let visible: boolean
  try {
    visible = target.matches(':focus-visible')
  } catch {
    visible = true
  }
  if (visible) playIcons(target, false, 4)
}

/** Every spinner shows the same moment, so two on one page turn together. */
function loopTick() {
  if (document.hidden) return
  const step = Math.floor(performance.now() / TURN_STEP) % TURN
  for (const svg of spinners) {
    if (still(svg)) continue
    const inner = svg.querySelector<SVGSVGElement>(':scope > svg.kp-p')
    const frame = spinnerFrames(Number(inner?.dataset.kpG) === 12 ? 12 : 14)[step]
    const paths = inner?.querySelectorAll(':scope > path')
    if (!frame || !paths || paths[1]?.getAttribute('d') === frame[1]) continue
    paths[0]?.setAttribute('d', frame[0])
    paths[1]?.setAttribute('d', frame[1])
  }
}

// --- whole device pixels ---------------------------------------------------------

/**
 * Square cells, every one the same size. The server picks a viewBox from the
 * icon's CSS size, but the screen's scale (125%, 150%) and where the icon
 * lands (half a pixel in, beside text) can still put cell edges between
 * device pixels, and then some cells draw a pixel wider or taller than the
 * rest. On the page, each icon's pixel picture is re-fitted to the device
 * pixels it actually covers: the drawing that suits them best (`fitOf`), whole
 * pixels per cell, the picture centred, its edges on the pixel grid.
 */
function applyIconSnap(svg: SVGSVGElement, inner: SVGSVGElement, box: DOMRect, dpr: number) {
  const name = svg.getAttribute('data-kp') as PixelIconName
  const across = box.width * dpr
  const { grid, cell } = fitOf(across)
  const span = across / cell
  const [dx, dy] = artOffset(name, grid)
  const edge = (start: number, off: number) => {
    const at = start * dpr + ((span - grid) / 2 - off) * cell
    return -(Math.round(at) - start * dpr) / cell
  }
  const view = `${edge(box.left, dx).toFixed(4)} ${edge(box.top, dy).toFixed(4)} ${span.toFixed(4)} ${span.toFixed(4)}`
  if (inner.getAttribute('viewBox') !== view) inner.setAttribute('viewBox', view)
  if (inner.dataset.kpG === String(grid)) return
  // The page's scale asks for the other drawing than the one the server picked.
  inner.dataset.kpG = String(grid)
  const loop = svg.getAttribute('data-kp-loop') === 'loop'
  const paths = loop ? spinnerFrames(grid)[0] : iconPaths(name, svg.hasAttribute('data-kp-filled'), grid)
  inner.querySelectorAll(':scope > path').forEach((path, i) => path.setAttribute('d', paths?.[i] ?? ''))
}

function snapIcon(svg: SVGSVGElement) {
  const inner = svg.querySelector<SVGSVGElement>(':scope > svg.kp-p')
  if (!inner) return
  const box = svg.getBoundingClientRect()
  if (!box.width || !box.height) return
  applyIconSnap(svg, inner, box, window.devicePixelRatio || 1)
}

/**
 * The 3x3 matrix (components/ui/matrix.tsx) gets the same care. It lays its
 * nine dots out in whole CSS pixels, which are whole device pixels only at
 * 100%, 200% or 300%; at 125% or 150% a 3 px dot is 3.75 device pixels and
 * the dots draw unequal again. There, dots, gaps and edges are counted in
 * device pixels instead.
 */
const lastMatrixSnap = new WeakMap<HTMLElement, string>()

function applyMatrixSnap(el: HTMLElement, across: number, dpr: number) {
  const unit = Number.isInteger(dpr) ? 1 : dpr
  const box = across * unit
  const dot = Math.max(2, Math.floor(box * 0.29))
  const gap = Math.max(1, Math.floor((box - 3 * dot) / 2.6))
  const edge = Math.max(0, Math.floor((box - 3 * dot - 2 * gap) / 2))
  const key = `${dot}|${gap}|${edge}|${unit}`
  if (lastMatrixSnap.get(el) === key) return
  lastMatrixSnap.set(el, key)
  const px = (n: number) => `${+(n / unit).toFixed(4)}px`
  Object.assign(el.style, {
    gridTemplateColumns: `repeat(3, ${px(dot)})`,
    gridTemplateRows: `repeat(3, ${px(dot)})`,
    gap: px(gap),
    placeContent: 'start',
    padding: `${px(edge)} 0 0 ${px(edge)}`,
    boxSizing: 'border-box',
  })
  // Rounding a dot this small only blurs its corners.
  el.style.setProperty('--kryo-m-r', dot < 6 ? '0' : '')
}

const SNAPPED = 'svg.kp-icon, .kryo-matrix'
let snapQueued = false
const snapPending = new Set<Element>()
function queueSnap(els: Iterable<Element>) {
  for (const el of els) snapPending.add(el)
  if (snapQueued) return
  snapQueued = true
  // A timer, not requestAnimationFrame: a tab opened in the background never
  // gets an animation frame, and its icons would stay unfitted until shown.
  setTimeout(() => {
    snapQueued = false
    const batch = [...snapPending]
    snapPending.clear()
    if (!batch.length) return
    const dpr = window.devicePixelRatio || 1
    // Phase 1: batch every layout read before any DOM/style write (avoids forced reflow thrashing).
    const iconReads: Array<{ svg: SVGSVGElement; inner: SVGSVGElement; box: DOMRect }> = []
    const matrixReads: Array<{ el: HTMLElement; width: number }> = []
    for (const el of batch) {
      if (!el.isConnected) continue
      if (el instanceof SVGSVGElement) {
        const inner = el.querySelector<SVGSVGElement>(':scope > svg.kp-p')
        if (!inner) continue
        const box = el.getBoundingClientRect()
        if (box.width && box.height) iconReads.push({ svg: el, inner, box })
      } else if (el instanceof HTMLElement) {
        const width = el.getBoundingClientRect().width
        if (width) matrixReads.push({ el, width })
      }
    }
    // Phase 2: batch every DOM/style write.
    for (const r of iconReads) applyIconSnap(r.svg, r.inner, r.box, dpr)
    for (const r of matrixReads) applyMatrixSnap(r.el, r.width, dpr)
  }, 0)
}
const snapAll = () => queueSnap(document.querySelectorAll(SNAPPED))

// --- the Classic style -------------------------------------------------------
// The classic shapes are a module of their own (`pixel-icons-classic.ts`),
// loaded only on a page in the Classic style, so nobody on Pixel downloads
// them. Every icon already holds a `<use>` of its shape; the shapes go into one
// sprite appended to <body>, outside anything React draws, and
// `data-kp-classic` on <html> tells the CSS the pictures are there to show.

let classic: Record<string, string> | null = null
let classicLoading: Promise<void> | null = null
const inClassic = () => document.documentElement.getAttribute('data-icons') === 'classic'

function loadClassic(): Promise<void> {
  classicLoading ??= import('./pixel-icons-classic').then(
    (m) => {
      classic = m.CLASSIC
    },
    () => {
      // Offline or a failed chunk: the pixel pictures stay, and the next switch tries again.
      classicLoading = null
    },
  )
  return classicLoading
}

function addClassicSprite() {
  if (!classic || document.getElementById('kp-classic')) return
  const sprite = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  sprite.id = 'kp-classic'
  sprite.setAttribute('aria-hidden', 'true')
  sprite.setAttribute('width', '0')
  sprite.setAttribute('height', '0')
  sprite.setAttribute('style', 'position:absolute;width:0;height:0;overflow:hidden')
  sprite.innerHTML =
    // What a struck-through icon is cut with, so the line stands clear of it.
    '<mask id="kp-off" maskUnits="userSpaceOnUse" x="-1" y="-1" width="26" height="26"><rect x="-1" y="-1" width="26" height="26" fill="#fff"/><path d="M0 0l24 24" fill="none" stroke="#000" stroke-width="6"/></mask>' +
    Object.entries(classic)
      .map(([name, shape]) => {
        const [stays, moves] = shape.split('|')
        return `<symbol id="kp-c-${name}">${stays}</symbol><symbol id="kp-m-${name}">${moves}</symbol>`
      })
      .join('')
  document.body.appendChild(sprite)
  document.documentElement.setAttribute('data-kp-classic', '')
}

/** The style is Classic now (at start, from Appearance, or Kryoto Desktop's own setting): make sure the shapes are there. */
function onStyle() {
  if (!inClassic()) return
  if (classic) addClassicSprite()
  else void loadClassic().then(addClassicSprite)
}

// Started as soon as this module runs, while the page is still hydrating, so
// the classic pictures are usually there by the time the icons are.
if (typeof document !== 'undefined' && inClassic()) void loadClassic()

function onAdded(records: MutationRecord[]) {
  const found: Element[] = []
  for (const r of records) {
    r.removedNodes.forEach((n) => {
      if (n instanceof Element && !n.isConnected) trackSpinners(n, false)
    })
    r.addedNodes.forEach((n) => {
      if (!(n instanceof Element) || !n.isConnected) return
      if (n.matches(SNAPPED)) found.push(n)
      // A picture that turned solid (a liked heart) is new inside the same icon.
      else if (n.matches('svg.kp-p') && n.parentElement) found.push(n.parentElement)
      else n.querySelectorAll(SNAPPED).forEach((s) => found.push(s))
      trackSpinners(n, true)
    })
  }
  if (found.length) queueSnap(found)
  syncLoopTimer()
}

let observer: MutationObserver | null = null
let styleObserver: MutationObserver | null = null
let dprQuery: MediaQueryList | null = null
function watchScale() {
  dprQuery?.removeEventListener('change', onScale)
  dprQuery = matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`)
  dprQuery.addEventListener('change', onScale)
}
function onScale() {
  watchScale()
  snapAll()
}
let resizeTimer: ReturnType<typeof setTimeout> | null = null
function onResize() {
  if (resizeTimer) clearTimeout(resizeTimer)
  resizeTimer = setTimeout(snapAll, 150)
}
// Fitting depends on where an icon sits, and that moves after the first fit:
// web fonts arrive and re-flow the text an icon sits beside, images load,
// a panel opens. Fit again once each of those settles.
function refitWhenSettled() {
  document.fonts?.ready.then(snapAll, () => {})
  if (document.readyState !== 'complete') window.addEventListener('load', snapAll, { once: true })
  setTimeout(snapAll, 1000)
}
// A transition that ends can have moved icons outside the element itself (a
// bar that grows re-centres its neighbours), so it re-checks them all, once.
function onTransitionEnd() {
  onResize()
}
// Anything else that moves an icon by a fraction of a pixel (a bar whose
// contents load late and re-centre it) is caught by a slow re-check while the
// page is visible; an icon that has not moved is left untouched.
let refitTimer: ReturnType<typeof setInterval> | null = null
function refitTick() {
  if (document.visibilityState === 'visible') snapAll()
}

function install(): () => void {
  installed += 1
  if (installed === 1) {
    document.addEventListener('pointerover', onOver, { passive: true })
    document.addEventListener('pointerout', onOut, { passive: true })
    document.addEventListener('focusin', onFocus)
    trackSpinners(document.body, true)
    syncLoopTimer()
    observer = new MutationObserver(onAdded)
    observer.observe(document.body, { childList: true, subtree: true })
    styleObserver = new MutationObserver(onStyle)
    styleObserver.observe(document.documentElement, { attributes: true, attributeFilter: ['data-icons'] })
    onStyle()
    window.addEventListener('resize', onResize, { passive: true })
    watchScale()
    snapAll()
    refitWhenSettled()
    document.addEventListener('transitionend', onTransitionEnd, { passive: true })
    refitTimer = setInterval(refitTick, 3000)
  }
  return () => {
    installed -= 1
    if (installed > 0) return
    document.removeEventListener('pointerover', onOver)
    document.removeEventListener('pointerout', onOut)
    document.removeEventListener('focusin', onFocus)
    if (loopTimer) clearInterval(loopTimer)
    loopTimer = null
    if (resizeTimer) clearTimeout(resizeTimer)
    resizeTimer = null
    spinners.clear()
    if (refitTimer) clearInterval(refitTimer)
    refitTimer = null
    document.removeEventListener('transitionend', onTransitionEnd)
    observer?.disconnect()
    observer = null
    styleObserver?.disconnect()
    styleObserver = null
    window.removeEventListener('resize', onResize)
    window.removeEventListener('load', snapAll)
    dprQuery?.removeEventListener('change', onScale)
    dprQuery = null
  }
}

/** The Pixel/Classic switch and the classic spinner, for every icon. */
export const PIXEL_ICON_CSS = `
svg.kp-icon, svg.kp-icon > svg.kp-p { overflow: visible }
html[data-icons="classic"][data-kp-classic] svg.kp-icon > svg.kp-p { display: none }
html[data-icons="classic"][data-kp-classic] svg.kp-icon > use.kp-l { display: inline }
html[data-icons="classic"] svg.kp-icon.kp-spin { animation: kp-turn 1s linear infinite; transform-origin: center }
@keyframes kp-turn { to { transform: rotate(360deg) } }
svg.kp-icon .kp-m { transform-box: fill-box; transform-origin: 50% 50% }
html:not([data-icons="classic"]) svg.kp-spin:not([data-kp="Loader"]) path.kp-m { shape-rendering: auto; animation: kp-half 1.5s cubic-bezier(.6,0,.4,1) infinite }
@keyframes kp-half { 50% { transform: rotate(180deg); animation-timing-function: cubic-bezier(.6,0,.4,1) } to { transform: rotate(360deg) } }
svg.kp-splash { display: block; overflow: visible }
svg.kp-splash > path { animation: kp-rise .26s cubic-bezier(.2,.7,.3,1) backwards; animation-delay: calc(var(--kp-row) * 28ms) }
svg.kp-splash > path.kp-lines { animation: kp-in .3s ease-out .5s backwards }
@keyframes kp-rise { from { opacity: 0; transform: translateY(1px) } }
@keyframes kp-in { from { opacity: 0 } }
[data-motion="reduced"] :is(svg.kp-spin path.kp-m, svg.kp-splash > path) { animation: none !important }
@media (prefers-reduced-motion: reduce) {
  :is(svg.kp-spin path.kp-m, svg.kp-splash > path):not([data-motion="full"] *) { animation: none !important }
}
`

/** Where an app without kryo.to's own setting keeps the Pixel/Classic choice (the same key kryo.to uses). */
export const ICON_STYLE_KEY = 'kryo-icons'

/** The choice saved on this device: Kryoto's pixel icons unless Classic was picked. */
export function storedIconStyle(): 'pixel' | 'classic' {
  try {
    return localStorage.getItem(ICON_STYLE_KEY) === 'classic' ? 'classic' : 'pixel'
  } catch {
    return 'pixel'
  }
}

/** Show pixel or classic icons from now on, and remember it on this device. */
export function setIconStyle(style: 'pixel' | 'classic') {
  if (style === 'classic') document.documentElement.setAttribute('data-icons', 'classic')
  else document.documentElement.removeAttribute('data-icons')
  try {
    localStorage.setItem(ICON_STYLE_KEY, style)
  } catch {
    /* storage blocked: the choice lasts until the app closes */
  }
}

/**
 * Mount once near the root of an app: the style switch and the motion.
 * `stored`: the app has no other source for the choice (Forge, the
 * Minecraft launcher), so apply what this device saved.
 */
export function PixelIconMotion({ stored = false }: { stored?: boolean }): ReactElement {
  useEffect(() => {
    if (stored && storedIconStyle() === 'classic') document.documentElement.setAttribute('data-icons', 'classic')
  }, [stored])
  useEffect(() => install(), [])
  return (
    <style href="kryoto-pixel-icons" precedence="default">
      {PIXEL_ICON_CSS + PIXEL_SCENE_CSS + PIXEL_BIG_CSS}
    </style>
  )
}

// --- the big variant -------------------------------------------------------------

/** The outline of a picture's cells, as thin lines `step` cells down and to the right of it. */
function linesPath(grid: number[][], step: number): string {
  const on = (x: number, y: number) => Boolean(grid[y]?.[x])
  let d = ''
  for (let y = 0; y <= GRID; y++)
    for (let x = 0; x <= GRID; x++) {
      if (on(x, y) !== on(x, y - 1)) d += `M${x + step} ${y + step}h1`
      if (on(x, y) !== on(x - 1, y)) d += `M${x + step} ${y + step}v1`
    }
  return d
}

/** From this many pixels across, the double line has room to be two lines. */
const LINES_FROM = 72

/**
 * The big variant of an icon, for empty states and setups. The icons used at
 * this size have a drawing of their own (`pixel-big.tsx`, shown at a multiple
 * of 48 pixels); any other is its own icon, larger. Its rows rise into
 * place from the bottom up in about half a second, then the double line the
 * K// mark wears comes in behind them, and the picture holds still. Whole
 * from the start with reduced motion.
 */
export function PixelSplash({
  icon,
  className,
  style,
  label,
}: {
  /** The icon itself (`icon={Download}`) or its picture's name. */
  icon: PixelIconName | LucideIcon
  className?: string
  style?: CSSProperties
  /** Read out instead of the picture; without it the picture is decorative. */
  label?: string
}) {
  const name = (typeof icon === 'string' ? icon : icon.displayName) as PixelIconName
  if (hasBig(name)) {
    const bands = bigBands(name)
    return (
      <svg
        key={name}
        viewBox={`0 0 ${BIG} ${BIG}`}
        className={`kp-splash ${className ?? ''}`.trim()}
        style={style}
        fill="currentColor"
        shapeRendering="crispEdges"
        role={label ? 'img' : undefined}
        aria-label={label}
        aria-hidden={label ? undefined : true}
        data-kp-splash={name}
      >
        {bands.map((band, i) =>
          band.length ? (
            <g key={i} style={{ '--kp-row': bands.length - 1 - i } as CSSProperties}>
              {band.map(({ shade, d }) => <path key={shade} className={`kb-${shade}`} d={d} />)}
            </g>
          ) : null,
        )}
      </svg>
    )
  }
  const [dx, dy] = artOffset(name)
  const grid = cellsOf(name).map((row) => row.map((v) => (v ? 1 : 0)))
  const lined = (boxOf(undefined, className ?? '') ?? LINES_FROM) >= LINES_FROM
  return (
    <svg
      // A new picture (the next step of a setup) rises from the start.
      key={name}
      viewBox={`${dx} ${dy} ${GRID} ${GRID}`}
      className={`kp-splash ${className ?? ''}`.trim()}
      style={style}
      fill="currentColor"
      shapeRendering="crispEdges"
      role={label ? 'img' : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      data-kp-splash={name}
    >
      {lined ? (
        <path className="kp-lines" d={linesPath(grid, 0.28) + linesPath(grid, 0.56)} fill="none" stroke="currentColor" strokeWidth={0.1} strokeLinecap="square" opacity={0.7} />
      ) : null}
      {grid.map((row, y) =>
        row.some(Boolean) ? (
          // A hair taller than a row, so no line shows between rows where a cell is not a whole number of pixels.
          <path key={y} d={gridPaths(grid.map((r, i) => (i === y ? r : [])))[0].replaceAll('v1h', 'v1.06h')} style={{ '--kp-row': GRID - 1 - y } as CSSProperties} />
        ) : null,
      )}
    </svg>
  )
}
