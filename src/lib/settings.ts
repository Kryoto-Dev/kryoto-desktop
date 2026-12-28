import { oneAtATime } from '@/lib/one-at-a-time'
import { useEffect, useState } from 'react'
import { call, on } from '@/lib/bridge'
import { ACTION_FAILED_EVENT } from '@/lib/action-failed'
import { clearCatalogEndpointCache } from '@/lib/endpoint'
import type { ShotSettings } from '@/lib/screenshots'

export type Palette = 'monochrome' | 'oled' | 'amber' | 'emerald' | 'nord' | 'sepia' | 'blossom'
export type Radius = 'sharp' | 'soft' | 'rounded' | 'round' | 'pill'
export type Theme = 'account' | 'system' | 'light' | 'dark'
/** Kryoto Shelf (December 2026, the default, "New") or the design before it. */
export type Design = 'shelf' | 'classic'
export type Density = 'comfortable' | 'compact'
export type Contrast = 'standard' | 'more'
export type Transparency = 'glass' | 'solid'
/** How Kryoto connects: Kryoto Nodes first (`auto`), or only Kryoto's servers. */
export type Connect = 'auto' | 'kryoto'
/** Design and Shelf's three options: kryo.to keeps them on the account (its CONTRACT.md). */
export type LookOptions = { design: Design; density: Density; contrast: Contrast; transparency: Transparency }
export const LOOK_DEFAULTS: LookOptions = { design: 'shelf', density: 'comfortable', contrast: 'standard', transparency: 'glass' }
/** The text sizes an account keeps (kryo.to's); Desktop's 150% stays on this PC. */
export const ACCOUNT_TEXT_SIZES = [90, 100, 112, 125] as const

/** One of the two buttons Discord allows. */
export type PresenceButton = { kind: 'desktop' | 'game' | 'donate' | 'profile' | 'custom' | 'none' | 'rotate'; label: string; url: string }

/** What Discord shows while a game runs (src-tauri discord_rpc/). */
export type DiscordPresence = {
  on: boolean
  /** Show Kryoto itself while no game runs. */
  browsing: boolean
  line1: string
  line2: string
  picture: 'cover' | 'kryoto' | 'none'
  elapsed: boolean
  playtime: boolean
  /** Adult games show their name and art like any other. */
  adultNames: boolean
  button1: PresenceButton
  button2: PresenceButton
}

/** Mirrors `src-tauri/src/settings.rs`. */
export type Settings = {
  recoveryError?: string | null
  libraryDir: string
  deleteArchives: boolean
  /** Where archives download to. Empty: inside the library folder. */
  downloadDir: string
  startPage: 'store' | 'library'
  defaultCompatTool: string | null
  minimizeOnPlay: boolean
  phoneLan: boolean
  notifyDownloads: boolean
  palette: Palette
  theme?: Theme
  radius: Radius
  font: 'teletext' | 'mono'
  /** This PC's own Design and Shelf options; a signed-in account's win and are mirrored here. */
  design?: Design
  density?: Density
  contrast?: Contrast
  transparency?: Transparency
  /** Percent (src-tauri text_size.rs); changed only through lib/text-size.ts. */
  textSize?: number
  showAdult: boolean
  /** Take palette, corners, typeface and the adult blur from the kryo.to account. */
  followAccount: boolean
  /** Library folders besides `libraryDir` (where new games go). */
  libraryFolders: string[]
  /** With two or more library folders, a download asks which one. */
  askInstallFolder: boolean
  sendReports: boolean
  closeToTray: boolean
  startWithSystem: boolean
  /** A desktop shortcut for each game once it is first installed (Suggestion #129). */
  autoShortcut?: boolean
  /** The companion panel over a running game (companion.rs, Suggestion #134); off unless turned on. */
  companion?: boolean
  /** Experimental, with the overlay: Kryoto's own notices over the game in front (lib/overlay-notices.ts). */
  overlayNotices?: import('@/lib/overlay-notices').OverlayNoticeSettings
  /** Accounts (ids) whose notes all go to the account too (lib/notes-sync.ts `syncsAll`). None by default: each note is asked about. */
  notesSync?: string[]
  /** Buttons press in under the pointer. */
  pressEffect: boolean
  /** Add play time to the kryo.to account. */
  sharePlaytime: boolean
  /** Parallel connections per download. */
  connections: number
  /** MB/s cap; 0 is none. */
  speedLimitMb: number
  /** Download only from `downloadFrom` to `downloadTo`, minutes past midnight (src-tauri download_rules.rs). */
  downloadHours: boolean
  downloadFrom: number
  downloadTo: number
  /** What downloads do while a game runs. */
  whilePlaying: 'slow' | 'pause' | 'full'
  /** Speeds shown in Mbps instead of MB/s (suggestion #105). */
  speedInBits?: boolean
  /** Where downloads come from first: mirror hosts and `kryoto` (our copy), best first. Empty is kryo.to's order (suggestion #110, lib/download-order.ts). */
  downloadOrder?: string[]
  /** Blank uses production; set a local site origin while developing. */
  catalogEndpoint: string
  /**
   * How Kryoto connects (settings/ConnectChoice.tsx, kryoto-node
   * docs/CONNECTING.md): `auto` takes game files, covers, the catalog's copy
   * and updates from players' Kryoto Nodes first, every piece checked;
   * `kryoto` never connects to a player's PC. Automatic by default; asked
   * once on the first start. (src-tauri still writes the old `useNodes`
   * beside it, for a downgrade; never read it here.)
   */
  connect: Connect
  /**
   * Share with other players (settings/ShareSection.tsx, src-tauri
   * nodes/share.rs): the KDN files this PC downloaded go to other players
   * from here while Desktop runs. Only under Automatic, only after
   * `shareLaws` (the local-law answer).
   */
  share: boolean
  shareLaws: boolean
  /** The most the sharing cache holds, in GB (default 100). */
  shareCapGb: number
  /** Upload for sharing in Mbit/s: null is half the measured upload, 0 no cap. */
  shareUploadMbit: number | null
  /** This PC's upload as last measured, Mbit/s (0: not yet). */
  shareMeasuredUpMbit: number
  /** The directory Worker's https origin; blank uses Kryoto's own. src-tauri checks it on save. */
  nodesDirectoryUrl: string
  /** Linux: MangoHud's overlay on Windows games. */
  linuxMangohud: boolean
  /** Linux: run Windows games under GameMode. */
  linuxGamemode: boolean
  /** Linux: Proton-GE's FSR upscaling at lower fullscreen resolutions. */
  linuxFsr: boolean
  /**
   * Linux: the welcome screen's wall and the Store's animations hold still.
   * Null until the player picks: then on while drawing on the CPU (`stillBackgrounds`).
   */
  stillBackgrounds?: boolean | null
  /** The name in games: your K// username, `playerName`, or each build's own. */
  playerNameMode: PlayerNameMode
  playerName: string
  /** The language games start in, as Steam names it; empty leaves each build's own. */
  gameLanguage: string
  /** Cloud saves (saves/ in src-tauri), where kryo.to has them on. */
  cloudSaves: boolean
  /** Back a game's saves up when it closes. */
  cloudSavesOnExit: boolean
  /** Newer saves from another PC before Play: put them here, or ask first. */
  cloudSavesRestore: 'auto' | 'ask'
  /** Watch where games write, to find their saves. */
  cloudSavesDetect: boolean
  /** How: `precise` asks for administrator once per game and sees exactly
   *  which files it writes; `smart` needs no administrator. */
  cloudSavesFind: 'precise' | 'smart'
  /** Tell kryo.to the save folders found, so other players' games find theirs. */
  cloudSavesShare: boolean
  /** Local backups of replaced saves kept per game. */
  cloudSavesKeepLocal: number
  /** The desktop pet (src/pet): out on the screen or put away. */
  pet: boolean
  petMascot: PetMascot
  /** How big the pet is drawn (suggestion #72). */
  petSize: PetSize
  /** Where it stands, in physical pixels; pet.rs keeps it. */
  petPos?: [number, number] | null
  discord: DiscordPresence
  /** Screenshots of running games: the key, the format, the folder (src-tauri screenshots/). */
  screenshots?: ShotSettings
  /** Patchbay: a cloud saves server of your own instead of kryo.to. Blank is kryo.to. */
  savesEndpoint: string
  /**
   * Where save versions are kept (src-tauri saves/): the kryo.to account (a
   * supporter perk), a folder on this PC (`savesLocalDir`), or the Patchbay
   * server. Blank, as before there was a choice: the own server when one is set.
   */
  savesMode?: '' | KeptIn
  /** On this PC: the folder for save versions and achievements, apart from caches. */
  savesLocalDir?: string
  /** On this PC: versions kept per game. */
  savesLocalKeep?: number
  /** The card about kryo.to's cloud saves was closed for good. */
  savesPromoClosed?: boolean
  /** Where achievements are kept, the same three places. */
  achievementsMode?: '' | KeptIn
  /** Patchbay: an achievements server of your own instead of kryo.to. */
  achievementsEndpoint: string
  /** Patchbay: the debrid service downloads try first. Its token is in the OS secure store. */
  debrid: '' | 'real-debrid' | 'torbox'
  /** Unpack archives in place with HatchZip: room for the game, not the game and its archive. Used anyway when a drive is short. */
  extractInPlace: boolean
  /** New-feature notices (ui/FeatureNotice.tsx) already dismissed. */
  seenNotices: string[]
  /** The first-start setup (setup/FirstStart.tsx) is done or skipped; false only on a fresh install. */
  welcomed: boolean
  /** VR: the OpenXR runtime VR games get, by id; blank leaves the system's own. */
  vrRuntime: string
  /** VR: start SteamVR before a VR game when it is installed and not running. */
  vrStartSteamvr: boolean
  /** The Store's address bar refuses ad servers on other sites (adblock.rs). kryo.to is never filtered. */
  blockAds: boolean
  /** What a newly installed game starts with: updates by itself, or asks (the default). */
  autoUpdateGames: boolean
  /** Where an update copies the files it replaces first, so it can be undone. Empty: no copies. */
  updateBackupDir: string
}

export type PetMascot = 'telly' | 'kubi' | 'yuki' | 'blip'
export type PetSize = 'normal' | 'small' | 'tiny'
/** `label` is a message's key. */
export const PET_SIZES: { id: PetSize; label: string; scale: number }[] = [
  { id: 'normal', label: 'settings.page.petNormal', scale: 1 },
  { id: 'small', label: 'settings.page.petSmall', scale: 0.75 },
  { id: 'tiny', label: 'settings.page.petTiny', scale: 0.5 },
]
export const PET_MASCOTS: { id: PetMascot; label: string }[] = [
  { id: 'telly', label: 'Telly' },
  { id: 'kubi', label: 'Kubi' },
  { id: 'yuki', label: 'Yuki' },
  { id: 'blip', label: 'Blip' },
]

// Steam's language codes and names, kept where a plain test can read them.
export { GAME_LANGUAGES } from './game-languages.ts'

/** How a game's in-game name is picked (src-tauri player_name.rs). */
export type PlayerNameMode = 'account' | 'custom' | 'build'

/** Steam's limit for a name, which the emulators share. */
export const PLAYER_NAME_MAX = 32

/** kryo.to's palettes, named as the site names them. */
export const PALETTES: { id: Palette; label: string }[] = [
  { id: 'monochrome', label: 'Monochrome' },
  { id: 'oled', label: 'Black' },
  { id: 'amber', label: 'Amber' },
  { id: 'emerald', label: 'Green' },
  { id: 'nord', label: 'Slate' },
  { id: 'sepia', label: 'Sepia' },
  { id: 'blossom', label: 'Pink' },
]

export const RADII: { value: Radius; label: string }[] = [
  { value: 'sharp', label: 'Sharp' },
  { value: 'soft', label: 'Soft' },
  { value: 'rounded', label: 'Rounded' },
  { value: 'round', label: 'Round' },
  { value: 'pill', label: 'Pill' },
]

export type Look = Pick<Settings, 'palette' | 'radius' | 'font' | 'showAdult'> & Partial<LookOptions> & {
  theme: 'system' | 'light' | 'dark'
  season?: string | null
  reducedMotion?: boolean
  /** Classic line icons instead of the pixel ones, as chosen on kryo.to. */
  classicIcons?: boolean
  /** kryo.to's "Hide" for adult games: left out of every list the client draws from kryo.to. */
  hideAdult?: boolean
}

/** What a kryo.to account says about its look (`/api/auth/me`). */
export type AccountAppearance = {
  theme?: string | null
  palette: string | null
  radius: string | null
  typeface: string | null
  nsfwBlur: boolean
  /** kryo.to's "Hide adult games" (Settings > Appearance on the site). */
  nsfwHide?: boolean
  /** kryo.to's "reduce motion": no press, no animations. */
  motion?: string | null
  /** Design and Shelf's options; null while the account has not picked one. */
  design?: string | null
  textSize?: number | null
  density?: string | null
  contrast?: string | null
  transparency?: string | null
}

const PALETTE_IDS = new Set(PALETTES.map((p) => p.id as string))
const RADIUS_IDS = new Set(RADII.map((r) => r.value as string))

/** Resolved appearance of the website, including signed-out preferences. */
export type CatalogAppearance = {
  theme: 'light' | 'dark'
  palette?: string | null
  radius?: string | null
  font?: string | null
  motion?: string | null
  season?: string | null
  /** kryo.to's Icons choice (Settings > Appearance): Kryoto's pixel icons or the classic line ones. */
  icons?: string | null
  /** The language kryo.to is drawn in (the account's choice): Kryoto's language follows it (src/i18n). */
  language?: string | null
  /** The language the page keeps as this app's own (src/i18n `useStoreLanguage`): a code, 'page' once one was picked on the page itself, or null. */
  languageApp?: string | null
  /** Design and Shelf's options as the page shows them; null from a site without them. */
  design?: string | null
  /** `90`, `100`, `112` or `125`, as the page's attribute says it. */
  textSize?: string | null
  density?: string | null
  contrast?: string | null
  transparency?: string | null
}
const SEASON_IDS = new Set(['halloween', 'christmas', 'new-year', 'valentine', 'easter', 'winter'])

/**
 * Follow the site's resolved theme, including its theme toggle.
 * A local theme choice also works offline and for guests.
 */
export function effectiveLook(s: Settings, account: { appearance?: AccountAppearance | null } | null | undefined, catalog?: CatalogAppearance | null): Look {
  const a = account?.appearance
  const choice = s.theme ?? 'account'
  const accountTheme = a?.theme === 'light' || a?.theme === 'system' ? a.theme : 'dark'
  const theme = choice === 'account' ? catalog?.theme ?? accountTheme : choice
  const season = s.followAccount && catalog?.season && SEASON_IDS.has(catalog.season) ? catalog.season : null
  if (!s.followAccount) return { theme, palette: s.palette, radius: s.radius, font: s.font, showAdult: s.showAdult, classicIcons: catalog?.icons ? catalog.icons === 'classic' : undefined, ...lookOptions(s, null, null) }
  const palette = catalog?.palette ?? a?.palette ?? s.palette
  const radius = catalog?.radius ?? a?.radius ?? s.radius
  const font = catalog?.font ?? a?.typeface ?? s.font
  return {
    theme,
    season,
    palette: (PALETTE_IDS.has(palette) ? palette : 'monochrome') as Palette,
    radius: (RADIUS_IDS.has(radius) ? radius : 'pill') as Radius,
    font: font === 'mono' ? 'mono' : 'teletext',
    showAdult: a ? !a.nsfwBlur && !a.nsfwHide : s.showAdult,
    hideAdult: a?.nsfwHide === true,
    reducedMotion: (catalog?.motion ?? a?.motion) === 'reduced',
    classicIcons: catalog?.icons ? catalog.icons === 'classic' : undefined,
    ...lookOptions(s, a, catalog),
  }
}

/* ── Design and Shelf's options ─────────────────────────── */

const LOOK_VALUES: { [K in keyof LookOptions]: readonly LookOptions[K][] } = {
  design: ['shelf', 'classic'],
  density: ['comfortable', 'compact'],
  contrast: ['standard', 'more'],
  transparency: ['glass', 'solid'],
}
const LOOK_KEYS = Object.keys(LOOK_VALUES) as (keyof LookOptions)[]

function lookValue<K extends keyof LookOptions>(key: K, value: unknown): LookOptions[K] | null {
  return (LOOK_VALUES[key] as readonly unknown[]).includes(value) ? (value as LookOptions[K]) : null
}

/**
 * Picked in this window and not yet reported back by kryo.to: wins until the
 * page says the same, so a switch shows at once, also while the Store is on
 * another site and cannot pass it on (`unsent`, tried again on its next report).
 */
const picked: Partial<LookOptions> = {}
const before: Partial<LookOptions> = {}
const unsent: Partial<LookOptions> = {}

/**
 * Each option: what was picked here just now, else kryo.to's (the page's own,
 * then the account's) when Settings follows the account, else this PC's.
 */
function lookOptions(s: Settings, a: AccountAppearance | null | undefined, catalog: CatalogAppearance | null | undefined): LookOptions {
  const out = { ...LOOK_DEFAULTS }
  for (const key of LOOK_KEYS) {
    const reported = lookValue(key, catalog?.[key]) ?? lookValue(key, a?.[key])
    if (picked[key] !== undefined && reported === picked[key]) delete picked[key]
    const value = picked[key] ?? (s.followAccount ? reported : null) ?? lookValue(key, s[key])
    if (value) (out as Record<string, string>)[key] = value
  }
  return out
}

/** What kryo.to says the options are, when it says: the shell mirrors them into this PC's settings. */
export function reportedLook(s: Settings, account: { appearance?: AccountAppearance | null } | null | undefined, catalog?: CatalogAppearance | null): Partial<LookOptions> {
  if (!s.followAccount) return {}
  const out: Partial<LookOptions> = {}
  for (const key of LOOK_KEYS) {
    if (picked[key] !== undefined) continue
    const v = lookValue(key, catalog?.[key]) ?? lookValue(key, account?.appearance?.[key])
    if (v && v !== (s[key] ?? LOOK_DEFAULTS[key])) (out as Record<string, string>)[key] = v
  }
  return out
}

/**
 * Change Design or an option here: shown at once, kept on this PC, and passed
 * to kryo.to in the Store (lib.rs `store_set_look`), which saves it to the
 * signed-in account so the site and every other app follow.
 */
export function chooseLook(patch: Partial<LookOptions>, current: LookOptions) {
  for (const key of LOOK_KEYS) {
    const v = patch[key]
    if (v === undefined) continue
    if (picked[key] === undefined) (before as Record<string, string>)[key] = current[key]
    ;(picked as Record<string, string>)[key] = v
    ;(unsent as Record<string, string>)[key] = v
  }
  void settingsApi.change((latest) => ({ ...latest, ...patch })).catch(() => {})
  sendUnsentLook()
}

/** Pass on what the Store could not take yet (it was on another site). */
export function sendUnsentLook() {
  const patch = { ...unsent }
  if (!Object.keys(patch).length) return
  void call<boolean>('store_set_look', { patch })
    .then((sent) => {
      if (!sent) return
      for (const key of LOOK_KEYS) if (unsent[key] === patch[key]) delete unsent[key]
    })
    .catch(() => {})
}

/** The account refused a save (lib.rs `store-look-failed`): back to what it was, and say so. */
export function lookSaveFailed(keys: string[]) {
  const back: Partial<LookOptions> = {}
  for (const key of LOOK_KEYS) {
    if (!keys.includes(key) || before[key] === undefined) continue
    ;(back as Record<string, string>)[key] = before[key]!
    delete picked[key]
    delete before[key]
  }
  if (!Object.keys(back).length) return
  void settingsApi.change((latest) => ({ ...latest, ...back })).catch(() => {})
  window.dispatchEvent(new CustomEvent(ACTION_FAILED_EVENT, { detail: 'Changed here, but not saved to your account. Try again.' }))
}

/** The keys kryo.to keeps the options under on a device (its lib/design.ts, lib/look.ts); read before first paint (main.tsx). */
export const LOOK_STORAGE: Record<keyof LookOptions, string> = {
  design: 'kryo-design',
  density: 'kryo-density',
  contrast: 'kryo-contrast',
  transparency: 'kryo-transparency',
}

/**
 * Stamp Design and the options on <html> as kryo.to does (`data-design`
 * always; the others only when not the default), and keep a copy for the next
 * start's first frame. Every window of the app shares the copy.
 */
export function stampLook(o: Partial<LookOptions>, keep = true) {
  const html = document.documentElement
  html.dataset.design = o.design === 'classic' ? 'classic' : 'shelf'
  // Pixel icons in both designs, unless the reader picked the Classic line icons
  // (kryo.to's lib/icon-style.ts). applyLook keeps that choice under `kryo-icons`.
  let icons: string | null = null
  try {
    icons = localStorage.getItem('kryo-icons')
  } catch {
    /* blocked: pixel */
  }
  if (icons === 'classic') html.dataset.icons = 'classic'
  else delete html.dataset.icons
  for (const key of ['density', 'contrast', 'transparency'] as const) {
    const v = o[key]
    if (v && v !== LOOK_DEFAULTS[key]) html.dataset[key] = v
    else delete html.dataset[key]
  }
  if (!keep) return
  try {
    for (const key of LOOK_KEYS) {
      const v = key === 'design' ? html.dataset.design : o[key]
      if (v && (key === 'design' || v !== LOOK_DEFAULTS[key])) localStorage.setItem(LOOK_STORAGE[key], v)
      else localStorage.removeItem(LOOK_STORAGE[key])
    }
  } catch {
    /* storage blocked: the next start draws the default first */
  }
}

/** Before the first frame: what the last start showed (main.tsx, web/main.tsx). */
export function stampStoredLook() {
  const o: Partial<LookOptions> = {}
  try {
    for (const key of LOOK_KEYS) {
      const v = lookValue(key, localStorage.getItem(LOOK_STORAGE[key]))
      if (v) (o as Record<string, string>)[key] = v
    }
  } catch {
    /* blocked: defaults */
  }
  stampLook(o, false)
}

/** Stamp the look on <html>, the way kryo.to does before first paint. */
export function applyLook(s: Pick<Settings, 'palette' | 'radius' | 'font'> & Partial<LookOptions> & { theme?: 'system' | 'light' | 'dark'; season?: string | null; reducedMotion?: boolean; classicIcons?: boolean; systemDark?: boolean | null }, keep = true) {
  const html = document.documentElement
  stampLook(s, keep)
  const dark = s.theme === 'system' ? s.systemDark ?? matchMedia('(prefers-color-scheme: dark)').matches : s.theme !== 'light'
  html.classList.toggle('dark', dark)
  // Never dark on Linux: WebKitGTK 2.54 draws a see-through window's
  // backgrounds at partial alpha under a dark scheme (styles.css, KB-0006).
  html.style.colorScheme = dark && html.dataset.os !== 'linux' ? 'dark' : 'light'
  if (s.reducedMotion) html.dataset.motion = 'reduced'
  else delete html.dataset.motion
  // Unknown until the Store has said it: the last known choice stays (stampLook).
  if (s.classicIcons !== undefined) {
    if (s.classicIcons) html.dataset.icons = 'classic'
    else delete html.dataset.icons
    if (keep) {
      try {
        localStorage.setItem('kryo-icons', s.classicIcons ? 'classic' : 'pixel')
      } catch {
        /* blocked: this window only */
      }
    }
  }
  html.dataset.palette = s.palette || 'monochrome'
  html.dataset.radius = s.radius || 'pill'
  if (s.season && SEASON_IDS.has(s.season)) html.dataset.season = s.season
  else delete html.dataset.season
  if (s.font === 'mono') html.dataset.font = 'mono'
  else delete html.dataset.font
  if (!keep) return
  // For the windows nobody tells the look (the notices over a game, src/notices).
  try {
    const look: AppliedLook = { dark, palette: html.dataset.palette, radius: html.dataset.radius, season: html.dataset.season ?? null, font: html.dataset.font ?? null, motion: html.dataset.motion ?? null }
    localStorage.setItem(APPLIED_LOOK, JSON.stringify(look))
  } catch {
    /* storage blocked: those windows draw the default look */
  }
}

/** The look the main window last drew, as `applyLook` keeps it. */
export const APPLIED_LOOK = 'kryo-look-applied'
export type AppliedLook = { dark: boolean; palette: string; radius: string; season: string | null; font: string | null; motion: string | null }

/** Draw the look the main window last drew (`applyLook`), in a window of its own. */
export function stampAppliedLook() {
  let look: AppliedLook | null = null
  try {
    look = JSON.parse(localStorage.getItem(APPLIED_LOOK) ?? 'null') as AppliedLook | null
  } catch {
    look = null
  }
  if (!look) return
  const html = document.documentElement
  html.classList.toggle('dark', look.dark)
  html.style.colorScheme = look.dark && html.dataset.os !== 'linux' ? 'dark' : 'light'
  html.dataset.palette = look.palette || 'monochrome'
  html.dataset.radius = look.radius || 'pill'
  for (const key of ['season', 'font', 'motion'] as const) {
    const v = look[key]
    if (v) html.dataset[key] = v
    else delete html.dataset[key]
  }
}

/* One copy of the settings for the whole window, so a save in Settings
   reaches everything that reads them (the look, the Store's start page). */
let cached: Settings | null = null
const subscribers = new Set<(s: Settings) => void>()
function publish(s: Settings) {
  cached = s
  subscribers.forEach((fn) => fn(s))
}

/** How the Linux build draws its window (src-tauri/src/display_env.rs). */
export type DisplayMode = 'auto' | 'compatible' | 'full'
/** What drew the first frame, by WebGL's word (display_env.rs `drawing_of`). */
export type Drawing = 'gpu' | 'cpu' | 'noWebgl' | 'unknown'
export type DisplayState = {
  mode: DisplayMode
  reason: string
  healed: boolean
  appimage?: boolean
  /** WebGL's renderer, once the shell has drawn and said. */
  renderer?: string | null
  drawing?: Drawing | null
  /** Every frame is drawn on the CPU: Compatible, or a software renderer. */
  onCpu?: boolean
  /** Automatic on NVIDIA, and WebGL did not get the driver (KB-0377): the window may stay black. */
  mayStayBlack?: boolean
}

/**
 * Which renderer WebGL got: Mesa's software one (llvmpipe) means the graphics
 * driver is not in use, whatever the mode says (report-A). Asked once, on a
 * throwaway canvas that is let go of at once.
 */
export function webglRenderer(): { webgl: boolean; renderer: string | null } {
  try {
    const gl = document.createElement('canvas').getContext('webgl')
    if (!gl) return { webgl: false, renderer: null }
    const info = gl.getExtension('WEBGL_debug_renderer_info')
    const renderer = info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : null
    gl.getExtension('WEBGL_lose_context')?.loseContext()
    return { webgl: true, renderer: typeof renderer === 'string' ? renderer : null }
  } catch {
    return { webgl: false, renderer: null }
  }
}

export const displayApi = {
  /** Null outside the Linux build. */
  state: () => call<DisplayState | null>('display_state'),
  /** Takes effect on the next start. */
  setMode: (mode: DisplayMode) => call<void>('display_set_mode', { mode }),
}

/**
 * Still backgrounds (Linux): the player's choice, else on while every frame is
 * drawn on the CPU, where a moving wall costs the processor (display_env.rs
 * `still_backgrounds`). Always off outside Linux, where there is no display state.
 */
export function stillBackgrounds(s: Pick<Settings, 'stillBackgrounds'> | null, state: DisplayState | null): boolean {
  if (!state) return false
  return s?.stillBackgrounds ?? state.onCpu ?? false
}

/** The Linux build's display state, read again once the shell says what drew it (`display-state`). Null elsewhere. */
export function useDisplayState(): DisplayState | null {
  const [state, setState] = useState<DisplayState | null>(null)
  useEffect(() => {
    let live = true
    const read = () =>
      void displayApi
        .state()
        .then((s) => live && setState(s))
        .catch(() => {})
    read()
    const off = on('display-state', read)
    return () => {
      live = false
      void off.then((f) => f())
    }
  }, [])
  return state
}

/** Whether moving backgrounds hold still here (`stillBackgrounds`). */
export function useStillBackgrounds(): boolean {
  return stillBackgrounds(useSettings(), useDisplayState())
}

/** Where saves or achievements are kept: kryo.to, this PC, or your own server. */
export type KeptIn = 'account' | 'local' | 'patchbay'

export const settingsApi = {
  recover: async () => {
    const settings = await call<Settings>('settings_recover')
    publish(settings)
    return settings
  },
  /** The K// username games get, remembered from the last sign-in. Null for a guest. */
  playerAccountName: () => call<string | null>('player_account_name'),
  get: async () => {
    const s = await call<Settings>('settings_get')
    clearCatalogEndpointCache()
    publish(s)
    return s
  },
  save: async (settings: Settings) => {
    const s = await call<Settings>('settings_save', { settings })
    clearCatalogEndpointCache()
    publish(s)
    return s
  },
  /**
   * Change something on top of what is saved now. One at a time: two running
   * together both started from the same copy, and the later one undid the
   * earlier, so a notice marked seen came back at the next start.
   */
  change: oneAtATime<Settings>(
    (): Promise<Settings> => settingsApi.get(),
    (next): Promise<Settings> => settingsApi.save(next),
  ),
  /** Re-read after the native side changed them (Storage writes folders). */
  reload: () => settingsApi.get(),
}

export function useSettings(): Settings | null {
  const [s, setS] = useState<Settings | null>(cached)
  useEffect(() => {
    subscribers.add(setS)
    if (!cached) void settingsApi.get().catch(() => {})
    else setS(cached)
    return () => {
      subscribers.delete(setS)
    }
  }, [])
  return s
}
