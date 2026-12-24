import { useCallback, useEffect, useRef, useState } from 'react'
import { call, on } from '@/lib/bridge'
import type { Translator } from '@/i18n/core'

/** Mirrors `src-tauri/src/saves/mod.rs` and `saves/api.rs`. */

export type Allowance = { totalBytes: number; versionsPerGame: number; maxBackupBytes: number; maxRawBytes: number }
export type Usage = { bytes: number; games: number; versions: number }

export type CloudSavesStatus = {
  /** kryo.to has cloud saves on for this account (feature flag). */
  feature: boolean
  /** Settings has them on. */
  on: boolean
  perk: boolean | null
  allowance: Allowance | null
  usage: Usage | null
  lastSync: number | null
  conflicts: string[]
  /** Your own server (Settings > Cloud, Patchbay), by host; none for kryo.to. */
  endpoint?: string | null
  /** Where versions are kept: the kryo.to account, a folder on this PC, or your own server. */
  mode?: 'account' | 'local' | 'patchbay'
  /** On this PC: the folder. */
  localDir?: string | null
}

export type SaveSource = 'player' | 'emulator' | 'engine' | 'known' | 'community' | 'staff' | 'detected'

export type SaveLocation = {
  key: string
  kind: 'files' | 'registry'
  root: string
  label: string
  source: SaveSource
  sourceLabel: string
  path: string | null
  exists: boolean
  files: number
  bytes: number
  /** Registry values, for a registry location. */
  values: number
  score: number | null
  reasons: string[]
  /** Folders inside it left out of backups. */
  leftOut: string[]
}

/** A big folder inside a location, offered to leave out. */
export type HeavyFolder = { location: string; folder: string; label: string; files: number; bytes: number }

export type SaveVersion = {
  id: string
  size: number
  sha256: string
  md5: string
  fileCount: number
  machine: string | null
  createdAt: number
  parentId: string | null
}

export type GameSaveState = {
  baseVersion: string | null
  baseHash: string | null
  lastBackupAt: number | null
  lastRestoreAt: number | null
  cloudHead: SaveVersion | null
  conflict: boolean
  error: string | null
  tooBig: boolean
  /** Too big as they are, but packing small fits (sync.rs size check). */
  compressible: boolean
  /** About how big they pack small, from the last size check that stopped a backup. */
  packedEstimate: number | null
  /** The player chose Compress and back up: packed small whenever only that fits. */
  compress: boolean
}

/** How a game's saves are found (src-tauri saves/precise.rs and tracer.rs). */
export type SaveFinding = {
  mode: 'precise' | 'smart'
  /** Precise finding works on this PC (Windows). */
  canPrecise: boolean
  /** The next session asks Windows for administrator to find them precisely. */
  preciseNext: boolean
  preciseFound: boolean
  preciseDeclined: boolean
  preciseSessions: number
}

export type GameSaves = {
  identity: { key: string; aliases: string[]; appid: string | null }
  feature: boolean
  on: boolean
  perk: boolean | null
  finding: SaveFinding
  locations: SaveLocation[]
  suggestions: SaveLocation[]
  /** Locations taken off, to put back. */
  ignored: SaveLocation[]
  heavy: HeavyFolder[]
  files: number
  bytes: number
  registryValues: number
  truncated: boolean
  state: GameSaveState
  /** The biggest one backup can be, packed. */
  maxBackupBytes: number
  /** The most save data one backup can hold, packed small. */
  maxRawBytes: number
  localBackups: { file: string; createdAt: number; size: number }[]
}

export type SavesPrompt =
  | {
      gameId: string
      title: string
      kind: 'conflict' | 'restore'
      cloud: { machine: string | null; createdAt: number; size: number; files: number }
      local: { files: number; bytes: number; lastBackupAt: number | null; changedAt: number | null }
    }
  | {
      gameId: string
      title: string
      /** The game plays as the account's Steam id; its earlier saves are under another (KB-0376, steam_id.rs). */
      kind: 'idMoved'
      earlier: IdFolder
      current: IdFolder
    }

/** A save folder named after a Steam id. */
export type IdFolder = { path: string; files: number; bytes: number; changedAt: number | null }

/** Answers to a saves question: the cloud ones, and the Steam id one's (`bring`, `never`). */
export type SavesAnswer = 'cloud' | 'local' | 'later' | 'bring' | 'never'

export const cloudSaves = {
  status: () => call<CloudSavesStatus>('cloud_saves_status'),
  refresh: () => call<CloudSavesStatus>('cloud_saves_refresh'),
  game: (id: string) => call<GameSaves>('cloud_saves_game', { id }),
  location: (id: string, key: string, action: 'keep' | 'ignore' | 'restore') => call<void>('cloud_saves_location', { id, key, action }),
  addFolder: (id: string, path: string) => call<void>('cloud_saves_add_folder', { id, path }),
  /** Leave a folder inside a location out of backups (`on`), or back in. */
  leaveOut: (id: string, key: string, folder: string, on: boolean) => call<void>('cloud_saves_leave_out', { id, key, folder, on }),
  /** Find this game's saves precisely the next time it is played, or not. */
  findPrecisely: (id: string, on: boolean) => call<void>('cloud_saves_find_precisely', { id, on }),
  /** `over`: this PC's saves win a conflict. `compress`: pack them small when only that fits, from now on. */
  backup: (id: string, over = false, compress = false) => call<string>('cloud_saves_backup', { id, over, compress }),
  versions: (id: string) => call<SaveVersion[]>('cloud_saves_versions', { id }),
  restore: (id: string, versionId: string) => call<string>('cloud_saves_restore', { id, versionId }),
  restoreLocal: (id: string, file: string) => call<string>('cloud_saves_restore_local', { id, file }),
  answer: (id: string, choice: SavesAnswer) => call<void>('cloud_saves_answer', { id, choice }),
  library: () =>
    call<{ id: string; title: string; lastBackupAt: number | null; conflict: boolean; error: string | null; tooBig: boolean }[]>('cloud_saves_library'),
}

/** How far a backup or restore is (src-tauri saves/sync.rs `Progress`). */
export type SaveProgress = {
  gameId: string
  phase: 'scanning' | 'packing' | 'uploading' | 'checking' | 'downloading' | 'restoring' | 'done'
  /** Bytes; 0 of 0 when the step cannot be counted. */
  done: number
  total: number
}

/** Message keys. */
export const PHASE_LABEL: Record<Exclude<SaveProgress['phase'], 'done'>, string> = {
  scanning: 'game.saves.checkingSaves',
  packing: 'game.saves.packing',
  uploading: 'game.saves.uploading',
  checking: 'game.saves.verifying',
  downloading: 'bigpicture.screensaver.downloading',
  restoring: 'game.saves.puttingSavesBack',
}

/** A backup or restore of this game while it runs, or null. */
export function useSaveProgress(id: string) {
  const [p, setP] = useState<SaveProgress | null>(null)
  useEffect(() => {
    setP(null)
    let stop: (() => void) | undefined
    let cancelled = false
    void on<SaveProgress>('cloud-saves-progress', (e) => {
      if (cancelled || e.gameId !== id) return
      setP(e.phase === 'done' ? null : e)
    }).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [id])
  return p
}

/** The account's cloud-saves status, kept current. */
export function useCloudSavesStatus() {
  const [s, setS] = useState<CloudSavesStatus | null>(null)
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void cloudSaves.status().then((v) => !cancelled && setS(v)).catch(() => {})
    void on<CloudSavesStatus>('cloud-saves', (v) => !cancelled && setS(v)).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
  return s
}

/** One game's saves, reloaded whenever the native side says they changed. */
export function useGameSaves(id: string) {
  const [data, setData] = useState<GameSaves | null>(null)
  const [error, setError] = useState<string | null>(null)
  const request = useRef(0)
  const load = useCallback(() => {
    const n = ++request.current
    void cloudSaves
      .game(id)
      .then((d) => {
        if (n !== request.current) return
        setData(d)
        setError(null)
      })
      .catch((e: unknown) => n === request.current && setError(String(e)))
  }, [id])
  useEffect(() => {
    setData(null)
    load()
    let stop: (() => void) | undefined
    let cancelled = false
    void on<{ gameId: string }>('cloud-saves-game', (e) => e.gameId === id && load()).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      request.current++
      stop?.()
    }
  }, [id, load])
  return { data, error, reload: load }
}

const MB = 1024 * 1024

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`
  if (n < MB) return `${Math.max(1, Math.round(n / 1024))} KB`
  if (n < 1024 * MB) return `${(n / MB).toFixed(n < 10 * MB ? 1 : 0)} MB`
  return `${(n / (1024 * MB)).toFixed(1)} GB`
}

export function formatAgo(t: Translator['t'], unix: number | null | undefined): string {
  if (!unix) return t('library.ago.never')
  const s = Math.max(0, Math.floor(Date.now() / 1000) - unix)
  if (s < 60) return t('library.ago.now')
  if (s < 3600) return t('library.ago.minutes', { count: Math.floor(s / 60) })
  if (s < 86400) return t('library.ago.hours', { count: Math.floor(s / 3600) })
  return new Date(unix * 1000).toLocaleDateString()
}
