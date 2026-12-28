import type { Download } from './downloads'
import type { LibraryFolder } from '../downloads/FolderChoice'

/**
 * When Settings suggests running a Kryoto Node: the one place these numbers
 * live. kryo.to's node minimums are 250 GB of room, 20 Mbit/s up and 4
 * players (kryo.to lib/nodes, `minimums` in `GET /api/nodes/keeper`); Desktop
 * cannot measure upload, so it asks for more of what it can see, leaving room
 * for the player's own games.
 */
export const NODE_INVITE = {
  /** Free on the drive of the default library folder. */
  minFreeBytes: 500e9,
  /** Download speed of a finished install, in bits a second. */
  minBitsPerSec: 100e6,
  /** A fetch counts as sustained only when it ran this long and brought this much. */
  minSeconds: 30,
  minBytes: 1e9,
} as const

export type NodeFit = {
  /** The fastest sustained download, bits a second. */
  bitsPerSec: number
  freeBytes: number
  /** True on an SSD, null when the PC cannot tell (never a hard disk). */
  ssd: boolean | null
}

/**
 * The fastest sustained download among finished KDN installs. A KDN row
 * counts only what its last run fetched (`received`, set back to 0 on each
 * run, kdn.rs) from its start to putting the game in place, so a paused and
 * resumed install is never counted faster than it was. Other rows keep the
 * bytes from before a pause, so they are left out.
 */
export function sustainedSpeed(rows: readonly Download[]): number {
  let best = 0
  for (const d of rows) {
    if (d.status !== 'installed' || !d.kdn || !d.startedAt || !d.unpackStartedAt) continue
    const secs = d.unpackStartedAt - d.startedAt
    if (secs < NODE_INVITE.minSeconds || d.received < NODE_INVITE.minBytes) continue
    best = Math.max(best, (d.received * 8) / secs)
  }
  return best
}

/** Whether this PC looks like a good node, with the reasons measured; null when it does not. */
export function nodeFit(rows: readonly Download[], folders: readonly LibraryFolder[]): NodeFit | null {
  const library = folders.find((f) => f.isDefault) ?? folders[0]
  if (!library?.exists || library.free < NODE_INVITE.minFreeBytes || library.hardDisk === true) return null
  const bitsPerSec = sustainedSpeed(rows)
  if (bitsPerSec < NODE_INVITE.minBitsPerSec) return null
  return { bitsPerSec, freeBytes: library.free, ssd: library.hardDisk === false ? true : null }
}
