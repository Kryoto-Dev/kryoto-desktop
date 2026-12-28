/**
 * Browser preview: the native side, played by an in-memory stand-in.
 *
 * Only used when the UI runs in a plain browser (`pnpm dev`) - the desktop
 * app never loads any of this. It exists so every screen of the client can
 * be opened, clicked and checked without building Rust: a small library with
 * Captain Hardcore's real launch entries, a download that moves, a game that
 * runs for a few seconds and adds to its playtime.
 */

import { PREVIEW_FRIENDS, type FriendsState } from '@/hooks/useFriends'
import type { WhenDone } from '@/lib/downloads'
import { arrange } from '@/lib/collection-order'
import { storeAnswer } from '@/lib/store-answer'
import { setupId, WHATS_NEW_FOR } from '@/lib/whats-new'

type Handler = (p: unknown) => void

const previewNotices = [
  { kind: 'achievement', title: 'Achievement unlocked', body: 'Captain Hardcore: First Blood', sound: 'achievement', open: 'game', about: 'PREVIEW_FIRST' },
  { kind: 'message', title: 'Mira', body: 'you on tonight?', sound: 'message', open: 'chat', about: '2' },
  { kind: 'call', title: 'Mira is calling', body: '', sound: null, open: 'chat', about: '2' },
]
const listeners = new Map<string, Set<Handler>>()

const remoteConsent = { signedIn: true, enabled: false, decided: false }

export const previewBus = {
  on(event: string, fn: Handler) {
    if (!listeners.has(event)) listeners.set(event, new Set())
    // Its own entry per call, as the app's: the same function listened with twice (StrictMode mounts twice) is not taken off by the first one's stop.
    const own: Handler = (payload) => fn(payload)
    listeners.get(event)!.add(own)
    return () => listeners.get(event)?.delete(own)
  },
  emit(event: string, payload: unknown) {
    listeners.get(event)?.forEach((fn) => fn(payload))
  },
}

let overlayUp = false
const overlayTurn = (up: boolean) => {
  overlayUp = up
  previewBus.emit('companion-state', { up, gameId: up ? ([...running][0] ?? null) : null })
  return null
}
const overlayAudio = {
  supported: true,
  deviceName: 'Headphones',
  volume: 0.62,
  muted: false,
  sessions: [
    { pid: 4120, name: 'Hades', volume: 0.8, muted: false, active: true },
    { pid: 988, name: 'Music player', volume: 0.35, muted: false, active: false },
    { pid: 0, name: 'System sounds', volume: 1, muted: true, active: false },
  ],
}

let displayMode = 'auto'

const TEXT_SIZE_STEPS = [90, 100, 110, 125, 150]
let textSize = 100
const setTextSize = (p: number) => {
  textSize = TEXT_SIZE_STEPS.includes(p) ? p : 100
  previewBus.emit('text-size', textSize)
  return textSize
}

const phone: { lan: boolean; code: string | null; pairUri: string | null } = { lan: false, code: null, pairUri: null }
const now = () => Math.floor(Date.now() / 1000)
const steam = (appid: number, file: string) => `https://cdn.cloudflare.steamstatic.com/steam/apps/${appid}/${file}`

function game(appid: number, title: string, extra: Record<string, unknown> = {}) {
  return {
    id: title.toLowerCase().replace(/[^a-z0-9]+/g, '-'),
    title,
    slug: title.toLowerCase().replace(/[^a-z0-9]+/g, '-'),
    cover: steam(appid, 'library_600x900.jpg'),
    hero: steam(appid, 'library_hero.jpg'),
    installDir: `C:\\Users\\you\\Kryoto Games\\${title}`,
    executable: `${title}.exe`,
    defaultArgs: '',
    entries: [],
    source: 'Steam + gbe_fork',
    preferredEntry: null,
    askEachTime: false,
    launchOptions: '',
    compatTool: null,
    applyOverrides: true,
    playtimeSeconds: 0,
    lastPlayed: null,
    addedAt: now() - 86400 * 20,
    version: 'b1',
    short: null,
    developer: null,
    nsfw: false,
    ...extra,
  }
}

/**
 * `?shots`: the library in the pictures on kryo.to and GitHub
 * (scripts/screenshots.mjs): games people know, up to date, nothing broken.
 */
export const SHOTS = typeof location !== 'undefined' && location.search.includes('shots')
/** `?node-fit`: a PC that measures up for a Kryoto node (lib/node-fit.ts); with `keeper` too, the account is one already. */
const NODE_FIT = typeof location !== 'undefined' && location.search.includes('node-fit')
const shotGames = () => [
  game(367520, 'Hollow Knight', { icon: 'https://shared.akamai.steamstatic.com/community_assets/images/apps/367520/f6ab055c2366237200b1a31cccbd6cf81e436d72.jpg', kdnManifest: 'preview', playtimeSeconds: 162000, lastPlayed: now() - 3600 * 3, developer: 'Team Cherry', sizeGb: 1.1 }),
  game(268910, 'Cuphead', { playtimeSeconds: 18000, lastPlayed: now() - 86400 * 4, sizeGb: 3.6 }),
  game(504230, 'Celeste', { playtimeSeconds: 30000, lastPlayed: now() - 86400 * 9, sizeGb: 1.2 }),
  game(1145360, 'Hades', { playtimeSeconds: 72000, lastPlayed: now() - 86400 * 30, source: 'Steam', launcher: 'steam', sizeGb: 15.4 }),
  game(413150, 'Stardew Valley', { playtimeSeconds: 226800, lastPlayed: now() - 86400 * 12, sizeGb: 0.7 }),
  game(391540, 'Undertale', { playtimeSeconds: 7200, lastPlayed: now() - 86400 * 2, sizeGb: 0.2 }),
  game(1942280, 'Brotato', { playtimeSeconds: 12600, lastPlayed: now() - 86400, sizeGb: 0.6 }),
  game(632360, 'Risk of Rain 2', { playtimeSeconds: 41400, lastPlayed: now() - 86400 * 3, sizeGb: 3.9 }),
  game(105600, 'Terraria', { playtimeSeconds: 97200, lastPlayed: now() - 86400 * 60, source: 'Steam', launcher: 'steam', sizeGb: 0.5 }),
].map((g) => ({ ...g, version: g.id === 'stardew-valley' ? '1.6.14' : null })) // one has an update waiting

const games = (SHOTS ? shotGames() : [
  game(1190600, 'Captain Hardcore', {
    executable: 'Captain Hardcore.exe',
    entries: [
      { executable: 'Captain Hardcore.exe', arguments: '', workingdir: '', description: '', oslist: 'windows', type: 'vr' },
      {
        executable: 'Captain Hardcore.exe',
        arguments: '-nohmd',
        workingdir: '',
        description: 'Captain Hardcore Desktop Mode',
        oslist: 'windows',
        type: 'default',
      },
    ],
    source: 'Steam (DRM-free)',
    playtimeSeconds: 5400,
    lastPlayed: now() - 86400 * 4,
    short: 'A VR action game with a desktop mode behind -nohmd.',
    developer: 'AntiZero Games',
    nsfw: true,
    version: 'b20488383',
  }),
  game(367520, 'Hollow Knight', {
    kdnManifest: 'preview',
    kdnParts: ['lang:english', 'dlc:1', 'dlc:2'],
    // Steam's square icon for the Library list; the other games draw their covers there.
    icon: 'https://shared.akamai.steamstatic.com/community_assets/images/apps/367520/f6ab055c2366237200b1a31cccbd6cf81e436d72.jpg',
    playtimeSeconds: 162000,
    lastPlayed: now() - 3600 * 3,
    source: 'Steam (DRM-free)',
    // One of its DLC already in (the Add-ons & DLC card, previewAddons below).
    addons: [{ label: 'DLC: Hidden Dreams', file: 'Hollow Knight DLC - Hidden Dreams - Kryoto.7z', files: ['DLC/hidden_dreams.pak'], replaced: [], installedAt: now() - 86400 * 5, kdnManifest: 'a'.repeat(64) }],
  }),
  game(504230, 'Celeste', { playtimeSeconds: 30000, lastPlayed: now() - 86400 * 9 }),
  game(1145360, 'Hades', { playtimeSeconds: 72000, lastPlayed: now() - 86400 * 30, source: 'Steam + Kryoto Online', launcher: 'steam' }),
  // Installed from the player's own file, which matched nothing kryo.to lists.
  game(413150, 'Stardew Valley', { playtimeSeconds: 0, version: '1.6', unverified: true }),
  // One Steam game, two listings: the public build and the gb27 beta.
  game(2027330, 'GoreBox', { steamBranch: 'public', playtimeSeconds: 7200, lastPlayed: now() - 86400 * 2 }),
  game(2027330, 'GoreBox27 (early access)', { steamBranch: 'gb27', playtimeSeconds: 3600, lastPlayed: now() - 86400 }),
  // A beta listed under the very same name: only its tag tells them apart.
  game(2027330, 'GoreBox', {
    id: 'gorebox-public-beta',
    slug: 'gorebox-public-beta',
    steamBranch: 'public-beta',
    installDir: 'C:\\Users\\you\\Kryoto Games\\GoreBox (public beta)',
    playtimeSeconds: 1080,
    lastPlayed: now() - 86400 * 3,
  }),
  game(105600, 'Terraria', {
    launcher: 'steam',
    playtimeSeconds: 900,
    lastPlayed: now() - 86400 * 60,
    source: 'Steam + online-fix',
  }),
]) as Record<string, unknown>[]

const running = new Set<string>()
type PreviewNote = { id: string; text: string; createdAt: number; editedAt: number | null; stamp: Record<string, unknown> | null; imported: boolean; pinned?: boolean; sync?: boolean; dirty?: boolean }
/** Notes as notes.rs keeps them: one Global, one older build's, one imported. */
const previewNotes = new Map<string, PreviewNote[]>([
  ['global', [{ id: 'g1', text: 'Keys to remember: **F12** screenshot, **Ctrl+Shift+Tab** overlay', createdAt: Date.now() - 86_400_000 * 3, editedAt: null, stamp: null, imported: false, pinned: true }]],
  [
    'captain-hardcore',
    [
      { id: 'c0', text: 'Old note from the overlay: boss is weak to fire', createdAt: Date.now() - 86_400_000 * 40, editedAt: null, stamp: null, imported: true },
      { id: 'c1', text: 'Door code in the lab: `4471`', createdAt: Date.now() - 86_400_000 * 12, editedAt: null, stamp: { version: 'b0.9', build: '5e1f0a2b7c3d', branch: null, source: 'Steam', kept: false, unverified: false }, imported: false },
    ],
  ],
])
/** Settings > Patchbay's own server for `key`, by host, as the native side reports it. */
function ownHost(key: 'savesEndpoint' | 'achievementsEndpoint'): string | null {
  try {
    return settings[key] ? new URL(String(settings[key])).host : null
  } catch {
    return null
  }
}

const settings: Record<string, unknown> = {
  libraryDir: 'C:\\Users\\you\\Kryoto Games',
  deleteArchives: true,
  downloadDir: '',
  startPage: 'library',
  defaultCompatTool: null,
  minimizeOnPlay: false,
  phoneLan: false,
  notifyDownloads: true,
  palette: 'monochrome',
  radius: 'pill',
  font: 'teletext',
  showAdult: false,
  followAccount: true,
  libraryFolders: ['D:\\Games\\Kryoto'],
  askInstallFolder: true,
  sendReports: true,
  closeToTray: true,
  startWithSystem: false,
  autoShortcut: true,
  pressEffect: true,
  sharePlaytime: true,
  connections: 16,
  speedLimitMb: 0,
  downloadHours: false,
  downloadFrom: 23 * 60,
  downloadTo: 7 * 60,
  whilePlaying: 'slow',
  speedInBits: false,
  downloadOrder: [] as string[],
  catalogEndpoint: '',
  connect: 'auto',
  share: false,
  shareLaws: false,
  shareCapGb: 100,
  shareUploadMbit: null,
  shareMeasuredUpMbit: 0,
  nodesDirectoryUrl: '',
  savesEndpoint: '',
  achievementsEndpoint: '',
  debrid: '',
  extractInPlace: false,
  // An everyday player: this version's What's new (setup/FirstStart.tsx) and
  // found-games check are behind them. `?whatsnew` in the preview shows them.
  seenNotices:
    typeof location !== 'undefined' && location.search.includes('whatsnew')
      ? []
      : [
          ...['intro', 'found-games'].map((n) => `${n}-${__APP_VERSION__.replace(/\./g, '-')}`),
          // This version's What's new (FirstStart's SETUP_ID, one per minor version).
          setupId(WHATS_NEW_FOR),
        ],
  // `?firststart` in the preview shows the first-start setup (setup/FirstStart.tsx).
  welcomed: typeof location === 'undefined' || !location.search.includes('firststart'),
  vrRuntime: '',
  vrStartSteamvr: true,
  blockAds: true,
  linuxMangohud: false,
  linuxGamemode: false,
  linuxFsr: false,
  stillBackgrounds: null,
  gameLanguage: '',
  cloudSaves: true,
  cloudSavesOnExit: true,
  cloudSavesRestore: 'auto',
  cloudSavesDetect: true,
  cloudSavesFind: 'precise',
  cloudSavesShare: true,
  cloudSavesKeepLocal: 5,
  pet: true,
  petMascot: 'telly',
  petSize: 'normal',
  discord: {
    on: true,
    browsing: false,
    line1: '{game}',
    line2: '{playtime} played',
    picture: 'cover',
    elapsed: true,
    playtime: true,
    adultNames: false,
    button1: { kind: 'desktop', label: '', url: '' },
    button2: { kind: 'rotate', label: '', url: '' },
  },
}

const GB = 1_073_741_824
const stored = (id: string, bytes: number) => {
  const g = games.find((x) => x.id === id) ?? {}
  return { id, title: String(g.title ?? id), folder: `C:\\Users\\you\\Kryoto Games\\${String(g.title ?? id)}`, bytes, lastPlayed: g.lastPlayed ?? null, cover: g.cover ?? null, nsfw: !!g.nsfw }
}

const LOG = [
  '2026-09-25 14:03:07Z INFO  app: Kryoto Desktop 0.2.2 started on windows',
  '2026-09-25 14:03:09Z INFO  storage: added library folder D:\\Games\\Kryoto',
  '2026-09-25 14:05:41Z ERROR download: dl-1: The connection kept dropping (timed out). Resume to try again.',
  '2026-09-25 14:07:12Z INFO  library: uninstalling Terraria from C:\\Users\\you\\Kryoto Games\\Terraria',
]

const dl = (over: Record<string, unknown>) => ({
  id: 'dl-1',
  slug: 'hades-ii',
  url: 'https://dl.kryo.to/d/preview',
  fileName: 'Hades II - Kryoto.7z',
  archivePath: '',
  total: 11_200_000_000,
  received: 3_900_000_000,
  speed: 38_000_000,
  extracted: 0,
  extractTotal: null,
  status: 'downloading',
  error: null,
  installDir: null,
  gameId: null,
  addedAt: now() - 600,
  finishedAt: null,
  meta: {
    title: 'Hades II',
    cover: steam(1145350, 'library_600x900.jpg'),
    hero: steam(1145350, 'library_hero.jpg'),
    executable: 'Hades2.exe',
    entries: [],
    source: 'Steam + gbe_fork',
    version: 'b1',
    sizeBytes: 11_200_000_000,
  },
  ...over,
})

/** Two lists of the account's and a followed one that gained a game (collections.rs). */
const collectionGame = (slug: string, title: string, gb: number | null, nsfw = false) => ({ slug, title, cover: null, nsfw, sizeBytes: gb === null ? null : gb * GB })
const collectionsPreview: { collections: { id: string; name: string; href: string; role: string; games: ReturnType<typeof collectionGame>[] }[]; installed: string[]; updates: { id: string; name: string; href: string; added: ReturnType<typeof collectionGame>[] }[] } = {
  collections: [
    { id: '101', name: 'Cozy nights', href: '/user/mira/c/cozy-nights', role: 'owner', games: [collectionGame('stardew-valley', 'Stardew Valley', 0.6), collectionGame('celeste', 'Celeste', 1.2), collectionGame('a-short-hike', 'A Short Hike', 0.4), collectionGame('unpacking', 'Unpacking', 1.1)] },
    { id: '102', name: 'Finished in a weekend', href: '/user/mira/c/weekend', role: 'owner', games: [collectionGame('celeste', 'Celeste', 1.2)] },
    { id: '201', name: 'Best of the decade', href: '/user/ren/c/decade', role: 'following', games: [collectionGame('hades-ii', 'Hades II', 9.8), collectionGame('tunic', 'TUNIC', 1.9), collectionGame('outer-wilds', 'Outer Wilds', null), collectionGame('after-dark', 'After Dark', 2.2, true)] },
  ],
  installed: ['201'],
  // The followed list's new game asks on start (library/CollectionInstall.tsx); `?collectionupdate` shows it.
  updates:
    typeof location !== 'undefined' && location.search.includes('collectionupdate')
      ? [{ id: '201', name: 'Best of the decade', href: '/user/ren/c/decade', added: [collectionGame('outer-wilds', 'Outer Wilds', 6.3)] }]
      : [],
}

const LOCKED = 'KDN is open to supporters only for now, and that may change. Become a supporter, or carry on with the mirrors: they are slower and need room for the archive as well.'
const downloadList: Record<string, unknown>[] = SHOTS ? [
  dl({ kdn: { manifestId: 'preview' }, received: 10_600_000_000, extracted: 10_600_000_000, extractTotal: 11_200_000_000, diskSpeed: 61_000_000, fromNodes: 7_900_000_000 }),
  dl({ id: 'dl-0', slug: 'celeste', status: 'installed', received: 1_200_000_000, total: 1_200_000_000, speed: 0, finishedAt: now() - 86400, gameId: 'celeste', meta: { ...dl({}).meta, title: 'Celeste', cover: steam(504230, 'library_600x900.jpg'), hero: steam(504230, 'library_hero.jpg') } }),
  // Its name is still arriving, letter by letter: only in the picture of Downloads.
  ...(location.search.includes('queue') ? [dl({ id: 'dl-3', slug: 'schedule-i', status: 'queued', received: 1_640_000_000, total: 2_075_315_145, speed: 0, meta: { ...dl({}).meta, title: 'Schedule I', cover: steam(3164500, 'library_600x900.jpg'), hero: steam(3164500, 'library_hero.jpg') } })] : []),
  dl({ id: 'dl-2', slug: 'brotato', status: 'installed', received: 600_000_000, total: 600_000_000, speed: 0, finishedAt: now() - 86400 * 2, gameId: 'brotato', meta: { ...dl({}).meta, title: 'Brotato', cover: steam(1942280, 'library_600x900.jpg'), hero: steam(1942280, 'library_hero.jpg') } }),
] : [
  dl({}),
  dl({
    id: 'dl-0',
    slug: 'celeste',
    status: 'installed',
    received: 1_200_000_000,
    total: 1_200_000_000,
    speed: 0,
    finishedAt: now() - 86400,
    gameId: 'celeste',
    meta: {
      ...dl({}).meta,
      title: 'Celeste',
      cover: steam(504230, 'library_600x900.jpg'),
      hero: steam(504230, 'library_hero.jpg'),
    },
  }),
  // Its checksum failed; the archive is kept for Install anyway.
  // KDN is for supporters now (src-tauri downloads.rs `Locked`): the sentence, Learn more, and the mirrors.
  dl({
    id: 'dl-locked',
    slug: 'hades-ii',
    url: 'release:hades-ii',
    status: 'failed',
    received: 0,
    total: 0,
    speed: 0,
    error: LOCKED,
    locked: { message: LOCKED, learnMore: '/faq#kdn' },
    meta: { ...dl({}).meta, title: 'Hades II', version: null },
  }),
  dl({
    id: 'dl-2',
    slug: 'schedule-i',
    status: 'failed',
    received: 2_075_315_145,
    total: 2_075_315_145,
    speed: 0,
    hashMismatch: true,
    error: "The archive from Kryoto's file host (dl.kryo.to) doesn't match kryo.to's checksum. Install it anyway, or Retry to download it again.",
    meta: {
      ...dl({}).meta,
      title: 'Schedule I',
      cover: steam(3164500, 'library_600x900.jpg'),
      hero: steam(3164500, 'library_hero.jpg'),
    },
  }),
]

/**
 * kryo.to's add-ons for the sample games (`addons` in /api/games/<slug>/downloads):
 * Hollow Knight's DLC, more than the card shows unfolded and one with a long
 * name, and Terraria's language pack and Online-Fix repair. `?addonchallenge`
 * makes kryo.to want its own check for every add-on (a new account).
 */
const addonFixture = (id: number, label: string, size: string, extra: Record<string, unknown> = {}) => ({
  id,
  label,
  note: null,
  source: 'DLC',
  version: 'b1',
  download_size: size,
  kind: 'addon',
  offered: true,
  links: [{ name: `${label.replace(/^DLC: /, 'Hollow Knight DLC - ')} - Kryoto.7z` }],
  pages: [],
  hashes: [],
  ...extra,
})
const previewAddons: Record<string, Record<string, unknown>[]> = {
  'hollow-knight': [
    // On KDN, with a newer build than the one installed: its row offers Update.
    addonFixture(9001, 'DLC: Hidden Dreams', '120 MB', { format: 'depot', kdn: { manifestId: 'b'.repeat(64) } }),
    addonFixture(9002, 'DLC: The Grimm Troupe', '340 MB'),
    addonFixture(9003, 'DLC: Lifeblood', '210 MB'),
    addonFixture(9004, 'DLC: Godmaster', '480 MB'),
    addonFixture(9005, 'DLC: Official Soundtrack and Digital Art Book with Concept Sketches', '1.1 GB'),
    addonFixture(9006, 'DLC: Silksong Preview Pack', '95 MB'),
    addonFixture(9007, 'DLC: Gods and Glory Costume Set', '60 MB'),
    addonFixture(9008, 'DLC: Voidheart Edition Extras', '150 MB'),
    addonFixture(9009, 'Language: Polish', '30 MB', { source: 'Language', language: 'polish', links: [{ name: 'Hollow Knight - Language Polish - Kryoto.7z' }] }),
  ],
  terraria: [
    addonFixture(9101, 'Japanese language pack', '45 MB', { source: 'Language', note: 'Menus and dialogue in Japanese.' }),
    addonFixture(9102, 'Online-Fix', '12 MB', { source: 'OnlineFix', kind: 'repair', note: 'Online play through Steam.' }),
  ],
}
const SIZE_UNIT: Record<string, number> = { KB: 1024, MB: 1024 ** 2, GB: 1024 ** 3 }
const sizeOf = (text: unknown) => {
  const [n, unit] = String(text ?? '').split(' ')
  return Math.round(Number(n) * (SIZE_UNIT[unit ?? ""] ?? 0)) || 200_000_000
}

// Initialized only by the browser-preview backend, never by native/web chat.
let simulation: ReturnType<typeof setInterval> | undefined
export function stopPreview() {
  clearInterval(simulation)
  simulation = undefined
}
export function startPreview() {
  if (simulation !== undefined) return
  simulation = setInterval(() => {
  let moved = false
  for (const d of downloadList) {
    if (d.status === 'downloading') {
      if (!SHOTS) d.received = Math.min(d.total as number, (d.received as number) + (d.speed as number) / 2)
      d.speed = 30_000_000 + Math.round(Math.random() * 16_000_000)
      if (d.received === d.total) {
        d.status = 'extracting'
        d.extractTotal = Math.round((d.total as number) * 1.6)
        d.extracted = 0
      }
      moved = true
    } else if (d.status === 'extracting' && d.extractTotal) {
      // Unpacks in a few seconds, then it is ready to play.
      d.extracted = Math.min(d.extractTotal as number, (d.extracted as number) + (d.extractTotal as number) / 12)
      if (d.extracted === d.extractTotal) {
        d.status = 'installed'
        d.finishedAt = now()
        const owner = d.addon ? games.find((g) => g.id === d.gameId) : undefined
        if (owner) {
          // An add-on goes into its game (addons.rs `install`).
          const list = ((owner.addons as Record<string, unknown>[] | undefined) ?? []).filter((a) => a.file !== d.fileName)
          // The language pack Add asked for: the game takes its language now (addons.rs `language_on_landing`).
          const asked = owner.askedPack as { label: string; language: string } | null | undefined
          const mine = !!asked && asked.label.toLowerCase() === String(d.addon).toLowerCase()
          const setLanguage = mine && owner.gameLanguage == null && settings.gameLanguage !== asked.language
          if (mine) owner.askedPack = null
          if (setLanguage) owner.gameLanguage = asked.language
          if (!d.repair) owner.addons = [...list, { label: d.addon, file: d.fileName, files: [`DLC/${String(d.fileName)}.pak`], replaced: [], installedAt: now(), language: mine ? asked.language : null, setLanguage, kdnManifest: (previewAddons[String(owner.slug)] ?? []).map((a) => String(a.id) === d.addonRelease && (a.kdn as { manifestId: string } | undefined)?.manifestId).find(Boolean) ?? null }]
          previewBus.emit('library-changed', null)
          previewBus.emit('notify', { title: `${String(d.addon).replace(/^DLC: /, '')} applied`, body: `Added to ${String(owner.title)}.`, gameId: owner.id })
        } else {
          previewBus.emit('notify', { title: `${(d.meta as { title: string }).title} is ready to play`, body: 'Installed. Press Play.', gameId: d.gameId ?? null })
        }
      }
      moved = true
    }
  }
  if (moved) previewBus.emit('downloads', downloadList.map((x) => ({ ...x })))
}, 500)
}
if (import.meta.hot) import.meta.hot.dispose(stopPreview)

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T

let previewChat: { state: string } = { state: 'off' }

// A small pretend chat for `pnpm dev`: messages live in memory, the other
// side "reads" and answers after a moment. Ids match lib/chat's conversation id.
type PreviewMsg = {
  msgId: string; conversationId: string; senderUser: string; outgoing: boolean; sentAt: number; receivedAt: number
  kind: 'text' | 'gif' | 'invite' | 'file'; body: string; replyTo: string | null; editedAt: number | null; deleted: boolean
  status: string; reactions: { emoji: string; userIds: string[] }[]
}
const previewMsgs: PreviewMsg[] = []
type PreviewRoomReaction = { emoji: string; count: number; mine: boolean; people: { name: string; username: string | null }[] }
const previewRoom: { id: string; body: string; replyTo?: { id: string; gone: boolean; name: string | null; username: string | null; excerpt: string } | null; createdAt: string; editedAt?: string | null; origin?: 'discord' | null; reactions?: PreviewRoomReaction[]; user: { id: string; username: string; displayName: string | null; avatarUrl: string | null; supporter: boolean } }[] = [
  { id: '1', body: 'anyone up for Lethal Company tonight?', createdAt: new Date().toISOString(), origin: 'discord', reactions: [{ emoji: '🔥', count: 2, mine: false, people: [{ name: 'Sol', username: 'sol' }, { name: 'Anonymous', username: null }] }], user: { id: '2', username: 'bo', displayName: 'Bo', avatarUrl: null, supporter: true } },
]
const previewVerified = new Set<string>()
let previewGroups: { id: string; name: string; members: { userId: string; role: string }[]; myRole: string }[] = [
  { id: '900', name: 'Lethal crew', members: [{ userId: '1', role: 'owner' }, { userId: '2', role: 'member' }, { userId: '8', role: 'member' }], myRole: 'owner' },
]
let previewBackup = { exists: false, updatedAtMs: 0, keptHere: false }
let previewSettings = { readReceipts: true, typing: true, notificationContent: 'name', gifsAuto: true }
const convOf = (peer: string) => {
  if (peer.startsWith('g:')) return `6772703a${BigInt(peer.slice(2)).toString(16).padStart(16, '0')}`
  const [lo, hi] = BigInt('1') <= BigInt(peer) ? [1n, BigInt(peer)] : [BigInt(peer), 1n]
  return `646d3a${lo.toString(16).padStart(16, '0')}${hi.toString(16).padStart(16, '0')}`
}
const newId = () => Array.from({ length: 16 }, () => Math.floor(Math.random() * 256).toString(16).padStart(2, '0')).join('')
const update = (m: PreviewMsg) => previewBus.emit('chat-updated', { ...m, reactions: m.reactions.map((r) => ({ ...r })) })
function previewSeed() {
  if (previewMsgs.length) return
  const now = Date.now()
  previewMsgs.push(
    { msgId: newId(), conversationId: convOf('2'), senderUser: '2', outgoing: false, sentAt: now - 3_600_000, receivedAt: now - 3_600_000, kind: 'text', body: 'Lethal Company tonight?', replyTo: null, editedAt: null, deleted: false, status: 'received', reactions: [] },
    { msgId: newId(), conversationId: convOf('2'), senderUser: '1', outgoing: true, sentAt: now - 3_500_000, receivedAt: now - 3_500_000, kind: 'text', body: 'yes! after dinner', replyTo: null, editedAt: null, deleted: false, status: 'read', reactions: [{ emoji: '🔥', userIds: ['2'] }] },
    { msgId: newId(), conversationId: convOf('6'), senderUser: '6', outgoing: false, sentAt: now - 600_000, receivedAt: now - 600_000, kind: 'text', body: 'hey, saw your review of OFME, can I ask something?', replyTo: null, editedAt: null, deleted: false, status: 'received', reactions: [] },
  )
}

// Game runtimes (runtimes.rs): a PC missing a few, and an install played out
// on timers, so the start-screen prompt and Settings can be clicked through.
const RUNTIMES = [
  { id: 'vc2015-x64', name: 'Visual C++ 2015-2022 (64-bit)', group: 'Visual C++', detail: 'Needed by most games made since 2015.', mb: 25, recommended: true, installed: true, cached: false },
  { id: 'vc2015-x86', name: 'Visual C++ 2015-2022 (32-bit)', group: 'Visual C++', detail: 'The same, for 32-bit games.', mb: 14, recommended: true, installed: true, cached: false },
  { id: 'vc2013-x86', name: 'Visual C++ 2013 (32-bit)', group: 'Visual C++', detail: 'Games from around 2014, 32-bit.', mb: 7, recommended: true, installed: false, cached: false },
  { id: 'vc2010-x86', name: 'Visual C++ 2010 (32-bit)', group: 'Visual C++', detail: 'Older games, 32-bit.', mb: 9, recommended: true, installed: false, cached: false },
  { id: 'directx', name: 'DirectX End-User Runtime (June 2010)', group: 'DirectX', detail: 'The extra DirectX 9, 10 and 11 files (d3dx9, XInput 1.3, XAudio 2.7) older games load. Windows does not include them.', mb: 1, recommended: true, installed: false, cached: false },
  { id: 'xna40', name: 'XNA Framework 4.0', group: 'XNA', detail: 'Games built with XNA, like Terraria and many indies from 2010 to 2016.', mb: 7, recommended: true, installed: false, cached: false },
  { id: 'dotnet8-desktop', name: '.NET 8 Desktop Runtime (64-bit)', group: '.NET', detail: 'Newer tools and games built on .NET, and many mod managers.', mb: 56, recommended: false, installed: false, cached: false },
  { id: 'netfx35', name: '.NET Framework 3.5', group: '.NET', detail: 'Games and launchers from the 2000s. A Windows feature: Windows Update supplies it, which can take a few minutes.', mb: 0, recommended: false, installed: true, cached: true },
]
let runtimesJob: Record<string, unknown> | null = null
let runtimesCancel = false
function previewRuntimesInstall(ids: string[]) {
  const chosen = RUNTIMES.filter((r) => ids.includes(r.id))
  runtimesCancel = false
  const results: { id: string; name: string; ok: boolean; detail: string }[] = []
  const emit = (p: Record<string, unknown>) => {
    runtimesJob = { current: null, step: 0, steps: chosen.length, fraction: 0, message: null, results: [...results], reboot: false, ...p }
    previewBus.emit('runtimes-progress', runtimesJob)
  }
  let t = 0
  const at = (ms: number, f: () => void) => setTimeout(() => !runtimesCancel && f(), (t += ms))
  chosen.forEach((r, i) =>
    [0.2, 0.55, 0.9, 1].forEach((f) => at(260, () => emit({ phase: 'downloading', current: r.name, step: i + 1, fraction: (0.4 * (i + f)) / chosen.length, message: `Downloading ${i + 1} of ${chosen.length}` }))),
  )
  at(900, () => emit({ phase: 'permission', fraction: 0.4, message: 'Windows is asking for permission' }))
  chosen.forEach((r, i) => {
    at(500, () => emit({ phase: 'installing', current: r.name, step: i + 1, fraction: 0.4 + (0.6 * i) / chosen.length, message: `Installing ${i + 1} of ${chosen.length}` }))
    at(900, () => {
      results.push({ id: r.id, name: r.name, ok: true, detail: 'Installed' })
      r.installed = true
      emit({ phase: 'installing', current: r.name, step: i + 1, fraction: 0.4 + (0.6 * (i + 1)) / chosen.length, message: `Installing ${i + 1} of ${chosen.length}` })
    })
  })
  at(300, () => emit({ phase: 'done', fraction: 1, message: 'All installed.' }))
}

/**
 * The friends list's actions against a copy of the sample friends, answered
 * the way kryo.to answers (`nobody` is an account that does not exist).
 */
let previewFriendsState: FriendsState | null = null
function previewFriendFetch(a: Record<string, unknown>): Record<string, unknown> {
  const s: FriendsState = (previewFriendsState ??= structuredClone(PREVIEW_FRIENDS))
  const method = String(a.method)
  const parts = String(a.path).split('/').slice(2)
  const body = (a.body ?? {}) as Record<string, unknown>
  const face = (f: { id: string; username: string; displayName: string | null; avatarUrl: string | null; supporter: boolean }) => ({ id: f.id, username: f.username, displayName: f.displayName, avatarUrl: f.avatarUrl, supporter: f.supporter })
  const befriend = (p: ReturnType<typeof face>) => s.friends.push({ ...p, favourite: false, nickname: null, muted: false, online: false })
  let answer: Record<string, unknown> = { ok: true }
  if (parts[0] === 'friends' && parts[1] === 'requests' && !parts[2]) {
    const username = String(body.username ?? '').toLowerCase()
    if (!username || username === 'nobody') throw new Error('Nobody is called that. Check the spelling.')
    if (s.friends.some((f) => f.username === username)) throw new Error('You are already friends.')
    const theirs = s.incoming.find((r) => r.username === username)
    if (theirs) {
      s.incoming = s.incoming.filter((r) => r !== theirs)
      befriend(face(theirs))
      answer = { status: 'friends' }
    } else {
      s.sent = [{ id: String(100 + s.sent.length), username, displayName: null, avatarUrl: null, supporter: false, requestId: String(200 + s.sent.length) }, ...s.sent]
      answer = { status: 'requested' }
    }
  } else if (parts[0] === 'friends' && parts[1] === 'requests') {
    const incoming = s.incoming.find((r) => r.requestId === parts[2])
    if (incoming && body.action === 'accept') befriend(face(incoming))
    s.incoming = s.incoming.filter((r) => r.requestId !== parts[2])
    s.sent = s.sent.filter((r) => r.requestId !== parts[2])
  } else if (parts[0] === 'friends' && parts[1] === 'invites') {
    answer = { url: 'https://kryo.to/friends/invite/preview-invite-link', expiresAt: new Date(Date.now() + 7 * 86_400_000).toISOString() }
  } else if (parts[0] === 'friends' && method === 'DELETE') {
    s.friends = s.friends.filter((f) => f.id !== parts[1])
  } else if (parts[0] === 'friends' && method === 'PATCH') {
    s.friends = s.friends.map((f) => (f.id === parts[1] ? { ...f, favourite: !!body.favourite } : f))
  } else if (parts[0] === 'blocks' && method === 'POST') {
    const gone = s.friends.find((f) => f.id === parts[1])
    s.friends = s.friends.filter((f) => f.id !== parts[1])
    if (gone) s.hidden = [...s.hidden, gone.username]
  } else if (parts[0] === 'mutes') {
    s.friends = s.friends.map((f) => (f.id === parts[1] ? { ...f, muted: method === 'POST' } : f))
  }
  s.outgoing = s.sent.length
  previewBus.emit('friends-state', structuredClone(s))
  return answer
}

/** Move up and Move down on one of your own lists (lib/collections.ts `move`, suggestion #184). */
function previewCollectionOrder(a: Record<string, unknown>): Record<string, unknown> {
  const own = collectionsPreview.collections.filter((c) => c.role === 'owner')
  if (a.method === 'GET') return { collections: own.map(({ id, name }) => ({ id, name })) }
  // `?collectionorder=none`: a kryo.to that cannot keep an order yet.
  if (location.search.includes('collectionorder=none')) return storeAnswer({ ok: false, status: 503, data: { error: 'Moving collections is not available right now.' } })
  collectionsPreview.collections = arrange(collectionsPreview.collections, (a.body as { ids: string[] }).ids)
  previewBus.emit('collections-state', clone(collectionsPreview))
  return { ok: true }
}

/**
 * Library right-click > Add to collection (lib/collections.ts `setItem`,
 * suggestion #71). kryo.to once refused a game with "A game slug is
 * required"; Hollow Knight stands in for it. The refusal is read the way the
 * app reads the Store page's answer (`storeAnswer`), so its words reach the player.
 */
function previewCollectionItem(a: Record<string, unknown>): Record<string, unknown> {
  const [, , , , id, rest] = String(a.path).split('/')
  const add = a.method === 'POST'
  const slug = add ? String((a.body as { slug?: unknown } | null)?.slug ?? '') : new URLSearchParams(rest?.split('?')[1]).get('slug') ?? ''
  if (add && slug === 'hollow-knight') return storeAnswer({ ok: false, status: 400, data: { error: 'A game slug is required.' } })
  const c = collectionsPreview.collections.find((x) => x.id === id)
  if (!c) throw new Error('That collection is gone.')
  c.games = add ? (c.games.some((g) => g.slug === slug) ? c.games : [...c.games, collectionGame(slug, slug, 1)]) : c.games.filter((g) => g.slug !== slug)
  previewBus.emit('collections-state', clone(collectionsPreview))
  return { ok: true }
}

/**
 * Playing now, Played and Find players for any game (library/PlayersHere.tsx),
 * and the "Show me to others playing the same game" setting: Bo plays now, two
 * people played, Sol is looking, and Mira (you) can post.
 */
let previewSameGame = 'everyone'
let previewMyPost: Record<string, unknown> | null = null
function previewPlayers(a: Record<string, unknown>): Record<string, unknown> {
  const path = String(a.path)
  const method = String(a.method)
  if (path === '/api/privacy/social') {
    if (method === 'PUT') previewSameGame = String((a.body as { sameGameTo?: unknown } | null)?.sameGameTo ?? previewSameGame)
    return { privacy: { sameGameTo: previewSameGame } }
  }
  const slug = decodeURIComponent(path.split('/')[3] ?? '')
  const at = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()
  const game = { slug, title: games.find((g) => g.slug === slug)?.title ?? slug, cover: null }
  if (path.endsWith('/looking')) {
    if (method === 'DELETE') previewMyPost = null
    else {
      const body = (a.body ?? {}) as { note?: string }
      previewMyPost = { id: '77', game, person: { username: 'mira', displayName: 'Mira', avatarUrl: null }, note: body.note ?? null, fluxer: null, createdAt: at(0), expiresAt: new Date(Date.now() + 2 * 3_600_000).toISOString(), mine: true }
    }
    return method === 'DELETE' ? { ok: true } : { post: previewMyPost }
  }
  if (path.endsWith('/report')) return { ok: true }
  const person = (username: string, displayName: string, friend: boolean) => ({ username, displayName, avatarUrl: null, friend, canMessage: true, canAddFriend: !friend })
  const played = [
    { ...person('sol', 'Sol', false), lastPlayedAt: at(60 * 26), hours: 12.5 },
    { ...person('rook', 'Rook', false), lastPlayedAt: at(60 * 24 * 5), hours: 0.4 },
  ]
  if (path.includes('list=played')) return { played: { people: [{ ...person('kit', 'Kit', false), lastPlayedAt: at(60 * 24 * 40), hours: 140 }], next: null } }
  const sol = { id: '12', game, person: { username: 'sol', displayName: 'Sol', avatarUrl: null }, note: 'Need **two more** for a run tonight', fluxer: 'sol_', createdAt: at(12), expiresAt: at(-108), mine: false }
  return {
    online: true,
    signedIn: true,
    counts: { playingNow: 1, players: 3 },
    playingNow: { people: [{ ...person('bo', 'Bo', true), since: at(65) }], more: 0 },
    played: { people: played, next: '10' },
    posts: previewMyPost ? [sol, previewMyPost] : [sol],
    postCount: previewMyPost ? 2 : 1,
    mine: { post: previewMyPost, canPost: true, why: null },
  }
}

const HANDLERS: Record<string, (a: Record<string, unknown>) => unknown> = {
  friends_fetch: (a) => {
    const path = String(a.path)
    if (path.startsWith('/api/account/notes')) return { entries: [], cursor: null, more: false, refused: [] }
    if (path === '/api/account/collections') return previewCollectionOrder(a)
    if (path === '/api/nodes/keeper') return { keeper: { id: '1', username: 'preview', role: location.search.includes('keeper') }, minimums: { storage_gb: 250, players: 4, up_mbit: 20, online_hours: 12 } }
    if (path.startsWith('/api/account/collections/')) return previewCollectionItem(a)
    if (/^\/api\/games\/[^/]+\/(players|looking)/.test(path) || path.startsWith('/api/looking/') || path === '/api/privacy/social') return previewPlayers(a)
    return previewFriendFetch(a)
  },
  store_refresh_account: () => null,
  // Community updates (src-tauri community_offer.rs): the first game has a newer build, half played.
  community_offer_state: (a) => (!SHOTS && a.id === games[0]?.id
    ? { shown: true, toVersion: '1.4.2', kryotoVersion: '1.4.0', playedSeconds: 420, needSeconds: 600, exitCode: 0, shots: ['C:\\shots\\one-180.png', 'C:\\shots\\one-540.png'], autoShots: true, offerId: null, offerState: null, reasons: [], note: null }
    : { shown: false }),
  // The second game: Steam has a newer build to try.
  community_update_check: (a) => (!SHOTS && a.id === games[1]?.id ? { available: true, steamBuildId: '24935044', kryotoBuildId: '19870421', reason: null } : { available: false }),
  community_update_try: () => ({ shown: true, toVersion: 'Steam build 24935044', kryotoVersion: '1.0', playedSeconds: 0, needSeconds: 600, exitCode: null, shots: [], autoShots: true, offerId: null, offerState: null, reasons: [], note: null }),
  community_offer_add_shot: () => ({ shown: true, toVersion: '1.4.2', kryotoVersion: '1.4.0', playedSeconds: 720, needSeconds: 600, exitCode: 0, shots: ['shot.png'], autoShots: true, offerId: null, offerState: null, reasons: [], note: null }),
  community_offer_send: () => ({ shown: true, toVersion: '1.4.2', kryotoVersion: '1.4.0', playedSeconds: 720, needSeconds: 600, exitCode: 0, shots: ['shot.png'], autoShots: true, offerId: '1', offerState: 'review', reasons: [] }),
  // Cloud saves (src-tauri saves/): one game with every kind of location, a conflict on another.
  cloud_saves_status: () => ({ feature: true, on: true, perk: true, allowance: { totalBytes: GB, versionsPerGame: 5, maxBackupBytes: 100 * 1_048_576, maxRawBytes: 400 * 1_048_576 }, usage: { bytes: 214_000_000, games: 7, versions: 23 }, lastSync: now() - 300, conflicts: [], endpoint: ownHost('savesEndpoint'), mode: settings.savesMode === 'local' ? 'local' : ownHost('savesEndpoint') ? 'patchbay' : 'account', localDir: (settings.savesLocalDir as string) || null }),
  cloud_saves_refresh: () => HANDLERS.cloud_saves_status!({}),
  cloud_saves_library: () => games.slice(0, 4).map((g, i) => ({ id: g.id, title: g.title, lastBackupAt: i === 1 ? null : now() - i * 3600, conflict: i === 1, error: null, tooBig: i === 2 })),
  cloud_saves_game: (a) => {
    const index = games.findIndex((g) => g.id === a.id)
    const conflict = index === 1
    // The third game is one whose folder holds downloaded maps: too big.
    const big = index === 2
    const loc = (source: string, sourceLabel: string, label: string, files: number, bytes: number, extra: Record<string, unknown> = {}) => ({ key: `${source}:${label}`, kind: 'files', root: 'Documents', label, source, sourceLabel, path: `C:\\Users\\you\\${label}`, exists: files > 0, files, bytes, values: 0, score: null, reasons: [], leftOut: [], ...extra })
    return {
      identity: { key: 'steam:367520', aliases: ['steam:367520'], appid: '367520' },
      feature: true, on: true, perk: true,
      // The first game was found precisely; the second asks next time; the rest offer it.
      finding: { mode: index === 1 ? 'precise' : 'smart', canPrecise: true, preciseNext: index === 1, preciseFound: index === 0, preciseDeclined: false, preciseSessions: index === 0 ? 1 : 0 },
      locations: [
        ...(index === 0 ? [loc('detected', 'Precise', 'AppData\\Roaming\\Team Cherry\\Hollow Knight\\profiles', 2, 64_000, { score: 85, reasons: ['the game wrote here', 'named after the game'] })] : []),
        loc('emulator', 'Emulator', 'AppData\\Roaming\\GSE Saves\\367520', 3, 48_000),
        loc('known', 'Known', 'AppData\\LocalLow\\Team Cherry\\Hollow Knight', big ? 480 : 6, big ? 438_000_000 : 1_900_000, big ? {} : { leftOut: ['mapcache'] }),
        loc('engine', 'Engine', 'HKEY_CURRENT_USER\\Software\\Team Cherry\\Hollow Knight', 0, 0, { kind: 'registry', path: null, values: 35, exists: true }),
        loc('emulator', 'Emulator', 'AppData\\Roaming\\Goldberg SteamEmu Saves\\367520', 0, 0),
        loc('emulator', 'Emulator', 'Public Documents\\Steam\\RUNE\\367520', 0, 0),
      ],
      suggestions: [loc('detected', 'Detected', 'Documents\\My Games\\Hollow Knight', 2, 4_096, { score: 35, reasons: ["named in the game's files"] })],
      ignored: [loc('known', 'Known', 'AppData\\Local\\Hollow Knight', 0, 0)],
      heavy: big
        ? [
            { location: 'known:AppData\\LocalLow\\Team Cherry\\Hollow Knight', folder: 'maps', label: 'AppData\\LocalLow\\Team Cherry\\Hollow Knight\\maps', files: 18, bytes: 390_000_000 },
            { location: 'known:AppData\\LocalLow\\Team Cherry\\Hollow Knight', folder: 'Saves', label: 'AppData\\LocalLow\\Team Cherry\\Hollow Knight\\Saves', files: 6, bytes: 1_200_000 },
          ]
        : [],
      files: big ? 483 : 9, bytes: big ? 438_048_000 : 1_948_000, registryValues: 35, truncated: false, maxBackupBytes: 100 * 1_048_576, maxRawBytes: 400 * 1_048_576,
      state: { baseVersion: 'v3', baseHash: 'x', lastBackupAt: now() - 3600, lastRestoreAt: null, cloudHead: conflict ? { id: 'v4', size: 1_200_000, sha256: '', md5: '', fileCount: 9, machine: 'LIVING-ROOM-PC', createdAt: now() - 7200, parentId: 'v3' } : null, conflict, error: big ? 'These saves are 418 MB. A backup holds at most 400 MB of saves, even packed small. Nothing was packed or uploaded.' : null, tooBig: big, compressible: false, packedEstimate: null, compress: false },
      localBackups: [{ file: `${now() - 86400}.ksave`, createdAt: now() - 86400, size: 1_700_000 }],
    }
  },
  cloud_saves_location: () => null,
  cloud_saves_leave_out: () => null,
  cloud_saves_find_precisely: () => null,
  cloud_saves_add_folder: () => null,
  // Plays a backup's phases on the card, as the native side reports them.
  cloud_saves_backup: async (a) => {
    const step = (phase: string, done: number, total: number) => previewBus.emit('cloud-saves-progress', { gameId: a.id, phase, done, total })
    const wait = (ms: number) => new Promise((r) => setTimeout(r, ms))
    step('scanning', 0, 0)
    await wait(800)
    for (let i = 0; i <= 10; i++) { step('packing', i * 4_200_000, 42_000_000); await wait(150) }
    for (let i = 0; i <= 10; i++) { step('uploading', i * 2_600_000, 26_000_000); await wait(250) }
    step('checking', 0, 0)
    await wait(600)
    step('done', 0, 0)
    return 'Backed up.'
  },
  cloud_saves_versions: () => [3, 2, 1].map((n) => ({ id: `v${n}`, size: 1_900_000 - n * 1000, sha256: '', md5: '', fileCount: 9, machine: n === 2 ? 'LIVING-ROOM-PC' : 'DESKTOP-MIRA', createdAt: now() - n * 86400, parentId: n > 1 ? `v${n - 1}` : null })),
  cloud_saves_restore: () => 'Saves restored. What was here before is kept under Versions, On this PC.',
  cloud_saves_restore_local: () => 'Saves put back from this PC\'s backup.',
  cloud_saves_answer: () => null,
  cloud_achievements_status: () => ({ perk: true, games: 3, lastSync: Math.floor(Date.now() / 1000) - 120, endpoint: ownHost('achievementsEndpoint'), mode: settings.achievementsMode === 'local' ? 'local' : ownHost('achievementsEndpoint') ? 'patchbay' : 'account', localDir: (settings.savesLocalDir as string) || null }),
  patchbay_status: () => ({ saves: { endpoint: (settings.savesEndpoint as string) || null, token: false }, achievements: { endpoint: (settings.achievementsEndpoint as string) || null, token: false }, debrid: (settings.debrid as string) || null, debridToken: false, torboxToken: false }),
  patchbay_set_token: (a) => ({
    saves: { endpoint: null, token: a.slot === 'saves' && !!a.token },
    achievements: { endpoint: null, token: a.slot === 'achievements' && !!a.token },
    debrid: (settings.debrid as string) || null,
    debridToken: a.slot === 'real-debrid' && !!a.token,
    torboxToken: a.slot === 'torbox' && !!a.token,
  }),
  patchbay_test: (a) => (a.slot === 'real-debrid' ? 'Signed in as preview: premium, 120 days left.' : a.slot === 'torbox' ? 'Signed in as preview@example.com: paid plan until 2027-01-31.' : 'Connected. 3 games stored there.'),
  runtimes_list: () => RUNTIMES.map((r) => ({ ...r })),
  runtimes_install: (a) => previewRuntimesInstall(a.ids as string[]),
  runtimes_progress: () => runtimesJob,
  runtimes_cancel: () => {
    runtimesCancel = true
    runtimesJob = { ...runtimesJob, phase: 'canceled', current: null, message: 'Canceled. Nothing was installed.' }
    previewBus.emit('runtimes-progress', runtimesJob)
  },
  runtimes_clear_cache: () => 64_000_000,
  chat_status: () => previewChat,
  chat_set_context: () => null,
  chat_conversations: () => {
    previewSeed()
    const peers = [...new Set(previewMsgs.map((m) => m.conversationId))]
    return peers.map((c) => {
      const list = previewMsgs.filter((m) => m.conversationId === c)
      const last = list[list.length - 1] as PreviewMsg
      return { id: c, peerUserId: last.outgoing ? '2' : last.senderUser, lastAt: last.sentAt, unread: list.filter((m) => !m.outgoing && m.status === 'received').length, last }
    })
  },
  chat_messages: (a) => {
    previewSeed()
    return previewMsgs.filter((m) => m.conversationId === convOf(String(a.peer)))
  },
  chat_mark_read: (a) => {
    for (const m of previewMsgs) if (m.conversationId === convOf(String(a.peer)) && !m.outgoing) m.status = 'read'
    return null
  },
  chat_typing: () => null,
  chat_settings_get: () => previewSettings,
  chat_settings_set: (a) => {
    previewSettings = a.settings as typeof previewSettings
    return null
  },
  chat_gif_search: () => ({ gifs: [], attribution: 'Powered by GIPHY' }),
  chat_message_request: (a) => {
    const username = String(a?.username ?? '').replace(/^@/, '')
    if (username === 'nobody') throw new Error(`Nobody is called ${username}.`)
    return { status: 'requested', userId: '77', username, name: username }
  },
  chat_message_request_respond: () => null,
  chat_verify_info: (a) =>
    String(a.peer) === '3'
      ? { safetyNumber: [], verified: false, pendingChange: true }
      : { safetyNumber: ['05213', '88410', '29371', '64102', '77215', '30981', '45120', '99832', '11046', '58723', '20419', '67310'], verified: previewVerified.has(String(a.peer)), pendingChange: false },
  chat_verify_mark: (a) => {
    if (a.verified) previewVerified.add(String(a.peer))
    else previewVerified.delete(String(a.peer))
    return null
  },
  chat_identity_ack: () => null,
  chat_backup_status: () => previewBackup,
  chat_backup_create: () => {
    previewBackup = { exists: true, updatedAtMs: Date.now(), keptHere: true }
    return '7K2M-9QXR-4HWD-P8TC-3NVB-6YJF-1GSE-5ZAQ-0RKD-8MXT-2HPW-4CNV-B000'
  },
  chat_backup_delete: () => {
    previewBackup = { exists: false, updatedAtMs: 0, keptHere: false }
    return null
  },
  chat_devices: () => [
    { deviceId: '2', kind: 'desktop', name: 'GAMING-PC', certified: true, createdAtMs: Date.now() - 40 * 86_400_000, lastSeenDayMs: Date.now(), current: true },
    { deviceId: '9', kind: 'desktop', name: 'LAPTOP', certified: true, createdAtMs: Date.now() - 9 * 86_400_000, lastSeenDayMs: Date.now() - 3 * 86_400_000, current: false },
  ],
  chat_device_revoke: () => null,
  chat_unlock: () => previewChat,
  chat_restore: () => null,
  chat_reset_identity: () => null,
  chat_send_invite: (a) => {
    const inv = a.invite as Record<string, unknown>
    const m: PreviewMsg = { msgId: newId(), conversationId: convOf(String(a.peer)), senderUser: '1', outgoing: true, sentAt: Date.now(), receivedAt: Date.now(), kind: 'invite', body: JSON.stringify({ ...inv, expiresAt: Date.now() + 900_000 }), replyTo: null, editedAt: null, deleted: false, status: 'sent', reactions: [] }
    previewMsgs.push(m)
    previewBus.emit('chat-message', m)
    return m
  },
  online_lobby: () => ({ lobby: '109775241075364289', hostSteamId: '76561198000000000' }),
  steam_join_lobby: () => null,
  chat_report: () => null,
  chat_send_gif: (a) => {
    const m: PreviewMsg = { msgId: newId(), conversationId: convOf(String(a.peer)), senderUser: '1', outgoing: true, sentAt: Date.now(), receivedAt: Date.now(), kind: 'gif', body: JSON.stringify(a.gif), replyTo: null, editedAt: null, deleted: false, status: 'sent', reactions: [] }
    previewMsgs.push(m)
    return m
  },
  chat_send_file: (a) => {
    const m: PreviewMsg = { msgId: newId(), conversationId: convOf(String(a.peer)), senderUser: '1', outgoing: true, sentAt: Date.now(), receivedAt: Date.now(), kind: 'file', body: JSON.stringify({ name: 'tall-screenshot.svg', mime: 'image/svg+xml', size: 2048, width: 400, height: 800 }), replyTo: null, editedAt: null, deleted: false, status: 'sent', reactions: [] }
    previewMsgs.push(m)
    return m
  },
  room_list: (a) => ({ canModerate: false, messages: a.after ? previewRoom.filter((m) => Number(m.id) > Number(a.after)) : previewRoom }),
  room_post: (a) => {
    const to = previewRoom.find((m) => m.id === a.replyTo)
    previewRoom.push({
      id: String(previewRoom.length + 1),
      body: String(a.text),
      replyTo: to ? { id: to.id, gone: false, name: to.user.displayName, username: to.user.username, excerpt: to.body } : null,
      createdAt: new Date().toISOString(),
      user: { id: '1', username: 'mira', displayName: 'Mira', avatarUrl: null, supporter: false },
    })
    return {}
  },
  room_delete: (a) => {
    const at = previewRoom.findIndex((m) => m.id === a.id)
    if (at >= 0) previewRoom.splice(at, 1)
    return null
  },
  room_edit: (a) => {
    const m = previewRoom.find((x) => x.id === a.id)
    if (!m) throw new Error('No such message.')
    m.body = String(a.text)
    m.editedAt = new Date().toISOString()
    return { message: m }
  },
  room_react: (a) => {
    const m = previewRoom.find((x) => x.id === a.id)
    if (!m) throw new Error('That is not there any more.')
    const list = (m.reactions ??= [])
    const emoji = String(a.emoji)
    const r = list.find((x) => x.emoji === emoji)
    if (a.on !== false && !r) list.push({ emoji, count: 1, mine: true, people: [{ name: 'Mira', username: 'mira' }] })
    else if (a.on !== false && r && !r.mine) Object.assign(r, { count: r.count + 1, mine: true })
    else if (a.on === false && r?.mine) {
      if (r.count <= 1) list.splice(list.indexOf(r), 1)
      else Object.assign(r, { count: r.count - 1, mine: false })
    }
    return { reactions: [...list] }
  },
  chat_call_signal: () => null,
  chat_ice_servers: () => ({ iceServers: [{ urls: 'stun:stun.cloudflare.com:3478' }] }),
  chat_file_save: () => null,
  // Every second file fails, for the message that says so.
  chat_file_preview: (a) => {
    const nth = previewMsgs.filter((m) => m.kind === 'file').findIndex((m) => m.msgId === a.msg)
    if (nth % 2 === 1) throw new Error('This picture could not be fetched.')
    return `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="400" height="800"><rect width="400" height="800" fill="#7fd3ff"/><circle cx="200" cy="400" r="150" fill="#b26bff"/></svg>')}`
  },
  chat_groups: () => previewGroups,
  chat_group_create: (a) => {
    const g = { id: String(1000 + previewGroups.length), name: String(a.name), members: [{ userId: '1', role: 'owner' }, ...(a.members as string[]).map((userId) => ({ userId, role: 'member' }))], myRole: 'owner' }
    previewGroups = [g, ...previewGroups]
    return g
  },
  chat_group_rename: () => null,
  chat_group_add: (a) => previewGroups.find((g) => g.id === a.group),
  chat_group_remove: (a) => {
    previewGroups = previewGroups.filter((g) => g.id !== a.group)
    return null
  },
  chat_people: () => ({ people: [{ id: '8', username: 'rook', displayName: 'Rook', avatarUrl: null, supporter: false }] }),
  // Mentions (src/rich): the room's `@` list, names for ids the chat does not
  // know (anyone else reads as anonymous here), and the notify call.
  chat_mention_search: (a) => ({
    people: [
      { id: '2', username: 'bo', displayName: 'Bo', avatarUrl: null },
      { id: '8', username: 'rook', displayName: 'Rook', avatarUrl: null },
    ].filter((p) => p.username.includes(String(a.query ?? '').toLowerCase())),
  }),
  chat_mention_lookup: (a) => ({ people: Object.fromEntries((a.ids as string[]).map((id) => [id, { state: 'anonymous' }])) }),
  chat_mention_notify: () => null,
  chat_export_history: () => 'C:\Users\you\Documents\kryoto-chat-history.json',
  chat_send: (a) => {
    const peer = String(a.peer)
    const m: PreviewMsg = { msgId: newId(), conversationId: convOf(peer), senderUser: '1', outgoing: true, sentAt: Date.now(), receivedAt: Date.now(), kind: 'text', body: String(a.text), replyTo: (a.replyTo as string) ?? null, editedAt: null, deleted: false, status: 'sent', reactions: [] }
    previewMsgs.push(m)
    setTimeout(() => { m.status = 'delivered'; update(m) }, 600)
    setTimeout(() => previewBus.emit('chat-typing', { conversationId: m.conversationId, userId: peer, active: true }), 900)
    setTimeout(() => {
      m.status = 'read'
      update(m)
      const reply: PreviewMsg = { ...m, msgId: newId(), senderUser: peer, outgoing: false, sentAt: Date.now(), receivedAt: Date.now(), body: 'sounds good', replyTo: null, status: 'received', reactions: [] }
      previewMsgs.push(reply)
      previewBus.emit('chat-message', reply)
    }, 2200)
    return m
  },
  chat_edit: (a) => {
    const m = previewMsgs.find((x) => x.msgId === a.msg)
    if (!m) throw new Error('No such message.')
    m.body = String(a.text)
    m.editedAt = Date.now()
    return m
  },
  chat_delete: (a) => {
    const m = previewMsgs.find((x) => x.msgId === a.msg)
    if (m) { m.deleted = true; m.body = ''; m.reactions = []; update(m) }
    return null
  },
  chat_react: (a) => {
    const m = previewMsgs.find((x) => x.msgId === a.msg)
    if (!m) return null
    const emoji = String(a.emoji)
    let r = m.reactions.find((x) => x.emoji === emoji)
    if (a.remove) { if (r) r.userIds = r.userIds.filter((u) => u !== '1'); m.reactions = m.reactions.filter((x) => x.userIds.length) }
    else { if (!r) { r = { emoji, userIds: [] }; m.reactions.push(r) } if (!r.userIds.includes('1')) r.userIds.push('1') }
    update(m)
    return null
  },
  chat_enable: () => {
    previewChat = { state: 'connecting' }
    setTimeout(() => {
      previewChat = { state: 'online', userId: '1', deviceId: '2' } as { state: string }
      previewBus.emit('chat-status', previewChat)
    }, 800)
    return previewChat
  },
  chat_remove_device: () => {
    previewChat = { state: 'off' }
    previewBus.emit('chat-status', previewChat)
  },
  compat_status: () => ({
    tools: [
      { name: 'GE-Proton10-17', path: '/home/you/.local/share/to.kryo.desktop/compat/GE-Proton10-17/proton', kind: 'proton', managed: true },
      { name: 'Proton 9.0 (Beta)', path: '/home/you/.steam/steam/steamapps/common/Proton 9.0 (Beta)/proton', kind: 'proton', managed: false },
      { name: 'umu-run', path: '/home/you/.local/share/to.kryo.desktop/compat/umu/umu-run', kind: 'umu', managed: true },
      { name: 'wine', path: '/usr/bin/wine', kind: 'wine', managed: false },
    ],
    umu: '/home/you/.local/share/to.kryo.desktop/compat/umu/umu-run',
    mangohud: true,
    gamemode: false,
  }),
  library_list: () => clone(games),
  library_set_hidden: (a) => {
    for (const g of games) if ((a.ids as string[]).includes(String(g.id))) g.hidden = a.hidden
    previewBus.emit('library-changed', null)
  },
  library_artwork: (a) => {
    const game = games.find((g) => g.id === a.id)
    if (!game) throw new Error('Game not found.')
    for (const key of ['cover', 'hero', 'logo', 'header', 'icon']) if (a[key]) game[key] = a[key]
    return clone(game)
  },
  game_running: () => [...running],
  // The overlay (shell/Companion.tsx): in the app Windows answers these.
  companion_state: () => ({ up: overlayUp, gameId: [...running][0] ?? null }),
  companion_toggle: () => overlayTurn(!overlayUp),
  companion_back: () => overlayTurn(false),
  companion_expand: () => overlayTurn(false),
  // Notes (notes.rs): kept in memory here, stamped as the app stamps them.
  notes_book: (a) => ({ id: a.book, title: games.find((g) => g.id === a.book)?.title ?? null, entries: [...(previewNotes.get(String(a.book)) ?? [])].reverse() }),
  notes_shelves: () =>
    [...previewNotes.entries()]
      .filter(([id, list]) => id !== 'global' && list.length)
      .map(([id, list]) => ({ id, title: games.find((g) => g.id === id)?.title ?? null, count: list.length, updated: Math.max(...list.map((e) => e.editedAt ?? e.createdAt)) }))
      .sort((x, y) => y.updated - x.updated),
  notes_add: (a) => {
    const text = String(a.text ?? '').trimEnd()
    if (!text.trim()) throw new Error('Write something first.')
    const g = games.find((x) => x.id === a.book) as Record<string, unknown> | undefined
    const stamp = g ? { version: (g.version as string) || null, build: g.buildSha ? String(g.buildSha).slice(0, 12) : null, branch: null, source: (g.source as string) ?? null, kept: !!g.pinnedVersion, unverified: !!g.unverified } : null
    const entry = { id: `n${Date.now().toString(36)}`, text, createdAt: Date.now(), editedAt: null, stamp, imported: false, pinned: false, sync: !!a.sync, dirty: !!a.sync }
    previewNotes.set(String(a.book), [...(previewNotes.get(String(a.book)) ?? []), entry])
    return clone(entry)
  },
  notes_edit: (a) => {
    const e = previewNotes.get(String(a.book))?.find((x) => x.id === a.id)
    if (!e) throw new Error('That note was deleted.')
    e.text = String(a.text)
    e.editedAt = Date.now()
    return clone(e)
  },
  notes_remove: (a) => void previewNotes.set(String(a.book), (previewNotes.get(String(a.book)) ?? []).filter((x) => x.id !== a.id)),
  notes_search: (a) => {
    const words = String(a.query).toLowerCase().split(/\s+/).filter(Boolean)
    return [...previewNotes.entries()].flatMap(([book, list]) => {
      const title = games.find((g) => g.id === book)?.title ?? null
      return list.filter((e) => words.length && words.every((w) => `${title ?? ''} ${e.text}`.toLowerCase().includes(w))).map((entry) => ({ book, title, entry: clone(entry) }))
    })
  },
  notes_import: () => 0,
  notes_pin: (a) => {
    const e = previewNotes.get(String(a.book))?.find((x) => x.id === a.id)
    if (!e) throw new Error('That note was deleted.')
    e.pinned = !!a.pinned
    return clone(e)
  },
  notes_pinned: (a) =>
    (a.books as string[]).flatMap((book) =>
      (previewNotes.get(book) ?? []).filter((e) => e.pinned).map((entry) => ({ book, title: games.find((g) => g.id === book)?.title ?? null, entry: clone(entry) })),
    ),
  // The account's copy (lib/notes-sync.ts): `friends_fetch` takes what goes up.
  notes_account: () => undefined,
  notes_share: (a) => {
    let n = 0
    for (const [book, list] of previewNotes) for (const e of list) if (!e.sync && (!a.id || (e.id === a.id && book === a.book))) (e.sync = e.dirty = true), n++
    return n
  },
  notes_outbox: () => ({
    account: '7',
    upserts: [...previewNotes].flatMap(([book, list]) => list.filter((e) => e.dirty).map((e) => ({ ...e, book, title: null, updatedAt: e.editedAt ?? e.createdAt, deleted: false }))),
    deletes: [],
    cursor: null,
  }),
  notes_sent: (a) => {
    const ids = (a.upserts as [string, number][]).map(([id]) => id)
    for (const list of previewNotes.values()) for (const e of list) if (ids.includes(e.id)) e.dirty = false
  },
  notes_merge: () => false,
  overlay_notice_open: (a) => {
    previewBus.emit('companion-tab', { tab: a.tab, about: a.about ?? null })
    return a.tab === 'site' ? null : overlayTurn(true)
  },
  overlay_quiet_set: (a) => {
    settings.overlayNotices = { ...(settings.overlayNotices as Record<string, unknown>), quiet: !!a.on }
    return !!a.on
  },
  overlay_quiet_words: () => undefined,
  // Notices over a game (overlay_notices.rs): there is no game in front here,
  // so nothing is ever taken; the notices page (window label `notices`), mounted
  // by hand for a look, is handed one of each kind once.
  overlay_notice: () => false,
  overlay_notices_take: () => previewNotices.splice(0),
  overlay_notices_fit: () => undefined,
  overlay_system_stats: () => ({ cpuPercent: 30 + Math.random() * 25, ramUsedBytes: 19.4e9, ramTotalBytes: 34.1e9, batteryPercent: null, batteryCharging: false }),
  overlay_audio_state: () => clone(overlayAudio),
  overlay_audio_set_volume: (a) => void (overlayAudio.volume = Number(a.volume)),
  overlay_audio_set_mute: (a) => void (overlayAudio.muted = Boolean(a.muted)),
  overlay_audio_session_volume: (a) => void overlayAudio.sessions.filter((s) => s.pid === a.pid).forEach((s) => (s.volume = Number(a.volume))),
  overlay_audio_session_mute: (a) => void overlayAudio.sessions.filter((s) => s.pid === a.pid).forEach((s) => (s.muted = Boolean(a.muted))),
  library_save: (a) => {
    const next = a.game as Record<string, unknown>
    const i = games.findIndex((g) => g.id === next.id)
    const old = games[i]
    if (!old) return clone(next)
    games[i] = { ...next, playtimeSeconds: old.playtimeSeconds, lastPlayed: old.lastPlayed, askedPack: old.askedPack }
    return clone(games[i])
  },
  library_add: (a) => {
    const g = { ...(a.game as Record<string, unknown>) }
    const path = String(a.exePath)
    g.id = String(g.slug || g.title || 'game').toLowerCase().replace(/[^a-z0-9]+/g, '-')
    g.installDir = path.replace(/[\\/][^\\/]+$/, '')
    g.executable = path.split(/[\\/]/).pop()
    g.addedAt = now()
    games.push(g)
    return clone(g)
  },
  library_remove: (a) => {
    const i = games.findIndex((g) => g.id === a.id)
    if (i >= 0) games.splice(i, 1)
    return false
  },
  library_uninstall_plan: (a) => {
    const g = games.find((x) => x.id === a.id)
    return {
      kind: 'delete',
      reason: null,
      folder: g ? String(g.installDir) : null,
      whole: true,
      files: 1284,
      bytes: 12.4 * 1024 ** 3,
      keptFiles: 0,
      keptBytes: 0,
      bin: true,
      binNote: null,
    }
  },
  game_launch: (a) => {
    const id = String(a.id)
    running.add(id)
    const g = games.find((x) => x.id === id)
    if (g) g.lastPlayed = now()
    previewBus.emit('game-state', { id, running: true, seconds: null, code: null })
    setTimeout(() => {
      running.delete(id)
      if (g) g.playtimeSeconds = (g.playtimeSeconds as number) + 600
      previewBus.emit('game-state', { id, running: false, seconds: 600, code: 0 })
    }, 6000)
    return null
  },
  game_stop: (a) => {
    running.delete(String(a.id))
    previewBus.emit('game-state', { id: a.id, running: false, seconds: 60, code: 1 })
    return null
  },
  game_launch_preview: (a) => {
    const g = a.game as { installDir: string; executable: string; entries: { executable: string; arguments: string }[]; launchOptions: string; defaultArgs: string }
    const e = a.entry != null ? g.entries[a.entry as number] : null
    const exe = e ? e.executable : g.executable
    const args = [e ? e.arguments : g.defaultArgs, g.launchOptions.replace(/^.*%command%/, '').trim()].filter(Boolean).join(' ')
    return `"${g.installDir}\\${exe}"${args ? ` ${args}` : ''}`
  },
  game_disk_size: (a) => (SHOTS ? Number(games.find((g) => g.installDir === a.installDir)?.sizeGb ?? 1) * 1e9 : 14_300_000_000),
  game_start_files: () => ['Hollow Knight.exe', 'Launcher/Start.bat', 'Redist/vcredist_x64.exe'],
  open_folder: () => null,
  game_languages: () => ['english', 'french', 'german', 'spanish'],
  game_shortcut: () => 'desktop',
  settings_get: () => ({ ...settings }),
  // Sharing with other players: on once the switch is, with two games held.
  share_status: () =>
    settings.share
      ? { state: 'sharing', problem: null, used: 61_400_000_000, cap: Number(settings.shareCapGb) * 1e9, held: 2, players: 1, uploadMbit: settings.shareUploadMbit == null ? Math.max(1, Math.floor((Number(settings.shareMeasuredUpMbit) || 20) / 2)) : Number(settings.shareUploadMbit) }
      : { state: 'off', problem: null, used: 0, cap: Number(settings.shareCapGb) * 1e9, held: 0, players: 0, uploadMbit: 0 },
  share_measure_upload: async () => {
    await new Promise((r) => setTimeout(r, 900))
    settings.shareMeasuredUpMbit = 84
    return 84
  },
  // Every sample game can use Kryoto Online, so the add-ons card shows it.
  online_check: () => null,
  addons_list: (a) => clone(previewAddons[String(a.slug)] ?? []),
  // Add on a game's Add-ons & DLC card: a row per add-on, for that game, minted at its turn.
  addons_get: (a) => {
    const g = games.find((x) => x.id === a.gameId)
    if (!g) throw new Error('That game is no longer in the library.')
    if (running.has(String(g.id))) throw new Error(`Close ${String(g.title)} first: its files are in use.`)
    if (a.pack) g.askedPack = a.pack
    const challenge = typeof location !== 'undefined' && location.search.includes('addonchallenge')
    const queued: string[] = []
    for (const want of a.ids as string[]) {
      const addon = (previewAddons[String(g.slug)] ?? []).find((x) => String(x.id) === want)
      if (!addon) continue
      const same = downloadList.find((d) => d.addonRelease === want && d.slug === g.slug && d.status !== 'installed' && d.status !== 'canceled')
      if (same) {
        queued.push(String(same.id))
        continue
      }
      const id = `dl-${Date.now()}-addon-${want}`
      const total = sizeOf(addon.download_size)
      const item = dl({
        id,
        slug: g.slug,
        gameId: g.id,
        url: '',
        fileName: (addon.links as { name: string }[])[0]?.name ?? `${String(addon.label)} - Kryoto.7z`,
        status: 'queued',
        received: 0,
        total,
        speed: 0,
        addedAt: now() + queued.length,
        addon: addon.label,
        addonRelease: want,
        repair: addon.kind === 'repair',
        meta: { ...dl({}).meta, title: /^DLC: /.test(String(addon.label)) ? `${String(g.title)} DLC - ${String(addon.label).slice(5)}` : `${String(g.title)} - ${String(addon.label)}`, cover: g.cover, hero: g.hero, version: g.version, sizeBytes: null },
      })
      downloadList.unshift(item)
      queued.push(id)
      // One at a time, as the native queue runs them: each starts when the one before is done.
      const begin = () => {
        if (downloadList.some((d) => d !== item && ['resolving', 'downloading', 'extracting'].includes(String(d.status)) && d.addon)) return setTimeout(begin, 700)
        item.status = 'resolving'
        previewBus.emit('downloads', clone(downloadList))
        setTimeout(() => {
          if (challenge) {
            Object.assign(item, { status: 'failed', error: 'kryo.to wants a check only its download window can pass. Press Download on it there and it carries on here.' })
          } else {
            Object.assign(item, { status: 'downloading', speed: 30_000_000 })
          }
          previewBus.emit('downloads', clone(downloadList))
        }, 700)
      }
      setTimeout(begin, 400)
    }
    previewBus.emit('downloads', clone(downloadList))
    return { queued, store: false }
  },
  addon_undo: (a) => {
    const g = games.find((x) => x.id === a.gameId)
    if (!g) throw new Error('That game is no longer in the library.')
    if (running.has(String(g.id))) throw new Error('Close the game first.')
    g.addons = ((g.addons as Record<string, unknown>[] | undefined) ?? []).filter((x) => x.file !== a.file)
    previewBus.emit('library-changed', null)
    return clone(g)
  },
  settings_save: (a) => ({ ...Object.assign(settings, a.settings) }),
  // Settings > Graphics (display_env.rs): only a Linux browser has it, as only
  // the Linux build does. `?software` is a machine whose WebGL got Mesa's
  // software renderer instead of the graphics driver (report-A), `?nowebgl`
  // one where WebGL did not start at all (KB-0377). Both run Automatic on
  // NVIDIA, so the window may stay black.
  display_state: () => {
    if (!/Linux/i.test(navigator.userAgent)) return null
    const software = location.search.includes('software')
    const noWebgl = location.search.includes('nowebgl')
    return {
      mode: displayMode,
      reason: 'Automatic: NVIDIA driver, DMA-BUF rendering off',
      healed: false,
      appimage: true,
      renderer: software ? 'llvmpipe (LLVM 19.1.7, 256 bits)' : noWebgl ? null : 'NVIDIA GeForce RTX 3070/PCIe/SSE2',
      drawing: software ? 'cpu' : noWebgl ? 'noWebgl' : 'gpu',
      onCpu: software,
      mayStayBlack: software || noWebgl,
    }
  },
  display_set_mode: (a) => {
    displayMode = String(a.mode)
    return null
  },
  display_rendered: () => null,
  // Only the Linux build asks WebGL what draws it.
  display_webgl_ask: () => false,
  // The app zooms every view (text_size.rs); here only the choice is kept.
  text_size_get: () => textSize,
  text_size_set: (a) => setTextSize(Number(a.percent)),
  text_size_step: (a) => {
    const i = TEXT_SIZE_STEPS.indexOf(textSize)
    const step = Number(a.step)
    return setTextSize(step === 0 ? 100 : TEXT_SIZE_STEPS[Math.min(TEXT_SIZE_STEPS.length - 1, Math.max(0, i + Math.sign(step)))]!)
  },
  // A finished KDN install, 41.5 GB in 14 minutes (about 395 Mbps), for `?node-fit`.
  downloads_list: () => clone(NODE_FIT ? [...downloadList, dl({ id: 'dl-fast', status: 'installed', kdn: { manifestId: 'preview' }, received: 41_500_000_000, speed: 0, startedAt: now() - 7200, unpackStartedAt: now() - 7200 + 840, finishedAt: now() - 6200 })] : downloadList),
  storage_overview: () => ({
    folders: [
      {
        path: String(settings.libraryDir),
        drive: 'C:',
        isDefault: true,
        exists: true,
        total: 953 * GB,
        free: 212 * GB,
        games: SHOTS ? games.filter((g) => !g.launcher).map((g) => stored(String(g.id), Number(g.sizeGb) * GB)) : [stored('captain-hardcore', 22.1 * GB), stored('stardew-valley', 0.6 * GB), stored('celeste', 1.2 * GB)],
      },
      { path: 'D:\\Games\\Kryoto', drive: 'D:', isDefault: false, exists: true, total: 1863 * GB, free: 1204 * GB, games: [] },
    ],
    elsewhere: SHOTS ? [] : [stored('terraria', 0.4 * GB), ...Array.from({ length: 24 }, (_, i) => ({ ...stored('hades', 0), id: `steam-${i}`, title: `Steam game ${i + 1}`, blocked: 'Steam manages this game.', launcher: 'steam' }))],
  }),
  storage_add_folder: (a) => {
    ;(settings.libraryFolders as string[]).push(String(a.path))
    return null
  },
  storage_remove_folder: () => null,
  storage_set_default: () => null,
  storage_folders: () => [
    { path: String(settings.libraryDir), drive: 'C:', isDefault: true, exists: true, total: NODE_FIT ? 1863 * GB : 953 * GB, free: NODE_FIT ? 1640 * GB : 212 * GB, games: [], hardDisk: false },
    ...(settings.libraryFolders as string[]).map((path, i) => ({ path, drive: i ? 'E:' : 'D:', isDefault: false, exists: true, total: 1863 * GB, free: 1204 * GB, games: [], hardDisk: true })),
  ],
  // Two folders' worth of lost installs (library.rs `library_find_kryoto_games`).
  library_find_kryoto_games: () => [
    { title: 'Hollow Knight', installDir: 'D:\\Games\\Kryoto\\Hollow Knight', cover: null, nsfw: false, playtimeSeconds: 41 * 3600 },
    { title: 'Hades II', installDir: 'D:\\Games\\Kryoto\\Hades II', cover: null, nsfw: false, playtimeSeconds: 0 },
  ],
  library_restore_found: (a) => (a.dirs as string[]).length,
  collections_state: () => clone(collectionsPreview),
  collection_install: (a) => {
    const c = collectionsPreview.collections.find((x) => x.id === a.id)
    if (!collectionsPreview.installed.includes(String(a.id))) collectionsPreview.installed.push(String(a.id))
    collectionsPreview.updates = collectionsPreview.updates.filter((u) => u.id !== a.id)
    for (const slug of a.slugs as string[]) {
      const g = c?.games.find((x) => x.slug === slug)
      if (g) downloadList.unshift(dl({ id: `dl-${slug}`, slug, status: 'queued', received: 0, total: g.sizeBytes, speed: 0, meta: { ...dl({}).meta, title: g.title, cover: g.cover }, libraryDir: a.folder ?? null }))
    }
    previewBus.emit('downloads', clone(downloadList))
    previewBus.emit('collections-state', clone(collectionsPreview))
    return (a.slugs as string[]).length
  },
  collection_later: (a) => {
    collectionsPreview.updates = collectionsPreview.updates.filter((u) => u.id !== a.id)
    previewBus.emit('collections-state', clone(collectionsPreview))
    return null
  },
  collection_forget: (a) => {
    collectionsPreview.installed = collectionsPreview.installed.filter((i) => i !== a.id)
    collectionsPreview.updates = collectionsPreview.updates.filter((u) => u.id !== a.id)
    previewBus.emit('collections-state', clone(collectionsPreview))
    return null
  },
  storage_move: () => null,
  logs_tail: () => LOG.join('\n'),
  logs_folder: () => 'C:\\Users\\you\\AppData\\Roaming\\to.kryo.desktop\\logs',
  logs_send: () => 1,
  phone_status: () => ({ ...phone, addresses: phone.lan ? ['192.168.1.20'] : [], codeExpiresIn: phone.code ? 300 : null, devices: [] }),
  phone_set_lan: (a) => {
    phone.lan = !!a.on
    return null
  },
  phone_new_code: () => {
    phone.code = '123456'
    phone.pairUri = 'kryoto://pair?code=123456'
    return phone.code
  },
  phone_revoke: () => null,
  // Remote (remote.rs): off until turned on, as for a fresh account.
  remote_status: () => ({ ...remoteConsent }),
  remote_set_consent: (a) => {
    Object.assign(remoteConsent, { enabled: a.enabled === true, decided: true })
    setTimeout(() => {
      previewBus.emit('remote-consent', { ...remoteConsent })
      previewBus.emit('remote-consent-done', { ok: true, error: null })
    }, 300)
    return null
  },
  log_write: () => null,
  shell_ready: () => null,
  download_pause: (a) => {
    const d = downloadList.find((x) => x.id === a.id)
    if (d) Object.assign(d, { status: 'paused', speed: 0 })
    previewBus.emit('downloads', clone(downloadList))
    return null
  },
  download_install_anyway: (a) => {
    const d = downloadList.find((x) => x.id === a.id)
    if (d) Object.assign(d, { status: 'extracting', hashMismatch: false, error: null })
    previewBus.emit('downloads', clone(downloadList))
    return null
  },
  // Install from a file (src-tauri from_file.rs): a file named after its game, the size of its build.
  archive_look: (a) => {
    const path = String(a.path ?? '')
    const fileName = path.split(/[\\/]/).pop() ?? path
    if (!/\.7z$/i.test(fileName)) throw new Error(`${fileName} is not a .7z file. Kryoto installs .7z archives, the files kryo.to and its mirrors serve.`)
    const slug = (a.slug as string | null) ?? (/^captain hardcore/i.test(fileName) ? 'captain-hardcore' : null)
    return { path, fileName, size: 2_400_000_000, slug, title: slug ? 'Captain Hardcore' : null, cover: null, nsfw: false, version: slug ? '1.4.2' : null, addon: null, sizeMatch: slug ? true : null, installed: false, reachable: true }
  },
  archive_install: (a) => {
    const id = `dl-file-${downloadList.length}`
    downloadList.unshift(dl({ id, slug: a.slug, fromFile: true, archivePath: a.path, status: 'verifying', received: 2_400_000_000, total: 2_400_000_000, extracted: 600_000_000, extractTotal: 2_400_000_000 }))
    previewBus.emit('downloads', clone(downloadList))
    return id
  },
  kdn_install: () => false,
  game_update: (a) => {
    const g = games.find((x) => x.id === a.id)
    const busy = downloadList.some((d) => d.status === 'downloading')
    if (g) downloadList.unshift(dl({ id: `dl-update-${g.id}`, slug: g.slug, url: `release:${g.slug}`, gameId: g.id, status: busy ? 'queued' : 'downloading', kdn: { manifestId: 'preview' }, received: 180_000_000, total: 640_000_000, extracted: 1_300_000_000, extractTotal: 4_100_000_000, queueOrder: downloadList.length + 1, meta: { ...dl({}).meta, title: g.title, cover: g.cover, hero: g.hero } }))
    previewBus.emit('downloads', clone(downloadList))
    return null
  },
  download_set_updates: () => null,
  download_take_mirror: (a) => {
    const d = downloadList.find((x) => x.id === a.id)
    if (d) Object.assign(d, { status: 'downloading', locked: null, error: null, mirror: { page: 'https://pixeldrain.com/u/preview', host: 'Pixeldrain' } })
    previewBus.emit('downloads', clone(downloadList))
    return null
  },
  download_resume: (a) => {
    const d = downloadList.find((x) => x.id === a.id)
    if (d) Object.assign(d, d.hashMismatch ? { status: 'downloading', hashMismatch: false, received: 0, error: null } : { status: 'downloading' })
    previewBus.emit('downloads', clone(downloadList))
    return null
  },
  // A KDN release's DLC and languages (src-tauri kdn.rs): Hollow Knight has some, as does a new install of it.
  kdn_row_parts: (a) => (downloadList.find((x) => x.id === a.id)?.slug === PARTS_GAME ? { parts: clone(previewParts), downloadSize: 3_900_000_000, installSize: 6_100_000_000 } : { parts: [], downloadSize: 0, installSize: 0 }),
  kdn_game_parts: (a) => (games.find((g) => g.id === a.gameId)?.slug === PARTS_GAME ? clone(previewParts) : []),
  download_pick_parts: (a) => {
    const d = downloadList.find((x) => x.id === a.id)
    if (d) Object.assign(d, { askParts: false, parts: a.parts, ...(d.askFolder ? {} : { status: 'downloading', speed: 36_000_000 }) })
    previewBus.emit('downloads', clone(downloadList))
    return null
  },
  kdn_set_parts: (a) => {
    const id = `dl-${downloadList.length}-parts`
    const picked = a.parts as string[]
    downloadList.unshift(dl({ id, slug: PARTS_GAME, url: `kdn:${PARTS_GAME}`, parts: picked, status: 'downloading', kdn: { manifestId: 'preview' }, received: 0, total: 700_000_000, extracted: 0, extractTotal: 900_000_000 }))
    previewBus.emit('downloads', clone(downloadList))
    setTimeout(() => {
      partsBefore = previewParts.filter((p) => p.ticked).map((p) => p.id)
      for (const p of previewParts) p.ticked = picked.includes(p.id)
      const g = games.find((x) => x.slug === PARTS_GAME)
      if (g) Object.assign(g, { kdnParts: picked })
      const i = downloadList.findIndex((x) => x.id === id)
      if (i >= 0) downloadList.splice(i, 1)
      previewBus.emit('downloads', clone(downloadList))
      previewBus.emit('library-changed', null)
    }, 6000)
    return id
  },
  game_update_backup: (a) => {
    const g = games.find((x) => x.slug === PARTS_GAME)
    return a.slug === PARTS_GAME && partsBefore && g ? { from_version: g.version, to_version: g.version, created_at: now(), files: 12, bytes: 200_000_000, dir: '', state: 'applied', parts: true } : null
  },
  game_update_undo: () => {
    for (const p of previewParts) p.ticked = partsBefore?.includes(p.id) ?? p.ticked
    const g = games.find((x) => x.slug === PARTS_GAME)
    if (g && partsBefore) Object.assign(g, { kdnParts: partsBefore })
    partsBefore = null
    previewBus.emit('library-changed', null)
    return null
  },
  download_pick_folder: (a) => {
    const d = downloadList.find((x) => x.id === a.id)
    if (a.alwaysDefault) settings.askInstallFolder = false
    if (d) Object.assign(d, { askFolder: false, libraryDir: a.folder === settings.libraryDir ? null : a.folder, status: 'downloading', speed: 36_000_000 })
    previewBus.emit('downloads', clone(downloadList))
    return null
  },
  download_cancel: (a) => {
    const d = downloadList.find((x) => x.id === a.id)
    if (d) Object.assign(d, { status: 'canceled', speed: 0, received: 0, askFolder: false })
    previewBus.emit('downloads', clone(downloadList))
    return null
  },
  download_remove: (a) => {
    const i = downloadList.findIndex((x) => x.id === a.id)
    if (i >= 0) downloadList.splice(i, 1)
    previewBus.emit('downloads', clone(downloadList))
    return null
  },
  // The preview never sleeps or shuts anything down: it only remembers the choice.
  downloads_when_done: (a) => {
    whenDone = { action: (a.action as WhenDone['action']) ?? null, at: null }
    previewBus.emit('downloads-when-done', whenDone)
    return whenDone
  },
  downloads_when_done_get: () => whenDone,
}

const PARTS_GAME = 'hollow-knight'
/** What was installed before the last change of parts, for the page's Undo. */
let partsBefore: string[] | null = null
const previewParts = [
  { id: 'lang:english', name: 'English', ticked: true, installSize: 1_100_000_000, downloadSize: 800_000_000 },
  { id: 'lang:german', name: 'German', ticked: false, installSize: 1_200_000_000, downloadSize: 900_000_000 },
  { id: 'lang:japanese', name: 'Japanese', ticked: false, installSize: 1_300_000_000, downloadSize: 950_000_000 },
  { id: 'dlc:1', name: 'Godmaster', ticked: true, installSize: 640_000_000, downloadSize: 410_000_000 },
  { id: 'dlc:2', name: 'The Grimm Troupe and the soundtrack that came with it, a long name', ticked: true, installSize: 320_000_000, downloadSize: 200_000_000 },
]

let whenDone: WhenDone = { action: null, at: null }

/**
 * Controllers: a DualSense SDL knows, and a SteelSeries pad it does not (as
 * Windows reports one: a placeholder name and no mapping), which the setup
 * is for. An Xbox pad was seen before.
 */
const previewPads = [
  {
    id: 0,
    guid: '030000004c050000e60c000011810000',
    name: 'DualSense',
    systemName: 'PS5 Controller',
    vendor: 0x054c,
    product: 0x0ce6,
    model: { family: 'playstation', name: 'DualSense', features: { touchpad: true, gyro: true, paddles: 0, misc: true, analogTriggers: true }, matched: 'ids' },
    mapped: true,
    custom: false,
    xinput: false,
    rumble: true,
    battery: 80,
    charging: false,
    buttons: 15,
    axes: 6,
    hats: 0,
  },
  {
    id: 1,
    guid: '03008231110100003414000000000000',
    name: 'SteelSeries controller',
    systemName: 'As: 6 knop: 16 gamepad met kapschakelaar',
    vendor: 0x0111,
    product: 0x1434,
    model: { family: 'xbox', name: 'SteelSeries controller', features: { touchpad: false, gyro: false, paddles: 0, misc: false, analogTriggers: true }, matched: 'maker' },
    mapped: false,
    custom: false,
    xinput: false,
    rumble: false,
    battery: null,
    charging: false,
    buttons: 16,
    axes: 6,
    hats: 1,
  },
]
/** Two Joy-Cons over Bluetooth (src-tauri joycons.rs): offered as one controller, and the pair once it is. */
const PREVIEW_JOYCON_KEY = '98:b6:e9:00:00:01+98:b6:e9:00:00:02'
const PREVIEW_JOYCON_REACH = 'Works in Kryoto, and in games through the virtual Xbox controller (it needs ViGEmBus). A game that reads Joy-Cons itself may still see two controllers.'
const joyConModel = (name: string) => ({ family: 'nintendo', name, features: { touchpad: false, gyro: true, paddles: 0, misc: true, analogTriggers: false }, matched: 'ids' })
const previewJoyConHalves = (keptApart: boolean) =>
  (['left', 'right'] as const).map((side, i) => ({
    id: 2 + i,
    guid: side === 'left' ? '050000007e0500000620000001006800' : '050000007e0500000720000001006800',
    name: side === 'left' ? 'Joy-Con (L)' : 'Joy-Con (R)',
    systemName: side === 'left' ? 'Nintendo Switch Joy-Con (L)' : 'Nintendo Switch Joy-Con (R)',
    vendor: 0x057e,
    product: side === 'left' ? 0x2006 : 0x2007,
    model: joyConModel(side === 'left' ? 'Joy-Con (L)' : 'Joy-Con (R)'),
    mapped: true,
    custom: false,
    xinput: false,
    rumble: true,
    battery: side === 'left' ? 55 : 100,
    charging: false,
    buttons: 20,
    axes: 4,
    hats: 0,
    side,
    pair: { key: PREVIEW_JOYCON_KEY, combined: false, canCombine: true, other: 3 - i, keptApart, reach: PREVIEW_JOYCON_REACH },
  }))
const previewJoyConPair = () => ({
  ...previewJoyConHalves(false)[0]!,
  guid: '030000007e0500000820000000006800',
  name: 'Nintendo Switch Joy-Con (L/R)',
  systemName: 'Nintendo Switch Joy-Con (L/R)',
  product: 0x2008,
  model: joyConModel('Joy-Con'),
  side: null,
  pair: { key: PREVIEW_JOYCON_KEY, combined: true, canCombine: true, other: null, keptApart: false, reach: PREVIEW_JOYCON_REACH },
})
previewPads.push(...(previewJoyConHalves(false) as unknown as (typeof previewPads)[number][]))
let previewPadConfig = {
  enabled: true,
  navigate: true,
  notify: false,
  games: true,
  haptics: true,
  virtualPad: true,
  pads: {
    '030000004c050000e60c000011810000': { name: 'DualSense', family: null, remap: {}, mapping: null, base: null, sdl: null },
    '03008231110100003414000000000000': { name: 'SteelSeries controller', family: null, remap: {}, mapping: null, base: null, sdl: null },
    '030000005e040000120b00000b050000': { name: 'Xbox Series X|S Controller', family: null, remap: { a: 'b', b: 'a' }, mapping: null, base: null, sdl: null },
  } as Record<string, Record<string, unknown>>,
}
const previewFixLookups = new Map<string, unknown>()
const previewRepairs = new Map<string, { source: unknown; online: unknown; report: { game: { title: string; slug: string }; source: string; version: string; warnings: string[] } }>()

// Pinned sites (lib/sites.ts): the list works; the pages themselves only open in the app.
let previewSites: Record<string, unknown> = { pinned: [], started: false, blockAds: true, chatProvider: 'kryoto', player: null, changedAt: 0 }
Object.assign(HANDLERS, {
  sites_get: () => clone(previewSites),
  sites_save: (a: Record<string, unknown>) => { previewSites = { ...(a.file as Record<string, unknown>), player: previewSites.player }; previewBus.emit('sites-changed', clone(previewSites)); return clone(previewSites) },
  site_states: () => [],
  site_show: () => null,
  site_close: () => null,
  player_state: () => ({ open: false, title: '', page: '', chatAvailable: false, chat: false, clickThrough: false, muted: false, volume: 1, paused: false, controls: true }),
  player_source: () => null,
})
Object.assign(HANDLERS, {
  pad_start: () => { previewBus.emit('pad-list', clone(previewPads)); return previewPads },
  pad_stop: () => null,
  pad_list: () => previewPads,
  pad_config_get: () => previewPadConfig,
  pad_config_set: (a: Record<string, unknown>) => (previewPadConfig = a.config as typeof previewPadConfig),
  pad_rumble: () => null,
  pad_haptic: () => null,
  pad_capture: (a: Record<string, unknown>) => {
    if (a.id != null) setTimeout(() => previewBus.emit('pad-raw-state', { id: a.id, axes: [0, 0, 0, 0, -1, -1], hats: [0] }), 30)
    return null
  },
  pad_mapping_set: (a: Record<string, unknown>) => {
    const guid = String(a.guid)
    const prefs = previewPadConfig.pads[guid] ?? {}
    const line = a.bindings ? `${guid},${String(a.name)},${Object.entries(a.bindings as Record<string, string>).map(([k, v]) => `${k}:${v}`).join(',')},` : null
    previewPadConfig = { ...previewPadConfig, pads: { ...previewPadConfig.pads, [guid]: { ...prefs, mapping: line } } }
    const pad = previewPads.find((p) => p.guid === guid)
    if (pad) {
      pad.mapped = !!line || pad.id === 0
      pad.custom = !!line
      previewBus.emit('pad-list', clone(previewPads))
    }
    return previewPadConfig
  },
  pad_virtual_driver: () => false,
  pad_joycons_set: (a: Record<string, unknown>) => {
    const one = a.one === true
    previewPadConfig = { ...previewPadConfig, joycons: { ...(previewPadConfig as { joycons?: Record<string, boolean> }).joycons, [String(a.key)]: one } } as typeof previewPadConfig
    previewPads.splice(2, previewPads.length - 2, ...((one ? [previewJoyConPair()] : previewJoyConHalves(true)) as unknown as (typeof previewPads)[number][]))
    setTimeout(() => previewBus.emit('pad-list', clone(previewPads)), 30)
    return previewPadConfig
  },
  // pad_games.rs: a game following the shared default, one layout to pick.
  pad_game_get: () => {
    const profile = { mode: 'keyboard', template: 'shooter', remap: {}, binds: { righttrigger: 'mouse1', a: 'space' }, leftStick: 'wasd', rightStick: 'mouse', sensitivity: 1600, deadzone: 0.15, invertY: false, pads: {} }
    return {
      profile,
      own: false,
      default: profile,
      antiCheat: null,
      outputProblem: null,
      runAsAdmin: false,
      templates: [{ id: 'shooter', label: 'First-person shooter', hint: 'Left stick walks, right stick aims, triggers aim and fire.' }],
      keys: [{ name: 'mouse1', label: 'Left click' }, { name: 'space', label: 'Space' }],
      layouts: { shooter: profile },
    }
  },
  pad_game_set: () => undefined,
  pad_game_default_set: () => undefined,
  // Two controllers on one game: an Xbox pad and a DualSense.
  pad_game_seen: () => ({
    summary: 'The game sees one keyboard and one mouse, not separate players: every controller presses the same keys and moves the same mouse. For a game where two people share a keyboard, give one controller its own keys.',
    pads: [
      { key: 'xbox', name: 'Xbox Series X|S Controller', sees: 'Presses the keys below.', player: null, removed: false, canRemove: true, own: false, canOwn: true },
      { key: 'sense', name: 'DualSense', sees: 'Presses the keys below.', player: null, removed: false, canRemove: true, own: false, canOwn: true },
    ],
  }),
  pad_game_configured: () => ['celeste'],
  // vr.rs: a PC with SteamVR and Quest Link, SteamVR not running yet.
  vr_status: () => ({
    runtimes: [
      { id: 'steamvr', name: 'SteamVR', manifest: 'C:\\Program Files (x86)\\Steam\\steamapps\\common\\SteamVR\\steamxr_win64.json', starter: 'C:\\Program Files (x86)\\Steam\\steamapps\\common\\SteamVR\\bin\\win64\\vrstartup.exe', active: true },
      { id: 'meta', name: 'Meta Quest Link', manifest: 'C:\\Program Files\\Meta Horizon\\Support\\oculus-runtime\\oculus_openxr_64.json', starter: null, active: false },
    ],
    steamvrInstalled: true,
    steamvrRunning: false,
    experimental: false,
  }),
  game_launch_vr: () => undefined,
  // defender.rs: Defender on, exclusions hidden without administrator; adding asks UAC, here declined.
  defender_status: () => ({ supported: true, realtime: true, passive: false, others: [], excluded: null, remembered: [], folders: ['C:\\Kryoto Games', 'D:\\Games'], drives: ['D:\\'] }),
  defender_script: (a: { kind?: string }) => `$ErrorActionPreference = 'Stop'\n$out = '%TEMP%\\kryoto-defender.json'\ntry {\n    Add-MpPreference -ExclusionPath @(${(a.kind === 'drives' ? ['D:\\'] : ['C:\\Kryoto Games', 'D:\\Games']).map((p) => `'${p}'`).join(', ')})\n    ...\n}`,
  defender_exclude: () => ({ ok: false, reason: 'declined', message: 'The administrator prompt was declined.', excluded: null }),
  // library.rs: the first game is offered the hours its folder remembers, once.
  // Bridge (src-tauri bridge/): a small library with one of each kind of row.
  discord_games_status: () => ({
    on: true,
    open: true,
    games: games.map((g, i) => ({ id: g.id, title: g.title, why: g.nsfw ? 'adult' : i === 2 ? 'game' : null, playing: false, now: false, set: i === 2 })),
  }),
  discord_game_set: () => null,
  discord_presence_status: () => ({
    connected: true,
    preview: {
      details: 'Hollow Knight',
      state: '45 hours played',
      assets: { large_image: games.find((g) => g.title === 'Hollow Knight')?.cover ?? null },
      timestamps: { start: Math.floor(Date.now() / 1000) },
      buttons: [{ label: 'Get Kryoto Desktop', url: 'https://kryo.to/desktop' }, { label: 'Open in Kryoto', url: 'https://kryo.to/game/hollow-knight' }],
    },
  }),
  // Screenshots (src-tauri screenshots/): eight of the first game's, one of an uninstalled game's.
  screenshots_list: (a: Record<string, unknown>) => previewShots.games.find((g) => g.id === a.id) ?? { folder: `C:\\Users\\you\\Kryoto Games\\Screenshots\\${games.find((g) => g.id === a.id)?.title ?? 'Game'}`, shots: [] },
  screenshots_all: () => ({ root: 'C:\\Users\\you\\Kryoto Games\\Screenshots', key: 'F12', supported: true, games: previewShots.games.filter((g) => g.shots.length) }),
  screenshot_delete: (a: Record<string, unknown>) => {
    for (const g of previewShots.games) g.shots = g.shots.filter((s) => s.token !== a.token)
    return null
  },
  // On the account (src-tauri screenshots/cloud.rs): three of this PC's, two from another PC, one on the profile.
  cloud_shots: () => {
    const mine = (previewShots.games[0]?.shots ?? []).slice(0, 3).map((s, i) => ({ id: `p${i}`, token: `cloud:p${i}`, title: previewShots.games[0]!.title, slug: null, taken: s.taken, bytes: s.bytes, width: 1920, height: 1080, machine: 'This PC', onProfile: i === 0, nsfw: false, local: s.token }))
    const now = Math.floor(Date.now() / 1000)
    const other = [0, 1].map((i) => ({ id: `o${i}`, token: `cloud:o${i}`, title: 'Celeste', slug: 'celeste', taken: now - (i + 2) * 86_400, bytes: 1_800_000, width: 1920, height: 1080, machine: 'LAPTOP', onProfile: false, nsfw: false, local: null }))
    const shots = [...mine, ...other].filter((s) => !previewCloudGone.has(s.id))
    return { on: true, signedIn: true, perk: true, allowance: { totalBytes: 5 * 1024 ** 3, maxShotBytes: 25 * 1024 ** 2 }, usage: { bytes: shots.reduce((n, s) => n + s.bytes, 0), shots: shots.length }, manageUrl: 'https://kryo.to/settings/screenshots', shots }
  },
  cloud_shot_delete: (a: Record<string, unknown>) => {
    previewCloudGone.add(String(a.token).replace(/^cloud:/, ''))
    return null
  },
  cloud_shot_open: () => null,
  screenshot_open: () => null,
  screenshot_reveal: () => null,
  screenshots_forget_game: (a: Record<string, unknown>) => {
    const g = previewShots.games.find((x) => x.id === a.id)
    const n = g?.shots.length ?? 0
    if (g) g.shots = []
    return n
  },
  screenshots_set_dir: () => 3,
  bridge_launchers: () => [
    { id: 'hydra', name: 'Hydra', dir: 'C:\\Users\\you\\AppData\\Roaming\\hydralauncher\\hydra-db', running: false, keeps: false, openOk: false, exports: false },
    { id: 'steam', name: 'Steam', dir: 'C:\\Program Files (x86)\\Steam', running: false, keeps: true, openOk: true, exports: true },
    { id: 'epic', name: 'Epic Games', dir: 'C:\\ProgramData\\Epic\\EpicGamesLauncher\\Data\\Manifests', running: true, keeps: false, openOk: true, exports: false },
    { id: 'gog', name: 'GOG', dir: 'C:\\GOG Games', running: false, keeps: false, openOk: true, exports: false },
    { id: 'playnite', name: 'Playnite', dir: null, running: false, keeps: false, openOk: false, exports: false },
  ],
  bridge_detect: (a: Record<string, unknown>) => ({ id: a.launcherId, name: String(a.launcherId), dir: a.dir, running: false, keeps: a.launcherId === 'steam', openOk: a.launcherId === 'steam', exports: a.launcherId === 'steam' }),
  bridge_export_list: () => ({
    users: [{ id: '1', name: 'you' }],
    games: games.slice(0, 3).map((g) => ({ id: g.id, title: g.title, cover: g.cover ?? null, nsfw: !!g.nsfw, sent: false })),
    note: null,
    undoable: 0,
  }),
  bridge_export: (a: Record<string, unknown>) => ({ added: (a.ids as string[]).length, updated: 0, pictures: (a.ids as string[]).length * 3, backup: 'C:\\Users\\you\\AppData\\Roaming\\to.kryo.desktop\\bridge-backups\\shortcuts-1.vdf' }),
  bridge_export_undo: () => 2,
  bridge_scan: () => ({
    dir: 'C:\\Users\\you\\AppData\\Roaming\\hydralauncher\\hydra-db',
    running: false,
    catalog: true,
    rows: [
      { key: 'steam:1145360', title: 'Hades', playtimeSeconds: 45_000, lastPlayed: Math.floor(Date.now() / 1000) - 86_400, executable: 'D:\\Games\\Hades\\x64\\Hades.exe', cover: null, kind: 'matched', options: [{ slug: 'hades', title: 'Hades', developer: 'Supergiant Games', year: 2020, nsfw: false }], how: 'steamAppid', joins: null, remembered: false },
      { key: 'custom:1', title: 'Hollow Knight: Godmaster', playtimeSeconds: 1_800, lastPlayed: null, executable: 'D:\\HK\\hollow_knight.exe', cover: null, kind: 'ask', options: [{ slug: 'hollow-knight', title: 'Hollow Knight', developer: 'Team Cherry', year: 2017, nsfw: false }], how: null, joins: null, remembered: false },
      { key: 'custom:2', title: 'Lantern Rite Test', playtimeSeconds: 5_400, lastPlayed: Math.floor(Date.now() / 1000) - 3_600, executable: 'D:\\Games\\Lantern Rite\\LanternRite.exe', cover: null, kind: 'own', options: [], how: null, joins: null, remembered: false },
      { key: 'steam:504230', title: 'Celeste', playtimeSeconds: 900, lastPlayed: null, executable: null, cover: null, kind: 'missing', why: 'Not installed on this PC', options: [], how: null, joins: null, remembered: false },
      { key: 'web:1', title: 'Web Game', playtimeSeconds: 0, lastPlayed: null, executable: null, cover: null, kind: 'skipped', why: 'Its Play opens a link, not a program.', options: [], how: null, joins: null, remembered: false },
    ],
  }),
  bridge_import: (a: Record<string, unknown>) => ({
    linked: 1,
    own: (a.decisions as { slug: string | null }[]).filter((d) => !d.slug).length,
    joined: 0,
    seconds: 52_200,
    saves: false,
    updated: 0,
    skipped: [
      { title: 'Celeste', why: 'Not installed on this PC' },
      { title: 'Web Game', why: 'Its Play opens a link, not a program.' },
    ],
  }),
  library_merge_offers: () => [],
  store_report_carry: () => null,
  playtime_offer: (a: Record<string, unknown>) => (!SHOTS && a.id === games[0]?.id && !games[0]?.playtimePrompt ? { seconds: 45_900, source: 'folder' } : null),
  playtime_answer: (a: Record<string, unknown>) => {
    const g = games.find((x) => x.id === a.id)
    if (!g) throw new Error('That game is no longer in the library.')
    if (a.answer === 'yes') { g.playtimeSeconds = Math.max(Number(g.playtimeSeconds) || 0, Number(a.seconds)); g.playtimePrompt = 'restored' }
    if (a.answer === 'no') g.playtimePrompt = 'never'
    return clone(g)
  },
  // The resolvers' table (src-tauri/src/resolvers/mod.rs), for a game's Builds.
  mirror_hosts: (a: Record<string, unknown>) =>
    (a.urls as string[]).map((u) => {
      const host = (() => { try { return new URL(u).hostname.replace(/^www[.]/, '') } catch { return '' } })()
      const page: Record<string, string> = { 'vikingfile.com': 'VikingFile', 'mocha.my': 'Mocha', 'fileditch.com': 'FileDitch', '1fichier.com': '1fichier' }
      const api: Record<string, string> = { 'pixeldrain.com': 'Pixeldrain', 'gofile.io': 'Gofile', 'buzzheavier.com': 'Buzzheavier', 'mediafire.com': 'MediaFire' }
      if (page[host]) return { host: page[host], kind: 'page' }
      if (api[host]) return { host: api[host], kind: 'api' }
      // filez.stream: a file link with its key is fetched and decrypted by the app.
      if (host === 'filez.stream' && /#[A-Za-z0-9_-]{43}$/.test(u)) return { host: 'filez.stream', kind: 'api' }
      return null
    }),
  // Every host `known_hosts` names, as a Windows build lists them (VikingFile
  // is on Windows only), for the download order in Settings > Downloads.
  download_hosts: () => [
    'filez.stream', 'Pixeldrain', 'Gofile', 'Buzzheavier', 'MediaFire', 'FuckingFast', 'Mocha', 'catbox',
    'VikingFile', 'FileDitch', '1fichier', 'AkiraBox', 'Qiwi', 'DataNodes', 'KrakenFiles', 'Send.cm',
  ],
  // A mirror download: its page is solved in the background, then it comes down like ours.
  download_mirror: (a: Record<string, unknown>) => {
    const id = `dl-${Date.now()}`
    const item = dl({
      id,
      slug: a.slug,
      url: a.url,
      fileName: `${String(a.title ?? a.slug)} - Kryoto.7z`,
      status: 'resolving',
      received: 0,
      total: 600_000_000,
      speed: 0,
      addedAt: now(),
      mirror: { page: a.url, host: String(a.url).includes('vikingfile') ? 'VikingFile' : 'Mirror' },
      meta: (() => {
        const g = games.find((x) => x.slug === a.slug) as Record<string, unknown> | undefined
        return { ...dl({}).meta, title: String(a.title ?? a.slug), cover: g?.cover ?? null, hero: g?.hero ?? null }
      })(),
    })
    // Two library folders and a game not installed yet: it asks where first (download_pick_folder).
    if (settings.askInstallFolder && (settings.libraryFolders as string[]).length && !games.some((g) => g.slug === a.slug)) {
      Object.assign(item, { status: 'queued', askFolder: true })
      downloadList.unshift(item)
      previewBus.emit('downloads', downloadList.map((x) => ({ ...x })))
      return null
    }
    // A KDN release with DLC and languages: it asks which (download_pick_parts).
    if (a.slug === PARTS_GAME && !games.some((g) => g.slug === a.slug)) {
      Object.assign(item, { status: 'queued', askParts: true })
      downloadList.unshift(item)
      previewBus.emit('downloads', downloadList.map((x) => ({ ...x })))
      return null
    }
    downloadList.unshift(item)
    previewBus.emit('downloads', downloadList.map((x) => ({ ...x })))
    setTimeout(() => {
      item.status = 'downloading'
      item.speed = 36_000_000
      previewBus.emit('downloads', downloadList.map((x) => ({ ...x })))
    }, 1800)
    return null
  },
  // Achievements and Repair use the same flow as the native app, with sample saves.
  game_achievements: (a: Record<string, unknown>) => {
    const g = games.find((g) => g.id === a.id) as Record<string, unknown> | undefined
    if (!g) throw new Error('That game is no longer in the library.')
    // The sample's two DRM-free releases: Captain Hardcore ships Valve's own
    // Steam dll (one button turns achievements on), Hollow Knight no Steam API.
    if (/\(DRM-free\)/i.test(String(g.source ?? ''))) {
      const fixable = g.title !== 'Hollow Knight'
      return { appid: null, total: 0, unlocked: 0, list: [], tracking: fixable ? 'fixable' : 'absent', emulator: null, available: fixable ? 2 : 0 }
    }
    const unsupported = !!g.online || /kryoto[ _-]*online|kryotoo\b/i.test(String(g.source ?? ''))
    const list = unsupported ? [] : [
      { name: 'PREVIEW_FIRST', displayName: 'First steps', description: 'Complete the first chapter.', hidden: false, icon: null, iconGray: null, percent: 75, unlocked: true, unlockedAt: now() - 86400 },
      { name: 'PREVIEW_SECRET', displayName: 'A hidden discovery', description: 'Find a secret.', hidden: true, icon: null, iconGray: null, percent: 12, unlocked: false, unlockedAt: null },
    ]
    return { appid: null, total: list.length, unlocked: list.filter((a) => a.unlocked).length, list, tracking: unsupported ? 'unsupported' : 'supported', emulator: unsupported ? 'Kryoto Online' : 'gbe_fork / Goldberg', available: list.length }
  },
  achievements_turn_on: (a: Record<string, unknown>) => {
    HANDLERS.repair_apply!({ gameId: a.id, source: 'gbe_fork' })
    return null
  },
  repair_sources: () => [
    { id: 'gbe_fork', label: 'gbe_fork', online: false },
    { id: 'online', label: 'Kryoto Online', online: true },
    { id: 'rune', label: 'RUNE', online: false },
    { id: 'rune_steak', label: 'RUNE (Steakclient)', online: false },
    { id: 'rune_steamclient', label: 'RUNE (Steamclient)', online: false },
  ],
  repair_state: (a: Record<string, unknown>) => {
    const saved = previewRepairs.get(String(a.gameId))
    return { undo_available: !!saved, interrupted: false, report: saved?.report ?? null }
  },
  repair_apply: (a: Record<string, unknown>) => {
    const id = String(a.gameId)
    const g = games.find((g) => g.id === id) as Record<string, unknown> | undefined
    if (!g) throw new Error('That game is no longer in the library.')
    if (running.has(id)) throw new Error('Close the game before changing its emulator.')
    if (previewRepairs.has(id)) throw new Error('A previous repair has a backup here. Undo it before applying another source.')
    const label = ({ gbe_fork: 'gbe_fork', online: 'Kryoto Online', rune: 'RUNE', rune_steak: 'RUNE (Steakclient)', rune_steamclient: 'RUNE (Steamclient)' } as Record<string, string>)[String(a.source)]
    if (!label) throw new Error('Choose a repair source.')
    const report = { game: { title: String(g.title), slug: String(g.slug) }, source: label, version: 'preview', warnings: [] }
    previewRepairs.set(id, { source: g.source, online: g.online, report })
    g.source = `Steam + ${label}`
    g.online = a.source === 'online' ? { version: 'preview' } : null
    previewBus.emit('repair-progress', { gameId: id, text: 'Previous emulator files backed up. New emulator installed.', percent: 100 })
    previewBus.emit('library-changed', null)
    return report
  },
  game_emulators: (a: Record<string, unknown>) => {
    const id = String(a.gameId)
    const g = games.find((g) => g.id === id) as Record<string, unknown> | undefined
    if (!g) throw new Error('That game is no longer in the library.')
    const saved = previewRepairs.get(id)
    const switched = saved?.report.source ?? null
    const purpose: Record<string, string> = {
      gbe_fork: 'Plays offline, with achievements. Right for almost every game.',
      online: 'Plays online with friends through Kryoto Online. Steam has to be running.',
      rune: 'Plays offline, with achievements. Try it when gbe_fork does not start the game.',
    }
    const blocked = g.slug ? null : 'Link this game to its kryo.to page first, in the kryo.to tab.'
    const sources = HANDLERS.repair_sources!({}) as { id: string; label: string; online: boolean }[]
    return {
      current: switched ?? (String(g.source ?? '').replace(/^Steam \+ /, '') || 'gbe_fork / Goldberg'),
      switched,
      original: saved ? (saved.source as string | null) ?? null : null,
      choices: blocked ? [] : sources.filter((s) => s.label !== switched).map((s) => ({ ...s, purpose: purpose[s.id] ?? 'Another RUNE setup, for a game the first one does not start.' })),
      undo: !!saved,
      interrupted: false,
      blocked,
      release: null,
      releaseOff: false,
      keptOwn: [],
    }
  },
  repair_switch: (a: Record<string, unknown>) => {
    const id = String(a.gameId)
    if (previewRepairs.has(id)) HANDLERS.repair_undo!({ gameId: id })
    return HANDLERS.repair_apply!({ gameId: id, source: a.source })
  },
  // Properties > Emulator & fixes > Online fix (src-tauri online_fix.rs): online-fix.me has one for every game here.
  online_fix_state: (a: Record<string, unknown>) => {
    const id = String(a.gameId)
    const g = games.find((g) => g.id === id) as Record<string, unknown> | undefined
    if (!g) throw new Error('That game is no longer in the library.')
    const applied = previewRepairs.get(id)?.report.source === 'Online-Fix (generic)'
    const carried = !applied && /online-?fix|ofme/i.test(String(g.source ?? ''))
    return { blocked: g.slug ? null : 'Link this game to its kryo.to page first, in the kryo.to tab.', carried, applied, sevenZip: true, installed: (g.version as string | null) ?? null, lookup: previewFixLookups.get(id) ?? null }
  },
  online_fix_lookup: (a: Record<string, unknown>) => {
    const id = String(a.gameId)
    previewFixLookups.set(id, { status: 'found', page: 'https://online-fix.me/', file: 'Game_Fix_Repair_Steam_Generic.rar', size: '11M', madeFor: '1.0.11', newerNeeded: false, detail: null })
    return HANDLERS.online_fix_state!({ gameId: id })
  },
  online_fix_get: (a: Record<string, unknown>) => {
    const id = String(a.gameId)
    const g = games.find((g) => g.id === id) as Record<string, unknown> | undefined
    if (!g) throw new Error('That game is no longer in the library.')
    if (previewRepairs.has(id)) HANDLERS.repair_undo!({ gameId: id })
    previewRepairs.set(id, { source: g.source, online: g.online, report: { game: { title: String(g.title), slug: String(g.slug) }, source: 'Online-Fix (generic)', version: 'preview', warnings: [] } })
    g.source = 'Steam + Online-Fix (generic)'
    g.online = null
    previewBus.emit('library-changed', null)
    return HANDLERS.online_fix_state!({ gameId: id })
  },
  online_fix_from_file: (a: Record<string, unknown>) => HANDLERS.online_fix_get!({ gameId: a.gameId }),
  online_fix_open_page: () => undefined,
  repair_undo: (a: Record<string, unknown>) => {
    const id = String(a.gameId)
    const g = games.find((g) => g.id === id) as Record<string, unknown> | undefined
    const saved = previewRepairs.get(id)
    if (!g || !saved) throw new Error('No repair backup is available.')
    if (running.has(id)) throw new Error('Close the game before Undo.')
    g.source = saved.source
    g.online = saved.online
    previewRepairs.delete(id)
    previewBus.emit('library-changed', null)
    return null
  },
})

/** The browser preview's screenshots, by game. */
/** Pictures taken off the account in the preview (`cloud_shot_delete`). */
const previewCloudGone = new Set<string>()

const previewShots = (() => {
  const day = 86_400
  const now = Math.floor(Date.now() / 1000)
  const shot = (title: string, ago: number, n: number) => {
    const d = new Date((now - ago) * 1000)
    const name = `${title} ${d.toISOString().slice(0, 10)} ${String(d.getHours()).padStart(2, '0')}-${String(d.getMinutes()).padStart(2, '0')}-${String(n).padStart(2, '0')}.png`
    return { name, token: btoa(`${title}/${name}`).replace(/=+$/, ''), taken: now - ago, bytes: 2_400_000 + n * 91_000 }
  }
  const first = games[0] ? { id: String(games[0].id), title: String(games[0].title) } : null
  return {
    games: [
      ...(first ? [{ id: first.id as string | null, title: first.title, folder: `C:\\Users\\you\\Kryoto Games\\Screenshots\\${first.title}`, shots: Array.from({ length: 8 }, (_, i) => shot(first.title, i * day + 600, i)) }] : []),
      { id: null as string | null, title: 'An old game', folder: 'C:\\Users\\you\\Kryoto Games\\Screenshots\\An old game', shots: [shot('An old game', 40 * day, 1)] },
    ],
  }
})()

export function previewCall<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const handler = HANDLERS[command]
  if (!handler) return Promise.reject(new Error(`${command} needs the desktop app.`))
  return new Promise((resolve, reject) =>
    setTimeout(() => {
      try {
        resolve(handler(args) as T)
      } catch (e) {
        reject(e)
      }
    }, 60),
  )
}
