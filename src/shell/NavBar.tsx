import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowLeft, ArrowRight, Library, Store, User, Users, type LucideIcon } from '@/ui/pixel-icons'
import { Floating, IconButton, MENU_PANEL, MenuList, useDismiss, useNativeOpen, type MenuEntry } from '@/ui'
import { useI18n } from '@/i18n'
import { isTauri } from '@/lib/bridge'
import { closeMenu, onPopupHover, openMenu, popupOpen, warmMenus } from '@/lib/popup'
import { cn } from '@/lib/utils'
import { FOLD } from '@/shell/TitleBar'

export type TopTab = 'store' | 'library' | 'community' | 'profile'

/** The tab icons: Store, Library and User are the mobile app's; Community has no tab there. */
const TAB_ICONS: Record<TopTab, LucideIcon> = { store: Store, library: Library, community: Users, profile: User }

export type NavTabSpec = {
  id: TopTab
  label: string
  onOpen: () => void
  items: MenuEntry[]
}

/**
 * Back / forward, then STORE · LIBRARY · COMMUNITY · <NAME> as kryo.to's
 * segmented pill - the white segment is where you are. Each tab opens its
 * section on click and shows its pages on hover, after a short pause so a
 * pointer sweeping across does not flash menus. Local pages keep menus in
 * the shell; over the Store they use the native menu view. The row's search
 * sits beside the tabs, so it is the same on every page. The address then
 * keeps to the account side of the row, with the space the row has left
 * between them dragging the window; it is the first thing to give up room on a
 * narrow window. This is the middle of the window's one row (`TitleBar`): it
 * takes what the menus and the window's own controls leave.
 */
export function NavBar({
  current,
  tabs,
  canBack,
  canForward,
  onBack,
  onForward,
  overStore = false,
  search,
  right,
  fold = 0,
}: {
  current: TopTab
  tabs: NavTabSpec[]
  canBack: boolean
  canForward: boolean
  onBack: () => void
  onForward: () => void
  /** Only the visible Store needs menus in a separate native web view. */
  overStore?: boolean
  /** The row's search, beside the tabs: one icon that grows into a field. */
  search?: ReactNode
  right?: ReactNode
  /** How much of the row has folded away (`useRowFold`). */
  fold?: number
}) {
  const { t } = useI18n()
  // The pill follows a press at once and stays on it while the page loads, so
  // the selection never lags behind the click; it lets go when the page has
  // caught up (or after a few seconds, if the press went nowhere).
  const [target, setTarget] = useState<TopTab | null>(null)
  useEffect(() => {
    if (!target) return
    if (current === target) return setTarget(null)
    const t = window.setTimeout(() => setTarget(null), 4000)
    return () => window.clearTimeout(t)
  }, [current, target])
  const active = target ?? current

  const track = useRef<HTMLDivElement | null>(null)
  const slots = useRef(new Map<TopTab, HTMLElement>())
  const [pill, setPill] = useState<{ left: number; width: number } | null>(null)
  const measure = useCallback(() => {
    const el = slots.current.get(active)
    if (!el) return setPill(null)
    setPill((p) => (p && p.left === el.offsetLeft && p.width === el.offsetWidth ? p : { left: el.offsetLeft, width: el.offsetWidth }))
  }, [active])
  useLayoutEffect(measure)
  useEffect(() => {
    if (!track.current) return
    // On the next frame, as every observer here does (KB-0251).
    let frame = 0
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(measure)
    })
    ro.observe(track.current)
    slots.current.forEach((el) => ro.observe(el))
    return () => {
      cancelAnimationFrame(frame)
      ro.disconnect()
    }
  }, [measure, tabs.length])
  const shownTabs = fold >= FOLD.profile ? tabs.filter((t) => t.id !== 'profile') : tabs

  return (
    <nav aria-label={t('shell.main')} className="no-drag flex min-w-0 flex-1 items-center gap-2">
      <div className="flex shrink-0 gap-1">
        <IconButton label={t('shell.back')} disabled={!canBack} onClick={onBack}>
          <ArrowLeft className="size-4" />
        </IconButton>
        <IconButton label={t('shell.forward')} disabled={!canForward} onClick={onForward}>
          <ArrowRight className="size-4" />
        </IconButton>
      </div>
      <div ref={track} className="k-dock kryo-pill relative flex shrink-0 items-center gap-1 border border-border bg-card p-1">
        {pill ? (
          <span
            aria-hidden
            className="kryo-pill pointer-events-none absolute bottom-1 top-1 bg-primary transition-[left,width] duration-300 ease-[cubic-bezier(0.32,0.72,0,1)]"
            style={{ left: pill.left, width: pill.width }}
          />
        ) : null}
        {shownTabs.map((t) => (
          <NavTab
            key={t.id}
            tab={t}
            iconOnly={fold >= FOLD.labels}
            noIcon={fold >= FOLD.tabIcons && fold < FOLD.labels}
            current={active === t.id}
            native={overStore && isTauri()}
            slot={(el) => {
              if (el) slots.current.set(t.id, el)
              else slots.current.delete(t.id)
            }}
            onPress={() => setTarget(t.id)}
          />
        ))}
      </div>
      {search}
      {/* What is left of the row's middle drags the window, so the address
          ends up against the account instead of trailing the tabs. */}
      <div data-maximize className="drag min-w-4 flex-1 self-stretch" />
      {/* The address sits on every page, so the row folds the same way
          everywhere: going from the Store to the Library does not move the
          tabs and bring the menus back, at any window short of full screen
          (suggestion #103). Unused, the slot drags the window like the rest. */}
      <div
        data-maximize={right ? undefined : ''}
        aria-hidden={right ? undefined : true}
        className={cn('flex w-[25rem] items-center gap-2 self-stretch', fold >= FOLD.labels ? 'min-w-24' : fold >= FOLD.address ? 'min-w-40' : 'min-w-56', !right && 'drag')}
      >
        {right}
      </div>
    </nav>
  )
}

function NavTab({
  tab,
  iconOnly,
  noIcon,
  current,
  native,
  slot,
  onPress,
}: {
  tab: NavTabSpec
  iconOnly: boolean
  /** Short of room: the label alone. */
  noIcon: boolean
  current: boolean
  native: boolean
  slot: (el: HTMLElement | null) => void
  onPress: () => void
}) {
  const TabIcon = TAB_ICONS[tab.id]
  const menuId = `tab:${tab.id}`
  const [domOpen, setDomOpen] = useState(false)
  /** Opened from the keyboard: the first row is lit. Opened by the pointer: nothing is. */
  const [byKeyboard, setByKeyboard] = useState(false)
  const nativeOpen = useNativeOpen(native ? menuId : undefined)
  const open = native ? nativeOpen : domOpen
  const timer = useRef<number | null>(null)
  const onTab = useRef(false)
  const inPopup = useRef(false)
  const button = useRef<HTMLButtonElement | null>(null)
  const wrapper = useRef<HTMLDivElement | null>(null)
  const closeLocal = () => {
    setDomOpen(false)
    // The menu floats outside the tab (`Floating`), so focus in it counts too.
    const at = document.activeElement
    if (wrapper.current?.contains(at) || at?.closest('[data-kryo-float]')) button.current?.focus({ preventScroll: true })
  }
  useDismiss(!native && domOpen, wrapper, closeLocal)

  const clear = () => {
    if (timer.current) window.clearTimeout(timer.current)
    timer.current = null
  }
  const show = (keyboard = false) => {
    if (!tab.items.length) return
    if (!native) return setDomOpen(true)
    const r = button.current?.getBoundingClientRect()
    if (r) void openMenu(menuId, r, tab.items, 'left', undefined, keyboard, !keyboard)
  }
  const hideSoon = (delay: number) => {
    clear()
    timer.current = window.setTimeout(() => {
      if (onTab.current || inPopup.current) return
      if (!native) closeLocal()
      else if (popupOpen() === menuId) closeMenu()
    }, delay)
  }

  // Leaving the menu (not into the tab) closes it, like leaving the tab.
  useEffect(() => {
    if (!native) return
    return onPopupHover((inside) => {
      if (popupOpen() !== menuId) return
      inPopup.current = inside
      if (!inside) hideSoon(220)
    })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [native, menuId])
  useEffect(() => () => {
    clear()
    if (native && popupOpen() === menuId) closeMenu()
  }, [native, menuId])
  useEffect(() => { if (!open) inPopup.current = false }, [open])
  useEffect(() => { setDomOpen(false) }, [native])

  return (
    <div
      ref={(el) => {
        wrapper.current = el
        slot(el)
      }}
      className="relative"
      onPointerEnter={() => {
        onTab.current = true
        clear()
        if (open) return
        // The menu view is ready by the time this opens.
        if (native) warmMenus()
        // Moving over from another tab's open menu switches straight away.
        const other = native && popupOpen()?.startsWith('tab:')
        timer.current = window.setTimeout(() => {
          setByKeyboard(false)
          show()
        }, other ? 0 : 280)
      }}
      onPointerLeave={() => {
        onTab.current = false
        // Time to cross the gap into the menu.
        hideSoon(native ? 350 : 160)
      }}
    >
      <button
        ref={button}
        type="button"
        data-menu={native ? menuId : undefined}
        aria-current={current ? 'page' : undefined}
        aria-haspopup={tab.items.length ? 'menu' : undefined}
        aria-expanded={tab.items.length ? open : undefined}
        aria-label={iconOnly ? tab.label : undefined}
        title={iconOnly ? tab.label : undefined}
        onKeyDown={(e) => {
          if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
          e.preventDefault()
          clear()
          setByKeyboard(true)
          show(true)
        }}
        onClick={() => {
          clear()
          if (native) closeMenu()
          else setDomOpen(false)
          onPress()
          tab.onOpen()
        }}
        className={cn(
          'kryo-pill relative flex h-9 max-w-56 items-center gap-2 text-xs font-bold uppercase tracking-[0.16em] transition-colors duration-300',
          iconOnly ? 'px-3' : 'px-3.5',
          current ? 'text-primary-foreground' : 'text-muted-foreground hover:bg-secondary hover:text-foreground',
        )}
      >
        {/* The profile tab's User has a filled picture for the on state (pixel-icons.tsx FILLED);
            Store, Library and Community have none, so they stay outlined. */}
        {noIcon ? null : <TabIcon className={cn('size-3.5 shrink-0', current && tab.id === 'profile' && 'fill-current')} />}
        {iconOnly ? null : <span className="truncate">{tab.label}</span>}
      </button>
      {!native && domOpen ? (
        <Floating role="menu" anchor={() => button.current?.getBoundingClientRect()} gap={8} className={MENU_PANEL}>
          <MenuList items={tab.items} onDone={() => setDomOpen(false)} autoFocus={byKeyboard} />
        </Floating>
      ) : null}
    </div>
  )
}
