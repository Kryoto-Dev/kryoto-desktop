import { useEffect, useRef } from 'react'
import { call } from '@/lib/bridge'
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

export type OverlayNoticeSettings = { on: boolean; sound: boolean } & Record<Exclude<NoticeKind, 'other'> | 'other', boolean>

export const DEFAULT_OVERLAY_NOTICES: OverlayNoticeSettings = {
  on: false,
  sound: false,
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
function overGame(kind: NoticeKind, title: string, body: string | null) {
  void call('overlay_notice', { notice: { kind, title, body, sound: 'notify' } }).catch(() => {})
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
      if (f.playing && f.playing.slug !== was.playing?.slug) overGame('friendPlaying', say.current.playing(name, f.playing.title), null)
      else if (f.online && !was.online && !was.playing && (seen === undefined || now - seen > AWAY_MS)) overGame('friendOnline', say.current.online(name), null)
    }
  }, [state, active])
}
