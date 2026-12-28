import { ProfileLink, TeamName } from '@/ui/TeamName'
import { Face } from '@/ui/Face'
import { lazy, Suspense, useEffect, useRef, useState } from 'react'
import { Wand2, Bell, Cloud, Download, FolderInput, HardDrive, Heart, LogIn, LogOut, MessageCircle, Monitor, Palette, Package, ScrollText, Shield, SlidersHorizontal, Smartphone, User, ChevronDown } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Check, Dropdown, Section, Segmented, inputCls, WithGroupHeadings } from '@/ui'
import { Choice, ChoiceGroup, SwitchList, SwitchRow } from '@/ui/Choice'
import { call, errorText, on } from '@/lib/bridge'
import { displayApi, GAME_LANGUAGES, PLAYER_NAME_MAX, settingsApi, stillBackgrounds, useDisplayState, useSettings, type DisplayMode, PET_MASCOTS, PET_SIZES, type PetMascot, type Settings } from '@/lib/settings'
import { isWindowsHost } from '@/lib/library'
import { browserNavigate, isTauri, mountStore, openBigPicture, openSetup, openStorePage, placeMainStore, STORE_HOME } from '@/lib/window'
import type { Account } from '@/hooks/useAccount'
import type { BrowserPageState } from '@/hooks/useBrowserPage'
import { cn } from '@/lib/utils'
import { SoundsPane } from '@/settings/SoundsPane'
import { RuntimesPane } from '@/settings/RuntimesPane'
import { DownloadFolder, LeftoverPrefixes, StoragePane } from '@/settings/StoragePane'
import { CompatPane } from '@/settings/CompatPane'
import { LogsPane } from '@/settings/LogsPane'
import { PhonePane } from '@/settings/PhonePane'
import { ControllerPane } from '@/settings/ControllerPane'
import { CloudPane } from '@/settings/CloudPane'
import { DebridSection, PatchbayPane } from '@/settings/PatchbayPane'
import { ControllerWelcome } from '@/controller/ControllerWelcome'
import { ChatSettingsPanel } from '@/friends/ChatSettings'
import { HatchZipExplainer, NewDot, NewHere, markSeen, useNewSettingIds } from '@/ui/FeatureNotice'
import { FindGamesButton } from '@/library/FoundGames'
import { SameGameSetting } from '@/library/PlayersHere'
import { COMPANION_WHERE } from '@/shell/Companion'
import { SitesSettings } from '@/settings/SitesSettings'
import { VrPane } from '@/settings/VrPane'
import { Bridge } from '@/library/Bridge'
import { DiscordPane } from '@/settings/DiscordPane'
import { ScreenshotsSection } from '@/settings/ScreenshotsSection'
import { OverlayNoticesSection } from '@/settings/OverlayNoticesSection'
import { NotesSyncSection } from '@/settings/NotesSyncSection'
import { notesAccount } from '@/lib/notes-sync'
import { LanguageSection } from '@/settings/LanguageSection'
import { LookSection } from '@/settings/LookSection'
import { GameUpdatesSection } from '@/settings/GameUpdatesSection'
import { DownloadOrderSection } from '@/settings/DownloadOrderSection'
import { NodesSection } from '@/settings/NodesSection'
import { DownloadTimesSection } from '@/settings/DownloadTimesSection'
import { DefenderSection } from '@/settings/DefenderSection'
import { anchorId, revealSetting } from '@/lib/settings-links'
import { ScreensaverSection } from './ScreensaverSection'
import { useSettled } from '@/hooks/useSettled'
import { SlideInk } from '@/ui/SlideInk'

/**
 * Settings: one page for everything you can set.
 *
 * The top of the rail is your kryo.to account - the site's own settings
 * (profile, appearance, notifications, security, support), shown in the
 * right pane exactly as kryo.to has them, so there is one place to change
 * each thing and it is the same place as on the web. Under it, what only the
 * app has. Changes save as you make them.
 */

import { isWebSection, WEB_SECTIONS as WEB, type SettingsSection } from '@/settings/sections'
import { T, useT } from '@/i18n'
export { isWebSection, type SettingsSection }

type RailItem = { id: SettingsSection; label: string; icon: React.ReactNode }

export function SettingsPage({
  section,
  reveal = null,
  onSection,
  account,
  page,
  onSignOut,
  onSignIn,
}: {
  section: SettingsSection
  /** One setting to scroll to and light (lib/settings-links.ts); `at` changes when it is asked for again. */
  reveal?: { anchor: string; at: number } | null
  onSection: (s: SettingsSection) => void
  account: Account
  page: BrowserPageState
  onSignOut: () => void
  onSignIn: () => void
}) {
  const t = useT()
  const guest = !!account.guest
  const railSection = section
  const freshIds = useNewSettingIds(guest)
  const fresh = [...new Set(freshIds.map((n) => n.section))]
  const freshHere = freshIds.filter((n) => n.section === railSection).map((n) => n.id).join(' ')
  // Opening a section with something new in it is seeing it: the dots go out.
  useEffect(() => {
    for (const id of freshHere.split(' ').filter(Boolean)) markSeen(id)
  }, [freshHere])
  const kryo: RailItem[] = [
    { id: 'profile', label: t('shell.menu.profile'), icon: <User /> },
    { id: 'appearance', label: t('settings.page.appearance'), icon: <Palette /> },
    { id: 'notifications', label: t('shell.menu.notifications'), icon: <Bell /> },
    { id: 'security', label: t('settings.page.security'), icon: <Shield /> },
    // Donations and Kryos, not help: help is Support, in the account menu.
    { id: 'support', label: t('shell.menu.perks'), icon: <Heart /> },
  ]
  const desktop: RailItem[] = [
    { id: 'general', label: t('shell.settings.general'), icon: <SlidersHorizontal /> },
    { id: 'display', label: t('shell.settings.display'), icon: <Monitor /> },
    { id: 'storage', label: t('shell.settings.storage'), icon: <HardDrive /> },
    { id: 'downloads', label: t('shell.footer.downloads'), icon: <Download /> },
    // Saves and achievements can be kept on this PC, so Cloud is for guests too.
    { id: 'cloud' as const, label: t('shell.settings.cloud'), icon: <Cloud /> },
    // Behind kryo.to's `chat` feature flag.
    ...(account.chat && !guest ? [{ id: 'chat' as const, label: t('chat.settings.title'), icon: <MessageCircle /> }] : []),
    { id: isWindowsHost() ? ('runtimes' as const) : ('compat' as const), label: t('shell.settings.runningGames'), icon: <Package /> },
    { id: 'devices', label: t('shell.settings.devices'), icon: <Smartphone /> },
    { id: 'logs', label: t('shell.settings.troubleshooting'), icon: <ScrollText /> },
  ]
  const name = account.displayName || account.username

  return (
    // A narrow window (under 768 px): the rail keeps its icons, each named on hover and to screen readers.
    <div className="grid min-h-0 grow grid-cols-[232px_minmax(0,1fr)] max-md:grid-cols-[52px_minmax(0,1fr)]">
      <nav aria-label={t('shell.menu.settings')} className="relative flex min-h-0 flex-col gap-5 overflow-auto border-r border-border bg-card/40 p-3 max-md:gap-3 max-md:p-1.5">
        <SlideInk of="rail" />
        <ProfileLink username={guest ? null : account.username} className="flex items-center gap-2.5 px-2 pt-2 focus-visible:outline-2 focus-visible:outline-primary">
          <Face url={account.avatarUrl} name={name} className="size-9 text-xs" />
          <span className="grid min-w-0 max-md:hidden">
            <b className="truncate text-xs text-foreground"><TeamName username={account.guest ? null : account.username}>{name}</TeamName></b>
            <span className="truncate text-[10px] text-muted-foreground">{guest ? t('settings.page.noAccount') : <TeamName username={account.username}>@{account.username}</TeamName>}</span>
          </span>
        </ProfileLink>
        {guest ? null : <Rail title={t('settings.page.kryoToAccount')} items={kryo} current={railSection} onSection={onSection} fresh={fresh} />}
        <Rail title="Kryoto Desktop" items={desktop} current={railSection} onSection={onSection} fresh={fresh} />
        <div className="mt-auto px-1 max-md:px-0">
          {guest ? (
            <Button variant="primary" size="sm" className="w-full" onClick={onSignIn}>
              <LogIn className="size-3 md:hidden" aria-hidden />
              <span className="max-md:sr-only">{t('shell.menu.signInSite')}</span>
            </Button>
          ) : (
            <Button variant="ghost" size="sm" className="w-full justify-start" onClick={onSignOut}>
              <LogOut className="size-3" />
              <span className="max-md:sr-only">{t('chat.web.signOut')}</span>
            </Button>
          )}
        </div>
      </nav>
      {WEB[section] && !guest ? (
        // kryo.to's own sections are addressed by its fragments (its lib/settings-links.ts).
        <WebPane fragment={reveal?.anchor ?? WEB[section]!} page={page} />
      ) : (
        <DesktopPane section={railSection} account={account} reveal={reveal} />
      )}
    </div>
  )
}

function Rail({ title, items, current, onSection, fresh = [] }: { title: string; items: RailItem[]; current: SettingsSection; onSection: (s: SettingsSection) => void; fresh?: SettingsSection[] }) {
  return (
    <div className="grid gap-1">
      <Caption className="px-2 pb-1 max-md:hidden">{title}</Caption>
      {items.map((it) => (
        <button
          key={it.id}
          type="button"
          aria-current={current === it.id ? 'page' : undefined}
          onClick={() => onSection(it.id)}
          title={it.label}
          className={cn(
            'k-rail__item kryo-pill relative flex h-9 items-center gap-2.5 px-3 text-left text-[11px] uppercase tracking-wider [&>svg]:size-3.5 max-md:justify-center max-md:px-0',
            current === it.id ? 'bg-primary font-bold text-primary-foreground' : 'text-muted-foreground hover:bg-secondary hover:text-foreground',
          )}
        >
          {it.icon}
          <span className="max-md:sr-only">{it.label}</span>
          {fresh.includes(it.id) && current !== it.id ? <NewDot className="ml-auto max-md:absolute max-md:right-1 max-md:top-1" /> : null}
        </button>
      ))}
    </div>
  )
}

/**
 * kryo.to's settings in the pane: the Store's web view, moved here and sent
 * to the category. It goes back to its own place when you leave; the Store
 * returns to its page when it is next shown (Shell follows its history).
 */
function WebPane({ fragment, page }: { fragment: string; page: BrowserPageState }) {
  const t = useT()
  const slot = useRef<HTMLDivElement | null>(null)
  const [ready, setReady] = useState(false)

  useEffect(() => {
    const el = slot.current
    if (!el || !isTauri()) return
    const place = () => {
      const r = el.getBoundingClientRect()
      if (r.width > 2 && r.height > 2) void mountStore(STORE_HOME, { x: r.left, y: r.top, width: r.width, height: r.height })
    }
    place()
    const ro = new ResizeObserver(place)
    ro.observe(el)
    return () => {
      ro.disconnect()
      placeMainStore()
    }
  }, [])

  useEffect(() => {
    if (!isTauri()) return
    setReady(false)
    void browserNavigate(`${STORE_HOME}settings#${fragment}`)
      .then(() => setReady(true))
      .catch(() => setReady(true))
  }, [fragment])

  return (
    <div ref={slot} className="relative grid min-h-0 place-content-center justify-items-center gap-3 bg-background">
      {!isTauri() ? (
        <p className="max-w-sm text-center text-xs text-muted-foreground">{t('settings.page.siteSettingsHere')}</p>
      ) : page.error ? (
        <p className="max-w-sm text-center text-xs text-destructive">{page.error.message}</p>
      ) : !ready || page.loading ? (
        <AsciiBar fraction={null} cells={16} showPct={false} className="text-muted-foreground" />
      ) : null}
    </div>
  )
}

/** The app's own settings. Each change is saved straight away. */
function DesktopPane({ section, account, reveal }: { section: SettingsSection; account: Account; reveal: { anchor: string; at: number } | null }) {
  const t = useT()
  const stored = useSettings()
  const ready = !!stored
  const [s, setS] = useState<Settings | null>(stored)
  // A section's parts each ask for their own data: shown together, so none pushes the next.
  const settled = useSettled(section, !s)
  // Light the asked-for row once the page it is on is actually shown, not while
  // its panes still fade in: the pulse should be seen, as a phone's search does.
  useEffect(() => {
    if (reveal && ready && settled) return revealSetting(reveal.anchor)
  }, [reveal, section, ready, settled])
  const [state, setState] = useState<'idle' | 'saving' | 'saved' | string>('idle')
  const [endpointDraft, setEndpointDraft] = useState(stored?.catalogEndpoint ?? '')
  const timer = useRef<number | undefined>(undefined)
  // What this page changed and has not saved yet: only these go over what is
  // saved, so a choice saved elsewhere on the page (where saves are kept, a
  // notice seen) is not undone by the next switch.
  const pending = useRef<Partial<Settings>>({})
  const synced = (saved: Settings) => setS({ ...saved, ...pending.current })
  useEffect(() => {
    if (stored) synced(stored)
  }, [stored])
  useEffect(() => {
    if (stored) setEndpointDraft(stored.catalogEndpoint)
  }, [stored?.catalogEndpoint])
  // The pet's own right-click menu changes these too (pet.rs).
  useEffect(() => {
    const off = on<{ pet: boolean; petMascot: PetMascot }>('pet-settings', (p) => setS((cur) => (cur ? { ...cur, ...p } : cur)))
    return () => void off.then((f) => f())
  }, [])

  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => patch({ [k]: v } as Partial<Settings>)
  const patch = (p: Partial<Settings>) => {
    if (!s) return
    pending.current = { ...pending.current, ...p }
    setS({ ...s, ...p })
    setState('saving')
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => {
      const sent = { ...pending.current }
      void settingsApi
        .change((latest) => ({ ...latest, ...sent }))
        .then(() => {
          // Saved; a field changed again meanwhile is still to go.
          pending.current = Object.fromEntries(Object.entries(pending.current).filter(([k, v]) => sent[k as keyof Settings] !== v))
          setState('saved')
        })
        // Not saved: still pending, it goes with the next change.
        .catch((e: unknown) => setState(errorText(e)))
    }, 250)
  }

  if (!s) return <div className="grid place-items-center"><AsciiBar fraction={null} cells={16} showPct={false} /></div>
  const title: Record<string, string> = {
    general: t('shell.settings.general'),
    display: t('shell.settings.display'),
    storage: t('shell.settings.storage'),
    downloads: t('shell.footer.downloads'),
    cloud: t('shell.settings.cloud'),
    chat: t('chat.settings.title'),
    runtimes: t('shell.settings.runningGames'),
    devices: t('shell.settings.devices'),
    compat: t('shell.settings.runningGames'),
    logs: t('shell.settings.troubleshooting'),
  }

  const applyEndpoint = () => {
    const endpoint = endpointDraft.trim()
    setState('saving')
    void settingsApi
      .get()
      .then((latest) => settingsApi.save({ ...latest, catalogEndpoint: endpoint }))
      .then((saved) => {
        synced(saved)
        setEndpointDraft(saved.catalogEndpoint)
        setState('saved')
      })
      .catch((e: unknown) => setState(errorText(e)))
  }

  return (
    <div className="min-h-0 overflow-auto">
      {/* The controller page is wider: the drawing and its labels need the room. */}
      <div className={cn('mx-auto grid grid-cols-1 gap-7 px-8 py-8 max-sm:px-4', section === 'devices' && account.controller ? 'max-w-5xl' : 'max-w-3xl')}>
        <header className="flex items-center justify-between gap-4">
          <h1 className="text-xl font-bold text-foreground">{title[section]}</h1>
          <span className="flex items-center gap-5">
            <span className={cn('text-[10px] uppercase tracking-wider', state === 'saved' || state === 'saving' || state === 'idle' ? 'text-muted-foreground' : 'text-destructive')}>
              {state === 'saving' ? t('bigpicture.setup.saving') : state === 'saved' ? t('settings.page.saved') : state === 'idle' ? '' : state}
            </span>
          </span>
        </header>

        <div className={cn('grid grid-cols-1 gap-7', settled ? 'kryo-tab-pane' : 'opacity-0')}>
        {section === 'storage' ? (
          <>
            <StoragePane onChanged={() => void settingsApi.get().then((v) => setS((cur) => (cur ? { ...cur, libraryDir: v.libraryDir, libraryFolders: v.libraryFolders } : v)))} />
            <Section title={t('settings.page.bringGamesIn')} anchor="find-games" hint={t('settings.page.bringGamesInHint')}>
              <span className="flex flex-wrap items-center gap-2">
                <FindGamesButton />
                <span id={anchorId('bridge')}>
                  <BridgeButton />
                </span>
                <NewHere id="find-games" />
              </span>
            </Section>
            {!isWindowsHost() ? <LeftoverPrefixes /> : null}
            {isWindowsHost() ? (
              <Section title={t('settings.page.windowsSecurity')} anchor="defender">
                <DefenderSection />
              </Section>
            ) : null}
          </>
        ) : null}
        {section === 'downloads' ? (
          <>
            <GameUpdatesSection settings={s} set={set} />
            <Section title={t('settings.page.installing')} anchor="installing" hint={t('settings.page.installingHint')}>
              {s.libraryFolders.length ? (
                <div id={anchorId('ask-folder')}>
                  <Check
                    checked={s.askInstallFolder}
                    onChange={(v) => set('askInstallFolder', v)}
                    label={<span className="flex items-center gap-2">{t('settings.page.askWhereToInstall')} <NewHere id="ask-folder" /></span>}
                  />
                </div>
              ) : null}
              <div id={anchorId('auto-shortcut')}>
                <Check
                  checked={s.autoShortcut !== false}
                  onChange={(v) => set('autoShortcut', v)}
                  label={isWindowsHost() ? t('settings.page.shortcutWindows') : t('settings.page.shortcutLinux')}
                />
              </div>
              <div id={anchorId('install-ready')}>
                <Check checked={s.notifyDownloads} onChange={(v) => set('notifyDownloads', v)} label={t('settings.page.tellMeWhenAGame')} />
              </div>
            </Section>
            <Section title={t('downloads.page.speed')} anchor="speed" hint={t('settings.page.speedHint')}>
              <div id={anchorId('speed-limit')} className="flex flex-wrap items-center gap-3">
                <span className="w-20 text-xs text-muted-foreground">{t('settings.page.limit')}</span>
                <Segmented
                  label={t('settings.page.downloadSpeedLimit')} value={String(s.speedLimitMb)}
                  options={[
                    { value: '0', label: t('kdn.parts.none') },
                    { value: '5', label: '5 MB/s' },
                    { value: '10', label: '10 MB/s' },
                    { value: '25', label: '25 MB/s' },
                    { value: '50', label: '50 MB/s' },
                  ]}
                  onChange={(v) => set('speedLimitMb', Number(v))}
                />
              </div>
              <div id={anchorId('speed-shown-in')} className="flex flex-wrap items-center gap-3">
                <span className="w-20 text-xs text-muted-foreground">{t('settings.page.shownIn')}</span>
                <Segmented
                  label={t('settings.page.speedShownIn')} value={s.speedInBits ? 'bits' : 'bytes'}
                  options={[
                    { value: 'bytes', label: 'MB/s' },
                    { value: 'bits', label: 'Mbps' },
                  ]}
                  onChange={(v) => set('speedInBits', v === 'bits')}
                />
              </div>
              <div id={anchorId('connections')} className="flex flex-wrap items-center gap-3">
                <span className="w-20 text-xs text-muted-foreground">{t('settings.page.connections')}</span>
                <Segmented
                  label={t('settings.page.downloadConnections')} value={String(s.connections)}
                  options={['1', '4', '8', '16', '32'].map((v) => ({ value: v, label: v }))}
                  onChange={(v) => set('connections', Number(v))}
                />
              </div>
              <p className="text-[11px] leading-relaxed text-muted-foreground">{t('settings.page.connectionsHint')}</p>
            </Section>
            <DownloadTimesSection s={s} set={set} />
            <DownloadOrderSection settings={s} set={set} />
            <NodesSection s={s} set={set} patch={patch} signedIn={!account.guest} onSaved={synced} />
            <Section title={t('settings.page.archives')} anchor="unpacking" hint={t('settings.page.archivesHint')}>
              <div id={anchorId('download-folder')} className="grid gap-1.5">
                <span className="text-xs text-foreground">{t('settings.page.whereArchivesDownload')}</span>
                <DownloadFolder value={s.downloadDir} onChange={(v) => set('downloadDir', v)} />
              </div>
              <div id={anchorId('delete-archives')}>
                <Check checked={s.deleteArchives} onChange={(v) => set('deleteArchives', v)} label={t('settings.page.deleteTheArchiveOnceA')} />
              </div>
              <Check checked={s.extractInPlace} onChange={(v) => set('extractInPlace', v)} label={t('settings.page.saveSpace')} />
              <p className="text-[11px] leading-relaxed text-muted-foreground">{t('settings.page.saveSpaceHint')}</p>
              <details className="group">
                <summary className="w-fit cursor-pointer list-none text-[10px] uppercase tracking-wider text-muted-foreground transition-colors hover:text-foreground">{t('settings.page.howItWorks')}</summary>
                <HatchZipExplainer className="pt-3" />
              </details>
            </Section>
            <DebridSection s={s} onSaved={synced} />
          </>
        ) : null}
        {/* General: how Kryoto starts and stays, and what it shares. What it
            looks and sounds like is Display & sound; what games are told is
            Running games (lib/settings-links.ts FROM_GENERAL keeps the old links). */}
        {section === 'general' ? (
          <WithGroupHeadings>
            <ChoiceGroup label={t('settings.page.openOn')} anchor="open-on">
              <Choice selected={s.startPage === 'library'} label={t('shell.tab.library')} hint={t('settings.page.yourGamesReadyToPlay')} onSelect={() => set('startPage', 'library')} />
              <Choice selected={s.startPage === 'store'} label={t('shell.tab.store')} hint={t('settings.page.kryoTosHomePage')} onSelect={() => set('startPage', 'store')} />
            </ChoiceGroup>
            <SwitchList label={t('settings.page.startingAndClosing')} anchor="starting-and-closing">
              <SwitchRow checked={s.startWithSystem} onChange={(v) => set('startWithSystem', v)} label={t(isWindowsHost() ? 'settings.page.startWithWindows' : 'settings.page.startWithComputer')} hint={t('settings.page.startWithHint')} />
              <SwitchRow checked={s.closeToTray} onChange={(v) => set('closeToTray', v)} label={t('settings.page.keepRunningInTheTray')} hint={t('settings.page.keepRunningHint')} />
            </SwitchList>
            <SwitchList label={t('settings.page.browsingAndSharing')}>
              <SwitchRow
                checked={s.blockAds}
                onChange={(v) => set('blockAds', v)}
                anchor="built-in-browser"
                label={t('settings.page.blockAdsOnOtherSites')}
                hint={t('settings.page.blockAdsHint')}
              />
              <SwitchRow
                checked={s.sharePlaytime}
                onChange={(v) => set('sharePlaytime', v)}
                anchor="play-time-and-activity"
                label={t('settings.page.sharePlayTime')}
                hint={t('settings.page.sharePlayTimeHint')}
              />
            </SwitchList>
            <SitesSettings />
            {account.looking && !account.guest ? (
              <Section title={t('library.players.showMe')} anchor="same-game" hint={t('settings.page.sameGameHint')}>
                <SameGameSetting />
              </Section>
            ) : null}
            <Section title={t('settings.page.setup')} anchor="setup" hint={t(isWindowsHost() ? 'settings.page.setupWindows' : 'settings.page.setupLinux')}>
              <Button className="w-fit" onClick={openSetup}>
                <Wand2 className="size-3.5" />
                {t('settings.page.openSetup')}
              </Button>
            </Section>
          </WithGroupHeadings>
        ) : null}
        {section === 'display' ? (
          <WithGroupHeadings>
            {/* The one place the app's theme is set; Follow kryo.to takes the
                site's own Appearance (the setup no longer asks). */}
            <LookSection signedIn={!account.guest} theme={s.theme ?? 'account'} onTheme={(v) => set('theme', v)} />
            <LanguageSection />
            <GraphicsSection s={s} set={set} />
            <ScreensaverSection bigPicture={!!account.controller} />
            {/* kryo.to's Mascot choice (Appearance), for the pet on the desktop: Off is its "hide". */}
            <div className="grid gap-3">
              <ChoiceGroup label={t('settings.page.desktopPet')} anchor="desktop-pet">
                {PET_MASCOTS.map((m) => (
                  <Choice
                    key={m.id}
                    selected={s.pet && s.petMascot === m.id}
                    label={m.label}
                    hint={t(PET_HINTS[m.id])}
                    icon={
                      <Suspense fallback={<span className="inline-block size-5 shrink-0" />}>
                        <MascotIcon mascot={m.id} />
                      </Suspense>
                    }
                    onSelect={() => patch({ pet: true, petMascot: m.id })}
                  />
                ))}
                <Choice selected={!s.pet} label={t('game.properties.off')} onSelect={() => set('pet', false)} />
              </ChoiceGroup>
              <p className="text-[11px] leading-relaxed text-muted-foreground">{t('settings.page.petHint')}</p>
              <PetDesktopNote />
              {s.pet ? (
                <ChoiceGroup label={t('game.page.size')}>
                  {PET_SIZES.map((z) => (
                    <Choice key={z.id} selected={(s.petSize ?? 'normal') === z.id} label={t(z.label)} onSelect={() => set('petSize', z.id)} />
                  ))}
                </ChoiceGroup>
              ) : null}
            </div>
            <SoundsPane />
          </WithGroupHeadings>
        ) : null}
        {section === 'compat' ? <CompatPane s={s} set={set} /> : null}
        {section === 'runtimes' ? <RuntimesPane /> : null}
        {/* What a game is told as it starts, beside how it is run. */}
        {section === 'compat' || section === 'runtimes' ? (
          <>
            <Section title={t('kdn.playing.title')} anchor="while-a-game-runs">
              <Check checked={s.minimizeOnPlay} onChange={(v) => set('minimizeOnPlay', v)} label={t('settings.page.minimizeKryotoWhileAGame')} />
            </Section>
            <Section title={t('settings.page.kryotoOverlay')} anchor="kryoto-overlay" hint={isWindowsHost() ? t(COMPANION_WHERE) : undefined}>
              {isWindowsHost() ? (
                <>
                  <Check checked={!!s.companion} onChange={(v) => set('companion', v)} label={t('settings.page.overlayOpen')} />
                  {s.companion ? <OverlayNoticesSection s={s} patch={patch} /> : null}
                </>
              ) : (
                <p className="text-xs text-muted-foreground">{t('settings.page.overlayLinux')}</p>
              )}
            </Section>
            <ScreenshotsSection s={s} patch={patch} onSaved={synced} />
            <PlayerNameSection s={s} patch={patch} />
            <Section title={t('settings.page.gameLanguage')} anchor="game-language" hint={t('settings.page.gameLanguageHint')}>
              <Dropdown
                label={t('settings.page.gameLanguage')}
                value={s.gameLanguage}
                options={[{ value: '', label: t('game.properties.gamesOwn') }, ...GAME_LANGUAGES]}
                onChange={(gameLanguage) => patch({ gameLanguage })}
              />
            </Section>
            <DiscordPane s={s} patch={patch} />
          </>
        ) : null}
        {section === 'cloud' ? (
          <>
            <CloudPane s={s} set={set} onManage={() => openStorePage('/perks#cloud')} />
            {notesAccount(account) ? <NotesSyncSection who={notesAccount(account)!} s={s} patch={patch} /> : null}
            <details id={anchorId('patchbay')} className="group grid">
              <summary className="flex w-fit cursor-pointer list-none items-center gap-1.5 text-[10px] uppercase tracking-wider text-muted-foreground transition-colors hover:text-foreground">
                <ChevronDown className="size-3 transition-transform group-open:rotate-180" aria-hidden />
                {t('settings.page.patchbayYourOwnServers')}
              </summary>
              <div className="grid gap-4 pt-5">
                <PatchbayPane s={s} onSaved={synced} />
              </div>
            </details>
          </>
        ) : null}
        {section === 'devices' ? (
          <>
            <div id={anchorId('phone')} className="grid gap-7">
              <h2 className="text-sm font-bold text-foreground">{t('settings.page.phone')}</h2>
              <PhonePane />
            </div>
            {account.controller ? (
              <div id={anchorId('controller')} className="grid gap-7 border-t border-border pt-7">
                <h2 className="text-sm font-bold text-foreground">{t('game.menu.controller')}</h2>
                <ControllerWelcome onBigPicture={openBigPicture} />
                <ControllerPane />
              </div>
            ) : null}
          </>
        ) : null}
        {section === 'compat' || section === 'runtimes' ? (
          <div id={anchorId('vr')} className="grid gap-7 border-t border-border pt-7">
            <h2 className="text-sm font-bold text-foreground">VR</h2>
            <VrPane s={s} set={set} />
          </div>
        ) : null}
        {section === 'logs' ? (
          <>
            <LogsPane sendReports={s.sendReports} onSendReports={(v) => set('sendReports', v)} />
          <Section title={t('settings.page.kryoToEndpoint')} anchor="kryo-to-endpoint" hint={t('settings.page.endpointHint')}>
            <div className="grid gap-3">
              <label className="grid gap-1.5 text-[10px] uppercase tracking-wider text-muted-foreground">
                {t('settings.page.siteOrigin')}
                <input
                  className={inputCls}
                  type="url"
                  value={endpointDraft}
                  onChange={(e) => setEndpointDraft(e.target.value)}
                  placeholder="https://kryo.to"
                  spellCheck={false}
                />
              </label>
              <p className="text-[10px] leading-relaxed text-muted-foreground">
                {t('settings.page.endpointWarning')}
              </p>
              <Button
                variant="primary"
                size="sm"
                onClick={applyEndpoint}
                disabled={state === 'saving' || endpointDraft.trim() === s.catalogEndpoint}
              >
                {t('settings.page.applyEndpoint')}
              </Button>
            </div>
          </Section>
          </>
        ) : null}
        {section === 'chat' ? <ChatSettingsPanel available={!!account.chat} calls={!!account.voice} /> : null}
        </div>
      </div>
    </div>
  )
}

/**
 * The name you have in games: your K// username, one typed here, or whatever
 * each build came with. The same three choices, in the same control, as a
 * game's Properties (which adds "Same as Settings"). Written into the game's
 * emulator files as it starts (src-tauri player_name.rs).
 */
function PlayerNameSection({ s, patch }: { s: Settings; patch: (p: Partial<Settings>) => void }) {
  const t = useT()
  const [account, setAccount] = useState<string | null>(null)
  /** Custom picked just now: the name field takes the cursor (not when Settings opens on it). */
  const [picked, setPicked] = useState(false)
  useEffect(() => {
    if (isTauri()) void settingsApi.playerAccountName().then(setAccount).catch(() => {})
  }, [])
  return (
    <Section
      title={t('game.properties.inGameName')}
      anchor="in-game-name"
      hint={t('settings.page.inGameNameHint')}
    >
      <div className="grid gap-2">
        <Segmented
          value={s.playerNameMode}
          options={[
            { value: 'account', label: t('game.properties.kUsername') },
            { value: 'custom', label: t('game.properties.custom') },
            { value: 'build', label: t('game.properties.gamesOwn') },
          ]}
          onChange={(v) => {
            setPicked(v === 'custom')
            patch({ playerNameMode: v })
          }}
        />
        {s.playerNameMode === 'custom' ? (
          <input
            className={inputCls}
            autoFocus={picked}
            value={s.playerName}
            maxLength={PLAYER_NAME_MAX}
            placeholder={t('settings.page.yourNameInGames')}
            aria-label={t('settings.page.yourNameInGames')}
            spellCheck={false}
            onChange={(e) => patch({ playerName: e.target.value })}
          />
        ) : s.playerNameMode === 'account' ? (
          <Caption>{account ? t('settings.page.gamesCallYou', { name: account }) : t('settings.page.signInForName')}</Caption>
        ) : null}
      </div>
    </Section>
  )
}

/** Message keys, as in DISPLAY_HINT and PET_HINTS. */
const DISPLAY_NAME: Record<DisplayMode, string> = { auto: 'updates.automatic', compatible: 'settings.page.compatible', full: 'settings.page.full' }

const DISPLAY_HINT: Record<DisplayMode, string> = {
  auto: 'settings.graphics.autoHint',
  compatible: 'settings.graphics.compatibleHint',
  full: 'settings.graphics.fullHint',
}

/**
 * How the Linux build draws its window (src-tauri/src/display_env.rs). Shown
 * only there; takes effect on the next start.
 */
function GraphicsSection({ s, set }: { s: Settings; set: <K extends keyof Settings>(k: K, v: Settings[K]) => void }) {
  const t = useT()
  const state = useDisplayState()
  const [picked, setPicked] = useState<DisplayMode | null>(null)
  const [error, setError] = useState<string | null>(null)
  if (!state) return null
  const mode = picked ?? state.mode
  const choose = (m: DisplayMode) => {
    setError(null)
    void displayApi
      .setMode(m)
      .then(() => setPicked(m))
      .catch((e: unknown) => setError(errorText(e)))
  }
  return (
    <div className="grid gap-3">
      <ChoiceGroup label={t('settings.page.graphics')} anchor="graphics">
        {(['auto', 'compatible', 'full'] as const).map((m) => (
          <Choice key={m} selected={mode === m} label={t(DISPLAY_NAME[m])} hint={t(DISPLAY_HINT[m])} onSelect={() => choose(m)} />
        ))}
      </ChoiceGroup>
      <p className="text-[11px] text-muted-foreground">
        {state.healed ? `${t('settings.graphics.healed')} ` : ''}
        {t('settings.graphics.now', { reason: state.reason })}
        {picked && picked !== state.mode ? ` ${t('settings.graphics.restart')}` : ''}
      </p>
      {/* report-A: Mesa's software renderer, whatever the mode asked for. */}
      {state.drawing === 'cpu' ? (
        <p className="text-[11px] text-foreground">
          {t('settings.graphics.cpu')}
          {state.renderer ? ` ${t('settings.graphics.webgl', { renderer: state.renderer })}` : ''}
        </p>
      ) : null}
      {/* KB-0377: a window that turns black cannot reach this page. Said
          plainly when WebGL did not get the driver on Automatic and NVIDIA. */}
      <p className={state.mayStayBlack ? 'text-[11px] text-foreground' : 'text-[11px] text-muted-foreground'}>
        {state.mayStayBlack ? `${t('settings.graphics.mayStayBlack')} ` : ''}
        <T k="settings.graphics.blackHint" tags={{ flag: () => <code className="select-text">--safe-graphics</code> }} />
      </p>
      {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
      {/* report-A: a moving wall costs the processor on every frame. */}
      <SwitchList label={t('settings.page.motion')} className="mt-4">
        <SwitchRow
          checked={stillBackgrounds(s, state)}
          onChange={(v) => set('stillBackgrounds', v)}
          label={t('settings.page.stillBackgrounds')}
          hint={t('settings.graphics.stillHint')}
        />
      </SwitchList>
    </div>
  )
}

/**
 * The guided screen (library/Bridge.tsx), also under Library > Bridge and in
 * Add a game. Linked to as `storage#bridge`.
 */
function BridgeButton() {
  const t = useT()
  const [open, setOpen] = useState(false)
  return (
    <>
      <Button size="sm" onClick={() => setOpen(true)}>
        <FolderInput className="size-3" />
        {t('shell.toast.openBridge')}
      </Button>
      {open ? <Bridge onClose={() => setOpen(false)} /> : null}
    </>
  )
}

/** kryo.to's words for each mascot (lib/mascot/bus.ts `MASCOT_OPTIONS`). */
const PET_HINTS: Record<PetMascot, string> = {
  telly: 'settings.page.aLittleTeletextTv',
  kubi: 'settings.page.aSoftCube',
  yuki: 'settings.page.anArcticFoxKit',
  blip: 'settings.page.aRoundLittleSlime',
}

/** The mascots' faces need the pixel engine: loaded with the choices, not with the window. */
const MascotIcon = lazy(() => import('@/pet/MascotIcon'))

/** Linux, on a tiling desktop: how to let the pet float (system.rs `pet_desktop_note`). */
function PetDesktopNote() {
  const [note, setNote] = useState<string | null>(null)
  useEffect(() => {
    if (!isTauri()) return
    void call<string | null>('pet_desktop_note').then(setNote).catch(() => setNote(null))
  }, [])
  return note ? <p className="text-xs leading-relaxed text-muted-foreground">{note}</p> : null
}
