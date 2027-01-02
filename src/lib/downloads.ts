import { useEffect, useState } from 'react'
import { call, on } from '@/lib/bridge'
import type { LaunchEntry } from '@/lib/library'
import type { Translator } from '@/i18n/core'
import type { ArchiveLook } from '@/lib/from-file'

type Tr = Translator['t']

/** Mirrors `src-tauri/src/downloads.rs`. */
export type DownloadStatus =
  | 'queued'
  | 'resolving'
  | 'downloading'
  | 'paused'
  | 'verifying'
  | 'extracting'
  | 'installed'
  | 'failed'
  | 'canceled'

export type Download = {
  id: string
  slug: string | null
  url: string
  fileName: string
  archivePath: string
  total: number | null
  received: number
  speed: number
  extracted: number
  extractTotal: number | null
  status: DownloadStatus
  error: string | null
  installDir: string | null
  gameId: string | null
  addedAt: number
  finishedAt: number | null
  /** When its turn last began, and when its unpack began (seconds): how long each part took. */
  startedAt?: number | null
  unpackStartedAt?: number | null
  /** kryo.to's SHA-256 for this file, when it lists one. */
  sha256: string | null
  verified: boolean
  /** The archive failed its checksum and is kept: Install anyway, or Retry. */
  hashMismatch?: boolean
  /** Set when the file is one of the game's add-ons: its name. */
  addon: string | null
  /** Added from a game's Add-ons & DLC card: the add-on's id on kryo.to. */
  addonRelease?: string | null
  /** Installed, but the unpacker reported damaged files: what to tell the player. */
  warning?: string | null
  /** From a mirror rather than our own copy. */
  mirror?: { page: string; host: string } | null
  /** A build other than the current one, picked under Versions. */
  release?: string | null
  /** Place in the queue: lower goes first. */
  queueOrder?: number
  /** The file's ETag when it started, so a resume can tell a replaced file. */
  etag?: string | null
  /** What it is waiting on right now ("Connection lost. Trying again in 8 s."). */
  notice?: string | null
  /** The library folder picked for it; none is the default. */
  libraryDir?: string | null
  /** Waiting for the player to say which library folder it goes in. */
  askFolder?: boolean
  /** KDN: the DLC and languages picked for it. On an installed game's row: the change it makes. */
  parts?: string[] | null
  /** Waiting for the player to pick them. */
  askParts?: boolean
  /** "Updates" as answered for it; none: as Settings says. */
  autoUpdate?: boolean | null
  /** KDN is not open to this account now, in kryo.to's words (in `error` too), with its page that explains it. */
  locked?: { message: string; learnMore?: string } | null
  /** The archive is the player's own file, installed from where it is (from_file.rs). */
  fromFile?: boolean
  /** The player agreed to install their file although it matches nothing on kryo.to. */
  notVerified?: boolean
  /** A KDN release, installed while it downloads (src-tauri kdn.rs): `extracted`
   *  of `extractTotal` is what is in place, `received` of `total` the download. */
  kdn?: { manifestId: string } | null
  /** Bytes a second written to the disk (KDN rows). */
  diskSpeed?: number
  /** It installs to a hard disk (KDN rows). */
  hardDisk?: boolean
  /** Sealed bytes Kryoto Nodes sent and that were checked (KDN rows; src-tauri `from_nodes`). */
  fromNodes?: number
  /** Why it waits or goes slowly (src-tauri download_rules.rs). `from` is minutes past midnight. */
  hold?: { why: 'hours'; from: number } | { why: 'playing' } | { why: 'slowed' } | { why: 'close'; title: string } | null
  meta: {
    title: string
    cover: string | null
    hero: string | null
    logo?: string | null
    header?: string | null
    executable: string
    entries: LaunchEntry[]
    source: string | null
    version: string | null
    sizeBytes: number | null
    /** The installed game's size as kryo.to lists it: what the drive needs with HatchZip. */
    installBytes?: number | null
    nsfw?: boolean
    /** The Steam branch the listing builds from (`public`, or a beta such as `gb27`). */
    steamBranch?: string | null
  }
}

export type Notice = {
  title: string
  body: string
  gameId: string | null
  /** The sound that goes with it (lib/sound-recipes.ts); the notification one when absent. */
  sound?: 'ready' | 'achievement' | 'error' | 'downloadFailed' | 'screenshot'
  /** What a click on it over a game opens: an achievement's name. */
  about?: string
}

/** What the PC does once every download is done (suggestion #81); `at` while counting down to it. */
export type WhenDone = { action: 'start' | 'sleep' | 'shutdown' | null; at: number | null; /** Counting down to `start`: the game. */ gameId?: string | null }

/** One DLC or language of a KDN release (src-tauri kdn.rs `PartChoice`). */
export type PartChoice = { id: string; name: string; ticked: boolean; installSize: number; downloadSize: number }

/** What a new install can choose, and what the game takes without any of it. */
export type RowParts = { parts: PartChoice[]; installSize: number; downloadSize: number }

export const downloads = {
  list: () => call<Download[]>('downloads_list'),
  /** Sleep or shut down when the queue finishes; `null` is do nothing, and cancels a countdown. */
  whenDone: (action: WhenDone['action']) => call<WhenDone>('downloads_when_done', { action }),
  /** Update an installed game to kryo.to's current build. `byItself`: nobody pressed anything. */
  update: (gameId: string, byItself: boolean) => call<void>('game_update', { id: gameId, byItself }),
  /** "Updates" for the game a waiting download installs. */
  setUpdates: (id: string, auto: boolean) => call<void>('download_set_updates', { id, auto }),
  pause: (id: string) => call<void>('download_pause', { id }),
  resume: (id: string) => call<void>('download_resume', { id }),
  /** A row KDN is locked for carries on from one of its mirrors. */
  takeMirror: (id: string) => call<void>('download_take_mirror', { id }),
  /** Install an archive that failed its checksum, at the player's word. */
  installAnyway: (id: string) => call<void>('download_install_anyway', { id }),
  cancel: (id: string) => call<void>('download_cancel', { id }),
  /** Where a download waiting on `askFolder` goes; `alwaysDefault` stops asking. */
  pickFolder: (id: string, folder: string, alwaysDefault: boolean) => call<void>('download_pick_folder', { id, folder, alwaysDefault }),
  /** The DLC and languages a waiting download can choose between; empty when there are none. */
  rowParts: (id: string) => call<RowParts>('kdn_row_parts', { id }),
  /** The ones it installs; null for the usual ones. */
  pickParts: (id: string, parts: string[] | null) => call<void>('download_pick_parts', { id, parts }),
  /** Those of an installed KDN game, ticked as they are now. */
  gameParts: (gameId: string) => call<PartChoice[]>('kdn_game_parts', { gameId }),
  /** Change them: a download that adds the ticked ones and removes the others. Its row's id. */
  setParts: (gameId: string, parts: string[]) => call<string>('kdn_set_parts', { gameId, parts }),
  remove: (id: string) => call<void>('download_remove', { id }),
  /** Reorder the queue. `now` puts it first and steps the running one aside, like Steam. */
  move: (id: string, to: 'up' | 'down' | 'top' | 'now') => call<void>('download_move', { id, to }),
  /** Download a game from one of its mirrors. `release` names a build other than the current one. */
  mirror: (url: string, slug: string, title: string | null, release: string | null) =>
    call<void>('download_mirror', { url, slug, title, release }),
  /** An archive the player already has: checked, and which game it is for (`slug` when they picked it). */
  look: (path: string, slug: string | null) => call<ArchiveLook>('archive_look', { path, slug }),
  /** Install it from where it is, as a finished download; `anyway` when it will go in not verified. Its row's id. */
  installFile: (path: string, slug: string, title: string | null, anyway: boolean) => call<string>('archive_install', { path, slug, title, anyway }),
}

export const isActive = (d: Download) =>
  d.status === 'downloading' || d.status === 'verifying' || d.status === 'extracting' || d.status === 'queued' || d.status === 'resolving'

/** The one moving now: asking its mirror, fetching, checking or unpacking. */
export const isWorking = (d: Download) =>
  d.status === 'resolving' || d.status === 'downloading' || d.status === 'verifying' || d.status === 'extracting'

/** Overall progress 0..1: downloading to 85%, checking to 90%, unpacking the rest. */
export function progressOf(d: Download): number {
  if (d.status === 'installed') return 1
  const part = d.extractTotal ? Math.min(1, d.extracted / d.extractTotal) : 0
  // KDN: what is written is installed, so one bar from start to end (downloads.rs `overall_progress`).
  // Downloaded and waiting for its game to close: all but there.
  if (d.kdn) return d.status === 'extracting' || d.hold?.why === 'close' ? Math.max(0.99, part) : part
  // The player's own file: nothing to download, so checking it is the first
  // part of the bar and unpacking the rest (src-tauri downloads.rs `overall_progress`).
  if (d.fromFile) {
    if (d.status === 'verifying') return 0.4 * part
    if (d.status === 'extracting') return d.extractTotal ? 0.4 + 0.6 * part : 0.7
    return 0
  }
  if (d.status === 'verifying') return 0.85 + 0.05 * part
  if (d.status === 'extracting') return d.extractTotal ? 0.9 + 0.1 * part : 0.95
  return d.total ? Math.min(1, d.received / d.total) * 0.85 : 0
}

/** Minutes past midnight as this PC writes a time: 23:00, or 11:00 PM. */
export function formatMinute(minute: number): string {
  return new Date(2000, 0, 1, 0, minute).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
}

/** What the download is doing, in one word, for labels. */
export function phaseOf(t: Tr, d: Download): string {
  if (d.status === 'resolving') return d.mirror ? t('downloads.phase.asking', { host: d.mirror.host }) : t('downloads.phase.starting')
  if (d.status === 'verifying') return d.fromFile ? t('downloads.phase.checkingFile') : t('downloads.phase.checking')
  if (d.status === 'extracting') return d.addon ? t('downloads.phase.applying') : t('downloads.phase.installing')
  return t('downloads.phase.downloading')
}

/** The "When downloads finish" choice, kept current by its event. */
export function useWhenDone() {
  const [state, setState] = useState<WhenDone>({ action: null, at: null })
  useEffect(() => {
    let cancelled = false
    let stop: (() => void) | undefined
    void call<WhenDone>('downloads_when_done_get').then((w) => !cancelled && setState(w)).catch(() => {})
    void on<WhenDone>('downloads-when-done', (w) => !cancelled && setState(w)).then((fn) => {
      if (cancelled) fn()
      else stop = fn
    })
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
  return state
}

type DownloadWatch = {
  list: Download[]
  loading: boolean
  error: string | null
  listeners: Set<() => void>
  stop: (() => void) | undefined
  started: boolean
}

const watch: DownloadWatch = { list: [], loading: true, error: null, listeners: new Set(), stop: undefined, started: false }

function notifyDownloads() {
  for (const listener of watch.listeners) listener()
}

function startDownloadWatch() {
  if (watch.started) return
  watch.started = true
  watch.loading = true
  watch.error = null
  let receivedEvent = false
  void downloads.list().then((l) => {
    if (!receivedEvent) {
      watch.list = l
      watch.loading = false
      notifyDownloads()
    }
  }).catch(() => {
    if (!receivedEvent) {
      watch.error = 'Couldn’t load your downloads. Try again.'
      watch.loading = false
      notifyDownloads()
    }
  })
  void on<Download[]>('downloads', (l) => {
    receivedEvent = true
    watch.list = l
    watch.loading = false
    watch.error = null
    notifyDownloads()
  }).then((fn) => {
    watch.stop = fn
  }).catch(() => {
    watch.error = 'Couldn’t watch download updates. Try again.'
    notifyDownloads()
  })
}

/** The live list, kept current by the `downloads` event. One listener is shared by every screen. */
export function useDownloads() {
  const [, setTick] = useState(0)
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    startDownloadWatch()
    const listener = () => setTick((n) => n + 1)
    watch.listeners.add(listener)
    return () => {
      watch.listeners.delete(listener)
      if (watch.listeners.size === 0) {
        watch.stop?.()
        watch.stop = undefined
        watch.started = false
      }
    }
  }, [attempt])
  return {
    list: watch.list,
    loading: watch.loading,
    error: watch.error,
    retry: () => {
      watch.started = false
      watch.stop?.()
      setAttempt((n) => n + 1)
    },
  }
}

export function formatBytes(n: number | null | undefined): string {
  if (!n || n <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  const i = Math.min(units.length - 1, Math.floor(Math.log(n) / Math.log(1000)))
  const v = n / 1000 ** i
  return `${v >= 100 || i === 0 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`
}

/**
 * A speed, in bytes a second, as the player chose to read it (Settings >
 * Downloads, suggestion #105): MB/s as before, or megabits a second (Mbps),
 * the unit internet plans are sold in, decimal like them.
 */
export function formatSpeed(bytesPerSec: number | null | undefined, bits = false): string {
  if (!bits) return `${formatBytes(bytesPerSec)}/s`
  const b = Math.max(0, bytesPerSec ?? 0) * 8
  if (b >= 1e9) return `${(b / 1e9).toFixed(b >= 1e11 ? 0 : 1)} Gbps`
  if (b >= 1e6) return `${(b / 1e6).toFixed(b >= 1e8 ? 0 : 1)} Mbps`
  return `${(b / 1e3).toFixed(0)} kbps`
}

const etaOf = (d: Download) => (d.status !== 'downloading' || !d.speed || !d.total ? null : (d.total - d.received) / d.speed)

export function formatEta(t: Tr, d: Download): string | null {
  const s = etaOf(d)
  return s === null ? null : formatLeft(t, s)
}

/** The same without its "left", for a place whose label already says so. */
export function formatEtaTime(t: Tr, d: Download): string | null {
  const s = etaOf(d)
  return s === null ? null : t(`downloads.time.${spanOf(s).unit}`, { count: spanOf(s).count })
}

/** A moment (seconds since 1970) as a clock time, with the day when it was not today. */
export function formatClock(seconds: number): string {
  const at = new Date(seconds * 1000)
  const time = at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  return at.toDateString() === new Date().toDateString() ? time : `${at.toLocaleDateString()} ${time}`
}

/** How long something took, in seconds, said briefly ("2 h 5 min"). */
export function formatTook(t: Tr, seconds: number): string {
  const s = Math.max(0, Math.round(seconds))
  if (s < 60) return t('downloads.took.seconds', { count: s })
  const m = Math.round(s / 60)
  if (m < 60) return t('downloads.time.minutes', { count: m })
  return m % 60 ? t('downloads.took.hoursMinutes', { hours: Math.floor(m / 60), minutes: m % 60 }) : t('downloads.time.hours', { count: Math.floor(m / 60) })
}

/** Seconds still to go, said the way the Downloads page says it. */
export function formatLeft(t: Tr, seconds: number): string {
  const { unit, count } = spanOf(seconds)
  return t(`downloads.left.${unit}`, { count })
}

function spanOf(seconds: number): { unit: 'seconds' | 'minutes' | 'hours'; count: string } {
  const s = Math.max(0, seconds)
  if (s < 60) return { unit: 'seconds', count: String(Math.ceil(s)) }
  if (s < 3600) return { unit: 'minutes', count: String(Math.ceil(s / 60)) }
  return { unit: 'hours', count: (s / 3600).toFixed(1) }
}
