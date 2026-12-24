import { NewDot } from '@/ui/FeatureNotice'
import { Face, initialOf } from '@/ui/Face'
import { Num } from '@/ui/Num'
import { ProfileLink, TeamName } from '@/ui/TeamName'
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react'
import { flushSync } from 'react-dom'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { Bell, ChevronDown, Copy, Expand, Megaphone, Minus, Shrink, Square, X } from '@/ui/pixel-icons'
import { Matrix, MenuButton, menuArrows, type MenuEntry } from '@/ui'
import { InboxList } from '@/popup/InboxList'
import { CornerMark, KryoMark } from '@/ui/ascii/KryoMark'
import { DevEndpointNotice } from '@/ui/DevEndpointNotice'
import { PreviewReportButton } from '@/shell/PreviewReport'
import { PreviewPill } from '@/shell/PreviewWelcome'
import { KryosCoin, compactKryos } from '@/ui/KryosCoin'
import { closeWindow, isTauri, minimizeWindow, toggleFullscreen, toggleMaximize, useWindowState } from '@/lib/window'
import { openInbox } from '@/lib/popup'
import { cn } from '@/lib/utils'
import { useI18n } from '@/i18n'
import type { Account } from '@/hooks/useAccount'
import type { Inbox, News } from '@/hooks/useInbox'

/**
 * What gives way when the row is short, in order. First room is won back: the
 * tabs drop their icons, Add to library becomes its icon, the address may get
 * narrower than it likes. Then the rest folds into the account menu. The row
 * never wraps: each step is one thing a menu can do too, so a narrow window
 * loses room and not features. There is no menu bar: what it held lives in
 * the tabs, the account menu and the Library (owner, 2026-11-06).
 */
export const FOLD = { tabIcons: 1, addIcon: 2, address: 3, news: 4, kryos: 5, fullscreen: 6, profile: 7, labels: 8, name: 9, site: 10 }

/**
 * How far the row has to fold to fit, measured and not guessed from the window:
 * a long name or a big font needs it sooner. `content` is whatever changes the
 * row's width without the window changing; `rev` asks for the same measure
 * again once something has finished moving (the row's search).
 */
export function useRowFold(content: string, rev = 0) {
  const row = useRef<HTMLElement | null>(null)
  const [fold, setFold] = useState(0)
  const [width, setWidth] = useState(0)
  useEffect(() => {
    if (!row.current) return
    // In step with the resize, so a frame never shows the row unfolded.
    const el = row.current
    const watch = new ResizeObserver(() =>
      flushSync(() => {
        setFold(0)
        setWidth(el.clientWidth)
      }),
    )
    watch.observe(el)
    return () => watch.disconnect()
  }, [])
  useLayoutEffect(() => setFold(0), [content, rev])
  useLayoutEffect(() => {
    // The navigation takes what is left, so it is where the row runs out.
    const nav = row.current?.querySelector('nav')
    if (nav && nav.scrollWidth > nav.clientWidth && fold < FOLD.site) setFold(fold + 1)
  }, [fold, width, content, rev])
  return { row, fold }
}

/**
 * The window's one row: the mark, the client's navigation (`nav`), then what is
 * new on kryo.to, the bell, the Kryos, the account, full screen and the window
 * buttons. The empty parts drag the window and a double-click on them
 * maximizes. They are `.drag` areas beside the controls, never around them:
 * inside a drag area a control loses its cursor. Menus open in the menu view,
 * or the Store's page when the Store is showing, over it without hiding it.
 */
export function TitleBar({
  offline = false,
  account,
  inbox,
  news,
  accountMenu,
  markMenu,
  onAboutPreview,
  newSettings = false,
  nav,
  rowRef,
  fold = 0,
  onNews,
  onOpenNotification,
  onMarkRead,
  onAllNotifications,
  onKryos,
  where = '',
}: {
  /** No connection: a quiet pill says so, and what needs kryo.to waits. */
  offline?: boolean
  account: Account
  inbox: Inbox
  news: News | null
  accountMenu: MenuEntry[]
  /** The K// mark's quick menu (Shell): shortcuts to places that live elsewhere too. */
  markMenu?: MenuEntry[]
  /** Kryoto Desktop Preview: the pill beside K// opens what the Preview is. */
  onAboutPreview?: () => void
  /** A dot on the account menu: something new in Settings the player has not opened. */
  newSettings?: boolean
  /** Back, forward, the tabs and the address: `NavBar`. */
  nav: ReactNode
  rowRef: RefObject<HTMLElement | null>
  /** How much has folded away (`useRowFold`). */
  fold?: number
  onNews: () => void
  /** `id`: the notification opened, so it is marked read (KB-0291). */
  onOpenNotification: (url: string | null, id?: string) => void
  onMarkRead: () => void
  onAllNotifications: () => void
  /** The coin beside the account: opens the Kryos wallet in the Store. */
  onKryos: () => void
  /** Where the player is, for Kryoto Desktop Preview's Report button: a Store page or a tab. */
  where?: string
}) {
  const { fullscreen } = useWindowState()
  const { t } = useI18n()

  const initial = initialOf(account.displayName || account.username || '?')

  return (
    // Clipped sideways only: a row that still does not fit when everything has
    // folded (a window near its narrowest) must never make the whole app scroll
    // sideways under it; what opens from it still hangs below.
    <header ref={rowRef} className="k-titlebar relative z-50 flex h-13 shrink-0 select-none items-stretch overflow-x-clip border-b border-border bg-background">
      {markMenu ? (
        <>
          {/* Its own control beside the drag area, never inside it: inside one a control loses its cursor (WebView2). */}
          <div data-maximize className="drag w-1.5 shrink-0" />
          <div className="no-drag flex shrink-0 items-center">
            <MarkButton items={markMenu} />
          </div>
          <div data-maximize className="drag w-1 shrink-0" />
        </>
      ) : (
        <div data-maximize className="drag flex shrink-0 items-center pl-3.5 pr-2">
          <KryoMark className="pointer-events-none h-7" />
        </div>
      )}
      {nav}
      {/* The navigation fills the middle and its own spare room drags the
          window, so this is only the gap to the window's controls. */}
      <div data-maximize className="drag w-2 shrink-0" />

      <div className="no-drag flex shrink-0 items-center gap-2 pr-1.5">
        {offline ? (
          <span
            title={t('shell.offlineHint')}
            className="kryo-pill flex h-6 items-center gap-1.5 border border-border px-2 text-[10px] uppercase tracking-wider text-muted-foreground"
          >
            <Matrix state="connect" className="size-3" />
            {t('shell.offline')}
          </span>
        ) : null}
        <DevEndpointNotice compact />
        {/* Kryoto Desktop Preview only (src/lib/endpoint.ts IS_PREVIEW_BUILD). */}
        {/* "Preview" beside Report, as on preview.kryo.to; a flask alone when the row is short. */}
        {onAboutPreview ? <PreviewPill onOpen={onAboutPreview} compact={fold >= FOLD.news} /> : null}
        <PreviewReportButton page={where} username={account.guest ? null : account.username} />
        {news?.version && fold < FOLD.news ? (
          <button
            type="button"
            onClick={onNews}
            title={t('shell.changelog', { version: news.version })}
            className="kryo-pill flex h-7 items-center gap-1.5 px-2.5 text-[10px] uppercase tracking-wider text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
          >
            <Megaphone className="size-3.5" />
            <span>{news.version}</span>
          </button>
        ) : null}

        {account.guest ? null : (
          <MenuButton
            native="bell"
            label={inbox.unreadCount ? t('shell.notificationsUnread', { count: inbox.unreadCount }) : t('shell.menu.notifications')}
            align="right"
            nativeOpen={(anchor) =>
              void openInbox('bell', anchor, inbox, { open: onOpenNotification, markRead: onMarkRead, all: onAllNotifications })
            }
            className="kryo-pill relative grid size-7 place-items-center text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground aria-expanded:bg-secondary"
            trigger={
              <>
                <Bell className="size-3.5" />
                {inbox.unreadCount ? (
                  <span className="kryo-pill absolute -right-0.5 -top-0.5 grid h-3.5 min-w-3.5 place-items-center bg-primary px-1 text-[8px] font-bold text-primary-foreground">
                    <Num value={inbox.unreadCount}>{inbox.unreadCount > 9 ? '9+' : inbox.unreadCount}</Num>
                  </span>
                ) : null}
              </>
            }
            // The Store off screen: the same list as the menu view's, in this page.
            panel={(close) => (
              <div className="grid w-80 gap-0.5" onKeyDown={(e) => menuArrows(e, e.currentTarget)}>
                <InboxList
                  inbox={inbox}
                  labels={{ title: t('shell.menu.notifications'), markRead: t('shell.markAllRead'), seeAll: t('shell.seeAll') }}
                  onOpen={(i) => {
                    close()
                    const n = inbox.notifications[i]
                    if (n) onOpenNotification(n.url, n.id)
                  }}
                  onRead={() => {
                    close()
                    onMarkRead()
                  }}
                  onAll={() => {
                    close()
                    onAllNotifications()
                  }}
                />
              </div>
            )}
          />
        )}

        {/* Your Kryos, as on kryo.to: the coin and the amount. A click opens
            the wallet, where they are claimed and spent. */}
        {!account.guest && typeof account.kryos === 'number' && fold < FOLD.kryos ? (
          <button
            type="button"
            onClick={onKryos}
            title={t('shell.kryosTitle', { amount: account.kryos.toLocaleString('en-GB') })}
            aria-label={t('shell.kryosLabel', { amount: account.kryos.toLocaleString('en-GB') })}
            className="kryo-pill flex h-7 items-center gap-1.5 border border-border px-2.5 text-[11px] tabular-nums text-foreground transition-colors hover:border-foreground"
          >
            <KryosCoin size={14} className="shrink-0" />
            <Num value={account.kryos}>{compactKryos(account.kryos)}</Num>
          </button>
        ) : null}

        <div className="kryo-pill flex h-7 items-center gap-1 border border-border pl-0.5 pr-1 text-[11px] text-foreground">
          <ProfileLink username={account.guest ? null : account.username} className="kryo-pill inline-flex min-w-0 items-center gap-2 hover:text-primary focus-visible:outline-2 focus-visible:outline-primary">
              <Face url={account.avatarUrl} name={initial} className="size-6 text-[10px]" />
              <span className={fold >= FOLD.name ? 'sr-only' : 'max-w-40 truncate'}><TeamName username={account.guest ? null : account.username}>{account.displayName || account.username}</TeamName></span>
          </ProfileLink>
          <MenuButton native="account" label={t('shell.accountMenu')} align="right" items={accountMenu} className="kryo-pill grid place-items-center p-1 text-muted-foreground hover:text-foreground" trigger={<span className="relative inline-flex"><ChevronDown className="size-3" aria-hidden />{newSettings ? <NewDot className="absolute -right-1 -top-1" /> : null}</span>} />
        </div>

        {isTauri() && fold < FOLD.fullscreen ? (
          <button
            type="button"
            aria-label={fullscreen ? t('shell.leaveFullScreen') : t('shell.fullScreen')}
            title={fullscreen ? t('shell.leaveFullScreenKey') : t('shell.fullScreenKey')}
            onClick={() => void toggleFullscreen()}
            className="kryo-pill grid size-7 place-items-center text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
          >
            {fullscreen ? <Shrink className="size-3.5" /> : <Expand className="size-3.5" />}
          </button>
        ) : null}
      </div>

      {isTauri() ? <WindowControls /> : null}
    </header>
  )
}

/**
 * Minimize, maximize or restore, and close, where Windows 11 has them: 46
 * pixels wide and the bar's full height, the red close, and dimmed while the
 * window is not the one in front. Drawn with Kryoto's own pixel icons on every
 * system (they were Segoe's font glyphs on Windows, typed characters standing
 * in for icons). Maximize follows the window (a drag to the top of the
 * screen, a double-click on the bar, Win+Up), not just this button, and hides
 * in full screen.
 */
export function WindowControls() {
  const { maximized, fullscreen } = useWindowState()
  const active = useWindowFocus()
  const { t } = useI18n()
  return (
    <div className={cn('no-drag flex items-stretch', !active && 'opacity-60')}>
      <WindowButton label={t('shell.window.minimize')} onClick={() => void minimizeWindow()}>
        <Minus className="size-3" aria-hidden />
      </WindowButton>
      {fullscreen ? null : (
        <WindowButton label={maximized ? t('shell.window.restore') : t('shell.window.maximize')} onClick={() => void toggleMaximize()}>
          {maximized ? <Copy className="size-3" aria-hidden /> : <Square className="size-3" aria-hidden />}
        </WindowButton>
      )}
      <WindowButton label={t('shell.window.close')} onClick={() => void closeWindow()} danger>
        <X className="size-3" aria-hidden />
      </WindowButton>
    </div>
  )
}

/** Whether this window is the one in front, as Windows dims its buttons when not. */
function useWindowFocus() {
  const [active, setActive] = useState(() => (typeof document === 'undefined' ? true : document.hasFocus()))
  useEffect(() => {
    if (!isTauri()) return
    let stop: (() => void) | undefined
    let cancelled = false
    void getCurrentWindow()
      .onFocusChanged(({ payload }) => setActive(payload))
      .then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
  return active
}

function WindowButton({
  label,
  onClick,
  danger = false,
  children,
}: {
  label: string
  onClick: () => void
  danger?: boolean
  /** Its pixel icon. */
  children: React.ReactNode
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      // A press that turns into a drag would otherwise start moving the
      // window from its button.
      onMouseDown={(e) => e.stopPropagation()}
      onClick={onClick}
      className={cn(
        'kryo-square grid w-[46px] place-items-center text-foreground/90 transition-colors duration-75',
        danger
          ? 'hover:bg-[#c42b1c] hover:text-white active:bg-[#c42b1c]/90 active:text-white/80'
          : 'hover:bg-foreground/[0.06] active:bg-foreground/[0.04] active:text-foreground/60',
      )}
    >
      {children}
    </button>
  )
}

/**
 * The logo as a button (owner, 2026-12-04): a press presses its D-pad and
 * button too, in pixel steps (not with reduced motion), pointing at it makes
 * its light hop onto the button, and a press opens the quick menu in the menu view, like the account menu. Enter or
 * Space opens it, arrows move, Esc closes (MenuButton).
 */
function MarkButton({ items }: { items: MenuEntry[] }) {
  const [presses, setPresses] = useState(0)
  const [hovers, setHovers] = useState(0)
  const { t } = useI18n()
  return (
    <div onPointerEnter={() => setHovers((n) => n + 1)} onPointerDown={() => setPresses((n) => n + 1)} onKeyDown={(e) => (e.key === 'Enter' || e.key === ' ' ? setPresses((n) => n + 1) : undefined)}>
      <MenuButton
        native="mark"
        label={t('shell.kryotoMenu')}
        items={items}
        className="kryo-pill grid h-9 place-items-center px-1.5 text-foreground transition-colors hover:bg-secondary focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-primary aria-expanded:bg-secondary"
        trigger={<CornerMark hovers={hovers} presses={presses} className="pointer-events-none h-7" label="Kryoto" />}
      />
    </div>
  )
}
