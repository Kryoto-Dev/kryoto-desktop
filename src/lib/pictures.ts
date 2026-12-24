/**
 * Screenshots at the right size, and decoded before they are shown.
 *
 * Steam serves each screenshot at several sizes, named by a token in the
 * filename (`ss_<hash>.1920x1080.jpg`, `.600x338.`); a bare `ss_<hash>.jpg`
 * takes the same tokens. kryo.to hands over the 1920 one (0.4 to 1.7 MB): a
 * picture drawn small asks for the 600 one, the viewer (ui/PictureViewer.tsx)
 * for the 1920 one. Same rule as kryo.to's lib/screenshots.ts.
 */

export type Size = { width: number; height: number }

const TOKEN = { full: '1920x1080', thumb: '600x338' } as const
const STEAM_SHOT = /(\/ss_[0-9a-f]{40})(?:\.\d{2,4}x\d{2,4})?(\.(?:jpe?g|png|webp))(?=[?#]|$)/i

/** A picture on Kryoto's own filehost, its signed address in two halves. */
const OWN_SHOT = /^https:\/\/dl\.kryo\.to\/d\/(([A-Za-z0-9_-]+)\.[A-Za-z0-9_-]+)(?=[?#]|$)/

/**
 * The 640 px copy kryo.to makes of a picture people uploaded (a 2 to 5 MB PNG
 * as it is), for the kinds it makes one of; null for the rest. Same rule as
 * kryo.to's lib/small-picture.ts. An older kryo.to answers 404: the picture as
 * uploaded is `or`.
 */
function ownSmall(url: string): string | null {
  const m = OWN_SHOT.exec(url)
  if (!m) return null
  try {
    const says = JSON.parse(atob(m[2]!.replace(/-/g, '+').replace(/_/g, '/'))) as Record<string, unknown>
    const still = typeof says.k === 'string' && /^[a-z0-9]{2}\/[A-Za-z0-9]{16}\.(?:png|jpe?g|webp|avif)$/.test(says.k)
    return still && says.d === 'inline' && !says.p && !says.ip && !says.ih ? `https://kryo.to/api/media/small/640/${m[1]}.webp` : null
  } catch {
    return null
  }
}

/** The same screenshot at another size; an address with only one comes back unchanged. */
export function shotAt(url: string, size: keyof typeof TOKEN): string {
  return (size === 'thumb' ? ownSmall(url) : null) ?? url.replace(STEAM_SHOT, `$1.${TOKEN[size]}$2`)
}

/** The size a Steam address names, also inside an address that wraps it (the app's image cache, kryo.to's image proxy). */
export function namedSize(url: string): Size | null {
  if (isInline(url)) return null
  let plain = url
  try {
    plain = decodeURIComponent(url)
  } catch {
    // A stray % in the address: read it as it is.
  }
  const m = /\/ss_[0-9a-f]{40}\.(\d{2,4})x(\d{2,4})\./i.exec(plain)
  return m ? { width: Number(m[1]), height: Number(m[2]) } : null
}

/** The picture itself in its address: there is nothing to fetch. */
export const isInline = (src: string) => /^(?:data|blob):/i.test(src)

/** The size a picture is drawn at to fit `view` whole, never past its real size. */
export function fitted(picture: Size, view: Size): Size {
  const by = Math.min(1, view.width / picture.width, view.height / picture.height)
  return { width: Math.round(picture.width * by), height: Math.round(picture.height * by) }
}

/**
 * Its real size: a pixel of the picture to a pixel of the screen, or to one of
 * the page's where that would be no bigger than it is fitted. Null when
 * neither shows more than the fitted one does.
 */
export function realSize(picture: Size, fit: Size, density: number): Size | null {
  for (const by of [1 / density, 1]) {
    if (picture.width * by > fit.width * 1.05) return { width: Math.round(picture.width * by), height: Math.round(picture.height * by) }
  }
  return null
}

const sizes = new Map<string, Size>()
const ready = new Set<string>()
const pending = new Map<string, Promise<boolean>>()
/** The last few decoded, held so a step back is a paint. */
const held: HTMLImageElement[] = []
const HOLD = 6

/** Fetched and decoded already, so showing it is instant. */
export const isReady = (src: string) => isInline(src) || ready.has(src)
/** The size of a picture that has been decoded. */
export const knownSize = (src: string): Size | null => sizes.get(src) ?? null

/** Fetch and decode off the main thread. Answers whether it can be painted. */
export function preload(src: string, priority: 'high' | 'low' = 'high'): Promise<boolean> {
  if (isReady(src)) return Promise.resolve(true)
  const running = pending.get(src)
  if (running) return running
  const img = new Image()
  img.decoding = 'async'
  img.fetchPriority = priority
  img.src = src
  const loaded = () => {
    if (!img.naturalWidth) return false
    sizes.set(src, { width: img.naturalWidth, height: img.naturalHeight })
    ready.add(src)
    held.push(img)
    if (held.length > HOLD) held.shift()
    return true
  }
  // Decoding ahead can be refused for a picture that still draws: only one that never arrived has failed.
  const done = img.decode().then(loaded, () => img.complete && loaded()).finally(() => pending.delete(src))
  pending.set(src, done)
  return done
}

/** The viewer closed: big pictures are let go (their sizes are remembered). */
export function letGo() {
  held.length = 0
  ready.clear()
}
