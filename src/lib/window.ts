import { useEffect, useState } from 'react'
import { LogicalSize, PhysicalPosition } from '@tauri-apps/api/dpi'
import { availableMonitors, currentMonitor, getCurrentWindow } from '@tauri-apps/api/window'
import { call, isTauri, on } from '@/lib/bridge'
import { noteStore } from '@/lib/popup'
import { SITE_ORIGIN } from '@/lib/endpoint'
import { onTextSize, textSizeApi } from '@/lib/text-size'
import { fitWindow, placeOnScreen, type Area, type Size } from '@/lib/window-fit'

export { isTauri }

/**
 * The window and the Store web view.
 *
 * The Store is a real web view (kryo.to refuses to be framed), created in Rust
 * and laid over the shell exactly where `WebSlot` sits. It is a native layer
 * on top of the page, so anything the shell draws over that area - a menu, a
 * dialog - needs the view hidden while it is open (`setStoreVisible`).
 */

/**
 * `splash`: the small box the client starts in. `welcome`: the sign-in screen.
 * `main`: the client. The first two are fixed-size boxes; Windows rounds the
 * corners and draws the shadow (see `round_corners` in system.rs).
 */
export type WindowKind = 'splash' | 'welcome' | 'main'

const SIZES: Record<WindowKind, { width: number; height: number }> = {
  splash: { width: 340, height: 380 },
  welcome: { width: 960, height: 640 },
  main: { width: 1280, height: 800 },
}
/** The client's smallest size, where the screen has room for it. */
const MAIN_MIN = { width: 1000, height: 640 }

let currentKind: WindowKind | null = null
let placing: Promise<unknown> = Promise.resolve()
/**
 * The text size's zoom (lib/text-size.ts). The splash and sign-in boxes are
 * laid out for their size at 100%, so they grow with it (up to the screen);
 * the client keeps the size the player gave it.
 */
let zoom: number | null = null

/**
 * One at a time. Each is a run of native calls: on a busy PC the splash's were
 * still going when a quick sign-in started the client's, the two interleaved,
 * and the client opened in the splash's 340 by 380 with its maximum size stuck
 * there.
 */
export function applyWindow(kind: WindowKind, again = false) {
  if (kind === 'main') delete document.documentElement.dataset.shape
  else document.documentElement.dataset.shape = 'box'
  const done = placing.then(() => placeWindow(kind, again))
  placing = done.catch(() => undefined)
  return done
}

async function ensureZoom(): Promise<number> {
  if (zoom !== null) return zoom
  zoom = ((await textSizeApi.get().catch(() => 100)) || 100) / 100
  // A key pressed on the splash or sign-in box: the box grows or shrinks with it.
  void onTextSize((percent) => {
    zoom = percent / 100
    if (currentKind && currentKind !== 'main') void applyWindow(currentKind, true)
  })
  return zoom
}

async function placeWindow(kind: WindowKind, again: boolean) {
  if (!isTauri() || (currentKind === kind && !again)) return
  const win = getCurrentWindow()
  const first = currentKind === null
  currentKind = kind

  // The client's moves and resizes are kept (src-tauri window_place.rs); a
  // box's never are, and a maximized client becomes a box restored.
  if (kind !== 'main') {
    const [z, , maximized] = await Promise.all([
      ensureZoom(),
      call('window_saving', { on: false }).catch(() => undefined),
      !first ? win.isMaximized().catch(() => false) : Promise.resolve(false),
    ])
    if (maximized) await win.unmaximize().catch(() => undefined)
    const size = await boxSize(SIZES[kind], z)
    const logical = new LogicalSize(size.width, size.height)
    await Promise.all([win.setResizable(false), win.setMinSize(logical), win.setMaxSize(logical)])
    await win.setSize(logical)
    await win.center()
    return
  }

  // Main client window: overlap independent reads and window flags while
  // keeping position -> screenRoom -> minSize -> size -> center/maximize in order.
  const [, saved, areas] = await Promise.all([
    ensureZoom(),
    !first ? savedPlacement() : Promise.resolve(null),
    !first ? screenAreas() : Promise.resolve<Area[]>([]),
    win.setResizable(true),
    win.setMaxSize(null),
  ])
  const logical = new LogicalSize(SIZES.main.width, SIZES.main.height)
  if (saved) {
    logical.width = Math.max(saved.width, MAIN_MIN.width)
    logical.height = Math.max(saved.height, MAIN_MIN.height)
  }
  let placed = false
  // Back on the screen it was on, when that screen is still there; first,
  // so the size below is worked out at that screen's scale.
  if (saved?.x !== undefined && saved.y !== undefined) {
    const spot = placeOnScreen({ x: saved.x, y: saved.y }, logical, areas)
    // Never in the way of the client opening: a refused move is a centred window.
    if (spot) placed = await win.setPosition(new PhysicalPosition(spot.x, spot.y)).then(() => true, () => false)
  }
  // Inside the screen it opens on, whatever its scale (KB-0321).
  const fitted = fitWindow({ width: logical.width, height: logical.height }, MAIN_MIN, await screenRoom())
  logical.width = fitted.size.width
  logical.height = fitted.size.height
  await win.setMinSize(new LogicalSize(fitted.min.width, fitted.min.height))
  await win.setSize(logical)
  if (!placed) await win.center()
  if (saved?.maximized) await win.maximize().catch(() => undefined)
  await Promise.all([
    call('window_saving', { on: true }).catch(() => undefined),
    // A tiling desktop floated the fixed-size box this window was: have it looked at again.
    !first ? call('window_became_client').catch(() => undefined) : Promise.resolve(),
  ])
}

/** `x`/`y` are missing for a size kept by a version before 0.4.2 (the page's own copy). */
type Placement = { x?: number; y?: number; width: number; height: number; maximized: boolean }

/** The client's last place and size (window_place.rs), or a size kept by a version before it. */
async function savedPlacement(): Promise<Placement | null> {
  const kept = await call<Placement | null>('window_saved_get').catch(() => null)
  if (kept) return kept
  try {
    const old = JSON.parse(localStorage.getItem('kryoto.window') ?? 'null') as { width: number; height: number } | null
    if (old && old.width >= MAIN_MIN.width && old.height >= MAIN_MIN.height) return { width: old.width, height: old.height, maximized: false }
  } catch {
    /* nothing kept */
  }
  return null
}

/** Every screen's work area, in physical pixels. */
async function screenAreas(): Promise<Area[]> {
  try {
    return (await availableMonitors()).map((m) => ({ x: m.workArea.position.x, y: m.workArea.position.y, width: m.workArea.size.width, height: m.workArea.size.height, scale: m.scaleFactor }))
  } catch {
    return []
  }
}

/** A box's size at the text size, kept inside the screen it is on. */
async function boxSize(size: Size, z: number) {
  const scaled = { width: size.width * z, height: size.height * z }
  const fitted = z > 1 ? fitWindow(scaled, scaled, await screenRoom()).size : scaled
  return { width: Math.round(fitted.width), height: Math.round(fitted.height) }
}

/** The work area of the screen the window is on, in logical pixels; null when unknown. */
async function screenRoom(): Promise<Size | null> {
  try {
    const screen = await currentMonitor()
    return screen ? screen.workArea.size.toLogical(screen.scaleFactor) : null
  } catch {
    return null
  }
}

/* ── Window controls ───────────────────────────────────── */

export type WindowState = { maximized: boolean; fullscreen: boolean }

const NORMAL: WindowState = { maximized: false, fullscreen: false }

/**
 * Whether the window is maximized or full screen, as it changes. The native
 * side says so once per change (`window-state`), so nothing here asks the
 * window again on every step of a resize.
 */
export function useWindowState(): WindowState {
  const [state, setState] = useState<WindowState>(NORMAL)
  useEffect(() => {
    if (!isTauri()) return
    let stop: (() => void) | undefined
    let cancelled = false
    void call<WindowState>('window_state_get').then((s) => !cancelled && setState(s)).catch(() => {})
    void on<WindowState>('window-state', setState).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
  // styles.css squares the Linux window's rounded corners when it fills the screen.
  useEffect(() => {
    document.documentElement.dataset.frame = state.maximized || state.fullscreen ? 'square' : 'round'
  }, [state])
  return state
}

export const minimizeWindow = () => (isTauri() ? getCurrentWindow().minimize() : Promise.resolve())
export const toggleMaximize = () => (isTauri() ? getCurrentWindow().toggleMaximize() : Promise.resolve())
/** The close button: to the tray or quit, as Settings says (system.rs). */
export const closeWindow = () => (isTauri() ? getCurrentWindow().close() : Promise.resolve())
export async function toggleFullscreen() {
  if (!isTauri()) return
  await setFullscreen(!(await getCurrentWindow().isFullscreen()))
}

/** Whether full screen was entered from a maximized window, to maximize again on the way out. */
let maximizedBeforeFullscreen = false

/**
 * Into or out of full screen, from the title bar or Big Picture. A maximized
 * window that goes full screen stays flagged maximized, and Windows keeps a
 * maximized window inside the work area: where the taskbar reserves space, the
 * page stopped short of it and left a black strip there (KB-0302). So the window
 * is restored first, and maximized again when it leaves full screen.
 */
export function setFullscreen(on: boolean): Promise<void> {
  return inTurn(() => fill(on))
}

/**
 * One after another: each is several calls to the window, and a way out that
 * overtook a way in (a screensaver woken as it started) left the window full
 * screen, or restored where it had been maximized.
 */
let filling: Promise<unknown> = Promise.resolve()
function inTurn(work: () => Promise<void>): Promise<void> {
  const mine = filling.then(work)
  filling = mine.catch(() => {})
  return mine
}

async function fill(on: boolean) {
  if (!isTauri()) return
  const win = getCurrentWindow()
  if (on) {
    if (await win.isFullscreen()) return
    // What it passes through on the way is not the player's size (window_place.rs).
    await call('window_filling', { on: true }).catch(() => undefined)
    maximizedBeforeFullscreen = await win.isMaximized()
    if (maximizedBeforeFullscreen) await win.toggleMaximize()
    await win.setFullscreen(true)
    return
  }
  try {
    await win.setFullscreen(false)
    if (maximizedBeforeFullscreen && !(await win.isMaximized())) await win.toggleMaximize()
    maximizedBeforeFullscreen = false
  } finally {
    await call('window_filling', { on: false }).catch(() => undefined)
  }
}

/**
 * The whole screen for as long as something needs it (the screensaver), and
 * the window as it was after: its size, place and maximized. A window that is
 * full screen already (Big Picture) is left alone, before and after.
 */
export function coverScreen(): () => void {
  let entered = false
  let over = false
  void inTurn(async () => {
    if (over || !isTauri() || (await getCurrentWindow().isFullscreen())) return
    entered = true
    await fill(true)
  }).catch(() => {})
  return () => {
    over = true
    void inTurn(async () => {
      if (entered) await fill(false)
    }).catch(() => {})
  }
}
/** Quit for real (the close button may only hide to the tray). */
export const exitApp = () => (isTauri() ? call<void>('app_exit') : Promise.resolve())

/* ── Store web view ─────────────────────────────────────── */

export const STORE_HOME = `${SITE_ORIGIN}/`

/**
 * Create the Store web view (first call) or move it. It carries this
 * window's own user agent with `KryotoDesktop/<version>` on the end, which is
 * how kryo.to knows to hide its own navigation and to name the device.
 */
export function mountStore(url: string, rect: { x: number; y: number; width: number; height: number }, visible?: boolean) {
  if (!isTauri()) return Promise.resolve()
  noteStore(rect)
  // The page's own pixel ratio, so the view lands where it was measured even
  // when Windows reports another scale for the window (src-tauri placement.rs).
  // Linux uses the viewport width to include zoom on older WebKit versions too.
  return call<void>('store_mount', { url, ...rect, visible: visible ?? null, userAgent: navigator.userAgent, scale: window.devicePixelRatio || null, viewportWidth: window.innerWidth })
}

/*
 * The Store's web view has one home, the main slot, and sometimes a guest
 * spot (Settings shows kryo.to's settings in its pane). The main slot leaves
 * a way to put the view back when the guest is done.
 */
let mainPlacer: (() => void) | null = null
export function setMainPlacer(fn: (() => void) | null) {
  mainPlacer = fn
}
export function placeMainStore() {
  mainPlacer?.()
}

/**
 * The sign-in box: the Store's view see-through over the shell's own wall of
 * covers, and kryo.to's page told to leave its wall out (src-tauri lib.rs
 * `store_behind`). Resolves whether it is see-through: never on Linux, whose
 * views stay opaque, where the page keeps its own wall.
 */
let behindSent: Promise<boolean> = Promise.resolve(false)
export function setStoreBehind(on: boolean): Promise<boolean> {
  if (!isTauri()) return Promise.resolve(false)
  // One after another: calls sent together can arrive out of order, and a
  // box opened again at once (or React's double effect in development) left
  // the last word to the "off".
  behindSent = behindSent.then(() => call<boolean>('store_behind', { on }).catch(() => false))
  return behindSent
}

/**
 * Where the Store view cannot be see-through (Linux), kryo.to's sign-in page
 * draws the shell's wall itself from these inputs ("## Wall sync (site)" in
 * the design hand-off's CONTRACT.md): sent now, and again by the page script
 * on every kryo.to page load until `{ mode: 'site' }` puts the page's own
 * wall back. Null forgets it without telling the page.
 */
export type StoreWall =
  | { type: 'kryo-wall'; mode: 'sync'; covers: string[]; start: number; still: boolean; x: number; y: number; columns: number; rows: number; tile: number; gap: number; step: number; seconds: number[] }
  | { type: 'kryo-wall'; mode: 'site' }
export function setStoreWall(message: StoreWall | null) {
  if (!isTauri()) return Promise.resolve()
  return call<void>('store_wall', { message }).catch(() => {})
}

export function setStoreVisible(visible: boolean) {
  if (!isTauri()) return Promise.resolve()
  noteStore(null, visible)
  return call<void>('store_visible', { visible }).catch(() => {})
}

/**
 * Show a kryo.to page in the Store tab from anywhere in the app. The Shell owns
 * which view is on screen, so it takes this and switches to the Store first:
 * navigateCatalog alone loads the page behind whatever view is showing, which
 * is how the achievements card's Manage button seemed to do nothing.
 */
export const OPEN_STORE_EVENT = 'kryo:open-store'
export function openStorePage(path: string) {
  window.dispatchEvent(new CustomEvent<string>(OPEN_STORE_EVENT, { detail: path }))
}

/**
 * Open a section of Kryoto Desktop's Settings from anywhere in the app, and
 * with `anchor` one setting in it (lib/settings-links.ts).
 */
export const OPEN_SETTINGS_EVENT = 'kryo:open-settings'
export function openSettingsSection(section: string, anchor?: string) {
  window.dispatchEvent(new CustomEvent<string>(OPEN_SETTINGS_EVENT, { detail: anchor ? `${section}#${anchor}` : section }))
}

/** Open the setup again (Settings, General). The Shell owns its dialogs. */
export const OPEN_SETUP_EVENT = 'kryo:open-setup'
export function openSetup() {
  window.dispatchEvent(new CustomEvent(OPEN_SETUP_EVENT))
}

/** A game's page, and with `anchor` one part of it, lit (lib/settings-links.ts). */
export const OPEN_GAME_EVENT = 'kryo:open-game'
export function openGame(id: string, anchor?: string) {
  window.dispatchEvent(new CustomEvent(OPEN_GAME_EVENT, { detail: { id, anchor } }))
}

/** Big Picture, from anywhere. */
export const OPEN_BIG_PICTURE_EVENT = 'kryo:big-picture'
export function openBigPicture() {
  window.dispatchEvent(new CustomEvent(OPEN_BIG_PICTURE_EVENT))
}

/** Open the Library from anywhere. */
export const OPEN_LIBRARY_EVENT = 'kryo:open-library'
export function openLibrary() {
  window.dispatchEvent(new CustomEvent(OPEN_LIBRARY_EVENT))
}

/** Go to a kryo.to path in the Store. */
export function navigateCatalog(path: string) {
  if (!isTauri()) return Promise.resolve()
  return call<void>('navigate_catalog', { path })
}

/** Go to any http(s) address in the Store. */
export function browserNavigate(url: string) {
  if (!isTauri()) return Promise.resolve()
  return call<void>('browser_navigate', { url })
}

export function catalogUrl() {
  if (!isTauri()) return Promise.resolve(STORE_HOME)
  return call<string>('catalog_url')
}

export function controlBrowser(action: 'back' | 'forward' | 'reload' | 'stop') {
  if (!isTauri()) return Promise.resolve()
  return call<void>('control_catalog', { action })
}

/** When this app last signed the account out itself (App.tsx tells that from a sign-in that ended). */
let signedOutAt = 0
export const signedOutHereRecently = () => Date.now() - signedOutAt < 60_000

export function signOut() {
  signedOutAt = Date.now()
  if (!isTauri()) return Promise.resolve()
  return call<void>('store_sign_out')
}

export function openExternal(url: string) {
  if (!isTauri()) {
    window.open(url, '_blank', 'noopener')
    return Promise.resolve()
  }
  return call<void>('open_external', { url })
}
