import type { SettingsSection } from '@/settings/SettingsPage'
import { isWindowsHost } from '@/lib/library'

/**
 * Every setting in Kryoto Desktop, by the words that name it.
 *
 * The row search (shell/RowSearch.tsx) searches this list, so "speed limit",
 * "desktop pet" or "start with windows" finds the setting itself, opens
 * Settings on its page and lights the row it lives in. `label` is the `Section`
 * title as it is drawn (ui/index.tsx), so `anchorOf(label)` is its address; a
 * `Section` drawn with its own `anchor` says so here too. The checks that sit
 * outside a `Section` are given ids of their own in SettingsPage.tsx and listed
 * with them. Keep this in step: a setting not here cannot be found.
 */
export type SettingEntry = {
  /** The page it is drawn on. */
  section: SettingsSection
  /** Its address inside that page; the title's own words when not given. */
  anchor?: string
  /** The title exactly as Settings draws it (or the check's own words). */
  label: string
  /** Other words people search for it. */
  keywords?: string
}

const windows = isWindowsHost()

export const SETTING_INDEX: SettingEntry[] = [
  // ── kryo.to's own settings (shown in the Store's pane) ────────────────
  { section: 'profile', label: 'Profile', keywords: 'account name username avatar picture display handle bio' },
  { section: 'appearance', label: 'Appearance', keywords: 'theme colour color palette dark light website look' },
  { section: 'notifications', label: 'Notifications', keywords: 'alerts email push inbox activity' },
  { section: 'security', anchor: 'password', label: 'Security', keywords: 'password login sessions two factor 2fa devices sign out' },
  { section: 'support', anchor: 'donations', label: 'Kryos and perks', keywords: 'donate donation supporter tips kryos' },

  // ── General ───────────────────────────────────────────────────────────
  { section: 'general', label: 'Open on', keywords: 'start page startup launch at start library store' },
  {
    section: 'general',
    label: 'Starting and closing',
    keywords: 'startup autostart login sign in boot start with windows start with my computer close window tray background minimize to tray run in background',
  },
  { section: 'general', label: 'Built-in browser', keywords: 'ads ad blocker adblock filter other sites' },
  { section: 'general', anchor: 'chat-provider', label: 'Chat provider', keywords: 'fluxer chat messages friends calls voice provider' },
  { section: 'general', anchor: 'pinned-sites', label: 'Pinned sites', keywords: 'youtube twitch ads ad blocker mini player picture in picture pinned sites websites' },
  { section: 'general', label: 'Play time and activity', keywords: 'playtime privacy telemetry share statistics stats online idle' },
  { section: 'general', anchor: 'same-game', label: 'Show me to others playing the same game', keywords: 'playing now played find players looking to play privacy visible who sees' },
  { section: 'general', label: 'Setup', keywords: 'first run welcome onboarding wizard extras windows security proton where games go' },

  // ── Display & sound ───────────────────────────────────────────────────
  { section: 'display', label: 'Desktop theme', keywords: 'theme colour color dark light system palette corners font' },
  { section: 'display', anchor: 'text-size', label: 'Text size', keywords: 'zoom font size bigger smaller scale readability' },
  { section: 'display', anchor: 'language', label: 'Language', keywords: 'language translate translation spanish polish locale kryoto language' },
  ...(windows ? [] : [{ section: 'display' as const, label: 'Graphics', keywords: 'renderer dma-buf compatible black window flicker blank safe graphics' }]),
  ...(windows
    ? []
    : [
        {
          section: 'display' as const,
          anchor: 'graphics',
          label: 'Still backgrounds',
          keywords: 'still backgrounds animations welcome wall store moving reduce motion cpu software',
        },
      ]),
  { section: 'display', anchor: 'screensaver', label: 'Screensaver', keywords: 'screensaver idle away clock big picture tv burn in left alone' },
  { section: 'display', label: 'Desktop pet', keywords: 'pet mascot companion overlay size right click hide' },
  { section: 'display', label: 'Sounds', keywords: 'audio sound effects notification mute' },
  { section: 'display', label: 'Volume', keywords: 'volume loud quiet audio level' },
  { section: 'display', label: 'Your own sounds', keywords: 'custom sounds upload own audio files' },

  // ── Downloads ─────────────────────────────────────────────────────────
  { section: 'downloads', label: 'Updates', keywords: 'game updates automatic ask me auto update backups rollback undo' },
  { section: 'downloads', label: 'Installing', keywords: 'ask where to install folder each time destination prompt' },
  { section: 'downloads', anchor: 'auto-shortcut', label: 'Shortcut when a game is installed', keywords: 'shortcut desktop icon start menu launcher entry' },
  { section: 'downloads', anchor: 'install-ready', label: 'Tell me when a game is ready to play', keywords: 'notification notify ready finished download' },
  { section: 'downloads', anchor: 'speed-limit', label: 'Speed limit', keywords: 'bandwidth throttle limit slow mb/s network' },
  { section: 'downloads', anchor: 'speed-shown-in', label: 'Speed shown in', keywords: 'mbps bits bytes units speed display' },
  { section: 'downloads', anchor: 'connections', label: 'Connections', keywords: 'download connections threads parallel speed' },
  { section: 'downloads', anchor: 'download-hours', label: 'Download hours', keywords: 'schedule time night when download only between' },
  { section: 'downloads', anchor: 'while-playing', label: 'While a game runs', keywords: 'playing pause slow down downloads game running lag ping' },
  {
    section: 'downloads',
    anchor: 'download-order',
    label: 'Download order',
    keywords: 'mirrors hosts rank ranking priority order sources kryoto copy first last',
  },
  { section: 'downloads', anchor: 'unpacking', label: 'Archives', keywords: 'unpacking extract hatchzip archive in place save space disk' },
  { section: 'downloads', anchor: 'download-folder', label: 'Where archives download', keywords: 'download folder downloads archives location drive temp' },
  { section: 'downloads', anchor: 'delete-archives', label: 'Delete archives after installing', keywords: 'archive zip delete space clean up' },
  { section: 'downloads', label: 'Debrid', keywords: 'real-debrid torbox premium links hosts unlock fast' },

  // ── Storage ───────────────────────────────────────────────────────────
  { section: 'storage', anchor: 'library-folders', label: 'Library folders', keywords: 'storage disk drives space install location default folder add folder' },
  { section: 'storage', anchor: 'find-games', label: 'Bring games in', keywords: 'import steam playnite lutris hydra bridge find lost games' },
  ...(windows ? [{ section: 'storage' as const, anchor: 'defender', label: 'Windows Security', keywords: 'defender antivirus exclusion false positive blocked' }] : []),
  { section: 'storage', anchor: 'leftover-prefixes', label: 'Leftover Wine prefixes', keywords: 'wine prefix leftovers delete clean disk space uninstalled' },

  // ── Cloud ─────────────────────────────────────────────────────────────
  { section: 'cloud', label: 'Where your saves are kept', keywords: 'saves save location sync cloud pc server' },
  { section: 'cloud', label: 'Where your achievements are kept', keywords: 'achievements trophies unlocked restore' },
  { section: 'cloud', label: 'Save versions', keywords: 'save versions history restore rollback backup' },
  { section: 'cloud', label: 'Newer saves from another PC', keywords: 'newer saves conflict another pc device sync' },
  { section: 'cloud', label: 'Finding saves', keywords: 'find saves scan detect upload search' },
  { section: 'cloud', label: 'Backups kept on this PC', keywords: 'backups copies versions kept local' },
  { section: 'cloud', label: 'Games', keywords: 'cloud games managed supported list' },
  { section: 'cloud', anchor: 'patchbay', label: 'Patchbay', keywords: 'patchbay own server self hosted custom cloud sync backend' },

  // ── Devices ───────────────────────────────────────────────────────────
  { section: 'devices', anchor: 'phone', label: 'Phone', keywords: 'phone mobile remote play stream to phone' },
  { section: 'devices', label: 'Kryoto Mobile', keywords: 'android app mobile download phone' },
  { section: 'devices', label: 'Remote, away from home', keywords: 'remote away from home internet outside network account' },
  { section: 'devices', label: 'On this network', keywords: 'lan local network pair pairing code same wifi' },
  { section: 'devices', label: 'Phones', keywords: 'paired phones devices revoke remove phone list' },
  { section: 'devices', anchor: 'controller', label: 'Controller', keywords: 'controller gamepad pad joypad' },
  { section: 'devices', label: 'Layout', keywords: 'layout buttons printed xbox playstation nintendo switch' },
  { section: 'devices', label: 'Buttons', keywords: 'remap remapping mapping bindings buttons assignments' },
  { section: 'devices', label: 'In games', keywords: 'virtual controller xinput rumble in game controls' },
  { section: 'devices', label: 'Using a controller', keywords: 'guide shortcuts how to use controller navigation' },
  { section: 'devices', label: 'Big Picture', keywords: 'big picture tv couch fullscreen controller mode' },

  // ── Chat & calls ──────────────────────────────────────────────────────
  { section: 'chat', label: 'Messages', keywords: 'read receipts typing indicators gifs chat messaging' },
  { section: 'chat', label: 'Notifications show', keywords: 'notification content preview privacy who it is from name message' },
  { section: 'chat', label: 'Your messages', keywords: 'export history backup encrypted messages save copy' },
  { section: 'chat', label: 'Calls', keywords: 'voice call microphone mic speaker audio device test' },

  // ── Running games ─────────────────────────────────────────────────────
  ...(windows
    ? ([
        { section: 'runtimes', label: 'Game runtimes', keywords: 'runtimes vcredist directx dll missing components' },
        { section: 'runtimes', label: 'On this PC', keywords: 'installed runtimes components microsoft' },
        { section: 'runtimes', label: 'Install', keywords: 'install runtimes download repair' },
        { section: 'runtimes', label: 'At startup', keywords: 'startup install automatically check runtimes' },
        { section: 'runtimes', label: 'Downloaded installers', keywords: 'cache installers clean downloads space' },
        { section: 'runtimes', anchor: 'vr', label: 'VR', keywords: 'vr headset openxr steamvr virtual reality' },
      ] as SettingEntry[])
    : ([
        { section: 'compat', label: 'Run Windows games with', keywords: 'proton wine compatibility default tool prefix dll' },
        { section: 'compat', label: 'While playing', keywords: 'wine gamemode mangohud gamescope options' },
        { section: 'compat', label: 'Proton', keywords: 'proton versions download steam play linux' },
        { section: 'compat', anchor: 'vr', label: 'VR', keywords: 'vr headset openxr steamvr virtual reality' },
      ] as SettingEntry[])),

  { section: windows ? 'runtimes' : 'compat', label: 'While a game runs', keywords: 'minimize game background hide window' },
  { section: windows ? 'runtimes' : 'compat', label: 'Kryoto Overlay', keywords: 'companion panel overlay volume in-game chat friends over game always on top hotkey ctrl shift tab borderless' },
  { section: windows ? 'runtimes' : 'compat', anchor: 'screenshots', label: 'Screenshots', keywords: 'screenshot capture key f12 folder picture' },
  { section: windows ? 'runtimes' : 'compat', label: 'In-game name', keywords: 'player name nickname custom username gbe rune in games' },
  { section: windows ? 'runtimes' : 'compat', label: 'Game language', keywords: 'language localization locale dub subtitles audio' },
  { section: windows ? 'runtimes' : 'compat', label: 'Discord', keywords: 'rich presence activity status show what i play' },

  // ── Troubleshooting ───────────────────────────────────────────────────
  { section: 'logs', label: 'Error reports', keywords: 'crash errors telemetry diagnostics reports send logs' },
  { section: 'logs', label: 'Log', keywords: 'log logs debug view open folder' },
  { section: 'logs', label: 'Kryo.to endpoint', keywords: 'endpoint server origin localhost developer api testing' },
]

/** The rail's own name for a page, shown beside a finding. */
export const SETTING_PAGE: Partial<Record<SettingsSection, string>> = {
  profile: 'kryo.to',
  appearance: 'kryo.to',
  notifications: 'kryo.to',
  security: 'kryo.to',
  support: 'kryo.to',
  general: 'General',
  display: 'Display & sound',
  downloads: 'Downloads',
  storage: 'Storage',
  cloud: 'Cloud',
  devices: 'Devices',
  chat: 'Chat & calls',
  runtimes: 'Running games',
  compat: 'Running games',
  logs: 'Troubleshooting',
}
