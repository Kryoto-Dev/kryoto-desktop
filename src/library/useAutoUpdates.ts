import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { fetchCatalogGame, latestFor, type LibraryGame } from '@/lib/library'
import { isActive, progressOf, type Download } from '@/lib/downloads'
import { dueForCheck, followsUpdates, gameUpdate, newerBuild, NEW_UPLOAD, updatesByItself, type GameUpdate, type Latest } from '@/lib/game-updates'
import { updateHoldLeft } from '@/lib/auto-update-hold'

/** How often it is looked at which games are due (lib/game-updates.ts `dueForCheck`). */
const LOOK_EVERY_MS = 60 * 60 * 1000
/** Between two games' checks, so a big library is not a burst. */
const GAP_MS = 1500
const KEPT = 'kryoto.latest-builds'

function readKept(): Record<string, Latest> {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(KEPT) ?? '{}')
    return kept && typeof kept === 'object' ? (kept as Record<string, Latest>) : {}
  } catch {
    return {}
  }
}

/**
 * The next game to update, or null. One at a time, never while a game is
 * running (its files are in use) or any download is going, never a game
 * already tried this run (a failure waits for the next launch rather than
 * looping), and never one with its own download queued.
 */
export function nextUpdate(
  games: LibraryGame[],
  latest: Record<string, Latest>,
  running: Set<string>,
  downloads: Download[],
  tried: Set<string>,
  byItself: (g: LibraryGame) => boolean,
): LibraryGame | null {
  if (running.size > 0 || downloads.some(isActive)) return null
  // The last one failed on the way to the files (a page instead of the file, no
  // connection): the next would too. Wait (lib/auto-update-hold.ts).
  if (updateHoldLeft(downloads, tried, Math.floor(Date.now() / 1000)) > 0) return null
  // One the player paused waits for them.
  return games.find((g) => byItself(g) && !tried.has(g.slug!) && !!newerBuild(g, latest[g.slug!]) && !downloads.some((d) => d.slug === g.slug && d.status === 'paused')) ?? null
}

/**
 * Which games have an update, kept current: kryo.to's builds for the library's
 * games, kept over restarts, and the updates that start by themselves for the
 * games set to Automatic, one after another.
 */
export function useGameUpdates({
  ready,
  usual,
  guest,
  online,
  games,
  running,
  downloads,
  start,
}: {
  /** The settings are read: nothing starts on a guess. */
  ready: boolean
  /** Settings > Downloads > Updates, for a game without its own answer. */
  usual: boolean
  guest: boolean
  online: boolean
  games: LibraryGame[]
  running: Set<string>
  downloads: Download[]
  start: (game: LibraryGame) => void
}) {
  const [latest, setLatest] = useState(readKept)
  const latestRef = useRef(latest)
  latestRef.current = latest
  const gamesRef = useRef(games)
  gamesRef.current = games
  const byItself = useCallback((g: LibraryGame) => updatesByItself(g, usual, guest), [usual, guest])
  const tried = useRef(new Set<string>())

  /** kryo.to answered what a game's current build is (null: it has none). */
  const noteLatest = useCallback((slug: string, version: string | null) => {
    const sha = gamesRef.current.find((g) => g.slug === slug)?.buildSha ?? null
    setLatest((m) => ({ ...m, [slug]: { version, at: Date.now(), sha } }))
  }, [])
  useEffect(() => {
    try {
      localStorage.setItem(KEPT, JSON.stringify(latest))
    } catch {
      /* private storage off: asked again next time */
    }
  }, [latest])

  // Checking.
  useEffect(() => {
    if (!ready || !online) return
    let cancelled = false
    let busy = false
    async function check() {
      if (busy) return
      busy = true
      for (const g of gamesRef.current.filter(followsUpdates)) {
        if (cancelled) return
        const before = latestRef.current[g.slug!]
        const auto = byItself(g)
        if (!dueForCheck(before, auto, Date.now())) continue
        try {
          const { version } = await fetchCatalogGame(g.slug!)
          // Whether the same number was uploaded again costs a second request:
          // asked for the games it starts something for, and on a game's page.
          const same = version === (g.version ?? null)
          const now = auto || g.unverified ? await latestFor(g, version) : same && before?.version?.endsWith(NEW_UPLOAD) ? before.version : version
          if (!cancelled) noteLatest(g.slug!, now)
        } catch {
          // One game kryo.to cannot answer for does not stop the rest.
        }
        await new Promise((r) => setTimeout(r, GAP_MS))
      }
      busy = false
    }
    void check()
    const timer = window.setInterval(() => void check(), LOOK_EVERY_MS)
    return () => {
      cancelled = true
      window.clearInterval(timer)
    }
  }, [ready, online, byItself, noteLatest, games.length])

  // Starting, one at a time, when nothing else is going. After a hold, looked
  // at again once it is over.
  const [woke, setWoke] = useState(0)
  useEffect(() => {
    if (!ready || !online) return
    const next = nextUpdate(games, latest, running, downloads, tried.current, byItself)
    if (!next) {
      const hold = updateHoldLeft(downloads, tried.current, Math.floor(Date.now() / 1000))
      if (!hold) return
      const timer = window.setTimeout(() => setWoke((n) => n + 1), (hold + 1) * 1000)
      return () => window.clearTimeout(timer)
    }
    tried.current.add(next.slug!)
    start(next)
  }, [ready, online, games, latest, running, downloads, start, woke, byItself])

  // By game id. The same map until something shown changes: downloads report
  // several times a second, and every tile of the library reads this.
  const shown = useRef<{ key: string; map: ReadonlyMap<string, GameUpdate> }>({ key: '', map: new Map() })
  const updates = useMemo(() => {
    const map = new Map<string, GameUpdate>()
    for (const g of games) {
      // Offline nothing can be fetched: only what is in Downloads already.
      const u = gameUpdate(g, online && g.slug ? latest[g.slug] : undefined, downloads, progressOf, byItself(g) && !tried.current.has(g.slug ?? ''))
      if (u) map.set(g.id, u)
    }
    const key = [...map].map(([id, u]) => `${id}:${u.state}:${u.version}:${Math.floor(u.progress * 100)}:${u.row}`).join('|')
    if (key !== shown.current.key) shown.current = { key, map }
    return shown.current.map
  }, [games, latest, downloads, online, byItself])

  return { updates, latest, noteLatest }
}
