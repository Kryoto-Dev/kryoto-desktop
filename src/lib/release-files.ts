/**
 * A release's own file list (src-tauri release_files.rs): Check files, the
 * files it names, and getting them back. The words for what each file is live
 * here, so the game page's antivirus card, Properties > Emulator & fixes and
 * the notification after a failed start say it the same way.
 *
 * Pure apart from `files`, for the tests beside it.
 */

import type { Translator } from '../i18n/core'

type Tr = Translator['t']

/** What a listed file is (kryo.to lib/release-files-summary.ts `ROLES`). */
export type FileRole = 'game' | 'emulator-added' | 'emulator-replaced' | 'fix' | 'kryoto' | 'other'
export type FileProblem = 'missing' | 'broken' | 'changed'
export type FileFinding = { path: string; role: FileRole; problem: FileProblem }

/** release_files.rs `CheckReport`. */
export type FilesReport = {
  releaseId: string
  at: number
  full: boolean
  files: number
  hashed: number
  skipped: number
  missing: FileFinding[]
  broken: FileFinding[]
  changed: number
  changedSample: FileFinding[]
  cancelled: boolean
}

/** release_files.rs `FilesState`. */
export type FilesState = {
  list: 'yes' | 'none' | 'unknown'
  files: number
  report: FilesReport | null
  checking: boolean
  downloadSize: string | null
}

/** release_files.rs `Restored`. */
export type FilesRestored = { restored: string[]; fromArchive: number; left: string[]; downloadSize: string | null }

export type FilesProgress = { gameId: string; done: number; total: number; bytesDone: number; bytesTotal: number }
export type RestoreProgress = { gameId: string; text: string; percent: number | null }

/** What each kind of file is, in a few words. */
export function roleWords(t: Tr, role: FileRole): string {
  switch (role) {
    case 'emulator-added':
      return t('game.files.roleAdded')
    case 'emulator-replaced':
      return t('game.files.roleReplaced')
    case 'fix':
      return t('game.files.roleFix')
    case 'kryoto':
      return t('game.files.roleKryoto')
    default:
      return t('game.files.roleGame')
  }
}

/** The file's own name, without its folder. */
export const fileName = (path: string) => path.split('/').pop() || path

/** "2 files are missing", "1 file is damaged". */
export function countLine(t: Tr, n: number, problem: 'missing' | 'broken'): string {
  return t(problem === 'missing' ? 'game.files.countMissing' : 'game.files.countDamaged', { count: n })
}

/** Only what raises the card: missing files and broken emulator programs. */
export function alarms(findings: FileFinding[]): FileFinding[] {
  return findings.filter((f) => f.problem === 'missing' || f.problem === 'broken')
}

/**
 * One plain sentence per problem, for a notification or a log line:
 * "2 files are missing: steam_api64.dll (added by the emulator), PlayGTAV.exe (part of the game)."
 * `max` names at most that many files in each, then "and N more".
 */
export function plainSummary(t: Tr, findings: FileFinding[], max = 3): string {
  const parts: string[] = []
  for (const problem of ['missing', 'broken'] as const) {
    const these = findings.filter((f) => f.problem === problem)
    if (!these.length) continue
    const named = these.slice(0, max).map((f) => `${fileName(f.path)} (${roleWords(t, f.role)})`)
    const more = these.length > max ? ` ${t('library.players.andMore', { count: these.length - max })}` : ''
    parts.push(`${countLine(t, these.length, problem)}: ${named.join(', ')}${more}.`)
  }
  return parts.join(' ')
}

/** "just now", "5 minutes ago", "on 3 Nov": when the last check ran. */
export function checkedWhen(t: Tr, at: number, now = Date.now() / 1000): string {
  const s = Math.max(0, Math.round(now - at))
  if (s < 60) return t('library.ago.now')
  if (s < 3600) return t('game.files.minutesAgo', { count: Math.round(s / 60) })
  if (s < 86400) return t('game.files.hoursAgo', { count: Math.round(s / 3600) })
  return t('game.files.onDate', { date: new Date(at * 1000).toLocaleDateString(undefined, { day: 'numeric', month: 'short' }) })
}

/** What a finished Get the files back says. */
export function restoredLine(t: Tr, r: FilesRestored): string {
  const back = r.restored.length
  const parts: string[] = []
  if (back) {
    if (r.fromArchive === back) parts.push(t('game.files.backAllKept', { count: back }))
    else if (r.fromArchive) parts.push(t('game.files.backSomeKept', { count: back, kept: r.fromArchive }))
    else parts.push(t('game.files.back', { count: back }))
  }
  if (r.left.length) {
    parts.push(
      r.downloadSize
        ? t('game.files.leftSize', { count: r.left.length, size: r.downloadSize })
        : t('game.files.left', { count: r.left.length }),
    )
  }
  return parts.join(' ') || t('game.files.nothingMissing')
}
