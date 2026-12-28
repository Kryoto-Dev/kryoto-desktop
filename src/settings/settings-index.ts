import type { SettingsSection } from '@/settings/SettingsPage'
import { isWindowsHost } from '@/lib/library'
import type { Translator } from '@/i18n/core'

/**
 * Every setting in Kryoto Desktop, by the words that name it.
 *
 * The row search (shell/RowSearch.tsx) searches this list, so "speed limit",
 * "desktop pet" or "start with windows" finds the setting itself, opens
 * Settings on its page and lights the row it lives in. `label` is the `Section`
 * title as it is drawn (ui/index.tsx), so `anchorOf(label)` is its address; a
 * `Section` drawn with its own `anchor` says so here too. The checks that sit
 * outside a `Section` are given ids of their own in SettingsPage.tsx and listed
 * with them. Keep this in step: a setting not here cannot be found, and `key`'s
 * English has to be `label` (settings-index.test.ts).
 */
export type SettingEntry = {
  /** The page it is drawn on. */
  section: SettingsSection
  /** Its address inside that page; the title's own words when not given. */
  anchor?: string
  /** The title exactly as Settings draws it in English (or the check's own words): its address comes from it, and it is searched in every language. */
  label: string
  /** The same words as a message, shown and searched in the app's language. None: a name that is the same everywhere. */
  key?: string
  /** Other words people search for it. */
  keywords?: string
}

const windows = isWindowsHost()

export const SETTING_INDEX: SettingEntry[] = [
  // ── kryo.to's own settings (shown in the Store's pane) ────────────────
  { section: 'profile', label: 'Profile', key: 'shell.menu.profile', keywords: 'account name username avatar picture display handle bio' },
  { section: 'appearance', label: 'Appearance', key: 'settings.page.appearance', keywords: 'theme colour color palette dark light website look' },
  { section: 'notifications', label: 'Notifications', key: 'shell.menu.notifications', keywords: 'alerts email push inbox activity' },
  { section: 'security', anchor: 'password', label: 'Security', key: 'settings.page.security', keywords: 'password login sessions two factor 2fa devices sign out' },
  { section: 'support', anchor: 'donations', label: 'Kryos and perks', key: 'shell.menu.perks', keywords: 'donate donation supporter tips kryos' },

  // ── General ───────────────────────────────────────────────────────────
  { section: 'general', label: 'Open on', key: 'settings.page.openOn', keywords: 'start page startup launch at start library store' },
  {
    section: 'general',
    label: 'Starting and closing',
    key: 'settings.page.startingAndClosing',
    keywords: 'startup autostart login sign in boot start with windows start with my computer close window tray background minimize to tray run in background',
  },
  { section: 'general', label: 'Built-in browser', key: 'settings.index.builtInBrowser', keywords: 'ads ad blocker adblock filter other sites' },
  { section: 'general', anchor: 'chat-provider', label: 'Chat provider', key: 'settings.index.chatProvider', keywords: 'fluxer chat messages friends calls voice provider' },
  { section: 'general', anchor: 'pinned-sites', label: 'Pinned sites', key: 'shell.sites.title', keywords: 'youtube twitch ads ad blocker mini player picture in picture pinned sites websites' },
  { section: 'general', label: 'Play time and activity', key: 'settings.index.playTimeAndActivity', keywords: 'playtime privacy telemetry share statistics stats online idle' },
  { section: 'general', anchor: 'same-game', label: 'Show me to others playing the same game', key: 'library.players.showMe', keywords: 'playing now played find players looking to play privacy visible who sees' },
  { section: 'general', label: 'Setup', key: 'settings.page.setup', keywords: 'first run welcome onboarding wizard extras windows security proton where games go' },

  // ── Display & sound ───────────────────────────────────────────────────
  { section: 'display', label: 'Desktop theme', key: 'settings.index.desktopTheme', keywords: 'theme colour color dark light system palette corners font' },
  { section: 'display', anchor: 'text-size', label: 'Text size', key: 'settings.look.textSize', keywords: 'zoom font size bigger smaller scale readability' },
  { section: 'display', anchor: 'language', label: 'Language', key: 'settings.language.title', keywords: 'language translate translation spanish polish locale kryoto language' },
  ...(windows ? [] : [{ section: 'display' as const, label: 'Graphics', key: 'settings.page.graphics', keywords: 'renderer dma-buf compatible black window flicker blank safe graphics' }]),
  ...(windows
    ? []
    : [
        {
          section: 'display' as const,
          anchor: 'graphics',
          label: 'Still backgrounds',
          key: 'settings.page.stillBackgrounds',
          keywords: 'still backgrounds animations welcome wall store moving reduce motion cpu software',
        },
      ]),
  { section: 'display', anchor: 'screensaver', label: 'Screensaver', key: 'bigpicture.screensaver.settings.title', keywords: 'screensaver idle away clock big picture tv burn in left alone' },
  { section: 'display', label: 'Desktop pet', key: 'settings.page.desktopPet', keywords: 'pet mascot companion overlay size right click hide' },
  { section: 'display', label: 'Sounds', key: 'settings.sounds.sounds', keywords: 'audio sound effects notification mute' },
  { section: 'display', label: 'Volume', key: 'shell.sites.volume', keywords: 'volume loud quiet audio level' },
  { section: 'display', label: 'Your own sounds', key: 'settings.sounds.yourOwnSounds', keywords: 'custom sounds upload own audio files' },

  // ── Downloads ─────────────────────────────────────────────────────────
  { section: 'downloads', label: 'Updates', key: 'updates.setting', keywords: 'game updates automatic ask me auto update backups rollback undo' },
  { section: 'downloads', label: 'Installing', key: 'settings.page.installing', keywords: 'ask where to install folder each time destination prompt' },
  { section: 'downloads', anchor: 'auto-shortcut', label: 'Shortcut when a game is installed', key: 'settings.index.shortcut', keywords: 'shortcut desktop icon start menu launcher entry' },
  { section: 'downloads', anchor: 'install-ready', label: 'Tell me when a game is ready to play', key: 'settings.page.tellMeWhenAGame', keywords: 'notification notify ready finished download' },
  { section: 'downloads', anchor: 'speed-limit', label: 'Speed limit', key: 'settings.index.speedLimit', keywords: 'bandwidth throttle limit slow mb/s network' },
  { section: 'downloads', anchor: 'speed-shown-in', label: 'Speed shown in', key: 'settings.page.speedShownIn', keywords: 'mbps bits bytes units speed display' },
  { section: 'downloads', anchor: 'connections', label: 'Connections', key: 'settings.page.connections', keywords: 'download connections threads parallel speed' },
  { section: 'downloads', anchor: 'download-hours', label: 'Download hours', key: 'kdn.hours.title', keywords: 'schedule time night when download only between' },
  { section: 'downloads', anchor: 'while-playing', label: 'While a game runs', key: 'kdn.playing.title', keywords: 'playing pause slow down downloads game running lag ping' },
  {
    section: 'downloads',
    anchor: 'download-order',
    label: 'Download order',
    key: 'settings.downloadOrder.downloadOrder',
    keywords: 'mirrors hosts rank ranking priority order sources kryoto copy first last',
  },
  { section: 'downloads', anchor: 'unpacking', label: 'Archives', key: 'settings.page.archives', keywords: 'unpacking extract hatchzip archive in place save space disk' },
  { section: 'downloads', anchor: 'download-folder', label: 'Where archives download', key: 'settings.page.whereArchivesDownload', keywords: 'download folder downloads archives location drive temp' },
  { section: 'downloads', anchor: 'delete-archives', label: 'Delete archives after installing', key: 'settings.index.deleteArchives', keywords: 'archive zip delete space clean up' },
  { section: 'downloads', label: 'Debrid', key: 'settings.patchbay.debrid', keywords: 'real-debrid torbox premium links hosts unlock fast' },
  {
    section: 'downloads',
    anchor: 'kryoto-nodes',
    label: 'Kryoto Nodes',
    key: 'settings.nodes.title',
    keywords: 'nodes node keeper peers mirrors catalog copy kryo.to down unreachable directory worker storage',
  },
  { section: 'downloads', anchor: 'connect', label: 'How Kryoto connects', key: 'connect.title', keywords: 'connect connection automatic only kryoto servers ip address privacy nodes players pcs safe encrypted checked' },
  { section: 'downloads', anchor: 'share', label: 'Share with other players', key: 'settings.share.title', keywords: 'share sharing seed upload contribute players nodes help others bandwidth space cache' },

  // ── Storage ───────────────────────────────────────────────────────────
  { section: 'storage', anchor: 'library-folders', label: 'Library folders', key: 'settings.index.libraryFolders', keywords: 'storage disk drives space install location default folder add folder' },
  { section: 'storage', anchor: 'find-games', label: 'Bring games in', key: 'settings.page.bringGamesIn', keywords: 'import steam playnite lutris hydra bridge find lost games' },
  ...(windows ? [{ section: 'storage' as const, anchor: 'defender', label: 'Windows Security', key: 'settings.page.windowsSecurity', keywords: 'defender antivirus exclusion false positive blocked' }] : []),
  { section: 'storage', anchor: 'leftover-prefixes', label: 'Leftover Wine prefixes', key: 'settings.storage.leftoverWinePrefixes', keywords: 'wine prefix leftovers delete clean disk space uninstalled' },

  // ── Cloud ─────────────────────────────────────────────────────────────
  { section: 'cloud', label: 'Where your saves are kept', key: 'settings.cloud.whereYourSavesAreKept', keywords: 'saves save location sync cloud pc server' },
  { section: 'cloud', label: 'Where your achievements are kept', key: 'settings.cloud.whereYourAchievementsAreKept', keywords: 'achievements trophies unlocked restore' },
  { section: 'cloud', label: 'Save versions', key: 'game.saves.saveVersions', keywords: 'save versions history restore rollback backup' },
  { section: 'cloud', label: 'Newer saves from another PC', key: 'settings.cloud.newerSavesFromAnotherPc', keywords: 'newer saves conflict another pc device sync' },
  { section: 'cloud', label: 'Finding saves', key: 'settings.cloud.findingSaves', keywords: 'find saves scan detect upload search' },
  { section: 'cloud', label: 'Backups kept on this PC', key: 'settings.cloud.backupsKeptOnThisPc', keywords: 'backups copies versions kept local' },
  { section: 'cloud', label: 'Games', key: 'shell.search.games', keywords: 'cloud games managed supported list' },
  { section: 'cloud', anchor: 'patchbay', label: 'Patchbay', keywords: 'patchbay own server self hosted custom cloud sync backend' },

  // ── Devices ───────────────────────────────────────────────────────────
  { section: 'devices', anchor: 'phone', label: 'Phone', key: 'settings.page.phone', keywords: 'phone mobile remote play stream to phone' },
  { section: 'devices', label: 'Kryoto Mobile', keywords: 'android app mobile download phone' },
  { section: 'devices', label: 'Remote, away from home', key: 'settings.phone.remoteAwayFromHome', keywords: 'remote away from home internet outside network account' },
  { section: 'devices', label: 'On this network', key: 'settings.phone.onThisNetwork', keywords: 'lan local network pair pairing code same wifi' },
  { section: 'devices', label: 'Phones', key: 'settings.phone.phones', keywords: 'paired phones devices revoke remove phone list' },
  { section: 'devices', anchor: 'controller', label: 'Controller', key: 'game.menu.controller', keywords: 'controller gamepad pad joypad' },
  { section: 'devices', label: 'Layout', key: 'game.controller.layout', keywords: 'layout buttons printed xbox playstation nintendo switch' },
  { section: 'devices', label: 'Buttons', key: 'game.controller.buttons', keywords: 'remap remapping mapping bindings buttons assignments' },
  { section: 'devices', label: 'In games', key: 'settings.controller.inGames', keywords: 'virtual controller xinput rumble in game controls' },
  { section: 'devices', label: 'Using a controller', key: 'settings.controller.usingAController', keywords: 'guide shortcuts how to use controller navigation' },
  { section: 'devices', label: 'Big Picture', key: 'bigpicture.title', keywords: 'big picture tv couch fullscreen controller mode' },

  // ── Chat & calls ──────────────────────────────────────────────────────
  { section: 'chat', label: 'Messages', key: 'chat.settings.messages', keywords: 'read receipts typing indicators gifs chat messaging' },
  { section: 'chat', label: 'Notifications show', key: 'chat.settings.notificationsShow', keywords: 'notification content preview privacy who it is from name message' },
  { section: 'chat', label: 'Your messages', key: 'chat.security.yourMessages', keywords: 'export history backup encrypted messages save copy' },
  { section: 'chat', label: 'Calls', key: 'chat.settings.calls', keywords: 'voice call microphone mic speaker audio device test' },

  // ── Running games ─────────────────────────────────────────────────────
  ...(windows
    ? ([
        { section: 'runtimes', label: 'Game runtimes', key: 'boot.runtimes.heading', keywords: 'runtimes vcredist directx dll missing components' },
        { section: 'runtimes', label: 'On this PC', key: 'shell.search.onThisPc', keywords: 'installed runtimes components microsoft' },
        { section: 'runtimes', label: 'Install', key: 'boot.runtimes.install', keywords: 'install runtimes download repair' },
        { section: 'runtimes', label: 'At startup', key: 'settings.runtimes.atStartup', keywords: 'startup install automatically check runtimes' },
        { section: 'runtimes', label: 'Downloaded installers', key: 'settings.runtimes.downloadedInstallers', keywords: 'cache installers clean downloads space' },
        { section: 'runtimes', anchor: 'vr', label: 'VR', keywords: 'vr headset openxr steamvr virtual reality' },
      ] as SettingEntry[])
    : ([
        { section: 'compat', label: 'Run Windows games with', key: 'settings.compat.runWindowsGamesWith', keywords: 'proton wine compatibility default tool prefix dll' },
        { section: 'compat', label: 'While playing', key: 'settings.compat.whilePlaying', keywords: 'wine gamemode mangohud gamescope options' },
        { section: 'compat', label: 'Proton', keywords: 'proton versions download steam play linux' },
        { section: 'compat', anchor: 'vr', label: 'VR', keywords: 'vr headset openxr steamvr virtual reality' },
      ] as SettingEntry[])),

  { section: windows ? 'runtimes' : 'compat', label: 'While a game runs', key: 'kdn.playing.title', keywords: 'minimize game background hide window' },
  { section: windows ? 'runtimes' : 'compat', label: 'Kryoto Overlay', key: 'settings.page.kryotoOverlay', keywords: 'companion panel overlay volume in-game chat friends over game always on top hotkey ctrl shift tab borderless' },
  { section: windows ? 'runtimes' : 'compat', anchor: 'screenshots', label: 'Screenshots', key: 'shell.menu.screenshots', keywords: 'screenshot capture key f12 folder picture' },
  { section: windows ? 'runtimes' : 'compat', label: 'In-game name', key: 'game.properties.inGameName', keywords: 'player name nickname custom username gbe rune in games' },
  { section: windows ? 'runtimes' : 'compat', label: 'Game language', key: 'settings.page.gameLanguage', keywords: 'language localization locale dub subtitles audio' },
  { section: windows ? 'runtimes' : 'compat', label: 'Discord', keywords: 'rich presence activity status show what i play' },

  // ── Troubleshooting ───────────────────────────────────────────────────
  { section: 'logs', label: 'Error reports', key: 'settings.logs.errorReports', keywords: 'crash errors telemetry diagnostics reports send logs' },
  { section: 'logs', label: 'Log', key: 'settings.logs.log', keywords: 'log logs debug view open folder' },
  { section: 'logs', label: 'Kryo.to endpoint', key: 'settings.index.endpoint', keywords: 'endpoint server origin localhost developer api testing' },
]

/** The rail's own name for a page, shown beside a finding: a message's key, except kryo.to. */
const SETTING_PAGE: Partial<Record<SettingsSection, string>> = {
  profile: 'kryo.to',
  appearance: 'kryo.to',
  notifications: 'kryo.to',
  security: 'kryo.to',
  support: 'kryo.to',
  general: 'shell.settings.general',
  display: 'shell.settings.display',
  downloads: 'shell.footer.downloads',
  storage: 'shell.settings.storage',
  cloud: 'shell.settings.cloud',
  devices: 'shell.settings.devices',
  chat: 'chat.settings.title',
  runtimes: 'shell.settings.runningGames',
  compat: 'shell.settings.runningGames',
  logs: 'shell.settings.troubleshooting',
}

export const settingPage = (t: Translator['t'], section: SettingsSection) => {
  const page = SETTING_PAGE[section]
  return page && page !== 'kryo.to' ? t(page) : page
}
