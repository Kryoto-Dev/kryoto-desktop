import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  ArrowUpRight,
  Bell as BellIcon,
  Bookmark,
  ChartColumn,
  CircleHelp,
  Cloud,
  Download as DownloadIcon,
  FlaskConical,
  FolderHeart,
  FolderInput,
  Images,
  FolderPlus,
  HeartHandshake,
  Eye,
  EyeOff,
  FolderOpen,
  ListChecks,
  Globe,
  Info,
  House,
  LayoutGrid,
  LifeBuoy,
  LogOut,
  MessageCircle,
  MessageSquarePlus,
  Newspaper,
  Palette,
  PenLine,
  Play,
  Plus,
  Settings as SettingsIcon,
  Sparkles,
  Square,
  Trash2,
  User,
  Gamepad2,
  Layers,
  Monitor,
  ScrollText,
  Wrench,
  Wine,
  Search as SearchIcon,
  Power,
  Pin,
  RotateCw,
  ShieldBan,
  MessagesSquare,
} from '@/ui/pixel-icons'
import { ACTION_FAILED_EVENT, Button, ContextMenu, Modal, type MenuEntry } from '@/ui'
import { LogoMotion, SCENES } from '@/ui/logo/LogoMotion'
import { EmptyState } from '@/ui/EmptyState'
import { branchLabel, copyLabel, titleWithBranch } from '@/library/BranchTag'
import { CallOverlay } from '@/friends/CallOverlay'
import { friendName, useFriends } from '@/hooks/useFriends'
import { FOLD, TitleBar, useRowFold } from '@/shell/TitleBar'
import { compactKryos } from '@/ui/KryosCoin'
import { NavBar, type NavTabSpec, type TopTab } from '@/shell/NavBar'
import { RowSearch, type SearchAction, type SearchGame } from '@/shell/RowSearch'
import { AdblockDialog, UrlPill, WebSlot } from '@/shell/WebView'
import { BottomBar } from '@/shell/BottomBar'
import { ServiceNotice } from '@/shell/ServiceNotice'
import { NetworkBlocked } from '@/shell/NetworkBlocked'
import { UpdateCheck, UpdatePrompt } from '@/shell/UpdatePrompt'
import { setRestartView } from '@/lib/updates'
import { PreviewAbout, usePreviewRound } from '@/shell/PreviewWelcome'
import { CloudSavesPrompt } from '@/shell/CloudSavesPrompt'
import { FeatureNotice, useNewSettings, type WhatsNewPlace } from '@/ui/FeatureNotice'
import { WriteupNudge } from '@/ui/WriteupNudge'
import { StoreCopy, useStoreCopy } from '@/shell/StoreCopy'
import { noteSiteAnswered, useSiteCopy } from '@/lib/node-catalog'
import { ReleaseIntro } from '@/ui/ReleaseIntro'
import { BRIDGE_AFTER_SETUP, SETUP_AGAIN, SETUP_NEWS, SetupPromptGate } from '@/setup/setup-meta'
import { FoundGamesAfterUpdate } from '@/library/FoundGames'
import { InstallFolderPrompt } from '@/downloads/InstallFolderPrompt'
import { FirstLaunchRuntimes } from '@/library/FirstLaunchRuntimes'
import { CollectionInstall } from '@/library/CollectionInstall'
import { usePlaytimeGate } from '@/shell/PlaytimePrompt'
import { Toasts, useToasts, type Toast } from '@/shell/Toasts'
import { setOverlayRoute, useFriendNotices, useQuietWords } from '@/lib/overlay-notices'
import { useNotesSync } from '@/lib/notes-sync'
import { NotesOnPlay } from '@/notes/NotesOnPlay'
import type { OverlayAsk } from '@/shell/Companion'
import { Sidebar } from '@/library/Sidebar'
import { LibraryHome } from '@/library/LibraryHome'
import { GamePage } from '@/library/GamePage'
import { CatalogGamePage } from '@/library/CatalogGamePage'
import { LaunchChooser } from '@/library/LaunchChooser'
import { carry, launcherName, merges } from '@/lib/launchers'
import { discordGames, useDiscord } from '@/lib/discord'
import { IS_PREVIEW_BUILD, SITE_ORIGIN } from '@/lib/endpoint'
import { ArchiveDrop, pickArchive } from '@/downloads/ArchiveDrop'
import { isWebSection, type SettingsSection } from '@/settings/sections'
import { useLibrary } from '@/hooks/useLibrary'
import type { Account } from '@/hooks/useAccount'
import type { useInbox } from '@/hooks/useInbox'
import { requestPad, useControllerFeature, usePadStore } from '@/hooks/usePads'
import { usePadNavigation } from '@/lib/pad-nav'
import { PadHints } from '@/controller/PadHints'
import { familyOf, padGames } from '@/lib/pad'
import { setSavedStatus, setSavedStatusMany, useHiddenSlugs, useSaved, STATUSES, STATUS_LABEL, type SavedEntry, type SavedStatus } from '@/hooks/useSaved'
import { collections as collectionsApi, useCollections } from '@/lib/collections'
import type { useBrowserPage } from '@/hooks/useBrowserPage'
import { downloads, isActive, progressOf, useDownloads, type Download } from '@/lib/downloads'
import { useGameUpdates } from '@/library/useAutoUpdates'
import { startsUpdate, updateButton } from '@/library/UpdateState'
import { ownCopyOffer } from '@/lib/game-updates'
import { useOnline } from '@/lib/online'
import { isOutage, pokeHealth, useServiceHealth } from '@/lib/health'
import { holdPrompts, useDialogCount } from '@/lib/prompts'
import { settingsApi, useSettings } from '@/lib/settings'
import { anchorOf, parseSettingsAddress, revealSetting, settingsHome } from '@/lib/settings-links'
import { SETTING_INDEX, settingPage } from '@/settings/settings-index'
import { OPEN_APP_LINK_EVENT, type AppLink } from '@/lib/app-links'
import * as nav from '@/lib/history'
import type { View } from '@/lib/history'
import { call, errorText, on } from '@/lib/bridge'
import { CompanionOverlay, companionExpand, companionToggle, useRunningSince, type CompanionState } from '@/shell/Companion'
import { startActiveBeacon } from '@/lib/chat'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { useI18n } from '@/i18n'
import { logError, logWarn } from '@/lib/log'
import { flushPlays, isExpectedReportError, reportPlay } from '@/lib/play-reports'
import { syncPlaytime } from '@/lib/playtime-sync'
import { markStoreLooked, noteUpdates } from '@/bigpicture/screensavers/info'
import { FLUXER_URL, REDDIT_URL, SOURCE_URL, YOUTUBE_URL } from '@/lib/community'
import { FluxerChat, SitePage, SitesList } from '@/shell/SitePage'
import { FLUXER_ID, FLUXER_LINK_PATH, isFluxer, isKryotoChat, isMedia, setChatProvider, siteById, siteOpenOutside, siteStartAt, useSites, useSitesAccountSync } from '@/lib/sites'
import { PROBLEM_LABEL, problemPath, requestPath } from '@/lib/game-help'
import { entryIsVr, entryLabel, folderName, gameLogs, isWindowsHost, library, plainPath, playTarget, type LibraryGame } from '@/lib/library'
import {
  exitApp,
  isTauri,
  OPEN_BIG_PICTURE_EVENT,
  OPEN_GAME_EVENT,
  OPEN_LIBRARY_EVENT,
  OPEN_SETTINGS_EVENT,
  OPEN_SETUP_EVENT,
  OPEN_STORE_EVENT,
  openExternal,
  setStoreVisible,
  signOut,
  toggleFullscreen,
} from '@/lib/window'

const FriendsPage = lazy(() => import('@/friends/FriendsPage').then((m) => ({ default: m.FriendsPage })))
const SettingsPage = lazy(() => import('@/settings/SettingsPage').then((m) => ({ default: m.SettingsPage })))
const BigPicture = lazy(() => import('@/bigpicture/BigPicture').then((m) => ({ default: m.BigPicture })))
// The normal window's screensaver (off until turned on in Settings > Display & sound).
const IdleScreensaver = lazy(() => import('@/bigpicture/Screensaver').then((m) => ({ default: m.Screensaver })))
const DownloadsPage = lazy(() => import('@/downloads/DownloadsPage').then((m) => ({ default: m.DownloadsPage })))
const ScreenshotsPage = lazy(() => import('@/library/ScreenshotsPage').then((m) => ({ default: m.ScreenshotsPage })))
const Bridge = lazy(() => import('@/library/Bridge').then((m) => ({ default: m.Bridge })))
const InstallFromFile = lazy(() => import('@/downloads/InstallFromFile').then((m) => ({ default: m.InstallFromFile })))
const GameProperties = lazy(() => import('@/library/GameProperties').then((m) => ({ default: m.GameProperties })))
const SetupDialog = lazy(() => import('@/setup/FirstStart').then((m) => ({ default: m.SetupDialog })))
const InviteFriendDialog = lazy(() => import('@/friends/InviteFriendDialog').then((m) => ({ default: m.InviteFriendDialog })))
const AddGameDialog = lazy(() => import('@/library/AddGameDialog').then((m) => ({ default: m.AddGameDialog })))
const UninstallDialog = lazy(() => import('@/library/UninstallDialog').then((m) => ({ default: m.UninstallDialog })))

const EMPTY_DOWNLOADS: Download[] = []

type Browser = ReturnType<typeof useBrowserPage>

type Overlay =
  | { kind: 'add'; slug: string | null }
  /** A game's archive already on this PC, installed from where it is (downloads/InstallFromFile.tsx). */
  | { kind: 'file'; path: string; slug: string | null }
  | { kind: 'choose'; id: string }
  | { kind: 'props'; id: string; tab?: 'versions' | 'logs' | 'repair' | 'controller' | 'files' }
  | { kind: 'uninstall'; id: string }
  | { kind: 'about' }
  /** The built-in ad blocker, from its shield in the address pill. */
  | { kind: 'adblock' }
  /** Games in from, and out to, other launchers (library/Bridge.tsx). */
  | { kind: 'bridge' }
  /** Every game a launcher keeps, off the Library. */
  | { kind: 'unlist'; launcher: string }
  /** The setup again, from Settings, or What's new alone, from the account menu. */
  | { kind: 'setup' }
  | { kind: 'news' }
  | { kind: 'preview' }
  | { kind: 'invite'; id: string }

/** Which top tab a kryo.to address lights, the way Steam lights its nav. */
/** A Store page's path for a report: never its query, which can carry a code. */
function safePath(url: string): string {
  try {
    return new URL(url).pathname
  } catch {
    return ''
  }
}

function tabForUrl(url: string, catalogEndpoint?: string): TopTab {
  let path = '/'
  try {
    const u = new URL(url)
    const endpoint = catalogEndpoint?.trim()
    const isCatalog = endpoint
      ? u.origin === new URL(endpoint).origin
      : /(^|\.)kryo\.to$/.test(u.hostname)
    if (!isCatalog) return 'store'
    path = u.pathname
  } catch {
    return 'store'
  }
  if (/^\/(user|settings|account|notifications|library|login|signup|register)(\/|$)/.test(path)) return 'profile'
  if (/^\/(blog|collections|testers|stats|community|rolls|art|contribute)(\/|$)/.test(path)) return 'community'
  return 'store'
}

/** One of kryo.to's own pages, not a site opened in the Store or the status page. */
function onKryotoPage(url: string, catalogEndpoint?: string): boolean {
  try {
    const page = new URL(url)
    const endpoint = catalogEndpoint?.trim()
    if (endpoint) return page.origin === new URL(endpoint).origin
    return page.hostname !== 'status.kryo.to' && /(^|\.)kryo\.to$/.test(page.hostname)
  } catch {
    return false
  }
}

function slugOnPage(url: string, catalogEndpoint?: string): string | null {
  try {
    const page = new URL(url)
    const endpoint = catalogEndpoint?.trim()
    const isCatalog = endpoint
      ? page.origin === new URL(endpoint).origin
      : /(^|\.)kryo\.to$/.test(page.hostname)
    if (!isCatalog) return null
    const m = page.pathname.match(/^\/game\/([a-z0-9-]+)/i)
    return m?.[1] ? m[1].toLowerCase() : null
  } catch {
    return null
  }
}

export function Shell({ startPage, account, browser, inbox: inboxState }: { startPage: 'store' | 'library'; account: Account; browser: Browser; inbox: ReturnType<typeof useInbox> }) {
  const { t } = useI18n()
  const lib = useLibrary()
  const shownGames = useMemo(() => lib.games.filter((g) => !g.hidden), [lib.games])
  const { inbox, news, markAllRead, markRead } = inboxState
  const downloadState = useDownloads()
  const dl = downloadState.list
  const dlRef = useRef(dl)
  dlRef.current = dl
  const saved = useSaved()
  const ownLists = useCollections().collections.filter((c) => c.role === 'owner' || c.role === 'collaborator')
  const hiddenSlugs = useHiddenSlugs()
  const { state: page, actions: web } = browser
  const { toasts, push, dismiss } = useToasts()
  const guest = !!account.guest
  // Pinned sites, and Fluxer as the chat (lib/sites.ts): the same on every
  // device of the account.
  const sites = useSites()
  const fluxerChat = sites.chatProvider === 'fluxer'
  useSitesAccountSync(guest ? null : account.username || null)
  const leaveAccount = () => void signOut().catch((e: unknown) => push({ title: t('shell.toast.signOutFailed'), body: errorText(e), gameId: null }))

  const settings = useSettings()
  const catalogBase = (settings?.catalogEndpoint?.trim() || SITE_ORIGIN).replace(/\/+$/, '')

  /* ── History: one pair of arrows for the whole client (lib/history.ts) ── */
  const [history, setHistory] = useState(() => nav.start(startPage === 'store' ? { kind: 'web', url: page.url } : { kind: 'home' }))
  const view: View = nav.current(history)
  // The Kryoto Overlay (companion.rs, Suggestion #134): Ctrl+Shift+Tab over a game
  // (or the K// menu) turns the main window into an always-on-top command overlay with Game Hub,
  // Chat, Audio Mixer, Downloads, and System Stats; afterwards it puts the
  // window back as it was.
  const [companion, setCompanion] = useState(false)
  const [companionGameId, setCompanionGameId] = useState<string | null>(null)
  const companionRef = useRef(false)
  companionRef.current = companion
  const viewRef = useRef(view)
  viewRef.current = view
  const beforeCompanion = useRef<View | null>(null)
  const go = useCallback((next: View) => {
    if (companionRef.current && next.kind !== 'friends') {
      beforeCompanion.current = null
      companionRef.current = false
      setCompanion(false)
      setCompanionGameId(null)
      companionExpand()
    }
    setHistory((h) => nav.go(h, next))
  }, [])
  /** A kryo.to path (or full address) in the Store; none resumes the page it is on. */
  const openWeb = useCallback(
    (path?: string) => go({ kind: 'web', url: !path ? page.url : /^https?:/.test(path) ? path : `${catalogBase}${path}` }),
    [go, page.url, catalogBase],
  )
  useEffect(() => {
    const turn = (st: CompanionState) => {
      companionRef.current = st.up
      setCompanion(st.up)
      setCompanionGameId(st.gameId)
      if (st.up) {
        beforeCompanion.current ??= viewRef.current
      } else if (beforeCompanion.current) {
        const was = beforeCompanion.current
        beforeCompanion.current = null
        if (was.kind !== viewRef.current.kind) setHistory((h) => nav.go(h, was))
      }
    }
    let stop: (() => void) | undefined
    let gone = false
    void on<CompanionState>('companion-state', turn).then((fn) => (gone ? fn() : (stop = fn)))
    void call<CompanionState>('companion_state').then((st) => st.up && turn(st)).catch(() => {})
    return () => {
      gone = true
      stop?.()
    }
  }, [])
  const back = useCallback(() => setHistory((h) => nav.step(h, -1)), [])
  const forward = useCallback(() => setHistory((h) => nav.step(h, 1)), [])
  const canBack = history.index > 0
  const canForward = history.index < history.stack.length - 1
  // Kryoto Desktop Preview: what it is, once per install and per round (PreviewWelcome.tsx).
  const previewWelcome = usePreviewRound(!guest)
  // Kryoto Desktop Preview: reports made while signed out go now, as this account.
  useEffect(() => {
    if (IS_PREVIEW_BUILD && isTauri() && !guest) void call<number>('preview_report_flush').catch(() => 0)
  }, [guest, account.username])
  // An update restarts the app: it comes back on the page it was on (src-tauri window_place.rs).
  const viewNow = useRef(view)
  viewNow.current = view
  useEffect(() => {
    setRestartView(() => viewNow.current)
    if (isTauri()) {
      void call<string | null>('relaunch_view')
        .then((text) => {
          const back = nav.parseView(text)
          if (back) go(back)
        })
        .catch(() => {})
    }
    return () => setRestartView(null)
  }, [go])

  // The Store's web view follows the entry being shown. Where the page's own
  // history already has it one step away, that step is taken (instant, from
  // its cache); anything else is loaded. `pending` is where it was sent, so
  // a redirect on the way replaces the entry instead of adding one.
  const pending = useRef<{ url: string; from: string; at: number; stale: string[] } | null>(null)
  // Kryoto in front: this account's other devices leave chat notifications to it.
  useEffect(() => (isTauri() ? startActiveBeacon(() => getCurrentWindow().isFocused().catch(() => false)) : undefined), [])
  useEffect(() => {
    if (view.kind !== 'web' || nav.sameUrl(view.url, page.url)) return
    const p = pending.current
    if (p && nav.sameUrl(p.url, view.url) && Date.now() - p.at < 15_000) return
    // Addresses this navigation replaced (the page it left, and any target
    // that was still on its way): their reports can still arrive, late.
    const before = pending.current && Date.now() - pending.current.at < 15_000 ? pending.current : null
    pending.current = { url: view.url, from: page.url, at: Date.now(), stale: [...(before?.stale ?? []), page.url, ...(before ? [before.url] : [])].slice(-8) }
    if (page.back && nav.sameUrl(page.back, view.url)) web.back()
    else if (page.forward && nav.sameUrl(page.forward, view.url)) web.forward()
    else web.navigate(view.url)
    // Only when the entry changes: the page moving on its own is its report's job.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view])
  useEffect(
    () =>
      web.onNav((url, how) => {
        const p = pending.current
        // The page being left still reports itself for a moment after the Store
        // was sent elsewhere. That is not where the navigation ended up, and
        // taking it as such put the old page back in the history (the tab
        // jumped back and the new page seemed to take forever).
        if (p && Date.now() - p.at < 15_000 && !nav.sameUrl(url, p.url) && p.stale.some((u) => nav.sameUrl(u, url))) return
        pending.current = null
        setHistory((h) => nav.webMoved(h, url, how, !!p && Date.now() - p.at < 15_000))
      }),
    [web],
  )
  // The mouse's side buttons and Alt+arrows, anywhere in the client's own
  // chrome (inside the Store, the web view handles them itself).
  useEffect(() => {
    const onMouse = (e: MouseEvent) => {
      if (companionRef.current) return
      if (e.button === 3) back()
      else if (e.button === 4) forward()
      else return
      e.preventDefault()
    }
    const onKey = (e: KeyboardEvent) => {
      if (companionRef.current || !e.altKey) return
      if (e.key === 'ArrowLeft') back()
      else if (e.key === 'ArrowRight') forward()
    }
    window.addEventListener('mouseup', onMouse)
    window.addEventListener('keydown', onKey)
    // The same buttons pressed over the Store, reported by its page.
    let stopNav: (() => void) | undefined
    let cancelled = false
    void on<boolean>('nav-button', (fwd) => {
      if (companionRef.current) return
      if (fwd) forward()
      else back()
    }).then((fn) => (cancelled ? fn() : (stopNav = fn)))
    return () => {
      cancelled = true
      stopNav?.()
      window.removeEventListener('mouseup', onMouse)
      window.removeEventListener('keydown', onKey)
    }
  }, [back, forward])

  // Ctrl+R and F5 reload the Store page (when it is showing), never the app.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.key === 'F5' || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'r'))) return
      e.preventDefault()
      if (view.kind === 'web') web.reload()
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [view.kind, web])

  /* ── Overlays over the native web view ── */
  const [overlay, setOverlay] = useState<Overlay | null>(null)
  // The first start's Games step found launchers and the player wants their games: Bridge, once.
  useEffect(() => {
    if (sessionStorage.getItem(BRIDGE_AFTER_SETUP) !== '1') return
    sessionStorage.removeItem(BRIDGE_AFTER_SETUP)
    setOverlay({ kind: 'bridge' })
  }, [])
  const [ctx, setCtx] = useState<({ game: LibraryGame } | { saved: Pick<SavedEntry, 'slug' | 'title' | 'cover'> } | { download: Download }) & { x: number; y: number; track?: boolean; collect?: boolean } | null>(null)
  // Big Picture: full screen, over everything, the Store hidden under it.
  const [bigPicture, setBigPicture] = useState(false)
  // The overlay over a game holds them back too: a question would cover it.
  useEffect(() => holdPrompts(bigPicture || companion), [bigPicture, companion])
  // The normal window's screensaver is up: the Store's native layer goes down
  // under it, as for Big Picture. And whether something plays in the Store (a
  // trailer, an embedded player in use), which keeps it from starting.
  const [idleSaver, setIdleSaver] = useState(false)
  const [storeMedia, setStoreMedia] = useState(false)
  useEffect(() => {
    let stop: (() => void) | undefined
    let gone = false
    void on<boolean>('store-media', (playing) => setStoreMedia(!!playing)).then((fn) => (gone ? fn() : (stop = fn)))
    return () => {
      gone = true
      stop?.()
    }
  }, [])
  // Menus open in their own window over the Store; only dialogs hide it, every
  // one of them: the Store is a native layer and would cover any it left up.
  const dialogs = useDialogCount()
  // The row's search is open. Its findings are drawn over the Store by the
  // menu view (RowSearch.tsx), so the Store stays on screen under them.
  const [searchOpen, setSearchOpen] = useState(false)
  // The search bar takes its room at once, but its width settles a moment
  // later; the row measures again then (see `useRowFold`).
  const [rowFoldRev, setRowFoldRev] = useState(0)
  const settleRowFold = useCallback(() => setRowFoldRev((n) => n + 1), [])
  const online = useOnline()
  // Offline says so by itself (the title bar): the service's health only counts with a connection.
  const liveHealth = useServiceHealth()
  const health = online ? liveHealth : { ...liveHealth, state: 'ok' as const, parts: [] }
  const outage = isOutage(health)
  const storeOpen = view.kind === 'web'
  // Kryoto out and nothing to show for it in the Store: its slot says so instead.
  const storeBlocked = outage && (health.state === 'unreachable' || !health.statusUp)
  // kryo.to not reached from the Store: with Kryoto Nodes on and a copy of the
  // catalog on this PC, that copy takes the Store's slot, read-only
  // (shell/StoreCopy.tsx). Nodes off or no copy: as before. Once kryo.to's API
  // has already been answered from the copy, a Store page that is slow to come
  // is not waited on for long.
  const siteCopy = useSiteCopy()
  const storeUnreached =
    online &&
    storeOpen &&
    !companion &&
    ((outage && (onKryotoPage(page.url, settings?.catalogEndpoint) || page.url.startsWith(health.statusUrl))) ||
      (!!page.error && !page.error.local && onKryotoPage(page.error.url, settings?.catalogEndpoint)) ||
      page.wait === 'slow' ||
      (siteCopy !== null && !!page.wait))
  const storeCopy = useStoreCopy(storeUnreached)
  const storeVisible =
    !companion &&
    online &&
    (view.kind === 'web' || (view.kind === 'settings' && isWebSection(view.section))) &&
    !dialogs &&
    !bigPicture &&
    !idleSaver &&
    !page.error &&
    !page.retrying &&
    // A page asked for that has not come: the view still shows the one before.
    !page.wait &&
    !(storeBlocked && storeOpen) &&
    !(storeCopy && storeUnreached) &&
    !settings?.recoveryError
  // When the Store was last on screen: the screensaver's "New in the store" counts from it (bigpicture/SaverInfo.tsx).
  const lookingAtStore = storeOpen && storeVisible
  useEffect(() => {
    if (!lookingAtStore) return
    // Not while the window is minimized or in the tray, and kept up to date for when the app is closed from here.
    const looked = () => {
      if (!document.hidden) markStoreLooked()
    }
    looked()
    const timer = window.setInterval(looked, 60_000)
    return () => {
      window.clearInterval(timer)
      looked()
    }
  }, [lookingAtStore])
  // A guest has no kryo.to settings to show; the client's own are all there is.
  // With `anchor`, one setting in the section is scrolled to and lit
  // (lib/settings-links.ts); `at` makes asking for the same one again count.
  const [settingsReveal, setSettingsReveal] = useState<{ anchor: string; at: number } | null>(null)
  const openSettings = useCallback(
    (asked: SettingsSection = 'general', askedAnchor?: string) => {
      const { section, anchor } = settingsHome({ section: asked, anchor: askedAnchor })
      const web = guest && isWebSection(section)
      go({ kind: 'settings', section: web ? 'general' : section })
      setSettingsReveal(anchor && !web ? { anchor, at: Date.now() } : null)
    },
    [go, guest],
  )
  const signIn = useCallback(() => openWeb('/login?next=/'), [openWeb])
  // A download that needs an account (a guest's): Sign in opens, and the
  // download carries on by itself afterwards (src-tauri phone.rs).
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on('sign-in-for-download', () => signIn()).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [signIn])
  // Pages deep in the app ask for a Store page or a Settings section by event
  // (lib/window.ts), so the view switches instead of loading behind it.
  useEffect(() => {
    const store = (e: Event) => {
      const path = (e as CustomEvent<string>).detail
      if (typeof path === 'string' && path.startsWith('/')) openWeb(path)
    }
    const settingsSection = (e: Event) => {
      const target = parseSettingsAddress(String((e as CustomEvent<string>).detail ?? ''))
      if (target) openSettings(target.section, target.anchor)
    }
    const setup = () => setOverlay({ kind: 'setup' })
    const home = () => go({ kind: 'home' })
    const game = (e: Event) => {
      const { id, anchor } = (e as CustomEvent<{ id: string; anchor?: string }>).detail
      go({ kind: 'game', id })
      if (anchor) revealSetting(anchor)
    }
    const couch = () => setBigPicture(true)
    window.addEventListener(OPEN_BIG_PICTURE_EVENT, couch)
    window.addEventListener(OPEN_GAME_EVENT, game)
    window.addEventListener(OPEN_LIBRARY_EVENT, home)
    window.addEventListener(OPEN_STORE_EVENT, store)
    window.addEventListener(OPEN_SETTINGS_EVENT, settingsSection)
    window.addEventListener(OPEN_SETUP_EVENT, setup)
    return () => {
      window.removeEventListener(OPEN_STORE_EVENT, store)
      window.removeEventListener(OPEN_SETTINGS_EVENT, settingsSection)
      window.removeEventListener(OPEN_SETUP_EVENT, setup)
      window.removeEventListener(OPEN_LIBRARY_EVENT, home)
      window.removeEventListener(OPEN_GAME_EVENT, game)
      window.removeEventListener(OPEN_BIG_PICTURE_EVENT, couch)
    }
  }, [openWeb, openSettings, go])
  // Leaving Settings: the account may have changed its look or name there.
  const wasSettings = useRef(false)
  useEffect(() => {
    if (wasSettings.current && view.kind !== 'settings') void call('store_refresh_account').catch(() => {})
    wasSettings.current = view.kind === 'settings'
  }, [view.kind])
  // Before the page paints, so the Store is out of the way of the page that
  // is sliding in over it instead of showing through for a frame.
  useLayoutEffect(() => {
    void setStoreVisible(storeVisible)
  }, [storeVisible])

  // Back: who is signed in, what the account has waiting, every play session
  // kept for it and every download that stopped because the line went.
  const catchUp = useCallback(() => {
    void call('store_refresh_account').catch(() => {})
    void flushPlays()
    flushCarried()
    for (const d of dlRef.current) {
      if (d.status === 'failed' && /connection|network|dns|timed out|offline|resolve|reach|server error|\b50\d\b/i.test(d.error ?? '')) {
        void downloads.resume(d.id).catch(() => {})
      }
    }
  }, [])
  // Back online: the Store's page first (whatever the web view showed while
  // the line was down is an error page).
  const wasOnline = useRef(online)
  useEffect(() => {
    if (online && !wasOnline.current) {
      web.reload()
      catchUp()
    }
    wasOnline.current = online
  }, [online, web, catchUp])

  // Kryoto down with the Store open: its status page takes the Store's place,
  // and when it is back the Store returns to the page it was on, by itself.
  // Only kryo.to's pages: a site of someone else's has nothing to do with this.
  const parked = useRef<string | null>(null)
  const onKryoto = onKryotoPage(page.url, settings?.catalogEndpoint)
  // A page of kryo.to's own came into the Store: kryo.to answers again, the copy is done standing in.
  useEffect(() => {
    if (page.answered && onKryoto && !page.error) noteSiteAnswered()
  }, [page.answered, onKryoto, page.error])
  useEffect(() => {
    if (health.state !== 'down' || !health.statusUp || !storeOpen || parked.current || !onKryoto) return
    parked.current = page.url
    setHistory((h) => nav.replaceCurrent(h, { kind: 'web', url: health.statusUrl }))
  }, [health.state, health.statusUp, health.statusUrl, storeOpen, onKryoto, page.url])
  const wasOut = useRef(outage)
  useEffect(() => {
    const was = wasOut.current
    wasOut.current = outage
    if (outage || !was) return
    const back = parked.current
    parked.current = null
    if (back) {
      const status = health.statusUrl
      const shown = (v: View) => v.kind === 'web' && v.url.startsWith(status)
      setHistory((h) => ({ ...h, stack: h.stack.map((v) => (shown(v) ? { kind: 'web' as const, url: back } : v)) }))
      if (view.kind !== 'web') web.navigate(back)
    } else {
      web.reload()
    }
    owing.current = true
    // Only when an outage ends.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [outage])
  // Catching up goes through the Store's page, so it waits for kryo.to to be in it.
  const owing = useRef(false)
  useEffect(() => {
    if (!owing.current || outage || !onKryoto || page.loading) return
    owing.current = false
    catchUp()
  }, [outage, onKryoto, page.loading, catchUp])

  // A pressed button's work failed and nothing else caught it.
  useEffect(() => {
    const failed = (e: Event) => push({ title: t('shell.toast.didNotWork'), body: errorText((e as CustomEvent<unknown>).detail), gameId: null })
    window.addEventListener(ACTION_FAILED_EVENT, failed)
    return () => window.removeEventListener(ACTION_FAILED_EVENT, failed)
  }, [push, t])

  // A page that failed may be the first sign of something: look now.
  useEffect(() => {
    if (page.error) pokeHealth()
  }, [page.error])

  /** The Library's search, focused (Ctrl+F, and the K// menu). */
  const searchLibrary = useCallback(() => {
    if (view.kind !== 'home' && view.kind !== 'game' && view.kind !== 'catalog') go({ kind: 'home' })
    // After the Library has drawn its rail.
    setTimeout(() => {
      const field = document.getElementById('library-search') as HTMLInputElement | null
      field?.focus()
      field?.select()
    }, 30)
  }, [view.kind, go])

  // Ctrl+F searches your library, Ctrl+, opens Settings - the keys every
  // desktop app uses. Over the Store the page keeps its own Ctrl+F.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (companionRef.current) return
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return
      if (e.key === ',') {
        e.preventDefault()
        openSettings()
      } else if (e.key.toLowerCase() === 'f' && view.kind !== 'web') {
        e.preventDefault()
        searchLibrary()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [view.kind, go, openSettings, searchLibrary])

  // F11, like every other full-screen app.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'F11' || !isTauri()) return
      e.preventDefault()
      void toggleFullscreen()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  // A download of ours refused as made for another network (downloads.rs
  // `refused_ours`): the game's page, with its sheet open, so one press on
  // Download mints a fresh link and the download carries on.
  const openOursRef = useRef<(slug: string, release?: string | null, update?: boolean) => void>(() => {})
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<string>('store-download-page', (slug) => {
      if (/^[a-z0-9-]{1,160}$/i.test(slug)) openOursRef.current(slug, null, true)
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])

  // The pet put away from its own right-click menu (pet.rs): said here, with
  // Undo, and the notice opens the setting that brings it back.
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<{ pet: boolean }>('pet-settings', (p) => {
      if (p.pet) return
      push({
        title: t('shell.toast.petHidden'),
        body: t('shell.toast.petHiddenBody'),
        gameId: null,
        settings: { section: 'display', anchor: 'desktop-pet' },
        action: { label: t('common.undo'), run: () => settingsApi.get().then((s) => settingsApi.save({ ...s, pet: true })) },
      })
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [push, t])

  // The tray menu's shortcuts.
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<string | { action: string; gameId?: string }>('tray-go', (payload) => {
      const where = typeof payload === 'string' ? payload : payload.action
      if (where === 'game' && typeof payload !== 'string' && payload.gameId) go({ kind: 'game', id: payload.gameId })
      else if (where === 'store') openWeb('/')
      else if (where === 'library') go({ kind: 'home' })
      else if (where === 'downloads') go({ kind: 'downloads' })
      else if (where === 'settings') openSettings()
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [go, openWeb, openSettings])

  // A kryo.to game closing adds the session to the account's play time, and
  // one starting or closing tells kryo.to what is being played right now
  // (Settings > Windows can turn both off).
  const gamesRef = useRef(lib.games)
  gamesRef.current = lib.games
  const shareRef = useRef(true)
  // Play time and "playing now" belong to an account; a guest has none.
  shareRef.current = !guest && (settings?.sharePlaytime ?? true)
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<{ id: string; running: boolean; seconds: number | null }>('game-state', (e) => {
      if (!shareRef.current) return
      const slug = gamesRef.current.find((g) => g.id === e.id)?.slug
      if (!slug) return
      // "Playing right now" on kryo.to: on as it starts, off as it closes.
      void call('store_report_playing', { slug, playing: e.running }).catch((err) =>
        isExpectedReportError(err) ? undefined : logError('playing', err),
      )
      if (e.running || !e.seconds || e.seconds < 60) return
      const now = Math.floor(Date.now() / 1000)
      const key = `${e.id.slice(0, 40)}-${now}`.replace(/[^a-zA-Z0-9-]/g, '-')
      void reportPlay({ slug, startedAt: now - e.seconds, seconds: Math.min(e.seconds, 86_400), key })
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])

  // While a game runs, say so again every few minutes: kryo.to forgets a
  // game it has not heard about for ten, so a crash or a lost connection
  // never leaves somebody "playing" forever.
  const runningRef = useRef(lib.running)
  runningRef.current = lib.running
  useEffect(() => {
    const t = window.setInterval(() => {
      if (!shareRef.current) return
      for (const id of runningRef.current) {
        const slug = gamesRef.current.find((g) => g.id === id)?.slug
        if (slug) {
          void call('store_report_playing', { slug, playing: true }).catch((err) =>
            isExpectedReportError(err) ? undefined : logError('playing', err),
          )
        }
      }
      // Sessions that ended while kryo.to was not open go now.
      void flushPlays()
      flushCarried()
      // Hours this PC counted that never reached the account (playtime-sync.ts).
      void syncPlaytime(gamesRef.current, [...runningRef.current])
    }, 4 * 60_000)
    return () => window.clearInterval(t)
  }, [])

  // A game just linked to its kryo.to page (brought in with Bridge, or one
  // of the player's own that kryo.to now lists) sends the hours it had before,
  // once each. A game kryo.to does not list never sends anything.
  const carrying = useRef<Set<string>>(new Set())
  const flushCarried = useCallback(() => {
    if (!shareRef.current) return
    for (const g of gamesRef.current) {
      if (!g.slug || !g.carrySends?.length) continue
      for (const c of g.carrySends) {
        if (carrying.current.has(c.key)) continue
        carrying.current.add(c.key)
        // Marked sent when kryo.to answers; until then not sent again for a
        // minute, then tried again (a signed-out page, a busy server).
        void carry
          .send(g.id, g.slug, c.seconds, c.key)
          .catch((err) => (isExpectedReportError(err) ? undefined : logError('playtime', err)))
          .finally(() => window.setTimeout(() => carrying.current.delete(c.key), 60_000))
      }
    }
  }, [])
  useEffect(() => flushCarried(), [lib.games, flushCarried])

  // One of the player's own games is on kryo.to now (the same Steam game, or a
  // sure match): one small question each, yes to link it, no for good. A
  // question left unanswered comes back the next time Kryoto starts.
  const offered = useRef<Set<string>>(new Set())
  useEffect(() => {
    const ask = () =>
      void merges
        .offers()
        .then((list) => {
          for (const o of list.filter((o) => !offered.current.has(o.id)).slice(0, 3)) {
            offered.current.add(o.id)
            push({
              title: t('shell.toast.kryotoHas', { title: o.kryoTitle }),
              body: t('shell.toast.linkAsk', { title: o.title }),
              gameId: null,
              action: {
                label: t('shell.toast.yes'),
                run: () =>
                  merges
                    .answer(o.id, o.slug, true)
                    .then((g) => push({ title: t('shell.toast.linked', { title: g.title }), body: t('shell.toast.linkedBody'), gameId: g.id }))
                    .catch((err) => push({ title: t('shell.toast.linkFailed'), body: errorText(err), gameId: null })),
              },
              decline: { label: t('shell.toast.no'), run: () => merges.answer(o.id, o.slug, false) },
            })
          }
        })
        .catch((err) => logWarn('merge', errorText(err)))
    const first = window.setTimeout(ask, 20_000)
    const every = window.setInterval(ask, 6 * 3600_000)
    return () => {
      window.clearTimeout(first)
      window.clearInterval(every)
    }
  }, [push, t])

  // What the library reports as an error goes in the log too.
  useEffect(() => {
    // A launch failure names its catalog game (useLibrary.ts `reportSlug`).
    if (lib.error && !lib.errorQuiet) logError('library', lib.errorSlug ? `${lib.error} [game ${lib.errorSlug}]` : lib.error)
  }, [lib.error, lib.errorQuiet, lib.errorSlug])

  const gameById = (id: string) => lib.games.find((g) => g.id === id) ?? null

  // A game's own page says what went wrong with it. Anywhere else (Play on the
  // Library's home, another game's page, Big Picture) it is a notice that opens
  // that page, and an empty Library says it for itself.
  useEffect(() => {
    if (!lib.error || !lib.games.length) return
    if (!bigPicture && view.kind === 'game' && view.id === lib.errorGame) return
    const game = lib.errorGame ? gameById(lib.errorGame) : null
    push({ title: game?.title ?? t('shell.toast.didNotWork'), body: lib.error, gameId: game?.id ?? null })
    // Only when the error changes: moving around must not say it again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lib.error, lib.errorGame])

  // Which games have an update, and how far along it is (library/useAutoUpdates.ts):
  // one answer for every button, tile and menu, and the updates that start by themselves.
  const startAutoUpdate = useCallback((g: LibraryGame) => void downloads.update(g.id, true).catch(() => {}), [])
  const { updates, latest, noteLatest } = useGameUpdates({
    ready: !!settings,
    usual: !!settings?.autoUpdateGames,
    guest,
    online,
    games: lib.games,
    running: lib.running,
    downloads: dl,
    start: startAutoUpdate,
  })
  // The screensaver's "Updates ready" names the same games (bigpicture/SaverInfo.tsx).
  useEffect(() => noteUpdates([...updates.keys()]), [updates])
  /**
   * Our own copy of a game, through its Store page's download sheet. `update`
   * says the press was the app's own (Get the update, Reinstall, Switch): the
   * site then lets the sheet's Download start the file at once (the visit's
   * first press would otherwise have gone to the ad, and the update looked
   * like a button that did nothing).
   */
  const openOurs = useCallback(
    // A release on KDN needs no sheet: it goes straight into Downloads.
    (slug: string, release?: string | null, update = false) =>
      void call<boolean>('kdn_install', { slug, release: release ?? null }).catch(() => false).then((started) => started || openWeb(`/game/${slug}?download=1${update ? '&update=1' : ''}${release ? `&release=${encodeURIComponent(release)}` : ''}`)),
    [openWeb],
  )
  openOursRef.current = openOurs

  /* ── Playing ── */
  // "Restore your playtime?" before a game this PC undercounts (PlaytimePrompt.tsx).
  const playtimeGate = usePlaytimeGate({ signedIn: !guest, onChanged: lib.upsert })
  const gate = playtimeGate.gate
  const play = useCallback(
    (game: LibraryGame, forceAsk = false) => {
      const target = playTarget(game)
      if (forceAsk || target === 'ask') setOverlay({ kind: 'choose', id: game.id })
      else gate(game, () => void lib.play(game.id, target))
    },
    [lib, gate],
  )
  /** A game's main button: Play, or its update (Downloads, once it is on its way). */
  const playOrUpdate = useCallback(
    (game: LibraryGame) => {
      const u = updates.get(game.id)
      if (!u) play(game)
      else if (startsUpdate(u)) void downloads.update(game.id, false).catch((e) => lib.setError(errorText(e)))
      else go({ kind: 'downloads' })
    },
    [updates, play, lib, go],
  )
  const playEntry = useCallback((game: LibraryGame, entry: number | null) => gate(game, () => void lib.play(game.id, entry)), [lib, gate])

  // Play on a game's own kryo.to page (`store_play`), started the way the
  // Library's Play starts it. The page follows the library and what is
  // running, so it shows Play, Running or Download as they change.
  const playRef = useRef(play)
  playRef.current = play
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<string>('store-play', (id) => {
      const game = gamesRef.current.find((g) => g.id === id)
      if (game) playRef.current(game)
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
  // Only what the page shows: which kryo.to games are here, at which build,
  // and which are running (`lib.running` is a new set on every poll).
  const storeLibraryKey = [
    ...lib.games.filter((g) => g.slug).map((g) => `${g.slug}@${g.version ?? ''}`),
    ...[...lib.running].map((id) => `run:${id}`),
  ]
    .sort()
    .join('|')
  useEffect(() => {
    void call('store_library_changed').catch(() => {})
  }, [storeLibraryKey])

  // "Join" on a game invite in chat: start the game (into the host's Steam
  // lobby when the invite has one), ask Steam to join if it is already
  // running, or open its page to install it.
  const joinInvite = useCallback(
    (invite: { slug: string; steamLobby: string; hostSteamId: string }) => {
      const game = lib.games.find((g) => g.slug === invite.slug)
      if (!game) {
        openWeb(`/game/${encodeURIComponent(invite.slug)}`)
        return
      }
      go({ kind: 'game', id: game.id })
      if (lib.running.has(game.id)) {
        if (invite.steamLobby && invite.hostSteamId) {
          void call('steam_join_lobby', { lobby: invite.steamLobby, host: invite.hostSteamId }).catch((e: unknown) => push({ title: game.title, body: errorText(e), gameId: game.id }))
        }
        return
      }
      const target = playTarget(game)
      void lib.play(game.id, target === 'ask' ? null : target, invite.steamLobby || undefined)
    },
    [lib, go, openWeb],
  )
  const inviteGames = useMemo(
    () =>
      lib.games
        .filter((g): g is LibraryGame & { slug: string } => !!g.slug)
        .map((g) => ({ id: g.id, slug: g.slug, title: titleWithBranch(t, g.title, g.steamBranch), cover: g.cover, nsfw: g.nsfw, running: lib.running.has(g.id) })),
    [lib.games, lib.running],
  )

  // `kryoto://` links from kryo.to (src-tauri/src/links.rs): a game's page, or
  // starting it - through the same Play as the library, so a game with more
  // than one mode still asks which. Not installed: its page, to get it.
  // kryoto://chat/<username>: the Friends page opens that conversation.
  const [chatWith, setChatWith] = useState<{ username: string; at: number } | null>(null)
  const chatTo = useCallback(
    (username: string) => {
      setChatWith({ username, at: Date.now() })
      setKryotoChat(true)
      go({ kind: 'friends' })
    },
    [go],
  )
  // The chat, whichever one it is (Settings, General). A conversation with one
  // Kryoto account is only in Kryoto's own, so `chatTo` opens that one.
  const [kryotoChat, setKryotoChat] = useState(false)
  const hasChat = (account.friends && !guest) || fluxerChat
  const chatName = fluxerChat ? 'Fluxer' : t('shell.menu.friends')
  const openChat = useCallback(() => {
    setKryotoChat(false)
    go({ kind: 'friends' })
  }, [go])
  const showFluxer = fluxerChat && !kryotoChat
  const openFluxer = () => {
    if (fluxerChat) return openChat()
    siteStartAt(FLUXER_ID, FLUXER_URL)
    go({ kind: 'site', id: FLUXER_ID })
  }
  const openLink = useCallback(
    (link: { action: string; slug: string }) => {
      if (link.action === 'settings') {
        const target = parseSettingsAddress(link.slug)
        if (target) openSettings(target.section, target.anchor)
        return
      }
      if (link.action === 'chat') return chatTo(link.slug)
      // The game page's Preload (kryo.to components/game/preload-button.tsx):
      // started here, shown on Downloads (preload.rs).
      if (link.action === 'preload') {
        go({ kind: 'downloads' })
        void call('preload_start', { slug: link.slug }).catch((e: unknown) => lib.setError(errorText(e), true))
        return
      }
      // Another launcher's shortcut to a library game (Bridge). Never kryo.to:
      // it may be one of the player's own.
      if (link.action === 'library') {
        const own = lib.games.find((g) => g.id === link.slug)
        if (!own) return lib.setError(t('shell.gone'), true)
        go({ kind: 'game', id: own.id })
        if (!lib.running.has(own.id)) play(own)
        return
      }
      const game = lib.games.find((g) => g.slug === link.slug)
      if (link.action === 'play' && game) {
        go({ kind: 'game', id: game.id })
        if (!lib.running.has(game.id)) play(game)
      } else {
        openWeb(`/game/${encodeURIComponent(link.slug)}`)
      }
    },
    [lib.games, lib.running, go, play, openWeb, openSettings, chatTo, t],
  )
  const openLinkRef = useRef(openLink)
  openLinkRef.current = openLink
  // `/app/...` links in words staff wrote (a Preview round's What to test,
  // lib/app-links.ts): places only, never Play. A game goes to its page here
  // when it is installed, else to kryo.to's.
  const appPlaceRef = useRef<(link: AppLink) => void>(() => {})
  const openPlaceRef = useRef<(place: WhatsNewPlace) => void>(() => {})
  appPlaceRef.current = (link) => {
    if (link.action === 'settings' || link.action === 'chat') return openLink(link)
    if (link.action === 'game') {
      const own = lib.games.find((g) => g.slug === link.slug)
      return own ? go({ kind: 'game', id: own.id }) : openWeb(`/game/${encodeURIComponent(link.slug)}`)
    }
    // What's new's places (openPlace), then the few only a link names.
    if (link.slug === 'library' || link.slug === 'downloads' || link.slug === 'screenshots' || link.slug === 'bridge' || link.slug === 'store') return openPlaceRef.current({ kind: link.slug })
    if (link.slug === 'friends') return hasChat ? openChat() : undefined
    if (link.slug === 'setup') return setOverlay({ kind: 'setup' })
    if (link.slug === 'whats-new') return setOverlay({ kind: 'news' })
    setBigPicture(true)
  }
  useEffect(() => {
    const take = (e: Event) => appPlaceRef.current((e as CustomEvent<AppLink>).detail)
    window.addEventListener(OPEN_APP_LINK_EVENT, take)
    return () => window.removeEventListener(OPEN_APP_LINK_EVENT, take)
  }, [])
  // Links are held natively until taken (links.rs), so one that arrived before
  // sign-in, or started the app, is still there. Taken once the library has
  // loaded - "play" needs to know what is installed - and again on each
  // "deep-link" nudge.
  const libLoaded = useRef(false)
  libLoaded.current = lib.loaded
  const takeLink = useCallback(() => {
    if (!libLoaded.current) return
    void call<{ action: string; slug: string } | null>('take_pending_link')
      .then((link) => link && openLinkRef.current(link))
      .catch(() => {})
  }, [])
  useEffect(() => {
    if (lib.loaded) takeLink()
  }, [lib.loaded, takeLink])
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on('deep-link', () => takeLink()).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [takeLink])

  /** `onBar`: for the game page's Manage, whose bar has the folder and the Store page beside it. */
  const discord = useDiscord()
  const discordItem = (g: LibraryGame): MenuEntry[] => {
    const d = discord?.games.find((x) => x.id === g.id)
    if (!d || d.why === 'off') return []
    return [{ label: d.why ? t('game.menu.showOnDiscord') : t('game.menu.hideFromDiscord'), icon: <MessageCircle />, onSelect: () => void discordGames.set(g.id, !!d.why) }]
  }
  const makeShortcut = (g: LibraryGame) =>
    void library
      .shortcut(g.id)
      .then((place) =>
        push({
          title: place === 'menu' ? t('shell.toast.shortcutMenu') : t('shell.toast.shortcutDesktop'),
          body: t('shell.toast.shortcutBody', { title: g.title }),
          gameId: null,
        }),
      )
      .catch((e: unknown) => lib.setError(errorText(e)))
  /** Manage > Rename folder: only offered while the folder's name has a letter some games cannot start from. */
  const plainFolder = (g: LibraryGame) =>
    void library
      .plainFolder(g.id)
      .then((next) => {
        lib.upsert(next)
        push({ title: t('shell.toast.folderRenamed'), body: t('shell.toast.folderRenamedBody', { title: g.title, folder: folderName(next.installDir) }), gameId: null })
      })
      .catch((e: unknown) => lib.setError(errorText(e), false, g.id))
  /** Says what happened, with Undo: the game has just gone from where the player was looking. */
  const hideGames = (list: LibraryGame[], hidden: boolean, adult = false) => {
    // Only what this hid: an adult game hidden before stays hidden.
    const undo = () => library.setHidden(list.map((g) => g.id), !hidden).catch((e) => lib.setError(errorText(e)))
    void library
      .setHidden(list.map((g) => g.id), hidden, { adult })
      .then(() => {
        if (!hidden) return
        const body = adult
          ? guest ? t('shell.toast.hiddenAdultGuest') : t('shell.toast.hiddenAdult')
          : guest ? t('shell.toast.hiddenOneGuest') : t('shell.toast.hiddenOne')
        push({ title: adult ? t('shell.toast.adultHidden') : t('shell.toast.gameHidden', { title: list[0]?.title }), body, gameId: null, action: { label: t('common.undo'), run: undo } })
      })
      .catch((e) => lib.setError(errorText(e)))
  }
  const hideItems = (g: LibraryGame): MenuEntry[] => {
    const adult = lib.games.filter((x) => x.nsfw && !x.hidden)
    return [
      { label: g.hidden ? t('game.menu.show') : t('game.menu.hide'), icon: g.hidden ? <Eye /> : <EyeOff />, onSelect: () => hideGames([g], !g.hidden) },
      ...(g.nsfw && !g.hidden && adult.length > 1 ? [{ label: t('game.menu.hideAllAdult'), icon: <EyeOff />, hint: String(adult.length), onSelect: () => hideGames(adult, true, !guest) }] : []),
    ]
  }
  const manageMenu = (g: LibraryGame, onBar = false): MenuEntry[] => g.launcher ? [
    // Its files, settings and saves are that launcher's.
    ...(onBar ? [] : [{ label: t('game.menu.openFolder'), icon: <FolderOpen />, onSelect: () => void library.openFolder(g.installDir) }]),
    // Suggestion #130: the game's pictures (cover, banner, logo, icon) by name, in a folder of their own.
    ...(onBar ? [] : [{ label: t('game.menu.openImagesFolder'), icon: <Images />, onSelect: () => void call('game_images_folder', { id: g.id }).catch((e: unknown) => lib.setError(errorText(e))) }]),
    ...hideItems(g),
    { label: t('game.menu.removeFromLibrary'), icon: <Trash2 />, danger: true, onSelect: () => setOverlay({ kind: 'uninstall', id: g.id }) },
  ] : [
    { label: t('game.menu.emulatorFixes'), icon: <Wrench />, disabled: lib.running.has(g.id), onSelect: () => setOverlay({ kind: 'props', id: g.id, tab: 'repair' }) },
    ...(g.kdnManifest ? [{ label: t('kdn.verify.start'), icon: <ListChecks />, disabled: lib.running.has(g.id), onSelect: () => setOverlay({ kind: 'props', id: g.id, tab: 'files' }) }] : []),
    { label: t('game.menu.properties'), icon: <SettingsIcon />, onSelect: () => setOverlay({ kind: 'props', id: g.id }) },
    ...hideItems(g),
    ...discordItem(g),
    ...(g.slug ? [{ label: t('game.menu.builds'), icon: <Layers />, onSelect: () => setOverlay({ kind: 'props', id: g.id, tab: 'versions' }) }] : []),
    ...(padStore.on ? [{ label: t('game.menu.controller'), icon: <Gamepad2 />, onSelect: () => setOverlay({ kind: 'props', id: g.id, tab: 'controller' }) }] : []),
    ...(padStore.on && padSetups.includes(g.id) ? [{ label: t('game.menu.removeControllerSetup'), icon: <Gamepad2 />, onSelect: () => removePadSetup(g) }] : []),
    ...(onBar ? [] : [{ label: t('game.menu.openFolder'), icon: <FolderOpen />, onSelect: () => void library.openFolder(g.installDir) }]),
    // Suggestion #130: the game's pictures (cover, banner, logo, icon) by name, in a folder of their own.
    ...(onBar ? [] : [{ label: t('game.menu.openImagesFolder'), icon: <Images />, onSelect: () => void call('game_images_folder', { id: g.id }).catch((e: unknown) => lib.setError(errorText(e))) }]),
    ...(!plainPath(g.installDir) ? [{ label: t('game.menu.renameFolder'), hint: t('game.menu.renameFolderHint'), icon: <PenLine />, disabled: lib.running.has(g.id), onSelect: () => plainFolder(g) }] : []),
    ...(onBar ? [] : [{ label: t('game.menu.createShortcut'), icon: <Monitor />, onSelect: () => makeShortcut(g) }]),
    // Where Wine or Proton keeps this game's Windows: saves, settings, crash
    // dumps. Linux only; Windows runs the game itself.
    ...(!isWindowsHost()
      ? [
          {
            label: t('game.menu.openWinePrefix'),
            icon: <Wine />,
            onSelect: () =>
              void gameLogs
                .prefix(g.id)
                .then((dir) =>
                  dir
                    ? library.openFolder(dir)
                    : lib.setError(t('game.menu.noWinePrefix'), true),
                )
                .catch((e) => lib.setError(errorText(e))),
          },
        ]
      : []),
    // One log per Play press, with everything the game (and Wine) printed
    // when it crashed: here, not three clicks down in Properties.
    { label: t('game.menu.logs'), icon: <ScrollText />, onSelect: () => setOverlay({ kind: 'props', id: g.id, tab: 'logs' }) },
    ...(g.slug && !onBar ? [{ label: t('game.menu.storePage'), icon: <Globe />, onSelect: () => openWeb(`/game/${g.slug}`) }] : []),
    // kryo.to's help with the game filled in (lib/game-help.ts).
    ...(g.slug ? [{ label: t(PROBLEM_LABEL), icon: <CircleHelp />, onSelect: () => openWeb(problemPath(g.slug!)) }] : []),
    // A game of the player's own (or from Hydra) that kryo.to does not list: only sent when they press this.
    ...(!g.slug ? [{ label: t('game.menu.requestGame'), icon: <MessageSquarePlus />, onSelect: () => openWeb(requestPath(g.title)) }] : []),
    { separator: true },
    { label: t('game.menu.uninstall'), icon: <Trash2 />, danger: true, onSelect: () => setOverlay({ kind: 'uninstall', id: g.id }) },
  ]
  const gameMenu = (g: LibraryGame): MenuEntry[] => [
    // A beta branch or a second copy says which one this menu is for.
    ...(branchLabel(g.steamBranch, g.title) || copyLabel(g, lib.games)
      ? [{ heading: [branchLabel(g.steamBranch, g.title) ? titleWithBranch(t, g.title, g.steamBranch) : g.title, copyLabel(g, lib.games)].filter(Boolean).join(' · ') } as MenuEntry]
      : []),
    lib.running.has(g.id)
      ? { label: t('game.menu.stop'), icon: <Square />, onSelect: () => void lib.stop(g.id) }
      : { label: updates.has(g.id) ? t('updates.playWithout') : t('game.menu.play'), icon: <Play />, onSelect: () => play(g) },
    // Suggestion #134: like Steam's, from the game you are in (or any game kryo.to lists).
    ...(g.slug && account.friends && !guest ? [{ label: t('game.menu.inviteToPlay'), icon: <MessageCircle />, onSelect: () => setOverlay({ kind: 'invite', id: g.id }) }] : []),
    ...(g.entries.length > 1 && !lib.running.has(g.id)
      ? [
          { heading: t('game.menu.playAs') } as MenuEntry,
          ...g.entries.map((e, i) => ({
            label: entryIsVr(e) ? t('game.menu.entryVr', { name: entryLabel(e) }) : entryLabel(e),
            onSelect: () => playEntry(g, i),
          })),
        ]
      : []),
    ...(updates.has(g.id)
      ? [{ label: startsUpdate(updates.get(g.id)!) && updates.get(g.id)!.version ? t('game.menu.updateTo', { version: updates.get(g.id)!.version! }) : updateButton(t, updates.get(g.id)!), icon: <DownloadIcon />, onSelect: () => playOrUpdate(g) }]
      : []),
    { separator: true },
    ...(g.slug && !guest ? shelfMenu(g.slug) : []),
    ...manageMenu(g),
  ]
  // Taking a game off your kryo.to list says so, with Undo: the menu that did
  // it has closed, and the list is the only record of what it was saved as.
  const removeSaved = (slug: string, game?: Pick<LibraryGame, 'title' | 'cover'>) => {
    const entry = saved.find((e) => e.slug === slug)
    if (!entry) return
    const art = { title: game?.title || entry.title, cover: game?.cover ?? entry.cover }
    void setSavedStatus(slug, null)
      .then(() =>
        push({
          title: t('shell.toast.removed', { title: art.title }),
          body: t('shell.toast.unsavedBody', { status: t(STATUS_LABEL[entry.status]) }),
          gameId: null,
          action: { label: t('common.undo'), run: () => setSavedStatus(slug, entry.status, art).catch((e) => lib.setError(errorText(e))) },
        }),
      )
      .catch((e) => lib.setError(errorText(e)))
  }
  // A collection's games come back in lowercase (collections.rs `clean`); a
  // Library game's slug is as its release file wrote it.
  const inList = (c: (typeof ownLists)[number], slug: string) => c.games.some((x) => x.slug === slug.toLowerCase())
  // One Track row in the right-click menu; it opens the statuses in its place.
  const shelfMenu = (slug: string): MenuEntry[] => {
    const now = saved.find(e => e.slug === slug)?.status
    return [
      { label: t('game.menu.addToLibrary'), icon: <Bookmark />, hint: now ? t(STATUS_LABEL[now]) : undefined, onSelect: () => setCtx(ctx && { ...ctx, track: true }) },
      // Steam-style categories are kryo.to collections; they show as groups in the Library (suggestion #71).
      { label: t('game.menu.addToCollection'), icon: <FolderPlus />, hint: ownLists.filter((c) => inList(c, slug)).length ? String(ownLists.filter((c) => inList(c, slug)).length) : undefined, onSelect: () => setCtx(ctx && { ...ctx, collect: true }) },
      { separator: true },
    ]
  }
  const trackMenu = (slug: string, game?: Pick<LibraryGame, 'title' | 'cover'>): MenuEntry[] => [
    { heading: t('shell.menu.libraryOnSite') },
    ...STATUSES.map(status => ({
      label: t(STATUS_LABEL[status]),
      checked: saved.some(e => e.slug === slug && e.status === status),
      onSelect: () => void setSavedStatus(slug, status, game).catch(e => lib.setError(errorText(e))),
    })),
    ...(saved.some(e => e.slug === slug) ? [{ separator: true } as MenuEntry, { label: t('game.menu.removeFromSaved'), onSelect: () => removeSaved(slug, game) }] : []),
  ]
  const collectMenu = (slug: string): MenuEntry[] => [
    { heading: t('game.menu.yourCollections') },
    ...ownLists.map((c) => {
      const has = inList(c, slug)
      return { label: c.name, checked: has, onSelect: () => void collectionsApi.setItem(c.id, slug, !has).catch((e) => lib.setError(errorText(e))) }
    }),
    ...(ownLists.length ? [{ separator: true } as MenuEntry] : []),
    { label: t('game.menu.newCollection'), icon: <FolderPlus />, onSelect: () => openWeb('/library?tab=collections&new=1') },
  ]
  const contextItems = (): MenuEntry[] => {
    if (!ctx) return []
    if (ctx.collect) {
      const slug = 'game' in ctx ? ctx.game.slug : 'saved' in ctx ? ctx.saved.slug : null
      if (slug) return collectMenu(slug)
    }
    if (ctx.track) {
      const slug = 'game' in ctx ? ctx.game.slug : 'saved' in ctx ? ctx.saved.slug : null
      if (slug) return trackMenu(slug, 'game' in ctx ? ctx.game : 'saved' in ctx ? ctx.saved : undefined)
    }
    if ('game' in ctx) {
      // Hiding a game is done where it stands; everything else opens something behind Big Picture.
      const stays = new Set(hideItems(ctx.game).map(entry => ('label' in entry ? entry.label : '')))
      return gameMenu(ctx.game).map(entry => 'onSelect' in entry && bigPicture && !stays.has(entry.label) ? { ...entry, onSelect: () => { setBigPicture(false); entry.onSelect() } } : entry)
    }
    if ('saved' in ctx) {
      const g = ctx.saved
      return [
        { label: t('game.menu.install'), icon: <DownloadIcon />, onSelect: () => openOurs(g.slug) },
        { label: t('game.menu.details'), onSelect: () => go({ kind: 'catalog', slug: g.slug }) },
        { label: t('game.menu.storePage'), icon: <Globe />, onSelect: () => openWeb(`/game/${g.slug}`) },
        hiddenSlugs.includes(g.slug)
          ? { label: t('game.menu.show'), icon: <Eye />, onSelect: () => void library.setHidden([], false, { slugs: [g.slug] }).catch(e => lib.setError(errorText(e))) }
          : { label: t('game.menu.hide'), icon: <EyeOff />, onSelect: () => void library.setHidden([], true, { slugs: [g.slug] }).catch(e => lib.setError(errorText(e))) },
        { separator: true },
        ...(!guest ? shelfMenu(g.slug) : []),
      ]
    }
    const d = ctx.download
    return [
      { label: d.status === 'paused' ? t('shell.download.resume') : t('shell.download.pause'), onSelect: () => void (d.status === 'paused' ? downloads.resume(d.id) : downloads.pause(d.id)).catch(e => lib.setError(errorText(e))) },
      { label: t('shell.download.view'), onSelect: () => go({ kind: 'downloads' }) },
      ...(d.slug ? [{ label: t('game.menu.storePage'), onSelect: () => openWeb(`/game/${d.slug}`) }] : []),
    ]
  }

  const username = encodeURIComponent(account.username)
  // Back to the Store from the Library (or anywhere else in the client)
  // resumes the page it was on, as it was left. Only a press while already
  // looking at the Store, or with the view on another section's page (a
  // profile, the blog), goes to its home.
  const openStore = () =>
    openWeb(view.kind !== 'web' && tabForUrl(page.url, settings?.catalogEndpoint) === 'store' ? undefined : '/')
  const webUrl = view.kind === 'web' ? view.url : page.url

  // Every game on this PC, then the account's kryo.to library; not the hidden ones.
  const searchGames: SearchGame[] = useMemo(() => {
    const here = new Set(lib.games.map((g) => g.slug ?? g.id))
    return [
      ...shownGames.map((g) => ({ id: g.id, title: g.title, cover: g.cover ?? null, nsfw: g.nsfw, onOpen: () => go({ kind: 'game' as const, id: g.id }) })),
      ...saved
        .filter((e) => !here.has(e.slug) && !hiddenSlugs.includes(e.slug))
        .map((e) => ({ id: `saved:${e.slug}`, savedSlug: e.slug, title: e.title, cover: e.cover ?? null, onOpen: () => go({ kind: 'catalog' as const, slug: e.slug }) })),
    ]
  }, [lib.games, shownGames, hiddenSlugs, saved, go])

  // Every Settings page and every setting on it (settings/settings-index.ts);
  // `keywords` are the other words people use for them ("theme", "saves").
  // Picking a setting opens its page and lights the row it lives in.
  const searchActions: SearchAction[] = useMemo(
    () => [
      { id: 'settings:general', group: 'Settings', label: t('shell.settings.general'), hint: t('shell.search.section'), keywords: 'start page startup tray browser play time setup', onSelect: () => openSettings('general') },
      { id: 'settings:display', group: 'Settings', label: t('shell.settings.display'), hint: t('shell.search.section'), keywords: 'theme pet mascot sounds volume motion animations text size graphics', onSelect: () => openSettings('display') },
      { id: 'settings:downloads', group: 'Settings', label: t('shell.settings.downloads'), hint: t('shell.search.section'), keywords: 'speed limit bandwidth folder install queue location', onSelect: () => openSettings('downloads') },
      { id: 'settings:storage', group: 'Settings', label: t('shell.settings.storage'), hint: t('shell.search.section'), keywords: 'disk space leftovers cache clean uninstall', onSelect: () => openSettings('storage') },
      { id: 'settings:cloud', group: 'Settings', label: t('shell.settings.cloud'), hint: t('shell.search.section'), keywords: 'save saves achievements backup sync', onSelect: () => openSettings('cloud') },
      { id: 'settings:devices', group: 'Settings', label: t('shell.settings.devices'), hint: t('shell.search.section'), keywords: 'phone controller qr pad mobile link', onSelect: () => openSettings('devices') },
      { id: 'settings:logs', group: 'Settings', label: t('shell.settings.troubleshooting'), hint: t('shell.search.section'), keywords: 'log logs errors debug report crash', onSelect: () => openSettings('logs') },
      ...(isWindowsHost()
        ? [{ id: 'settings:runtimes', group: 'Settings', label: t('shell.settings.runningGames'), hint: t('shell.search.section'), keywords: 'wine proton runtime prefix dll compatibility', onSelect: () => openSettings('runtimes') }]
        : [{ id: 'settings:compat', group: 'Settings', label: t('shell.settings.runningGames'), hint: t('shell.search.section'), keywords: 'wine proton runtime prefix dll compatibility', onSelect: () => openSettings('compat') }]),
      ...(account.chat && !guest
        ? [{ id: 'settings:chat', group: 'Settings', label: t('shell.settings.chat'), hint: t('shell.search.section'), keywords: 'friends voice mic call messages', onSelect: () => openSettings('chat') }]
        : []),
      // A guest has no kryo.to settings, and chat is behind its flag.
      ...SETTING_INDEX.filter((e) => (e.section !== 'chat' || (account.chat && !guest)) && !(guest && isWebSection(e.section))).map<SearchAction>((e) => {
        const anchor = e.anchor ?? anchorOf(e.label)
        return {
          id: `setting:${e.section}:${anchor}`,
          group: 'Settings',
          label: e.key ? t(e.key) : e.label,
          hint: settingPage(t, e.section),
          // The English name finds it in every language.
          keywords: `${e.label} ${e.keywords ?? ''}`,
          onSelect: () => openSettings(e.section, anchor),
        }
      }),
      // Places: the client's own pages, then kryo.to's, then the dialogs.
      { id: 'page:apply', group: 'Pages', label: t('shell.menu.apply'), keywords: 'job staff moderator testers application', onSelect: () => openWeb('/apply') },
      { id: 'page:store', group: 'Pages', label: t('shell.menu.storeHome'), keywords: 'front page discover', onSelect: () => openWeb('/') },
      { id: 'page:browse', group: 'Pages', label: t('shell.menu.browseCatalogue'), keywords: 'store search games', onSelect: () => openWeb('/browse') },
      { id: 'page:requests', group: 'Pages', label: t('shell.menu.requestGame'), keywords: 'game requests ask for a game', onSelect: () => openWeb('/requests') },
      { id: 'page:library', group: 'Pages', label: t('shell.tab.library'), keywords: 'your library games installed home', onSelect: () => go({ kind: 'home' }) },
      { id: 'page:downloads', group: 'Pages', label: t('shell.menu.downloads'), keywords: 'queue progress', onSelect: () => go({ kind: 'downloads' }) },
      { id: 'page:screenshots', group: 'Pages', label: t('shell.menu.screenshots'), keywords: 'pictures captures gallery', onSelect: () => go({ kind: 'screenshots' }) },
      ...(hasChat
        ? [{ id: 'page:friends', group: 'Pages', label: chatName, keywords: 'chat messages dm social friends', onSelect: openChat }]
        : []),
      { id: 'page:blog', group: 'Pages', label: t('shell.menu.blog'), keywords: 'news posts', onSelect: () => openWeb('/blog') },
      { id: 'page:collections', group: 'Pages', label: t('shell.menu.collections'), keywords: 'lists curated', onSelect: () => openWeb('/collections/discover') },
      { id: 'page:playtest', group: 'Pages', label: t('shell.menu.gameTesters'), keywords: 'playtest testers builds', onSelect: () => openWeb('/testers') },
      { id: 'page:stats', group: 'Pages', label: t('shell.menu.statistics'), keywords: 'top games charts', onSelect: () => openWeb('/community?tab=stats') },
      { id: 'page:art', group: 'Pages', label: t('shell.menu.art'), keywords: 'fan art drawings gallery', onSelect: () => openWeb('/art') },
      { id: 'page:contribute', group: 'Pages', label: t('shell.menu.contribute'), keywords: 'help out volunteer upload', onSelect: () => openWeb('/contribute') },
      { id: 'page:support', group: 'Pages', label: t('shell.menu.support'), keywords: 'help contact', onSelect: () => openWeb('/support') },
      { id: 'page:perks', group: 'Pages', label: t('shell.menu.perks'), keywords: 'coins wallet shop', onSelect: () => openWeb('/perks') },
      { id: 'page:add', group: 'Pages', label: t('shell.menu.addGame'), keywords: 'import exe link install', onSelect: () => setOverlay({ kind: 'add', slug: null }) },
      { id: 'page:bridge', group: 'Pages', label: t('shell.menu.bridge'), keywords: 'bring games from another launcher steam epic gog hydra import', onSelect: () => setOverlay({ kind: 'bridge' }) },
      { id: 'page:news', group: 'Pages', label: t('shell.menu.whatsNew'), keywords: 'changelog update version', onSelect: () => setOverlay({ kind: 'news' }) },
      { id: 'page:adblock', group: 'Pages', label: t('shell.menu.adBlocker'), keywords: 'ads shield', onSelect: () => setOverlay({ kind: 'adblock' }) },
      { id: 'page:about', group: 'Pages', label: t('shell.menu.about'), keywords: 'version credits', onSelect: () => setOverlay({ kind: 'about' }) },
    ],
    [t, account.chat, account.friends, guest, openSettings, openWeb, go],
  )

  const tabs: NavTabSpec[] = [
    {
      id: 'store',
      label: t('shell.tab.store'),
      onOpen: openStore,
      items: [
        { label: t('shell.menu.home'), icon: <House />, onSelect: () => openWeb('/') },
        { label: t('shell.menu.browse'), icon: <LayoutGrid />, onSelect: () => openWeb('/browse') },
        { label: t('shell.menu.requestGame'), icon: <MessageSquarePlus />, onSelect: () => openWeb('/requests') },
      ],
    },
    {
      id: 'library',
      label: t('shell.tab.library'),
      onOpen: () => go({ kind: 'home' }),
      items: [
        { label: t('shell.menu.home'), icon: <House />, onSelect: () => go({ kind: 'home' }) },
        { label: t('shell.menu.downloads'), icon: <DownloadIcon />, onSelect: () => go({ kind: 'downloads' }) },
        { label: t('shell.menu.screenshots'), icon: <Images />, onSelect: () => go({ kind: 'screenshots' }) },
        { label: t('shell.menu.bridge'), icon: <FolderInput />, onSelect: () => setOverlay({ kind: 'bridge' }) },
      ],
    },
    {
      id: 'community',
      label: t('shell.tab.community'),
      onOpen: () => openWeb('/community'),
      items: [
        ...(hasChat ? [{ label: chatName, icon: <MessageCircle />, onSelect: openChat }, { separator: true as const }] : []),
        { label: t('shell.menu.statistics'), icon: <ChartColumn />, onSelect: () => openWeb('/community?tab=stats') },
        { label: t('shell.menu.blog'), icon: <Newspaper />, onSelect: () => openWeb('/blog') },
        { label: t('shell.menu.collections'), icon: <Layers />, onSelect: () => openWeb('/collections/discover') },
        { label: t('shell.menu.gameTesters'), icon: <FlaskConical />, onSelect: () => openWeb('/testers') },
        { label: t('shell.menu.art'), icon: <Palette />, onSelect: () => openWeb('/art') },
        { label: t('shell.menu.contribute'), icon: <HeartHandshake />, onSelect: () => openWeb('/contribute') },
        { label: t('shell.sites.title'), icon: <Pin />, onSelect: () => go({ kind: 'site', id: '' }) },
        { separator: true },
        // Kryoto's community, inside Kryoto: its invite, for somebody new to it.
        { label: 'Fluxer', icon: <MessagesSquare />, onSelect: openFluxer },
        { label: 'Reddit', icon: <ArrowUpRight />, onSelect: () => void openExternal(REDDIT_URL) },
        { label: 'YouTube', icon: <ArrowUpRight />, onSelect: () => void openExternal(YOUTUBE_URL) },
      ],
    },
    guest
      ? { id: 'profile', label: t('shell.tab.signIn'), onOpen: signIn, items: [] }
      : {
          id: 'profile',
          label: account.displayName || account.username,
          onOpen: () => openWeb(`/user/${username}`),
          items: [
            { label: t('shell.menu.profile'), icon: <User />, onSelect: () => openWeb(`/user/${username}`) },
            { label: t('shell.menu.libraryOnSite'), icon: <Bookmark />, onSelect: () => openWeb('/library') },
            { label: t('shell.menu.myCollections'), icon: <FolderHeart />, onSelect: () => openWeb('/library?tab=collections') },
            ...(hasChat ? [{ label: chatName, icon: <MessageCircle />, onSelect: openChat }] : []),
            { label: t('shell.menu.notifications'), icon: <BellIcon />, onSelect: () => openWeb('/notifications') },
          ],
        },
  ]
  const currentTab: TopTab =
    view.kind === 'web'
      ? tabForUrl(webUrl, settings?.catalogEndpoint)
      : view.kind === 'friends' || view.kind === 'settings'
        ? 'profile'
        : view.kind === 'site'
          ? 'community'
          : 'library'

  // A pinned site: kryo.to's own chat is the app's own chat when the account
  // has it (no second chat device in a browser profile).
  const openSite = useCallback(
    (id: string) => {
      const site = siteById(id)
      if (site && isKryotoChat(site.url) && account.chat && !guest && !fluxerChat) return openChat()
      if (site && isFluxer(site.url) && fluxerChat) return openChat()
      go({ kind: 'site', id })
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [account.chat, guest, fluxerChat],
  )
  // The mini player's Open in Kryoto: a pinned YouTube or Twitch goes to the video.
  useEffect(() => {
    let gone = false
    let stopPage: (() => void) | undefined
    void on<string>('player-show-page', (url) => {
      const host = (u: string) => { try { return new URL(u).hostname.replace(/^(www|m)\./, '') } catch { return '' } }
      const pinned = sites.pinned.find((s) => isMedia(s.url) && host(s.url) === host(url))
      if (!pinned) return void siteOpenOutside(url).catch(() => {})
      siteStartAt(pinned.id, url)
      go({ kind: 'site', id: pinned.id })
    }).then((fn) => (gone ? fn() : (stopPage = fn)))
    return () => {
      gone = true
      stopPage?.()
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sites.pinned])

  // Controllers (kryo.to feature flag `controller`): read while the account
  // has it, move around the client with one, and open Settings > Devices
  // from a new pad's notification.
  useControllerFeature(!!account.controller && !guest)
  const padStore = usePadStore()
  // Which games have a controller setup, asked as a right-click menu opens.
  const [padSetups, setPadSetups] = useState<string[]>([])
  const menuOpen = !!ctx
  useEffect(() => {
    if (menuOpen && padStore.on) void padGames.configured().then(setPadSetups).catch(() => {})
  }, [menuOpen, padStore.on])
  // Says so with Undo: the menu has closed, and this is the only record of the setup.
  const removePadSetup = (g: LibraryGame) => {
    void padGames
      .get(g.id)
      .then(({ profile }) =>
        padGames.set(g.id, null).then(() =>
          push({
            title: t('shell.toast.padRemoved'),
            body: t('shell.toast.padRemovedBody', { title: g.title }),
            gameId: null,
            action: { label: t('common.undo'), run: () => padGames.set(g.id, profile).catch((e) => lib.setError(errorText(e))) },
          }),
        ),
      )
      .catch((e: unknown) => lib.setError(errorText(e)))
  }
  const announcedPads = useRef(new Set<number>())
  useEffect(() => {
    if (!padStore.on) { announcedPads.current.clear(); return }
    if (!padStore.config) return
    if (padStore.config.notify) for (const pad of padStore.pads) {
      if (!announcedPads.current.has(pad.id)) push({
        title: t('shell.toast.padConnected', { name: pad.name }),
        body: pad.mapped ? t('shell.toast.padReady') : t('shell.toast.padSetUp'),
        gameId: null,
        controllerGuid: pad.guid,
      })
    }
    announcedPads.current = new Set(padStore.pads.map(p => p.id))
  }, [padStore.on, padStore.pads, padStore.config, push, t])
  const firstPad = padStore.pads[0] ?? null
  usePadNavigation({
    enabled: padStore.on && !!padStore.config?.navigate,
    haptics: !!padStore.config?.haptics,
    paused: companion || (view.kind === 'settings' && view.section === 'devices'),
    family: familyOf(firstPad, firstPad ? padStore.config?.pads[firstPad.guid] : null),
    onBack: back,
    // Only in: Big Picture is left from its own menu (lib/pad-nav.ts).
    onGuide: () => setBigPicture(true),
    forward: storeVisible && !bigPicture,
    onTab: (step) => {
      const i = tabs.findIndex((t) => t.id === currentTab)
      tabs[(i + step + tabs.length) % tabs.length]?.onOpen()
    },
  })
  useEffect(() => {
    if (!account.controller) return
    let stop: (() => void) | undefined
    let cancelled = false
    void on<string>('pad-configure', (guid) => {
      requestPad(guid)
      openSettings('controller')
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [account.controller, openSettings])

  const newSettings = useNewSettings(guest)
  // The window's one row folds on a narrow window; what left it is here instead.
  // The search grows into the row, so an open one is as good a reason to fold
  // as a long name: the tabs give room instead of running under the address.
  const { row, fold } = useRowFold(
    [account.displayName, account.username, account.kryos, news?.version, online, searchOpen, view.kind === 'web' ? view.url : ''].join('|'),
    rowFoldRev,
  )
  const folded: MenuEntry[] = [
    ...(fold >= FOLD.fullscreen ? [{ label: t('shell.fullScreen'), hint: 'F11', onSelect: () => void toggleFullscreen() }] : []),
    // The address went too: what its row did is here.
    ...(fold >= FOLD.site
      ? [
          { label: t('shell.webView.reload'), icon: <RotateCw />, onSelect: () => web.reload() },
          { label: settings?.blockAds ?? true ? t('shell.webView.adblockOn') : t('shell.webView.adblockOff'), icon: <ShieldBan />, onSelect: () => setOverlay({ kind: 'adblock' }) },
        ]
      : []),
  ]
  const foldedProfile: MenuEntry[] =
    fold >= FOLD.profile
      ? [
          { label: t('shell.menu.libraryOnSite'), icon: <Bookmark />, onSelect: () => openWeb('/library') },
          { label: t('shell.menu.myCollections'), icon: <FolderHeart />, onSelect: () => openWeb('/library?tab=collections') },
          ...(hasChat ? [{ label: chatName, icon: <MessageCircle />, onSelect: openChat }] : []),
          { label: t('shell.menu.notifications'), icon: <BellIcon />, onSelect: () => openWeb('/notifications') },
        ]
      : []
  // There is no menu bar (owner, 2026-11-06): its pages are the tabs' own
  // (Store, Library with Downloads and Bridge, Community with Fluxer, Reddit
  // and YouTube), the Library's bottom bar adds a game or installs one from a
  // file, and the rest, help, is here. What's new and Exit are the K// menu's
  // alone (suggestion #123: the two menus listed the same things).
  const common: MenuEntry[] = [
    ...(isWindowsHost() ? [{ label: 'Kryoto Overlay', icon: <Layers />, hint: 'Ctrl+Shift+Tab', onSelect: () => companionToggle() }] : []),
    ...(account.controller ? [{ label: t('shell.menu.bigPicture'), icon: <Gamepad2 />, onSelect: () => setBigPicture(true) }] : []),
    { separator: true },
    { label: t('shell.menu.support'), icon: <LifeBuoy />, onSelect: () => openWeb('/support') },
    { label: t('shell.menu.about'), icon: <Info />, onSelect: () => setOverlay({ kind: 'about' }) },
  ]
  // Settings always opens on General, from here, Ctrl+, the tray or a link;
  // a section with something new carries its own dot in the rail.
  const accountMenu: MenuEntry[] = guest
    ? [
        { label: t('shell.menu.signInSite'), icon: <User />, onSelect: signIn },
        { label: t('shell.menu.settings'), icon: <SettingsIcon />, hint: 'Ctrl ,', onSelect: () => openSettings() },
        ...folded,
        ...common,
      ]
    : [
        { label: t('shell.menu.viewProfile'), icon: <User />, onSelect: () => openWeb(`/user/${username}`) },
        ...foldedProfile,
        { label: t('shell.menu.perks'), icon: <Sparkles />, hint: fold >= FOLD.kryos && typeof account.kryos === 'number' ? compactKryos(account.kryos) : undefined, onSelect: () => openWeb('/perks') },
        { label: t('shell.menu.saves'), icon: <Cloud />, onSelect: () => openSettings('cloud') },
        { label: t('shell.menu.settings'), icon: <SettingsIcon />, hint: newSettings.length ? t('shell.menu.new') : 'Ctrl ,', onSelect: () => openSettings() },
        ...folded,
        ...common,
        { separator: true },
        { label: t('shell.menu.signOut'), icon: <LogOut />, onSelect: leaveAccount },
      ]

  // The K// mark's quick menu (owner, 2026-12-04): the few things wanted
  // fast. Each one also lives where it always has (tabs, account menu,
  // Library), except What's new and Exit, which are only here (#123).
  const recent = [...shownGames]
    .filter((g) => g.lastPlayed)
    .sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0))
    .slice(0, 3)
  const markMenu: MenuEntry[] = [
    { label: t('shell.menu.storeHome'), icon: <House />, onSelect: () => openWeb('/') },
    { label: t('shell.menu.searchGames'), icon: <SearchIcon />, hint: 'Ctrl F', onSelect: searchLibrary },
    { label: t('shell.menu.downloads'), icon: <DownloadIcon />, onSelect: () => go({ kind: 'downloads' }) },
    { label: t('shell.menu.addGame'), icon: <Plus />, onSelect: () => setOverlay({ kind: 'add', slug: null }) },
    ...(recent.length
      ? [
          { separator: true as const },
          ...recent.map((g) => ({
            label: g.title,
            icon: <Play />,
            hint: lib.running.has(g.id) ? t('shell.menu.running') : undefined,
            disabled: lib.running.has(g.id),
            onSelect: () => play(g),
          })),
        ]
      : []),
    { separator: true },
    { label: t('shell.menu.settings'), icon: <SettingsIcon />, hint: 'Ctrl ,', onSelect: () => openSettings() },
    { label: t('shell.menu.whatsNew'), icon: <Sparkles />, onSelect: () => setOverlay({ kind: 'news' }) },
    ...(IS_PREVIEW_BUILD ? [{ label: t('shell.menu.aboutPreview'), icon: <FlaskConical />, onSelect: () => setOverlay({ kind: 'preview' }) }] : []),
    { label: t('shell.menu.exit'), icon: <Power />, onSelect: () => void exitApp() },
  ]

  /** A row of What's new, pressed: the place it names. */
  const openPlace = (place: WhatsNewPlace) => {
    if (place.kind === 'settings') openSettings(place.section, place.anchor)
    else if (place.kind === 'bridge') setOverlay({ kind: 'bridge' })
    else if (place.kind === 'library') go({ kind: 'home' })
    else if (place.kind === 'downloads') go({ kind: 'downloads' })
    else if (place.kind === 'screenshots') go({ kind: 'screenshots' })
    else openWeb('/')
  }
  openPlaceRef.current = openPlace

  /**
   * A game's archive the player already downloaded (a browser download from
   * kryo.to, a mirror): the file picker, then the same dialog a drop opens.
   * `slug` when it is asked for from that game's own page or row.
   */
  const installFromFile = (slug: string | null) => {
    void pickArchive()
      .then((path) => path && setOverlay({ kind: 'file', path, slug }))
      .catch((e: unknown) => push({ title: t('shell.toast.pickerFailed'), body: errorText(e), gameId: null }))
  }

  /* ── Store helpers ── */
  const pageSlug = view.kind === 'web' ? slugOnPage(webUrl, settings?.catalogEndpoint) : null
  const pageGame = pageSlug ? (lib.games.find((g) => g.slug === pageSlug) ?? null) : null
  const addFromPage = pageSlug
    ? () => (pageGame ? go({ kind: 'game', id: pageGame.id }) : setOverlay({ kind: 'add', slug: pageSlug }))
    : null
  // The address lives in the row on every page. Off the Store it is the page
  // the Store would open, and an address typed there goes to it.
  const onStorePage = view.kind === 'web' || (view.kind === 'settings' && isWebSection(view.section))

  // Downloads that start while the client is open (not the resumable leftovers
  // it starts with) are news.
  const known = useRef<Set<string> | null>(null)
  useEffect(() => {
    if (known.current === null) {
      if (dl.length) known.current = new Set(dl.map((d) => d.id))
      else window.setTimeout(() => (known.current ??= new Set()), 1500)
      return
    }
    for (const d of dl) {
      if (known.current.has(d.id)) continue
      known.current.add(d.id)
      // An installed game's update shows on its button, its tile and in Downloads.
      if (d.slug && !d.addon && !d.addonRelease && !d.fromFile && gamesRef.current.some((g) => g.slug === d.slug)) continue
      // Before kryo.to has named it, the title is a slug or a placeholder.
      const title = d.meta.title?.trim() ?? ''
      const named = title !== '' && title.toLowerCase() !== 'download' && title !== d.slug
      push(
        d.fromFile
          ? { title: named ? t('shell.toast.installing', { title }) : t('shell.toast.installingFile'), body: t('shell.toast.installingBody'), gameId: null }
          : {
              title: named ? t('shell.toast.downloading', { title }) : t('shell.toast.downloadStarted'),
              body: t('shell.toast.downloadingBody'),
              gameId: null,
            },
      )
    }
  }, [dl, push, t])

  const openToast = (t: Toast) => {
    setBigPicture(false)
    if (t.settings) openSettings(t.settings.section, t.settings.anchor)
    else if (t.controllerGuid) { requestPad(t.controllerGuid); openSettings('controller') }
    else if (t.gameId) go({ kind: 'game', id: t.gameId })
    else go({ kind: 'downloads' })
  }
  const openNotification = (url: string | null, id?: string) => {
    if (id) markRead(id)
    if (!url) return openWeb('/notifications')
    if (url.startsWith('/')) return openWeb(url)
    if (/^https:\/\/kryo\.to\//.test(url)) return openWeb(url.replace('https://kryo.to', ''))
    void openExternal(url)
  }

  /* ── Library area ── */
  // Stable callbacks and download projections so 4 Hz download ticks don't
  // churn memoized Sidebar, LibraryHome, RowSearch, or unrelated GamePages.
  const onHome = useCallback(() => go({ kind: 'home' }), [go])
  const onSelectGame = useCallback((id: string) => go({ kind: 'game', id }), [go])
  const onOpenDownloads = useCallback(() => go({ kind: 'downloads' }), [go])
  const onCatalogGame = useCallback((slug: string) => go({ kind: 'catalog', slug }), [go])
  // A game from the Store's copy (StoreCopy.tsx); one the Store was sent to takes that entry's place.
  const onCopyGame = useCallback(
    (slug: string, replace: boolean) => (replace ? setHistory((h) => nav.replaceCurrent(h, { kind: 'catalog', slug })) : go({ kind: 'catalog', slug })),
    [go],
  )
  const onStopGame = useCallback((game: LibraryGame) => void lib.stop(game.id), [lib])
  const onGameContext = useCallback((game: LibraryGame, x: number, y: number) => setCtx({ game, x, y }), [])
  const onSavedContext = useCallback((savedEntry: SavedEntry, x: number, y: number) => setCtx({ saved: savedEntry, x, y }), [])
  const onDownloadContext = useCallback((download: Download, x: number, y: number) => setCtx({ download, x, y }), [])
  const onSidebarError = useCallback((e: unknown) => lib.setError(errorText(e)), [lib.setError]) // eslint-disable-line react-hooks/exhaustive-deps
  const onRemoveLauncher = useCallback((launcher: string) => setOverlay({ kind: 'unlist', launcher }), [])
  const onInstallSlug = useCallback((slug: string) => openOurs(slug), [openOurs])
  const onOpenSearchSlug = useCallback((slug: string) => openWeb(`/game/${slug}`), [openWeb])
  const onSeeAllFound = useCallback((query: string) => openWeb(`/catalog?q=${encodeURIComponent(query)}`), [openWeb])
  const onBulkSaved = useMemo(
    () => (guest ? undefined : (slugs: string[], status: SavedStatus | null) => setSavedStatusMany(slugs, status).catch((e) => lib.setError(errorText(e)))),
    [guest, lib],
  )
  const installedSlugSet = useMemo(() => new Set(lib.games.map((g) => g.slug).filter(Boolean)), [lib.games])
  const sidebarDlRef = useRef<{ key: string; list: Download[] }>({ key: '', list: EMPTY_DOWNLOADS })
  const sidebarDownloads = useMemo(() => {
    const active = dl.filter((d) => isActive(d) || d.status === 'paused')
    if (!active.length) {
      sidebarDlRef.current = { key: '', list: EMPTY_DOWNLOADS }
      return EMPTY_DOWNLOADS
    }
    const key = active.map((d) => `${d.id}:${d.status}:${Math.round(progressOf(d) * 100)}:${d.meta.title}`).join('|')
    if (key === sidebarDlRef.current.key) return sidebarDlRef.current.list
    sidebarDlRef.current = { key, list: active }
    return active
  }, [dl])
  const homeDlRef = useRef<{ key: string; list: Download[] }>({ key: '', list: EMPTY_DOWNLOADS })
  const homeDownloads = useMemo(() => {
    const away = dl.filter((d) => (isActive(d) || d.status === 'paused') && d.slug && !installedSlugSet.has(d.slug))
    if (!away.length) {
      homeDlRef.current = { key: '', list: EMPTY_DOWNLOADS }
      return EMPTY_DOWNLOADS
    }
    const key = away.map((d) => `${d.id}:${d.status}:${Math.round(progressOf(d) * 100)}`).join('|')
    if (key === homeDlRef.current.key) return homeDlRef.current.list
    homeDlRef.current = { key, list: away }
    return away
  }, [dl, installedSlugSet])

  // A listed game that has since been installed opens as the game it now is.
  // The overlay has Friends of its own: the page under it must not be a second one.
  const shownView: View = companion && (view.kind === 'friends' || view.kind === 'site') ? { kind: 'home' } : view
  // A pinned site's native view is on screen only with nothing over the page.
  const siteActive = !companion && !dialogs && !bigPicture && !overlay
  const siteOnScreen = siteActive && ((view.kind === 'site' && view.id !== '') || (view.kind === 'friends' && showFluxer))
  const linkFluxer = () => openWeb(FLUXER_LINK_PATH)
  const toKryotoChat = account.friends && !guest ? () => void setChatProvider('kryoto').catch(() => {}) : null
  const runningSince = useRunningSince(lib.running)
  const catalogInstalled = shownView.kind === 'catalog' ? (lib.games.find((g) => g.slug === shownView.slug) ?? null) : null
  const selectedId = shownView.kind === 'game' ? shownView.id : catalogInstalled?.id ?? null
  const selected = selectedId ? gameById(selectedId) : null
  const catalogSlug = shownView.kind === 'catalog' && !catalogInstalled ? shownView.slug : null
  // The Library's home with games to list: in a narrow window, the list alone.
  const listOnly = !catalogSlug && !selected && lib.loaded && lib.games.length > 0
  const selectedDownload = useMemo(() => (selected?.slug ? (dl.find((d) => d.slug === selected.slug && (isActive(d) || d.status === 'paused')) ?? dl.find((d) => d.slug === selected.slug) ?? null) : null), [dl, selected?.slug])
  const selectedSavedStatus = useMemo(
    () => (selected?.slug ? (saved.find((e) => e.slug === selected.slug)?.status ?? null) : null),
    [saved, selected?.slug],
  )
  const selectedCopy = useMemo(() => (selected ? copyLabel(selected, lib.games) : null), [selected, lib.games])
  const onDismissLibError = useCallback(() => lib.setError(null), [lib])
  const onSelectedContext = useCallback((x: number, y: number) => { if (selected) setCtx({ game: selected, x, y }) }, [selected])
  const onPropertiesSelected = useCallback(() => { if (selected) setOverlay({ kind: 'props', id: selected.id }) }, [selected])
  const onRepairSelected = useCallback(() => { if (selected) setOverlay({ kind: 'props', id: selected.id, tab: 'repair' }) }, [selected])
  const onPlaySelected = useCallback(() => { if (selected) play(selected) }, [selected, play])
  const onPlayEntrySelected = useCallback((i: number | null) => { if (selected) playEntry(selected, i) }, [selected, playEntry])
  const onPlayVrSelected = useCallback(() => { if (selected) gate(selected, () => void lib.play(selected.id, null, undefined, true)) }, [selected, gate, lib])
  const onStopSelected = useCallback(() => { if (selected) void lib.stop(selected.id) }, [selected, lib])
  const onStorePageSelected = useMemo(() => (selected?.slug ? () => openWeb(`/game/${selected.slug}`) : null), [selected?.slug, openWeb])
  const onGetUpdateSelected = useCallback(() => { if (selected?.slug) openOurs(selected.slug, null, true) }, [selected?.slug, openOurs])
  const onUpdateSelected = useCallback(() => (selected ? downloads.update(selected.id, false) : Promise.resolve()), [selected])
  const onPauseUpdate = useCallback((row: string, pause: boolean) => void (pause ? downloads.pause(row) : downloads.resume(row)).catch((e) => lib.setError(errorText(e))), [lib])
  const onSetStatusSelected = useMemo(
    () =>
      guest || !selected?.slug
        ? undefined
        : (st: SavedStatus | null) =>
            void setSavedStatus(selected.slug!, st, {
              title: selected.title,
              cover: selected.hero ?? selected.cover,
            }).catch((e) => lib.setError(errorText(e))),
    [guest, selected, lib],
  )
  const manageMenuRef = useRef(manageMenu)
  manageMenuRef.current = manageMenu
  const selectedRunning = selected ? lib.running.has(selected.id) : false
  const selectedGearItems = useMemo(
    () => (selected ? manageMenuRef.current(selected, true) : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [selected, selectedRunning, padStore.on, padSetups, discord, lib.games, t],
  )
  const activeDownloadCount = useMemo(
    () => dl.filter((d) => d.status === 'downloading' || d.status === 'queued').length,
    [dl],
  )
  const updateBusy = useMemo(() => ({ games: lib.running.size, downloads: activeDownloadCount }), [lib.running.size, activeDownloadCount])

  // Changing tab slides the new page in from the side that tab is on: right
  // for a tab further along the row, left for one before it. The Store is a
  // native view and shows as it is; this is for the client's own pages.
  const stage = useRef({ key: '', tab: currentTab, dx: 0 })
  const stageKey = shownView.kind === 'web' ? 'web' : shownView.kind === 'settings' ? 'settings' : shownView.kind === 'friends' ? 'friends' : shownView.kind === 'site' ? `site:${shownView.id}` : 'library'
  if (stage.current.key !== stageKey) {
    const order: TopTab[] = ['store', 'library', 'community', 'profile']
    const step = Math.sign(order.indexOf(currentTab) - order.indexOf(stage.current.tab))
    stage.current = { key: stageKey, tab: currentTab, dx: stage.current.key === '' ? 0 : step * 28 }
  }

  let content: React.ReactNode = null
  if (shownView.kind === 'settings') {
    content = (
      <div className="absolute inset-0 flex bg-background">
        <Suspense fallback={null}>
          <SettingsPage
            section={shownView.section}
            reveal={settingsReveal}
            onSection={(section) => {
              openSettings(section)
            }}
            account={account}
            page={page}
            onSignOut={leaveAccount}
            onSignIn={signIn}
          />
        </Suspense>
      </div>
    )
  } else if (shownView.kind === 'site') {
    content = (
      <div className="absolute inset-0 flex flex-col bg-background">
        {shownView.id && siteById(shownView.id) ? <SitePage id={shownView.id} active={siteActive} /> : <SitesList onOpen={openSite} />}
      </div>
    )
  } else if (shownView.kind === 'friends' && showFluxer) {
    content = (
      <div className="absolute inset-0 flex flex-col bg-background">
        <FluxerChat active={siteActive} signedIn={!guest} onLink={linkFluxer} onKryotoChat={toKryotoChat} />
      </div>
    )
  } else if (shownView.kind === 'friends') {
    content = (
      <div className="absolute inset-0 flex bg-background">
        <Suspense fallback={null}>
          <FriendsPage account={account} onProfile={guest ? signIn : () => openWeb(`/user/${username}`)} onWeb={openWeb} chatWith={chatWith} games={inviteGames} onJoinInvite={joinInvite} />
        </Suspense>
      </div>
    )
  } else if (shownView.kind === 'screenshots') {
    content = (
      <div key="screenshots" className="kryo-view-in absolute inset-0 flex bg-background">
        <Suspense fallback={null}>
          <ScreenshotsPage games={lib.games} onOpenGame={onSelectGame} />
        </Suspense>
      </div>
    )
  } else if (shownView.kind === 'downloads') {
    content = (
      <div key="downloads" className="kryo-view-in absolute inset-0 flex bg-background">
        <Suspense fallback={null}>
          <DownloadsPage
            loading={downloadState.loading}
            error={downloadState.error}
            onRetry={downloadState.retry}
            list={dl}
            games={lib.games}
            updates={updates}
            onOpenGame={onSelectGame}
            onOpenCatalog={onCatalogGame}
            onRepair={(id) => setOverlay({ kind: 'props', id, tab: 'repair' })}
            onStore={() => openWeb('/')}
            onDonate={account.supporter ? null : () => openWeb('/donate')}
            onInstallFile={installFromFile}
            onFileForAnotherGame={(path) => setOverlay({ kind: 'file', path, slug: null })}
          />
        </Suspense>
      </div>
    )
  } else if (shownView.kind === 'home' || shownView.kind === 'game' || shownView.kind === 'catalog') {
    content = (
      <div className="absolute inset-0 flex bg-background">
        <Sidebar
          // A narrow window (under 640 px) has room for one: the list is the
          // Library's home, a game's page takes the whole width (the Library
          // tab and Back lead back to the list).
          className={listOnly ? 'max-sm:w-full max-sm:border-r-0' : 'max-sm:hidden'}
          games={lib.games}
          hiddenSlugs={hiddenSlugs}
          downloads={sidebarDownloads}
          running={lib.running}
          selectedId={selectedId}
          homeActive={shownView.kind === 'home'}
          onHome={onHome}
          onSelect={onSelectGame}
          onPlay={playOrUpdate}
          updates={updates}
          onStop={onStopGame}
          onContext={onGameContext}
          onSavedContext={onSavedContext}
          onDownloadContext={onDownloadContext}
          onDownloads={onOpenDownloads}
          saved={saved}
          selectedSlug={catalogSlug}
          onCatalogGame={onCatalogGame}
          onWeb={openWeb}
          signedIn={!guest}
          onBulk={onBulkSaved}
          onRemoveLauncher={onRemoveLauncher}
          onError={onSidebarError}
        />
        <div className={listOnly ? 'contents max-sm:hidden' : 'contents'}>
        {catalogSlug ? (
          <CatalogGamePage
            key={catalogSlug}
            slug={catalogSlug}
            onContext={(x, y) => setCtx({ saved: { slug: catalogSlug, title: saved.find(e => e.slug === catalogSlug)?.title ?? catalogSlug, cover: saved.find(e => e.slug === catalogSlug)?.cover ?? '' }, x, y })}
            fallback={(() => {
              const entry = saved.find((e) => e.slug === catalogSlug)
              return { title: entry?.title ?? catalogSlug, cover: entry?.cover || null }
            })()}
            download={dl.find((d) => d.slug === catalogSlug) ?? null}
            savedStatus={saved.find((e) => e.slug === catalogSlug)?.status ?? null}
            onSetStatus={(st) => void setSavedStatus(catalogSlug, st).catch((e) => lib.setError(errorText(e)))}
            onInstall={(release) => openOurs(catalogSlug, release)}
            onStorePage={() => openWeb(`/game/${catalogSlug}`)}
            onHaveIt={() => setOverlay({ kind: 'add', slug: catalogSlug })}
            onInstallFile={() => installFromFile(catalogSlug)}
            onDownloads={onOpenDownloads}
            onWeb={openWeb}
            onChat={chatTo}
          />
        ) : (shownView.kind === 'game' || catalogInstalled) && selected ? (
          <GamePage
            key={selected.id}
            game={selected}
            copy={selectedCopy}
            onContext={onSelectedContext}
            running={selectedRunning}
            handingOff={lib.handingOff.has(selected.id)}
            error={lib.errorGame === selected.id ? lib.error : null}
            onDismissError={onDismissLibError}
            onRepair={onRepairSelected}
            onPlay={onPlaySelected}
            onPlayEntry={onPlayEntrySelected}
            onPlayVr={onPlayVrSelected}
            onStop={onStopSelected}
            gearItems={selectedGearItems}
            onProperties={onPropertiesSelected}
            onStorePage={onStorePageSelected}
            onWeb={openWeb}
            onGetUpdate={onGetUpdateSelected}
            update={updates.get(selected.id) ?? null}
            ownCopy={ownCopyOffer(selected, selected.slug ? latest[selected.slug] : undefined)}
            onUpdate={onUpdateSelected}
            onPauseUpdate={onPauseUpdate}
            download={selectedDownload}
            onDownloads={onOpenDownloads}
            onLatest={noteLatest}
            onGameChanged={lib.upsert}
            onChat={chatTo}
            savedStatus={selectedSavedStatus}
            onSetStatus={onSetStatusSelected}
          />
        ) : !lib.loaded || (lib.error && lib.games.length === 0) ? (
          <EmptyState scene="shelf" title={lib.error ? t('shell.library.failed') : t('shell.library.loading')} body={lib.error ?? undefined}>
            {lib.error ? <Button onClick={() => lib.reload()}>{t('shell.library.retry')}</Button> : null}
          </EmptyState>
        ) : lib.games.length === 0 ? (
          <EmptyLibrary onStore={() => openWeb('/')} onAdd={() => setOverlay({ kind: 'add', slug: null })} />
        ) : (
          <LibraryHome
            games={shownGames}
            running={lib.running}
            handingOff={lib.handingOff}
            onOpen={onSelectGame}
            onPlay={playOrUpdate}
            updates={updates}
            onStop={onStopGame}
            onContext={onGameContext}
            saved={saved}
            hiddenSlugs={hiddenSlugs}
            downloads={homeDownloads}
            onCatalogGame={onCatalogGame}
            onInstall={onInstallSlug}
            onSavedContext={onSavedContext}
          />
        )}
        </div>
      </div>
    )
  }

  const overlayGame = overlay && 'id' in overlay ? gameById(overlay.id) : null
  // Voice calls ring wherever you are in the app.
  const friendsState = useFriends()
  // Notices over a game (experimental, lib/overlay-notices.ts): while they can
  // show, this window keeps its own sounds to itself, and friends coming
  // online or starting a game are said there (nowhere else announces them).
  const overGame = isWindowsHost() && !!settings?.companion && !!settings?.overlayNotices?.on && lib.running.size > 0
  useEffect(() => setOverlayRoute(overGame), [overGame])
  useFriendNotices(friendsState, overGame, {
    online: (name) => t('shell.notices.friendOnline', { name }),
    playing: (name, game) => t('shell.notices.friendPlaying', { name, game }),
    name: friendName,
  })
  // Do not disturb's words in the game's corner, in the player's language (overlay_notices.rs).
  useQuietWords([t('shell.notices.quietOn'), t('shell.notices.quietOnBody', { key: '{key}' }), t('shell.notices.quietOffTitle'), t('shell.notices.quietOffBody')])
  // Notes kept on the account come and go with it (lib/notes-sync.ts).
  useNotesSync(account)
  // A notice over a game was clicked: the overlay opens on what it is about;
  // a kryo.to notification on its page, in the full window.
  const [overlayAsk, setOverlayAsk] = useState<OverlayAsk | null>(null)
  const openNotificationRef = useRef(openNotification)
  openNotificationRef.current = openNotification
  const inboxRef = useRef(inbox)
  inboxRef.current = inbox
  useEffect(() => {
    let stop: (() => void) | undefined
    let gone = false
    void on<Omit<OverlayAsk, 'at'>>('companion-tab', (a) => {
      if (a.tab !== 'site') return setOverlayAsk({ ...a, at: Date.now() })
      const n = inboxRef.current.notifications.find((x) => x.id === a.about)
      openNotificationRef.current(n?.url ?? null, n?.id)
    }).then((fn) => (gone ? fn() : (stop = fn)))
    return () => {
      gone = true
      stop?.()
    }
  }, [])
  // Closed: the next time the key opens it, it starts on its first screen.
  useEffect(() => {
    if (!companion) setOverlayAsk(null)
  }, [companion])
  const callerOf = (id: string) => friendsState?.friends.find((x) => x.id === id) ?? friendsState?.messageRequests.accepted.find((x) => x.id === id)
  const callerName = (id: string) => {
    const f = callerOf(id)
    return f ? friendName(f) : t('shell.someone')
  }
  const callerAvatar = (id: string) => callerOf(id)?.avatarUrl ?? null

  return (
    <div className="flex h-full flex-col bg-background">
      {companion ? (
        <CompanionOverlay
          activeGameId={companionGameId}
          games={shownGames}
          running={lib.running}
          runningSince={runningSince}
          downloads={dl}
          sitesSlot={(id) =>
            id ? <SitePage id={fluxerChat && isFluxer(siteById(id)?.url ?? '') ? FLUXER_ID : id} active={!dialogs && !overlay} /> : null
          }
          sites={sites.pinned}
          friendsSlot={
            showFluxer ? (
              <FluxerChat active={!dialogs && !overlay} signedIn={!guest} onLink={() => { companionExpand(); linkFluxer() }} onKryotoChat={null} />
            ) : (
            <Suspense fallback={null}>
              <FriendsPage
                account={account}
                onProfile={guest ? signIn : () => openWeb(`/user/${username}`)}
                onWeb={openWeb}
                chatWith={overlayAsk?.tab === 'chat' && overlayAsk.about ? { id: overlayAsk.about, at: overlayAsk.at } : chatWith}
                games={inviteGames}
                onJoinInvite={joinInvite}
              />
            </Suspense>
            )
          }
          onPlay={(g) => {
            // The full window: Play may have to ask something first.
            companionExpand()
            play(g)
          }}
          onStop={async (g) => lib.stop(g.id)}
          onInvite={
            account.friends && !guest
              ? (g) => {
                  companionExpand()
                  setOverlay({ kind: 'invite', id: g.id })
                }
              : null
          }
          onOpenGame={(id) => go({ kind: 'game', id })}
          onBigPicture={
            account.controller
              ? () => {
                  companionExpand()
                  setBigPicture(true)
                }
              : null
          }
          onOpenFull={companionExpand}
          onOpenScreenshots={() => go({ kind: 'screenshots' })}
          ask={overlayAsk}
        />
      ) : null}
      {companion ? null : <TitleBar
        offline={!online}
        account={account}
        inbox={inbox}
        news={news}
        accountMenu={accountMenu}
        markMenu={markMenu}
        onAboutPreview={IS_PREVIEW_BUILD ? () => setOverlay({ kind: 'preview' }) : undefined}
        newSettings={newSettings.length > 0}
        rowRef={row}
        fold={fold}
        onNews={() => openWeb('/changelog')}
        onOpenNotification={openNotification}
        onMarkRead={markAllRead}
        onAllNotifications={() => openWeb('/notifications')}
        onKryos={() => openWeb('/perks#kryos')}
        where={view.kind === 'web' ? safePath(page.url) : view.kind}
        nav={
          <NavBar
            current={currentTab}
            overStore={storeVisible || siteOnScreen}
            tabs={tabs}
            canBack={canBack}
            canForward={canForward}
            onBack={back}
            onForward={forward}
            fold={fold}
            search={
              <RowSearch
                games={searchGames}
                actions={searchActions}
                onOpenSlug={onOpenSearchSlug}
                onSeeAll={onSeeAllFound}
                onOpenChange={setSearchOpen}
                onSettle={settleRowFold}
              />
            }
            right={
              <UrlPill
                page={page}
                actions={onStorePage ? web : { navigate: (url: string) => openWeb(url), reload: web.reload, stop: web.stop }}
                onLibrary={view.kind === 'web' ? addFromPage : null}
                inLibrary={!!pageGame}
                onAdblock={() => setOverlay({ kind: 'adblock' })}
                compact={fold >= FOLD.addIcon}
                narrow={fold >= FOLD.address}
                bare={fold >= FOLD.site}
              />
            }
          />
        }
      />}
      <main className={companion ? 'hidden' : 'relative min-h-0 grow'}>
        {/* Always mounted: the Store loads (and says who is signed in) even
            when the client opens on the Library. */}
        <div className="absolute inset-0" style={{ visibility: !companion && view.kind === 'web' ? 'visible' : 'hidden' }}>
          <WebSlot
            page={page}
            onRetry={web.retry}
            offline={!online}
            outage={outage && (storeBlocked || !!page.error) ? health : null}
            onLibrary={() => go({ kind: 'home' })}
          />
          {storeCopy && storeUnreached ? (
            <StoreCopy
              index={storeCopy}
              url={view.kind === 'web' ? view.url : page.url}
              onGame={onCopyGame}
              onRetry={web.retry}
              onLibrary={() => go({ kind: 'home' })}
              statusUrl={health.statusUp ? health.statusUrl : null}
              onStatus={() => void openExternal(health.statusUrl).catch(() => {})}
            />
          ) : null}
        </div>
        {content ? (
          <div key={stageKey} className="kryo-tab-in absolute inset-0" style={{ '--tab-dx': `${stage.current.dx}px` } as React.CSSProperties}>
            {content}
          </div>
        ) : null}
        {/* A game's archive dropped on the Library or Downloads installs from where it is. */}
        <ArchiveDrop
          enabled={!overlay && !bigPicture && (view.kind === 'downloads' || view.kind === 'home' || view.kind === 'game' || view.kind === 'catalog')}
          onFile={(path) => setOverlay({ kind: 'file', path, slug: view.kind === 'catalog' ? view.slug : null })}
        />
      </main>
      {padStore.on && padStore.config?.navigate && !bigPicture ? (
        <PadHints family={familyOf(firstPad, firstPad ? padStore.config?.pads[firstPad.guid] : null)} store={storeVisible} />
      ) : null}
      <ServiceNotice health={health} store={storeOpen} />
      <NetworkBlocked health={health} />
      {companion ? null : <BottomBar
        downloads={dl}
        notice={view.kind === 'web' || siteOnScreen ? (toasts[toasts.length - 1] ?? null) : null}
        onNotice={(t) => {
          dismiss(t.key)
          openToast(t)
        }}
        onDismissNotice={dismiss}
        onAddGame={() => setOverlay({ kind: 'add', slug: pageSlug })}
        onInstallFile={() => installFromFile(pageSlug)}
        onDownloads={() => go({ kind: 'downloads' })}
        onFriends={hasChat ? openChat : undefined}
        friendsActive={view.kind === 'friends'}
        fluxerChat={fluxerChat}
        sites={sites.pinned}
        siteActive={view.kind === 'site' ? view.id : null}
        onSite={openSite}
        onSites={() => go({ kind: 'site', id: '' })}
      />}
      {(view.kind !== 'web' && !siteOnScreen) || bigPicture ? (
        <Toasts toasts={toasts} onOpen={openToast} onDismiss={dismiss}>
          <FeatureNotice onWeb={openWeb} />
          <WriteupNudge games={lib.games} running={lib.running} signedIn={!guest} onWeb={openWeb} />
          <NotesOnPlay games={lib.games} running={lib.running} onOpen={(id) => go({ kind: 'game', id })} />
        </Toasts>
      ) : null}

      {ctx ? <ContextMenu key={ctx.track ? 'track' : 'menu'} x={ctx.x} y={ctx.y} items={contextItems()} onClose={() => setCtx(null)} /> : null}

      <Suspense fallback={null}>
        {overlay?.kind === 'add' ? (
          <AddGameDialog
            initialSlug={overlay.slug}
            onClose={() => setOverlay(null)}
            onImport={() => setOverlay({ kind: 'bridge' })}
            onInstallFile={installFromFile}
            onRequest={(title) => {
              setOverlay(null)
              openWeb(requestPath(title))
            }}
            onDownload={(slug) => {
              setOverlay(null)
              openOurs(slug)
            }}
            onSave={
              guest
                ? null
                : (game) => {
                    setOverlay(null)
                    const was = saved.find((e) => e.slug === game.slug)?.status ?? null
                    const art = { title: game.title, cover: game.cover ?? '' }
                    void setSavedStatus(game.slug, 'plan', art)
                      .then(() =>
                        push({
                          title: t('shell.toast.saved', { title: game.title }),
                          body: t('shell.toast.savedBody'),
                          gameId: null,
                          action: { label: t('common.undo'), run: () => setSavedStatus(game.slug, was, art).catch((e) => lib.setError(errorText(e))) },
                        }),
                      )
                      .catch(() => push({ title: t('shell.toast.saveFailed'), body: t('shell.toast.saveFailedBody'), gameId: null }))
                  }
            }
            onAdded={(game) => {
              lib.upsert(game)
              setOverlay(null)
              go({ kind: 'game', id: game.id })
              push({ title: t('shell.toast.added', { title: game.title }), body: t('shell.toast.addedBody'), gameId: game.id })
            }}
          />
        ) : null}
        {overlay?.kind === 'file' ? (
          <InstallFromFile
            key={overlay.path}
            path={overlay.path}
            slug={overlay.slug}
            onClose={() => setOverlay(null)}
            onStarted={() => {
              setOverlay(null)
              go({ kind: 'downloads' })
            }}
            onOpenCatalog={(slug) => {
              setOverlay(null)
              const game = lib.games.find((g) => g.slug === slug)
              go(game ? { kind: 'game', id: game.id } : { kind: 'catalog', slug })
            }}
          />
        ) : null}
        {overlay?.kind === 'choose' && overlayGame ? (
          <LaunchChooser
            game={overlayGame}
            onClose={() => setOverlay(null)}
            onPlay={(entry, remember) => {
              setOverlay(null)
              if (remember) {
                void library
                  .save({ ...overlayGame, preferredEntry: entry, askEachTime: false })
                  .then(lib.upsert)
                  .catch((e) => lib.setError(errorText(e)))
              }
              playEntry(overlayGame, entry)
            }}
          />
        ) : null}
        {overlay?.kind === 'props' && overlayGame ? (
          <GameProperties
            key={overlayGame.id}
            game={overlayGame}
            startTab={overlay.tab}
            onClose={() => setOverlay(null)}
            onSaved={(game) => {
              lib.upsert(game)
              setOverlay(null)
            }}
            onUninstall={() => setOverlay({ kind: 'uninstall', id: overlayGame.id })}
            onOurs={(release) => overlayGame.slug && openOurs(overlayGame.slug, release, true)}
          />
        ) : null}
        {overlay?.kind === 'uninstall' && overlayGame ? (
          <UninstallDialog
            key={overlayGame.id}
            games={[overlayGame]}
            onClose={() => setOverlay(null)}
            onDone={(deleted) => {
              lib.drop(overlayGame.id)
              setOverlay(null)
              go({ kind: 'home' })
              push({
                title: deleted ? t('shell.toast.uninstalled', { title: overlayGame.title }) : t('shell.toast.removed', { title: overlayGame.title }),
                body: deleted ? t('shell.toast.uninstalledBody') : t('shell.toast.removedBody'),
                gameId: null,
              })
            }}
          />
        ) : null}
        {overlay?.kind === 'unlist' ? (
          <UnlistDialog
            launcher={overlay.launcher}
            games={lib.games.filter((g) => g.launcher === overlay.launcher)}
            onClose={() => setOverlay(null)}
            onRemoved={(ids) => {
              ids.forEach((id) => lib.drop(id))
              setOverlay(null)
              if (view.kind === 'game' && ids.includes(view.id)) go({ kind: 'home' })
              push({
                title: t('shell.toast.launcherRemoved', { launcher: launcherName(overlay.launcher) }),
                body: t('shell.toast.launcherRemovedBody', { launcher: launcherName(overlay.launcher) }),
                gameId: null,
                action: { label: t('shell.toast.openBridge'), run: () => setOverlay({ kind: 'bridge' }) },
              })
            }}
          />
        ) : null}
      </Suspense>
      <CloudSavesPrompt />
      {playtimeGate.modal}
      {/* These and the notice above open by themselves, one at a time (lib/prompts.ts). */}
      <SetupPromptGate onPlace={openPlace} username={account.guest ? null : account.username} />
      <ReleaseIntro onWeb={openWeb} />
      <FoundGamesAfterUpdate />
      <InstallFolderPrompt />
      <FirstLaunchRuntimes />
      <CollectionInstall />
      <UpdatePrompt busy={updateBusy} />
      <Suspense fallback={null}>
        {overlay?.kind === 'bridge' ? <Bridge onClose={() => setOverlay(null)} /> : null}
        {overlay?.kind === 'setup' ? <SetupDialog steps={SETUP_AGAIN} title={t('shell.setupTitle')} onClose={() => setOverlay(null)} onPlace={openPlace} username={account.guest ? null : account.username} /> : null}
        {overlay?.kind === 'preview' || (previewWelcome.due && !overlay) ? (
          <PreviewAbout
            round={previewWelcome.round}
            onClose={() => {
              previewWelcome.dismiss()
              // Not over a place a What to test link opened a moment ago (Bridge, the setup).
              setOverlay((o) => (o?.kind === 'preview' ? null : o))
            }}
            onWhatToTest={() => {
              previewWelcome.dismiss()
              if (overlay?.kind === 'preview') setOverlay(null)
              openWeb(previewWelcome.round?.slug ? `/preview/${previewWelcome.round.slug}` : '/preview')
            }}
            onWhatsNew={() => {
              previewWelcome.dismiss()
              setOverlay({ kind: 'news' })
            }}
          />
        ) : null}
        {overlay?.kind === 'invite' ? (() => {
          const g = lib.games.find((x) => x.id === overlay.id)
          return g?.slug ? <InviteFriendDialog game={{ id: g.id, slug: g.slug, title: g.title }} onClose={() => setOverlay(null)} /> : null
        })() : null}
        {overlay?.kind === 'news' ? (
          <SetupDialog
            steps={SETUP_NEWS}
            title={t('shell.whatsNewTitle', { version: __APP_VERSION__ })}
            onClose={() => setOverlay(null)}
            onPlace={openPlace}
            username={account.guest ? null : account.username}
          />
        ) : null}
      </Suspense>
      {overlay?.kind === 'adblock' ? (
        <AdblockDialog
          onClose={() => setOverlay(null)}
          onLearnMore={() => {
            setOverlay(null)
            openWeb('/faq#desktop-adblock')
          }}
        />
      ) : null}
      {overlay?.kind === 'about' ? (
        <Modal title={t('shell.about.title')} onClose={() => setOverlay(null)}>
          <div className="grid justify-items-center gap-5 py-4 text-center">
            <LogoMotion scene={SCENES.all} stage={{ W: 150, H: 50, S: 3, s: 2 }} unit={2} title="kryo.to" className="-my-2" />
            <p className="text-[10px] uppercase tracking-[0.3em] text-muted-foreground">Kryoto Desktop {__APP_VERSION__}</p>
            <div className="flex flex-wrap justify-center gap-2">
              <Button size="sm" onClick={() => { setOverlay(null); openWeb('/changelog') }}>
                {t('shell.about.changelog')}
              </Button>
              <Button size="sm" onClick={() => { setOverlay(null); openWeb('/support') }}>
                {t('shell.menu.support')}
              </Button>
              <Button size="sm" onClick={() => openExternal(SOURCE_URL)}>
                {t('shell.about.source')}
                <ArrowUpRight className="size-3" />
              </Button>
            </div>
            <UpdateCheck onInstall={() => setOverlay(null)} />
            <p className="max-w-xs text-[11px] leading-relaxed text-muted-foreground">
              {t('shell.about.openSource')}
            </p>
          </div>
        </Modal>
      ) : null}
      {account.voice ? <CallOverlay nameOf={callerName} avatarOf={callerAvatar} usernameOf={id => callerOf(id)?.username ?? null} /> : null}
      {!bigPicture && !companion ? (
        <Suspense fallback={null}>
          <IdleScreensaver
            place="window"
            games={lib.games}
            running={lib.running.size > 0}
            media={storeMedia}
            onShown={setIdleSaver}
            onFriends={account.friends && !guest ? () => go({ kind: 'friends' }) : undefined}
          />
        </Suspense>
      ) : null}
      {bigPicture ? (
        <Suspense fallback={null}>
          <BigPicture
            games={lib.games}
            running={lib.running}
            onPlay={play}
            onUpdate={playOrUpdate}
            updates={updates}
            onStop={onStopGame}
            onContext={onGameContext}
            onExit={() => setBigPicture(false)}
            playerName={account.displayName || account.username || t('shell.guest')}
            playerUsername={!guest && account.username ? account.username : undefined}
            onProfile={() => { setBigPicture(false); openWeb(`/user/${encodeURIComponent(account.username)}`) }}
          />
        </Suspense>
      ) : null}
    </div>
  )
}

function EmptyLibrary({ onStore, onAdd }: { onStore: () => void; onAdd: () => void }) {
  const { t } = useI18n()
  return (
    <EmptyState scene="shelf" title={t('shell.library.empty')} body={t('shell.library.emptyBody')}>
      <Button variant="primary" onClick={onStore}>
        {t('shell.library.browseStore')}
      </Button>
      <Button onClick={onAdd}>
        <Plus className="size-3.5" />
        {t('shell.menu.addGame')}
      </Button>
    </EmptyState>
  )
}

/** Off the Library, every one: nothing in the launcher changes, and Bridge can bring them back. */
function UnlistDialog({ launcher, games, onClose, onRemoved }: { launcher: string; games: LibraryGame[]; onClose: () => void; onRemoved: (ids: string[]) => void }) {
  const { t } = useI18n()
  const name = launcherName(launcher) ?? launcher
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const remove = async () => {
    setBusy(true)
    const gone: string[] = []
    try {
      for (const g of games) {
        await library.remove(g.id, false)
        gone.push(g.id)
      }
      onRemoved(gone)
    } catch (e) {
      setError(errorText(e))
      setBusy(false)
    }
  }
  return (
    <Modal
      title={t('shell.unlist.title', { count: games.length, launcher: name })}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t('common.cancel')}
          </Button>
          <Button variant="danger" disabled={busy} onClick={() => remove()}>
            <Trash2 className="size-3.5" />
            {busy ? t('shell.unlist.removing') : t('shell.unlist.remove')}
          </Button>
        </>
      }
    >
      <p className="text-xs leading-relaxed text-muted-foreground">{t('shell.unlist.body', { launcher: name })}</p>
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
    </Modal>
  )
}
