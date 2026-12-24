import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { on } from '@/lib/bridge'
import { catalogApiUrl } from '@/lib/endpoint'
import { downloads as downloadsApi, isActive, isWorking, progressOf, type Download } from '@/lib/downloads'
import type { LibraryGame } from '@/lib/library'
import { reducedMotion } from '@/lib/motion'
import { useUpdates } from '@/lib/updates'
import { useHideAdult, useShowAdult } from '@/lib/adult'
import { friendName, useFriends } from '@/hooks/useFriends'
import { PixelBar } from '@/ui/pixel-scene'
import { useI18n } from '@/i18n'
import { cn } from '@/lib/utils'
import { STILL_MS } from './screensavers/engine'
import {
  adultOk,
  daysAgo,
  friendsOnline,
  INFO_BAND,
  knownUpdates,
  newSince,
  playedAmount,
  quietTitle,
  shiftAt,
  SHIFT_MS,
  storeLookedAt,
  type CatalogNew,
  type InfoId,
} from './screensavers/info'
import { systemTwelveHour } from './screensavers/numerals'
import { lastPlayedGame } from './screensavers/titles'

/**
 * The screensaver's information (screensavers/info.ts says what and why),
 * over its picture: the time and date in the band at the top, and along the
 * bottom a card for each picked piece that has something to say. Drawn in
 * Kryoto's type and the reader's theme, as the app's own cards are (Classic's
 * tracked capitals, Shelf's sentence case and softer cards).
 *
 * Calm and cheap: nothing animates. It redraws when the minute turns, and
 * once a second only while a download is moving (its real progress, as an
 * ASCII track), never at the download's own four reports a second. Once a
 * minute the whole of it steps a few pixels (info.ts `shiftAt`), so no letter
 * sits on the same pixels for hours.
 */

/** How often kryo.to's newest games are looked at again while it shows. */
const STORE_EVERY_MS = 30 * 60_000
/** Asked for at once: kryo.to's anonymous page size is 50. */
const STORE_PAGE = 40
/** Lines under a card's heading, at most. */
const LINES = 3

/** Sizes that follow the screen: the same picture at 1080p, 4K, ultrawide or on its side. */
const SIZE = {
  time: 'clamp(40px, 9vmin, 180px)',
  date: 'clamp(12px, 2.2vmin, 40px)',
  /** With Clock, whose numerals are the time: the date alone, larger. */
  clockDate: 'clamp(16px, 3.4vmin, 64px)',
  label: 'clamp(10px, 1.35vmin, 22px)',
  text: 'clamp(12px, 1.9vmin, 30px)',
  card: 'clamp(170px, 30vmin, 440px)',
  gap: 'clamp(8px, 1.6vmin, 28px)',
}

export function SaverInfo({ games, info, clock }: { games: readonly LibraryGame[]; info: ReadonlySet<InfoId>; clock: boolean }) {
  const { t, language } = useI18n()
  const showAdult = useShowAdult()
  const hideAdult = useHideAdult()
  const adult = useMemo(() => ({ show: showAdult, hide: hideAdult }), [showAdult, hideAdult])
  const list = useDownloadsQuietly(info.has('downloads'))
  const now = useNow(list.some(isWorking))
  const shift = useShift()
  const app = useUpdates()
  const friends = useFriends()
  const fresh = useNewInStore(info.has('store'))

  const twelve = useMemo(() => systemTwelveHour(), [])
  const time = new Intl.DateTimeFormat(language, { hour: 'numeric', minute: '2-digit', hour12: twelve }).format(now)
  const date = new Intl.DateTimeFormat(language, { weekday: 'long', day: 'numeric', month: 'long' }).format(now)

  const cards: ReactNode[] = []

  // Downloads and installs: the one moving, its real progress, and how many wait.
  if (info.has('downloads')) {
    const active = list.filter(isActive).sort((a, b) => (a.queueOrder ?? 0) - (b.queueOrder ?? 0))
    const d = active.find(isWorking) ?? active[0]
    if (d) {
      const hidden = d.meta.nsfw && !adultOk(adult)
      const fraction = progressOf(d)
      cards.push(
        <Card key="downloads" label={t(phaseKey(d))}>
          <Line strong>{hidden ? t('bigpicture.screensaver.aGame') : quietTitle(d.meta.title)}</Line>
          <span className="flex items-baseline gap-[0.8em] whitespace-pre" style={{ fontSize: SIZE.text }}>
            <PixelBar at={fraction} cells={14} className="text-foreground/80" />
            <span className="tabular-nums text-muted-foreground">{Math.floor(fraction * 100)}%</span>
          </span>
          {active.length > 1 ? <Line muted>{t('bigpicture.screensaver.queued', { count: active.length - 1 })}</Line> : null}
        </Card>,
      )
    }
  }

  // Updates ready: Kryoto Desktop's own, then games kryo.to has a newer build of.
  if (info.has('updates')) {
    const ids = new Set(knownUpdates())
    const titles = games.filter((g) => ids.has(g.id) && !g.hidden && (!g.nsfw || adultOk(adult))).map((g) => quietTitle(g.title))
    const lines: string[] = []
    if ((app.status === 'available' || app.status === 'ready' || app.status === 'downloading') && app.update) {
      lines.push(t('bigpicture.screensaver.appUpdate', { version: app.update.version }))
    }
    lines.push(...titles)
    if (lines.length) {
      cards.push(
        <Card key="updates" label={t('bigpicture.screensaver.updates', { count: lines.length })}>
          <Lines lines={lines} more={(n) => t('bigpicture.screensaver.more', { count: n })} />
        </Card>,
      )
    }
  }

  // Friends online, and what they play.
  if (info.has('friends') && friends) {
    const online = friendsOnline(
      friends.friends.map((f) => ({ id: f.id, name: friendName(f), favourite: f.favourite, online: f.online, playing: f.playing ?? null })),
      adult,
    )
    if (online.length) {
      cards.push(
        <Card key="friends" friends label={t('bigpicture.screensaver.friends', { count: online.length })}>
          {online.slice(0, LINES).map((f) => (
            <span key={f.id} className="flex min-w-0 items-baseline gap-[0.6em]" style={{ fontSize: SIZE.text }}>
              <span className="truncate text-foreground/90">{f.name}</span>
              <span className="min-w-0 shrink truncate text-muted-foreground">
                {f.game ?? (f.masked ? t('bigpicture.screensaver.inAGame') : t('bigpicture.screensaver.online'))}
              </span>
            </span>
          ))}
          {online.length > LINES ? <Line muted>{t('bigpicture.screensaver.more', { count: online.length - LINES })}</Line> : null}
        </Card>,
      )
    }
  }

  // The game played last, how long, and when.
  if (info.has('played')) {
    const g = lastPlayedGame(games, adult)
    if (g?.lastPlayed) {
      const amount = playedAmount(g.playtimeSeconds)
      const days = daysAgo(g.lastPlayed * 1000, now.getTime())
      const when =
        days === 0
          ? t('bigpicture.screensaver.today')
          : days === 1
            ? t('bigpicture.screensaver.yesterday')
            : days < 7
              ? t('bigpicture.screensaver.daysAgo', { count: days })
              : new Intl.DateTimeFormat(language, { day: 'numeric', month: 'short' }).format(new Date(g.lastPlayed * 1000))
      cards.push(
        <Card key="played" label={t('bigpicture.screensaver.lastPlayed')}>
          <Line strong>{quietTitle(g.title)}</Line>
          <Line muted>
            {amount ? `${t(amount.unit === 'hours' ? 'bigpicture.screensaver.hoursPlayed' : 'bigpicture.screensaver.minutesPlayed', { count: amount.count })} · ` : ''}
            {when}
          </Line>
        </Card>,
      )
    }
  }

  // New in the store since the player last had it on screen.
  if (info.has('store') && fresh && fresh.titles.length) {
    const many = fresh.titles.length >= STORE_PAGE
    cards.push(
      <Card key="store" label={t('bigpicture.screensaver.newInStore')}>
        <Line wrap>{t(many ? 'bigpicture.screensaver.newSinceMany' : 'bigpicture.screensaver.newSince', { count: fresh.titles.length })}</Line>
        {fresh.titles.slice(0, LINES - 2).map((g) => (
          <Line key={g.slug} muted>
            {g.title}
          </Line>
        ))}
      </Card>,
    )
  }

  const step = shiftAt(shift, Math.min(window.innerWidth, window.innerHeight))
  return (
    <div aria-hidden className="pointer-events-none absolute inset-0" style={{ transform: `translate(${step.x}px, ${step.y}px)` }}>
      {info.has('time') ? (
        <div className="absolute inset-x-0 top-0 grid content-center justify-items-center gap-[1.2vmin] px-[4vmin] text-center" style={{ height: `${INFO_BAND * 100}%` }}>
          {clock ? null : (
            <p className="m-0 tabular-nums leading-none text-foreground/90" style={{ fontSize: SIZE.time }}>
              {time}
            </p>
          )}
          <p className="m-0 uppercase leading-none tracking-[0.25em] text-muted-foreground" style={{ fontSize: clock ? SIZE.clockDate : SIZE.date }}>
            {date}
          </p>
        </div>
      ) : null}
      {cards.length ? (
        <div className="absolute inset-x-0 bottom-0 flex items-center justify-center px-[4vmin]" style={{ height: `${INFO_BAND * 100}%` }}>
          {/* Upright (a phone-shaped window, a portrait monitor): two cards side by side, the first two that matter; a second row would run off the screen. */}
          <div className="flex min-w-0 max-w-full items-stretch justify-center portrait:[&>*:nth-child(n+3)]:hidden" style={{ gap: SIZE.gap }}>
            {cards}
          </div>
        </div>
      ) : null}
    </div>
  )
}

function phaseKey(d: Download): string {
  if (d.status === 'extracting') return 'bigpicture.screensaver.installing'
  if (d.status === 'verifying') return 'bigpicture.screensaver.checking'
  if (d.status === 'queued') return 'bigpicture.screensaver.waiting'
  return 'bigpicture.screensaver.downloading'
}

/** One piece of information: a small heading and a few lines, in the app's own card. */
function Card({ label, children, friends = false }: { label: string; children: ReactNode; friends?: boolean }) {
  return (
    <section
      // A width and not a flex basis: the row is as wide as its cards ask, and a basis is not asked for, so every card came out narrower than its words.
      // Screensaver.tsx: a click here wakes it on Friends.
      data-saver-friends={friends ? '' : undefined}
      className="k-card kryo-radius grid min-w-0 content-start gap-[0.7vmin] border border-border bg-card/90 px-[1.8vmin] py-[1.5vmin]" style={{ width: SIZE.card }}>
      <h3 className="k-eyebrow m-0 truncate uppercase tracking-[0.25em] text-muted-foreground" style={{ fontSize: SIZE.label }}>
        {label}
      </h3>
      {children}
    </section>
  )
}

function Line({ children, strong = false, muted = false, wrap = false }: { children: ReactNode; strong?: boolean; muted?: boolean; wrap?: boolean }) {
  return (
    <span className={cn('block', wrap ? 'line-clamp-2' : 'truncate', strong ? 'text-foreground' : muted ? 'text-muted-foreground' : 'text-foreground/85')} style={{ fontSize: SIZE.text }}>
      {children}
    </span>
  )
}

function Lines({ lines, more }: { lines: string[]; more: (n: number) => string }) {
  const shown = lines.length > LINES ? lines.slice(0, LINES - 1) : lines
  return (
    <>
      {shown.map((l, i) => (
        <Line key={i} strong={i === 0}>
          {l}
        </Line>
      ))}
      {lines.length > LINES ? <Line muted>{more(lines.length - shown.length)}</Line> : null}
    </>
  )
}

/**
 * The download list, read without a redraw at each of its reports (four a
 * second): kept aside, and handed over once a second while it changes.
 */
function useDownloadsQuietly(enabled: boolean): Download[] {
  const [list, setList] = useState<Download[]>([])
  const latest = useRef<Download[] | null>(null)
  useEffect(() => {
    if (!enabled) return
    let cancelled = false
    let stop: (() => void) | undefined
    void downloadsApi
      .list()
      .then((l) => !cancelled && setList(l))
      .catch(() => {})
    void on<Download[]>('downloads', (l) => (latest.current = l)).then((fn) => (cancelled ? fn() : (stop = fn)))
    const timer = window.setInterval(() => {
      const next = latest.current
      if (!next) return
      latest.current = null
      setList(next)
    }, 1000)
    return () => {
      cancelled = true
      stop?.()
      window.clearInterval(timer)
    }
  }, [enabled])
  return list
}

/** Now, to the minute; to the second while something moves, so its progress can follow. */
function useNow(moving: boolean): Date {
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    let timer = 0
    const next = () => {
      const at = new Date()
      setNow(at)
      timer = window.setTimeout(next, moving ? 1000 : 60_000 - (at.getSeconds() * 1000 + at.getMilliseconds()) + 50)
    }
    timer = window.setTimeout(next, moving ? 1000 : 60_000 - (Date.now() % 60_000) + 50)
    return () => window.clearTimeout(timer)
  }, [moving])
  return now
}

/** Which of the information's places it is at: the next each minute (with motion reduced, as often as the picture's still). */
function useShift(): number {
  const [n, setN] = useState(0)
  useEffect(() => {
    const timer = window.setInterval(() => setN((k) => k + 1), reducedMotion() ? STILL_MS : SHIFT_MS)
    return () => window.clearInterval(timer)
  }, [])
  return n
}

/** Games kryo.to added since the Store was last on screen; none before it ever was, or offline. */
function useNewInStore(enabled: boolean): { titles: { slug: string; title: string }[] } | null {
  const [found, setFound] = useState<{ titles: { slug: string; title: string }[] } | null>(null)
  useEffect(() => {
    if (!enabled) return
    const since = storeLookedAt()
    if (!since) return
    let cancelled = false
    const look = async () => {
      try {
        const res = await fetch(await catalogApiUrl(`/api/games?sort=new&limit=${STORE_PAGE}`), { credentials: 'omit', signal: AbortSignal.timeout(15_000) })
        if (!res.ok) return
        const body = (await res.json()) as { games?: CatalogNew[] }
        if (!cancelled) setFound({ titles: newSince(body.games ?? [], since) })
      } catch {
        // Offline or kryo.to busy: the card waits for the next look.
      }
    }
    void look()
    const timer = window.setInterval(() => void look(), STORE_EVERY_MS)
    return () => {
      cancelled = true
      window.clearInterval(timer)
    }
  }, [enabled])
  return found
}
