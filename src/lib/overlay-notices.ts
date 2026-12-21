import { useEffect, useRef } from 'react'
import { call, on } from '@/lib/bridge'
import { settingsApi } from '@/lib/settings'
import type { Notice } from '@/lib/downloads'
import type { Friend, FriendsState } from '@/hooks/useFriends'

/**
 * Notices over a game (experimental, with the Kryoto Overlay; src-tauri
 * overlay_notices.rs). The native side decides where each one goes: over the
 * game in front, in place of the system's toast, or the system's toast as
 * before. This file only says what each notice is about, and keeps the main
 * window quiet while the overlay speaks for it.
 */

/** The overlay's key (screenshots/windows.rs `COMPANION_KEY`). */
export const OVERLAY_KEY = 'Ctrl+Shift+Tab'

/** What a notice is about, as Settings lets the player choose them. */
export type NoticeKind =
  | 'achievement'
  | 'message'
  | 'friendRequest'
  | 'friendOnline'
  | 'friendPlaying'
  | 'call'
  | 'download'
  | 'screenshot'
  | 'site'
  | 'controller'
  | 'other'

/** The kinds in the order Settings lists them. */
export const NOTICE_KINDS: NoticeKind[] = ['achievement', 'message', 'call', 'friendRequest', 'friendOnline', 'friendPlaying', 'download', 'screenshot', 'site', 'controller', 'other']

export type OverlayNoticeSettings = {
  on: boolean
  sound: boolean
  /** Do not disturb: nothing over games but calls (overlay_notices.rs). Changed only by `setQuiet`. */
  quiet: boolean
  /** Its key over a game. */
  quietKey: string
} & Record<Exclude<NoticeKind, 'other'> | 'other', boolean>

/** Do not disturb's key unless the player picks another (overlay_notices.rs `QUIET_KEY`). */
export const QUIET_KEY = 'Ctrl+Shift+D'

export const DEFAULT_OVERLAY_NOTICES: OverlayNoticeSettings = {
  on: false,
  sound: false,
  quiet: false,
  quietKey: QUIET_KEY,
  achievement: true,
  message: true,
  friendRequest: true,
  friendOnline: true,
  friendPlaying: true,
  call: true,
  download: true,
  screenshot: true,
  site: true,
  controller: true,
  other: true,
}

/** An app notice's kind, read from the sound it carries (downloads.rs `Notice`). */
export function kindOfNotice(n: Pick<Notice, 'sound'>): NoticeKind {
  switch (n.sound) {
    case 'achievement':
      return 'achievement'
    case 'ready':
    case 'downloadFailed':
      return 'download'
    case 'screenshot':
      return 'screenshot'
    default:
      return 'other'
  }
}

/** A kryo.to notification's kind, by its type (kryo.to lib/notifications.ts). */
export function kindOfInbox(type: string | undefined): NoticeKind {
  return type === 'friend.request' || type === 'friend.accepted' ? 'friendRequest' : 'site'
}

/** The overlay can take notices now: it is on, its notices are on and a game runs (set by the shell). */
let route = false
export function setOverlayRoute(on: boolean) {
  route = on
}

/**
 * The overlay draws this window's notices (and makes their sound, when the
 * player wants it): the main window then plays none of its own, or the
 * player would hear two.
 */
export function overlayTakes(): boolean {
  return route && typeof document !== 'undefined' && !document.hasFocus()
}

/** Shown only over a game, never as a system toast (a friend coming online). */
function overGame(kind: NoticeKind, title: string, body: string | null, about: string) {
  void call('overlay_notice', { notice: { kind, title, body, sound: 'notify', about } }).catch(() => {})
}

/** A friend seen online again only counts after this long away (their "online" is "active in the last few minutes"). */
const AWAY_MS = 10 * 60_000

/**
 * Friends coming online and starting a game, from the friends list as it
 * changes: notices over a game only (nothing else in Kryoto announces them),
 * so nothing is sent unless the overlay could show it. Muted friends are
 * never announced.
 */
export function useFriendNotices(state: FriendsState | null, active: boolean, words: { online: (name: string) => string; playing: (name: string, game: string) => string; name: (f: Friend) => string }) {
  const before = useRef<Map<string, Friend> | null>(null)
  const lastOnline = useRef(new Map<string, number>())
  const say = useRef(words)
  say.current = words
  useEffect(() => {
    if (!state) return
    const now = Date.now()
    const prev = before.current
    before.current = new Map(state.friends.map((f) => [f.id, f]))
    for (const f of state.friends) {
      const was = prev?.get(f.id)
      const seen = lastOnline.current.get(f.id)
      if (f.online || f.playing) lastOnline.current.set(f.id, now)
      // The first list is how things are, not news; and only while it could show.
      if (!prev || !was || !active || f.muted) continue
      const name = say.current.name(f)
      if (f.playing && f.playing.slug !== was.playing?.slug) overGame('friendPlaying', say.current.playing(name, f.playing.title), null, f.id)
      else if (f.online && !was.online && !was.playing && (seen === undefined || now - seen > AWAY_MS)) overGame('friendOnline', say.current.online(name), null, f.id)
    }
  }, [state, active])
}

/**
 * Do not disturb on or off (overlay_notices.rs `overlay_quiet_set`): from
 * Settings and the overlay's header; its key over a game does the same
 * natively. The settings are read again so every view shows it.
 */
export async function setQuiet(quiet: boolean) {
  await call('overlay_quiet_set', { on: quiet })
  await settingsApi.get()
}

/**
 * The shell's part of Do not disturb: when its key changes it over a game,
 * the settings are read again; and the native side gets the words it says in
 * the game's corner, in the player's language.
 */
export function useQuietWords(words: [string, string, string, string]) {
  const key = words.join('\u0000')
  useEffect(() => {
    void call('overlay_quiet_words', { words: key.split('\u0000') }).catch(() => {})
  }, [key])
  useEffect(() => {
    let stop: (() => void) | undefined
    let gone = false
    void on<boolean>('overlay-quiet', () => void settingsApi.get().catch(() => {})).then((fn) => (gone ? fn() : (stop = fn)))
    return () => {
      gone = true
      stop?.()
    }
  }, [])
}
