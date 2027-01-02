import { useCallback, useEffect, useState } from 'react'
import { isTauri } from '@/lib/bridge'
import { logWarn } from '@/lib/log'
import { isOnline } from '@/lib/online'
import { imageProxyUrl } from '@/lib/media'
import { isCustomArt } from '@/lib/game-artwork'

/**
 * Game art, through the client's own cache (`art.rs`): the first load keeps
 * the image on disk and every later one, online or not, comes from there.
 */
export function artSrc(url: string | null | undefined): string | null {
  const u = url?.trim()
  if (!u) return null
  // kryo.to hands out some images by path (its image proxy).
  const absolute = u.startsWith('//') ? `https:${u}` : u.startsWith('/') ? `https://kryo.to${u}` : u
  if (!isTauri()) return imageProxyUrl(absolute)
  if (!/^https?:\/\//i.test(absolute) && !isCustomArt(absolute)) return imageProxyUrl(absolute)
  const convert = (window as unknown as { __TAURI_INTERNALS__?: { convertFileSrc?: (p: string, protocol: string) => string } })
    .__TAURI_INTERNALS__?.convertFileSrc
  return convert ? convert(absolute, 'kimg') : imageProxyUrl(absolute)
}

const failed = new Set<string>()
const loaded = new Set<string>()

/**
 * Say once that an image did not load, with its address (not when offline:
 * that is expected). A warning on this PC, not a report: art.rs has already
 * said why, and every place that draws art has a fallback.
 */
export function reportArt(url: string, where: string) {
  if (failed.has(url)) return
  failed.add(url)
  if (isOnline()) logWarn('art', `${where}: ${url} did not load`)
}

/** The pixel size of every image that has loaded, so a banner can tell a 4K hero from a thumbnail. */
const sizes = new Map<string, { width: number; height: number }>()
/**
 * Addresses that failed to load, and when: skipped for a minute, then asked
 * again by whatever draws them next, and at once when the connection comes
 * back or someone presses Try again. A failure is never final for the session
 * (a host that was down for a moment left its covers blank until a restart).
 */
const broken = new Map<string, number>()
const RETRY_AFTER_MS = 60_000
function isBroken(src: string): boolean {
  const at = broken.get(src)
  if (at === undefined) return false
  if (Date.now() - at < RETRY_AFTER_MS) return true
  broken.delete(src)
  return false
}
/** Asked to try again (Try again, or back online): every part drawing art looks again. */
const againListeners = new Set<() => void>()
function lookAgain() {
  againListeners.forEach((fn) => fn())
}
if (typeof window !== 'undefined') {
  window.addEventListener('online', () => {
    if (!broken.size) return
    broken.clear()
    lookAgain()
  })
}

/**
 * Each picture's average colour, kept on this device: next time the same
 * picture loads, its box is already its colour, with the busy cells over it
 * (ArtLoading), and the picture fades in over its own colour instead of a
 * grey square. Learned after a picture has loaded, when the window is idle,
 * from a 1x1 draw of it (as ui/kryo-motion/arrive.ts samples a cover); a host
 * that does not allow reading its pixels simply has none. At most `TINT_MAX`
 * addresses, the oldest forgotten first.
 */
const TINT_KEY = 'kryo-art-tints'
const TINT_MAX = 600
let tints: Map<string, string> | null = null
function tintMap(): Map<string, string> {
  if (tints) return tints
  tints = new Map()
  try {
    const raw = JSON.parse(localStorage.getItem(TINT_KEY) ?? '[]') as unknown
    if (Array.isArray(raw)) for (const e of raw) if (Array.isArray(e) && typeof e[0] === 'string' && typeof e[1] === 'string') tints.set(e[0], e[1])
  } catch {
    // A broken copy: start again.
  }
  return tints
}
let tintSave = 0
function saveTints() {
  window.clearTimeout(tintSave)
  tintSave = window.setTimeout(() => {
    try {
      localStorage.setItem(TINT_KEY, JSON.stringify([...tintMap()].slice(-TINT_MAX)))
    } catch {
      // Storage full or refused: the colours are a nicety.
    }
  }, 2000)
}
const learning = new Set<string>()
function learnTint(src: string) {
  if (typeof document === 'undefined' || tintMap().has(src) || learning.has(src)) return
  learning.add(src)
  const idle = (fn: () => void) => (typeof window.requestIdleCallback === 'function' ? window.requestIdleCallback(fn, { timeout: 4000 }) : setTimeout(fn, 500))
  idle(() => {
    const img = new Image()
    img.crossOrigin = 'anonymous'
    img.decoding = 'async'
    img.onload = () => {
      try {
        const c = document.createElement('canvas')
        c.width = c.height = 1
        const g = c.getContext('2d', { willReadFrequently: true })
        if (!g) return
        g.drawImage(img, 0, 0, 1, 1)
        const [r, gr, b] = g.getImageData(0, 0, 1, 1).data
        const map = tintMap()
        map.delete(src)
        map.set(src, `rgb(${r} ${gr} ${b})`)
        while (map.size > TINT_MAX) map.delete(map.keys().next().value as string)
        saveTints()
      } catch {
        // Pixels not readable from this host.
      } finally {
        learning.delete(src)
      }
    }
    img.onerror = () => learning.delete(src)
    img.src = src
  })
}
/** The average colour of the first of these pictures this device has seen, if any (for a loading box). */
export function artTint(candidates: (string | null | undefined)[]): string | undefined {
  for (const c of candidates) {
    const src = artSrc(c)
    const t = src ? tintMap().get(src) : undefined
    if (t) return t
  }
  return undefined
}

function probe(src: string): Promise<boolean> {
  if (loaded.has(src)) return Promise.resolve(true)
  if (isBroken(src)) return Promise.resolve(false)
  return fetch(src).then((res) => {
    if (!res.ok) {
      broken.set(src, Date.now())
      return false
    }
    loaded.add(src)
    return true
  }).catch(() => {
    broken.set(src, Date.now())
    return false
  })
}

/** The drawn picture reports its size and colour, so the probe need not decode it first. */
export function rememberArt(src: string, width: number, height: number) {
  const known = sizes.has(src)
  if (width > 0 && height > 0) sizes.set(src, { width, height })
  learnTint(src)
  if (!known) lookAgain()
}

export type ArtState = {
  src: string | null
  status: 'loading' | 'ready' | 'none'
  /** The picture's own size, once it is ready. */
  width?: number
  height?: number
  /** `none` because every candidate failed to load (not because there is no art): Try again can help. */
  failed?: boolean
}

function ready(src: string): ArtState {
  return { src, status: 'ready', ...sizes.get(src) }
}

/**
 * What is already known about a list, in its order: the best candidate that
 * has loaded, provided nothing before it is still unknown. A candidate that
 * has not been tried yet comes first, even when a worse one further down is
 * in the cache.
 *
 * It used to take the first CACHED candidate wherever it was in the list. The
 * library grid caches every game's portrait cover, so a game's page found the
 * cover in the cache before it ever asked for the hero, and drew a 600x900
 * cover stretched across the banner, cropped and soft.
 */
function known(list: string[]): { state: ArtState; from: number } {
  for (let i = 0; i < list.length; i++) {
    const src = artSrc(list[i])
    if (!src || isBroken(src)) continue
    if (loaded.has(src)) return { state: ready(src), from: list.length }
    return { state: { src: null, status: 'loading' }, from: i }
  }
  return { state: { src: null, status: 'none', failed: list.some((c) => !!artSrc(c)) }, from: list.length }
}

/**
 * The first of `candidates` that loads: `loading` while it looks (draw a
 * spinner, never a stand-in that is swapped out a moment later), then
 * `ready` with the image, or `none` when no candidate exists.
 */
export function useArt(candidates: (string | null | undefined)[], where: string): ArtState & { retry: () => void } {
  const list = candidates.filter((c): c is string => !!c?.trim())
  const key = list.join('\n')
  const [state, setState] = useState<ArtState>(() => known(list).state)
  // Bumped to look again: Try again, or the connection coming back.
  const [again, setAgain] = useState(0)
  useEffect(() => {
    const fn = () => setAgain((n) => n + 1)
    againListeners.add(fn)
    return () => void againListeners.delete(fn)
  }, [])
  const retry = useCallback(() => {
    for (const c of key.split('\n')) {
      const src = artSrc(c)
      if (src) broken.delete(src)
    }
    lookAgain()
  }, [key])
  useEffect(() => {
    let cancelled = false
    // A new set of candidates starts over, from what is already known.
    const start = known(list)
    setState(start.state)
    if (start.from >= list.length) {
      if (start.state.status === 'none' && list[0]) reportArt(list[0], where)
      return
    }
    void (async () => {
      for (const url of list.slice(start.from)) {
        const src = artSrc(url)
        if (!src) continue
        if (await probe(src)) {
          if (!cancelled) setState(ready(src))
          return
        }
        if (cancelled) return
      }
      // Only when NONE of them loaded: a missing hero with a header that
      // drew fine is the fallback working, not a failure.
      if (list[0]) reportArt(list[0], where)
      if (!cancelled) setState({ src: null, status: 'none', failed: true })
    })()
    return () => {
      cancelled = true
    }
    // `key` stands for the list.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, where, again])
  return { ...state, retry }
}

/**
 * Steam keeps every library hero at two sizes: `library_hero.jpg` (1920x620)
 * and `library_hero_2x.jpg` (3840x1240). Art saved before kryo.to resolved the
 * 2x one, and the guessed app-id address, name the small one, which a wide or
 * high-DPI window stretches until it is soft. Ask for the 2x first; the small
 * one stays behind it for the games that only have that.
 */
export function withSharpHeroes(candidates: (string | null | undefined)[]): (string | null | undefined)[] {
  return candidates.flatMap((c) => {
    const big = c?.replace(/\/library_hero\.jpg(?=$|\?)/, '/library_hero_2x.jpg')
    return big && big !== c ? [big, c] : [c]
  })
}
