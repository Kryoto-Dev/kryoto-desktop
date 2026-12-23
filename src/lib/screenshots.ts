import { call, isTauri } from '@/lib/bridge'

/**
 * Screenshots of games started from Kryoto (src-tauri screenshots/): a key
 * while the game is in front saves a picture in the game's own folder,
 * `<library folder>\Screenshots\<game>\`. A supporter's also go to their
 * kryo.to account (src-tauri screenshots/cloud.rs) and show on their other PCs.
 */

export type Shot = {
  /** Its file name: the game, the day and the time. */
  name: string
  /** Names it to the commands and to `shotSrc`. */
  token: string
  /** Unix seconds. */
  taken: number
  bytes: number
}

export type GameShots = { folder: string; shots: Shot[] }

export type ShotGroup = { id: string | null; title: string; folder: string; shots: Shot[] }

export type AllShots = { root: string; key: string; supported: boolean; games: ShotGroup[] }

/** One saved, as Rust tells the window (`screenshot-taken`). */
export type Taken = { id: string; title: string; shot: Shot; folder: string }

export type ShotSettings = { key: string; format: 'png' | 'jpeg'; dir: string }

export const DEFAULT_SHOT_SETTINGS: ShotSettings = { key: 'F12', format: 'png', dir: '' }

/** One picture on the account (kryo.to lib/cloud-shots.ts). Its token is `cloud:<id>`, for `shotSrc`. */
export type CloudShot = {
  id: string
  token: string
  title: string
  slug: string | null
  taken: number
  bytes: number
  width: number
  height: number
  /** The PC it was taken on. */
  machine: string
  onProfile: boolean
  nsfw: boolean
  /** One of this PC's own pictures: its token here. */
  local: string | null
}

export type CloudView = {
  /** Signed in, and the feature is on for the account. */
  on: boolean
  signedIn: boolean
  perk: boolean
  allowance: { totalBytes: number; maxShotBytes: number }
  usage: { bytes: number; shots: number }
  /** kryo.to's page where they are managed and chosen for the profile. */
  manageUrl: string
  shots: CloudShot[]
}

export const cloudShots = {
  /** The account's list; sends this PC's waiting pictures in the background after. */
  view: () => call<CloudView>('cloud_shots'),
  /** Gone from the account, every PC and the profile at once. */
  remove: (token: string) => call<void>('cloud_shot_delete', { token }),
  open: (token: string) => call<void>('cloud_shot_open', { token }),
}

export const screenshots = {
  list: (id: string) => call<GameShots>('screenshots_list', { id }),
  all: () => call<AllShots>('screenshots_all'),
  remove: (token: string) => call<void>('screenshot_delete', { token }),
  open: (token: string) => call<void>('screenshot_open', { token }),
  reveal: (token: string) => call<void>('screenshot_reveal', { token }),
  /** A game leaving the Library takes its screenshots with it: into the Recycle Bin. */
  forgetGame: (id: string) => call<number>('screenshots_forget_game', { id }),
  /** Move every game's folder to `dir`; answers how many pictures moved. */
  setDir: (dir: string) => call<number>('screenshots_set_dir', { dir }),
}

/** One that goes with a community update (src-tauri community_offer.rs), by its file name. */
export const offerShotSrc = (path: string) => shotSrc(`offer:${path.split(/[\\/]/).pop() ?? ''}`)

/** The picture, or its thumbnail, through the app's image scheme (art.rs). */
export function shotSrc(token: string, thumb = false): string {
  const address = `kryoto-shot://${thumb ? 'thumb' : 'full'}/${token}`
  const convert = (window as unknown as { __TAURI_INTERNALS__?: { convertFileSrc?: (p: string, protocol: string) => string } }).__TAURI_INTERNALS__?.convertFileSrc
  if (isTauri() && convert) return convert(address, 'kimg')
  // The browser preview (`pnpm dev`): a picture drawn from the token.
  return previewPicture(token)
}

function previewPicture(token: string): string {
  let hue = 0
  for (const c of token) hue = (hue * 31 + c.charCodeAt(0)) % 360
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360"><defs><linearGradient id="g" x1="0" x2="1" y1="0" y2="1"><stop offset="0" stop-color="hsl(${hue} 60% 35%)"/><stop offset="1" stop-color="hsl(${(hue + 80) % 360} 60% 15%)"/></linearGradient></defs><rect width="640" height="360" fill="url(#g)"/><rect x="40" y="240" width="560" height="80" fill="hsl(${hue} 30% 10% / .5)"/></svg>`
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`
}

/** "Screenshot taken 29 Nov, 14:03". */
export function takenLabel(unix: number): string {
  if (!unix) return ''
  return new Date(unix * 1000).toLocaleString(undefined, { day: 'numeric', month: 'short', year: new Date(unix * 1000).getFullYear() === new Date().getFullYear() ? undefined : 'numeric', hour: '2-digit', minute: '2-digit' })
}

export { heldLabel, isModifier, keyFromEvent, keyLabel, modifierAloneError } from '@/lib/screenshot-keys'
