import { useEffect, useState, useSyncExternalStore } from 'react'
import { call, isTauri, on } from '@/lib/bridge'
import { accountFetch } from '@/lib/friends'

/**
 * Pinned sites: websites kept one click away, opened inside Kryoto in a view
 * of their own (src-tauri/src/sites.rs, which keeps the list in sites.json
 * and checks it again). Fluxer as the chat is the same kind of view, with the
 * fixed id `fluxer`. Signed in, the list and the chat choice follow the
 * account (kryo.to `/api/account/ui-preferences`, accounts/0135).
 */

export type PinnedSite = { id: string; url: string; title: string }
export type ChatProvider = 'kryoto' | 'fluxer'
export type SitesFile = {
  pinned: PinnedSite[]
  /** The suggestions were offered. */
  started: boolean
  /** "Block ads on YouTube and Twitch". */
  blockAds: boolean
  chatProvider: ChatProvider
  player: [number, number, number, number] | null
  changedAt: number
}

export type SiteState = { id: string; url: string; title: string; loading: boolean; canBack: boolean; canForward: boolean; badge: number | null }
export type SiteAsk = { id: string; kind: 'download' | 'window' | 'link'; url: string }
export type PlayerState = { open: boolean; title: string; page: string; chatAvailable: boolean; chat: boolean; clickThrough: boolean; muted: boolean; volume: number; paused: boolean; controls: boolean }

export const MAX_PINNED = 24
export const FLUXER_ID = 'fluxer'
export const FLUXER_APP = 'https://web.fluxer.app/'
/** Kryoto's own web chat: on a Kryoto account with chat, its link opens the app's own chat instead. */
export { KRYOTO_CHAT_HOST } from './site-address'
import { KRYOTO_CHAT_HOST, siteName } from './site-address'

/**
 * Offered the first time the list opens. Fluxer is Kryoto's community; YouTube
 * and Twitch get the mini player; PCGamingWiki has the fix or setting for
 * nearly every PC game, ProtonDB how a game runs on Linux, both handy in the
 * overlay mid-game.
 */
export const SUGGESTED: readonly { url: string; title: string }[] = [
  { url: FLUXER_APP, title: 'Fluxer' },
  { url: `https://${KRYOTO_CHAT_HOST}/`, title: 'Kryoto chat' },
  { url: 'https://www.youtube.com/', title: 'YouTube' },
  { url: 'https://www.twitch.tv/', title: 'Twitch' },
  { url: 'https://www.pcgamingwiki.com/', title: 'PCGamingWiki' },
  { url: 'https://www.protondb.com/', title: 'ProtonDB' },
  { url: 'https://www.reddit.com/r/kryoto/', title: 'r/kryoto' },
]

const EMPTY: SitesFile = { pinned: [], started: false, blockAds: true, chatProvider: 'kryoto', player: null, changedAt: 0 }

export { isFluxer, isKryotoChat, isMedia, monogram, siteAddress, siteName } from './site-address'

const newId = () => `s${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`.slice(0, 24)

// ------------------------------------------------------------------ the list

let file: SitesFile = EMPTY
let loaded = false
const listeners = new Set<() => void>()
const emit = () => listeners.forEach((l) => l())
const set = (next: SitesFile) => {
  file = next
  loaded = true
  emit()
}

function load() {
  if (loaded) return
  loaded = true
  void call<SitesFile>('sites_get').then(set).catch(() => {})
  void on<SitesFile>('sites-changed', set).catch(() => {})
}

/** The pinned list and its switches, the same in every part of the app. */
export function useSites(): SitesFile {
  load()
  return useSyncExternalStore(
    (fn) => {
      listeners.add(fn)
      return () => listeners.delete(fn)
    },
    () => file,
  )
}

/** Save a change on this PC, and on the account when signed in. */
export async function saveSites(change: Partial<SitesFile>, account = true): Promise<SitesFile> {
  const next: SitesFile = { ...file, ...change, changedAt: Date.now() }
  const saved = await call<SitesFile>('sites_save', { file: next })
  set(saved)
  if (account && signedIn) {
    if ('pinned' in change) unsent.pinnedSites = saved.pinned
    if ('chatProvider' in change) unsent.chatProvider = saved.chatProvider
    keepUnsent()
    void sendChanges().catch(() => {})
  }
  return saved
}

/**
 * Changes the account does not have yet: sent again with the next sync when a
 * send failed. Kept on this PC too, per account: Kryoto closed before they
 * went would otherwise take the account's older list for the newer one.
 */
let unsent: Record<string, unknown> = {}
let unsentKey: string | null = null
function keepUnsent() {
  if (!unsentKey) return
  try {
    if (Object.keys(unsent).length) localStorage.setItem(unsentKey, JSON.stringify(unsent))
    else localStorage.removeItem(unsentKey)
  } catch {
    // No storage: they last until Kryoto closes.
  }
}
function keptUnsent(key: string): Record<string, unknown> {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(key) ?? 'null')
    return kept && typeof kept === 'object' && !Array.isArray(kept) ? (kept as Record<string, unknown>) : {}
  } catch {
    return {}
  }
}
async function sendChanges() {
  if (!Object.keys(unsent).length) return
  const body = unsent
  const key = unsentKey
  unsent = {}
  try {
    await accountFetch({ method: 'PATCH', path: '/api/account/ui-preferences', body })
    if (key === unsentKey) keepUnsent()
  } catch (e) {
    // Never into another account's changes.
    if (key === unsentKey) unsent = { ...body, ...unsent }
    throw e
  }
}

export const pinSite = (url: string, title: string) => {
  if (file.pinned.some((s) => s.url.replace(/\/$/, '') === url.replace(/\/$/, ''))) return Promise.resolve(file)
  return saveSites({ pinned: [...file.pinned, { id: newId(), url, title: title.trim().slice(0, 60) || siteName(url) }].slice(0, MAX_PINNED), started: true })
}
export const unpinSite = (id: string) => saveSites({ pinned: file.pinned.filter((s) => s.id !== id) })
export const renameSite = (id: string, title: string) =>
  saveSites({ pinned: file.pinned.map((s) => (s.id === id ? { ...s, title: title.trim().slice(0, 60) || siteName(s.url) } : s)) })
export function moveSite(id: string, by: -1 | 1) {
  const list = [...file.pinned]
  const at = list.findIndex((s) => s.id === id)
  const to = at + by
  if (at < 0 || to < 0 || to >= list.length) return Promise.resolve(file)
  ;[list[at], list[to]] = [list[to]!, list[at]!]
  return saveSites({ pinned: list })
}
export const setChatProvider = (chatProvider: ChatProvider) => saveSites({ chatProvider })
export const setBlockMediaAds = (blockAds: boolean) => saveSites({ blockAds }, false)

/** The address a pinned id opens; Fluxer as the chat is always there. */
export function siteById(id: string): PinnedSite | null {
  if (id === FLUXER_ID) return { id, url: FLUXER_APP, title: 'Fluxer' }
  return file.pinned.find((s) => s.id === id) ?? null
}

// ------------------------------------------------------------ the account

let signedIn = false
/** At most this often: the window coming to the front asks too. */
const SYNC_EVERY = 60_000

/**
 * Signed in, the account's copy wins when it has one (another device saved
 * it); with none yet, this PC's list goes up. Called by the shell when the
 * account is known, and it looks again when the window comes to the front, so
 * a change on the phone is here without a restart.
 */
export function useSitesAccountSync(username: string | null) {
  useEffect(() => {
    signedIn = !!username
    unsentKey = username ? `kryoto:sites-unsent:${username.toLowerCase()}` : null
    unsent = unsentKey ? keptUnsent(unsentKey) : {}
    if (!username || !isTauri()) return
    let cancelled = false
    let last = 0
    const run = async () => {
      last = Date.now()
      await sendChanges()
      const data = await accountFetch({ method: 'GET', path: '/api/account/ui-preferences' })
      const prefs = (data.preferences ?? null) as { pinnedSites?: PinnedSite[] | null; chatProvider?: ChatProvider | null } | null
      // Changed here while it was asked: that change is the newer one.
      if (cancelled || !prefs || Object.keys(unsent).length) return
      const change: Partial<SitesFile> = {}
      const push: Record<string, unknown> = {}
      if (Array.isArray(prefs.pinnedSites)) {
        if (JSON.stringify(prefs.pinnedSites) !== JSON.stringify(file.pinned)) Object.assign(change, { pinned: prefs.pinnedSites, started: true })
      } else if (prefs.pinnedSites === null && file.started) push.pinnedSites = file.pinned
      if (prefs.chatProvider === 'kryoto' || prefs.chatProvider === 'fluxer') {
        if (prefs.chatProvider !== file.chatProvider) change.chatProvider = prefs.chatProvider
      } else if (file.chatProvider !== 'kryoto') push.chatProvider = file.chatProvider
      if (Object.keys(change).length) await saveSites(change, false)
      if (Object.keys(push).length) await accountFetch({ method: 'PATCH', path: '/api/account/ui-preferences', body: push })
    }
    // The Store's page carries the account's requests: give it a moment to load.
    const timer = window.setTimeout(() => void run().catch(() => {}), 4000)
    const again = () => {
      if (last && Date.now() - last > SYNC_EVERY) void run().catch(() => {})
    }
    window.addEventListener('focus', again)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
      window.removeEventListener('focus', again)
    }
  }, [username])
}

/** Which Fluxer account is linked to the Kryoto account, if any (kryo.to Settings, Connections). */
export async function linkedFluxer(): Promise<{ name: string } | null | undefined> {
  try {
    const data = await accountFetch({ method: 'GET', path: '/api/account/connections' })
    const f = data.fluxer as { username?: string | null; name?: string } | null | undefined
    if (!f) return null
    return { name: f.username || f.name || '' }
  } catch {
    return undefined
  }
}

/**
 * The kryo.to page that links a Fluxer account to the signed-in Kryoto account.
 * Its button, not the sign-in's own address: that one, opened in a browser
 * signed in as nobody, would make a second account instead of linking this one.
 */
export const FLUXER_LINK_PATH = '/settings#connections'

// -------------------------------------------------------------- the views

const states = new Map<string, SiteState>()
const stateListeners = new Set<() => void>()
let statesLoaded = false
let statesVersion = 0
function loadStates() {
  if (statesLoaded) return
  statesLoaded = true
  const put = (s: SiteState) => {
    states.set(s.id, s)
    statesVersion++
    stateListeners.forEach((l) => l())
  }
  void call<SiteState[]>('site_states').then((all) => all.forEach(put)).catch(() => {})
  void on<SiteState>('site-state', put).catch(() => {})
  void on<string>('site-closed', (id) => {
    states.delete(id)
    statesVersion++
    stateListeners.forEach((l) => l())
  }).catch(() => {})
}

/** What site `id`'s view shows now (address, title, loading, unread). */
export function useSiteState(id: string | null): SiteState | null {
  loadStates()
  useSyncExternalStore(
    (fn) => {
      stateListeners.add(fn)
      return () => stateListeners.delete(fn)
    },
    () => statesVersion,
  )
  return id ? (states.get(id) ?? null) : null
}

/** The site that should be on screen now: a view that took a moment to make must not come up over the page after it. */
let wanted: string | null = null
export async function siteMount(id: string, url: string, rect: { x: number; y: number; width: number; height: number }) {
  if (!isTauri()) return
  wanted = id
  const first = starts.get(id) ?? url
  starts.delete(id)
  await call<void>('site_mount', { id, url: first, ...rect, visible: true, scale: window.devicePixelRatio || null, viewportWidth: window.innerWidth })
  if (wanted !== id) await siteShow(wanted)
}
export const siteShow = (id: string | null) => {
  wanted = id
  return isTauri() ? call<void>('site_show', { id }).catch(() => {}) : Promise.resolve()
}
const starts = new Map<string, string>()
/** Open site `id` on this page of it: at once when it is open, else as its first page. Fluxer stays where it is: a call may be on. */
export function siteStartAt(id: string, url: string) {
  starts.set(id, url)
  if (id === FLUXER_ID) return
  void siteNavigate(id, url).then(() => starts.delete(id)).catch(() => {})
}
export const siteNavigate = (id: string, url: string) => call<void>('site_navigate', { id, url })
export const siteAction = (id: string, action: 'back' | 'forward' | 'reload' | 'stop') => call<void>('site_action', { id, action }).catch(() => {})
export const siteClose = (id: string) => call<void>('site_close', { id }).catch(() => {})
export const siteMute = (id: string, muted: boolean) => call<void>('site_mute', { id, muted }).catch(() => {})
export const siteOpenOutside = (url: string) => call<void>('site_open_outside', { url })
export const sitePopOut = (id: string) => call<void>('site_pop_out', { id })
export const playerSource = (url: string) => (isTauri() ? call<{ url: string } | null>('player_source', { url }).catch(() => null) : Promise.resolve(null))
export const playerOpen = (url: string, title?: string) => call<void>('player_open', { url, title: title ?? null, at: null })
export const playerClose = () => call<void>('player_close').catch(() => {})
export const playerControl = (action: string, value?: number) => call<void>('player_control', { action, value: value ?? null }).catch(() => {})

/** The mini player, as it is now. */
export function usePlayer(): PlayerState | null {
  const [state, setState] = useState<PlayerState | null>(null)
  useEffect(() => {
    if (!isTauri()) return
    let stop: (() => void) | undefined
    let gone = false
    void call<PlayerState>('player_state').then(setState).catch(() => {})
    void on<PlayerState>('player-state', setState).then((fn) => (gone ? fn() : (stop = fn)))
    return () => {
      gone = true
      stop?.()
    }
  }, [setState])
  return state
}

