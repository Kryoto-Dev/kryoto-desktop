import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { isOnline } from '@/lib/online'
import { listen } from '@tauri-apps/api/event'
import { BROWSER_HOME } from '@/lib/browser'
import type { WebNav } from '@/lib/history'
import { browserNavigate, catalogUrl, controlBrowser, isTauri } from '@/lib/window'
import { SITE_ORIGIN } from '@/lib/endpoint'
import { WAIT_SHOW_MS, WAIT_SLOW_MS, waitOver, waitsFor, type StoreWait } from '@/lib/store-wait'

/**
 * The Store's web view, as the shell sees it: where it is, whether it is
 * loading, and what went wrong.
 *
 * Kept small on purpose: this state lives at the top of the app, so every
 * change here draws the whole client again. The load bar animates inside
 * the address pill, not here, and nothing polls.
 */

export type BrowserErrorKind = 'blocked' | 'failed' | 'offline'

export interface BrowserError {
  kind: BrowserErrorKind
  message: string
  url: string
  /** The developer endpoint on this PC did not answer: its server is not running (no network can explain it). */
  local?: boolean
}

export interface BrowserPageState {
  url: string
  title: string
  loading: boolean
  /** The page's own previous and next addresses (its tab history). */
  back: string | null
  forward: string | null
  error: BrowserError | null
  /** Try again was pressed and the page has not answered yet. */
  retrying: boolean
  /** Transient shell notice (blocked link, slow load). */
  notice: string | null
  /**
   * The page itself has reported since its load began (BROWSER_STATE_SCRIPT,
   * a report with `nav`): it is a page of its own and running, not the web
   * view's error page or a load that finished with nothing drawn (KB-0404).
   */
  answered: boolean
  /**
   * Loads the view has started since the client did (each `loading: true`).
   * What reads the page for a navigation of its own goes by the loads after
   * it asked: until then the page is the one from before (KB-0404).
   */
  loads: number
  /**
   * The shell sent the Store to a page that has not come yet, and for how
   * long that has been noticeable (lib/store-wait.ts): the view still shows
   * the page before, so the shell covers it instead of showing it under
   * another tab's name.
   */
  wait: StoreWait
  /** The address being waited for. */
  waitingFor: string | null
}

/** Payload emitted by the native shell (`browser-state`). */
interface BrowserStatePayload {
  url?: string
  title?: string
  loading?: boolean
  nav?: WebNav | null
  back?: string | null
  forward?: string | null
  error?: string | null
}

interface BrowserErrorPayload {
  url?: string
  reason?: string
  local?: boolean
}

export type NavListener = (url: string, nav: WebNav) => void

const SLOW_LOAD_MS = 12000

const INITIAL_STATE: BrowserPageState = {
  url: BROWSER_HOME,
  title: '',
  loading: isTauri(),
  back: null,
  forward: null,
  error: null,
  retrying: false,
  notice: null,
  answered: false,
  loads: 0,
  wait: null,
  waitingFor: null,
}

function fatalMessage(reason: string, url: string): string {
  if (/offline|network|internet/i.test(reason)) return 'You appear to be offline.'
  if (/blocked|scheme/i.test(reason)) return 'This address was blocked.'
  if (/ssl|cert|tls/i.test(reason)) return 'The secure connection could not be verified.'
  if (url) return `Could not reach ${url}.`
  return 'The page could not be loaded.'
}

export function useBrowserPage(homeUrl: string = BROWSER_HOME) {
  const [state, setState] = useState<BrowserPageState>(INITIAL_STATE)
  const noticeTimer = useRef<number | null>(null)
  const stateRef = useRef(state)
  stateRef.current = state
  const navListeners = useRef(new Set<NavListener>())
  // The page the shell asked for and is still waiting on (lib/store-wait.ts).
  const waitTimers = useRef<number[]>([])
  const settle = useCallback(() => {
    waitTimers.current.forEach((t) => window.clearTimeout(t))
    waitTimers.current = []
    setState((current) => (current.wait || current.waitingFor ? { ...current, wait: null, waitingFor: null } : current))
  }, [])
  const waitFor = useCallback((url: string) => {
    waitTimers.current.forEach((t) => window.clearTimeout(t))
    const show = (wait: StoreWait) => () => setState((current) => (current.waitingFor === url ? { ...current, wait } : current))
    waitTimers.current = [window.setTimeout(show('opening'), WAIT_SHOW_MS), window.setTimeout(show('slow'), WAIT_SLOW_MS)]
    setState((current) => ({ ...current, wait: null, waitingFor: url }))
  }, [])

  const flashNotice = useCallback((notice: string) => {
    setState((current) => ({ ...current, notice }))
    if (noticeTimer.current) window.clearTimeout(noticeTimer.current)
    noticeTimer.current = window.setTimeout(() => setState((current) => ({ ...current, notice: null })), 6000)
  }, [])

  const applyPayload = useCallback((p: BrowserStatePayload) => {
    const waiting = stateRef.current.waitingFor
    if (waiting && waitOver(waiting, p)) settle()
    setState((current) => {
      const next: BrowserPageState = {
        ...current,
        url: p.url || current.url,
        // "Started" events carry no title; keep the old one mid-navigation.
        title: p.title || current.title,
        loading: p.loading ?? current.loading,
        back: p.nav ? (p.back ?? null) : current.back,
        forward: p.nav ? (p.forward ?? null) : current.forward,
        error: p.loading ? null : current.error,
        retrying: p.loading === false ? false : current.retrying,
        // A load starting is nobody's answer yet; the page's own report is.
        answered: p.loading ? false : p.nav ? true : current.answered,
        loads: p.loading ? current.loads + 1 : current.loads,
      }
      const same =
        next.url === current.url &&
        next.title === current.title &&
        next.loading === current.loading &&
        next.back === current.back &&
        next.forward === current.forward &&
        next.error === current.error &&
        next.retrying === current.retrying &&
        next.answered === current.answered &&
        next.loads === current.loads
      return same ? current : next
    })
    if (p.nav && p.url) navListeners.current.forEach((l) => l(p.url!, p.nav!))
  }, [settle])

  /* ── Slow-load hint ── */
  useEffect(() => {
    if (!isTauri() || !state.loading) return
    const t = window.setTimeout(() => flashNotice(`Still loading ${stateRef.current.waitingFor ?? stateRef.current.url}. Esc stops it.`), SLOW_LOAD_MS)
    return () => window.clearTimeout(t)
  }, [state.loading, flashNotice])

  useEffect(() => {
    if (!isTauri()) return
    let cancelled = false
    const stops: Array<() => void> = []
    const keep = (p: Promise<() => void>) => void p.then((stop) => (cancelled ? stop() : stops.push(stop)))
    keep(listen<BrowserStatePayload>('browser-state', (e) => applyPayload(e.payload)))
    keep(
      listen<BrowserErrorPayload>('browser-error', (event) => {
        const url = event.payload.url ?? stateRef.current.url
        const reason = event.payload.reason ?? 'Navigation was blocked.'
        settle()
        if (/^blocked|^unsupported/i.test(reason)) return flashNotice(`${reason} ${url}`.trim())
        setState((current) => ({ ...current, loading: false, retrying: false, error: { kind: 'failed', message: fatalMessage(reason, url), url } }))
      }),
    )
    // kryo.to's address loaded something that is not Kryoto: a network's block
    // page, or the web view's own error page (src-tauri lib.rs
    // `watch_store_is_kryoto`). The shell's own screen goes over it; the next
    // load clears it.
    keep(
      listen<BrowserErrorPayload>('store-unreached', (event) => {
        const url = event.payload.url ?? stateRef.current.url
        settle()
        // A developer endpoint on this PC that is not running is no network's doing.
        const local = event.payload.local === true
        setState((current) => ({ ...current, loading: false, retrying: false, error: { kind: local ? 'failed' : 'blocked', message: event.payload.reason ?? 'kryo.to did not load.', url, local } }))
      }),
    )
    // Where the view already is (the window was reloaded).
    void catalogUrl()
      .then((url) => !cancelled && url && setState((c) => (c.url === url ? c : { ...c, url })))
      .catch(() => {})
    return () => {
      cancelled = true
      stops.forEach((stop) => stop())
    }
  }, [applyPayload, flashNotice, settle])

  useEffect(
    () => () => {
      if (noticeTimer.current) window.clearTimeout(noticeTimer.current)
      waitTimers.current.forEach((t) => window.clearTimeout(t))
    },
    [],
  )

  const navigate = useCallback(
    (url: string) => {
      setState((current) => ({ ...current, loading: true, error: null, notice: null }))
      if (!isTauri()) return
      if (!isOnline()) {
        settle()
        setState((current) => ({ ...current, loading: false, retrying: false, error: { kind: 'offline', message: 'You appear to be offline.', url } }))
        return
      }
      // Until its page comes the view shows the one before: the shell covers
      // that rather than wait on kryo.to with the wrong page up.
      if (waitsFor(url, SITE_ORIGIN)) waitFor(url)
      else settle()
      void browserNavigate(url).catch((error: unknown) => {
        settle()
        const message = typeof error === 'string' ? error : error instanceof Error ? error.message : 'Navigation failed.'
        if (/offline/i.test(message)) {
          setState((current) => ({ ...current, loading: false, retrying: false, error: { kind: 'offline', message, url } }))
        } else if (/block|invalid|unsupported/i.test(message)) {
          setState((current) => ({ ...current, loading: false, retrying: false }))
          flashNotice(message)
        } else {
          setState((current) => ({ ...current, loading: false, retrying: false, error: { kind: 'failed', message: fatalMessage(message, url), url } }))
        }
      })
    },
    [flashNotice, settle, waitFor],
  )

  const actions = useMemo(
    () => ({
      navigate,
      /** The page's own back and forward: instant, from its cache. */
      back: () => void controlBrowser('back'),
      forward: () => void controlBrowser('forward'),
      reload: () => {
        setState((current) => ({ ...current, loading: true, error: null }))
        void controlBrowser('reload')
      },
      stop: () => {
        settle()
        setState((current) => ({ ...current, loading: false }))
        void controlBrowser('stop')
      },
      retry: () => {
        setState((current) => ({ ...current, retrying: true }))
        navigate(stateRef.current.error?.url || stateRef.current.waitingFor || stateRef.current.url || homeUrl)
      },
      /** Hear each change of address the page reports, with how it happened. */
      onNav: (fn: NavListener) => {
        navListeners.current.add(fn)
        return () => void navListeners.current.delete(fn)
      },
    }),
    [navigate, homeUrl, settle],
  )

  return { state, actions }
}
