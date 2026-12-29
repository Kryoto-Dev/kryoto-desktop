import { useEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowUpRight, BookOpen, Camera, Download, Layers, LayoutGrid, Settings, X } from '@/ui/pixel-icons'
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
 * version); the full list is the changelog. This one is 0.5: games from KDN,
 * Kryoto Nodes and what came with them.
 */
export const WHATS_NEW: { title: string; body: string; where: string; icon: ReactNode; place: WhatsNewPlace }[] = [
  {
    title: 'Games install straight from KDN',
    body: "Most games now install piece by piece from KDN, Kryoto's own store: nothing to unpack, an update fetches only what changed, and Verify repairs only what is broken. A game's DLC and languages are ticked when you install it, like on Steam; untick what you do not want, and change it later on the game's DLC card.",
    where: 'Downloads',
    icon: <Download />,
    place: { kind: 'downloads' },
  },
  {
    title: 'How Kryoto connects',
    body: "Choose Automatic, which also downloads from Kryoto Nodes, players' PCs that keep Kryoto's games, and keeps working when kryo.to is down, or Only Kryoto's servers, so nobody else sees your IP address. Every piece is checked, so a node cannot change a game. When kryo.to is down you still see the catalog, covers and game pages, and installs keep going.",
    where: 'Settings, Downloads, Kryoto Nodes',
    icon: <Layers />,
    place: { kind: 'settings', section: 'downloads', anchor: 'connect' },
  },
  {
    title: 'Share with other players',
    body: 'Turn on Share with other players and others can download the games you already have from your PC while Kryoto runs, up to a size you choose and with at most half your upload unless you raise it. It is off until you turn it on. If your PC could run a full node, the same place tells you and has Apply.',
    where: 'Settings, Downloads, Kryoto Nodes',
    icon: <ArrowUpRight />,
    place: { kind: 'settings', section: 'downloads', anchor: 'share' },
  },
  {
    title: 'Pinned sites',
    body: 'Pin Fluxer, YouTube, Twitch or any site and it opens inside Kryoto, signed in, from the bottom bar and in a Sites tab of the Kryoto Overlay over your game. Sites keep their own sign-ins and never get access to Kryoto. Your list follows your account.',
    where: 'Bottom bar',
    icon: <LayoutGrid />,
    place: { kind: 'library' },
  },
  {
    title: 'Notes and screenshots on every PC',
    body: 'Signed in, a note you keep can sync to your account, and a game that updated shows its notes first in case a route changed. Supporters keep the screenshots they take with F12 on their account, shown on every PC, and can put some on their profile.',
    where: 'Library, Screenshots',
    icon: <Camera />,
    place: { kind: 'screenshots' },
  },
  {
    title: 'Your Library, your way',
    body: "Sort games not on this PC by name or newest, sort the list by last played with other launchers' games mixed in, put your collections in your own order, and give a game a logo of your own in Properties, Artwork. Big Picture works with the arrow keys, and Linux games without Proton start as they are.",
    where: 'Library',
    icon: <BookOpen />,
    place: { kind: 'library' },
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
