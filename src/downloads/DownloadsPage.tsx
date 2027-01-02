import { useEffect, useMemo, useRef, useState } from 'react'
import { ArrowUpToLine, ChevronDown, ChevronUp, Download, ExternalLink, FileArchive, FolderOpen, HardDrive, HeartHandshake, Moon, Pause, Play, Plus, Power, RotateCw, ShieldAlert, X } from '@/ui/pixel-icons'
import { settingsApi, useSettings } from '@/lib/settings'
import { HatchZipExplainer } from '@/ui/FeatureNotice'
import { AsciiBar, AsciiSpark, Busy, Button, Caption, Dropdown, IconButton, Label, Matrix, Modal, Stat, type MatrixState } from '@/ui'
import { FolderChoice, defaultFolder, useLibraryFolders } from '@/downloads/FolderChoice'
import { pickPath } from '@/lib/pick'
import { downloads as api, formatBytes, formatMinute, formatSpeed, formatClock, formatEta, formatEtaTime, formatLeft, formatTook, isActive, isWorking, phaseOf, progressOf, useWhenDone, type Download as Dl, type WhenDone } from '@/lib/downloads'
import { Art } from '@/library/Art'
import { capsulesFor, library } from '@/lib/library'
import { getRelease, useReleases } from '@/library/Versions'
import { call, errorText, isTauri } from '@/lib/bridge'
import { catalogApiUrl } from '@/lib/endpoint'
import { openExternal, STORE_HOME } from '@/lib/window'
import { EmptyState } from '@/ui/EmptyState'
import { BranchTag } from '@/library/BranchTag'
import { T, useI18n, useT } from '@/i18n'
import { kdnText } from '@/lib/kdn-text'
import type { LibraryGame } from '@/lib/library'
import { startsUpdate } from '@/library/UpdateState'
import type { GameUpdate } from '@/lib/game-updates'
import { Preloads, usePreloads } from '@/downloads/Preloads'

/**
 * Downloads: the game moving now across the top with its speed drawn in
 * block characters, then what is waiting, then what finished - all in the
 * site's ASCII progress voice.
 */
/** Finished downloads are history: a few, and the rest on request. */
const FINISHED_ROWS = 5
const NO_UPDATES: ReadonlyMap<string, GameUpdate> = new Map()

export function DownloadsPage({
  list,
  onOpenGame,
  onOpenCatalog,
  onRepair,
  onStore,
  onDonate,
  loading,
  error,
  onRetry,
  onInstallFile,
  onFileForAnotherGame,
  games = [],
  updates = NO_UPDATES,
}: {
  list: Dl[]
  /** The Library, and which of its games have an update (lib/game-updates.ts). */
  games?: LibraryGame[]
  updates?: ReadonlyMap<string, GameUpdate>
  onOpenGame: (id: string) => void
  /** A game's page from kryo.to, for one not installed yet. */
  onOpenCatalog: (slug: string) => void
  /** Properties, Repair, for a game that unpacked with damage. */
  onRepair: (id: string) => void
  onStore: () => void
  /** kryo.to's donate page; absent for supporters, who are never asked. */
  onDonate: (() => void) | null
  loading: boolean
  error: string | null
  onRetry: () => void
  /** A game's .7z already on this PC: the file picker, then Install from a file. `slug` for that game's own row. */
  onInstallFile: (slug: string | null) => void
  /** The player's own file matched nothing for the game it was added as: pick another game for it. */
  onFileForAnotherGame: (path: string) => void
}) {
  const t = useT()
  const [listError, setListError] = useState<string | null>(null)
  const preloads = usePreloads()
  const current = list.find(isWorking)
  // Not in the queue yet: Update puts them there. One that failed says so in its own row below.
  const ready = useMemo(() => games.filter((g) => updates.has(g.id) && startsUpdate(updates.get(g.id)!) && !list.some((d) => d.slug === g.slug && d.status === 'failed' && !d.addon)), [games, updates, list])
  const updating = useMemo(() => new Set([...updates.values()].map((u) => u.row)), [updates])
  // In queue order, which the arrows change.
  const waiting = useMemo(() => list
    .filter((d) => d !== current && (isActive(d) || d.status === 'paused' || d.status === 'failed'))
    .sort((a, b) => (a.queueOrder || Number.MAX_SAFE_INTEGER) - (b.queueOrder || Number.MAX_SAFE_INTEGER) || a.addedAt - b.addedAt), [list, current])
  const done = useMemo(() => list.filter((d) => d.status === 'installed' || d.status === 'canceled'), [list])
  const stopped = useMemo(() => waiting.filter((d) => d.status === 'paused' || d.status === 'failed'), [waiting])
  const [allDone, setAllDone] = useState(false)
  const whenDone = useWhenDone()
  // Only offered while there is something to wait for, or once it is picked.
  const queueGoing = Boolean(current) || waiting.some((d) => d.status === 'queued')

  if (!list.length && !preloads.length && (loading || error)) {
    return <EmptyState scene="tray" title={error ? t('downloads.page.unavailable') : t('downloads.page.loading')} body={error ?? t('downloads.page.getting')}>
      {error ? <Button onClick={onRetry}>{t('chat.setup.retry')}</Button> : null}
    </EmptyState>
  }
  if (list.length === 0 && !preloads.length && !ready.length) {
    return (
      <EmptyState scene="tray" title={t('downloads.page.none')} body={t('downloads.page.noneHint')}>
        <Button variant="primary" onClick={onStore}>
          {t('shell.library.browseStore')}
        </Button>
        <Button onClick={() => onInstallFile(null)}>
          <FileArchive className="size-3.5" />
          {t('downloads.installFromFile')}
        </Button>
      </EmptyState>
    )
  }

  return (
    <div className="grid min-h-0 grow grid-cols-1 content-start gap-8 overflow-auto p-6 max-sm:p-4">
      {error ? <div role="alert" className="flex items-center gap-3 text-xs text-destructive"><p>{error}</p><Button size="sm" onClick={onRetry}>{t('chat.setup.retry')}</Button></div> : null}
      {listError ? <p role="alert" className="text-xs text-destructive">{listError}</p> : null}
      {/* Already downloaded (a browser, a mirror): installed from the file instead. A drop on this page does the same. */}
      <div className="-mb-4 flex justify-end">
        <Button size="sm" variant="ghost" onClick={() => onInstallFile(null)} title={t('downloads.page.fromFileHint')}>
          <FileArchive className="size-3" />
          {t('downloads.installFromFile')}
        </Button>
      </div>
      {onDonate ? <Donate onDonate={onDonate} /> : null}
      {whenDone.at ? <Countdown state={whenDone} title={list.find((d) => d.gameId && d.gameId === whenDone.gameId)?.meta.title} onError={setListError} /> : null}
      {current ? <Current d={current} update={updating.has(current.id)} open={openFor(current, onOpenGame, onOpenCatalog)} /> : null}
      <Preloads list={preloads} onOpenCatalog={onOpenCatalog} />
      {(queueGoing || whenDone.action) && !whenDone.at ? <WhenFinished state={whenDone} onError={setListError} /> : null}
      {waiting.length ? (
        <section className="grid gap-3">
          <div className="flex items-center justify-between gap-3">
            <Label>{t('downloads.page.upNext', { count: waiting.length })}</Label>
            {/* Everything stopped, back in the queue in one press: after a
                restart, or a night the connection kept dropping. */}
            {stopped.length > 1 ? (
              <Button
                size="sm"
                onClick={() => {
                  setListError(null)
                  return Promise.all(stopped.map((d) => api.resume(d.id).catch((e: unknown) => setListError(errorText(e)))))
                }}
              >
                <Download className="size-3" />
                {t('downloads.page.resumeAll')}
              </Button>
            ) : null}
          </div>
          {waiting.map((d, i) => (
            <Row key={d.id} d={d} update={updating.has(d.id)} open={openFor(d, onOpenGame, onOpenCatalog)} onOpenGame={onOpenGame} onRepair={onRepair} onInstallFile={onInstallFile} onFileForAnotherGame={onFileForAnotherGame} queue={{ first: i === 0, last: i === waiting.length - 1 }} />
          ))}
        </section>
      ) : null}
      {ready.length ? <Updates games={ready} updates={updates} onOpenGame={onOpenGame} onError={setListError} /> : null}
      {done.length ? (
        <section className="grid gap-3">
          <div className="flex items-center justify-between gap-3">
            <Label>{t('downloads.page.finished', { count: done.length })}</Label>
            {/* One press for the whole list instead of one per row. The games
                stay installed; only the history goes. */}
            <Button
              size="sm"
              onClick={() => {
                setListError(null)
                return Promise.all(done.map((d) => api.remove(d.id).catch((e: unknown) => setListError(errorText(e)))))
              }}
            >
              <X className="size-3" />
              {t('downloads.page.clearAll')}
            </Button>
          </div>
          {(allDone ? done : done.slice(0, FINISHED_ROWS)).map((d) => (
            <Row key={d.id} d={d} open={openFor(d, onOpenGame, onOpenCatalog)} onOpenGame={onOpenGame} onRepair={onRepair} onInstallFile={onInstallFile} onFileForAnotherGame={onFileForAnotherGame} />
          ))}
          {done.length > FINISHED_ROWS ? (
            <Button size="sm" variant="ghost" className="w-fit" onClick={() => setAllDone(!allDone)} aria-expanded={allDone}>
              {allDone ? t('shots.card.showFewer') : t('shots.cloud.showAll', { count: done.length })}
            </Button>
          ) : null}
        </section>
      ) : null}
    </div>
  )
}

/** Installed games with an update that is not in the queue yet. */
function Updates({ games, updates, onOpenGame, onError }: { games: LibraryGame[]; updates: ReadonlyMap<string, GameUpdate>; onOpenGame: (id: string) => void; onError: (e: string | null) => void }) {
  const t = useT()
  // One after another: each takes its place in the queue in this order.
  const start = async (which: LibraryGame[]) => {
    onError(null)
    for (const g of which) await api.update(g.id, false).catch((e: unknown) => onError(errorText(e)))
  }
  return (
    <section className="grid gap-3">
      <div className="flex items-center justify-between gap-3">
        <Label>
          {t('updates.availableHere')} · {games.length}
        </Label>
        {games.length > 1 ? (
          <Button size="sm" onClick={() => start(games)}>
            <Download className="size-3" />
            {t('updates.updateAll')}
          </Button>
        ) : null}
      </div>
      {games.map((g) => {
        const u = updates.get(g.id)!
        return (
          <div key={g.id} className="kryo-radius grid grid-cols-[96px_minmax(0,1fr)_auto] items-center max-sm:grid-cols-[96px_minmax(0,1fr)] max-sm:[&>:last-child]:col-span-2 max-sm:[&>:last-child]:justify-self-end gap-4 border border-border bg-card p-3">
            <button type="button" onClick={() => onOpenGame(g.id)} aria-label={t('downloads.openGame', { title: g.title })} title={t('downloads.openGame', { title: g.title })} className="kryo-radius block w-full transition-opacity hover:opacity-85">
              <Art adult={g.nsfw} src={capsulesFor(g)[0]} fallback={capsulesFor(g).slice(1)} title={g.title} where="downloads" className="kryo-radius aspect-[460/215] w-full object-cover" />
            </button>
            <div className="grid min-w-0 gap-1">
              <span className="flex min-w-0 items-center gap-2">
                <b className="truncate text-sm text-foreground">{g.title}</b>
                <BranchTag branch={g.steamBranch} title={g.title} />
              </span>
              <span className="truncate text-[11px] text-muted-foreground">
                {u.newUpload ? t('updates.newUpload', { version: g.version ?? '' }) : g.version ? t('updates.fromTo', { from: g.version, to: u.version ?? '' }) : u.version}
              </span>
            </div>
            <Button size="sm" variant="primary" onClick={() => start([g])}>
              <Download className="size-3" />
              {t('updates.update')}
            </Button>
          </div>
        )
      })}
    </section>
  )
}

/**
 * "When downloads finish": nothing, start the game, sleep or shut down (suggestion #81). For
 * this queue only: it applies once everything is done, and is never saved.
 */
function WhenFinished({ state, onError }: { state: WhenDone; onError: (e: string | null) => void }) {
  const t = useT()
  return (
    <div className="flex items-center justify-end gap-3">
      <Caption>{t('downloads.page.whenDone')}</Caption>
      <Dropdown
        size="sm"
        className="w-40"
        label={t('downloads.page.whenDone')}
        emphasis={Boolean(state.action)}
        value={state.action ?? 'nothing'}
        options={[
          { value: 'nothing', label: t('downloads.page.doNothing') },
          { value: 'start', label: t('downloads.page.startGame') },
          { value: 'sleep', label: t('downloads.page.sleep') },
          { value: 'shutdown', label: t('downloads.page.shutDown') },
        ]}
        onChange={(v) => {
          onError(null)
          void api.whenDone(v === 'nothing' ? null : v).catch((e: unknown) => onError(errorText(e)))
        }}
      />
    </div>
  )
}

/** Between the last download finishing and what was picked happening: Cancel is right here. */
function Countdown({ state, title, onError }: { state: WhenDone; title?: string; onError: (e: string | null) => void }) {
  const t = useT()
  const [now, setNow] = useState(() => Date.now() / 1000)
  useEffect(() => {
    const tick = setInterval(() => setNow(Date.now() / 1000), 1000)
    return () => clearInterval(tick)
  }, [])
  const left = Math.max(0, Math.ceil((state.at ?? 0) - now))
  const Icon = state.action === 'start' ? Play : state.action === 'sleep' ? Moon : Power
  return (
    <section role="alert" className="kryo-radius flex items-center gap-4 border border-warning/50 bg-warning/10 px-4 py-3">
      <Icon className="size-6 shrink-0 text-warning" aria-hidden />
      <p className="grow text-xs leading-relaxed text-foreground">
        {state.action === 'start'
          ? title
            ? t('downloads.page.finishedStarting', { title, count: left })
            : t('downloads.page.finishedStartingGame', { count: left })
          : state.action === 'sleep'
            ? t('downloads.page.finishedSleeping', { count: left })
            : t('downloads.page.finishedShuttingDown', { count: left })}
      </p>
      <Button
        size="sm"
        variant="primary"
        onClick={() => {
          onError(null)
          void api.whenDone(null).catch((e: unknown) => onError(errorText(e)))
        }}
      >
        {t('common.cancel')}
      </Button>
    </section>
  )
}

/**
 * Every file comes from kryo.to's own filehost, and storage is what it costs:
 * said where the downloads are, so it is seen by the people using it.
 */
function Donate({ onDonate }: { onDonate: () => void }) {
  const { t, language } = useI18n()
  // kryo.to's figures (lib/donation-fact.ts there), said in the app's language;
  // the plain sentence until they arrive.
  const [facts, setFacts] = useState<{ downloads: number; games: number; stored: number | null } | null>(null)
  useEffect(() => {
    let live = true
    void catalogApiUrl('/api/facts')
      .then((url) => fetch(url))
      .then((r) => (r.ok ? (r.json() as Promise<{ donationFigures?: typeof facts }>) : null))
      .then((d) => {
        if (live && d?.donationFigures) setFacts(d.donationFigures)
      })
      .catch(() => {})
    return () => {
      live = false
    }
  }, [])
  return (
    <section className="kryo-radius flex items-center gap-4 border border-border bg-card px-4 py-3">
      <HeartHandshake className="size-6 shrink-0 text-muted-foreground" aria-hidden />
      <p className="grow text-xs leading-relaxed text-muted-foreground">
        {!facts
          ? t('downloads.donate.plain')
          : t(facts.stored ? 'downloads.donate.factStored' : 'downloads.donate.fact', {
              downloads: facts.downloads.toLocaleString(language),
              games: facts.games.toLocaleString(language),
              size: formatBytes(facts.stored),
            })}
      </p>
      <Button size="sm" onClick={onDonate}>
        {t('downloads.page.donate')}
      </Button>
    </section>
  )
}

/**
 * A download that stopped, or will stop, for want of room on its drive:
 * "Not enough space on D: ...", a drive that filled up while unpacking, or an
 * unpack in place that has to start over the usual way (src-tauri
 * downloads.rs `HATCHZIP_MEMORY`, which needs room for both).
 */
export function isShortOnRoom(error: string): boolean {
  return /^Not enough space|^The drive filled up|needs room for the download and the game/.test(error) || folderGone(error)
}

/** The folder picked for it cannot be reached (downloads.rs `folder_for`): another one is the way on. */
const folderGone = (error: string) => /^The folder picked for this game/.test(error)

/**
 * A download that stopped for want of room: what unpacking in place is, and
 * the switch that turns it on for every install, with Retry right there, and
 * another library folder to put the game in (one on a bigger drive, or a new
 * one added here). (In-place unpacking already steps in when the drive is
 * short; this is the case where even that was not enough, or the archive
 * gains nothing from it.)
 */
function ShortOnSpace({ d }: { d: Dl }) {
  const t = useT()
  const settings = useSettings()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [choosing, setChoosing] = useState(false)
  if (!settings) return null
  const turnOn = async () => {
    setBusy(true)
    setError(null)
    try {
      const latest = await settingsApi.get()
      if (!latest.extractInPlace) await settingsApi.save({ ...latest, extractInPlace: true })
      await api.resume(d.id)
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <div className="kryo-radius grid gap-3 border border-border bg-background/40 p-3">
      {/* The player's own file is never unpacked in place: that would eat it. */}
      {d.fromFile || d.kdn || folderGone(d.error ?? '') ? null : <HatchZipExplainer />}
      <div className="flex flex-wrap gap-2">
        {!d.fromFile && !d.kdn && !settings.extractInPlace && /^Not enough space/.test(d.error ?? '') ? (
          <Button size="sm" disabled={busy} onClick={() => turnOn()} className="w-fit">
            <HardDrive className="size-3" />
            {t('downloads.page.extractInPlace')}
          </Button>
        ) : null}
        <Button size="sm" disabled={busy} onClick={() => setChoosing(true)} className="w-fit">
          <FolderOpen className="size-3" />
          {t('boot.setup.chooseFolder')}
        </Button>
      </div>
      {error ? <p role="alert" className="text-xs text-destructive">{error}</p> : null}
      {choosing ? <ChooseFolder d={d} onClose={() => setChoosing(false)} /> : null}
    </div>
  )
}

/**
 * Another library folder for a download that is short of room where it was
 * going: each folder with its free space (the "Where should it go?" list), a
 * new folder added from here, and the download carries on in the one picked
 * (src-tauri downloads.rs `download_pick_folder`).
 */
function ChooseFolder({ d, onClose }: { d: Dl; onClose: () => void }) {
  const t = useT()
  const [added, setAdded] = useState(0)
  const { folders, error: foldersError } = useLibraryFolders(true, `${d.id}:${added}`)
  const [picked, setPicked] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    const current = folders?.find((f) => d.libraryDir && f.path === d.libraryDir) ?? defaultFolder(folders)
    // Another folder than the one that was short, when there is one.
    setPicked((p) => p || (folders?.find((f) => f.exists && f.path !== current?.path)?.path ?? current?.path ?? ''))
  }, [folders, d.libraryDir])
  const size = d.total ?? d.meta.sizeBytes ?? null
  // The same sum as the "Where should it go?" list: the game, unpacked in place.
  const needs = size ? Math.max(size, d.meta.installBytes ?? size) + 1.5 * 2 ** 30 + size / 50 : null
  const run = async (job: () => Promise<unknown>, close: boolean) => {
    setBusy(true)
    setError(null)
    try {
      await job()
      if (close) onClose()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  const addFolder = () =>
    run(async () => {
      const dir = isTauri() ? await pickPath({ directory: true, title: t('downloads.page.addLibraryFolder') }) : 'E:\\Kryoto Games'
      if (typeof dir !== 'string') return
      await call('storage_add_folder', { path: dir })
      setPicked(dir)
      setAdded((n) => n + 1)
    }, false)
  return (
    <Modal
      title={t('downloads.folder.whereTitle')}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" disabled={busy} onClick={() => void addFolder()}>
            <Plus className="size-3" />
            {t('downloads.page.addFolder')}
          </Button>
          <Button variant="primary" disabled={busy || !picked} onClick={() => void run(() => api.pickFolder(d.id, picked, false), true)}>
            {t('downloads.folder.installHere')}
          </Button>
        </>
      }
    >
      <p className="text-xs leading-relaxed text-muted-foreground">
        <T
          k={needs ? 'downloads.page.pickRoomSize' : 'downloads.page.pickRoom'}
          vars={{ title: d.meta.title, size: formatBytes(needs) }}
          tags={{ b: (c) => <span className="font-bold text-foreground">{c}</span> }}
        />
      </p>
      <FolderChoice folders={folders ?? []} picked={picked} onPick={setPicked} needs={needs} />
      {error || foldersError ? <p role="alert" className="text-xs text-destructive">{error ?? foldersError}</p> : null}
    </Modal>
  )
}

/** kryo.to turned a direct download down because they are for supporters right now (downloads.rs `SUPPORTER_REQUIRED`). */
export function isSupporterLocked(error: string): boolean {
  return /for supporters right now/i.test(error)
}

/**
 * Under a direct download refused for non-supporters: the two ways on,
 * side by side - donate (the site's donate page, in the browser), or one of
 * the release's mirrors, which Kryoto fetches itself.
 */
function SupporterLocked({ d, slug }: { d: Dl; slug: string }) {
  const t = useT()
  // Locked out of KDN, this row itself goes to a mirror, in the player's order:
  // nothing to load first, and an add-on's mirrors are its own, not its game's.
  const { releases } = useReleases(d.locked ? null : slug)
  const release = releases?.find((r) => (d.release ? r.version === d.release : r.primary)) ?? null
  const mirrors = release?.sources.filter((s) => s.kind === 'mirror') ?? []
  const [error, setError] = useState<string | null>(null)
  const more = d.locked?.learnMore
  return (
    <div className="flex flex-wrap items-center gap-2 pt-1">
      <Button variant="primary" size="sm" onClick={() => openExternal(`${STORE_HOME}donate`)}>
        <HeartHandshake className="size-3" />
        {t('downloads.page.donate')}
      </Button>
      {d.locked ? <TakeMirror d={d} onError={setError} /> : null}
      {mirrors.map((m) => (
        <Button
          key={m.url}
          size="sm"
          onClick={() =>
            release && void getRelease(slug, d.meta.title, release, m, () => {}).catch((e: unknown) => setError(errorText(e)))
          }
        >
          <Download className="size-3" />
          {m.host}
        </Button>
      ))}
      {release && !mirrors.length ? <Caption>{t('downloads.page.noMirrors')}</Caption> : null}
      {more ? (
        <Button variant="ghost" size="sm" onClick={() => openExternal(new URL(more, STORE_HOME).toString())}>
          <ExternalLink className="size-3" />
          {t('kdn.locked.learnMore')}
        </Button>
      ) : null}
      {error ? <span className="text-xs text-destructive">{kdnText(t, error)}</span> : null}
    </div>
  )
}

/** A row KDN is locked for carries on from its release's mirror. */
export function TakeMirror({ d, onError }: { d: Dl; onError: (e: string) => void }) {
  const t = useT()
  return (
    <Button size="sm" onClick={() => void api.takeMirror(d.id).catch((e: unknown) => onError(errorText(e)))}>
      <Download className="size-3" />
      {t('kdn.locked.mirror')}
    </Button>
  )
}

/**
 * An action that takes a moment to land (pausing has to wait for the
 * connections to stop): which one was pressed, until the download's status
 * moves or ten seconds pass. The button shows it is working instead of
 * looking like it ignored the click.
 */
function usePending(d: Dl) {
  const [pending, setPending] = useState<string | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  useEffect(() => {
    setPending(null)
    setFailed(null)
  }, [d.status])
  useEffect(() => {
    if (!pending) return
    const t = setTimeout(() => setPending(null), 10_000)
    return () => clearTimeout(t)
  }, [pending])
  /** For an action that lands at once, with nothing to wait on. */
  const attempt = (action: () => Promise<unknown>) => {
    setFailed(null)
    void action().catch((e: unknown) => {
      setPending(null)
      setFailed(errorText(e))
    })
  }
  const run = (what: string, action: () => Promise<unknown>) => {
    if (pending) return
    setPending(what)
    attempt(action)
  }
  return { pending, failed, run, attempt }
}

/**
 * A download's state as one glyph of the matrix alphabet - the same family
 * as the site's toasts and the Store's loading marks. Downloading is the one
 * determinate state: the glyph fills, bottom row first, with the real
 * progress, so a glance at the list says how far each one is.
 */
const GLYPH: Partial<Record<Dl['status'], MatrixState>> = {
  queued: 'queue',
  resolving: 'connect',
  verifying: 'scan',
  extracting: 'process',
  paused: 'idle',
  failed: 'error',
  installed: 'success',
  canceled: 'unavailable',
}

function StatusGlyph({ d, className }: { d: Dl; className?: string }) {
  const tone =
    d.status === 'failed' ? 'text-destructive' : d.status === 'installed' ? 'text-success' : 'text-foreground'
  if (d.status === 'downloading') {
    return <Matrix progress={d.kdn ? progressOf(d) : d.total ? d.received / d.total : 0} className={`${tone} ${className ?? ''}`} />
  }
  return <Matrix state={GLYPH[d.status] ?? 'busy'} className={`${tone} ${className ?? ''}`} />
}

/**
 * Why a download waits or goes slowly (Settings > Downloads: the hours, and a
 * running game), with the way past it. An update waiting for its game to close
 * has none: closing the game is what it needs.
 */
function HoldLine({ d, pending, onNow }: { d: Dl; pending: boolean; onNow: () => void }) {
  const t = useT()
  const hold = d.hold
  if (!hold) return null
  const text =
    hold.why === 'hours' ? t('kdn.hold.hours', { time: formatMinute(hold.from) })
    : hold.why === 'playing' ? t('kdn.hold.playing')
    : hold.why === 'slowed' ? t('kdn.hold.slowed')
    : t('kdn.hold.close', { title: hold.title })
  return (
    <span role="status" className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
      {text}
      {hold.why === 'close' ? null : (
        <button type="button" disabled={pending} onClick={onNow} className="kryo-square text-foreground underline underline-offset-4 disabled:opacity-60">
          {t(hold.why === 'slowed' ? 'kdn.hold.fullSpeed' : 'kdn.hold.now')}
        </button>
      )}
    </span>
  )
}

const HARD_DISK_SEEN = 'kryoto.kdn-hard-disk-note'

/** Once, the first time a game installs to a hard disk: it is slower there (owner, plan Q31). */
function HardDiskNote({ d }: { d: Dl }) {
  const t = useT()
  const [seen, setSeen] = useState(() => {
    try {
      return localStorage.getItem(HARD_DISK_SEEN) === '1'
    } catch {
      return false
    }
  })
  if (seen || !d.hardDisk) return null
  const done = () => {
    try {
      localStorage.setItem(HARD_DISK_SEEN, '1')
    } catch {
      /* private storage off: it shows again next time */
    }
    setSeen(true)
  }
  return (
    <span role="note" className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
      <HardDrive className="size-3 shrink-0" aria-hidden />
      {t('kdn.hardDisk.note')}
      <button type="button" onClick={done} className="kryo-square text-foreground underline underline-offset-4">
        {t('kdn.hardDisk.ok')}
      </button>
    </span>
  )
}

/** The states in which a download is moving, so its arriving cover is alive too. */
const WORKING = new Set<Dl['status']>(['resolving', 'downloading', 'verifying', 'extracting'])

/** Where a download's banner leads: the installed game, else its page from kryo.to (suggestion #73). */
function openFor(d: Dl, onOpenGame: (id: string) => void, onOpenCatalog: (slug: string) => void): (() => void) | null {
  if (d.gameId) return () => onOpenGame(d.gameId!)
  if (d.slug) return () => onOpenCatalog(d.slug!)
  return null
}

/** The download's banner; a button to its game when there is one to open. */
function Banner({ d, open }: { d: Dl; open: (() => void) | null }) {
  const t = useT()
  // The cover arrives with the game: in blocks until the real progress reaches
  // them, alive while the download works and still while it waits or is paused.
  const coming = d.status !== 'installed' && d.status !== 'canceled'
  const art = (
    <Art
      adult={d.meta.nsfw}
      src={capsulesFor(d.meta)[0]}
      fallback={capsulesFor(d.meta).slice(1)}
      title={d.meta.title}
      where="downloads"
      className="kryo-radius aspect-[460/215] w-full object-cover"
      thaw={coming ? progressOf(d) : undefined}
      thawing={WORKING.has(d.status)}
    />
  )
  if (!open) return art
  return (
    <button type="button" onClick={open} aria-label={t('downloads.openGame', { title: d.meta.title })} title={t('downloads.openGame', { title: d.meta.title })} className="kryo-radius block w-full transition-opacity hover:opacity-85">
      {art}
    </button>
  )
}

function Current({ d, update, open }: { d: Dl; update: boolean; open: (() => void) | null }) {
  const t = useT()
  const samples = useSpeedHistory(d, d.speed)
  const diskSamples = useSpeedHistory(d, d.diskSpeed ?? 0)
  const bits = !!useSettings()?.speedInBits
  const { pending, failed, run, attempt } = usePending(d)
  // Past the download: checking the hash, then unpacking.
  const extracting = d.status === 'extracting' || d.status === 'verifying'
  const unpackRate = useRate(extracting ? d.extracted : null, `${d.id}:${d.status}`)
  const resolving = d.status === 'resolving'
  // The same figure as the rail and the bottom bar, so all three agree and it never runs back to nothing between phases.
  const fraction = d.kdn ? (d.extractTotal ? progressOf(d) : null) : resolving || (extracting && !d.extractTotal) || (!extracting && !d.total) ? null : progressOf(d)
  return (
    <section className="kryo-radius kryo-in grid grid-cols-[260px_minmax(0,1fr)] gap-6 max-md:grid-cols-[150px_minmax(0,1fr)] max-sm:grid-cols-1 border border-border bg-card p-5">
      <Banner d={d} open={open} />
      <div className="grid min-w-0 grid-cols-1 content-start gap-4">
        <div className="flex items-start justify-between gap-4 max-md:flex-wrap">
          <div className="grid min-w-0 gap-1">
            <Caption className="flex items-center gap-2">
              <StatusGlyph d={d} className="size-3" />
              {update ? `${t('updates.fact')} · ` : ''}
              {phaseOf(t, d)}
              {d.addon ? ` · ${d.addon}` : ''}
              {d.mirror && d.status !== 'resolving' ? ` · ${t('downloads.page.fromHost', { host: d.mirror.host })}` : ''}
              {d.fromNodes ? ` · ${t('downloads.page.fromNodes')}` : ''}
              {d.release ? ` · ${t('downloads.meta.build', { version: d.release })}` : ''}
              {/* When each part began, for looking into a slow one (KB-0306). */}
              {d.startedAt ? ` · ${t('downloads.page.startedAt', { time: formatClock(d.startedAt) })}` : ''}
              {d.status === 'extracting' && d.unpackStartedAt ? ` · ${t('downloads.page.unpackingSince', { time: formatClock(d.unpackStartedAt) })}` : ''}
            </Caption>
            <h2 className="flex min-w-0 items-center gap-2 text-xl font-bold text-foreground">
              <span className="truncate">{d.meta.title}</span>
              <BranchTag branch={d.meta.steamBranch} title={d.meta.title} />
            </h2>
          </div>
          {/* An add-on goes over the game's own files, so once it is applying it is left to finish. */}
          {!(d.addon && d.status === 'extracting') ? (
            <div className="flex gap-2">
              <Button size="sm" title={d.status === 'extracting' ? t('downloads.page.pauseHint') : undefined} disabled={Boolean(pending)} onClick={() => run('pause', () => api.pause(d.id))}>
                {pending === 'pause' ? <Busy className="size-3" /> : <Pause className="size-3" />}
                {pending === 'pause' ? t('downloads.page.pausing') : t('downloads.preloads.pause')}
              </Button>
              <Button size="sm" variant="ghost" disabled={Boolean(pending)} onClick={() => run('cancel', () => api.cancel(d.id))}>
                {pending === 'cancel' ? <Busy className="size-3" /> : null}
                {pending === 'cancel' ? t('downloads.page.cancelling') : t('common.cancel')}
              </Button>
            </div>
          ) : null}
        </div>
        <AsciiBar fraction={fraction} cells={44} className="text-sm" />
        {failed ? <p role="alert" className="text-xs text-destructive">{failed}</p> : null}
        {/* One size from start to finish, and each figure in a column of its
            own: a value changing length moves nothing beside it, and a phase
            with less to say leaves the card as tall as it was. */}
        <div className="grid min-h-[5rem] content-start gap-4">
          {resolving ? (
            <p className="text-xs leading-relaxed text-muted-foreground">
              {t('downloads.page.gettingAddress', { host: d.mirror?.host ?? t('downloads.page.theMirror') })}
            </p>
          ) : (
            <dl className="grid grid-cols-[repeat(4,minmax(0,11rem))] gap-x-6 max-lg:grid-cols-2 max-lg:gap-y-4">
              {extracting ? (
                <>
                  <Stat label={t('downloads.page.speed')} value={unpackRate > 0 ? formatSpeed(unpackRate, bits) : '...'} />
                  <Stat
                    label={d.status === 'verifying' ? t('downloads.page.checked') : t('downloads.page.unpacked')}
                    value={`${formatBytes(d.extracted)}${d.extractTotal ? ` / ${formatBytes(d.extractTotal)}` : ''}`}
                  />
                  {unpackRate > 0 && d.extractTotal ? (
                    <Stat label={t('downloads.page.timeLeft')} value={formatLeft(t, (d.extractTotal - d.extracted) / unpackRate)} />
                  ) : null}
                </>
              ) : d.kdn ? (
                /* KDN: downloading is installing, so the network, the disk, and what is in place. */
                <>
                  <Stat label={t('kdn.network')} value={formatSpeed(d.speed, bits)} />
                  <Stat label={t('kdn.disk')} value={formatSpeed(d.diskSpeed ?? 0, false)} />
                  <Stat label={t('kdn.installed')} value={`${formatBytes(d.extracted)}${d.extractTotal ? ` / ${formatBytes(d.extractTotal)}` : ''}`} />
                  {d.total ? <Stat label={t('updates.left')} value={[formatBytes(Math.max(0, d.total - d.received)), formatEtaTime(t, d)].filter(Boolean).join(', ')} /> : null}
                </>
              ) : (
                <>
                  <Stat label={t('downloads.page.speed')} value={formatSpeed(d.speed, bits)} />
                  <Stat label={t('downloads.page.downloaded')} value={`${formatBytes(d.received)}${d.total ? ` / ${formatBytes(d.total)}` : ''}`} />
                  {formatEta(t, d) ? <Stat label={t('downloads.page.timeLeft')} value={formatEta(t, d)!} /> : null}
                </>
              )}
            </dl>
          )}
          {d.notice ? (
            <p className="flex items-center gap-2 text-xs leading-relaxed text-muted-foreground" role="status">
              <Busy className="size-3" />
              {kdnText(t, d.notice)}
            </p>
          ) : !extracting && !resolving && d.kdn ? (
            /* As Steam draws them: what comes in, and what goes on the disk. */
            <dl className="grid grid-cols-[auto_minmax(0,1fr)] items-center gap-x-3 gap-y-2 text-[10px] uppercase tracking-wider text-muted-foreground">
              <dt>{t('kdn.network')}</dt>
              <dd className="m-0 min-w-0 overflow-hidden"><AsciiSpark samples={samples} width={48} /></dd>
              <dt>{t('kdn.disk')}</dt>
              <dd className="m-0 min-w-0 overflow-hidden"><AsciiSpark samples={diskSamples} width={48} /></dd>
            </dl>
          ) : !extracting && !resolving ? (
            <AsciiSpark samples={samples} width={56} />
          ) : null}
          <HoldLine d={d} pending={Boolean(pending)} onNow={() => attempt(() => api.move(d.id, 'now'))} />
          <HardDiskNote d={d} />
        </div>
      </div>
    </section>
  )
}

function Row({
  d,
  update = false,
  open,
  onOpenGame,
  onRepair,
  onInstallFile,
  onFileForAnotherGame,
  queue,
}: {
  d: Dl
  /** It brings an installed game a new build. */
  update?: boolean
  open: (() => void) | null
  onOpenGame: (id: string) => void
  onRepair: (id: string) => void
  onInstallFile: (slug: string | null) => void
  onFileForAnotherGame: (path: string) => void
  /** Set for rows in the queue: where it is, for the arrows. */
  queue?: { first: boolean; last: boolean }
}) {
  const t = useT()
  const pct = progressOf(d)
  const { pending, failed, run, attempt } = usePending(d)
  const status =
    d.status === 'installed'
      ? `${d.finishedAt ? t('downloads.page.installedOn', { date: new Date(d.finishedAt * 1000).toLocaleDateString() }) : t('downloads.page.installed')}${
          d.finishedAt && d.startedAt && d.finishedAt >= d.startedAt ? ` · ${t('downloads.page.took', { time: formatTook(t, d.finishedAt - d.startedAt) })}` : ''
        }`
      : d.status === 'canceled'
        ? t('downloads.page.cancelled')
        : d.status === 'failed'
          ? t('bigpicture.setup.failed')
          : d.status === 'paused'
            ? t('downloads.preloads.paused')
            : isWorking(d)
              ? phaseOf(t, d)
              : t('downloads.page.queued')
  return (
    <div className="kryo-radius grid grid-cols-[150px_minmax(0,1fr)_auto] items-center gap-4 max-md:grid-cols-[96px_minmax(0,1fr)] border border-border bg-card p-3">
      <Banner d={d} open={open} />
      <div className="grid min-w-0 gap-1.5">
        <span className="flex min-w-0 items-center gap-2">
          <b className="truncate text-sm text-foreground">{d.meta.title}</b>
          <BranchTag branch={d.meta.steamBranch} title={d.meta.title} />
        </span>
        <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10px] uppercase tracking-wider text-muted-foreground">
          <StatusGlyph d={d} className="size-2.5" />
          {update ? `${t('updates.fact')} · ` : ''}
          {status}
          {d.mirror ? ` · ${d.mirror.host}` : ''}
          {d.fromNodes ? ` · ${t('downloads.page.fromNodes')}` : ''}
          {d.fromFile ? ` · ${t('downloads.page.fromYourFile')}` : ''}
          {d.release ? ` · ${t('downloads.meta.build', { version: d.release })}` : ''}
          {d.total ? ` · ${d.status === 'installed' || d.fromFile ? formatBytes(d.total) : t('downloads.page.sizeOf', { received: formatBytes(d.received), total: formatBytes(d.total) })}` : ''}
        </span>
        {d.status === 'paused' || d.status === 'queued' ? <AsciiBar fraction={pct} cells={30} /> : null}
        {d.status === 'queued' ? <HoldLine d={d} pending={Boolean(pending)} onNow={() => run('now', () => api.move(d.id, 'now'))} /> : null}
        {failed ?? d.error ? <span role={failed ? 'alert' : undefined} className="text-xs text-destructive">{kdnText(t, failed ?? d.error)}</span> : null}
        {d.error && (d.locked || isSupporterLocked(d.error)) && d.slug ? <SupporterLocked d={d} slug={d.slug} /> : null}
        {d.error && d.status === 'failed' && isShortOnRoom(d.error) ? <ShortOnSpace d={d} /> : null}
        {/* A download of a game that would not come through: the same file from the site or a mirror installs here. */}
        {d.status === 'failed' && !d.fromFile && !d.addon && !d.addonRelease && d.slug && !isShortOnRoom(d.error ?? '') ? (
          <button type="button" onClick={() => onInstallFile(d.slug)} className="kryo-square w-fit text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
            {t('downloads.page.alreadyHaveFile')}
          </button>
        ) : null}
        {d.warning ? (
          <span className="flex flex-wrap items-center gap-x-2 text-xs leading-relaxed text-warning">
            {d.warning}
            {d.gameId ? (
              <Button size="sm" onClick={() => onRepair(d.gameId!)}>
                {t('game.page.repairGame')}
              </Button>
            ) : null}
          </span>
        ) : null}
      </div>
      <div className="flex items-center gap-2 max-md:col-span-2 max-md:flex-wrap max-md:justify-end">
        {queue && !(queue.first && queue.last) ? (
          <div className="flex items-center gap-1">
            {!queue.first ? (
              <IconButton label={t('kdn.hold.now')} onClick={() => run('now', () => api.move(d.id, 'now'))} disabled={Boolean(pending)}>
                {pending === 'now' ? <Busy className="size-3.5" /> : <ArrowUpToLine className="size-3.5" />}
              </IconButton>
            ) : null}
            <IconButton label={t('shell.sites.moveUp')} disabled={queue.first} onClick={() => attempt(() => api.move(d.id, 'up'))}>
              <ChevronUp className="size-3.5" />
            </IconButton>
            <IconButton label={t('shell.sites.moveDown')} disabled={queue.last} onClick={() => attempt(() => api.move(d.id, 'down'))}>
              <ChevronDown className="size-3.5" />
            </IconButton>
          </div>
        ) : null}
        {d.status === 'installed' && d.installDir ? (
          <IconButton label={t('game.menu.openFolder')} onClick={() => void library.openFolder(d.installDir!)}>
            <FolderOpen className="size-3.5" />
          </IconButton>
        ) : null}
        {d.status === 'installed' && d.gameId ? (
          <Button variant="primary" size="sm" onClick={() => onOpenGame(d.gameId!)}>
            <Play className="size-3 fill-current" />
            {t('game.menu.play')}
          </Button>
        ) : null}
        {/* The checksum failed and the archive is kept: the player may
            install it anyway. Never done for them - Retry stays the default. */}
        {d.status === 'failed' && d.hashMismatch ? (
          <Button size="sm" variant="outline" disabled={Boolean(pending)} onClick={() => run('anyway', () => api.installAnyway(d.id))}>
            {pending === 'anyway' ? <Busy className="size-3" /> : <ShieldAlert className="size-3" />}
            {t('downloads.page.installAnyway')}
          </Button>
        ) : null}
        {/* The player's file matched nothing for this game: maybe it is another one. */}
        {d.status === 'failed' && d.hashMismatch && d.fromFile ? (
          <Button size="sm" variant="ghost" disabled={Boolean(pending)} onClick={() => onFileForAnotherGame(d.archivePath)}>
            {t('downloads.page.anotherGame')}
          </Button>
        ) : null}
        {d.status === 'paused' || d.status === 'failed' ? (
          <Button variant="primary" size="sm" disabled={Boolean(pending)} onClick={() => run('resume', () => api.resume(d.id))}>
            {pending === 'resume' ? <Busy className="size-3" /> : d.status === 'failed' ? <RotateCw className="size-3" /> : <Download className="size-3" />}
            {d.status === 'failed' ? t('chat.setup.retry') : t('downloads.preloads.resume')}
          </Button>
        ) : null}
        {d.status === 'paused' || d.status === 'queued' || d.status === 'failed' ? (
          <Button size="sm" variant="ghost" disabled={Boolean(pending)} onClick={() => run('cancel', () => api.cancel(d.id))}>
            {pending === 'cancel' ? <Busy className="size-3" /> : null}
            {pending === 'cancel' ? t('downloads.page.cancelling') : t('common.cancel')}
          </Button>
        ) : null}
        {d.status === 'installed' || d.status === 'canceled' ? (
          <IconButton label={t('downloads.page.clearFromList')} onClick={() => attempt(() => api.remove(d.id))}>
            <X className="size-3.5" />
          </IconButton>
        ) : null}
      </div>
    </div>
  )
}

/**
 * Bytes a second a counter is moving at, smoothed over a few seconds. For
 * unpacking and checking, whose speed the app does not report itself. `key`
 * starts it over (a new download, or checking turning into unpacking).
 */
function useRate(value: number | null, key: string) {
  const [rate, setRate] = useState(0)
  const last = useRef<{ key: string; value: number; at: number } | null>(null)
  useEffect(() => {
    if (value === null) {
      last.current = null
      setRate(0)
      return
    }
    const now = performance.now()
    const prev = last.current
    if (!prev || prev.key !== key || value < prev.value) {
      last.current = { key, value, at: now }
      setRate(0)
      return
    }
    const dt = (now - prev.at) / 1000
    // Updates come every ~200 ms; measuring over at least a second keeps the
    // figure from jumping with each one.
    if (dt < 1) return
    const instant = (value - prev.value) / dt
    setRate((r) => (r ? r * 0.6 + instant * 0.4 : instant))
    last.current = { key, value, at: now }
  }, [value, key])
  return rate
}

/** The last minute or so of speed readings, for the graph. */
function useSpeedHistory(d: Dl, speed: number) {
  const [samples, setSamples] = useState<number[]>([])
  const id = useRef(d.id)
  useEffect(() => {
    if (id.current !== d.id) {
      id.current = d.id
      setSamples([])
    }
    setSamples((s) => [...s.slice(-79), speed])
  }, [d.id, speed, d.received])
  return samples
}
