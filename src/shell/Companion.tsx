import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { ArrowLeft, BellOff, Camera, Gamepad2, Maximize2, MessageCircle, Pause, Play, Square, Volume2, VolumeX, X } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Card, IconButton, Label, Segmented } from '@/ui'
import { SwitchList, SwitchRow } from '@/ui/Choice'
import { EmptyState } from '@/ui/EmptyState'
import { INBOX } from '@/ui/ascii/scenes'
import { Art } from '@/library/Art'
import { AchievementsCard } from '@/library/AchievementsCard'
import { NotesPanel, PinnedNotes } from '@/notes/NotesPanel'
import { useT } from '@/i18n'
import { QUIET_KEY, setQuiet } from '@/lib/overlay-notices'
import { keyLabel } from '@/lib/screenshot-keys'
import { call } from '@/lib/bridge'
import { coverFor } from '@/lib/game-artwork'
import { useSettings } from '@/lib/settings'
import { setSoundsOn, soundsOn } from '@/lib/sound'
import { downloads as downloadsApi, formatBytes, formatEta, formatSpeed, formatTook, isActive, isWorking, phaseOf, progressOf, type Download } from '@/lib/downloads'
import { formatPlaytime } from '@/lib/format'
import { markSeen } from '@/ui/FeatureNotice'
import type { LibraryGame } from '@/lib/library'
import type { PinnedSite } from '@/lib/sites'
import { OverlaySites } from '@/shell/OverlaySites'
import { useI18n } from '@/i18n'

/** The words of the overlay's notice, the same in Settings. */
export const COMPANION_WHERE =
  'Ctrl+Shift+Tab shows and hides the Kryoto Overlay over a game you started from Kryoto, in borderless or windowed mode, and in Kryoto itself. It cannot appear over a game in exclusive fullscreen: switch the game to Borderless (or Windowed) in its own display settings. In other programs the key stays theirs.'

const SEEN = 'companion-panel'

export type CompanionState = { up: boolean; gameId: string | null }

type AudioSession = { pid: number; name: string; volume: number; muted: boolean; active: boolean }
type AudioState = { supported: boolean; deviceName: string; volume: number; muted: boolean; sessions: AudioSession[] }
type SystemStats = { cpuPercent: number; ramUsedBytes: number; ramTotalBytes: number; batteryPercent: number | null; batteryCharging: boolean }

type OverlayTab = 'game' | 'chat' | 'sites' | 'sound' | 'downloads'
type OverlayTab = 'game' | 'chat' | 'sound' | 'downloads'
/** What a clicked notice asks for (overlay_notices.rs `overlay_notice_open`): a tab, and what on it. */
export type OverlayAsk = { tab: OverlayTab | 'site'; about: string | null; at: number }

/** Back to what was in front: the window goes back to how it was (companion.rs). */
export const companionBack = () => void call('companion_back').catch(() => {})

/** Leave the overlay and keep the full Kryoto window open and focused. */
export const companionExpand = () => void call('companion_expand').catch(() => {})

/** Show or hide the overlay from inside Kryoto (the K// menu). */
export const companionToggle = () => void call('companion_toggle').catch(() => {})

/**
 * When each running game was first seen running. Kept by the shell, not the
 * overlay: the overlay only exists while it is open, and would start every
 * session at zero.
 */
export function useRunningSince(running: Set<string>): ReadonlyMap<string, number> {
  const since = useRef(new Map<string, number>())
  useEffect(() => {
    const map = since.current
    for (const id of running) if (!map.has(id)) map.set(id, Date.now())
    for (const id of [...map.keys()]) if (!running.has(id)) map.delete(id)
  }, [running])
  return since.current
}

/** The time now, a fresh one every `ms`. Only what shows it redraws. */
function useNow(ms: number) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), ms)
    return () => window.clearInterval(t)
  }, [ms])
  return now
}

function Clock() {
  const now = new Date(useNow(1000))
  return (
    <span className="flex min-w-0 items-baseline gap-2">
      <time className="text-lg font-bold tabular-nums text-foreground">{now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</time>
      <span className="truncate text-[11px] text-muted-foreground">{now.toLocaleDateString([], { weekday: 'short', month: 'short', day: 'numeric' })}</span>
    </span>
  )
}

function Session({ since }: { since: number | undefined }) {
  const now = useNow(1000)
  return <>{since ? formatTook((now - since) / 1000) : 'Just started'}</>
}

/**
 * The Kryoto Overlay (Suggestion #134): the main window drawn as a narrow
 * panel over a game (companion.rs). Built from the client's own parts, so a
 * game, its achievements, a download and the chat look and work as they do in
 * the full window.
 */
export function CompanionOverlay({
  activeGameId,
  games,
  running,
  runningSince,
  downloads,
  friendsSlot,
  onPlay,
  onStop,
  onInvite,
  onOpenGame,
  onBigPicture,
  onOpenFull,
  onOpenScreenshots,
  sites,
  sitesSlot,
  ask,
}: {
  activeGameId: string | null
  games: LibraryGame[]
  running: Set<string>
  runningSince: ReadonlyMap<string, number>
  downloads: Download[]
  friendsSlot: ReactNode
  onPlay: (game: LibraryGame) => void
  onStop: (game: LibraryGame) => Promise<unknown>
  /** Null when this account cannot invite (signed out, or no friends feature). */
  onInvite: ((game: LibraryGame) => void) | null
  onOpenGame: (id: string) => void
  /** Null without controller support. */
  onBigPicture: (() => void) | null
  onOpenFull: () => void
  onOpenScreenshots: () => void
  /** Pinned sites (OverlaySites), each opened by `sitesSlot`. */
  sites: PinnedSite[]
  sitesSlot: (id: string) => ReactNode
}) {
  const { t } = useI18n()
  /** A notice over the game was clicked: open on its tab. */
  ask?: OverlayAsk | null
}) {
  const t = useT()
  const settings = useSettings()
  const fresh = !!settings && !settings.seenNotices.includes(SEEN)
  const [tab, setTab] = useState<OverlayTab>(ask && ask.tab !== 'site' ? ask.tab : 'game')
  // The shell forgets it when the overlay closes: the key opens the first screen.
  useEffect(() => {
    if (ask && ask.tab !== 'site') setTab(ask.tab)
  }, [ask])
  // Do not disturb (Settings, Running games): said here while it is on, a press from off.
  const quiet = !!settings?.companion && !!settings.overlayNotices?.on && !!settings.overlayNotices.quiet

  // Esc goes back too, unless something open on the page or a text box takes it first.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector('[role="dialog"], [role="menu"]')) return
      companionBack()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  const focus = useMemo(() => {
    const here = activeGameId ? games.find((g) => g.id === activeGameId && running.has(g.id)) : undefined
    return here ?? games.find((g) => running.has(g.id)) ?? null
  }, [activeGameId, games, running])
  const queue = downloads.filter((d) => isActive(d) || d.status === 'paused')

  return (
    <div className="flex min-h-0 grow flex-col">
      <header className="grid shrink-0 gap-3 border-b border-border bg-card px-4 py-3">
        <div className="flex items-center justify-between gap-2">
          <Clock />
          <span className="flex shrink-0 items-center gap-2">
            <IconButton label="Open the full Kryoto window" onClick={onOpenFull}>
              <Maximize2 className="size-3.5" aria-hidden />
            </IconButton>
            <Button size="sm" onClick={companionBack}>
              <ArrowLeft className="size-3" aria-hidden />
              {focus ? 'Back to the game' : 'Close'}
            </Button>
          </span>
        </div>
        <Segmented<OverlayTab>
          label="Overlay"
          value={tab}
          onChange={setTab}
          options={[
            { value: 'game', label: focus ? 'Game' : 'Library' },
            { value: 'chat', label: 'Chat' },
            { value: 'sites', label: t('shell.sites.short') },
            { value: 'sound', label: 'Sound' },
            { value: 'downloads', label: queue.length ? `Downloads ${queue.length}` : 'Downloads' },
          ]}
        />
        {quiet ? (
          <div role="status" className="kryo-radius flex items-center justify-between gap-2 border border-border px-3 py-2 text-[11px] text-foreground">
            <span className="flex min-w-0 items-center gap-2">
              <BellOff className="size-3.5 shrink-0" aria-hidden />
              <span className="min-w-0">
                <span className="font-bold">{t('shell.notices.quietOn')}</span>{' '}
                <span className="text-muted-foreground">{t('shell.notices.quietKey', { key: keyLabel(settings?.overlayNotices?.quietKey || QUIET_KEY) })}</span>
              </span>
            </span>
            <Button size="sm" className="shrink-0" onClick={() => void setQuiet(false).catch(() => {})}>
              {t('shell.notices.quietOff')}
            </Button>
          </div>
        ) : null}
        {fresh ? (
          <div role="note" className="kryo-radius grid gap-2 border border-border p-3 text-[11px] leading-relaxed text-muted-foreground">
            <p>{COMPANION_WHERE}</p>
            <Button size="sm" className="w-fit" onClick={() => markSeen(SEEN)}>
              Got it
            </Button>
          </div>
        ) : null}
      </header>

      {tab === 'chat' ? (
        <div className="relative min-h-0 grow">
          <div className="absolute inset-0 flex flex-col">{friendsSlot}</div>
        </div>
      ) : tab === 'sites' ? (
        <OverlaySites sites={sites} slot={sitesSlot} />
      ) : (
        <div className="flex min-h-0 grow flex-col gap-5 overflow-y-auto p-4">
          {tab === 'game' ? (
            <>
              <PinnedNotes game={focus} />
              {focus ? (
                <>
                  <NowPlaying game={focus} since={runningSince.get(focus.id)} onOpen={() => onOpenGame(focus.id)} onStop={() => onStop(focus)} onInvite={onInvite && focus.slug ? () => onInvite(focus) : null} />
                  <AchievementsCard game={focus} running listOnly mark={ask?.tab === 'game' ? ask.about : null} />
                </>
              ) : null}
              {/* Notes (src/notes): this game's, or Global without one; the others a switch away. */}
              <NotesPanel key={focus?.id ?? 'global'} current={focus} games={games} />
              <Recent games={games} running={running} skip={focus?.id} onOpen={onOpenGame} onPlay={onPlay} />
              <div className="flex flex-wrap gap-2">
                <Button size="sm" onClick={onOpenScreenshots}>
                  <Camera className="size-3" aria-hidden />
                  Screenshots
                </Button>
                {onBigPicture ? (
                  <Button size="sm" onClick={onBigPicture}>
                    <Gamepad2 className="size-3" aria-hidden />
                    Big Picture
                  </Button>
                ) : null}
              </div>
              <Performance />
            </>
          ) : null}
          {tab === 'sound' ? <Sound /> : null}
          {tab === 'downloads' ? <Queue list={queue} bits={!!settings?.speedInBits} /> : null}
        </div>
      )}
    </div>
  )
}

function Cover({ game, className, small = false }: { game: LibraryGame; className: string; small?: boolean }) {
  return (
    <span className={`kryo-radius relative block shrink-0 overflow-hidden border border-border bg-background ${className}`}>
      <Art adult={game.nsfw} src={coverFor(game)} fallback={[game.header]} title={game.title} small={small} className="size-full object-cover" />
    </span>
  )
}

function NowPlaying({ game, since, onOpen, onStop, onInvite }: { game: LibraryGame; since: number | undefined; onOpen: () => void; onStop: () => Promise<unknown>; onInvite: (() => void) | null }) {
  return (
    <Card className="grid gap-4">
      <div className="flex items-center gap-4">
        <Cover game={game} className="h-24 w-16" />
        <div className="grid min-w-0 gap-1.5">
          <Label>Running now</Label>
          <button type="button" onClick={onOpen} className="kryo-square truncate text-left text-sm font-bold text-foreground underline-offset-4 hover:underline">
            {game.title}
          </button>
          <p className="text-xs tabular-nums text-muted-foreground">
            This session: <Session since={since} />
          </p>
          <p className="text-xs tabular-nums text-muted-foreground">Before it: {formatPlaytime(game.playtimeSeconds)}</p>
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        {onInvite ? (
          <Button size="sm" variant="primary" onClick={onInvite}>
            <MessageCircle className="size-3" aria-hidden />
            Invite a friend
          </Button>
        ) : null}
        <Button size="sm" variant="danger" onClick={onStop}>
          <Square className="size-3" aria-hidden />
          Stop
        </Button>
      </div>
    </Card>
  )
}

function Recent({ games, running, skip, onOpen, onPlay }: { games: LibraryGame[]; running: Set<string>; skip?: string; onOpen: (id: string) => void; onPlay: (game: LibraryGame) => void }) {
  const list = useMemo(
    () =>
      games
        .filter((g) => g.id !== skip)
        .sort((a, b) => (b.lastPlayed ?? b.addedAt) - (a.lastPlayed ?? a.addedAt))
        .slice(0, 5),
    [games, skip],
  )
  if (!list.length) return null
  return (
    <section className="grid gap-2">
      <Caption>Jump back in</Caption>
      <ul className="grid gap-2">
        {list.map((g) => (
          <li key={g.id} className="kryo-radius flex items-center gap-3 border border-border bg-card p-2">
            <Cover game={g} small className="h-12 w-8" />
            <button type="button" onClick={() => onOpen(g.id)} className="kryo-square grid min-w-0 grow gap-0.5 text-left">
              <span className="truncate text-xs font-bold text-foreground">{g.title}</span>
              <span className="truncate text-[11px] text-muted-foreground">{running.has(g.id) ? 'Running' : formatPlaytime(g.playtimeSeconds)}</span>
            </button>
            {running.has(g.id) ? null : (
              <IconButton label={`Play ${g.title}`} onClick={() => onPlay(g)}>
                <Play className="size-3.5" aria-hidden />
              </IconButton>
            )}
          </li>
        ))}
      </ul>
    </section>
  )
}

/** How hard the PC works, read every two seconds and only while this shows. */
function Performance() {
  const [s, setS] = useState<SystemStats | null>(null)
  useEffect(() => {
    let alive = true
    const read = () =>
      void call<SystemStats>('overlay_system_stats')
        .then((v) => alive && setS(v))
        .catch(() => {})
    read()
    const t = window.setInterval(read, 2000)
    return () => {
      alive = false
      window.clearInterval(t)
    }
  }, [])
  if (!s) return null
  const ram = s.ramTotalBytes ? s.ramUsedBytes / s.ramTotalBytes : 0
  return (
    <section className="grid gap-2 text-xs text-muted-foreground">
      <Caption>This PC</Caption>
      <p className="flex items-center justify-between gap-3">
        <span>Processor</span>
        <AsciiBar fraction={Math.min(1, s.cpuPercent / 100)} cells={22} />
      </p>
      <p className="flex items-center justify-between gap-3">
        <span title={`${formatBytes(s.ramUsedBytes)} of ${formatBytes(s.ramTotalBytes)}`}>Memory</span>
        <AsciiBar fraction={ram} cells={22} />
      </p>
      {s.batteryPercent !== null ? (
        <p className="flex items-center justify-between gap-3">
          <span>{s.batteryCharging ? 'Battery, charging' : 'Battery'}</span>
          <AsciiBar fraction={s.batteryPercent / 100} cells={22} />
        </p>
      ) : null}
    </section>
  )
}

function Level({ name, note, volume, muted, onVolume, onMute }: { name: string; note?: string; volume: number; muted: boolean; onVolume: (v: number) => void; onMute: () => void }) {
  return (
    <div className="grid gap-2">
      <div className="flex items-center justify-between gap-3">
        <span className="min-w-0">
          <span className="block truncate text-xs font-bold text-foreground">{name}</span>
          {note ? <span className="block truncate text-[11px] text-muted-foreground">{note}</span> : null}
        </span>
        <IconButton label={muted ? `Unmute ${name}` : `Mute ${name}`} aria-pressed={muted} onClick={onMute}>
          {muted ? <VolumeX className="size-3.5" aria-hidden /> : <Volume2 className="size-3.5" aria-hidden />}
        </IconButton>
      </div>
      <label className="flex items-center gap-4 text-xs text-muted-foreground">
        <input type="range" min={0} max={100} value={Math.round(volume * 100)} aria-label={`${name} volume`} onChange={(e) => onVolume(Number(e.target.value) / 100)} className="kryo-range min-w-0 grow accent-primary" />
        <span className="w-10 text-right tabular-nums text-foreground">{muted ? 'Muted' : `${Math.round(volume * 100)}%`}</span>
      </label>
    </div>
  )
}

/** Windows' own volume, for everything and per program. */
function Sound() {
  const [audio, setAudio] = useState<AudioState | null>(null)
  const [kryoto, setKryoto] = useState(soundsOn)
  // A level just moved here is newer than an answer that was asked for before it.
  const touched = useRef(0)
  const read = useCallback(() => {
    const asked = Date.now()
    void call<AudioState>('overlay_audio_state')
      .then((s) => asked - touched.current > 600 && setAudio(s))
      .catch(() => {})
  }, [])
  useEffect(() => {
    read()
    const t = window.setInterval(read, 2500)
    return () => window.clearInterval(t)
  }, [read])
  const change = (next: (a: AudioState) => AudioState, command: string, args: Record<string, unknown>) => {
    touched.current = Date.now()
    setAudio((a) => (a ? next(a) : a))
    // Refused (the program closed, the device went): show what is really so.
    void call(command, args).catch(() => {
      touched.current = 0
      read()
    })
  }
  const session = (pid: number, set: Partial<AudioSession>) => (a: AudioState) => ({ ...a, sessions: a.sessions.map((s) => (s.pid === pid ? { ...s, ...set } : s)) })
  return (
    <>
      {audio?.supported ? (
        <>
          <Card>
            <Level
              name="Everything"
              note={audio.deviceName}
              volume={audio.volume}
              muted={audio.muted}
              onVolume={(volume) => change((a) => ({ ...a, volume }), 'overlay_audio_set_volume', { volume })}
              onMute={() => change((a) => ({ ...a, muted: !audio.muted }), 'overlay_audio_set_mute', { muted: !audio.muted })}
            />
          </Card>
          {audio.sessions.length ? (
            <Card className="grid gap-5">
              {audio.sessions.map((s) => (
                <Level
                  key={s.pid}
                  name={s.name}
                  note={s.active ? 'Playing sound now' : undefined}
                  volume={s.volume}
                  muted={s.muted}
                  onVolume={(volume) => change(session(s.pid, { volume }), 'overlay_audio_session_volume', { pid: s.pid, volume })}
                  onMute={() => change(session(s.pid, { muted: !s.muted }), 'overlay_audio_session_mute', { pid: s.pid, muted: !s.muted })}
                />
              ))}
            </Card>
          ) : (
            <p className="text-xs text-muted-foreground">No program has sound open right now.</p>
          )}
        </>
      ) : audio ? (
        <p className="text-xs text-muted-foreground">No sound output was found on this PC.</p>
      ) : null}
      <SwitchList label="Kryoto">
        <SwitchRow
          checked={kryoto}
          onChange={(v) => {
            setKryoto(v)
            setSoundsOn(v)
          }}
          label="Sounds in the app"
          hint="Downloads, notifications, achievements and messages."
        />
      </SwitchList>
    </>
  )
}

function Queue({ list, bits }: { list: Download[]; bits: boolean }) {
  if (!list.length) return <EmptyState art={INBOX} title="No downloads" body="What you download shows here while it runs." />
  return (
    <ul className="grid gap-3">
      {list.map((d) => {
        const eta = formatEta(d)
        const unknown = d.status === 'resolving' || (d.status === 'extracting' && !d.extractTotal)
        return (
          <li key={d.id}>
            <Card className="grid gap-3">
              <div className="flex items-start justify-between gap-3">
                <span className="grid min-w-0 gap-1">
                  <b className="truncate text-sm text-foreground">{d.meta.title}</b>
                  <span className="text-[11px] tabular-nums text-muted-foreground">
                    {d.status === 'paused' ? 'Paused' : isWorking(d) ? phaseOf(d) : 'Queued'}
                    {d.status === 'downloading' && d.speed > 0 ? ` · ${formatSpeed(d.speed, bits)}` : ''}
                    {eta ? ` · ${eta}` : ''}
                  </span>
                </span>
                <span className="flex shrink-0 gap-2">
                  {d.status === 'paused' ? (
                    <IconButton label="Resume" onClick={() => void downloadsApi.resume(d.id)}>
                      <Play className="size-3.5" aria-hidden />
                    </IconButton>
                  ) : (
                    <IconButton label="Pause" onClick={() => void downloadsApi.pause(d.id)}>
                      <Pause className="size-3.5" aria-hidden />
                    </IconButton>
                  )}
                  <IconButton label="Cancel" onClick={() => void downloadsApi.cancel(d.id)}>
                    <X className="size-3.5" aria-hidden />
                  </IconButton>
                </span>
              </div>
              <AsciiBar fraction={unknown ? null : progressOf(d)} cells={30} />
            </Card>
          </li>
        )
      })}
    </ul>
  )
}
