import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { containDialog } from './dialog-focus'
import { Check as CheckIcon, ChevronDown, Copy, X } from '@/ui/pixel-icons'
import { cn } from '@/lib/utils'
import { reducedMotion } from '@/lib/motion'
import { isTauri, isWeb } from '@/lib/bridge'
import { anchorId, anchorOf } from '@/lib/setting-anchor'
import { placeFloat } from './float-place'
import { ACTION_FAILED_EVENT } from '@/lib/action-failed'

import { useDesign } from '@/lib/design'
import { Busy } from './Busy'
import { Fill } from './Fill'
import { growFromPress, useLeave } from './leave'
import { SlideInk } from './SlideInk'
export { Busy }
export { Matrix, type MatrixState } from './Matrix'
import { closeMenu, onPopupChange, openMenu, popupOpen, pressHandled, useStoreShown, warmMenus } from '@/lib/popup'

/**
 * The client's primitives, in kryo.to's voice: tracked uppercase labels,
 * hairline borders on near-black cards, pill chrome, a white pill for the one
 * thing that matters on a surface. Icons are lucide, as on the site and in
 * Forge - never a typed character.
 */

/* ── Type ────────────────────────────────────────────────── */

/** The site's section heading: `text-xs uppercase tracking-[0.25em]`. */
export function Label({ children, className }: { children: ReactNode; className?: string }) {
  return <h2 className={cn('k-eyebrow text-xs uppercase tracking-[0.25em] text-primary', className)}>{children}</h2>
}

/** The small caption under or beside a value. */
export function Caption({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <span className={cn('k-caption text-[10px] uppercase tracking-wider text-muted-foreground', className)}>{children}</span>
  )
}

/** A small outlined word beside a name: Current, Running, headset. */
export function Tag({ children, tone, title, className }: { children: ReactNode; tone?: 'primary'; title?: string; className?: string }) {
  return (
    <span
      title={title}
      className={cn(
        'k-tag kryo-pill inline-flex shrink-0 items-center gap-1 border px-1.5 py-px text-[9px] uppercase tracking-wider',
        tone === 'primary' ? 'k-tag--ink border-primary/60 text-primary' : 'border-border text-muted-foreground',
        className,
      )}
    >
      {children}
    </span>
  )
}

/** A figure with its caption, in a `dl`: Play time, Speed. */
export function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="k-stat grid gap-1">
      <dt className="text-[10px] uppercase tracking-wider text-muted-foreground">{label}</dt>
      <dd className="k-stat__value m-0 text-sm tabular-nums text-foreground">{value}</dd>
    </div>
  )
}

/** One line of a two-column `dl`: Developer, Build, Folder. `mono` is for paths and options. */
export function Fact({ k, v, mono = false }: { k: string; v: string; mono?: boolean }) {
  return (
    <>
      <dt className="text-[10px] uppercase tracking-wider text-muted-foreground">{k}</dt>
      <dd className={cn('m-0 select-text break-all text-foreground/90', mono && 'kryo-ascii-art text-[11px]')}>{v}</dd>
    </>
  )
}

/* ── Buttons ─────────────────────────────────────────────── */

type ButtonProps = Omit<React.ComponentProps<'button'>, 'onClick'> & {
  variant?: 'primary' | 'outline' | 'ghost' | 'danger'
  size?: 'sm' | 'md' | 'lg'
  /** Return the work's promise and the button looks after itself; see `Button`. */
  onClick?: (e: React.MouseEvent<HTMLButtonElement>) => unknown
  /** Working, for work the button did not start or that outlives its promise. */
  busy?: boolean
  /** What it says while working, when its own word would read wrong ("Trying again"). */
  busyLabel?: ReactNode
}

/** How long work runs before its button shows the matrix. */
const BUSY_AFTER_MS = 120

export { ACTION_FAILED_EVENT }

/**
 * Pill buttons. `primary` is the white pill - one per surface.
 *
 * Every press shows it was heard: when `onClick` returns a promise, the button
 * cannot be pressed again until the work ends, and the matrix takes the icon's
 * place beside the words (work done in a blink draws nothing). Work
 * that fails with nothing to catch it is reported (ACTION_FAILED_EVENT), so a
 * press never ends in silence.
 */
export function Button({ variant = 'outline', size = 'md', className, busy = false, busyLabel, onClick, disabled, children, ...rest }: ButtonProps) {
  const [running, setRunning] = useState(false)
  const alive = useRef(true)
  useEffect(() => {
    alive.current = true
    return () => {
      alive.current = false
    }
  }, [])
  const working = busy || running
  // A beat before the matrix shows: a quick job should not flash.
  const [showing, setShowing] = useState(false)
  useEffect(() => {
    if (!running) return setShowing(false)
    const t = window.setTimeout(() => setShowing(true), BUSY_AFTER_MS)
    return () => window.clearTimeout(t)
  }, [running])
  const visible = busy || showing
  const press = (e: React.MouseEvent<HTMLButtonElement>) => {
    if (working) return
    const work = onClick?.(e)
    if (!(work instanceof Promise)) return
    setRunning(true)
    work
      .catch((error: unknown) => window.dispatchEvent(new CustomEvent(ACTION_FAILED_EVENT, { detail: error })))
      .finally(() => alive.current && setRunning(false))
  }
  return (
    <button
      type="button"
      {...rest}
      disabled={disabled || working}
      aria-busy={working || undefined}
      onClick={press}
      className={cn(
        'k-btn kryo-pill kryo-press inline-flex shrink-0 items-center justify-center gap-2 font-bold uppercase tracking-wider disabled:opacity-40',
        `k-btn--${variant} k-btn--${size}`,
        working && 'disabled:opacity-100',
        // The mark takes the icon's place, beside the words.
        visible && '[&>svg]:hidden',
        size === 'sm' && 'h-7 px-3 text-[10px]',
        size === 'md' && 'h-9 px-4 text-[11px]',
        size === 'lg' && 'h-12 px-8 text-sm tracking-[0.2em]',
        variant === 'primary' && 'bg-primary text-primary-foreground hover:opacity-90',
        variant === 'outline' &&
          'border border-border text-muted-foreground hover:border-foreground hover:text-foreground',
        variant === 'ghost' && 'text-muted-foreground hover:bg-secondary hover:text-foreground',
        variant === 'danger' &&
          'border border-destructive/50 text-destructive hover:bg-destructive hover:text-destructive-foreground',
        className,
      )}
    >
      {visible ? <Busy className="size-3 shrink-0" /> : null}
      {visible && busyLabel ? busyLabel : children}
    </button>
  )
}

export const iconButtonCls =
  'k-iconbtn kryo-pill kryo-press inline-grid size-8 shrink-0 place-items-center border border-border text-muted-foreground hover:border-foreground hover:text-foreground disabled:opacity-30'

/** A round icon button, for chrome. */
export function IconButton({
  label,
  className,
  children,
  ...rest
}: React.ButtonHTMLAttributes<HTMLButtonElement> & { label: string }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      {...rest}
      className={cn(iconButtonCls, className)}
    >
      {children}
    </button>
  )
}

/* ── Surfaces ────────────────────────────────────────────── */

export function Card({ children, className, style }: { children: ReactNode; className?: string; style?: React.CSSProperties }) {
  return <section className={cn('k-card border border-border bg-card p-5', className)} style={style}>{children}</section>
}

export function Modal({
  title,
  onClose,
  children,
  footer,
  wide = false,
  fill = false,
  actions,
}: {
  title: string
  onClose: () => void
  children: ReactNode
  footer?: ReactNode
  /** Beside Close in the header (the Preview's Report button over the setup). */
  actions?: ReactNode
  wide?: boolean
  /** The body is one pane that fills the dialog (a `Panes` layout). */
  fill?: boolean
}) {
  const overlay = useRef<HTMLDivElement>(null)
  const dialog = useRef<HTMLDivElement>(null)
  const close = useRef(onClose)
  close.current = onClose
  useLayoutEffect(() => {
    if (!overlay.current || !dialog.current) return
    growFromPress(dialog.current)
    return containDialog(overlay.current, dialog.current, () => close.current())
  }, [])
  useLeave(overlay)
  return createPortal(
    <div
      ref={overlay}
      className="k-scrim fixed inset-0 z-[500] grid place-items-center bg-black/70 p-6 backdrop-blur-sm"
      onPointerDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        ref={dialog}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={cn(
          'k-dialog kryo-radius grid max-h-[calc(100vh-48px)] w-full grid-rows-[auto_1fr_auto] overflow-hidden border border-border bg-card shadow-2xl shadow-black/60 outline-none',
          wide ? 'h-[min(620px,calc(100vh-48px))] max-w-4xl' : 'max-w-lg',
        )}
      >
        <header className="k-dialog__head flex items-center justify-between gap-4 border-b border-border px-5 py-3.5">
          <Label className="k-dialog__title">{title}</Label>
          <div className="flex items-center gap-2">
            {actions}
            <IconButton label="Close" onClick={onClose} className="size-7">
              <X className="size-3.5" />
            </IconButton>
          </div>
        </header>
        <div className={cn('grid min-h-0 p-5', fill ? 'grid-rows-[minmax(0,1fr)] overflow-hidden' : 'content-start gap-4 overflow-auto')}>
          {children}
        </div>
        {footer ? (
          <footer className="k-dialog__foot flex items-center justify-end gap-2 border-t border-border bg-background/40 px-5 py-3">
            {footer}
          </footer>
        ) : null}
      </div>
    </div>, document.body,
  )
}

/** Steam's two-pane dialog body (Properties, Settings), in Kryoto's rail. */
export function Panes<T extends string>({
  tabs,
  current,
  onChange,
  children,
}: {
  tabs: readonly (readonly [T, string])[]
  current: T
  onChange: (tab: T) => void
  children: ReactNode
}) {
  // One row exactly the dialog's height, and both sides scroll in it: a short
  // window (or a big text size) left the row as tall as the tab list, so the
  // dialog cut off the bottom of both and nothing could reach it (Properties, 2026-11-21).
  return (
    <div className="-m-5 grid h-[calc(100%+2.5rem)] min-h-0 grid-cols-[minmax(0,180px)_minmax(0,1fr)] grid-rows-[minmax(0,1fr)]">
      <nav aria-label="Sections" className="k-rail relative grid min-h-0 content-start gap-1 overflow-y-auto border-r border-border p-3">
        <SlideInk of="rail" />
        {tabs.map(([id, label]) => (
          <button
            key={id}
            type="button"
            aria-current={current === id}
            onClick={() => onChange(id)}
            className={cn(
              'k-rail__item kryo-pill relative px-3 py-2 text-left text-[11px] uppercase tracking-wider transition-colors',
              current === id
                ? 'bg-primary font-bold text-primary-foreground'
                : 'text-muted-foreground hover:bg-secondary hover:text-foreground',
            )}
          >
            {label}
          </button>
        ))}
      </nav>
      <div key={current} className="kryo-tab-pane grid min-h-0 content-start gap-6 overflow-auto p-5">{children}</div>
    </div>
  )
}

/** A titled group of settings. Its id is its address in Settings (lib/settings-links.ts): "Desktop pet" is `setting-desktop-pet`. */
export function Section({ title, children, hint, anchor }: { title: string; children: ReactNode; hint?: ReactNode; anchor?: string }) {
  return (
    <section id={anchorId(anchor ?? anchorOf(title))} className="k-section grid gap-2.5">
      <Caption className="k-section__title font-bold text-foreground/80">{title}</Caption>
      {hint ? <p className="text-xs leading-relaxed text-muted-foreground">{hint}</p> : null}
      {children}
    </section>
  )
}

/* ── Menus ───────────────────────────────────────────────── */

export type MenuEntry =
  | { label: string; onSelect: () => void; hint?: string; disabled?: boolean; danger?: boolean; icon?: ReactNode; checked?: boolean }
  | { separator: true }
  | { heading: string }

export function MenuList({ items, onDone, autoFocus = true }: { items: MenuEntry[]; onDone: () => void; autoFocus?: boolean }) {
  const ref = useRef<HTMLDivElement>(null)
  // A menu opened by pointing at it starts with nothing lit; one opened from the keyboard starts on its first row.
  useLayoutEffect(() => { if (autoFocus) ref.current?.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus() }, [autoFocus])
  return (
    <div ref={ref} className="kx-rows" onKeyDown={(e) => menuArrows(e, ref.current)}>
      {items.map((item, i) =>
        'separator' in item ? (
          <div key={i} className="k-menu__rule my-1 h-px bg-border" />
        ) : 'heading' in item ? (
          <div key={i} className="k-menu__head px-3 pb-0.5 pt-1.5">
            <Caption>{item.heading}</Caption>
          </div>
        ) : (
          <button
            key={i}
            type="button"
            role="menuitem"
            disabled={item.disabled}
            onClick={() => {
              onDone()
              item.onSelect()
            }}
            className={cn(
              'k-menu__item flex w-full items-center gap-2 px-3 py-1.5 text-left text-xs transition-colors disabled:opacity-40',
              item.danger && 'k-menu__item--danger',
              item.danger
                ? 'text-destructive hover:bg-destructive hover:text-destructive-foreground focus:bg-destructive focus:text-destructive-foreground'
                : 'text-foreground hover:bg-primary hover:text-primary-foreground focus:bg-primary focus:text-primary-foreground',
            )}
          >
            {/* A checked row without an icon of its own shows a check, as the menu view does (lib/popup.ts). */}
            {item.icon || item.checked ? <span className="grid size-3.5 place-items-center [&>svg]:size-3.5">{item.icon ?? <CheckIcon />}</span> : null}
            <span className="min-w-0 grow truncate">{item.label}</span>
            {item.hint ? <span className="text-[10px] tracking-wider opacity-60">{item.hint}</span> : null}
          </button>
        ),
      )}
    </div>
  )
}

/** Arrows, Home and End between a menu's rows, for any panel of `role="menuitem"` buttons. */
export function menuArrows(e: React.KeyboardEvent, root: HTMLElement | null) {
  if (!root || !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return
  e.preventDefault()
  const buttons = [...root.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)')]
  const current = buttons.indexOf(document.activeElement as HTMLElement)
  const index = e.key === 'Home' ? 0 : e.key === 'End' ? buttons.length - 1 : (current + (e.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length
  buttons[index]?.focus()
}

export const MENU_PANEL = 'k-menu kryo-radius min-w-52 max-w-[min(420px,calc(100vw-16px))] overflow-y-auto overflow-x-hidden border border-border bg-popover py-1 shadow-2xl shadow-black/60'

/** How close to the window's edge anything that floats may come. */
const WINDOW_EDGE = 8

/**
 * Whatever opens from a control: a dropdown's list, a page menu, a picker, a
 * right-click menu. Always through here, so nothing has to think about it:
 * drawn on `document.body` above every layer, where no `overflow` can cut it
 * and no stacking context can cover it, then placed by its control. It opens
 * on `side` and turns to the other one when that has more room, stays inside
 * the window, scrolls when it is taller than the room, and follows its control
 * while the page under it scrolls.
 *
 * `anchor` says where the control is now; `match` makes it at least that wide.
 * `data-kryo-float` keeps it alive inside an open dialog (ui/dialog-focus.ts)
 * and tells `useDismiss` a press in it is not a press elsewhere.
 */
export function Floating({
  anchor,
  side = 'bottom',
  align = 'left',
  gap = 6,
  match = false,
  cover = false,
  panelRef,
  className,
  children,
  ...rest
}: Omit<React.ComponentProps<'div'>, 'ref'> & {
  anchor: () => Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom' | 'width'> | null | undefined
  side?: 'top' | 'bottom'
  align?: 'left' | 'right'
  gap?: number
  match?: boolean
  /** May cover its anchor to show more of itself (a right-click menu): `float-place.ts`. */
  cover?: boolean
  panelRef?: React.RefObject<HTMLDivElement | null>
}) {
  const box = useRef<HTMLDivElement | null>(null)
  const where = useRef(anchor)
  where.current = anchor
  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    let opened = el.classList.contains('kryo-dropdown-in') || el.classList.contains('kryo-dropdown-up-in')
    const place = () => {
      const a = where.current()
      if (!a) return
      // Measured at its full height, then put back where it was scrolled to:
      // taking the limit off for the measure scrolls the box to its top, and
      // this runs on every scroll, so a long menu could never be scrolled
      // (the right-click menu's Properties out of reach, 2026-11-21).
      const scrolled = el.scrollTop
      el.style.maxHeight = ''
      if (match) el.style.minWidth = `${a.width}px`
      // Offset sizes: the opening animation's scale must not count.
      const at = placeFloat({
        anchor: a,
        width: el.offsetWidth,
        height: el.offsetHeight,
        view: { width: window.innerWidth, height: window.innerHeight },
        side,
        align,
        gap,
        edge: WINDOW_EDGE,
        cover,
      })
      el.style.maxHeight = `${at.maxHeight}px`
      el.style.top = `${at.top}px`
      el.style.left = `${at.left}px`
      el.scrollTop = scrolled
      if (opened) return
      // It grows out of what was pressed, and away from it (styles/motion.css).
      opened = true
      el.style.setProperty('--kx-from', `${Math.max(12, Math.min(el.offsetWidth - 12, a.left + a.width / 2 - at.left))}px`)
      el.classList.add(at.top < a.top ? 'kryo-dropdown-up-in' : 'kryo-dropdown-in')
    }
    place()
    // `place` sets this box's own height: from inside the observer's callback that
    // is a "ResizeObserver loop" error (KB-0251), so it runs on the next frame.
    let frame = 0
    const watch = new ResizeObserver(() => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(place)
    })
    watch.observe(el)
    // The page under it scrolling moves its control; the panel scrolling its
    // own rows (wheel, keys, a controller) moves nothing.
    const onScroll = (e: Event) => {
      if (e.target instanceof Node && el.contains(e.target)) return
      place()
    }
    window.addEventListener('resize', place)
    window.addEventListener('scroll', onScroll, true)
    return () => {
      cancelAnimationFrame(frame)
      watch.disconnect()
      window.removeEventListener('resize', place)
      window.removeEventListener('scroll', onScroll, true)
    }
  }, [side, align, gap, match, cover])
  useLeave(box)
  return createPortal(
    <div
      {...rest}
      ref={(el) => {
        box.current = el
        if (panelRef) panelRef.current = el
      }}
      data-kryo-float=""
      className={cn('fixed left-0 top-0 z-[800]', className)}
    >
      {children}
    </div>,
    document.body,
  )
}

/** Close on a click elsewhere or Escape. A press in a `Floating` panel belongs to whatever opened it. */
export function useDismiss(open: boolean, ref: React.RefObject<HTMLElement | null>, close: () => void) {
  useEffect(() => {
    if (!open) return
    const onDown = (e: PointerEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node) && !(e.target as Element).closest?.('[data-kryo-float]')) close()
    }
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && close()
    window.addEventListener('pointerdown', onDown)
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('pointerdown', onDown)
      window.removeEventListener('keydown', onKey)
    }
  }, [open, ref, close])
}

/**
 * A trigger with a drop-down menu under it.
 *
 * With `native` (a menu id), in the app and while the Store is on screen, the
 * menu opens over it (`lib/popup.ts`: in the Store's page or the menu view);
 * `nativeOpen` does the opening for anything richer than a list. Otherwise,
 * and in the browser preview, it is the page menu below, drawn in the shell's
 * own page from the same markup: `panel` for anything richer than a list.
 */
export function MenuButton({
  trigger,
  items,
  className,
  align = 'left',
  label,
  panel,
  native,
  nativeOpen,
}: {
  trigger: ReactNode
  items?: MenuEntry[]
  className: string
  align?: 'left' | 'right'
  label?: string
  /** Custom panel content instead of `items`. */
  panel?: (close: () => void) => ReactNode
  native?: string
  nativeOpen?: (anchor: DOMRect) => void
}) {
  const [open, setOpen] = useState(false)
  // Opened from the keyboard: its first row is lit, as in the menu view.
  const [byKeys, setByKeys] = useState(false)
  const ref = useRef<HTMLDivElement | null>(null)
  const closeBrowser = () => {
    setOpen(false)
    ref.current?.querySelector<HTMLButtonElement>('[aria-haspopup="menu"]')?.focus()
  }
  useDismiss(open, ref, closeBrowser)
  const nativeOpenNow = useNativeOpen(native)
  const storeShown = useStoreShown()
  const useNative = !!native && isTauri() && !isWeb() && storeShown
  // The Store coming up would cover a page menu; it goes, as on any switch of view.
  useEffect(() => setOpen(false), [storeShown])
  const openNative = (el: HTMLElement, keyboard = false) => {
    const anchor = el.getBoundingClientRect()
    if (nativeOpen) nativeOpen(anchor)
    else void openMenu(native!, anchor, items ?? [], align, undefined, keyboard)
  }
  return (
    <div ref={ref} className="relative flex">
      <button
        type="button"
        className={className}
        data-menu={native}
        aria-haspopup="menu"
        aria-expanded={useNative ? nativeOpenNow : open}
        aria-label={label}
        onKeyDown={(e) => {
          if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
          e.preventDefault()
          if (useNative) openNative(e.currentTarget, true)
          else {
            setByKeys(true)
            setOpen(true)
          }
        }}
        onClick={(e) => {
          if (!useNative) {
            // No pointer: Enter or Space.
            setByKeys(e.detail === 0)
            return setOpen(!open)
          }
          // Pointing at it already opened it (a menu bar, below): the click
          // that follows is the same intent, not "close it again".
          if (hoverOpened?.menu === native && Date.now() - hoverOpened.at < 1500) {
            hoverOpened = null
            if (popupOpen() !== native) openNative(e.currentTarget)
            return
          }
          // The press closed it already, or it is still coming: a second press
          // on the trigger closes its menu, and never one nobody has seen yet.
          if (pressHandled(native!)) return
          if (nativeOpenNow) return closeMenu()
          // No pointer: Enter or Space.
          openNative(e.currentTarget, e.detail === 0)
        }}
        // Like a menu bar: with one of its menus open, pointing at a sibling
        // (same id prefix, `title:...`) opens that one instead.
        onPointerEnter={(e) => {
          if (useNative) warmMenus()
          const cur = popupOpen()
          if (useNative && cur && cur !== native && cur.split(':')[0] === native!.split(':')[0]) {
            hoverOpened = { menu: native!, at: Date.now() }
            openNative(e.currentTarget)
          }
        }}
      >
        {trigger}
      </button>
      {open && !useNative ? (
        <Floating role="menu" anchor={() => ref.current?.getBoundingClientRect()} align={align} className={MENU_PANEL}>
          {panel ? panel(closeBrowser) : <MenuList items={items ?? []} onDone={closeBrowser} autoFocus={byKeys} />}
        </Floating>
      ) : null}
    </div>
  )
}

/**
 * The menu the pointer opened by moving onto its trigger, and when. The
 * click that usually follows must not toggle it shut: that made switching
 * between title menus take two clicks.
 */
let hoverOpened: { menu: string; at: number } | null = null

/** Whether the menu view is showing this menu id right now. */
export function useNativeOpen(menu: string | undefined) {
  const [open, setOpen] = useState(() => !!menu && popupOpen() === menu)
  useEffect(() => {
    if (!menu) return
    return onPopupChange((m) => setOpen(m === menu))
  }, [menu])
  return open
}

/**
 * A right-click menu at the pointer, kept inside the window at any size and
 * text size: taller than the window, it scrolls (wheel, arrow keys, a
 * controller's stick), and the row the keys reach is scrolled to.
 */
export function ContextMenu({ x, y, items, onClose }: { x: number; y: number; items: MenuEntry[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement | null>(null)
  const trigger = useRef(document.activeElement instanceof HTMLElement ? document.activeElement : null)
  useLayoutEffect(() => () => { if (trigger.current?.isConnected) trigger.current.focus() }, [])
  useDismiss(true, ref, onClose)
  return (
    <Floating role="menu" panelRef={ref} anchor={() => ({ left: x, right: x, top: y, bottom: y, width: 0 })} gap={0} cover className={MENU_PANEL}>
      <MenuList items={items} onDone={onClose} />
    </Floating>
  )
}

/* ── Controls ────────────────────────────────────────────── */

/** A checkbox drawn by the client, never the OS widget. */
export function Check({
  checked,
  onChange,
  label,
  disabled = false,
}: {
  checked: boolean
  onChange: (next: boolean) => void
  label: ReactNode
  disabled?: boolean
}) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="k-check kryo-square flex items-center gap-2.5 text-left text-xs text-foreground disabled:opacity-40"
    >
      <span
        className={cn(
          'k-check__box grid size-4 shrink-0 place-items-center border transition-colors',
          checked ? 'border-primary bg-primary text-primary-foreground' : 'border-border',
        )}
        style={{ borderRadius: 'min(var(--kryo-radius), 5px)' }}
      >
        {checked ? <CheckIcon className="size-3" strokeWidth={3} /> : null}
      </span>
      <span>{label}</span>
    </button>
  )
}

/** A choice among a few, as a pill segment - the site's toggle groups. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T
  options: { value: T; label: string }[]
  onChange: (v: T) => void
  label?: string
}) {
  return (
    <div role="radiogroup" aria-label={label ?? options.map(o => o.label).join(' or ')} className="k-seg kryo-pill relative inline-flex w-fit flex-wrap gap-1 border border-border p-1">
      <SlideInk of="seg" />
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={value === o.value}
          tabIndex={value === o.value || (!options.some(option => option.value === value) && o === options[0]) ? 0 : -1}
          onKeyDown={(e) => {
            if (!['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return
            e.preventDefault()
            const current = options.indexOf(o)
            const index = e.key === 'Home' ? 0 : e.key === 'End' ? options.length - 1 : (current + (e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : -1) + options.length) % options.length
            const next = options[index]
            if (next) onChange(next.value)
            e.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>('[role="radio"]').item(index)?.focus()
          }}
          onClick={() => onChange(o.value)}
          className={cn(
            'k-seg__opt kryo-pill relative h-7 px-3 text-[10px] font-bold uppercase tracking-wider transition-colors',
            value === o.value ? 'bg-primary text-primary-foreground' : 'text-muted-foreground hover:text-foreground',
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  )
}

/**
 * A choice from a list, drawn by the client - never the OS `<select>`.
 * Used inside dialogs, where the Store is already out of the way.
 */
export function Dropdown<T extends string>({
  value,
  options,
  onChange,
  className,
  label,
  size = 'md',
  emphasis = false,
}: {
  value: T
  options: { value: T; label: string; hint?: string }[]
  onChange: (v: T) => void
  className?: string
  label?: string
  /** `sm`: a compact pill for a row (Settings > Controller's buttons). */
  size?: 'sm' | 'md'
  /** Drawn bold with a strong border: the value is not the default. */
  emphasis?: boolean
}) {
  const [open, setOpen] = useState(false)
  const ref = useRef<HTMLDivElement | null>(null)
  const list = useRef<HTMLDivElement | null>(null)
  const id = useId()
  useLayoutEffect(() => {
    if (open) (list.current?.querySelector<HTMLElement>('[aria-selected="true"]') ?? list.current?.querySelector<HTMLElement>('[role="option"]'))?.focus({ preventScroll: true })
  }, [open])
  const dismiss = () => {
    setOpen(false)
    ref.current?.querySelector<HTMLButtonElement>('[aria-haspopup]')?.focus()
  }
  useDismiss(open, ref, dismiss)
  const current = options.find((o) => o.value === value)
  return (
    <div ref={ref} className={cn('relative', className)}>
      <button
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={label}
        aria-controls={open ? id : undefined}
        onKeyDown={(e) => {
          if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); setOpen(true) }
        }}
        onClick={() => setOpen((o) => !o)}
        className={cn(
          'k-field k-dropdown kryo-pill flex w-full items-center gap-2 border bg-background text-left text-foreground transition-colors hover:border-foreground/60 aria-expanded:border-foreground',
          size === 'sm' && 'k-field--sm',
          size === 'sm' ? 'h-7 pl-3 pr-2 text-[11px]' : 'h-9 pl-4 pr-3 text-xs',
          emphasis ? 'border-foreground font-bold' : 'border-border',
        )}
      >
        <span className="grow truncate">{current?.label ?? 'Choose'}</span>
        <ChevronDown className="size-3.5 shrink-0 text-muted-foreground" />
      </button>
      {open ? (
        <Floating id={id} role="listbox" panelRef={list} anchor={() => ref.current?.getBoundingClientRect()} gap={4} match aria-label={label ?? current?.label ?? 'Choose'} onKeyDown={(e) => {
          if (e.key === 'Tab') return dismiss()
          if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return
          e.preventDefault()
          const items = [...e.currentTarget.querySelectorAll<HTMLButtonElement>('[role="option"]')]
          const currentIndex = items.indexOf(document.activeElement as HTMLButtonElement)
          const index = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : (currentIndex + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length
          items[index]?.focus()
        }} className={cn(MENU_PANEL, 'kx-menu max-h-64')}>
          {options.map((o) => (
            <button
              key={o.value}
              type="button"
              role="option"
              aria-selected={o.value === value}
              onClick={() => {
                dismiss()
                onChange(o.value)
              }}
              className="k-menu__item kryo-square flex w-full items-center gap-2.5 px-3 py-2 text-left text-xs text-foreground transition-colors hover:bg-primary hover:text-primary-foreground"
            >
              <span className="grid size-3.5 place-items-center">{o.value === value ? <CheckIcon className="size-3.5" /> : null}</span>
              <span className="grow truncate">{o.label}</span>
              {o.hint ? <span className="text-[10px] opacity-60">{o.hint}</span> : null}
            </button>
          ))}
        </Floating>
      ) : null}
    </div>
  )
}

export const inputCls =
  'k-field kryo-pill h-9 w-full border border-border bg-background px-4 text-xs text-foreground outline-none transition-colors placeholder:text-muted-foreground focus:border-foreground'

/** One command line, selectable, with a copy button - the site's CommandBlock. */
export function CommandLine({ text }: { text: string }) {
  const [copied, setCopied] = useState(false)
  return (
    <div className="k-command kryo-radius flex items-stretch overflow-hidden border border-border bg-background">
      <code className="kryo-ascii-art min-w-0 flex-1 select-text break-all px-3 py-2.5 text-[11px] leading-relaxed text-foreground">
        {text}
      </code>
      <button
        type="button"
        aria-label="Copy"
        title={copied ? 'Copied' : 'Copy'}
        className="kryo-square grid w-10 shrink-0 place-items-center border-l border-border text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
        onClick={() =>
          void navigator.clipboard
            .writeText(text)
            .then(() => {
              setCopied(true)
              setTimeout(() => setCopied(false), 1400)
            })
            .catch(() => {})
        }
      >
        {copied ? <CheckIcon className="size-3.5 text-success" /> : <Copy className="size-3.5" />}
      </button>
    </div>
  )
}

/* ── ASCII ───────────────────────────────────────────────── */

const FILLED = '█'
const PARTIAL = ['', '▏', '▎', '▍', '▌', '▋', '▊', '▉']
const EMPTY = '·'

/** kryo.to's AsciiBar track: whole blocks, an eighth-block head, dotted rest. */
export function asciiTrack(fraction: number, cells: number): string {
  const f = Math.max(0, Math.min(1, fraction))
  const exact = f * cells
  const whole = Math.floor(exact)
  const head = whole >= cells ? '' : (PARTIAL[Math.floor((exact - whole) * 8)] ?? '')
  return FILLED.repeat(Math.min(whole, cells)) + head + EMPTY.repeat(Math.max(0, cells - whole - (head ? 1 : 0)))
}

/**
 * Work with no total: a run of blocks travels left to right an eighth of a
 * cell a tick, its head in the eighth blocks and its tail in a half block, and
 * comes round again from the left. It bounced a whole cell at a time before,
 * which read as a stutter.
 */
export function sweep(tick: number, cells: number): string {
  const width = Math.max(2, Math.min(6, Math.round(cells / 4)))
  const lap = (cells + width) * 8
  const head = (((Math.abs(tick) % lap) + lap) % lap)
  const tail = head - width * 8
  let out = ''
  for (let i = 0; i < cells; i++) {
    const from = Math.max(i * 8, tail)
    const to = Math.min(i * 8 + 8, head)
    const covered = Math.max(0, to - from)
    if (covered >= 8) out += FILLED
    else if (covered === 0) out += EMPTY
    // The head: filled from the cell's left.
    else if (from === i * 8) out += PARTIAL[covered] || EMPTY
    // The tail: filled from the cell's right, which only a half block draws.
    else out += covered >= 4 ? '▐' : EMPTY
  }
  return out
}

/**
 * The bar's drawn progress, carried to each new figure over the next quarter
 * second in eighth-cell steps. Downloads report four times a second, so a fast
 * one hopped half a cell or more at each report; now it runs. Going back, a
 * leap of more than a quarter, the first figure and reduced motion are drawn
 * at once. The percentage beside it is always the real one.
 */
function useGlide(target: number | null): number | null {
  const [drawn, setDrawn] = useState(target)
  const at = useRef(target)
  useEffect(() => {
    const from = at.current
    if (target === null || from === null || target <= from || target - from > 0.25 || reducedMotion()) {
      at.current = target
      setDrawn(target)
      return
    }
    const start = performance.now()
    const id = window.setInterval(() => {
      const k = Math.min(1, (performance.now() - start) / 240)
      at.current = from + (target - from) * k
      setDrawn(at.current)
      if (k >= 1) window.clearInterval(id)
    }, 40)
    return () => window.clearInterval(id)
  }, [target])
  return drawn
}

/** Progress as the site draws it. `null` sweeps, for work with no total. */
export function AsciiBar({
  fraction,
  cells = 28,
  className,
  showPct = true,
}: {
  fraction: number | null
  cells?: number
  className?: string
  showPct?: boolean
}) {
  const design = useDesign()
  // Under reduced motion the run of blocks holds still in the middle of the track.
  const [tick, setTick] = useState(() => (reducedMotion() ? Math.round(cells * 0.6) * 8 : 0))
  useEffect(() => {
    if (fraction !== null || design === 'shelf' || reducedMotion()) return
    // An eighth of a cell every 40 ms: about three cells a second, as before, without the jumps.
    const t = window.setInterval(() => setTick((n) => n + 1), 40)
    return () => window.clearInterval(t)
  }, [fraction, design])
  const drawn = useGlide(fraction)
  // New design: a track that fills, its front the dissolving edge (kryo.to's bars). Classic keeps its blocks.
  if (design === 'shelf') {
    return (
      <span
        role="progressbar"
        aria-valuenow={fraction === null ? undefined : Math.round(fraction * 100)}
        aria-valuemin={0}
        aria-valuemax={100}
        className={cn('k-bar inline-flex max-w-full items-center gap-3 text-xs leading-none', className)}
      >
        <span className="k-bar__track kryo-pill relative min-w-0 overflow-hidden" style={{ width: `${cells}ch` }}>
          <Fill at={fraction} />
        </span>
        {showPct && fraction !== null ? <span className="w-12 text-right tabular-nums text-muted-foreground">{(fraction * 100).toFixed(fraction >= 0.995 ? 0 : 1)}%</span> : null}
      </span>
    )
  }
  return (
    <span
      role="progressbar"
      aria-valuenow={fraction === null ? undefined : Math.round(fraction * 100)}
      aria-valuemin={0}
      aria-valuemax={100}
      className={cn('k-progress kryo-ascii-art inline-flex items-baseline gap-2 whitespace-pre text-xs leading-none', className)}
    >
      <span>{drawn === null ? sweep(tick, cells) : asciiTrack(drawn, cells)}</span>
      {showPct ? (
        <span className="w-12 text-right tabular-nums text-muted-foreground">
          {fraction === null ? '···' : `${(fraction * 100).toFixed(fraction >= 0.995 ? 0 : 1)}%`}
        </span>
      ) : null}
    </span>
  )
}

const SPARK = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█']

/** A speed graph in block characters, newest on the right. */
export function AsciiSpark({ samples, width = 48, className }: { samples: number[]; width?: number; className?: string }) {
  const recent = samples.slice(-width)
  const max = Math.max(1, ...recent)
  const line = recent.map((v) => SPARK[Math.min(7, Math.round((v / max) * 7))] ?? '▁').join('')
  return (
    <span className={cn('kryo-ascii-art whitespace-pre text-sm leading-none text-foreground/80', className)} aria-hidden>
      {'·'.repeat(Math.max(0, width - recent.length))}
      {line}
    </span>
  )
}
