import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { pickPath } from '@/lib/pick'
import { FolderInput, FolderOpen, HardDrive, Plus, Star, Trash2 } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Check, Dropdown, IconButton, inputCls, Section } from '@/ui'
import { call, errorText, isTauri, on } from '@/lib/bridge'
import { formatBytes } from '@/lib/downloads'
import { isWindowsHost, library } from '@/lib/library'
import { byTitle, formatLastPlayed } from '@/lib/format'
import { launcherName } from '@/lib/launchers'
import { settingsApi } from '@/lib/settings'
import { openLibrary } from '@/lib/window'
import { useDiskSizes } from '@/hooks/useDiskSizes'
import { UninstallDialog } from '@/library/UninstallDialog'
import { cn } from '@/lib/utils'
import { anchorId } from '@/lib/setting-anchor'
import { useI18n, useT } from '@/i18n'
import type { Translator } from '@/i18n/core'

type Tr = Translator['t']

const movingLine = (t: Tr, title: string | undefined) => (title ? t('settings.storage.moving', { title }) : t('settings.storage.movingGame'))

type StoredGame = {
  id: string
  title: string
  folder: string
  lastPlayed: number | null
  cover: string | null
  nsfw: boolean
  /** Brought over from Hydra. */
  fromHydra?: boolean
  /** Outside the library folders: why it cannot be moved in (null when it can). */
  blocked?: string | null
  /** The launcher that keeps it. */
  launcher?: string | null
  version?: string | null
}
type Folder = {
  path: string
  drive: string
  isDefault: boolean
  exists: boolean
  total: number
  free: number
  games: StoredGame[]
  /** A whole drive or the home folder, added before Kryoto refused those (KB-0375). */
  warning?: string | null
}
type Overview = {
  folders: Folder[]
  elsewhere: StoredGame[]
  /** Moves that stopped partway: where the game is and what to do (KB-0605). */
  unfinished?: string[]
}
type MoveProgress = { id: string; copied: number; total: number; done: boolean; error: string | null }

const SEG = 48

/** Sizes as they are measured, by game. */
type Sizes = Record<string, { bytes: number } | undefined>

const lastPart = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path

/** A folder in a list: its drive and name, or its whole path where that alone would read the same as another's. */
function folderLabel(f: Folder, all: Folder[]): string {
  const twin = all.some((o) => o !== f && o.drive === f.drive && lastPart(o.path) === lastPart(f.path))
  return twin ? f.path : `${f.drive} ${lastPart(f.path)}`
}

/** The drive in whole blocks: this client's games, everything else, free. */
function DriveBar({ f, gamesBytes }: { f: Folder; gamesBytes: number }) {
  const games = f.total ? Math.max(gamesBytes > 0 ? 1 : 0, Math.round((gamesBytes / f.total) * SEG)) : 0
  const used = f.total ? Math.round(((f.total - f.free) / f.total) * SEG) : 0
  const other = Math.max(0, used - games)
  return (
    <div className="flex h-4 gap-[2px]" aria-hidden>
      {Array.from({ length: SEG }).map((_, i) => (
        <span
          key={i}
          className={cn('h-full flex-1', i < games ? 'bg-foreground' : i < games + other ? 'bg-foreground/35' : 'bg-secondary')}
        />
      ))}
    </div>
  )
}

function Swatch({ tone }: { tone: 'games' | 'other' | 'free' }) {
  return <span className={cn('inline-block size-2.5', tone === 'games' ? 'bg-foreground' : tone === 'other' ? 'bg-foreground/35' : 'bg-secondary')} />
}

/**
 * Settings > Storage - Steam's storage manager. Every library folder across
 * the top, the selected one's drive as a bar (this client's games, everything
 * else, free), and its games by size. Tick games to move them to another
 * folder or uninstall them. New downloads go to the default folder (the star).
 * The page is there at once: sizes fill in behind it, one game at a time, and
 * are remembered, so only a game that moved or updated is walked again.
 */
export function StoragePane({ onChanged }: { onChanged: () => void }) {
  const t = useT()
  const [data, setData] = useState<Overview | null>(null)
  const [at, setAt] = useState(0)
  const [picked, setPicked] = useState<Set<string>>(new Set())
  const [target, setTarget] = useState<string>('')
  const [busy, setBusy] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [moving, setMoving] = useState<MoveProgress | null>(null)
  /** The games the uninstall dialog is asking about. */
  const [uninstalling, setUninstalling] = useState<StoredGame[] | null>(null)

  const load = useCallback(async () => {
    try {
      const o = await call<Overview>('storage_overview')
      setData(o)
      setAt((i) => Math.min(i, Math.max(0, o.folders.length - 1)))
    } catch (e) {
      setError(errorText(e))
    }
  }, [])
  // A folder that has gone is forgotten as the page opens: the rest of the page follows.
  useEffect(() => {
    void load().then(onChanged)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [load])
  useEffect(() => {
    // Unsubscribed even when the page closes before the listener is in place
    // (KB-0309): it used to stay subscribed for the rest of the session.
    let cancelled = false
    let stop: (() => void) | undefined
    void on<MoveProgress>('storage-move', (p) => {
      if (cancelled) return
      setMoving(p.done ? null : p)
      // A finished move can still carry a note: the old folder was left behind.
      if (p.done && p.error) setError(p.error)
    }).then((fn) => {
      if (cancelled) fn()
      else stop = fn
    })
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])

  const folder = data?.folders[at] ?? null
  const others = useMemo(() => (data?.folders ?? []).filter((_, i) => i !== at), [data, at])
  // Another launcher's games are not ours to measure, and it can take minutes.
  const measured = useMemo(
    () =>
      [...(folder?.games ?? []), ...(data?.elsewhere ?? []).filter((g) => !g.blocked)].map((g) => ({
        id: g.id,
        installDir: g.folder,
        version: g.version ?? null,
      })),
    [folder, data],
  )
  const { sizes, measuring } = useDiskSizes(measured, true, 'kryoto.storage.sizes')
  useEffect(() => {
    setPicked(new Set())
    setTarget(others[0]?.path ?? '')
  }, [at, others])

  const run = async (label: string, job: () => Promise<unknown>) => {
    setBusy(label)
    setError(null)
    try {
      await job()
      await settingsApi.reload().catch(() => {})
      onChanged()
      await load()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(null)
    }
  }

  /** Adding a folder: the picker is open, and the path can be typed meanwhile. */
  const [adding, setAdding] = useState(false)
  const [typed, setTyped] = useState('')
  /** The picker has not answered for a while (KB-0042: a Steam Deck's never came). */
  const [slowPicker, setSlowPicker] = useState(false)
  const addPath = (path: string) =>
    run('add', async () => {
      await call('storage_add_folder', { path })
      setAdding(false)
      setTyped('')
    })
  const addFolder = async () => {
    if (!isTauri()) return addPath('E:\\Kryoto Games')
    // The typed path is there at once, beside the picker, and nothing waits
    // on the picker: one that never opens or never answers (behind Kryoto,
    // Game Mode on a Steam Deck) leaves the field to use (KB-0042, KB-0020).
    setAdding(true)
    setSlowPicker(false)
    setError(null)
    const slow = window.setTimeout(() => setSlowPicker(true), 15_000)
    try {
      const dir = await pickPath({ directory: true, title: t('downloads.page.addLibraryFolder') })
      if (typeof dir === 'string' && dir) await addPath(dir)
    } catch (e) {
      setError(t('settings.storage.windowDidNotOpen', { reason: errorText(e) }))
    } finally {
      window.clearTimeout(slow)
      setSlowPicker(false)
    }
  }

  if (!data) {
    return error ? <p className="text-xs text-destructive">{error}</p> : <AsciiBar fraction={null} cells={16} showPct={false} />
  }
  const gamesBytes = (folder?.games ?? []).reduce((sum, g) => sum + (sizes[g.id]?.bytes ?? 0), 0)

  const toggle = (id: string) =>
    setPicked((p) => {
      const next = new Set(p)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  const pickedGames = folder?.games.filter((g) => picked.has(g.id)) ?? []

  return (
    <div className="grid grid-cols-1 gap-5">
      {data.unfinished?.map((note) => (
        <p key={note} role="status" className="text-[11px] text-warning">
          {note}
        </p>
      ))}
      <div id={anchorId('library-folders')} className="flex flex-wrap gap-2">
        {data.folders.map((f, i) => (
          <button
            key={f.path}
            type="button"
            onClick={() => setAt(i)}
            aria-pressed={i === at}
            className={cn(
              'kryo-radius grid min-w-44 gap-1 border px-3 py-2.5 text-left transition-colors',
              i === at ? 'border-foreground bg-secondary' : 'border-border hover:border-foreground/50',
            )}
          >
            <span className="flex items-center gap-2 text-xs font-bold text-foreground">
              <HardDrive className="size-3.5" />
              <span className="max-w-52 truncate" title={f.path}>
                {folderLabel(f, data.folders)}
              </span>
              {f.isDefault ? <Star className="size-3 fill-current text-warning" aria-label={t('downloads.folder.default')} /> : null}
            </span>
            <span className="text-[10px] tabular-nums text-muted-foreground">
              {f.total ? t('boot.setup.folderFreeOf', { free: formatBytes(f.free), total: formatBytes(f.total) }) : t('settings.storage.notAvailable')}
            </span>
          </button>
        ))}
        <button
          type="button"
          onClick={() => void addFolder()}
          disabled={!!busy}
          aria-label={t('downloads.page.addLibraryFolder')}
          title={t('downloads.page.addLibraryFolder')}
          className="kryo-radius grid min-w-16 place-items-center border border-dashed border-border text-muted-foreground transition-colors hover:border-foreground hover:text-foreground"
        >
          <Plus className="size-4" />
        </button>
      </div>
      {adding ? (
        <form
          className="grid gap-1.5"
          onSubmit={(e) => {
            e.preventDefault()
            if (typed.trim()) void addPath(typed.trim())
          }}
        >
          <div className="flex flex-wrap items-center gap-2">
            <input
              value={typed}
              onChange={(e) => setTyped(e.target.value)}
              placeholder={isWindowsHost() ? 'D:\\Kryoto Games' : '/home/deck/Games'}
              aria-label={t('settings.storage.path')}
              className={cn(inputCls, 'min-w-0 grow basis-64')}
            />
            <Button size="sm" type="submit" disabled={!typed.trim() || !!busy}>
              <Plus className="size-3" />
              {t('shell.previewReport.addFile')}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setAdding(false)}>
              {t('common.cancel')}
            </Button>
          </div>
          <span className="text-[11px] text-muted-foreground">
            {slowPicker
              ? t('settings.storage.noWindow')
              : t('settings.storage.pickInWindow')}
          </span>
        </form>
      ) : null}

      {folder ? (
        <>
          <section className="grid gap-3">
            <div className="flex items-start justify-between gap-3 max-sm:flex-wrap">
              <div className="grid min-w-0 gap-1">
                <p className="kryo-ascii-art select-text truncate text-[11px] text-foreground">{folder.path}</p>
                <Caption>
                  {folder.isDefault ? t('settings.storage.newGamesHere') : t('downloads.folder.radiogroup')}
                  {folder.exists ? '' : ' · missing'}
                </Caption>
                {folder.warning ? <p className="text-[11px] text-warning">{folder.warning}</p> : null}
              </div>
              <div className="flex shrink-0 gap-1.5">
                {!folder.isDefault ? (
                  <Button size="sm" disabled={!!busy} onClick={() => run('default', () => call('storage_set_default', { path: folder.path }))}>
                    <Star className="size-3" />
                    {t('settings.storage.makeDefault')}
                  </Button>
                ) : null}
                <IconButton label={t('game.menu.openFolder')} className="size-7" onClick={() => void library.openFolder(folder.path, true)}>
                  <FolderOpen className="size-3.5" />
                </IconButton>
                {!folder.isDefault ? (
                  <IconButton
                    label={t('settings.storage.stopUsing')}
                    className="size-7 hover:border-destructive hover:text-destructive"
                    disabled={!!busy}
                    onClick={() => void run('remove', () => call('storage_remove_folder', { path: folder.path }))}
                  >
                    <Trash2 className="size-3.5" />
                  </IconButton>
                ) : null}
              </div>
            </div>
            <DriveBar f={folder} gamesBytes={gamesBytes} />
            <dl className="grid grid-cols-3 gap-x-6 gap-y-1 max-sm:grid-cols-1 text-[10px] uppercase tracking-wider text-muted-foreground">
              <Legend tone="games" label={t('settings.storage.kryotoGames')} value={measuring ? '...' : formatBytes(gamesBytes)} />
              <Legend tone="other" label={t('settings.storage.other')} value={measuring ? '...' : formatBytes(Math.max(0, folder.total - folder.free - gamesBytes))} />
              <Legend tone="free" label={t('settings.storage.free')} value={formatBytes(folder.free)} />
            </dl>
          </section>

          <section className="grid grid-cols-1 gap-2">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <Caption>
                {t('settings.storage.count', { count: folder.games.length })}
              </Caption>
              <div className="flex min-w-0 flex-wrap items-center gap-2">
                {others.length ? (
                  <>
                    <Dropdown
                      className="w-56"
                      label={t('settings.storage.moveTo')}
                      value={target}
                      options={others.map((o) => ({ value: o.path, label: folderLabel(o, data.folders), hint: formatBytes(o.free) }))}
                      onChange={setTarget}
                    />
                    <Button
                      size="sm"
                      disabled={!pickedGames.length || !target || !!busy}
                      onClick={() =>
                        void run('move', async () => {
                          for (const g of pickedGames) await call('storage_move', { id: g.id, to: target })
                          setPicked(new Set())
                        })
                      }
                    >
                      <FolderInput className="size-3" />
                      {t('settings.storage.move')}
                    </Button>
                  </>
                ) : (
                  <span className="text-[11px] text-muted-foreground">{t('settings.storage.addAnother')}</span>
                )}
                {/* The same dialog as everywhere else: asks first, keep or delete
                    the files, and shows them going (KB-0304, KB-0305). */}
                <Button size="sm" variant="danger" disabled={!pickedGames.length || !!busy} onClick={() => setUninstalling(pickedGames)}>
                  <Trash2 className="size-3" />
                  {t('game.menu.uninstall')}
                </Button>
              </div>
            </div>
            {moving ? (
              <div className="kryo-radius grid gap-1.5 border border-border p-3">
                <Caption>{movingLine(t, data.folders.flatMap((f) => f.games).find((g) => g.id === moving.id)?.title)}</Caption>
                <AsciiBar fraction={moving.total ? moving.copied / moving.total : null} cells={36} />
              </div>
            ) : null}
            {busy === 'move' && !moving ? <AsciiBar fraction={null} cells={24} showPct={false} className="text-muted-foreground" /> : null}
            <GameTable games={folder.games} sizes={sizes} settled={!measuring} picked={picked} onToggle={toggle} />
          </section>
        </>
      ) : null}

      {data.elsewhere.length ? <Elsewhere games={data.elsewhere} sizes={sizes} settled={!measuring} folders={data.folders} busy={!!busy} moving={moving} run={run} /> : null}
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
      {uninstalling ? (
        <UninstallDialog
          games={uninstalling.map((g) => ({ id: g.id, title: g.title, installDir: g.folder, launcher: g.launcher ?? null }))}
          // Closed after a failure, some may have gone already: the page reads the folders again either way.
          onClose={() => {
            setUninstalling(null)
            void load().then(onChanged)
          }}
          onDone={() => {
            setUninstalling(null)
            setPicked(new Set())
            void load().then(onChanged)
          }}
        />
      ) : null}
    </div>
  )
}

/**
 * Games added from elsewhere on the PC (brought over from Hydra, or picked in
 * Add a game): where each one is, and a way to bring them into a Kryoto
 * library folder, so every game sits in one place. Moving takes the game's
 * whole folder, keeps its play time and settings, and asks first: anything
 * else that points at the old place (Hydra, a shortcut) will not find it.
 *
 * Games another launcher keeps cannot move, so they are one line, not a row
 * each: there is nothing to do with them here, and a Steam library is long.
 */
function Elsewhere({
  games: all,
  sizes,
  settled,
  folders,
  busy,
  moving,
  run,
}: {
  games: StoredGame[]
  sizes: Sizes
  settled: boolean
  folders: Folder[]
  busy: boolean
  moving: MoveProgress | null
  run: (label: string, job: () => Promise<unknown>) => Promise<void>
}) {
  const { t, language } = useI18n()
  const [picked, setPicked] = useState<Set<string>>(new Set())
  const [target, setTarget] = useState(() => folders.find((f) => f.isDefault)?.path ?? folders[0]?.path ?? '')
  const [asking, setAsking] = useState(false)
  const kept = all.filter((g) => g.launcher)
  const keepers = [...new Set(kept.map((g) => launcherName(g.launcher) ?? t('settings.storage.anotherLauncher')))]
  const games = all.filter((g) => !g.launcher)
  const movable = games.filter((g) => !g.blocked)
  const chosen = movable.filter((g) => picked.has(g.id))
  const bytes = chosen.reduce((s, g) => s + (sizes[g.id]?.bytes ?? 0), 0)
  const dest = folders.find((f) => f.path === target)
  const hydra = chosen.some((g) => g.fromHydra)
  const toggle = (id: string) =>
    setPicked((p) => {
      const next = new Set(p)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  const move = () =>
    void run('move', async () => {
      setAsking(false)
      for (const g of chosen) await call('storage_move', { id: g.id, to: target })
      setPicked(new Set())
    })
  const keptLine = kept.length ? (
    <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-muted-foreground">
      {t('settings.storage.kept', { count: kept.length, launchers: new Intl.ListFormat(language).format(keepers) })}
      <Button size="sm" variant="ghost" onClick={openLibrary}>
        {t('settings.storage.openLibrary')}
      </Button>
    </p>
  ) : null
  if (!games.length) return keptLine
  return (
    <section className="grid gap-2">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="grid gap-0.5">
          <Caption>{t('settings.storage.elsewhere', { count: games.length })}</Caption>
          <span className="text-[11px] text-muted-foreground">{t('settings.storage.elsewhereHint')}</span>
        </div>
        {movable.length ? (
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <Dropdown
              className="w-56 max-w-full"
              label={t('settings.storage.moveInto')}
              value={target}
              options={folders.map((o) => ({ value: o.path, label: folderLabel(o, folders), hint: formatBytes(o.free) }))}
              onChange={setTarget}
            />
            <Button size="sm" disabled={!chosen.length || !target || busy} onClick={() => setAsking(true)}>
              <FolderInput className="size-3" />
              {t('settings.storage.moveIntoKryoto')}
            </Button>
          </div>
        ) : null}
      </div>
      {asking && chosen.length ? (
        <div role="alertdialog" aria-label={t('settings.storage.moveThese')} className="kryo-radius grid gap-2 border border-warning/50 bg-warning/10 p-3 text-xs">
          <p className="text-foreground">
            {chosen.length === 1
              ? t('settings.storage.moveOneInto', { title: chosen[0]!.title, size: formatBytes(bytes), folder: target })
              : t('settings.storage.moveInto', { count: chosen.length, size: formatBytes(bytes), folder: target })}{' '}
            {t('settings.storage.moveIntoHow')}
            {dest && dest.free < bytes ? ` ${t('settings.storage.moveNoRoom')}` : ''}
          </p>
          <p className="text-muted-foreground">
            {t(hydra ? 'settings.storage.moveHydra' : 'settings.storage.moveShortcuts')}
          </p>
          <div className="flex gap-2">
            <Button size="sm" variant="primary" onClick={move}>
              {t('settings.storage.move')}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setAsking(false)}>
              {t('common.cancel')}
            </Button>
          </div>
        </div>
      ) : null}
      {moving && games.some((g) => g.id === moving.id) ? (
        <div className="kryo-radius grid gap-1.5 border border-border p-3">
          <Caption>{movingLine(t, games.find((g) => g.id === moving.id)?.title)}</Caption>
          <AsciiBar fraction={moving.total ? moving.copied / moving.total : null} cells={36} />
        </div>
      ) : null}
      <GameTable
        games={games}
        sizes={sizes}
        settled={settled}
        picked={picked}
        onToggle={toggle}
        showFolder
        onRemove={(g) => void run('remove', () => library.remove(g.id, false))}
      />
      {keptLine}
    </section>
  )
}

/** Settings > Storage > Download folder: empty is inside the library folder. */
export function DownloadFolder({ value, onChange }: { value: string; onChange: (dir: string) => void }) {
  const t = useT()
  const [error, setError] = useState<string | null>(null)
  const choose = async () => {
    setError(null)
    try {
      const dir = await pickPath({ directory: true, title: t('settings.storage.downloadGamesTo'), defaultPath: value || undefined })
      if (typeof dir === 'string' && dir) onChange(dir)
    } catch (e) {
      setError(t('settings.storage.pickerFailed', { reason: errorText(e) }))
    }
  }
  return (
    <div className="grid gap-1.5">
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" onClick={() => choose()}>
          <FolderOpen className="size-3" />
          {value ? t('settings.storage.changeFolder') : t('settings.storage.chooseAFolder')}
        </Button>
        {value ? (
          <>
            <span className="kryo-ascii-art min-w-0 select-text truncate text-[11px] text-foreground">{value}</span>
            <Button size="sm" variant="ghost" onClick={() => onChange('')}>
              {t('settings.storage.useLibraryFolder')}
            </Button>
          </>
        ) : (
          <span className="text-[11px] text-muted-foreground">{t('settings.storage.insideLibrary')}</span>
        )}
      </div>
      {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
    </div>
  )
}

type LeftoverPrefix = { id: string; path: string; bytes: number; modified: number | null }

/**
 * Settings > Storage on Linux: Wine prefixes left by games no longer in the
 * library. Only drawn when there are some. Deleting one asks first, because a
 * game's saves can live in its prefix.
 */
export function LeftoverPrefixes() {
  const t = useT()
  const [list, setList] = useState<LeftoverPrefix[] | null>(null)
  const [asking, setAsking] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const load = useCallback(() => {
    call<LeftoverPrefix[]>('storage_leftover_prefixes').then(setList).catch((e: unknown) => setError(errorText(e)))
  }, [])
  useEffect(load, [load])
  const remove = async (id: string) => {
    setBusy(true)
    setError(null)
    try {
      await call('storage_delete_prefix', { id })
      setAsking(null)
      load()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  if (!list?.length && !error) return null
  return (
    <Section
      title={t('settings.storage.leftoverWinePrefixes')}
      anchor="leftover-prefixes"
      hint={t('settings.storage.prefixesHint')}
    >
      <ul className="kryo-radius grid gap-px overflow-hidden border border-border bg-border">
        {(list ?? []).map((p) => (
          <li key={p.id} className="grid gap-2 bg-card px-3 py-2.5">
            <div className="flex items-center gap-3">
              <span className="grid min-w-0 grow">
                <b className="truncate text-xs text-foreground">{p.id}</b>
                <span className="truncate text-[10px] text-muted-foreground" title={p.path}>
                  {formatBytes(p.bytes)}
                  {p.modified ? ` · ${t('settings.storage.lastUsed', { when: formatLastPlayed(t, p.modified) })}` : ''}
                </span>
              </span>
              <IconButton label={t('game.menu.openFolder')} className="size-7" onClick={() => void library.openFolder(p.path)}>
                <FolderOpen className="size-3.5" />
              </IconButton>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => setAsking(p.id)}>
                <Trash2 className="size-3" />
                {t('chat.pane.delete')}
              </Button>
            </div>
            {asking === p.id ? (
              <div role="alertdialog" aria-label={t('settings.storage.deleteName', { name: p.id })} className="kryo-radius grid gap-2 border border-warning/50 bg-warning/10 p-3 text-xs">
                <p className="text-foreground">{t('settings.storage.deletePrefix')}</p>
                <div className="flex gap-2">
                  <Button size="sm" variant="danger" disabled={busy} onClick={() => remove(p.id)}>
                    {t('chat.pane.delete')}
                  </Button>
                  <Button size="sm" variant="ghost" disabled={busy} onClick={() => setAsking(null)}>
                    {t('common.cancel')}
                  </Button>
                </div>
              </div>
            ) : null}
          </li>
        ))}
      </ul>
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
    </Section>
  )
}

function Legend({ tone, label, value }: { tone: 'games' | 'other' | 'free'; label: string; value: string }) {
  return (
    <div className="flex items-center gap-1.5">
      <Swatch tone={tone} />
      <dt>{label}</dt>
      <dd className="m-0 tabular-nums text-foreground">{value}</dd>
    </div>
  )
}

/** How many rows a table shows before it asks. */
const ROWS = 6

function GameTable({
  games,
  sizes,
  settled,
  picked,
  onToggle,
  showFolder = false,
  onRemove,
}: {
  games: StoredGame[]
  sizes: Sizes
  /** Every size is in: the biggest go first then, in one move and not at each answer. */
  settled: boolean
  picked?: Set<string>
  onToggle?: (id: string) => void
  showFolder?: boolean
  /** Off the Library, for a row that cannot be moved. */
  onRemove?: (game: StoredGame) => void
}) {
  const t = useT()
  const [query, setQuery] = useState('')
  const [all, setAll] = useState(false)
  const order = useRef(sizes)
  if (settled) order.current = sizes
  const ranked = order.current
  const sorted = useMemo(
    () => games.slice().sort((a, b) => (ranked[b.id]?.bytes ?? 0) - (ranked[a.id]?.bytes ?? 0) || byTitle(a, b)),
    [games, ranked],
  )
  if (!games.length) return <p className="kryo-radius border border-dashed border-border p-4 text-center text-xs text-muted-foreground">{t('settings.storage.noGames')}</p>
  const words = query.trim().toLowerCase()
  const found = words ? sorted.filter((g) => g.title.toLowerCase().includes(words)) : sorted
  const shown = words || all ? found : found.slice(0, ROWS)
  return (
    <div className="grid grid-cols-1 gap-2">
      {games.length > ROWS ? <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t('settings.storage.searchCountGames', { count: games.length })} aria-label={t('settings.storage.searchThese')} className={inputCls} /> : null}
      <div className="kryo-radius overflow-hidden border border-border">
      <div className="grid grid-cols-[28px_minmax(0,1fr)_110px_96px] gap-3 border-b max-sm:grid-cols-[28px_minmax(0,1fr)_72px_60px] border-border bg-card px-3 py-2 text-[10px] uppercase tracking-wider text-muted-foreground">
        <span />
        <span>{t('shell.sites.name')}</span>
        <span>{t('common.sortLastPlayed')}</span>
        <span className="text-right">{t('game.page.size')}</span>
      </div>
      {shown.map((g) => (
        <div key={g.id} className="grid grid-cols-[28px_minmax(0,1fr)_110px_96px] items-center gap-3 border-b max-sm:grid-cols-[28px_minmax(0,1fr)_72px_60px] border-border px-3 py-2 last:border-b-0">
          {onToggle && !g.blocked ? (
            <Check checked={!!picked?.has(g.id)} onChange={() => onToggle(g.id)} label={<span className="sr-only">{t('settings.storage.selectTitle', { title: g.title })}</span>} />
          ) : onRemove ? (
            <IconButton label={t('settings.storage.removeFromLibrary', { title: g.title })} className="size-6 border-0" onClick={() => onRemove(g)}>
              <Trash2 className="size-3" />
            </IconButton>
          ) : (
            <span />
          )}
          <span className="grid min-w-0">
            <span className="truncate text-xs text-foreground" title={g.folder}>
              {g.title}
              {g.fromHydra ? <span className="ml-2 text-[10px] uppercase tracking-wider text-muted-foreground">{t('settings.storage.fromHydra')}</span> : null}
            </span>
            {showFolder ? (
              <span className="truncate text-[10px] text-muted-foreground" title={g.blocked ?? g.folder}>
                {g.blocked ?? g.folder}
              </span>
            ) : null}
          </span>
          <span className="text-[11px] text-muted-foreground">{formatLastPlayed(t, g.lastPlayed)}</span>
          <span className="text-right text-[11px] tabular-nums text-foreground">{g.blocked ? '' : sizes[g.id] ? formatBytes(sizes[g.id]!.bytes) : '...'}</span>
        </div>
      ))}
      {!shown.length ? <p className="p-4 text-center text-xs text-muted-foreground">{t('settings.storage.noGameCalled')}</p> : null}
      </div>
      {!words && found.length > ROWS ? (
        <Button size="sm" variant="ghost" className="w-fit" onClick={() => setAll(!all)} aria-expanded={all}>
          {all ? t('shots.card.showFewer') : t('shots.cloud.showAll', { count: found.length })}
        </Button>
      ) : null}
    </div>
  )
}
