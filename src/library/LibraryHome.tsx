import { memo, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { gameContext } from './context'
import { ChevronDown, ChevronLeft, ChevronRight, Download as DownloadIcon, HardDrive, Play, Square } from '@/ui/pixel-icons'
import { openSettingsSection } from '@/lib/window'
import { Button, Check, Label, MenuButton, Segmented } from '@/ui'
import { T, useI18n, useT } from '@/i18n'
import { capsulesFor, type LibraryGame } from '@/lib/library'
import { formatLastPlayed, formatPlaytime } from '@/lib/format'
import { formatBytes, isActive, isWorking, progressOf, type Download } from '@/lib/downloads'
import { useHideAdult } from '@/lib/adult'
import { STATUSES, STATUS_LABEL, isPlayStatus, useAdultFlags, type SavedEntry, type SavedStatus } from '@/hooks/useSaved'
import { useDiskSizes } from '@/hooks/useDiskSizes'
import { usePersisted } from '@/hooks/usePersisted'
import { useLivePlaytime } from '@/hooks/useLivePlaytime'
import { Art } from '@/library/Art'
import { coverFor, heroFor } from '@/lib/game-artwork'
import { cn } from '@/lib/utils'
import { BranchTag, copyLabel } from '@/library/BranchTag'
import { VrTag } from '@/library/VrTag'
import { launcherName } from '@/lib/launchers'
import { updateButton, UpdateFill, UpdatePill, updateState } from '@/library/UpdateState'
import type { GameUpdate } from '@/lib/game-updates'

/** A small Stop for a game that is running, where a card or row has no room for the big one. */
export function StopChip({ game, onStop, className }: { game: LibraryGame; onStop: (game: LibraryGame) => void; className?: string }) {
  const t = useT()
  return (
    <button
      type="button"
      aria-label={t('library.sidebar.stopTitle', { title: game.title })}
      title={t('game.menu.stop')}
      onClick={() => onStop(game)}
      className={cn(
        'kryo-pill grid size-7 place-items-center bg-background/90 text-foreground transition-colors hover:bg-foreground hover:text-background',
        className,
      )}
    >
      <Square className="size-3 fill-current" />
    </button>
  )
}

/** A game's time played, counting up while it runs. */
function LivePlaytime({ game, running }: { game: LibraryGame; running: boolean }) {
  const t = useT()
  return <>{formatPlaytime(t, useLivePlaytime(game, running))}</>
}

type Sort = 'alpha' | 'recent' | 'playtime' | 'added' | 'size'

/** Each way to sort, as a message's key. */
const SORTS: Record<Sort, string> = {
  alpha: 'common.sortAZ',
  recent: 'common.sortLastPlayed',
  playtime: 'library.home.hoursPlayed',
  added: 'common.sortRecentlyAdded',
  size: 'library.home.sizeOnDisk',
}
const isSort = (v: string): v is Sort => v in SORTS
const isAwaySort = (v: string): v is 'alpha' | 'added' => v === 'alpha' || v === 'added'

type Filter = 'all' | SavedStatus
const isFilter = (v: string): v is Filter => v === 'all' || (STATUSES as string[]).includes(v)
const isFlag = (v: string): v is 'on' | 'off' => v === 'on' || v === 'off'

/**
 * Library home. The game you played last, big, one press from Play - then
 * Steam's Recent shelf and every game as a poster grid with Play on hover.
 *
 * Above the grid, the statuses the account gives games on kryo.to (Playing,
 * Plan to Play, On Hold...) filter it, and under them "Show games not on this
 * PC" adds the account's games that are not installed here, one press from
 * Install. "All" means every game they play, so "Not interested" stays out of
 * it unless picked.
 */
const EMPTY_SET = new Set<string>()
const NO_UPDATES: ReadonlyMap<string, GameUpdate> = new Map()
const EMPTY_SAVED: SavedEntry[] = []
const EMPTY_SLUGS: string[] = []
const EMPTY_DOWNLOADS: Download[] = []

export const LibraryHome = memo(function LibraryHome({
  games,
  running,
  handingOff = EMPTY_SET,
  onOpen,
  onPlay,
  updates = NO_UPDATES,
  onStop,
  onContext,
  saved = EMPTY_SAVED,
  hiddenSlugs = EMPTY_SLUGS,
  downloads = EMPTY_DOWNLOADS,
  onCatalogGame,
  onInstall,
  onSavedContext,
}: {
  games: LibraryGame[]
  running: Set<string>
  /** Games handed to the launcher that keeps them, not long ago (useLibrary). */
  handingOff?: Set<string>
  onOpen: (id: string) => void
  /** A game's main button: Play, or its update when it has one. */
  onPlay: (game: LibraryGame) => void
  /** By game id (lib/game-updates.ts). */
  updates?: ReadonlyMap<string, GameUpdate>
  onStop: (game: LibraryGame) => void
  onContext: (game: LibraryGame, x: number, y: number) => void
  /** The account's games on kryo.to, with their status. Empty for a guest. */
  saved?: SavedEntry[]
  /** The games the account hid: never in the "not on this PC" part. */
  hiddenSlugs?: string[]
  downloads?: Download[]
  /** Open a game that is not on this PC (its page in the Library). */
  onCatalogGame?: (slug: string) => void
  /** Install a game that is not on this PC. */
  onInstall?: (slug: string) => void
  onSavedContext?: (entry: SavedEntry, x: number, y: number) => void
}) {
  const [sort, setSort] = usePersisted<Sort>('kryoto.library.sort', 'alpha', isSort)
  const [picked, setFilter] = usePersisted<Filter>('kryoto.library.filter', 'all', isFilter)
  const [notHere, setNotHere] = usePersisted<'on' | 'off'>('kryoto.library.notHere', 'off', isFlag)
  const elsewhere = notHere === 'on'
  // Games not on this PC have no size or play time here: by name, or newest on the list first.
  const [awaySort, setAwaySort] = usePersisted<'alpha' | 'added'>('kryoto.library.awaySort', 'alpha', isAwaySort)
  const { t } = useI18n()
  const statusOf = useMemo(() => new Map(saved.map((e) => [e.slug, e.status])), [saved])
  const here = useMemo(() => new Set(games.map((g) => g.slug).filter(Boolean)), [games])
  const hidden = useMemo(() => new Set(hiddenSlugs), [hiddenSlugs])
  const hideAdult = useHideAdult()
  // The account's games that are not installed here, minus the hidden ones.
  const away = useMemo(() => saved.filter((e) => !here.has(e.slug) && !hidden.has(e.slug)), [saved, here, hidden])
  const isAdult = useAdultFlags(useMemo(() => (elsewhere ? away.map((e) => e.slug) : []), [elsewhere, away]))
  // Hiding adult games on kryo.to keeps the ones not installed here out too.
  const awayListed = useMemo(() => (elsewhere ? away.filter((e) => !hideAdult || !isAdult(e.slug)) : []), [elsewhere, away, hideAdult, isAdult])
  const inFilter = (status: SavedStatus | undefined, f: Filter) => (f === 'all' ? !status || isPlayStatus(status) : status === f)
  const used = useMemo(() => STATUSES.filter((st) => saved.some((e) => e.status === st)), [saved])
  // A remembered status nobody has any more falls back to All.
  const filter: Filter = picked === 'all' || used.includes(picked) ? picked : 'all'
  // Every installed game is under All, whatever its status.
  const shown = useMemo(() => (filter === 'all' ? games : games.filter((g) => g.slug && statusOf.get(g.slug) === filter)), [games, filter, statusOf])
  const filterOptions = useMemo(() => {
    const count = (f: Filter) =>
      (f === 'all' ? games.length : games.filter((g) => g.slug && statusOf.get(g.slug) === f).length) + awayListed.filter((e) => inFilter(e.status, f)).length
    return [
      { value: 'all' as Filter, label: t('library.home.allCount', { count: count('all') }) },
      ...used.map((st) => ({ value: st as Filter, label: `${t(STATUS_LABEL[st])} · ${count(st)}` })),
    ]
  }, [games, statusOf, awayListed, used, t])
  const awayShown = useMemo(
    () =>
      awayListed
        .filter((e) => inFilter(e.status, filter))
        .sort((a, b) => (awaySort === 'added' ? b.updatedAt.localeCompare(a.updatedAt) : 0) || a.title.localeCompare(b.title, undefined, { sensitivity: 'base' })),
    [awayListed, filter, awaySort],
  )
  const { sizes, measuring } = useDiskSizes(shown, sort === 'size')
  const recent = useMemo(
    () => games.filter((g) => g.lastPlayed).sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0)),
    [games],
  )
  // Sizes arrive one game at a time. The grid waits for the last of them and
  // moves once, instead of reshuffling under the pointer with every answer.
  const settledSizes = useRef(sizes)
  if (!measuring) settledSizes.current = sizes
  const orderBy = settledSizes.current
  const sorted = useMemo(() => {
    const list = shown.slice()
    if (sort === 'alpha' || (sort === 'size' && !Object.keys(orderBy).length)) list.sort((a, b) => a.title.localeCompare(b.title, undefined, { sensitivity: 'base' }))
    if (sort === 'recent') list.sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0))
    if (sort === 'playtime') list.sort((a, b) => b.playtimeSeconds - a.playtimeSeconds)
    if (sort === 'added') list.sort((a, b) => b.addedAt - a.addedAt)
    // Heaviest first; a game not measured yet, or with no folder, goes last.
    if (sort === 'size') list.sort((a, b) => (orderBy[b.id]?.bytes ?? 0) - (orderBy[a.id]?.bytes ?? 0) || a.title.localeCompare(b.title, undefined, { sensitivity: 'base' }))
    return list
  }, [shown, sort, orderBy])
  // A status picked is what they came for: its games come first, without the Continue and Recent rows.
  const last = filter === 'all' ? recent[0] : undefined
  const lastUpdate = last ? updates.get(last.id) : undefined
  const ctx = (g: LibraryGame) => gameContext((x, y) => onContext(g, x, y))

  return (
    <div className="kryo-view-in grid min-h-0 grow content-start gap-8 overflow-auto p-6">
      {saved.length ? (
        <div className="grid gap-3">
          <Segmented
            label={t('library.home.byStatus')}
            value={filter}
            options={filterOptions}
            onChange={setFilter}
          />
          <Check checked={elsewhere} onChange={(on) => setNotHere(on ? 'on' : 'off')} label={away.length ? t('library.home.showAwayCount', { count: away.length }) : t('library.home.showAway')} />
        </div>
      ) : null}

      {last ? (
        <section
          {...ctx(last)}
          className="kryo-radius kryo-in relative h-64 overflow-hidden border border-border bg-card"
        >
          <Art adult={last.nsfw} src={heroFor(last)} fallback={[last.header, coverFor(last)]} title="" className="absolute inset-0 size-full object-cover" />
          <div className="hero-side absolute inset-0" />
          <div className="relative flex h-full flex-col justify-end gap-3 p-7">
            <span className="text-[10px] uppercase tracking-[0.25em] text-foreground">
              {running.has(last.id) ? t('friends.invitePicker.playing') : handingOff.has(last.id) ? t('library.home.startingThrough', { launcher: launcherName(last.launcher ?? '') ?? '' }) : t('library.home.continueWhen', { when: formatLastPlayed(t, last.lastPlayed) })}
            </span>
            <span className="flex gap-1.5 empty:hidden">
              <BranchTag branch={last.steamBranch} launcher={last.launcher} title={last.title} copy={copyLabel(last, games)} className="px-2 py-1 text-[10px]" />
            </span>
            <button type="button" onClick={() => onOpen(last.id)} className="kryo-square w-fit text-left">
              <h1 className="max-w-xl text-3xl font-bold leading-tight text-foreground">{last.title}</h1>
            </button>
            <div className="flex items-center gap-3">
              {running.has(last.id) ? (
                <Button variant="outline" size="lg" onClick={() => onStop(last)} className="border-foreground text-foreground">
                  <Square className="size-3.5 fill-current" />
                  {t('game.menu.stop')}
                </Button>
              ) : (
                <Button variant="primary" size="lg" busy={handingOff.has(last.id)} onClick={() => onPlay(last)} className="relative overflow-hidden tabular-nums">
                  {lastUpdate ? <UpdateFill update={lastUpdate} /> : null}
                  {lastUpdate ? <DownloadIcon className="size-4" /> : <Play className="size-4 fill-current" />}
                  {lastUpdate ? updateButton(t, lastUpdate) : t('game.menu.play')}
                </Button>
              )}
              <span className="text-[10px] uppercase tracking-wider text-foreground">
                {last.playtimeSeconds || running.has(last.id) ? (
                  <T k="library.home.timePlayed" tags={{ time: () => <LivePlaytime game={last} running={running.has(last.id)} /> }} />
                ) : (
                  t('library.home.notPlayed')
                )}
              </span>
            </div>
          </div>
        </section>
      ) : null}

      {filter === 'all' && recent.length > 1 ? (
        <section className="grid min-w-0 gap-3">
          <Label>{t('shell.search.recent')}</Label>
          {/* Capped: with one or two recent games a `1fr` card filled the whole width at 460:215 and dwarfed the page (KB-0021).
              Room on every side (p-2, taken back by -m-2): a scroller cuts off what
              sticks out, so a lifted card's top and the controller's ring were cut. */}
          <SideScroller count={recent.length} className="grid auto-cols-[minmax(260px,360px)] grid-flow-col justify-start gap-3 -m-2 overflow-x-auto p-2 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
            {recent.slice(1, 7).map((g) => (
              <div key={g.id} className="group/lift relative">
              <button
                type="button"
                onClick={() => onOpen(g.id)}
                onDoubleClick={() => onPlay(g)}
                {...ctx(g)}
                className="kryo-radius group grid w-full overflow-hidden border border-border bg-card text-left transition-[transform,border-color] duration-200 group-hover/lift:-translate-y-0.5 group-hover/lift:border-foreground/50 group-focus-within/lift:-translate-y-0.5 group-focus-within/lift:border-foreground/50"
              >
                <Art adult={g.nsfw} src={capsulesFor(g)[0]} fallback={capsulesFor(g).slice(1)} title={g.title} className="aspect-[460/215] w-full object-cover" />
                <span className="grid gap-0.5 px-3 py-2.5">
                  <span className="flex min-w-0 items-center gap-1.5">
                    <span className="truncate text-xs font-bold text-foreground">{g.title}</span>
                    <BranchTag branch={g.steamBranch} launcher={g.launcher} title={g.title} copy={copyLabel(g, games)} />
                  </span>
                  <span className="text-[10px] uppercase tracking-wider text-muted-foreground">
                    {running.has(g.id) ? <T k="library.home.runningTime" tags={{ time: () => <LivePlaytime game={g} running /> }} /> : g.playtimeSeconds ? `${formatLastPlayed(t, g.lastPlayed)} · ${formatPlaytime(t, g.playtimeSeconds)}` : formatLastPlayed(t, g.lastPlayed)}
                  </span>
                </span>
              </button>
              {running.has(g.id) ? <StopChip game={g} onStop={onStop} className="absolute right-2 top-2" /> : <UpdatePill update={updates.get(g.id)} className="absolute left-2 top-2" />}
              </div>
            ))}
          </SideScroller>
        </section>
      ) : null}

      <section className="grid min-w-0 gap-3">
        <div className="flex items-center gap-3">
          <Label>
            {elsewhere ? t('shell.search.onThisPc') : filter === 'all' ? t('library.home.allGames') : t(STATUS_LABEL[filter])} · {shown.length}
          </Label>
          {sort === 'size' && measuring > 0 ? <span className="text-[10px] uppercase tracking-wider text-muted-foreground">{t('library.home.measuring', { count: measuring })}</span> : null}
          <span className="h-px grow bg-border" />
          {/* The drives, their free space and the folders' tools, a press from the games on them (abraxas.777). */}
          <button
            type="button"
            onClick={() => openSettingsSection('storage')}
            className="kryo-pill flex h-7 items-center gap-1.5 border border-border px-3 text-[10px] uppercase tracking-wider text-muted-foreground hover:text-foreground"
          >
            <HardDrive className="size-3" aria-hidden />
            {t('shell.settings.storage')}
          </button>
          <MenuButton
            align="right"
            className="kryo-pill flex h-7 items-center gap-1.5 border border-border px-3 text-[10px] uppercase tracking-wider text-muted-foreground hover:text-foreground"
            trigger={
              <>
                {t(SORTS[sort])}
                <ChevronDown className="size-3" />
              </>
            }
            items={(Object.keys(SORTS) as Sort[]).map((s) => ({ label: t(SORTS[s]), onSelect: () => setSort(s) }))}
          />
        </div>
        <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-4">
          {sorted.map((g) => (
            // The card lifts on hover; the hover is the cell's, which does not
            // move, so a pointer just under a lifted card keeps it up instead of
            // dropping and lifting it again and again (KB-0290).
            <div key={g.id} className="group/lift">
            <div
              {...ctx(g)}
              className="kryo-radius group relative aspect-[2/3] overflow-hidden border border-border bg-card transition-[transform,border-color] duration-200 group-hover/lift:-translate-y-1 group-hover/lift:border-foreground/60 group-focus-within/lift:-translate-y-1 group-focus-within/lift:border-foreground/60"
            >
              <button type="button" onClick={() => onOpen(g.id)} className="kryo-square absolute inset-0" aria-label={t('downloads.openGame', { title: g.title })}>
                <Art adult={g.nsfw} src={coverFor(g)} fallback={[g.header]} title={g.title} className="size-full object-cover" />
              </button>
              <span className="pointer-events-none absolute right-2 top-2 flex flex-col items-end gap-1">
                {/* No title: the cover shows no name, so a branch the title names
                    ("GoreBox (public-beta)") still needs its pill here. */}
                <BranchTag branch={g.steamBranch} launcher={g.launcher} copy={copyLabel(g, games)} />
                <VrTag vr={g.vr} />
              </span>
              {sort === 'size' && sizes[g.id]?.bytes ? (
                <span className="kryo-pill pointer-events-none absolute bottom-3 left-2 bg-background/90 px-2 py-0.5 text-[10px] font-bold tabular-nums text-foreground">
                  {formatBytes(sizes[g.id]?.bytes)}
                </span>
              ) : null}
              {running.has(g.id) ? (
                <span className="kryo-pill absolute left-2 top-2 flex items-center gap-1 bg-background/90 px-2 py-0.5 text-[9px] font-bold uppercase tracking-wider text-success">
                  <span className="kryo-blink size-1.5 rounded-full bg-success" />
                  {t('shell.menu.running')}
                </span>
              ) : handingOff.has(g.id) ? (
                <span role="status" className="kryo-pill absolute left-2 top-2 bg-background/90 px-2 py-0.5 text-[9px] font-bold uppercase tracking-wider text-foreground">
                  {t('library.home.startingThroughShort', { launcher: launcherName(g.launcher ?? '') ?? '' })}
                </span>
              ) : (
                <UpdatePill update={updates.get(g.id)} className="absolute left-2 top-2" />
              )}
              {running.has(g.id) ? (
                <button
                  type="button"
                  aria-label={t('library.sidebar.stopTitle', { title: g.title })}
                  onClick={() => onStop(g)}
                  className="kryo-pill absolute bottom-3 right-3 grid size-11 min-h-[44px] min-w-[44px] place-items-center bg-secondary text-foreground shadow-lg shadow-black/50 transition-colors hover:bg-foreground hover:text-background"
                >
                  <Square className="size-3.5 fill-current" />
                </button>
              ) : (
                <button
                  type="button"
                  aria-label={updates.has(g.id) ? `${updateState(t, updates.get(g.id)!)}: ${g.title}` : t('update.required.playTitle', { title: g.title })}
                  title={updates.has(g.id) ? updateButton(t, updates.get(g.id)!) : undefined}
                  onClick={() => onPlay(g)}
                  className="kryo-pill absolute bottom-3 right-3 grid size-11 min-h-[44px] min-w-[44px] translate-y-2 place-items-center bg-primary text-primary-foreground opacity-0 shadow-lg shadow-black/50 transition-all duration-200 group-hover/lift:translate-y-0 group-hover/lift:opacity-100 group-focus-within:translate-y-0 group-focus-within:opacity-100 focus-visible:translate-y-0 focus-visible:opacity-100 [@media(pointer:coarse)]:translate-y-0 [@media(pointer:coarse)]:opacity-100"
                >
                  {updates.has(g.id) ? <DownloadIcon className="size-4" /> : <Play className="size-4 fill-current" />}
                </button>
              )}
            </div>
            </div>
          ))}
        </div>
        {shown.length === 0 ? <p className="text-xs text-muted-foreground">{filter === 'all' ? t('library.home.noneHere') : t('library.home.noneHereIn', { list: t(STATUS_LABEL[filter]) })}</p> : null}
      </section>

      {elsewhere ? (
        <section className="grid min-w-0 gap-3">
          <div className="flex items-center gap-3">
            <Label>{t('library.home.awayCount', { count: awayShown.length })}</Label>
            <span className="h-px grow bg-border" />
            <MenuButton
              align="right"
              label={t('common.sortBy')}
              className="kryo-pill flex h-7 items-center gap-1.5 border border-border px-3 text-[10px] uppercase tracking-wider text-muted-foreground hover:text-foreground"
              trigger={
                <>
                  {t(awaySort === 'added' ? 'common.sortRecentlyAdded' : 'common.sortAZ')}
                  <ChevronDown className="size-3" />
                </>
              }
              items={[
                { label: t('common.sortAZ'), onSelect: () => setAwaySort('alpha') },
                { label: t('common.sortRecentlyAdded'), onSelect: () => setAwaySort('added') },
              ]}
            />
          </div>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-4">
            {awayShown.map((e) => {
              const download = downloads.find((d) => d.slug === e.slug && (isActive(d) || d.status === 'paused'))
              return (
                <div key={e.slug} className="group/lift">
                <div
                  {...gameContext(onSavedContext ? (x, y) => onSavedContext(e, x, y) : undefined)}
                  className="kryo-radius group relative aspect-[2/3] overflow-hidden border border-dashed border-border bg-card transition-[transform,border-color] duration-200 group-hover/lift:-translate-y-1 group-hover/lift:border-foreground/60 group-focus-within/lift:-translate-y-1 group-focus-within/lift:border-foreground/60"
                >
                  <button type="button" onClick={() => onCatalogGame?.(e.slug)} className="kryo-square absolute inset-0" aria-label={t('downloads.openGame', { title: e.title })}>
                    {/* The tall cover, like the cards of games on this PC; the wide one only when kryo.to has no tall one. */}
                    {/* On its way here: the cover thaws as the download does (the Downloads card's frost), moving only while it works. */}
                    <Art
                      adult={isAdult(e.slug)}
                      src={e.coverVertical || e.cover || null}
                      fallback={[e.cover]}
                      title={e.title}
                      className={cn('size-full object-cover transition-opacity group-hover:opacity-100', download ? 'opacity-100' : 'opacity-70')}
                      thaw={download ? progressOf(download) : undefined}
                      thawing={download ? isWorking(download) : false}
                    />
                  </button>
                  {filter === 'all' ? (
                    <span className="kryo-pill pointer-events-none absolute left-2 top-2 bg-background/90 px-2 py-0.5 text-[9px] font-bold uppercase tracking-wider text-foreground">
                      {t(STATUS_LABEL[e.status])}
                    </span>
                  ) : null}
                  {download ? (
                    <span className="kryo-pill pointer-events-none absolute bottom-3 left-2 bg-background/90 px-2 py-0.5 text-[10px] font-bold tabular-nums text-foreground">
                      {download.status === 'paused' ? t('downloads.preloads.paused') : t('library.home.downloadingPercent', { percent: Math.round(progressOf(download) * 100) })}
                    </span>
                  ) : onInstall ? (
                    <button
                      type="button"
                      aria-label={t('library.home.installTitle', { title: e.title })}
                      title={t('boot.runtimes.install')}
                      onClick={() => onInstall(e.slug)}
                      className="kryo-pill absolute bottom-3 right-3 grid size-11 min-h-[44px] min-w-[44px] place-items-center bg-primary text-primary-foreground shadow-lg shadow-black/50 transition-colors hover:bg-foreground hover:text-background"
                    >
                      <DownloadIcon className="size-4" />
                    </button>
                  ) : null}
                </div>
                </div>
              )
            })}
          </div>
          {awayShown.length === 0 ? (
            <p className="text-xs text-muted-foreground">
              {filter === 'all' ? t('library.home.allHere') : t('library.home.allHereIn', { list: t(STATUS_LABEL[filter]) })}
            </p>
          ) : null}
        </section>
      ) : null}
    </div>
  )
})

/**
 * A row that scrolls sideways (Recent): an arrow at each end while there is
 * more that way, and the wheel scrolls it while it can still move, so a
 * mouse reaches every card. A controller's selection scrolls it by itself.
 */
function SideScroller({ className, count, children }: { className: string; count: number; children: ReactNode }) {
  const t = useT()
  const box = useRef<HTMLDivElement>(null)
  const [more, setMore] = useState({ left: false, right: false })
  useEffect(() => {
    const el = box.current
    if (!el) return
    const look = () => setMore({ left: el.scrollLeft > 4, right: el.scrollLeft + el.clientWidth < el.scrollWidth - 4 })
    look()
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || Math.abs(e.deltaX) >= Math.abs(e.deltaY)) return
      const room = e.deltaY > 0 ? el.scrollWidth - el.clientWidth - el.scrollLeft : el.scrollLeft
      if (room < 1) return
      e.preventDefault()
      el.scrollBy({ left: e.deltaY })
    }
    el.addEventListener('scroll', look, { passive: true })
    el.addEventListener('wheel', wheel, { passive: false })
    const sized = new ResizeObserver(look)
    sized.observe(el)
    return () => {
      el.removeEventListener('scroll', look)
      el.removeEventListener('wheel', wheel)
      sized.disconnect()
    }
  }, [count])
  const go = (dir: -1 | 1) => box.current?.scrollBy({ left: dir * box.current.clientWidth * 0.8, behavior: 'smooth' })
  const arrow = 'kryo-pill absolute top-1/2 grid size-9 -translate-y-1/2 place-items-center border border-border bg-background/90 text-foreground shadow-lg shadow-black/50 backdrop-blur transition-colors hover:bg-foreground hover:text-background'
  return (
    // min-w-0: a grid item grows to its content, so the row was as wide as all
    // its cards, never scrolled, and the page cut the last ones off.
    <div className="relative min-w-0">
      <div ref={box} className={className}>
        {children}
      </div>
      {more.left ? (
        <button type="button" aria-label={t('library.home.scrollLeft')} onClick={() => go(-1)} className={cn(arrow, 'left-1')}>
          <ChevronLeft className="size-4" />
        </button>
      ) : null}
      {more.right ? (
        <button type="button" aria-label={t('library.home.scrollRight')} onClick={() => go(1)} className={cn(arrow, 'right-1')}>
          <ChevronRight className="size-4" />
        </button>
      ) : null}
    </div>
  )
}
