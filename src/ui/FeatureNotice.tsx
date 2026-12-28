import { useEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowUpRight, BookOpen, Camera, MessageCircle, CircleHelp, Download, FileArchive, FileWarning, FolderInput, Layers, LayoutGrid, Maximize2, Monitor, Search, Settings, Trash2, X } from '@/ui/pixel-icons'
import { Button, Caption, IconButton } from '@/ui'
import { settingsApi, useSettings } from '@/lib/settings'
import { openExternal, openSettingsSection } from '@/lib/window'
import type { SettingsTarget } from '@/lib/settings-links'
import { logWarn } from '@/lib/log'
import { usePromptTurn, useQuiet } from '@/lib/prompts'
import { cn } from '@/lib/utils'
import { NewDot } from '@/ui/NewDot'
import { NODE_INVITE_ID, useNodeInvite } from '@/lib/node-invite'
import { CONNECT_ID } from '@/settings/ConnectChoice'
import { SHARE_ID } from '@/settings/ShareSection'
import { leaves } from '@/ui/leave'
export { NewDot }
import type { SettingsSection } from '@/settings/SettingsPage'

/**
 * What is new in Kryoto Desktop, told without a pile of pop-ups.
 *
 * - **One pop-up per update, at most** (`FEATURE_NOTICES`): something that
 *   steps in by itself and changes what the player sees, so they hear about
 *   it before it surprises them. It waits its turn (lib/prompts.ts)
 *   and sits above the toasts, so nothing lands on it.
 * - **Everything else is quiet** (`NEW_IN_SETTINGS`): a dot on the account
 *   menu and on the setting's entry in the Settings rail.
 *
 * Both are told once, recorded in `settings.seenNotices`.
 */
export type FeatureNoticeSpec = {
  id: string
  title: string
  body: ReactNode
  /** A kryo.to path, opened in the Store. */
  learnMore?: string
  /** A video to watch, opened in the browser. */
  video?: string
  /** The setting it names: a button opens it there. */
  settings?: SettingsTarget & { label: string }
}

/** None now: unpacking in place (0.3.0's) matters less since games install as they download. */
export const FEATURE_NOTICES: FeatureNoticeSpec[] = []

/**
 * New settings, by the Settings section they live in. `intro` is shown at the
 * top of a Desktop section; a kryo.to section (Appearance) says it itself.
 */
type NewSetting = {
  id: string
  intro?: Omit<FeatureNoticeSpec, 'id'>
  /**
   * New only while this holds: `nodeFit`, this PC could run a Kryoto node
   * (lib/node-invite.ts); `connectAuto`, signed in with How Kryoto connects on Automatic.
   */
  onlyIf?: 'nodeFit' | 'connectAuto'
}
/** One section may have several (Downloads); opening it sees them all. */
export const NEW_IN_SETTINGS: Partial<Record<SettingsSection, NewSetting | NewSetting[]>> = {
  // Pixel icons, with a Classic choice: kryo.to's Appearance page tags it New itself.
  appearance: { id: 'icons' },
  // Design (New or Classic), density and contrast.
  display: { id: 'shelf-design' },
  downloads: [
    // "Your PC could run a Kryoto node", in Kryoto Nodes: only on a PC that measured up.
    { id: NODE_INVITE_ID, onlyIf: 'nodeFit' },
    // How Kryoto connects, in Kryoto Nodes: new to whoever had Desktop before it
    // (a fresh install chose on the first start, which marks it seen).
    { id: CONNECT_ID },
    // Share with other players, in Kryoto Nodes: only under Automatic.
    { id: SHARE_ID, onlyIf: 'connectAuto' },
  ],
}

/** The new settings of one section, as a list. */
export function newInSection(section: SettingsSection): NewSetting[] {
  const n = NEW_IN_SETTINGS[section]
  return n ? (Array.isArray(n) ? n : [n]) : []
}

/** Where a row of What's new goes when it is pressed. */
export type WhatsNewPlace = (SettingsTarget & { kind: 'settings' }) | { kind: 'library' } | { kind: 'bridge' } | { kind: 'store' } | { kind: 'downloads' } | { kind: 'screenshots' }

/**
 * What this version is about, in the words the app itself uses, each with the
 * place it lives. The setup opens with it after an update (setup/FirstStart.tsx)
 * and the account menu has it for good. Rewritten for each minor version
 * (`WHATS_NEW_FOR` in lib/whats-new.ts, which a test holds to the app's
 * version); the full list is the changelog. This one is 0.4: what 0.4.0 and
 * 0.4.1 brought, and the update after them.
 */
export const WHATS_NEW: { title: string; body: string; where: string; icon: ReactNode; place: WhatsNewPlace }[] = [
  {
    title: 'A new look',
    body: "Kryoto Desktop has the new Kryoto look, as kryo.to does. Settings, Display & sound has Design (New or Classic, how Kryoto looked before), with Density and Contrast beside Text size. Signed in, they follow your kryo.to account to every app. Pictures that are loading or did not load now say so, with Try again, and a game you are downloading shows its cover coming into focus as it arrives.",
    where: 'Settings, Display & sound',
    icon: <Monitor />,
    place: { kind: 'settings', section: 'display', anchor: 'design' },
  },
  {
    title: 'Covers arrive as your games do',
    body: "In Downloads, each game's cover starts as a few plain blocks and comes into focus with the real progress. It holds still while a download waits, is paused or Reduce motion is on, and stops drawing when Kryoto is minimised. The search in the top row now opens over a kryo.to page instead of turning the page black. On Windows, Kryoto left behind other windows (a game in front) now rests its pages like a minimised one, so the Store's moving covers no longer keep the graphics card busy.",
    where: 'Downloads',
    icon: <Download />,
    place: { kind: 'downloads' },
  },
  {
    title: 'Fixes from your reports',
    body: 'A tab pressed while kryo.to is slow now says it is opening and offers the Library, never the page before. On Linux the desktop pet no longer leaves copies of itself behind, and Kryoto Preview uses the Proton that Kryoto Desktop downloaded. On Windows, screenshots that came out with red and blue swapped are taken again from the screen.',
    where: 'The app',
    icon: <Monitor />,
    place: { kind: 'library' },
  },
  {
    title: 'Faster to open, lighter in the background',
    body: 'Kryoto starts about a quarter faster on Windows and more than twice as fast on Linux, uses nearly 100 MB less memory while idle on Windows, and runs smoothly on Linux without constant background theme checks.',
    where: 'The app',
    icon: <Monitor />,
    place: { kind: 'library' },
  },
  {
    title: 'More reliable in-place unpacking and faster checks',
    body: 'In-place unpacking now runs on HatchZip 0.1.14 with hardware-accelerated file verification, cleaner Pause and Resume on Linux, automatic fallback to 7-Zip when an archive needs it, and antivirus quarantine checks that still work after in-place installs.',
    where: 'Settings, Downloads',
    icon: <Download />,
    place: { kind: 'settings', section: 'downloads', anchor: 'unpacking' },
  },
  {
    title: 'Steadier windows, companion panel and sign-in',
    body: 'Fixed Windows crashes when closing or switching windows, kept the in-game companion panel locked to Friends and chat with reliable window restore, and fixed sign-in retries, Preview update checks after choosing Later, and screenshot deletion.',
    where: 'The window',
    icon: <Maximize2 />,
    place: { kind: 'library' },
  },
  {
    title: 'Search everything',
    body: "The search in the top row finds your games, kryo.to's catalogue, every setting and every page, even with a typo. Press / from anywhere to start typing.",
    where: 'Top row, Search',
    icon: <Search />,
    place: { kind: 'library' },
  },
  {
    title: 'The Kryoto menu',
    body: 'Press the logo in the top left for the quick ways: the Store, searching your games, Downloads, adding a game, your last three games, Settings and Exit.',
    where: 'Top left, the logo',
    icon: <LayoutGrid />,
    place: { kind: 'library' },
  },
  {
    title: 'Back the way you left it',
    body: 'Kryoto opens maximized if you left it maximized, otherwise where and as big as it was. After an update it comes back open, on the page you were on.',
    where: 'The window',
    icon: <Maximize2 />,
    place: { kind: 'library' },
  },
  {
    title: 'Kryoto over your game',
    body: 'On Windows, turn on the Kryoto Overlay in Settings, Running games, then press Ctrl+Shift+Tab in a game you started from Kryoto: your chats, achievements, notes, downloads and the volume of each program open beside it. It works over borderless and windowed games, not exclusive fullscreen.',
    where: 'Settings, Running games',
    icon: <MessageCircle />,
    place: { kind: 'settings', section: typeof navigator !== 'undefined' && /Windows/i.test(navigator.userAgent) ? 'runtimes' : 'compat' },
  },
  {
    title: 'A desktop shortcut by itself',
    body: 'A game gets its desktop shortcut once it is installed, and never a second one. Turn it off in Settings, Downloads.',
    where: 'Settings, Downloads',
    icon: <Monitor />,
    place: { kind: 'settings', section: 'downloads' },
  },
  {
    title: 'Screenshots',
    body: 'Press F12 while a game you started from Kryoto is in front: the picture goes in a folder for that game, on this PC only. Its page shows them, and the Library has them all. Windows for now.',
    where: 'Library, Screenshots',
    icon: <Camera />,
    place: { kind: 'screenshots' },
  },
  {
    title: 'Bridge: Epic Games and GOG',
    body: 'Bring in the games you installed with the Epic Games Launcher or GOG, and play them from your Library. One that signs in to Epic stays in Epic and starts through it.',
    where: 'Library, Bridge',
    icon: <FolderInput />,
    place: { kind: 'bridge' },
  },
  {
    title: 'Install from a file',
    body: "Already have a game's archive? Drop it on the Library or Downloads: Kryoto checks it against kryo.to's files and installs it like a download.",
    where: 'Library, Install from a file',
    icon: <FileArchive />,
    place: { kind: 'library' },
  },
  {
    title: 'Missing files, named and brought back',
    body: "A game's page says which files are missing or damaged, and Get the files back fetches only those.",
    where: "A game's page, Properties",
    icon: <FileWarning />,
    place: { kind: 'library' },
  },
  {
    title: 'Uninstall says what goes',
    body: 'Before anything is removed you see the folder, how much it holds and what stays. It goes to the Recycle Bin or Trash.',
    where: "A game's page, Manage",
    icon: <Trash2 />,
    place: { kind: 'library' },
  },
  {
    title: 'Bridge: Playnite and Lutris',
    body: 'Bring your games in from Playnite and Lutris too, beside Steam and Hydra, and send your Kryoto games to Lutris.',
    where: 'Library, Bridge',
    icon: <FolderInput />,
    place: { kind: 'bridge' },
  },
  {
    title: 'Language packs',
    body: "A game's Add-ons card offers your language first. Add or remove it like a DLC.",
    where: "A game's page, Add-ons",
    icon: <Layers />,
    place: { kind: 'library' },
  },
  {
    title: 'Downloads that keep going',
    body: "Through networks that block kryo.to by name, on a mirror when our server keeps dropping, and with a short pause when Kryoto's storage is busy.",
    where: 'Downloads',
    icon: <Download />,
    place: { kind: 'downloads' },
  },
  {
    title: 'Problem with a game?',
    body: 'Report a broken game from its page, or request one a search did not find, without leaving the app.',
    where: "A game's page, Info",
    icon: <CircleHelp />,
    place: { kind: 'library' },
  },
  {
    title: 'A tidier top row and Settings',
    body: 'The menu bar is gone: its pages are in the tabs and the account menu. Settings opens on General, with Display & sound on a page of its own.',
    where: 'Settings',
    icon: <Settings />,
    place: { kind: 'settings', section: 'general' },
  },
]

/** Record a notice or a new setting as seen, once. */
export function markSeen(id: string) {
  void settingsApi
    .change((latest) => (latest.seenNotices.includes(id) ? latest : { ...latest, seenNotices: [...latest.seenNotices, id] }))
    .catch((e: unknown) => logWarn('notice', `could not mark ${id} seen: ${String(e)}`))
}

/** kryo.to's own sections: a guest cannot open them, so they are never new to one. */
const ACCOUNT_SECTIONS: ReadonlySet<SettingsSection> = new Set(['profile', 'appearance', 'notifications', 'security', 'support'])

/** Settings sections with something the player has not opened yet. */
export function useNewSettings(guest = false): SettingsSection[] {
  return [...new Set(useNewSettingIds(guest).map((n) => n.section))]
}

/**
 * The new settings not seen yet, each with its section. Opening a section
 * marks only these: one that is not new here yet (a node suggestion on a PC
 * that has not measured up) stays to come.
 */
export function useNewSettingIds(guest = false): { section: SettingsSection; id: string }[] {
  const settings = useSettings()
  const nodeFit = useNodeInvite(!guest)
  if (!settings) return []
  const seen = new Set(settings.seenNotices)
  return (Object.keys(NEW_IN_SETTINGS) as SettingsSection[])
    .filter((section) => !(guest && ACCOUNT_SECTIONS.has(section)))
    .flatMap((section) => newInSection(section).filter((n) => !seen.has(n.id) && (n.onlyIf !== 'nodeFit' || !!nodeFit) && (n.onlyIf !== 'connectAuto' || (!guest && settings.connect !== 'kryoto'))).map((n) => ({ section, id: n.id })))
}

/**
 * The dot beside one new setting inside a section that already has its own
 * (`NEW_IN_SETTINGS`): shown the first time it is on screen, which marks it seen.
 */
export function NewHere({ id }: { id: string }) {
  const settings = useSettings()
  const shown = useRef<boolean | null>(null)
  if (shown.current === null && settings) shown.current = !settings.seenNotices.includes(id)
  // Once, not on every settings change: marking it seen is itself one, and went round without end.
  const isNew = shown.current === true
  useEffect(() => {
    if (isNew) markSeen(id)
  }, [id, isNew])
  return shown.current ? <NewDot /> : null
}

/**
 * "New" beside a setting's heading, kryo.to's `NewTag`: shown on the visits
 * until the player has seen it (the section's own `NEW_IN_SETTINGS` id, which
 * opening the section marks), so it stays up for the visit that marks it.
 */
export function NewTag({ id }: { id: string }) {
  const settings = useSettings()
  const shown = useRef<boolean | null>(null)
  if (shown.current === null && settings) shown.current = !settings.seenNotices.includes(id)
  // Once, not on every settings change: marking it seen is itself one, and went round without end.
  const isNew = shown.current === true
  useEffect(() => {
    if (isNew) markSeen(id)
  }, [id, isNew])
  if (!shown.current) return null
  return <span className="kryo-pill inline-flex items-center border border-primary/60 px-1.5 text-[9px] font-bold uppercase tracking-wider text-primary">New</span>
}

export function HatchZipExplainer({ className }: { className?: string }) {
  return (
    <p className={cn('text-xs leading-relaxed text-muted-foreground', className)}>
      Unpacking usually needs room for the game and its archive at the same time. In place, the archive is read from its end and cut short as each file lands, so the drive only has to hold the game and a little extra. A few archives packed as one block gain nothing from it, and 7-Zip unpacks those as before.
    </p>
  )
}

export function FeatureNotice({ onWeb }: { onWeb: (path: string) => void }) {
  const settings = useSettings()
  const [dismissed, setDismissed] = useState<Set<string>>(new Set())
  // Not in the first seconds: the client is still drawing itself, and the
  // questions that open by themselves (lib/prompts.ts) have the first turn.
  const quiet = useQuiet(12000)
  const seen = new Set([...(settings?.seenNotices ?? []), ...dismissed])
  const next = settings ? FEATURE_NOTICES.find((n) => !seen.has(n.id)) : undefined
  const turn = usePromptTurn('notice', quiet && !!next)
  if (!next || !turn) return null

  const dismiss = () => {
    setDismissed((d) => new Set(d).add(next.id))
    markSeen(next.id)
  }

  return (
    <aside
      ref={leaves}
      role="status"
      aria-label={`New: ${next.title}`}
      className="kryo-pop kryo-radius grid w-[380px] max-w-[calc(100vw-32px)] gap-3 border border-border bg-card/95 p-4 shadow-2xl shadow-black/60 backdrop-blur"
    >
      <div className="flex items-start justify-between gap-3">
        <Caption>New in Kryoto Desktop</Caption>
        <IconButton label="Dismiss" onClick={dismiss} className="-mr-1 -mt-1 size-7">
          <X className="size-3.5" />
        </IconButton>
      </div>
      <div className="grid gap-1">
        <p className="text-sm font-bold text-foreground">{next.title}</p>
        <p className="text-xs leading-relaxed text-muted-foreground">{next.body}</p>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {next.settings ? (
          <Button size="sm" onClick={() => { openSettingsSection(next.settings!.section, next.settings!.anchor); dismiss() }}>
            <Settings className="size-3" />
            {next.settings.label}
          </Button>
        ) : null}
        {next.learnMore ? (
          <Button size="sm" variant={next.settings ? 'ghost' : undefined} onClick={() => { onWeb(next.learnMore!); dismiss() }}>
            <BookOpen className="size-3" />
            Learn more
          </Button>
        ) : null}
        {next.video ? (
          <Button size="sm" variant="ghost" onClick={() => void openExternal(next.video!)}>
            Watch video
            <ArrowUpRight className="size-3" />
          </Button>
        ) : null}
        <Button size="sm" variant="ghost" className="ml-auto" onClick={dismiss}>
          Got it
        </Button>
      </div>
    </aside>
  )
}
