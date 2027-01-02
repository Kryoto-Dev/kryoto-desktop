import { memo, useEffect, useRef, useState } from 'react'
import { T, useT } from '@/i18n'
import { useDesign } from '@/lib/design'
import { gameContext } from './context'
import { ChevronDown, CircleHelp, Download, FolderOpen, Glasses, Globe, History, NotebookPen, Pause, Play, Settings2, Square, X } from '@/ui/pixel-icons'
import { PROBLEM_LABEL, problemPath } from '@/lib/game-help'
import { AsciiBar, Button, Caption, Card, CommandLine, Fact, IconButton, iconButtonCls, Floating, Label, MENU_PANEL, MenuButton, MenuList, Stat, useDismiss, type MenuEntry } from '@/ui'
import { fetchCatalogGame, hasChoice, isWindowsHost, latestFor, library, normalEntry, playTarget, startFileTypes, vrKind, waysToPlay, withExecutable, type CatalogGame, type LibraryGame, type UpdateBackup } from '@/lib/library'
import { VrTag } from '@/library/VrTag'
import { isActive, isWorking, phaseOf, progressOf, type Download as DownloadItem } from '@/lib/downloads'
import { pickPath } from '@/lib/pick'
import { useOnline } from '@/lib/online'
import { useSettled } from '@/hooks/useSettled'
import { useLivePlaytime } from '@/hooks/useLivePlaytime'
import { byline, GameBanner } from '@/library/Art'
import { formatLastPlayed, formatPlaytime } from '@/lib/format'
import { errorText, isTauri } from '@/lib/bridge'
import { kdnText } from '@/lib/kdn-text'
import { cn } from '@/lib/utils'
import { AddonsCard } from '@/library/AddonsCard'
import { AntivirusCard } from '@/library/AntivirusCard'
import { AchievementsCard } from '@/library/AchievementsCard'
import { CloudSavesCard } from '@/library/CloudSavesCard'
import { ScreenshotsCard, StoreShots, useShotKey } from '@/library/Screenshots'
import { CommunityOfferCard } from '@/library/CommunityOfferCard'
import { CompatibilityFacts } from '@/library/Compatibility'
import { LibraryWriteups } from '@/library/Writeups'
import { takenLabel } from '@/lib/screenshots'
import { PlayersHere } from '@/library/PlayersHere'
import { STATUSES, STATUS_LABEL, type SavedStatus } from '@/hooks/useSaved'
import { automaticArtwork, bannerLogo } from '@/lib/game-artwork'
import { BranchTag, branchLabel } from '@/library/BranchTag'
import { launcherName } from '@/lib/launchers'
import { DiscordChip } from '@/library/DiscordChip'
import { startsUpdate, updateButton, UpdateFill } from '@/library/UpdateState'
import type { GameUpdate } from '@/lib/game-updates'

/** The library's own words for a game whose folder has gone: Locate and Reinstall are the answer, not Repair. */
export function isMissingFolderError(error: string | null): boolean {
  return !!error && (/folder cannot be found/i.test(error) || /is not there any more/i.test(error))
}

/** A kryo.to game's place on the account's list, on the bar of its page. */
export function ListStatusMenu({ status, onSet }: { status: SavedStatus | null | undefined; onSet: (status: SavedStatus | null) => void }) {
  const t = useT()
  return (
    <MenuButton
      className="kryo-square grid gap-1 text-left"
      trigger={
        <>
          <Caption>{t('shell.menu.libraryOnSite')}</Caption>
          <span className="flex items-center gap-1 text-sm text-foreground">
            {status ? t(STATUS_LABEL[status]) : t('game.menu.addToLibrary')}
            <ChevronDown className="size-3 text-muted-foreground" />
          </span>
        </>
      }
      items={[
        ...STATUSES.map((st) => ({ label: t(STATUS_LABEL[st]), checked: status === st, hint: status === st ? t('game.page.statusNow') : undefined, onSelect: () => onSet(st) })),
        ...(status ? [{ separator: true } as const, { label: t('game.menu.removeFromSaved'), onSelect: () => onSet(null) }] : []),
      ]}
    />
  )
}

/**
 * One game. Its art across the top fading into the page, the logo on it, a
 * white PLAY pill (a blinking RUNNING and STOP while it runs) with the ways to
 * play one press away, time played - and under it what kryo.to says, every way
 * it starts, and the exact command Play will run, which Steam never shows.
 *
 * Checks kryo.to for a newer build on open. With one, Play is Update, which
 * shows its own progress; playing without it is in the button's menu.
 */
export const GamePage = memo(function GamePage({
  game,
  running,
  handingOff = false,
  error,
  onDismissError,
  onRepair,
  onPlay,
  onPlayEntry,
  onPlayVr,
  onStop,
  gearItems,
  onProperties,
  onStorePage,
  onWeb,
  onGetUpdate,
  update = null,
  ownCopy = false,
  onUpdate,
  onPauseUpdate,
  download = null,
  onDownloads,
  onLatest,
  savedStatus,
  onSetStatus,
  onGameChanged,
  onContext,
  onChat,
  copy = null,
}: {
  game: LibraryGame
  /** A second copy of the same game is in the Library: this one's folder (BranchTag's `copyLabel`). */
  copy?: string | null
  running: boolean
  /** Handed to the launcher that keeps it, which has not had long to start it yet (useLibrary). */
  handingOff?: boolean
  error: string | null
  onDismissError: () => void
  onRepair: () => void
  onPlay: () => void
  /** `entry` null is the game's own exe. */
  onPlayEntry: (entry: number | null) => void
  /** "Play in VR" for a game that also plays flat. */
  onPlayVr?: () => void
  onStop: () => void
  gearItems: MenuEntry[]
  onProperties: () => void
  onStorePage: (() => void) | null
  /** Opens a kryo.to page (a path) in the Store view. */
  onWeb?: (path: string) => void
  /** Its files again (Reinstall, a quarantined file, an add-on), wherever kryo.to has them. */
  onGetUpdate: () => void
  /** The update it has or is getting (lib/game-updates.ts). */
  update?: GameUpdate | null
  /** Kryoto's copy can replace the player's own file of the same build. */
  ownCopy?: boolean
  onUpdate?: () => Promise<void>
  onPauseUpdate?: (row: string, pause: boolean) => void
  /** This game's download, when one is going. */
  download?: DownloadItem | null
  onDownloads?: () => void
  /** kryo.to answered what its current build is (null: it has none). */
  onLatest?: (slug: string, latest: string | null) => void
  /** Its status in the account's kryo.to library, when it is a kryo.to game. */
  savedStatus?: SavedStatus | null
  onSetStatus?: (status: SavedStatus | null) => void
  onGameChanged?: (g: LibraryGame) => void
  onContext?: (x: number, y: number) => void
  /** Opens a chat with this account on the Friends page (Playing now, Played, Find players). */
  onChat?: (username: string) => void
}) {
  const [latest, setLatest] = useState<string | null>(null)
  const [exeBusy, setExeBusy] = useState(false)
  const [exeError, setExeError] = useState<string | null>(null)

  // Said on the page, before Play has to find out.
  const [missing, setMissing] = useState(false)
  useEffect(() => {
    let off = false
    setMissing(false)
    if (!game.installDir || game.launcher) return
    library.folderExists(game.installDir).then((there) => !off && setMissing(!there)).catch(() => {})
    return () => {
      off = true
    }
  }, [game.installDir, game.launcher])

  /** `locate`: the game moved, and only where it is changes (its play time stays). */
  async function changeExe(locate = false) {
    setExeError(null)
    const picked = await pickPath({ title: t('game.page.chooseWhatStartsTitle', { title: game.title }), defaultPath: game.installDir, extensions: startFileTypes() }).catch((e: unknown) => {
      setExeError(t('game.page.pickerFailed', { reason: errorText(e) }))
      return null
    })
    if (typeof picked !== 'string') return
    setExeBusy(true)
    try {
      onGameChanged?.(await (locate ? library.relocate(game.id, picked) : library.save(withExecutable(game, picked))))
      if (locate) onDismissError()
    } catch (e) {
      setExeError(errorText(e))
    } finally {
      setExeBusy(false)
    }
  }

  /** "Keep my files", or going back on it. */
  async function keepFiles(keep: boolean) {
    setExeError(null)
    try {
      onGameChanged?.(await library.save({ ...game, keepFiles: keep }))
      onDismissError()
    } catch (e) {
      setExeError(errorText(e))
    }
  }
  const [command, setCommand] = useState<string>('')
  const [modesOpen, setModesOpen] = useState(false)
  const modesRef = useRef<HTMLDivElement | null>(null)
  useDismiss(modesOpen, modesRef, () => setModesOpen(false))

  // What kryo.to says about it now: a newer build, and its current art (the
  // real banner and logo). New art is saved with the game, so it shows
  // straight away next time, and offline.
  const [catalog, setCatalog] = useState<CatalogGame | null>(null)
  const [asked, setAsked] = useState(false)
  const online = useOnline()
  const latestRef = useRef(onLatest)
  latestRef.current = onLatest
  useEffect(() => {
    setCatalog(null)
    setLatest(null)
    setAsked(false)
    if (!online) return setAsked(true)
    let cancelled = false
    if (!game.slug) {
      if (game.cover && game.hero) return setAsked(true)
      void automaticArtwork(game.title).then((art) => {
        if (!cancelled && art) void library.refreshArtwork(game.id, { ...art, cover: game.cover ?? art.cover, hero: game.hero ?? art.hero }).then((g) => onGameChanged?.(g)).catch(() => {})
      }).finally(() => !cancelled && setAsked(true))
      return () => { cancelled = true }
    }
    fetchCatalogGame(game.slug)
      .then((c) => {
        if (cancelled) return
        setCatalog(c)
        setLatest(c.version)
        if (game.slug) latestRef.current?.(game.slug, c.version)
        // The same number (or none): the file decides, and asking costs a request.
        // A copy from the player's own file is never Kryoto's (`latestFor`).
        if ((game.buildSha || game.unverified) && !(c.version && c.version !== (game.version ?? ''))) {
          void latestFor(game, c.version).then((l) => {
            if (cancelled || l === c.version) return
            setLatest(l)
            if (game.slug) latestRef.current?.(game.slug, l)
          })
        }
        // The VR flag kept with the game, so a VR-only one starts its headset
        // even when kryo.to cannot be asked (an older install has none).
        if ((c.vr ?? null) !== (game.vr ?? null)) {
          void library.save({ ...game, vr: c.vr }).then((g) => onGameChanged?.(g)).catch(() => {})
        }
        const art = { hero: c.hero, logo: c.logo, header: c.header, cover: game.cover ?? c.cover }
        if (art.hero !== game.hero || art.logo !== (game.logo ?? null) || art.header !== (game.header ?? null) || art.cover !== game.cover) {
          void library.refreshArtwork(game.id, art).then((g) => onGameChanged?.(g)).catch(() => {})
        }
      })
      .catch(() => {})
      .finally(() => !cancelled && setAsked(true))
    return () => {
      cancelled = true
    }
    // Once per game and connection: saving the art must not fetch again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [game.id, game.slug, online])

  const playtime = useLivePlaytime(game, running)
  const shotKey = useShotKey()
  // Under the bar the page is banners and cards that each ask for their own
  // data: shown together, so none of them lands on top of the others.
  const settled = useSettled(game.id, !asked)
  const shelf = useDesign() === 'shelf'

  const target = playTarget(game)
  const previewEntry = target === 'ask' ? normalEntry(game) : target
  useEffect(() => {
    let alive = true
    library
      .preview(game, previewEntry)
      .then((command) => alive && setCommand(command))
      .catch((e: unknown) => alive && setCommand(errorText(e)))
    return () => {
      alive = false
    }
  }, [game, previewEntry])

  const ways = waysToPlay(game)
  // VR, as kryo.to marks it (Steam's categories). A game that also plays
  // flat gets "Play in VR" beside Play when Steam lists no VR entry of its
  // own; a VR-only game's Play is the VR start.
  const vr = vrKind(catalog?.vr ?? game.vr)
  // Play can take a moment (a look at the account, saves to fetch) before the
  // game counts as running: it shows it heard, for that long and no longer.
  const [starting, setStarting] = useState(false)
  useEffect(() => {
    if (!starting) return
    if (running || error) return setStarting(false)
    const t = window.setTimeout(() => setStarting(false), 8000)
    return () => window.clearTimeout(t)
  }, [starting, running, error])
  // A game Steam (or another launcher) keeps is started by that launcher, which
  // can take a minute or two to bring it up (Preview report #17): the library
  // says it is starting through it meanwhile (useLibrary `handingOff`).
  const keptBy = game.launcher ? launcherName(game.launcher) : null
  const playNow = () => {
    if (!game.launcher && target !== 'ask') setStarting(true)
    onPlay()
  }
  const offerVr = vr === 'vr_supported' && !ways.some((w) => w.vr) && !!onPlayVr
  const choice = hasChoice(game) || offerVr
  const t = useT()
  // A build kept under Properties > Builds is not offered updates.
  const kept = !!game.pinnedVersion && game.pinnedVersion === game.version
  // An update shows its progress on the button; an add-on or a change of DLC,
  // which leave Play as it is, on a line of their own.
  const moving = download && (isActive(download) || download.status === 'paused') ? download : null
  const going = moving && moving.id !== update?.row ? moving : null
  const failed = update && !update.row && download?.status === 'failed' && !download.addon ? download.error : null
  const newBuild = update ? (update.newUpload ? t('updates.newUpload', { version: game.version ?? '' }) : (update.version ?? download?.meta.version ?? null)) : null
  const menu = choice || !!update || ownCopy
  const folderGone = missing || isMissingFolderError(error)
  const problem = error ?? (missing ? t('game.page.cannotFind', { title: game.title }) : null)
  // Left over from a repair: the player may simply want the files as they are.
  const repairStuck = !!error && /a repair was interrupted/i.test(error)
  // An update cut off halfway: finished in Downloads, or by installing it again.
  const half = error ? /stopped halfway, .* (Downloads|Reinstall) to finish it/.exec(error)?.[1] : undefined

  // The download, update and problem notices: under the art in Classic, inside the floating card on Shelf (reference Shelf-Game: the Get panel).
  const notices = (
    <>
      {going ? (
        <Banner>
          {/* In Shelf's card the caption says what it is; the 32-cell bar needs the width. */}
          {shelf ? null : <Download className="size-4 shrink-0" />}
          <button type="button" onClick={onDownloads} className="kryo-square grid grow gap-1.5 text-left" title={t('game.page.openDownloads')}>
            <Caption>
              {going.status === 'paused' ? t('downloads.preloads.paused') : phaseOf(t, going)}
              {going.meta.version ? ` ${t('downloads.meta.build', { version: going.meta.version })}` : ''}
            </Caption>
            <AsciiBar fraction={progressOf(going)} cells={shelf ? 32 : 24} />
          </button>
        </Banner>
      ) : failed ? (
        <Banner tone="bad">
          <span className="grow text-xs">{t('updates.failed', { reason: failed })}</span>
          <Button size="sm" variant="ghost" onClick={onDownloads}>
            {t('updates.showDownloads')}
          </Button>
        </Banner>
      ) : null}
      {problem ? (
        <Banner tone="bad">
          <span className="grow text-xs">
            {kdnText(t, problem)}
            {folderGone ? <span className="block text-muted-foreground">{t('game.page.movedIt')}</span> : null}
            {repairStuck ? <span className="block text-muted-foreground">{t('game.page.changedYourself')}</span> : null}
          </span>
          {/* A folder that has gone (moved, deleted, a drive unplugged) is not
              something Repair can fix: the game is found again, or fetched again. */}
          {folderGone ? (
            <>
              <Button size="sm" variant="outline" disabled={running || exeBusy} onClick={() => changeExe(true)}>
                <FolderOpen className="size-3" />
                {t('game.page.locate')}
              </Button>
              {game.slug ? (
                <Button size="sm" variant="primary" disabled={running} onClick={onGetUpdate}>
                  <Download className="size-3" />
                  {t('game.page.reinstall')}
                </Button>
              ) : null}
            </>
          ) : half ? (
            <Button size="sm" variant="primary" disabled={running} onClick={half === 'Downloads' ? onDownloads : onGetUpdate}>
              {half === 'Downloads' ? t('updates.showDownloads') : t('game.page.reinstall')}
            </Button>
          ) : game.keepFiles ? null : (
            <>
              {repairStuck ? <Button size="sm" variant="primary" disabled={running} onClick={() => keepFiles(true)}>{t('game.page.keepMyFiles')}</Button> : null}
              {/* A release the auto-fixer cannot fix offers its own notice, not Repair game (lib/autofix.ts). */}
              {catalog?.noAutofix ? (
                <span className="block w-full text-xs text-muted-foreground">
                  {catalog.noAutofix.notice}
                  {catalog.noAutofix.reason ? ` ${t('game.page.whyReason', { reason: catalog.noAutofix.reason })}` : null}
                </span>
              ) : (
                <Button size="sm" variant="outline" disabled={running} onClick={onRepair}>{t('game.page.repairGame')}</Button>
              )}
            </>
          )}
          {game.slug && onWeb && !folderGone ? (
            <Button size="sm" variant="ghost" onClick={() => onWeb(problemPath(game.slug!))}>
              {t('game.page.getHelp')}
            </Button>
          ) : null}
          {error ? (
            <IconButton label={t('shell.sites.dismiss')} onClick={onDismissError} className="size-7">
              <X className="size-3.5" />
            </IconButton>
          ) : null}
        </Banner>
      ) : null}
    </>
  )

  return (
    <section aria-label={game.title} className="kryo-view-in min-h-0 grow overflow-auto" {...gameContext(onContext)}>
      <GameBanner
        title={game.title}
        adult={game.nsfw}
        caption={
          branchLabel(game.steamBranch, game.title) || copy || vr || game.launcher ? (
            <span className="flex gap-1.5 justify-self-start">
              <BranchTag branch={game.steamBranch} launcher={game.launcher} title={game.title} copy={copy} className="px-2 py-1 text-[10px]" />
              <VrTag vr={vr} />
            </span>
          ) : undefined
        }
        // Art saved before kryo.to resolved it (no header on record) waits for
        // the answer, so the banner does not show a guess and then swap.
        pending={!game.customHero && !asked && game.header === undefined}
        // An update or repair download on its way: the banner thaws with it, as the Catalog page's does.
        subtitle={byline(game.developer ?? catalog?.developer, catalog?.year)}
        chips={catalog?.genres}
        thaw={moving ? progressOf(moving) : undefined}
        thawing={moving ? isWorking(moving) : false}
        banners={[game.customHero, catalog?.hero ?? game.hero, ...(catalog?.screenshots.slice(0, 1) ?? []), catalog?.header ?? game.header, game.customCover, game.cover]}
        logo={bannerLogo(game, catalog ? catalog.logo : game.logo)}
      />

      <div className="k-action kryo-radius relative z-10 mx-6 -mt-2 flex flex-wrap items-center gap-6 border border-border bg-card/90 p-4 backdrop-blur">
        {running ? (
          <div className="flex items-center gap-3">
            <Button variant="outline" size="lg" onClick={onStop} className="border-foreground text-foreground">
              <Square className="size-3.5 fill-current" />
              {t('game.menu.stop')}
            </Button>
            <span className="grid gap-1">
              <span className="flex items-center gap-2 text-[10px] font-bold uppercase tracking-[0.25em] text-success">
                <span className="k-live kryo-blink size-2 rounded-full bg-success" />
                {t('shell.menu.running')}
              </span>
              {/* The screenshot key, where the game is running (library/Screenshots.tsx). */}
              {isWindowsHost() && !game.launcher ? <span className="text-[10px] text-muted-foreground">{t('game.page.takesScreenshot', { shortcut: shotKey })}</span> : null}
            </span>
          </div>
        ) : (
          <div ref={modesRef} className="relative flex">
            <Button
              variant="primary"
              size="lg"
              busy={starting || handingOff}
              onClick={() => {
                if (update) return startsUpdate(update) ? onUpdate?.() : onDownloads?.()
                playNow()
              }}
              className={cn('relative overflow-hidden tabular-nums', menu && 'pr-6')}
              style={menu ? { borderTopRightRadius: 0, borderBottomRightRadius: 0 } : undefined}
            >
              {update ? (
                <>
                  <UpdateFill update={update} />
                  {update.state === 'paused' ? <Pause className="size-4" /> : <Download className="size-4" />}
                  {updateButton(t, update)}
                </>
              ) : (
                <>
                  {vr === 'vr_only' ? <Glasses className="size-4" /> : <Play className="size-4 fill-current" />}
                  {vr === 'vr_only' ? t('game.vr.play') : t('game.menu.play')}
                </>
              )}
            </Button>
            {menu ? (
              <>
                <button
                  type="button"
                  aria-label={t('game.page.waysToPlay')}
                  aria-expanded={modesOpen}
                  onClick={() => setModesOpen((o) => !o)}
                  className="kryo-square grid w-11 place-items-center border-l border-primary-foreground/20 bg-primary text-primary-foreground transition-opacity hover:opacity-90"
                  style={{ borderTopRightRadius: 'var(--kryo-radius-pill)', borderBottomRightRadius: 'var(--kryo-radius-pill)' }}
                >
                  <ChevronDown className="size-4" />
                </button>
                {modesOpen ? (
                  <Floating role="menu" anchor={() => modesRef.current?.getBoundingClientRect()} gap={8} className={cn(MENU_PANEL, 'min-w-72')}>
                    <MenuList
                      onDone={() => setModesOpen(false)}
                      items={[
                        ...(update
                          ? [
                              { label: t('updates.playWithout'), icon: <Play />, onSelect: playNow },
                              ...(update.row
                                ? [
                                    update.state === 'paused'
                                      ? { label: t('updates.resume'), icon: <Download />, onSelect: () => onPauseUpdate?.(update.row!, false) }
                                      : { label: t('updates.pause'), icon: <Pause />, onSelect: () => onPauseUpdate?.(update.row!, true) },
                                    { label: t('updates.showDownloads'), icon: <Download />, onSelect: () => onDownloads?.() },
                                  ]
                                : []),
                            ]
                          : []),
                        ...(ownCopy && !update ? [{ label: t('updates.getOurs'), icon: <Download />, onSelect: () => void onUpdate?.() }] : []),
                        ...(choice ? [{ heading: t('game.menu.playAs') }] : []),
                        ...(choice ? ways : []).map((w) => ({
                          label: w.label,
                          icon: w.vr ? <Glasses /> : <Play />,
                          hint: target === w.entry ? 'default' : w.args || undefined,
                          onSelect: () => onPlayEntry(w.entry),
                        })),
                        ...(offerVr ? [{ label: t('game.vr.play'), icon: <Glasses />, hint: t('game.vr.hint'), onSelect: () => onPlayVr?.() }] : []),
                      ]}
                    />
                  </Floating>
                ) : null}
              </>
            ) : null}
            {handingOff && keptBy ? (
              <span role="status" className="ml-3 self-center text-[11px] leading-snug text-muted-foreground">
                {t('game.page.startingThrough', { launcher: keptBy })}
                <br />
                {t('game.page.itCanTakeAMinute')}
              </span>
            ) : null}
          </div>
        )}

        <dl className="flex flex-wrap gap-x-8 gap-y-3">
          {newBuild ? <Stat label={t('updates.fact')} value={newBuild} /> : null}
          <Stat label={t('common.sortLastPlayed')} value={running ? t('game.page.now') : formatLastPlayed(t, game.lastPlayed)} />
          <Stat label={t('game.page.playTime')} value={formatPlaytime(t, playtime)} />
          {shelf && catalog?.size ? <Stat label={t('game.page.size')} value={catalog.size} /> : null}
          {choice ? (
            <Stat
              label={t('game.page.startsAs')}
              value={
                target === 'ask'
                  ? t('game.page.asksEachTime')
                  : ways.find((w) => w.entry === target)?.label ?? t('game.menu.play')
              }
            />
          ) : null}
        </dl>

        <DiscordChip id={game.id} stat />

        {onSetStatus && game.slug ? <ListStatusMenu status={savedStatus} onSet={onSetStatus} /> : null}

        <div className="ml-auto flex gap-2">
          {/* What you thought of it, on its kryo.to page: the Store opens with the editor. */}
          {onWeb && game.slug ? (
            <IconButton label={t('game.page.writeItUp')} onClick={() => onWeb(`/game/${encodeURIComponent(game.slug!)}#write-up`)}>
              <NotebookPen className="size-4" />
            </IconButton>
          ) : null}
          {onStorePage ? (
            <IconButton label={t('game.menu.storePage')} onClick={onStorePage}>
              <Globe className="size-4" />
            </IconButton>
          ) : null}
          <IconButton label={t('game.menu.openFolder')} onClick={() => void library.openFolder(game.installDir)}>
            <FolderOpen className="size-4" />
          </IconButton>
          <MenuButton label={t('game.page.manage')} align="right" className={iconButtonCls} trigger={<Settings2 className="size-4" />} items={gearItems} />
        </div>
        {shelf ? <div className="k-action__notices grid basis-full gap-3 empty:hidden">{notices}</div> : null}
      </div>

      <div className={cn('transition-opacity duration-150', !settled && 'opacity-0')}>
      {shelf ? null : notices}
      {/* kryo.to did not answer: what this page says about the game is the Kryoto Nodes' copy (lib/node-catalog.ts). */}
      {catalog?.copyOf ? (
        <p role="status" className="k-banner kryo-radius mx-6 mt-3 border border-border bg-card px-3 py-2 text-xs text-muted-foreground">
          {t('shell.copy.line', { time: takenLabel(catalog.copyOf) })}
        </p>
      ) : null}

      {!moving && game.slug ? <UndoUpdate key={(game.kdnParts ?? []).join()} slug={game.slug} version={game.version ?? null} running={running} onDone={() => onGameChanged?.(game)} /> : null}

      <div className="k-game-cols grid items-start gap-4 p-6 lg:grid-cols-[minmax(0,1fr)_320px] [&>*]:min-w-0">
        <div className="grid gap-4">
          {game.short ? (
            <Card>
              <Label className="mb-3">{t('shell.about.title')}</Label>
              <p className="text-sm leading-relaxed text-muted-foreground">{game.short}</p>
              {game.slug && onWeb ? <LibraryWriteups slug={game.slug} onWeb={onWeb} /> : null}
            </Card>
          ) : game.slug && onWeb ? (
            <LibraryWriteups slug={game.slug} onWeb={onWeb} own />
          ) : null}
          {catalog ? <StoreShots key={game.id} card title={game.title} urls={catalog.screenshots} adult={game.nsfw || catalog.nsfw} /> : null}
          {game.slug && onWeb ? <PlayersHere slug={game.slug} onWeb={onWeb} onChat={onChat} /> : null}
          <AntivirusCard game={game} running={running} error={error} onGetFiles={onGetUpdate} />
          <AddonsCard game={game} onGet={onGetUpdate} onChanged={(g) => onGameChanged?.(g)} />
          <AchievementsCard game={game} running={running} />
          <CloudSavesCard game={game} running={running} />
          <ScreenshotsCard game={game} running={running} />
          {game.keepFiles ? null : <CommunityOfferCard game={game} running={running} />}
        </div>
        <Card className="grid gap-3">
          <Label>{t('game.page.info')}</Label>
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-xs">
            {game.developer ? <Fact k={t('game.page.developer')} v={game.developer} /> : null}
            {game.source ? <Fact k={t('game.page.release')} v={game.source} /> : null}
            {game.version || game.unverified ? (
              <Fact
                k={t('game.page.build')}
                v={[
                  kept
                    ? latest && latest !== game.version
                      ? t('game.page.versionKeptBehind', { version: game.version ?? '', latest })
                      : t('game.page.versionKept', { version: game.version ?? '' })
                    : game.version,
                  // Installed from the player's own file that matched nothing kryo.to lists.
                  game.unverified ? t('game.page.unverified') : null,
                ].filter(Boolean).join(', ')}
              />
            ) : null}
            <Fact k={t('game.page.folder')} v={game.installDir} mono />
            {/* The file Play starts, changeable right here: a release can name
                the wrong one, and the game then only starts from its folder. */}
            {game.launcher ? (
              <Fact k={t('game.page.startsIn')} v={launcherName(game.launcher) ?? ''} />
            ) : (
              <>
                <dt className="text-[10px] uppercase tracking-wider text-muted-foreground">{t('game.page.starts')}</dt>
                <dd className="m-0 flex min-w-0 items-center gap-2">
                  <span className="kryo-ascii-art min-w-0 select-text break-all text-[11px] text-foreground/90">{game.executable || t('game.page.noneSet')}</span>
                  {isTauri() ? (
                    <Button size="sm" variant="ghost" disabled={running || exeBusy} onClick={() => changeExe()}>
                      {t('game.page.change')}
                    </Button>
                  ) : null}
                </dd>
              </>
            )}
            {game.launchOptions ? <Fact k={t('game.page.options')} v={game.launchOptions} mono /> : null}
            {game.keepFiles ? (
              <>
                <dt className="text-[10px] uppercase tracking-wider text-muted-foreground">{t('shell.previewReport.files')}</dt>
                <dd className="m-0 flex min-w-0 items-center gap-2">
                  <span className="min-w-0 text-foreground/90">{t('game.page.yourOwnNoUpdates')}</span>
                  <Button size="sm" variant="ghost" disabled={running} onClick={() => keepFiles(false)}>
                    {t('common.undo')}
                  </Button>
                </dd>
              </>
            ) : null}
          </dl>
          {exeError ? <p className="text-[11px] text-destructive">{exeError}</p> : null}
          {game.slug && onWeb ? <CompatibilityFacts slug={game.slug} onWeb={onWeb} /> : null}
          {/* kryo.to's help for this game, with it filled in: a broken game is
              reported from where it broke, not from the site (F4). */}
          {game.slug && onWeb ? (
            <Button size="sm" variant="ghost" className="w-fit" onClick={() => onWeb(problemPath(game.slug!))}>
              <CircleHelp className="size-3" />
              {t(PROBLEM_LABEL)}
            </Button>
          ) : null}
          {/* What Play starts, for when a game will not: there when it is
              wanted, folded away when it is not. The Store page and the ways
              to play are in the bar above (the globe, and Play's own menu). */}
          <details className="group border-t border-border pt-3">
            <summary className="flex cursor-pointer list-none items-center justify-between text-[10px] uppercase tracking-wider text-muted-foreground transition-colors hover:text-foreground">
              {t('game.page.launchCommand')}
              <ChevronDown className="size-3 transition-transform group-open:rotate-180" />
            </summary>
            <div className="mt-2 grid gap-2">
              <CommandLine text={command || '...'} />
              <Button size="sm" variant="ghost" className="w-fit" onClick={onProperties}>
                {t('game.page.changeItInProperties')}
              </Button>
            </div>
          </details>
        </Card>
      </div>
      </div>
    </section>
  )
})

/**
 * After an update with a backup (Settings > Downloads > Game updates): the way
 * back to the build before it, for as long as the copies are kept. Only while
 * the installed build is the one that update brought.
 */
function UndoUpdate({ slug, version, running, onDone }: { slug: string; version: string | null; running: boolean; onDone: () => void }) {
  const t = useT()
  const [backup, setBackup] = useState<UpdateBackup | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    let cancelled = false
    library.updateBackup(slug).then((b) => !cancelled && setBackup(b)).catch(() => {})
    return () => {
      cancelled = true
    }
  }, [slug, version])
  if (!backup || backup.state !== 'applied' || backup.to_version !== version) return null
  async function undo() {
    setBusy(true)
    setError(null)
    try {
      await library.undoUpdate(slug)
      setBackup(null)
      onDone()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Banner>
      <History className="size-4 shrink-0" />
      <span className="grow text-xs">
        {backup.parts ? (
          t('kdn.parts.undone')
        ) : (
          <T k="updates.undo.body" vars={{ version: backup.to_version }} tags={{ b: (c) => <b className="text-foreground">{c}</b> }} />
        )}
        {error ? <span className="block text-destructive">{error}</span> : null}
      </span>
      <Button size="sm" variant="outline" disabled={busy || running} onClick={() => undo()}>
        {busy ? t('updates.undo.busy') : backup.parts ? t('common.undo') : backup.from_version ? t('updates.undo.backTo', { version: backup.from_version }) : t('updates.undo.button')}
      </Button>
    </Banner>
  )
}

function Banner({ children, tone = 'info' }: { children: React.ReactNode; tone?: 'info' | 'bad' }) {
  return (
    <div
      role={tone === 'bad' ? 'alert' : undefined}
      className={cn(
        'k-banner kryo-radius mx-6 mt-4 flex items-center gap-3 border p-3 pl-4',
        tone === 'bad' ? 'border-destructive/50 text-destructive' : 'border-foreground/30 text-muted-foreground',
      )}
    >
      {children}
    </div>
  )
}
