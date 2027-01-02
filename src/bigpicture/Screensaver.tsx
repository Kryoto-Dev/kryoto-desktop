import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { call, on } from '@/lib/bridge'
import { callState, subscribe as onCall } from '@/lib/calls'
import { useDownloads } from '@/lib/downloads'
import type { LibraryGame } from '@/lib/library'
import { useHideAdult, useShowAdult } from '@/lib/adult'
import { coverScreen, isTauri } from '@/lib/window'
import { dialogCount } from '@/ui/dialog-focus'
import { DEFAULT_SAVER, SAVER_IDS, type SaverId } from './screensavers'
import { SaverCanvas } from './screensavers/SaverCanvas'
import { saverInfo, stageFor } from './screensavers/info'
import { lastPlayedTitle, saverTitles } from './screensavers/titles'
import { SaverInfo } from './SaverInfo'
import { useT } from '@/i18n'

/**
 * The screensavers (suggestion #107): after a few minutes with no button,
 * key, click or pointer, in Big Picture (on by default) or in the normal
 * window (off until the player turns it on, owner 2026-12-21), one of
 * Kryoto's screensavers plays over the whole screen (screensavers/: Mark, the default, Clock, Field, Snake, or all
 * of them in turn), with the information the player picked around it
 * (SaverInfo.tsx: the time, downloads, updates, friends, the game played
 * last, what is new in the store). Any input leaves it, and only wakes the
 * screen: that press does nothing else.
 *
 * It is drawn in the reader's theme: its colours, light or dark, and the
 * design's cards and case. The window goes full screen for it (Big Picture
 * already is; "Show it now" in Settings is not), on whichever monitor the
 * window is on, and back as it was after.
 *
 * Kept light and screen-safe: at most 20 frames a second, nothing drawn while
 * the window is hidden (KB-0012), and everything lit keeps moving a little,
 * so nothing sits on the same pixels. Never while a game runs, a video plays
 * (here or in the Store), a call is on or ringing, a menu is open, or a
 * download has failed since it started watching; downloads carry on under it.
 * In the normal window, only while that window is the one in use: never over
 * another program, minimized or in the tray (src-tauri idle_saver.rs). A
 * dialog left open there stays as it is under it; in Big Picture a question
 * keeps it away. Settings >
 * Display & sound, Screensaver (settings/ScreensaverSection.tsx), turns each
 * on or off, changes each wait, picks one and what it shows, and shows it at
 * once.
 */

const ON_KEY = 'kryo:bp-screensaver'
const WAIT_KEY = 'kryo:bp-screensaver-minutes'
const WHICH_KEY = 'kryo:bp-screensaver-variant'
export const SCREENSAVER_WAITS = [2, 5, 10, 20] as const
const DEFAULT_WAIT = 5
/** The normal window's: off until turned on, and a longer wait (owner, 2026-12-21). */
const IDLE_ON_KEY = 'kryo:idle-screensaver'
const IDLE_WAIT_KEY = 'kryo:idle-screensaver-minutes'
export const IDLE_WAITS = [5, 10, 20, 30] as const
const DEFAULT_IDLE_WAIT = 10
/** Full screen, at most this many frames a second (KB-0012). */
const FPS = 20
/** How often the idle time is looked at. */
const CHECK_MS = 5_000
/** How often the normal window's looks whether its window is still the one in use. */
const FRONT_MS = 2_000
/** Input this soon after it starts is the press that started it ("Show it now"), not someone coming back. */
const SETTLE_MS = 600

function read(key: string): string | null {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}
function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value)
  } catch {
    /* storage unavailable: the default again next time */
  }
}

/** On by default, like Big Picture's sounds. */
export function screensaverOn(): boolean {
  return read(ON_KEY) !== 'off'
}
export function setScreensaverOn(on: boolean) {
  write(ON_KEY, on ? 'on' : 'off')
}
/** Minutes without input before it starts. */
export function screensaverWait(): number {
  const n = Number(read(WAIT_KEY))
  return (SCREENSAVER_WAITS as readonly number[]).includes(n) ? n : DEFAULT_WAIT
}
export function setScreensaverWait(minutes: number) {
  write(WAIT_KEY, String(minutes))
}
/** The normal window's screensaver: off unless turned on. */
export function idleSaverOn(): boolean {
  return read(IDLE_ON_KEY) === 'on'
}
export function setIdleSaverOn(on: boolean) {
  write(IDLE_ON_KEY, on ? 'on' : 'off')
}
export function idleSaverWait(): number {
  const n = Number(read(IDLE_WAIT_KEY))
  return (IDLE_WAITS as readonly number[]).includes(n) ? n : DEFAULT_IDLE_WAIT
}
export function setIdleSaverWait(minutes: number) {
  write(IDLE_WAIT_KEY, String(minutes))
}

/** A video playing in this window, or an embedded player, which cannot be asked (the Store tells its own: `media` below). */
function videoPlaying(): boolean {
  if (document.querySelector('iframe')) return true
  for (const v of document.querySelectorAll('video')) if (!v.paused && !v.ended) return true
  return false
}

/** What the page cannot see itself (src-tauri/src/idle_saver.rs). */
type IdleNow = { front: boolean; quietMs: number | null; sound: boolean }
const NOT_IDLE: IdleNow = { front: false, quietMs: null, sound: false }
const idleNow = (): Promise<IdleNow> =>
  isTauri() ? call<IdleNow>('idle_saver_now').catch(() => NOT_IDLE) : Promise.resolve({ front: true, quietMs: null, sound: false })

/** A call in this window: ringing, being made or on. */
function useInCall(): boolean {
  const [calling, setCalling] = useState(() => callState().phase !== 'idle')
  useEffect(() => {
    return onCall((s) => setCalling(s.phase !== 'idle'))
  }, [])
  return calling
}

/** Which one plays: Mark unless another was picked (a choice that no longer exists, like Rain from the previews, is Mark again). */
export function screensaverVariant(): SaverId {
  const v = read(WHICH_KEY)
  return (SAVER_IDS as readonly string[]).includes(v ?? '') ? (v as SaverId) : DEFAULT_SAVER
}
export function setScreensaverVariant(id: SaverId) {
  write(WHICH_KEY, id)
}

/** The titles a screensaver may show, and the one played last: none hidden, adult only if shown. */
export function useSaverTitles(games: readonly LibraryGame[]) {
  const show = useShowAdult()
  const hide = useHideAdult()
  return useMemo(
    () => ({ titles: saverTitles(games, { show, hide }), lastPlayed: lastPlayedTitle(games, { show, hide }) }),
    [games, show, hide],
  )
}

/**
 * Watches for the player leaving the app alone and shows the screensaver.
 * `place` says which setting it follows: Big Picture's, or the normal
 * window's. `media`: something plays in the Store. `onShown` tells the shell,
 * which takes the Store's layer down under it.
 */
export function Screensaver({
  games,
  running,
  place = 'bigpicture',
  media = false,
  onShown,
  onFriends,
}: {
  games: readonly LibraryGame[]
  running: boolean
  place?: 'bigpicture' | 'window'
  media?: boolean
  onShown?: (shown: boolean) => void
  onFriends?: () => void
}) {
  const [shown, setShown] = useState(false)
  const lastInput = useRef(Date.now())
  const { list: downloads } = useDownloads()
  // Failures already there when it started watching were seen; a new one needs
  // looking at, and keeps it away (or ends it) until the player is back.
  const failedBefore = useRef<Set<string> | null>(null)
  if (failedBefore.current === null && downloads.length) failedBefore.current = new Set(downloads.filter((d) => d.status === 'failed').map((d) => d.id))
  const newFailure = downloads.some((d) => d.status === 'failed' && !failedBefore.current?.has(d.id))
  const calling = useInCall()
  const blocked = running || newFailure || media || calling
  const blockedRef = useRef(false)
  blockedRef.current = running || media || calling
  const downloadsRef = useRef(downloads)
  downloadsRef.current = downloads
  // The player came back after a failure: they have seen it, and it no longer
  // keeps the screensaver away (the normal window's watches all session long).
  const back = useRef(false)
  const told = useRef(onShown)
  told.current = onShown
  useEffect(() => {
    if (!shown) return
    told.current?.(true)
    // Also when this goes away under it (Big Picture opening): the Store must come back.
    return () => told.current?.(false)
  }, [shown])

  // Watching for input, and starting once it has been quiet long enough.
  useEffect(() => {
    const turnedOn = place === 'window' ? idleSaverOn : screensaverOn
    const minutes = place === 'window' ? idleSaverWait : screensaverWait
    const touched = () => {
      lastInput.current = Date.now()
      back.current = true
    }
    const events = ['keydown', 'pointerdown', 'pointermove', 'wheel', 'touchstart'] as const
    events.forEach((e) => window.addEventListener(e, touched, { capture: true, passive: true }))
    const stops: (() => void)[] = []
    let cancelled = false
    const keep = (fn: () => void) => (cancelled ? fn() : stops.push(fn))
    void on('pad-button', touched).then(keep)
    // A stick at rest still drifts a little: only a real push counts.
    void on<{ lx: number; ly: number; rx: number; ry: number }>('pad-axes', (a) => {
      if (Math.max(Math.abs(a.lx), Math.abs(a.ly), Math.abs(a.rx), Math.abs(a.ry)) > 0.35) touched()
    }).then(keep)
    // Someone in the Store, whose web view has the input to itself.
    if (place === 'window') void on('store-input', touched).then(keep)
    let asking = false
    const start = async () => {
      if (place !== 'window') return setShown(true)
      if (asking) return
      asking = true
      const quietSince = lastInput.current
      const now = await idleNow()
      asking = false
      // Input came, or a game started, while it asked.
      if (cancelled || blockedRef.current || lastInput.current !== quietSince) return
      const wait = minutes() * 60_000
      if (!now.front || now.sound) lastInput.current = Date.now()
      else if (now.quietMs !== null && now.quietMs < wait) lastInput.current = Date.now() - now.quietMs
      else setShown(true)
    }
    // Read each time: Settings turns it on or changes the wait without a restart.
    const check = window.setInterval(() => {
      const failed = downloadsRef.current.filter((d) => d.status === 'failed').map((d) => d.id)
      if (back.current || failedBefore.current === null) {
        failedBefore.current = new Set(failed)
        back.current = false
      }
      const fresh = failed.some((id) => !failedBefore.current?.has(id))
      const busy =
        !turnedOn() ||
        blockedRef.current ||
        fresh ||
        (place === 'bigpicture' && dialogCount() > 0) ||
        // One is up already: this one, or Settings' "Show it now".
        !!document.querySelector('[data-kryo-float], [data-screensaver]') ||
        document.hidden ||
        videoPlaying()
      if (busy) lastInput.current = Date.now()
      else if (Date.now() - lastInput.current >= minutes() * 60_000) void start()
    }, CHECK_MS)
    return () => {
      cancelled = true
      events.forEach((e) => window.removeEventListener(e, touched, { capture: true }))
      stops.forEach((f) => f())
      window.clearInterval(check)
    }
  }, [place])

  // Something that needs the player ends it at once.
  useEffect(() => {
    if (blocked) setShown(false)
  }, [blocked])

  // Another program came in front, or the window was minimized or closed to
  // the tray, by a press the page never got: the window goes back to how it was.
  useEffect(() => {
    if (!shown || place !== 'window') return
    let over = false
    const timer = window.setInterval(() => {
      void idleNow().then((now) => {
        if (over || now.front) return
        lastInput.current = Date.now()
        setShown(false)
      })
    }, FRONT_MS)
    return () => {
      over = true
      window.clearInterval(timer)
    }
  }, [shown, place])

  if (!shown) return null
  return (
    <Saver
      games={games}
      onFriends={onFriends}
      onWake={() => {
        lastInput.current = Date.now()
        setShown(false)
      }}
    />
  )
}

/**
 * The rest of the press that woke it: the mouse coming up over a button behind,
 * the click that makes, or a held Escape repeating, must not reach the app
 * either. Until the press is let go, two seconds at most.
 */
function swallowRest() {
  const events = ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'auxclick', 'contextmenu', 'keydown', 'keyup'] as const
  const stop = () => {
    window.clearTimeout(limit)
    events.forEach((k) => window.removeEventListener(k, eat, { capture: true }))
  }
  const eat = (e: Event) => {
    // A new press, not the rest of the old one.
    if ((e.type === 'keydown' && !(e as KeyboardEvent).repeat) || e.type === 'pointerdown') return stop()
    e.preventDefault()
    e.stopImmediatePropagation()
    // The click and the menu come right after the press is let go.
    if (e.type === 'keyup' || e.type === 'pointerup') {
      window.clearTimeout(limit)
      limit = window.setTimeout(stop, 50)
    }
  }
  let limit = window.setTimeout(stop, 2_000)
  events.forEach((k) => window.addEventListener(k, eat, { capture: true }))
}

/**
 * The screensaver itself, full screen over everything, until any input.
 * Big Picture shows it when left alone; Settings' "Show it now" shows it at
 * once, with the one picked there.
 */
export function Saver({
  games,
  onWake,
  onFriends,
  variant,
}: {
  games: readonly LibraryGame[]
  onWake: () => void
  /** A click or tap on the Friends card wakes it there: to Friends. */
  onFriends?: () => void
  variant?: SaverId
}) {
  const t = useT()
  const box = useRef<HTMLDivElement | null>(null)
  const wake = useRef(onWake)
  wake.current = onWake
  const friends = useRef(onFriends)
  friends.current = onFriends
  const { titles, lastPlayed } = useSaverTitles(games)
  const [id] = useState<SaverId>(() => variant ?? screensaverVariant())
  const [info] = useState(saverInfo)
  const [stage] = useState(() => stageFor(info))
  // With Shuffle, the one whose turn it is: the information leaves the time out while Clock shows it.
  const [showing, setShowing] = useState<SaverId>(id)

  // The whole screen: full screen while it shows, unless the window already
  // was (Big Picture), and as it was afterwards.
  useEffect(() => coverScreen(), [])

  // Any input wakes it, and that input goes nowhere else: Escape or B must
  // not also leave Big Picture, A must not also open a game.
  useEffect(() => {
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null
    box.current?.focus({ preventScroll: true })
    const opened = performance.now()
    const settled = () => performance.now() - opened > SETTLE_MS
    const start = { x: -1, y: -1 }
    // The names on the Friends card are not links to profiles: any click
    // wakes the screensaver, so a link could never be followed. The card as a
    // whole takes you to Friends instead, where every name links. The owner's
    // exception to the profile-link rule, for the screensaver only (2026-12-21).
    const onFriendsCard = (e: Event) => {
      if (!(e instanceof PointerEvent) || e.type !== 'pointerdown') return false
      const card = box.current?.querySelector('[data-saver-friends]')?.getBoundingClientRect()
      return !!card && e.clientX >= card.left && e.clientX <= card.right && e.clientY >= card.top && e.clientY <= card.bottom
    }
    const swallow = (e: Event) => {
      e.preventDefault()
      e.stopImmediatePropagation()
      if (!settled()) return
      if (friends.current && onFriendsCard(e)) friends.current()
      swallowRest()
      wake.current()
    }
    const moved = (e: PointerEvent) => {
      // A mouse that only settles is not someone coming back.
      if (start.x < 0 || !settled()) return void Object.assign(start, { x: e.clientX, y: e.clientY })
      if (Math.abs(e.clientX - start.x) + Math.abs(e.clientY - start.y) > 6) wake.current()
    }
    const keys = ['keydown', 'pointerdown', 'wheel'] as const
    const pad = ['kryo-pad-back', 'kryo-pad-confirm', 'kryo-pad-tab', 'kryo-pad-leave', 'kryo-pad-guide'] as const
    // Not passive: the wheel that wakes it must not also scroll what is behind.
    keys.forEach((k) => window.addEventListener(k, swallow, { capture: true, passive: false }))
    pad.forEach((k) => window.addEventListener(k, swallow, { capture: true }))
    window.addEventListener('pointermove', moved, { capture: true })
    const stops: (() => void)[] = []
    let cancelled = false
    const keep = (fn: () => void) => (cancelled ? fn() : stops.push(fn))
    void on('pad-button', () => settled() && wake.current()).then(keep)
    void on<{ lx: number; ly: number; rx: number; ry: number }>('pad-axes', (a) => {
      if (settled() && Math.max(Math.abs(a.lx), Math.abs(a.ly), Math.abs(a.rx), Math.abs(a.ry)) > 0.5) wake.current()
    }).then(keep)
    return () => {
      cancelled = true
      keys.forEach((k) => window.removeEventListener(k, swallow, { capture: true }))
      pad.forEach((k) => window.removeEventListener(k, swallow, { capture: true }))
      window.removeEventListener('pointermove', moved, { capture: true })
      stops.forEach((f) => f())
      if (before?.isConnected) before.focus({ preventScroll: true })
    }
  }, [])

  // On the body: a page that moves (Settings slides in) would otherwise hold it inside its own box.
  return createPortal(
    <div
      ref={box}
      role="dialog"
      aria-modal="true"
      aria-label={t('bigpicture.screensaver.label')}
      tabIndex={-1}
      data-screensaver={id}
      // A controller's A clicks what has focus (lib/pad-nav.ts): this.
      onClick={() => wake.current()}
      className="kryo-fade fixed inset-0 z-[950] cursor-none overflow-hidden bg-background text-foreground outline-none"
    >
      <SaverCanvas id={id} fps={FPS} titles={titles} lastPlayed={lastPlayed} stage={stage} onShowing={setShowing} />
      {stage ? <SaverInfo games={games} info={info} clock={showing === 'clock'} /> : null}
    </div>,
    document.body,
  )
}
