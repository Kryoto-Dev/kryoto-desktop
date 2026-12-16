import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  Activity,
  ArrowLeft,
  BatteryCharging,
  BatteryMedium,
  Camera,
  Clock,
  Download as DownloadIcon,
  Gamepad2,
  Headphones,
  Maximize2,
  MessageCircle,
  Pause,
  Play,
  RefreshCw,
  Settings as SettingsIcon,
  Square,
  Trophy,
  Users,
  Volume2,
  VolumeX,
  Wrench,
} from '@/ui/pixel-icons'
import { Button } from '@/ui'
import { call } from '@/lib/bridge'
import { artSrc } from '@/lib/art'
import { coverFor, isCustomArt } from '@/lib/game-artwork'
import { settingsApi, useSettings } from '@/lib/settings'
import { setSoundsOn, soundsOn } from '@/lib/sound'
import { downloads as downloadsApi, isActive, progressOf, type Download } from '@/lib/downloads'
import { markSeen } from '@/ui/FeatureNotice'
import { cn } from '@/lib/utils'
import type { LibraryGame } from '@/lib/library'

/** The words of the overlay's notice, the same in Settings. */
export const COMPANION_WHERE =
  'Press Ctrl+Shift+Tab anywhere on Windows — over a borderless or windowed game, or right on your desktop — to open the Kryoto Overlay. It cannot appear over a game in exclusive fullscreen: switch the game to Borderless (or Windowed) in its own display settings.'

const SEEN = 'companion-panel'

export type CompanionState = {
  up: boolean
  gameId: string | null
}

type AudioSession = {
  pid: number
  name: string
  volume: number
  muted: boolean
  active: boolean
}

type AudioState = {
  supported: boolean
  deviceName: string
  volume: number
  muted: boolean
  sessions: AudioSession[]
}

type SystemStats = {
  cpuPercent: number
  ramUsedBytes: number
  ramTotalBytes: number
  batteryPercent: number | null
  batteryCharging: boolean
}

type GameAchievement = {
  name: string
  displayName: string
  description: string
  hidden: boolean
  achieved: boolean
}

type GameAchievements = {
  total: number
  unlocked: number
  list: GameAchievement[]
}

export type OverlayTab = 'hub' | 'chat' | 'audio' | 'downloads' | 'system'

/** Back to the previous window/game: the window goes back to how it was (companion.rs). */
export const companionBack = () => void call('companion_back').catch(() => {})

/** Leave overlay mode and keep the full Kryoto window open and focused. */
export const companionExpand = () => void call('companion_expand').catch(() => {})

/** Toggle the overlay from anywhere in the UI. */
export const companionToggle = () => void call('companion_toggle').catch(() => {})

function formatClock(now: Date) {
  const time = now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  const seconds = String(now.getSeconds()).padStart(2, '0')
  const date = now.toLocaleDateString([], { weekday: 'short', month: 'short', day: 'numeric' })
  return { time, seconds, date }
}

function formatBytes(bytes: number) {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let i = 0
  let v = bytes
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024
    i++
  }
  return `${v.toFixed(v >= 100 || i === 0 ? 0 : 1)} ${units[i]}`
}

function formatDuration(seconds: number) {
  const s = Math.max(0, Math.floor(seconds))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  const rem = s % 60
  if (h > 0) return `${h}h ${m}m`
  if (m > 0) return `${m}m ${String(rem).padStart(2, '0')}s`
  return `${rem}s`
}

function formatPlaytime(seconds: number) {
  if (!seconds || seconds < 60) return 'Just started'
  const h = seconds / 3600
  if (h >= 1) return `${h.toFixed(h >= 10 ? 0 : 1)} hrs played`
  return `${Math.round(seconds / 60)} min played`
}

function gameArtUrl(game: LibraryGame): string | null {
  const cover = coverFor(game)
  if (!cover) return null
  return isCustomArt(cover) ? artSrc(cover) : cover
}

export function CompanionOverlay({
  activeGameId,
  games,
  running,
  downloads,
  friendsSlot,
  onPlay,
  onStop,
  onInvite,
  onGameProps,
  onOpenGame,
  onBigPicture,
  onOpenFull,
  onOpenScreenshots,
  onOpenSettings,
}: {
  activeGameId: string | null
  games: LibraryGame[]
  running: Set<string>
  downloads: Download[]
  friendsSlot: ReactNode
  onPlay: (game: LibraryGame) => void
  onStop: (game: LibraryGame) => void
  onInvite: (game: LibraryGame) => void
  onGameProps: (game: LibraryGame) => void
  onOpenGame: (id: string) => void
  onBigPicture: () => void
  onOpenFull: () => void
  onOpenScreenshots: () => void
  onOpenSettings: () => void
}) {
  const settings = useSettings()
  const fresh = !!settings && !settings.seenNotices.includes(SEEN)
  const [tab, setTab] = useState<OverlayTab>('hub')
  const [now, setNow] = useState(() => new Date())
  const [stats, setStats] = useState<SystemStats | null>(null)
  const [audio, setAudio] = useState<AudioState | null>(null)
  const [uiSounds, setUiSounds] = useState(() => soundsOn())
  const [achievements, setAchievements] = useState<GameAchievements | null>(null)
  const sessionStartRef = useRef<Map<string, number>>(new Map())

  // Live clock every second.
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 1000)
    return () => window.clearInterval(timer)
  }, [])

  // Esc closes the overlay unless a dialog/menu or input is handling it.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector('[role="dialog"], [role="menu"]')) return
      companionBack()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  // Track session start times for running games.
  useEffect(() => {
    const map = sessionStartRef.current
    const current = Date.now()
    for (const id of running) {
      if (!map.has(id)) map.set(id, current)
    }
    for (const id of [...map.keys()]) {
      if (!running.has(id)) map.delete(id)
    }
  }, [running])

  const runningGames = useMemo(
    () => games.filter((g) => running.has(g.id)),
    [games, running],
  )
  const focusGame = useMemo(() => {
    if (activeGameId) {
      const found = games.find((g) => g.id === activeGameId)
      if (found) return found
    }
    return runningGames[0] ?? null
  }, [activeGameId, games, runningGames])

  const recentGames = useMemo(
    () =>
      [...games]
        .sort((a, b) => (b.lastPlayed ?? b.addedAt) - (a.lastPlayed ?? a.addedAt))
        .slice(0, 6),
    [games],
  )

  const activeDownloads = useMemo(() => downloads.filter(isActive), [downloads])
  const completedDownloads = useMemo(
    () => downloads.filter((d) => d.status === 'installed').slice(0, 4),
    [downloads],
  )

  // Poll system stats every 2 seconds while overlay is open.
  useEffect(() => {
    let alive = true
    const poll = () => {
      void call<SystemStats>('overlay_system_stats')
        .then((s) => {
          if (alive) setStats(s)
        })
        .catch(() => {})
    }
    poll()
    const id = window.setInterval(poll, 2000)
    return () => {
      alive = false
      window.clearInterval(id)
    }
  }, [])

  // Fetch audio state on mount and whenever Audio tab is active.
  const refreshAudio = useCallback(() => {
    void call<AudioState>('overlay_audio_state')
      .then(setAudio)
      .catch(() => {})
  }, [])

  useEffect(() => {
    refreshAudio()
    const interval = window.setInterval(refreshAudio, tab === 'audio' ? 2500 : 8000)
    return () => window.clearInterval(interval)
  }, [refreshAudio, tab])

  // Fetch achievements for the focused running game.
  useEffect(() => {
    if (!focusGame) {
      setAchievements(null)
      return
    }
    let alive = true
    void call<GameAchievements>('game_achievements', { id: focusGame.id })
      .then((res) => {
        if (alive) setAchievements(res)
      })
      .catch(() => {
        if (alive) setAchievements(null)
      })
    return () => {
      alive = false
    }
  }, [focusGame])

  // Persistent quick notes (per focused game, or general scratchpad).
  const noteKey = focusGame ? `kryoto.overlay.note.${focusGame.id}` : 'kryoto.overlay.note.general'
  const [note, setNote] = useState('')
  useEffect(() => {
    try {
      setNote(localStorage.getItem(noteKey) ?? '')
    } catch {
      setNote('')
    }
  }, [noteKey])
  const updateNote = (val: string) => {
    setNote(val)
    try {
      localStorage.setItem(noteKey, val)
    } catch {
      // ignore storage quota errors
    }
  }

  const setMasterVolume = (v: number) => {
    const clamped = Math.max(0, Math.min(1, v))
    setAudio((prev) => (prev ? { ...prev, volume: clamped, muted: clamped > 0 ? false : prev.muted } : prev))
    void call('overlay_audio_set_volume', { volume: clamped }).catch(() => {})
    if (clamped > 0 && audio?.muted) {
      void call('overlay_audio_set_mute', { muted: false }).catch(() => {})
    }
  }

  const toggleMasterMute = () => {
    if (!audio?.supported) return
    const next = !audio.muted
    setAudio((prev) => (prev ? { ...prev, muted: next } : prev))
    void call('overlay_audio_set_mute', { muted: next }).catch(() => {})
  }

  const setSessionVolume = (pid: number, v: number) => {
    const clamped = Math.max(0, Math.min(1, v))
    setAudio((prev) =>
      prev
        ? {
            ...prev,
            sessions: prev.sessions.map((s) => (s.pid === pid ? { ...s, volume: clamped } : s)),
          }
        : prev,
    )
    void call('overlay_audio_session_volume', { pid, volume: clamped }).catch(() => {})
  }

  const toggleSessionMute = (pid: number, muted: boolean) => {
    setAudio((prev) =>
      prev
        ? {
            ...prev,
            sessions: prev.sessions.map((s) => (s.pid === pid ? { ...s, muted } : s)),
          }
        : prev,
    )
    void call('overlay_audio_session_mute', { pid, muted }).catch(() => {})
  }

  const clock = formatClock(now)
  const ramPercent = stats && stats.ramTotalBytes > 0 ? Math.round((stats.ramUsedBytes / stats.ramTotalBytes) * 100) : 0
  const sessionSec = focusGame ? ((now.getTime() - (sessionStartRef.current.get(focusGame.id) ?? now.getTime())) / 1000) : 0

  const tabs: { id: OverlayTab; label: string; icon: typeof Gamepad2; badge?: number }[] = [
    { id: 'hub', label: focusGame ? 'Game' : 'Home', icon: Gamepad2 },
    { id: 'chat', label: 'Chat', icon: MessageCircle },
    { id: 'audio', label: 'Audio', icon: audio?.muted ? VolumeX : Volume2 },
    { id: 'downloads', label: 'Queue', icon: DownloadIcon, badge: activeDownloads.length || undefined },
    { id: 'system', label: 'System', icon: Activity },
  ]

  return (
    <div className="flex h-full flex-col bg-background text-foreground select-none">
      {/* Top Status Bar: Clock, Live Stats, Quick Mute, Expand, Close */}
      <header className="grid shrink-0 gap-2 border-b border-border bg-card px-3 py-2.5">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-baseline gap-2">
            <span className="flex items-center gap-1.5 text-base font-bold tabular-nums tracking-tight">
              <Clock className="size-3.5 text-primary" aria-hidden />
              {clock.time}
              <span className="text-[10px] font-medium text-muted-foreground">:{clock.seconds}</span>
            </span>
            <span className="text-[11px] text-muted-foreground">{clock.date}</span>
          </div>
          <div className="flex items-center gap-1">
            {audio?.supported ? (
              <Button
                size="sm"
                variant="ghost"
                className="h-7 px-2 text-xs tabular-nums"
                onClick={toggleMasterMute}
                title={audio.muted ? 'Unmute system audio' : `Mute system audio (${Math.round(audio.volume * 100)}%)`}
              >
                {audio.muted || audio.volume === 0 ? (
                  <VolumeX className="size-3.5 text-destructive" aria-hidden />
                ) : (
                  <Volume2 className="size-3.5" aria-hidden />
                )}
                <span>{audio.muted ? 'Muted' : `${Math.round(audio.volume * 100)}%`}</span>
              </Button>
            ) : null}
            <Button
              size="sm"
              variant="ghost"
              className="h-7 px-2"
              onClick={onOpenFull}
              title="Open full Kryoto window"
            >
              <Maximize2 className="size-3.5" aria-hidden />
            </Button>
            <Button size="sm" variant="outline" className="h-7 gap-1 px-2 text-xs" onClick={companionBack}>
              <ArrowLeft className="size-3" aria-hidden />
              {focusGame ? 'Back to game' : 'Close'}
            </Button>
          </div>
        </div>

        {/* Compact telemetry & shortcut strip */}
        <div className="flex items-center justify-between gap-2 text-[10px] text-muted-foreground">
          <div className="flex items-center gap-2.5 tabular-nums">
            <span className="font-bold uppercase tracking-wider text-foreground/80">Kryoto Overlay</span>
            {stats ? (
              <>
                <span>CPU {Math.round(stats.cpuPercent)}%</span>
                <span>RAM {ramPercent}%</span>
                {stats.batteryPercent !== null ? (
                  <span className="inline-flex items-center gap-1">
                    {stats.batteryCharging ? (
                      <BatteryCharging className="size-3 text-primary" aria-hidden />
                    ) : (
                      <BatteryMedium className="size-3" aria-hidden />
                    )}
                    {stats.batteryPercent}%
                  </span>
                ) : null}
              </>
            ) : null}
          </div>
          <span className="uppercase tracking-wider">Ctrl+Shift+Tab</span>
        </div>

        {fresh ? (
          <div role="note" className="grid gap-2 border border-border bg-background/60 p-2 text-[11px] leading-relaxed text-muted-foreground">
            <p>{COMPANION_WHERE}</p>
            <Button size="sm" className="w-fit" onClick={() => markSeen(SEEN)}>
              Got it
            </Button>
          </div>
        ) : null}
      </header>

      {/* Navigation Tabs */}
      <nav className="grid shrink-0 grid-cols-5 border-b border-border bg-card/60" aria-label="Overlay sections">
        {tabs.map(({ id, label, icon: Icon, badge }) => {
          const active = tab === id
          return (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={cn(
                'relative flex flex-col items-center justify-center gap-0.5 py-2 text-[10px] font-semibold uppercase tracking-wider transition-colors',
                active
                  ? 'bg-background text-foreground shadow-[inset_0_-2px_0_0_var(--color-primary)]'
                  : 'text-muted-foreground hover:bg-muted/40 hover:text-foreground',
              )}
            >
              <Icon className="size-3.5" aria-hidden />
              <span>{label}</span>
              {badge ? (
                <span className="absolute top-1 right-2 min-w-3.5 rounded-sm bg-primary px-1 text-center text-[9px] font-bold text-primary-foreground">
                  {badge}
                </span>
              ) : null}
            </button>
          )
        })}
      </nav>

      {/* Tab Body */}
      <div className="relative min-h-0 grow overflow-hidden">
        {tab === 'chat' ? (
          <div className="absolute inset-0 flex flex-col">{friendsSlot}</div>
        ) : null}

        {tab === 'hub' ? (
          <div className="h-full space-y-3 overflow-y-auto p-3">
            {/* Active / Running Game Card */}
            {focusGame ? (
              <section className="space-y-2.5 border border-border bg-card p-3">
                <div className="flex items-start gap-3">
                  {gameArtUrl(focusGame) ? (
                    <img
                      src={gameArtUrl(focusGame)!}
                      alt=""
                      className="h-16 w-12 shrink-0 border border-border object-cover"
                    />
                  ) : (
                    <div className="flex h-16 w-12 shrink-0 items-center justify-center border border-border bg-muted">
                      <Gamepad2 className="size-5 text-muted-foreground" aria-hidden />
                    </div>
                  )}
                  <div className="min-w-0 grow">
                    <div className="flex items-center gap-1.5">
                      <span className="inline-block size-2 rounded-full bg-emerald-500" />
                      <span className="text-[10px] font-bold uppercase tracking-wider text-emerald-500">
                        Running now
                      </span>
                    </div>
                    <h2 className="truncate text-sm font-bold">{focusGame.title}</h2>
                    <p className="text-[11px] text-muted-foreground tabular-nums">
                      Session {formatDuration(sessionSec)} · {formatPlaytime(focusGame.playtimeSeconds)}
                    </p>
                  </div>
                </div>

                <div className="grid grid-cols-2 gap-1.5">
                  <Button size="sm" variant="danger" onClick={() => onStop(focusGame)}>
                    <Square className="size-3" aria-hidden />
                    Stop game
                  </Button>
                  <Button size="sm" variant="primary" onClick={() => onInvite(focusGame)}>
                    <Users className="size-3" aria-hidden />
                    Invite friend
                  </Button>
                  <Button size="sm" variant="outline" onClick={() => onGameProps(focusGame)}>
                    <Wrench className="size-3" aria-hidden />
                    Properties & logs
                  </Button>
                  <Button size="sm" variant="outline" onClick={() => onOpenGame(focusGame.id)}>
                    <Maximize2 className="size-3" aria-hidden />
                    Game page
                  </Button>
                </div>

                {/* Achievements summary for running game */}
                {achievements && achievements.total > 0 ? (
                  <div className="space-y-1.5 border-t border-border pt-2">
                    <div className="flex items-center justify-between text-[11px]">
                      <span className="inline-flex items-center gap-1 font-semibold">
                        <Trophy className="size-3 text-amber-400" aria-hidden />
                        Achievements
                      </span>
                      <span className="tabular-nums text-muted-foreground">
                        {achievements.unlocked} / {achievements.total} (
                        {Math.round((achievements.unlocked / achievements.total) * 100)}%)
                      </span>
                    </div>
                    <div className="h-1.5 w-full overflow-hidden bg-muted">
                      <div
                        className="h-full bg-primary transition-all"
                        style={{ width: `${Math.round((achievements.unlocked / achievements.total) * 100)}%` }}
                      />
                    </div>
                    {achievements.list.slice(0, 3).map((a) => (
                      <div key={a.name} className="flex items-center justify-between gap-2 text-[11px]">
                        <span className={cn('truncate', a.achieved ? 'text-foreground' : 'text-muted-foreground')}>
                          {a.displayName || a.name}
                        </span>
                        <span className="shrink-0 text-[10px] uppercase tracking-wider text-muted-foreground">
                          {a.achieved ? 'Unlocked' : 'Locked'}
                        </span>
                      </div>
                    ))}
                  </div>
                ) : null}
              </section>
            ) : null}

            {/* Quick Actions */}
            <section className="space-y-1.5">
              <h3 className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">
                Quick actions
              </h3>
              <div className="grid grid-cols-2 gap-1.5">
                <Button size="sm" variant="primary" className="justify-start gap-2" onClick={onBigPicture}>
                  <Gamepad2 className="size-3.5" aria-hidden />
                  Start Big Picture
                </Button>
                <Button size="sm" variant="outline" className="justify-start gap-2" onClick={onOpenFull}>
                  <Maximize2 className="size-3.5" aria-hidden />
                  Open full Kryoto
                </Button>
                <Button size="sm" variant="outline" className="justify-start gap-2" onClick={onOpenScreenshots}>
                  <Camera className="size-3.5" aria-hidden />
                  Screenshots
                </Button>
                <Button size="sm" variant="outline" className="justify-start gap-2" onClick={onOpenSettings}>
                  <SettingsIcon className="size-3.5" aria-hidden />
                  Settings
                </Button>
              </div>
            </section>

            {/* Quick Launch Library */}
            {recentGames.length > 0 ? (
              <section className="space-y-1.5">
                <div className="flex items-center justify-between">
                  <h3 className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">
                    Quick launch
                  </h3>
                  <span className="text-[10px] text-muted-foreground">{games.length} in library</span>
                </div>
                <div className="grid gap-1.5">
                  {recentGames.map((game) => {
                    const isRunning = running.has(game.id)
                    const art = gameArtUrl(game)
                    return (
                      <div
                        key={game.id}
                        className="flex items-center justify-between gap-2 border border-border bg-card px-2 py-1.5"
                      >
                        <button
                          type="button"
                          onClick={() => onOpenGame(game.id)}
                          className="flex min-w-0 grow items-center gap-2 text-left hover:opacity-90"
                        >
                          {art ? (
                            <img src={art} alt="" className="h-8 w-6 shrink-0 border border-border object-cover" />
                          ) : (
                            <div className="flex h-8 w-6 shrink-0 items-center justify-center border border-border bg-muted">
                              <Gamepad2 className="size-3 text-muted-foreground" aria-hidden />
                            </div>
                          )}
                          <div className="min-w-0">
                            <div className="truncate text-xs font-semibold">{game.title}</div>
                            <div className="text-[10px] text-muted-foreground">
                              {isRunning ? 'Running' : formatPlaytime(game.playtimeSeconds)}
                            </div>
                          </div>
                        </button>
                        {isRunning ? (
                          <Button size="sm" variant="danger" className="h-7 px-2 text-xs" onClick={() => onStop(game)}>
                            <Square className="size-3" aria-hidden />
                            Stop
                          </Button>
                        ) : (
                          <Button size="sm" variant="primary" className="h-7 px-2 text-xs" onClick={() => onPlay(game)}>
                            <Play className="size-3" aria-hidden />
                            Play
                          </Button>
                        )}
                      </div>
                    )
                  })}
                </div>
              </section>
            ) : null}

            {/* Game / Overlay Scratchpad Notes */}
            <section className="space-y-1.5">
              <div className="flex items-center justify-between">
                <h3 className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">
                  {focusGame ? `Notes · ${focusGame.title}` : 'Quick notes'}
                </h3>
                <span className="text-[10px] text-muted-foreground">Saved locally</span>
              </div>
              <textarea
                value={note}
                onChange={(e) => updateNote(e.target.value)}
                rows={3}
                placeholder="Jot down puzzle codes, quest steps, server IPs..."
                className="w-full resize-none border border-border bg-card px-2.5 py-2 text-xs text-foreground placeholder:text-muted-foreground focus:border-primary focus:outline-none select-text"
              />
            </section>
          </div>
        ) : null}

        {tab === 'audio' ? (
          <div className="h-full space-y-3 overflow-y-auto p-3">
            {audio?.supported ? (
              <>
                {/* Master Output */}
                <section className="space-y-2.5 border border-border bg-card p-3">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex min-w-0 items-center gap-2">
                      <Headphones className="size-4 shrink-0 text-primary" aria-hidden />
                      <div className="min-w-0">
                        <div className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">
                          Master output
                        </div>
                        <div className="truncate text-xs font-semibold">{audio.deviceName}</div>
                      </div>
                    </div>
                    <Button size="sm" variant={audio.muted ? 'danger' : 'outline'} onClick={toggleMasterMute}>
                      {audio.muted ? <VolumeX className="size-3.5" aria-hidden /> : <Volume2 className="size-3.5" aria-hidden />}
                      {audio.muted ? 'Muted' : `${Math.round(audio.volume * 100)}%`}
                    </Button>
                  </div>

                  <input
                    type="range"
                    min={0}
                    max={100}
                    value={Math.round(audio.volume * 100)}
                    onChange={(e) => setMasterVolume(Number(e.target.value) / 100)}
                    aria-label="Master volume"
                    className="h-2 w-full cursor-pointer accent-primary"
                  />

                  <div className="grid grid-cols-5 gap-1">
                    {[0, 25, 50, 75, 100].map((pct) => (
                      <Button
                        key={pct}
                        size="sm"
                        variant="outline"
                        className="h-6 px-1 text-[10px] tabular-nums"
                        onClick={() => setMasterVolume(pct / 100)}
                      >
                        {pct}%
                      </Button>
                    ))}
                  </div>
                </section>

                {/* Per-App Volume Mixer */}
                <section className="space-y-2">
                  <div className="flex items-center justify-between">
                    <h3 className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">
                      App mixer ({audio.sessions.length})
                    </h3>
                    <Button size="sm" variant="ghost" className="h-6 px-1.5 text-[10px]" onClick={refreshAudio}>
                      <RefreshCw className="size-3" aria-hidden />
                      Refresh
                    </Button>
                  </div>
                  {audio.sessions.length === 0 ? (
                    <div className="border border-border bg-card p-3 text-xs text-muted-foreground">
                      No active audio sessions detected right now.
                    </div>
                  ) : (
                    <div className="grid gap-2">
                      {audio.sessions.map((s) => (
                        <div key={s.pid} className="space-y-1.5 border border-border bg-card px-2.5 py-2">
                          <div className="flex items-center justify-between gap-2">
                            <div className="flex min-w-0 items-center gap-1.5">
                              <span
                                className={cn(
                                  'inline-block size-1.5 shrink-0 rounded-full',
                                  s.active ? 'bg-emerald-500' : 'bg-muted-foreground/40',
                                )}
                              />
                              <span className="truncate text-xs font-medium">{s.name}</span>
                            </div>
                            <button
                              type="button"
                              onClick={() => toggleSessionMute(s.pid, !s.muted)}
                              className="flex items-center gap-1 text-[11px] tabular-nums text-muted-foreground hover:text-foreground"
                            >
                              {s.muted ? (
                                <VolumeX className="size-3.5 text-destructive" aria-hidden />
                              ) : (
                                <Volume2 className="size-3.5" aria-hidden />
                              )}
                              <span>{s.muted ? 'Muted' : `${Math.round(s.volume * 100)}%`}</span>
                            </button>
                          </div>
                          <input
                            type="range"
                            min={0}
                            max={100}
                            value={Math.round(s.volume * 100)}
                            onChange={(e) => setSessionVolume(s.pid, Number(e.target.value) / 100)}
                            aria-label={`${s.name} volume`}
                            className="h-1.5 w-full cursor-pointer accent-primary"
                          />
                        </div>
                      ))}
                    </div>
                  )}
                </section>
              </>
            ) : (
              <div className="border border-border bg-card p-3 text-xs text-muted-foreground">
                System audio controls are available on Windows.
              </div>
            )}

            {/* Kryoto Sound Effects */}
            <section className="flex items-center justify-between border border-border bg-card px-3 py-2.5">
              <div>
                <div className="text-xs font-semibold">Kryoto UI sounds</div>
                <div className="text-[11px] text-muted-foreground">Notification and interface chimes</div>
              </div>
              <Button
                size="sm"
                variant={uiSounds ? 'primary' : 'outline'}
                onClick={() => {
                  const next = !uiSounds
                  setUiSounds(next)
                  setSoundsOn(next)
                }}
              >
                {uiSounds ? 'On' : 'Off'}
              </Button>
            </section>
          </div>
        ) : null}

        {tab === 'downloads' ? (
          <div className="h-full space-y-3 overflow-y-auto p-3">
            <section className="space-y-2">
              <h3 className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">
                Active queue ({activeDownloads.length})
              </h3>
              {activeDownloads.length === 0 ? (
                <div className="border border-border bg-card p-3 text-xs text-muted-foreground">
                  No downloads running right now.
                </div>
              ) : (
                <div className="grid gap-2">
                  {activeDownloads.map((d) => {
                    const pct = Math.round(progressOf(d) * 100)
                    const paused = d.status === 'paused'
                    return (
                      <div key={d.id} className="space-y-2 border border-border bg-card p-2.5">
                        <div className="flex items-start justify-between gap-2">
                          <div className="min-w-0">
                            <div className="truncate text-xs font-semibold">{d.meta.title || d.fileName}</div>
                            <div className="text-[10px] text-muted-foreground tabular-nums">
                              {d.status} · {pct}%{d.speed > 0 ? ` · ${formatBytes(d.speed)}/s` : ''}
                            </div>
                          </div>
                          <div className="flex shrink-0 items-center gap-1">
                            {paused ? (
                              <Button size="sm" variant="primary" className="h-6 px-2 text-[10px]" onClick={() => void downloadsApi.resume(d.id)}>
                                <Play className="size-3" aria-hidden />
                              </Button>
                            ) : (
                              <Button size="sm" variant="outline" className="h-6 px-2 text-[10px]" onClick={() => void downloadsApi.pause(d.id)}>
                                <Pause className="size-3" aria-hidden />
                              </Button>
                            )}
                            <Button size="sm" variant="ghost" className="h-6 px-2 text-[10px]" onClick={() => void downloadsApi.cancel(d.id)}>
                              <Square className="size-3" aria-hidden />
                            </Button>
                          </div>
                        </div>
                        <div className="h-1.5 w-full overflow-hidden bg-muted">
                          <div className="h-full bg-primary transition-all" style={{ width: `${pct}%` }} />
                        </div>
                      </div>
                    )
                  })}
                </div>
              )}
            </section>

            {completedDownloads.length > 0 ? (
              <section className="space-y-2">
                <h3 className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">
                  Recently installed
                </h3>
                <div className="grid gap-1.5">
                  {completedDownloads.map((d) => {
                    const game = d.gameId ? games.find((g) => g.id === d.gameId) : null
                    return (
                      <div key={d.id} className="flex items-center justify-between gap-2 border border-border bg-card px-2.5 py-2">
                        <span className="truncate text-xs font-medium">{d.meta.title || d.fileName}</span>
                        {game ? (
                          <Button size="sm" variant="primary" className="h-6 px-2 text-[10px]" onClick={() => onPlay(game)}>
                            <Play className="size-3" aria-hidden />
                            Play
                          </Button>
                        ) : null}
                      </div>
                    )
                  })}
                </div>
              </section>
            ) : null}
          </div>
        ) : null}

        {tab === 'system' ? (
          <div className="h-full space-y-3 overflow-y-auto p-3">
            {/* Live Hardware Stats */}
            <section className="space-y-2.5 border border-border bg-card p-3">
              <h3 className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">
                Live performance
              </h3>
              <div className="space-y-2">
                <div className="space-y-1">
                  <div className="flex justify-between text-xs tabular-nums">
                    <span>CPU</span>
                    <span className="font-semibold">{stats ? `${Math.round(stats.cpuPercent)}%` : '—'}</span>
                  </div>
                  <div className="h-2 w-full overflow-hidden bg-muted">
                    <div
                      className="h-full bg-primary transition-all"
                      style={{ width: `${Math.min(100, Math.round(stats?.cpuPercent ?? 0))}%` }}
                    />
                  </div>
                </div>

                <div className="space-y-1">
                  <div className="flex justify-between text-xs tabular-nums">
                    <span>Memory</span>
                    <span className="font-semibold">
                      {stats
                        ? `${formatBytes(stats.ramUsedBytes)} / ${formatBytes(stats.ramTotalBytes)} (${ramPercent}%)`
                        : '—'}
                    </span>
                  </div>
                  <div className="h-2 w-full overflow-hidden bg-muted">
                    <div className="h-full bg-primary transition-all" style={{ width: `${ramPercent}%` }} />
                  </div>
                </div>

                {stats && stats.batteryPercent !== null ? (
                  <div className="flex items-center justify-between border-t border-border pt-2 text-xs tabular-nums">
                    <span className="inline-flex items-center gap-1.5">
                      {stats.batteryCharging ? (
                        <BatteryCharging className="size-3.5 text-primary" aria-hidden />
                      ) : (
                        <BatteryMedium className="size-3.5" aria-hidden />
                      )}
                      Battery
                    </span>
                    <span className="font-semibold">
                      {stats.batteryPercent}% {stats.batteryCharging ? '(Charging)' : ''}
                    </span>
                  </div>
                ) : null}
              </div>
            </section>

            {/* Quick Preferences */}
            {settings ? (
              <section className="space-y-2 border border-border bg-card p-3">
                <h3 className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">
                  Quick preferences
                </h3>
                <div className="flex items-center justify-between gap-2 text-xs">
                  <span>Minimize Kryoto on play</span>
                  <Button
                    size="sm"
                    variant={settings.minimizeOnPlay ? 'primary' : 'outline'}
                    className="h-7 px-2.5 text-xs"
                    onClick={() => void settingsApi.save({ ...settings, minimizeOnPlay: !settings.minimizeOnPlay })}
                  >
                    {settings.minimizeOnPlay ? 'On' : 'Off'}
                  </Button>
                </div>
                <div className="flex items-center justify-between gap-2 text-xs">
                  <span>Global overlay shortcut (Ctrl+Shift+Tab)</span>
                  <Button
                    size="sm"
                    variant={settings.companion ? 'primary' : 'outline'}
                    className="h-7 px-2.5 text-xs"
                    onClick={() => void settingsApi.save({ ...settings, companion: !settings.companion })}
                  >
                    {settings.companion ? 'On' : 'Off'}
                  </Button>
                </div>
              </section>
            ) : null}

            {/* Mode Switches */}
            <section className="grid gap-1.5">
              <Button size="sm" variant="primary" className="justify-start gap-2" onClick={onBigPicture}>
                <Gamepad2 className="size-3.5" aria-hidden />
                Launch Big Picture Mode
              </Button>
              <Button size="sm" variant="outline" className="justify-start gap-2" onClick={onOpenSettings}>
                <SettingsIcon className="size-3.5" aria-hidden />
                All Kryoto Settings
              </Button>
            </section>
          </div>
        ) : null}
      </div>
    </div>
  )
}
