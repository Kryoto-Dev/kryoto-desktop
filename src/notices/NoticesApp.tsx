import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Bell, BellOff, Camera, Download, Gamepad2, MessageCircle, Phone, Trophy, UserPlus, Users } from '@/ui/pixel-icons'
import { AsciiBar, Matrix } from '@/ui'
import { useT } from '@/i18n'
import { call, on } from '@/lib/bridge'
import { stampAppliedLook, APPLIED_LOOK } from '@/lib/settings'
import { loadCustomSounds, play, SOUNDS, type SoundName } from '@/lib/sound'
import { OVERLAY_KEY } from '@/lib/overlay-notices'
import { cn } from '@/lib/utils'

/** One notice, as src-tauri overlay_notices.rs hands it over. */
type OverlayNotice = { kind: string; title: string; body: string | null; sound: string | null; open: string | null; about: string | null }
type Shown = OverlayNotice & { key: number; since: number; ms: number }

/** Long enough to read a line between two moves in a game. */
const SHOW_MS = 6500
/** A call rings longer: there is something to do about it. */
const CALL_MS = 15000
/** More than this and the oldest goes: a corner, not a column. */
const MAX = 3

const ICONS: Record<string, ReactNode> = {
  achievement: <Trophy className="size-3.5" aria-hidden />,
  message: <MessageCircle className="size-3.5" aria-hidden />,
  friendRequest: <UserPlus className="size-3.5" aria-hidden />,
  friendOnline: <Users className="size-3.5" aria-hidden />,
  friendPlaying: <Gamepad2 className="size-3.5" aria-hidden />,
  call: <Phone className="size-3.5" aria-hidden />,
  download: <Download className="size-3.5" aria-hidden />,
  screenshot: <Camera className="size-3.5" aria-hidden />,
  site: <Bell className="size-3.5" aria-hidden />,
  quiet: <BellOff className="size-3.5" aria-hidden />,
  controller: <Gamepad2 className="size-3.5" aria-hidden />,
}

/**
 * Notices over a game (experimental, src-tauri overlay_notices.rs): a small
 * window of Kryoto's at the corner of the game in front, in place of the
 * system's toast. A click on one opens the overlay on it; the keyboard never
 * comes here. Each notice is
 * the app's own toast line (shell/Toasts.tsx: an icon, the words in bold, the
 * rest after them) with an ASCII bar running down the time it stays.
 */
export function NoticesApp() {
  const t = useT()
  const [list, setList] = useState<Shown[]>([])
  const [now, setNow] = useState(() => Date.now())
  const root = useRef<HTMLDivElement>(null)

  // The look the main window draws, now and as it changes.
  useEffect(() => {
    stampAppliedLook()
    const onStorage = (e: StorageEvent) => e.key === APPLIED_LOOK && stampAppliedLook()
    window.addEventListener('storage', onStorage)
    return () => window.removeEventListener('storage', onStorage)
  }, [])

  useEffect(() => {
    // The player's own sound files (Settings > Sounds) play here too.
    const ready = loadCustomSounds()
    let gone = false
    const take = () =>
      void call<OverlayNotice[]>('overlay_notices_take')
        .then((got) => {
          if (gone || !got.length) return
          const at = Date.now()
          setList((l) => [...l, ...got.map((n, i) => ({ ...n, key: at + i + Math.random(), since: at, ms: n.kind === 'call' ? CALL_MS : SHOW_MS }))].slice(-MAX))
          // Asked for only when the player wants sounds (Rust clears it otherwise).
          for (const n of got) if (n.sound && n.sound in SOUNDS) void ready.then(() => play(n.sound as SoundName, { force: true }))
        })
        .catch(() => {})
    const off = on('overlay-notices', take)
    take()
    return () => {
      gone = true
      void off.then((f) => f()).catch(() => {})
    }
  }, [])

  // Time runs down while anything shows; nothing ticks when nothing does.
  useEffect(() => {
    if (!list.length) return
    const timer = window.setInterval(() => {
      const at = Date.now()
      setNow(at)
      setList((l) => (l.some((n) => at - n.since >= n.ms) ? l.filter((n) => at - n.since < n.ms) : l))
    }, 200)
    return () => window.clearInterval(timer)
  }, [list.length])

  // The window is exactly as big as what it shows, and hidden with nothing.
  const lastSize = useRef('')
  useLayoutEffect(() => {
    const el = root.current
    if (!el) return
    const fit = () => {
      const r = el.getBoundingClientRect()
      const scale = window.devicePixelRatio || 1
      const size = list.length ? [Math.ceil(r.width * scale), Math.ceil(r.height * scale)] : [0, 0]
      const key = size.join('x')
      if (key === lastSize.current) return
      lastSize.current = key
      void call('overlay_notices_fit', { width: size[0], height: size[1], scale }).catch(() => {})
    }
    fit()
    const watch = new ResizeObserver(fit)
    watch.observe(el)
    return () => watch.disconnect()
  }, [list])

  return (
    <div ref={root} aria-live="polite" className="inline-grid w-[22rem] gap-px border border-border bg-border">
      {list.map((n) => (
        <Row
          key={n.key}
          // A click opens the overlay on what it is about (overlay_notices.rs `tab_of`); the keyboard never comes here.
          onOpen={
            n.open
              ? () => {
                  // All of them: the overlay says the rest, at the same edge.
                  setList([])
                  void call('overlay_notice_open', { tab: n.open, about: n.about }).catch(() => {})
                }
              : null
          }
        >
          <span className="mt-px text-foreground">{ICONS[n.kind] ?? <Matrix state="info" className="size-3.5 text-foreground" />}</span>
          <span className="line-clamp-3 text-[11px] leading-snug text-foreground [overflow-wrap:anywhere]">
            <span className="font-bold">{n.title}</span>
            {n.body ? (
              <>
                {/[.!?:]$/.test(n.title.trim()) ? ' ' : '. '}
                <span className="text-muted-foreground">{n.body}</span>
              </>
            ) : null}
          </span>
          {n.kind === 'call' ? <span className="col-start-2 text-[11px] leading-snug text-muted-foreground">{t('shell.notices.callHint', { key: OVERLAY_KEY })}</span> : null}
          <AsciiBar fraction={Math.max(0, 1 - (now - n.since) / n.ms)} cells={30} showPct={false} className="col-start-2 text-[9px] text-muted-foreground" />
        </Row>
      ))}
    </div>
  )
}

/** One notice: a button when a click can open what it is about. */
function Row({ onOpen, children }: { onOpen: (() => void) | null; children: ReactNode }) {
  const cls = 'kryo-toast kryo-radius grid w-full grid-cols-[auto_minmax(0,1fr)] items-start gap-x-2.5 gap-y-1.5 bg-card px-3 py-2.5 text-left'
  return onOpen ? (
    <button type="button" tabIndex={-1} onClick={onOpen} className={cn(cls, 'cursor-pointer hover:bg-secondary')}>
      {children}
    </button>
  ) : (
    <div className={cls}>{children}</div>
  )
}
