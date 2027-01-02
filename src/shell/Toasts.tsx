import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { useI18n } from '@/i18n'
import { kdnText } from '@/lib/kdn-text'
import { Play } from '@/ui/pixel-icons'
import { Matrix } from '@/ui'
import { on } from '@/lib/bridge'
import type { Download, DownloadStatus, Notice } from '@/lib/downloads'
import type { ChatMessage } from '@/lib/chat'
import { notify } from '@/lib/notify'
import { kindOfNotice, overlayTakes } from '@/lib/overlay-notices'
import { play } from '@/lib/sound'
import type { SettingsTarget } from '@/lib/settings-links'
import { reducedMotion } from '@/lib/motion'
import { leaves } from '@/ui/leave'
import { cn } from '@/lib/utils'

/** A button beside the notice: Undo, for one that confirms something the player can take back. */
export type ToastAction = { label: string; run: () => unknown }

export type Toast = Notice & {
  key: number
  controllerGuid?: string
  action?: ToastAction
  /** A second answer beside `action`, for a notice that asks yes or no. */
  decline?: ToastAction
  /** The setting the notice is about: clicking it opens there (lib/settings-links.ts). */
  settings?: SettingsTarget
}

export type ToastInput = Omit<Toast, 'key'>

/** Long enough to read the notice, notice the button and reach it. */
const ACTION_MS = 10000

/** Notices from Rust (`notify`) and from the shell, each for seven seconds. */
export function useToasts() {
  const [toasts, setToasts] = useState<Toast[]>([])
  const timers = useRef<number[]>([])
  useEffect(() => () => timers.current.forEach((id) => window.clearTimeout(id)), [])
  const push = useCallback((n: ToastInput) => {
    const key = Date.now() + Math.random()
    setToasts((t) => [...t.slice(-2), { ...n, key }])
    const wait = n.controllerGuid || n.decline ? 15000 : n.action ? ACTION_MS : 7000
    timers.current.push(window.setTimeout(() => setToasts((t) => t.filter((x) => x.key !== key)), wait))
  }, [])
  // The language can change while this listens: the newest words, without listening again.
  const { t } = useI18n()
  const words = useRef(t)
  words.current = t
  const dismiss = useCallback((key: number) => setToasts((t) => t.filter((x) => x.key !== key)), [])
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    // The app's news (a game ready to play, an add-on applied): in the app,
    // and from the system too when the window is not in front.
    void on<Notice>('notify', (raw) => {
      const n = { ...raw, title: kdnText(words.current, raw.title), body: kdnText(words.current, raw.body) }
      push(n)
      if (!document.hasFocus()) void notify(n.title, n.body, kindOfNotice(n), n.sound ?? 'notify', n.about)
      // In front, the optional sound instead (lib/sound.ts).
      else play(n.sound ?? 'notify')
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    // The system could not show a notification (Windows without its
    // notification platform, a Linux desktop with no notification service):
    // the app's own toast, quietly, instead of nothing at all.
    let stopFallback: (() => void) | undefined
    void on<Notice>('notify-fallback', (n) => push(n)).then((fn) => (cancelled ? fn() : (stopFallback = fn)))
    return () => {
      cancelled = true
      stop?.()
      stopFallback?.()
    }
  }, [push])
  useDownloadSounds()
  useChatSound()
  return { toasts, push, dismiss }
}

/**
 * A download starting and a download failing, from the live list: each only
 * the first time a download reaches that state, never for the list as it
 * stands when the app opens.
 */
function useDownloadSounds() {
  useEffect(() => {
    let seen: Map<string, DownloadStatus> | null = null
    let stop: (() => void) | undefined
    let cancelled = false
    void on<Download[]>('downloads', (list) => {
      const before = seen
      seen = new Map(list.map((d) => [d.id, d.status]))
      if (!before) return
      for (const d of list) {
        const was = before.get(d.id)
        if (was === d.status || d.addon) continue
        if (d.status === 'downloading' && (was === undefined || was === 'queued' || was === 'resolving')) play('downloadStart')
        else if (d.status === 'failed') play('downloadFailed')
      }
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
}

/** A chat message from somebody else. */
function useChatSound() {
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<ChatMessage>('chat-message', (m) => {
      // Over a game the overlay's notice makes its own (when the player wants one).
      if (!m.outgoing && !overlayTakes()) play('message')
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
}

/**
 * A notice's words on one line: the title, then the body after it, joined
 * the way a sentence would be ("Pet hidden. Bring it back in Settings...").
 */
export function toastLine(t: Pick<Toast, 'title' | 'body'>): string {
  const title = (t.title ?? '').trim()
  const body = (t.body ?? '').trim()
  if (!body) return title
  if (!title) return body
  return /[.!?:]$/.test(title) ? `${title} ${body}` : `${title}. ${body}`
}

/**
 * Corner pop-ups, as dense as the row they sit under (owner, 2026-12-04: the
 * tall card with a big round badge was too much): one line where the words
 * fit, two at most, a small icon, and Undo (or Yes and No) as small words at
 * the right, in the nav pill's height, corners and border. Only drawn where
 * nothing native covers the corner; over the Store the footer carries the
 * latest one instead. `children` sit above them in the same corner.
 */
export function Toasts({ toasts, onOpen, onDismiss, children }: { toasts: Toast[]; onOpen: (t: Toast) => void; onDismiss: (key: number) => void; children?: ReactNode }) {
  const stack = useRef<HTMLDivElement>(null)
  useSettle(stack)
  return (
    <div ref={stack} aria-live="polite" className="fixed bottom-14 right-4 z-[600] grid max-w-[min(30rem,calc(100vw-2rem))] justify-items-end gap-1.5">
      {children}
      {toasts.map((t) => (
        <div key={t.key} ref={leaves} className="kryo-toast kryo-pill flex min-h-8 max-w-full items-center gap-1 border border-border bg-card py-1 pl-1 pr-1.5 shadow-lg shadow-black/40">
          <button
            type="button"
            onClick={() => {
              onDismiss(t.key)
              onOpen(t)
            }}
            title={toastLine(t)}
            className="kryo-pill flex min-w-0 items-center gap-2 px-2 py-0.5 text-left hover:bg-secondary/60"
          >
            {t.gameId ? <Play className="size-3 shrink-0 text-foreground" aria-hidden /> : <Matrix state="info" className="size-3 shrink-0 text-foreground" />}
            <span className="line-clamp-2 min-w-0 text-[11px] leading-snug text-foreground [overflow-wrap:anywhere]">
              <span className="font-bold">{t.title}</span>
              {t.body ? (
                <>
                  {/[.!?:]$/.test(t.title.trim()) ? ' ' : '. '}
                  <span className="text-muted-foreground">{t.body}</span>
                </>
              ) : null}
            </span>
          </button>
          {t.action ? <ToastActionButton toast={t} onDismiss={onDismiss} className="kryo-pill h-6 px-2" /> : null}
          {t.decline ? <ToastActionButton toast={t} which="decline" onDismiss={onDismiss} className="kryo-pill h-6 px-2 text-muted-foreground" /> : null}
        </div>
      ))}
    </div>
  )
}

/** The notices that stay slide to their new places when one comes or goes, rather than jumping there. */
function useSettle(stack: React.RefObject<HTMLElement | null>) {
  const tops = useRef(new WeakMap<Element, number>())
  useLayoutEffect(() => {
    const el = stack.current
    if (!el) return
    const from = el.getBoundingClientRect().top
    for (const one of el.children as Iterable<HTMLElement>) {
      const top = from + one.offsetTop
      const was = tops.current.get(one)
      tops.current.set(one, top)
      if (was !== undefined && Math.abs(was - top) > 1 && !reducedMotion()) one.animate([{ translate: `0 ${was - top}px` }, { translate: '0 0' }], { duration: 280, easing: 'cubic-bezier(0.32, 0.72, 0, 1)' })
    }
  })
}

/** The notice's Undo (or other action, or its No): runs it and puts the notice away. */
export function ToastActionButton({
  toast,
  onDismiss,
  className,
  which = 'action',
}: {
  toast: Toast
  onDismiss: (key: number) => void
  className?: string
  which?: 'action' | 'decline'
}) {
  const action = which === 'decline' ? toast.decline : toast.action
  if (!action) return null
  const { label, run } = action
  return (
    <button
      type="button"
      onClick={() => {
        onDismiss(toast.key)
        void Promise.resolve().then(run).catch(() => {})
      }}
      className={cn('shrink-0 text-[10px] font-bold uppercase tracking-wider text-foreground hover:bg-secondary', className)}
    >
      {label}
    </button>
  )
}
