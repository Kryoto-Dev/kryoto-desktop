import type { Download } from '@/lib/downloads'
import type { LibraryGame } from '@/lib/library'

/**
 * Whether an installed game has an update, and how far along it is: one answer
 * for its button, its tile, the sidebar, its menu, Big Picture and Downloads
 * (shell/Shell.tsx works it out, library/useAutoUpdates.ts asks kryo.to).
 */

/** Marks a "latest" that is the installed build number uploaded again (library.ts `latestFor`). */
export const NEW_UPLOAD = ' (new upload)'

/** What kryo.to said a game's current build is, when, and about which installed file. */
export type Latest = { version: string | null; at: number; sha: string | null }

/**
 * `available`: Update was not pressed yet, and the game asks. `waiting`: it
 * updates by itself once its turn comes. The rest is its row in Downloads.
 */
export type GameUpdate = {
  state: 'available' | 'waiting' | 'queued' | 'going' | 'paused'
  /** The build it goes to, as kryo.to names it; null when only the row is known. */
  version: string | null
  /** The installed build again, uploaded anew. */
  newUpload: boolean
  /** 0 to 1, for a row in Downloads. */
  progress: number
  /** That row. */
  row: string | null
}

type Installed = Pick<LibraryGame, 'slug' | 'version' | 'buildSha' | 'unverified' | 'keepFiles' | 'pinnedVersion' | 'autoUpdate' | 'launcher'>
type Row = Pick<Download, 'id' | 'slug' | 'url' | 'status' | 'addon' | 'addonRelease'>

/** A game an update may be offered for: from kryo.to, on a known build, not kept on it, its files not the player's own, and not Steam's (or another launcher's) to update. */
export function followsUpdates(g: Installed): boolean {
  return !!g.slug && !g.launcher && (!!g.version || !!g.buildSha || !!g.unverified) && !g.keepFiles && !(g.pinnedVersion && g.pinnedVersion === g.version)
}

/**
 * Updates: Automatic. The game's own answer, else Settings' for one installed
 * before games had their own. A guest is always asked: the mirrors can want a
 * page passed. So is a copy from the player's own file, perhaps a repack.
 */
export function updatesByItself(g: Pick<Installed, 'unverified' | 'autoUpdate'>, usual: boolean, guest = false): boolean {
  return !guest && !g.unverified && (g.autoUpdate ?? usual)
}

/** The newer build kryo.to has for the game, or null. */
export function newerBuild(g: Installed, latest: Latest | undefined): string | null {
  const v = latest?.version
  if (!v || !followsUpdates(g) || v === (g.version ?? '')) return null
  // "Uploaded again" was said about a file that is not the installed one any more.
  if (v.endsWith(NEW_UPLOAD) && (latest.sha ?? null) !== (g.buildSha ?? null)) return null
  return v
}

/** The row that brings the game a build: not an add-on, a change of its parts (`kdn:`), or one that ended. */
export function buildRow<R extends Row>(g: Pick<Installed, 'slug'>, rows: readonly R[]): R | null {
  return (
    rows.find(
      (d) => !!g.slug && d.slug === g.slug && !d.addon && !d.addonRelease && !d.url.startsWith('kdn:') && !['installed', 'failed', 'canceled'].includes(d.status),
    ) ?? null
  )
}

export function gameUpdate<R extends Row>(
  g: Installed,
  latest: Latest | undefined,
  rows: readonly R[],
  progress: (row: R) => number,
  byItself: boolean,
): GameUpdate | null {
  const version = newerBuild(g, latest)
  const newUpload = !!version?.endsWith(NEW_UPLOAD)
  const row = buildRow(g, rows)
  if (row) return { state: row.status === 'queued' ? 'queued' : row.status === 'paused' ? 'paused' : 'going', version, newUpload, progress: progress(row), row: row.id }
  // The player's own file with the same number is not behind: Kryoto's copy is
  // in the game's menu (`ownCopyOffer`), and Play stays Play.
  if (!version || (newUpload && g.unverified)) return null
  return { state: byItself ? 'waiting' : 'available', version, newUpload, progress: 0, row: null }
}

/** Whether kryo.to's copy can replace the player's own file of the same build. */
export const ownCopyOffer = (g: Installed, latest: Latest | undefined): boolean => !!g.unverified && !!newerBuild(g, latest)?.endsWith(NEW_UPLOAD)

const HOUR = 60 * 60 * 1000

/**
 * Whether kryo.to is asked about the game again. One request each, so what it
 * said is kept over restarts: 6 hours for a game that updates by itself, a day
 * for one that asks (its own page asks whenever it is opened).
 */
export function dueForCheck(latest: Latest | undefined, byItself: boolean, now: number): boolean {
  return !latest || now - latest.at >= (byItself ? 6 : 24) * HOUR || latest.at > now
}
