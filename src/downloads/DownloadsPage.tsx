import { useEffect, useRef, useState } from 'react'
import { ArrowUpToLine, ChevronDown, ChevronUp, Download, FileArchive, FolderOpen, HardDrive, HeartHandshake, Moon, Pause, Play, Plus, Power, RotateCw, ShieldAlert, X } from '@/ui/pixel-icons'
import { settingsApi, useSettings } from '@/lib/settings'
import { HatchZipExplainer } from '@/ui/FeatureNotice'
import { AsciiBar, AsciiSpark, Busy, Button, Caption, Dropdown, IconButton, Label, Matrix, Modal, Stat, type MatrixState } from '@/ui'
import { FolderChoice, defaultFolder, useLibraryFolders } from '@/downloads/FolderChoice'
import { pickPath } from '@/lib/pick'
import { downloads as api, formatBytes, formatSpeed, formatClock, formatEta, formatLeft, formatTook, isActive, isWorking, phaseOf, progressOf, useWhenDone, type Download as Dl, type WhenDone } from '@/lib/downloads'
import { Art } from '@/library/Art'
import { capsulesFor, library } from '@/lib/library'
import { getRelease, useReleases } from '@/library/Versions'
import { call, errorText, isTauri } from '@/lib/bridge'
import { catalogApiUrl } from '@/lib/endpoint'
import { openExternal, STORE_HOME } from '@/lib/window'
import { EmptyState } from '@/ui/EmptyState'
import { BranchTag } from '@/library/BranchTag'
import { INBOX } from '@/ui/ascii/scenes'
import { T, useT } from '@/i18n'

/**
 * Downloads: the game moving now across the top with its speed drawn in
 * block characters, then what is waiting, then what finished - all in the
 * site's ASCII progress voice.
 */
/** Finished downloads are history: a few, and the rest on request. */
const FINISHED_ROWS = 5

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
}: {
  list: Dl[]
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
  const current = list.find(isWorking)
  // In queue order, which the arrows change.
  const waiting = list
    .filter((d) => d !== current && (isActive(d) || d.status === 'paused' || d.status === 'failed'))
    .sort((a, b) => (a.queueOrder || Number.MAX_SAFE_INTEGER) - (b.queueOrder || Number.MAX_SAFE_INTEGER) || a.addedAt - b.addedAt)
  const done = list.filter((d) => d.status === 'installed' || d.status === 'canceled')
  const stopped = waiting.filter((d) => d.status === 'paused' || d.status === 'failed')
  const [allDone, setAllDone] = useState(false)
  const whenDone = useWhenDone()
  // Only offered while there is something to wait for, or once it is picked.
  const queueGoing = Boolean(current) || waiting.some((d) => d.status === 'queued')

  if (!list.length && (loading || error)) {
    return <EmptyState art={INBOX} title={error ? t('downloads.unavailableTitle') : t('downloads.loadingTitle')} body={error ?? t('downloads.loadingBody')}>
      {error ? <Button onClick={onRetry}>{t('downloads.retry')}</Button> : null}
    </EmptyState>
  }
  if (list.length === 0) {
    return (
      <EmptyState art={INBOX} title={t('downloads.emptyTitle')} body={t('downloads.emptyBody')}>
        <Button variant="primary" onClick={onStore}>
          {t('downloads.browseStore')}
        </Button>
        <Button onClick={() => onInstallFile(null)}>
          <FileArchive className="size-3.5" />
          {t('downloads.installFromFile')}
        </Button>
      </EmptyState>
    )
  }

  return (
    <div className="grid min-h-0 grow content-start gap-8 overflow-auto p-6">
      {error ? <div role="alert" className="flex items-center gap-3 text-xs text-destructive"><p>{error}</p><Button size="sm" onClick={onRetry}>{t('downloads.retry')}</Button></div> : null}
      {listError ? <p role="alert" className="text-xs text-destructive">{listError}</p> : null}
      {/* Already downloaded (a browser, a mirror): installed from the file instead. A drop on this page does the same. */}
      <div className="-mb-4 flex justify-end">
        <Button size="sm" variant="ghost" onClick={() => onInstallFile(null)} title={t('downloads.installFromFileHint')}>
          <FileArchive className="size-3" />
          {t('downloads.installFromFile')}
        </Button>
      </div>
      {onDonate ? <Donate onDonate={onDonate} /> : null}
      {whenDone.at ? <Countdown state={whenDone} onError={setListError} /> : null}
      {current ? <Current d={current} open={openFor(current, onOpenGame, onOpenCatalog)} /> : null}
      {(queueGoing || whenDone.action) && !whenDone.at ? <WhenFinished state={whenDone} onError={setListError} /> : null}
      {waiting.length ? (
        <section className="grid gap-3">
          <div className="flex items-center justify-between gap-3">
            <Label>{t('downloads.upNext', { count: waiting.length })}</Label>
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
                {t('downloads.resumeAll')}
              </Button>
            ) : null}
          </div>
          {waiting.map((d, i) => (
            <Row key={d.id} d={d} open={openFor(d, onOpenGame, onOpenCatalog)} onOpenGame={onOpenGame} onRepair={onRepair} onInstallFile={onInstallFile} onFileForAnotherGame={onFileForAnotherGame} queue={{ first: i === 0, last: i === waiting.length - 1 }} />
          ))}
        </section>
      ) : null}
      {done.length ? (
        <section className="grid gap-3">
          <div className="flex items-center justify-between gap-3">
            <Label>{t('downloads.finished', { count: done.length })}</Label>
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
              {t('downloads.clearAll')}
            </Button>
          </div>
          {(allDone ? done : done.slice(0, FINISHED_ROWS)).map((d) => (
            <Row key={d.id} d={d} open={openFor(d, onOpenGame, onOpenCatalog)} onOpenGame={onOpenGame} onRepair={onRepair} onInstallFile={onInstallFile} onFileForAnotherGame={onFileForAnotherGame} />
          ))}
          {done.length > FINISHED_ROWS ? (
            <Button size="sm" variant="ghost" className="w-fit" onClick={() => setAllDone(!allDone)} aria-expanded={allDone}>
              {allDone ? t('downloads.showFewer') : t('downloads.showAll', { count: done.length })}
            </Button>
          ) : null}
        </section>
      ) : null}
    </div>
  )
}

/**
 * "When downloads finish": nothing, sleep or shut down (suggestion #81). For
 * this queue only: it applies once everything is done, and is never saved.
 */
function WhenFinished({ state, onError }: { state: WhenDone; onError: (e: string | null) => void }) {
  const t = useT()
  return (
    <div className="flex items-center justify-end gap-3">
      <Caption>{t('downloads.whenFinished.label')}</Caption>
      <Dropdown
        size="sm"
        className="w-40"
        label={t('downloads.whenFinished.label')}
        emphasis={Boolean(state.action)}
        value={state.action ?? 'nothing'}
        options={[
          { value: 'nothing', label: t('downloads.whenFinished.nothing') },
          { value: 'sleep', label: t('downloads.whenFinished.sleep') },
          { value: 'shutdown', label: t('downloads.whenFinished.shutdown') },
        ]}
        onChange={(v) => {
          onError(null)
          void api.whenDone(v === 'nothing' ? null : v).catch((e: unknown) => onError(errorText(e)))
        }}
      />
    </div>
  )
}

/** The minute between the last download finishing and the PC going: Cancel is right here. */
function Countdown({ state, onError }: { state: WhenDone; onError: (e: string | null) => void }) {
  const t = useT()
  const [now, setNow] = useState(() => Date.now() / 1000)
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now() / 1000), 1000)
    return () => clearInterval(t)
  }, [])
  const left = Math.max(0, Math.ceil((state.at ?? 0) - now))
  const Icon = state.action === 'sleep' ? Moon : Power
  return (
    <section role="alert" className="kryo-radius flex items-center gap-4 border border-warning/50 bg-warning/10 px-4 py-3">
      <Icon className="size-6 shrink-0 text-warning" aria-hidden />
      <p className="grow text-xs leading-relaxed text-foreground">
        {state.action === 'sleep' ? t('downloads.countdown.sleep', { seconds: left }) : t('downloads.countdown.shutdown', { seconds: left })}
      </p>
      <Button
        size="sm"
        variant="primary"
        onClick={() => {
          onError(null)
          void api.whenDone(null).catch((e: unknown) => onError(errorText(e)))
        }}
      >
        {t('downloads.cancel')}
      </Button>
    </section>
  )
}

/**
 * Every file comes from kryo.to's own filehost, and storage is what it costs:
 * said where the downloads are, so it is seen by the people using it.
 */
function Donate({ onDonate }: { onDonate: () => void }) {
  const t = useT()
  const [fact, setFact] = useState<string | null>(null)
  useEffect(() => {
    let live = true
    void catalogApiUrl('/api/facts')
      .then((url) => fetch(url))
      .then((r) => (r.ok ? (r.json() as Promise<{ donation?: string }>) : null))
      .then((d) => {
        if (live && d?.donation) setFact(d.donation)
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
        {fact ?? t('downloads.donateFallback')}
      </p>
      <Button size="sm" onClick={onDonate}>
        {t('downloads.donate')}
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
  return /^Not enough space|^The drive filled up|needs room for the download and the game/.test(error)
}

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
      {d.fromFile ? null : <HatchZipExplainer compact />}
      <div className="flex flex-wrap gap-2">
        {!d.fromFile && !settings.extractInPlace && /^Not enough space/.test(d.error ?? '') ? (
          <Button size="sm" disabled={busy} onClick={() => turnOn()} className="w-fit">
            <HardDrive className="size-3" />
            {t('downloads.shortOnSpace.extractInPlace')}
          </Button>
        ) : null}
        <Button size="sm" disabled={busy} onClick={() => setChoosing(true)} className="w-fit">
          <FolderOpen className="size-3" />
          {t('downloads.shortOnSpace.chooseFolder')}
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
      const dir = isTauri() ? await pickPath({ directory: true, title: t('downloads.folder.addTitle') }) : 'E:\\Kryoto Games'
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
            {t('downloads.folder.add')}
          </Button>
          <Button variant="primary" disabled={busy || !picked} onClick={() => void run(() => api.pickFolder(d.id, picked, false), true)}>
            {t('downloads.folder.installHere')}
          </Button>
        </>
      }
    >
      <p className="text-xs leading-relaxed text-muted-foreground">
        <T
          k={needs ? 'downloads.folder.chooseBodySized' : 'downloads.folder.chooseBody'}
          vars={{ title: d.meta.title, size: needs ? formatBytes(needs) : '' }}
          tags={{ title: (c) => <span className="font-bold text-foreground">{c}</span> }}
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
  const { releases } = useReleases(slug)
  const release = releases?.find((r) => (d.release ? r.version === d.release : r.primary)) ?? null
  const mirrors = release?.sources.filter((s) => s.kind === 'mirror') ?? []
  const [error, setError] = useState<string | null>(null)
  return (
    <div className="flex flex-wrap items-center gap-2 pt-1">
      <Button variant="primary" size="sm" onClick={() => openExternal(`${STORE_HOME}donate`)}>
        <HeartHandshake className="size-3" />
        {t('downloads.donate')}
      </Button>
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
      {release && !mirrors.length ? <Caption>{t('downloads.supporter.noMirrors')}</Caption> : null}
      {error ? <span className="text-xs text-destructive">{error}</span> : null}
    </div>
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
    return <Matrix progress={d.total ? d.received / d.total : 0} className={`${tone} ${className ?? ''}`} />
  }
  return <Matrix state={GLYPH[d.status] ?? 'busy'} className={`${tone} ${className ?? ''}`} />
}

/** Where a download's banner leads: the installed game, else its page from kryo.to (suggestion #73). */
function openFor(d: Dl, onOpenGame: (id: string) => void, onOpenCatalog: (slug: string) => void): (() => void) | null {
  if (d.gameId) return () => onOpenGame(d.gameId!)
  if (d.slug) return () => onOpenCatalog(d.slug!)
  return null
}

/** The download's banner; a button to its game when there is one to open. */
function Banner({ d, open }: { d: Dl; open: (() => void) | null }) {
  const t = useT()
  const art = <Art adult={d.meta.nsfw} src={capsulesFor(d.meta)[0]} fallback={capsulesFor(d.meta).slice(1)} title={d.meta.title} where="downloads" className="kryo-radius aspect-[460/215] w-full object-cover" />
  if (!open) return art
  const openLabel = t('downloads.openGame', { title: d.meta.title })
  return (
    <button type="button" onClick={open} aria-label={openLabel} title={openLabel} className="kryo-radius block w-full transition-opacity hover:opacity-85">
      {art}
    </button>
  )
}

function Current({ d, open }: { d: Dl; open: (() => void) | null }) {
  const t = useT()
  const samples = useSpeedHistory(d)
  const bits = !!useSettings()?.speedInBits
  const { pending, failed, run } = usePending(d)
  // Past the download: checking the hash, then unpacking.
  const extracting = d.status === 'extracting' || d.status === 'verifying'
  const unpackRate = useRate(extracting ? d.extracted : null, `${d.id}:${d.status}`)
  const resolving = d.status === 'resolving'
  // The same figure as the rail and the bottom bar, so all three agree and it never runs back to nothing between phases.
  const fraction = resolving || (extracting && !d.extractTotal) || (!extracting && !d.total) ? null : progressOf(d)
  return (
    <section className="kryo-radius kryo-in grid grid-cols-[260px_1fr] gap-6 border border-border bg-card p-5">
      <Banner d={d} open={open} />
      <div className="grid content-start gap-4">
        <div className="flex items-start justify-between gap-4">
          <div className="grid gap-1">
            <Caption className="flex items-center gap-2">
              <StatusGlyph d={d} className="size-3" />
              {phaseOf(d)}
              {d.addon ? ` · ${d.addon}` : ''}
              {d.mirror && d.status !== 'resolving' ? ` · ${t('downloads.meta.fromHost', { host: d.mirror.host })}` : ''}
              {d.release ? ` · ${t('downloads.meta.build', { version: d.release })}` : ''}
              {/* When each part began, for looking into a slow one (KB-0306). */}
              {d.startedAt ? ` · ${t('downloads.meta.started', { time: formatClock(d.startedAt) })}` : ''}
              {d.status === 'extracting' && d.unpackStartedAt ? ` · ${t('downloads.meta.unpackingSince', { time: formatClock(d.unpackStartedAt) })}` : ''}
            </Caption>
            <h2 className="flex min-w-0 items-center gap-2 text-xl font-bold text-foreground">
              <span className="truncate">{d.meta.title}</span>
              <BranchTag branch={d.meta.steamBranch} title={d.meta.title} />
            </h2>
          </div>
          {!extracting ? (
            <div className="flex gap-2">
              <Button size="sm" disabled={Boolean(pending)} onClick={() => run('pause', () => api.pause(d.id))}>
                {pending === 'pause' ? <Busy className="size-3" /> : <Pause className="size-3" />}
                {pending === 'pause' ? t('downloads.pausing') : t('downloads.pause')}
              </Button>
              <Button size="sm" variant="ghost" disabled={Boolean(pending)} onClick={() => run('cancel', () => api.cancel(d.id))}>
                {pending === 'cancel' ? <Busy className="size-3" /> : null}
                {pending === 'cancel' ? t('downloads.cancelling') : t('downloads.cancel')}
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
              {t('downloads.resolvingBody', { host: d.mirror?.host ?? t('downloads.theMirror') })}
            </p>
          ) : (
            <dl className="grid grid-cols-[repeat(3,minmax(0,11rem))] gap-x-6">
              {extracting ? (
                <>
                  <Stat label={t('downloads.stat.speed')} value={unpackRate > 0 ? formatSpeed(unpackRate, bits) : '...'} />
                  <Stat
                    label={d.status === 'verifying' ? t('downloads.stat.checked') : t('downloads.stat.unpacked')}
                    value={`${formatBytes(d.extracted)}${d.extractTotal ? ` / ${formatBytes(d.extractTotal)}` : ''}`}
                  />
                  {unpackRate > 0 && d.extractTotal ? (
                    <Stat label={t('downloads.stat.timeLeft')} value={formatLeft((d.extractTotal - d.extracted) / unpackRate)} />
                  ) : null}
                </>
              ) : (
                <>
                  <Stat label={t('downloads.stat.speed')} value={formatSpeed(d.speed, bits)} />
                  <Stat label={t('downloads.stat.downloaded')} value={`${formatBytes(d.received)}${d.total ? ` / ${formatBytes(d.total)}` : ''}`} />
                  {formatEta(d) ? <Stat label={t('downloads.stat.timeLeft')} value={formatEta(d)!} /> : null}
                </>
              )}
            </dl>
          )}
          {d.notice ? (
            <p className="flex items-center gap-2 text-xs leading-relaxed text-muted-foreground" role="status">
              <Busy className="size-3" />
              {d.notice}
            </p>
          ) : !extracting && !resolving ? (
            <AsciiSpark samples={samples} width={56} />
          ) : null}
        </div>
      </div>
    </section>
  )
}

function Row({
  d,
  open,
  onOpenGame,
  onRepair,
  onInstallFile,
  onFileForAnotherGame,
  queue,
}: {
  d: Dl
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
      ? `${d.finishedAt ? t('downloads.status.installedOn', { date: new Date(d.finishedAt * 1000).toLocaleDateString() }) : t('downloads.status.installed')}${
          d.finishedAt && d.startedAt && d.finishedAt >= d.startedAt ? ` · ${t('downloads.status.took', { duration: formatTook(d.finishedAt - d.startedAt) })}` : ''
        }`
      : d.status === 'canceled'
        ? t('downloads.status.cancelled')
        : d.status === 'failed'
          ? t('downloads.status.failed')
          : d.status === 'paused'
            ? t('downloads.status.paused')
            : d.status === 'resolving'
              ? phaseOf(d)
              : t('downloads.status.queued')
  return (
    <div className="kryo-radius grid grid-cols-[150px_1fr_auto] items-center gap-4 border border-border bg-card p-3">
      <Banner d={d} open={open} />
      <div className="grid min-w-0 gap-1.5">
        <span className="flex min-w-0 items-center gap-2">
          <b className="truncate text-sm text-foreground">{d.meta.title}</b>
          <BranchTag branch={d.meta.steamBranch} title={d.meta.title} />
        </span>
        <span className="flex items-center gap-2 text-[10px] uppercase tracking-wider text-muted-foreground">
          <StatusGlyph d={d} className="size-2.5" />
          {status}
          {d.mirror ? ` · ${d.mirror.host}` : ''}
          {d.fromFile ? ` · ${t('downloads.meta.fromYourFile')}` : ''}
          {d.release ? ` · ${t('downloads.meta.build', { version: d.release })}` : ''}
          {d.total
            ? ` · ${d.status === 'installed' || d.fromFile ? formatBytes(d.total) : t('downloads.meta.ofTotal', { received: formatBytes(d.received), total: formatBytes(d.total) })}`
            : ''}
        </span>
        {d.status === 'paused' || d.status === 'queued' ? <AsciiBar fraction={pct} cells={30} /> : null}
        {failed ?? d.error ? <span role={failed ? 'alert' : undefined} className="text-xs text-destructive">{failed ?? d.error}</span> : null}
        {d.error && isSupporterLocked(d.error) && d.slug ? <SupporterLocked d={d} slug={d.slug} /> : null}
        {d.error && d.status === 'failed' && isShortOnRoom(d.error) ? <ShortOnSpace d={d} /> : null}
        {/* A download of a game that would not come through: the same file from the site or a mirror installs here. */}
        {d.status === 'failed' && !d.fromFile && !d.addon && !d.addonRelease && d.slug && !isShortOnRoom(d.error ?? '') ? (
          <button type="button" onClick={() => onInstallFile(d.slug)} className="kryo-square w-fit text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline">
            {t('downloads.alreadyHaveFile')}
          </button>
        ) : null}
        {d.warning ? (
          <span className="flex flex-wrap items-center gap-x-2 text-xs leading-relaxed text-warning">
            {d.warning}
            {d.gameId ? (
              <Button size="sm" onClick={() => onRepair(d.gameId!)}>
                {t('downloads.repairGame')}
              </Button>
            ) : null}
          </span>
        ) : null}
      </div>
      <div className="flex items-center gap-2">
        {queue && !(queue.first && queue.last) ? (
          <div className="flex items-center gap-1">
            {!queue.first ? (
              <IconButton label={t('downloads.queue.downloadNow')} onClick={() => run('now', () => api.move(d.id, 'now'))} disabled={Boolean(pending)}>
                {pending === 'now' ? <Busy className="size-3.5" /> : <ArrowUpToLine className="size-3.5" />}
              </IconButton>
            ) : null}
            <IconButton label={t('downloads.queue.moveUp')} disabled={queue.first} onClick={() => attempt(() => api.move(d.id, 'up'))}>
              <ChevronUp className="size-3.5" />
            </IconButton>
            <IconButton label={t('downloads.queue.moveDown')} disabled={queue.last} onClick={() => attempt(() => api.move(d.id, 'down'))}>
              <ChevronDown className="size-3.5" />
            </IconButton>
          </div>
        ) : null}
        {d.status === 'installed' && d.installDir ? (
          <IconButton label={t('downloads.openFolder')} onClick={() => void library.openFolder(d.installDir!)}>
            <FolderOpen className="size-3.5" />
          </IconButton>
        ) : null}
        {d.status === 'installed' && d.gameId ? (
          <Button variant="primary" size="sm" onClick={() => onOpenGame(d.gameId!)}>
            <Play className="size-3 fill-current" />
            {t('downloads.play')}
          </Button>
        ) : null}
        {/* The checksum failed and the archive is kept: the player may
            install it anyway. Never done for them - Retry stays the default. */}
        {d.status === 'failed' && d.hashMismatch ? (
          <Button size="sm" variant="outline" disabled={Boolean(pending)} onClick={() => run('anyway', () => api.installAnyway(d.id))}>
            {pending === 'anyway' ? <Busy className="size-3" /> : <ShieldAlert className="size-3" />}
            {t('downloads.installAnyway')}
          </Button>
        ) : null}
        {/* The player's file matched nothing for this game: maybe it is another one. */}
        {d.status === 'failed' && d.hashMismatch && d.fromFile ? (
          <Button size="sm" variant="ghost" disabled={Boolean(pending)} onClick={() => onFileForAnotherGame(d.archivePath)}>
            {t('downloads.anotherGame')}
          </Button>
        ) : null}
        {d.status === 'paused' || d.status === 'failed' ? (
          <Button variant="primary" size="sm" disabled={Boolean(pending)} onClick={() => run('resume', () => api.resume(d.id))}>
            {pending === 'resume' ? <Busy className="size-3" /> : d.status === 'failed' ? <RotateCw className="size-3" /> : <Download className="size-3" />}
            {d.status === 'failed' ? t('downloads.retry') : t('downloads.resume')}
          </Button>
        ) : null}
        {d.status === 'paused' || d.status === 'queued' || d.status === 'failed' ? (
          <Button size="sm" variant="ghost" disabled={Boolean(pending)} onClick={() => run('cancel', () => api.cancel(d.id))}>
            {pending === 'cancel' ? <Busy className="size-3" /> : null}
            {pending === 'cancel' ? t('downloads.cancelling') : t('downloads.cancel')}
          </Button>
        ) : null}
        {d.status === 'installed' || d.status === 'canceled' ? (
          <IconButton label={t('downloads.clearFromList')} onClick={() => attempt(() => api.remove(d.id))}>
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
function useSpeedHistory(d: Dl) {
  const [samples, setSamples] = useState<number[]>([])
  const id = useRef(d.id)
  useEffect(() => {
    if (id.current !== d.id) {
      id.current = d.id
      setSamples([])
    }
    setSamples((s) => [...s.slice(-79), d.speed])
  }, [d.id, d.speed, d.received])
  return samples
}
