import { createElement, isValidElement, useSyncExternalStore, type ReactNode } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { Check } from '@/ui/pixel-icons'
import { call, errorText, isTauri, on } from '@/lib/bridge'
import { logWarn } from '@/lib/log'
import type { Inbox } from '@/hooks/useInbox'
import type { FindingsView } from '@/shell/SearchFindings'

/**
 * Menus over the Store.
 *
 * The Store is a native web view on top of the shell, so a menu drawn in the
 * shell's page would open *under* it. While the Store is on screen, menus that
 * reach over it are drawn in the Store's own page (a plain list on a kryo.to
 * page, `menus.rs` `draw_in_store`) or by one more web view inside the main
 * window, stacked above the Store (everything else). This side sends what to
 * draw and where, runs whatever gets picked, and keeps track of which menu is
 * open so its trigger can light up.
 *
 * With the Store off screen nothing comes through here: every menu, the
 * bell's list, the search's findings and tooltips are plain elements of the
 * shell's page (`MenuButton`, `useStoreShown`). That second view cannot be
 * see-through on Linux, where its corners came out square (KB-0273).
 */

export type PopupItem =
  | { id: string; label: string; hint?: string; icon?: string; danger?: boolean; disabled?: boolean; checked?: boolean }
  | { separator: true }
  | { heading: string }

/** The shell's colours as the menu in the Store's page needs them (that page has its own styles). */
export type MenuColors = {
  popover: string
  foreground: string
  border: string
  muted: string
  primary: string
  primaryForeground: string
  destructive: string
  destructiveForeground: string
  radius: string
  /** The one menu system's values (styles.css `--k-menu-*`), so the Store's page draws the same menu. */
  itemRadius: string
  pad: string
  shadow: string
  hover: string
  hoverForeground: string
  font: string
}

export type PopupLook = { palette: string; radius: string; font: string | undefined; season?: string; design?: string; density?: string; contrast?: string; transparency?: string; theme: 'light' | 'dark'; colors?: MenuColors }

export type PopupPayload =
  | { menu: string; kind: 'menu'; items: PopupItem[]; minWidth?: number; focus?: boolean; look: PopupLook }
  | { menu: string; kind: 'inbox'; inbox: Inbox; look: PopupLook }
  | { menu: string; kind: 'tip'; text: string; look: PopupLook }
  | { menu: string; kind: 'search'; view: FindingsView; look: PopupLook }

/** A menu entry the shell hands over: the same shape the page menus use. */
export type NativeEntry =
  | { label: string; onSelect: () => void; hint?: string; disabled?: boolean; danger?: boolean; icon?: ReactNode; checked?: boolean }
  | { separator: true }
  | { heading: string }

/** Where a menu hangs from: its trigger's box, in the main window. */
export type Anchor = { left: number; right: number; bottom: number }

let handlers = new Map<string, () => void>()
let current: string | null = null
const listeners = new Set<(open: string | null) => void>()
const hoverListeners = new Set<(inside: boolean) => void>()
const pointListeners = new Set<(index: number) => void>()
let wired = false
/** The open menu is on screen, and not still on its way there. */
let shown = false
/** The menu a press on its own trigger just closed: the click that ends the press must not reopen it. */
let pressClosed: string | null = null

function setCurrent(menu: string | null) {
  if (current === menu) return
  current = menu
  shown = false
  listeners.forEach((l) => l(menu))
}

function openFailed(menu: string, e: unknown) {
  logWarn('menu', `${menu} did not open: ${errorText(e)}`)
  if (current === menu) setCurrent(null)
}

function wire() {
  if (wired || !isTauri()) return
  wired = true
  void on<string>('menu-pick', (id) => handlers.get(id)?.())
  void on<string>('menu-shown', (menu) => {
    if (menu === current) shown = true
  })
  void on<{ menu: string | null; back?: boolean }>('menu-closed', ({ menu, back }) => {
    if (!menu || menu === current) setCurrent(null)
    // Closed from the keyboard: the keyboard stays where it was.
    if (back && menu) document.querySelector<HTMLElement>(`[data-menu="${CSS.escape(menu)}"]`)?.focus({ preventScroll: true })
  })
  void on<boolean>('menu-hover', (inside) => hoverListeners.forEach((l) => l(inside)))
  void on<number>('menu-point', (index) => pointListeners.forEach((l) => l(index)))
  // A press anywhere in the shell closes the open menu, its own trigger
  // included. A menu still on its way stays: on its trigger that press is the
  // same request again, and the first menu of a session takes a moment.
  window.addEventListener(
    'pointerdown',
    (e) => {
      if (!current) return
      // The search's own field: typing there goes on with its findings open.
      if ((e.target as Element | null)?.closest?.('[data-menu-host]')?.getAttribute('data-menu-host') === current) return
      const trigger = (e.target as Element | null)?.closest?.('[data-menu]')
      const own = trigger?.getAttribute('data-menu') === current
      if (own && !shown) return
      if (own) pressClosed = current
      closeMenu()
    },
    true,
  )
  // A press can end somewhere else, and then no click comes to clear it.
  window.addEventListener('pointerup', () => window.setTimeout(() => (pressClosed = null), 50), true)
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && current) closeMenu()
  })
}

function menuColors(): MenuColors {
  const css = getComputedStyle(document.documentElement)
  const v = (name: string) => css.getPropertyValue(name).trim()
  return {
    popover: v('--popover'),
    foreground: v('--popover-foreground'),
    border: v('--border'),
    muted: v('--muted-foreground'),
    primary: v('--primary'),
    primaryForeground: v('--primary-foreground'),
    destructive: v('--destructive'),
    destructiveForeground: v('--destructive-foreground'),
    radius: v('--k-menu-radius'),
    itemRadius: v('--k-menu-item-radius'),
    pad: v('--k-menu-pad'),
    shadow: v('--k-menu-shadow'),
    hover: v('--k-menu-hover'),
    hoverForeground: v('--k-menu-hover-fg'),
    font: getComputedStyle(document.body).fontFamily,
  }
}

function look(): PopupLook {
  const d = document.documentElement.dataset
  return { palette: d.palette ?? 'monochrome', radius: d.radius ?? 'pill', font: d.font, season: d.season, design: d.design, density: d.density, contrast: d.contrast, transparency: d.transparency, theme: document.documentElement.classList.contains('dark') ? 'dark' : 'light', colors: menuColors() }
}

function iconMarkup(icon: ReactNode): string | undefined {
  if (!isValidElement(icon)) return undefined
  try {
    return renderToStaticMarkup(icon)
  } catch {
    return undefined
  }
}

function anchorOf(r: DOMRect | Anchor): Anchor {
  return { left: r.left, right: r.right, bottom: r.bottom }
}

export function popupOpen() {
  return current
}

/** Whether this click is the end of the press that closed `menu`, or `menu` is still opening: either way it is not a new request. */
export function pressHandled(menu: string) {
  const closed = pressClosed === menu
  pressClosed = null
  return closed || (current === menu && !shown)
}

/** Make the menu view ahead of the click that needs it: the pointer is on its way to a trigger. */
export function warmMenus() {
  if (isTauri()) void call('menu_warm').catch(() => {})
}

export async function openMenu(menu: string, anchor: DOMRect | Anchor, entries: NativeEntry[], align: 'left' | 'right' = 'left', minWidth?: number, focus = false) {
  wire()
  handlers = new Map()
  const items: PopupItem[] = entries.map((e, i) => {
    if ('separator' in e || 'heading' in e) return e
    const id = `${menu}:${i}`
    handlers.set(id, e.onSelect)
    // A checked row without an icon of its own shows a check, in both views
    // that draw menus (PopupApp, and the Store page's `__kryoMenu`).
    const icon = e.icon ?? (e.checked ? createElement(Check) : undefined)
    return { id, label: e.label, hint: e.hint, danger: e.danger, disabled: e.disabled, checked: e.checked, icon: iconMarkup(icon) }
  })
  setCurrent(menu)
  await call<boolean>('menu_open', { scale: window.devicePixelRatio || null, viewportWidth: window.innerWidth, anchor: anchorOf(anchor), right: align === 'right', payload: { menu, kind: 'menu', items, minWidth, focus, look: look() } }).then(
    (drawn) => {
      if (drawn && current === menu) shown = true
    },
    (e: unknown) => openFailed(menu, e),
  )
}

export async function openInbox(
  menu: string,
  anchor: DOMRect | Anchor,
  inbox: Inbox,
  actions: { open: (url: string | null, id?: string) => void; markRead: () => void; all: () => void },
) {
  wire()
  handlers = new Map()
  inbox.notifications.forEach((n, i) => handlers.set(`${menu}:open:${i}`, () => actions.open(n.url, n.id)))
  handlers.set(`${menu}:read`, actions.markRead)
  handlers.set(`${menu}:all`, actions.all)
  setCurrent(menu)
  await call('menu_open', { scale: window.devicePixelRatio || null, viewportWidth: window.innerWidth, anchor: anchorOf(anchor), right: true, payload: { menu, kind: 'inbox', inbox, look: look() } }).catch((e: unknown) =>
    openFailed(menu, e),
  )
}

/**
 * The row search's findings over the Store (RowSearch.tsx), drawn again each
 * time they change. The keyboard stays in the search field; the menu view
 * reports a row picked (`onPick`) and a row pointed at (`onSearchPoint`).
 */
export function showSearch(anchor: DOMRect | Anchor, view: FindingsView, onPick: (index: number) => void) {
  wire()
  handlers = new Map(view.rows.map((_, i) => [`search:${i}`, () => onPick(i)] as const))
  setCurrent('search')
  void call('menu_open', { scale: window.devicePixelRatio || null, viewportWidth: window.innerWidth, anchor: anchorOf(anchor), right: false, payload: { menu: 'search', kind: 'search', view, look: look() } }).catch(
    (e: unknown) => openFailed('search', e),
  )
}

export function closeSearch() {
  if (current === 'search') closeMenu()
  // A redraw still on its way when the search closed can put the findings
  // back up after the close: close them again once it has landed.
  window.setTimeout(() => {
    if (current !== 'search') void call('menu_close', { menu: 'search' }).catch(() => {})
  }, 400)
}

/** The pointer on a row of the search's findings, over the Store. */
export function onSearchPoint(fn: (index: number) => void) {
  wire()
  pointListeners.add(fn)
  return () => {
    pointListeners.delete(fn)
  }
}

export function closeMenu() {
  if (!current) return
  const menu = current
  setCurrent(null)
  void call('menu_close', { menu }).catch(() => {})
}

/** Where the Store's view is while it is on screen (`lib/window.ts`). */
let storeBox: { x: number; y: number; width: number; height: number } | null = null
let storeShown = false
/** A pinned site's view (sites.rs), a native view over the shell like the Store's. */
let siteBox: { x: number; y: number; width: number; height: number } | null = null
let siteShown = false
const storeListeners = new Set<() => void>()
export function noteStore(box: typeof storeBox, shown?: boolean) {
  if (box) storeBox = box
  if (shown !== undefined && shown !== storeShown) {
    storeShown = shown
    storeListeners.forEach((l) => l())
  }
}

/** Where a pinned site's view is, and whether it is on screen (shell/SitePage.tsx). */
export function noteSite(box: typeof storeBox, shown: boolean) {
  if (box) siteBox = box
  if (shown !== siteShown) {
    siteShown = shown
    storeListeners.forEach((l) => l())
  }
}

/** Whether the Store's view is on screen, so a menu from the shell would open under it. */
export function useStoreShown(): boolean {
  return useSyncExternalStore(
    (fn) => {
      storeListeners.add(fn)
      return () => storeListeners.delete(fn)
    },
    () => storeShown || siteShown,
  )
}

/** Whether this part of the window is under the Store: anything the shell draws there is covered. */
export function underStore(r: { left: number; right: number; top: number; bottom: number }) {
  const over = (s: typeof storeBox, shown: boolean) => !!s && shown && r.left < s.x + s.width && r.right > s.x && r.top < s.y + s.height && r.bottom > s.y
  return over(storeBox, storeShown) || over(siteBox, siteShown)
}

/**
 * A tooltip over the Store: the menu view draws it, as it does a menu, because
 * the shell's page is under the Store there. `top` is where it goes; it never
 * takes the keyboard.
 */
export function openTip(text: string, target: DOMRect, top: number) {
  // The view has one thing to show, and an open menu is the one that matters.
  if (current) return
  void call('menu_open', {
    scale: window.devicePixelRatio || null,
    viewportWidth: window.innerWidth,
    anchor: { left: target.left, right: target.right, bottom: top - 6 },
    right: false,
    payload: { menu: 'tip', kind: 'tip', text, look: look() },
  }).catch(() => {})
}

export function closeTip() {
  void call('menu_close', { menu: 'tip' }).catch(() => {})
}

/** Which menu is open, as it changes. */
export function onPopupChange(fn: (open: string | null) => void) {
  wire()
  listeners.add(fn)
  return () => {
    listeners.delete(fn)
  }
}

/** The pointer entering or leaving the menu, for menus that open on hover. */
export function onPopupHover(fn: (inside: boolean) => void) {
  wire()
  hoverListeners.add(fn)
  return () => {
    hoverListeners.delete(fn)
  }
}
