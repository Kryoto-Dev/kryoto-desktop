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
  return location.search.includes('shots') ? sampleShot(token, thumb) : previewPicture(token)
}

/** `?shots`, the preview of the pictures on kryo.to and GitHub: Hollow Knight as Steam shows it. */
const SAMPLE_SHOTS = ['5384f9f8b96a0b9934b2bc35a4058376211636d2', 'd5b6edd94e77ba6db31c44d8a3c09d807ab27751', 'a81e4231cc8d55f58b51a4a938898af46503cae5', '62e10cf506d461e11e050457b08aa0e2a1c078d0', 'bd76bd88bc5334ee56ae3d5f0d8dec4455e8e3b8', '33a645903d6dd9beec39f272a3daf57174a6cc26', '47f3523dbea462aff2ca4bc9f605faaf80a792b2', '92c7e8f34c00bdb455070ecdd5b746f0d2f6d808']
function sampleShot(token: string, thumb: boolean): string {
  const n = Number(/-(\d\d)\.png$/.exec(atob(token))?.[1] ?? 0) % SAMPLE_SHOTS.length
  return `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/367520/ss_${SAMPLE_SHOTS[n]}.${thumb ? '600x338' : '1920x1080'}.jpg`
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
