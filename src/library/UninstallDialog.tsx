import { useEffect, useState } from 'react'
import { Trash2 } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Check, Modal } from '@/ui'
import { errorText, on } from '@/lib/bridge'
import { formatBytes } from '@/lib/downloads'
import { launcherName } from '@/lib/launchers'
import { gameLogs, isWindowsHost, library, type LibraryGame, type UninstallPlan } from '@/lib/library'
import { screenshots } from '@/lib/screenshots'
import { useT } from '@/i18n'
import { type Translator } from '@/i18n/core'

/** What the dialog needs of a game: a Library row, or a row of Settings > Storage. */
export type UninstallTarget = Pick<LibraryGame, 'id' | 'title' | 'installDir'> & { launcher?: string | null }

/** How far deleting a game's files has got (library.rs `DeleteProgress`). */
type DeleteProgress = { id: string; removed: number; total: number; done: boolean }

/** The words for where deleted files go: the Recycle Bin here, the Trash on Linux. */
const binWords = (key: string) => `library.uninstall.${key}${isWindowsHost() ? 'Bin' : 'Trash'}`

/** The start of library.rs's answer when the Recycle Bin would not take it after all. */
const BIN_REFUSED = 'Could not move it to the'

/** "1,284 files, 12.4 GB": what goes. */
function amount(t: Translator['t'], files: number, bytes: number): string {
  return t('library.uninstall.files', { count: files, size: formatBytes(bytes) })
}

/**
 * The one uninstall dialog, for one game or several (Settings > Storage): it
 * asks first, with the choice to keep the files, and shows the files going
 * the way moving a game shows them copied (KB-0304, KB-0305).
 *
 * Before the button does anything it shows exactly what would go, worked out
 * on the PC (src-tauri safe_delete.rs, KB-0375): the folder, how much, what
 * stays, and whether the Recycle Bin can take it. A game Kryoto did not
 * install only leaves the Library; one whose folder is not provably its own
 * says why and deletes nothing.
 */
export function UninstallDialog({
  games,
  onClose,
  onDone,
}: {
  games: UninstallTarget[]
  onClose: () => void
  /** After the last one: whether files were deleted, and the games that went. */
  onDone: (deleted: boolean, gone: string[]) => void
}) {
  const t = useT()
  const one = games.length === 1 ? games[0]! : null
  // Another launcher's game is only ever taken off the list.
  const keeper = one ? launcherName(one.launcher) : null
  const ours = games.filter((g) => !launcherName(g.launcher))
  const [deleteFiles, setDeleteFiles] = useState(ours.length > 0)
  const [deletePrefix, setDeletePrefix] = useState(false)
  const [hasPrefix, setHasPrefix] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [current, setCurrent] = useState<string | null>(null)
  const [progress, setProgress] = useState<DeleteProgress | null>(null)
  /** What each game's uninstall would do, by id; missing while it is worked out. */
  const [plans, setPlans] = useState<Record<string, UninstallPlan>>({})
  /** The Recycle Bin refused these after all: the player may delete them for good. */
  const [forGood, setForGood] = useState<string[]>([])
  /** Each game's screenshots (library/Screenshots.tsx): they stay unless the player says. */
  const [shots, setShots] = useState<Record<string, { count: number; folder: string }>>({})
  const [deleteShots, setDeleteShots] = useState(false)
  const allIds = games.map((g) => g.id).join('\n')
  useEffect(() => {
    let off = false
    for (const id of allIds.split('\n').filter(Boolean)) {
      screenshots
        .list(id)
        .then((r) => !off && r.shots.length && setShots((s) => ({ ...s, [id]: { count: r.shots.length, folder: r.folder } })))
        .catch(() => {})
    }
    return () => {
      off = true
    }
  }, [allIds])
  const shotTotal = Object.values(shots).reduce((n, s) => n + s.count, 0)
  const oneId = one?.id ?? null
  const ids = ours.map((g) => g.id).join('\n')
  useEffect(() => {
    if (!oneId) return
    let off = false
    gameLogs.prefix(oneId).then((p) => !off && setHasPrefix(!!p)).catch(() => {})
    return () => {
      off = true
    }
  }, [oneId])
  useEffect(() => {
    let off = false
    const all = ids ? ids.split('\n') : []
    void (async () => {
      for (const id of all) {
        const plan = await library.uninstallPlan(id, all).catch(
          (e: unknown): UninstallPlan => ({ kind: 'refused', reason: errorText(e), folder: null, whole: false, files: 0, bytes: 0, keptFiles: 0, keptBytes: 0, bin: false, binNote: null }),
        )
        if (off) return
        setPlans((p) => ({ ...p, [id]: plan }))
      }
    })()
    return () => {
      off = true
    }
  }, [ids])
  useEffect(() => {
    let cancelled = false
    let stop: (() => void) | undefined
    void on<DeleteProgress>('library-uninstall', (p) => {
      if (!cancelled) setProgress(p.done ? null : p)
    }).then((fn) => {
      if (cancelled) fn()
      else stop = fn
    })
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])

  const planned = ours.every((g) => plans[g.id])
  const deleting = (id: string) => deleteFiles && plans[id]?.kind === 'delete'
  const permanent = (id: string) => deleting(id) && (!plans[id]!.bin || forGood.includes(id))
  const anyDelete = ours.some((g) => plans[g.id]?.kind === 'delete')
  const allForGood = anyDelete && deleteFiles && ours.filter((g) => deleting(g.id)).every((g) => permanent(g.id))

  const uninstall = async () => {
    setBusy(true)
    setError(null)
    const gone: string[] = []
    let deleted = false
    // Only games whose files go may share a folder, and they go first: one
    // that keeps its files still holds the folder around it while that is
    // deleted, which it no longer would once it had left the Library.
    const going = games.filter((g) => deleting(g.id))
    const together = going.map((g) => g.id)
    try {
      for (const g of [...going, ...games.filter((x) => !deleting(x.id))]) {
        setCurrent(g.id)
        try {
          deleted = (await library.remove(g.id, deleting(g.id), hasPrefix && deletePrefix, together, permanent(g.id))) || deleted
        } catch (e) {
          const text = errorText(e)
          if (text.startsWith(BIN_REFUSED)) setForGood((f) => [...f, g.id])
          // Of several, which one it was.
          throw one ? e : new Error(`${g.title}: ${text}`)
        }
        gone.push(g.id)
        if (deleteShots && shots[g.id]) {
          await screenshots.forgetGame(g.id).catch((e: unknown) => {
            throw new Error(t('library.uninstall.screenshotsStayed', { title: g.title, error: errorText(e) }))
          })
        }
      }
      onDone(deleted, gone)
    } catch (e) {
      // Open, with what went wrong; the ones before it are gone all the same,
      // and the screen behind follows the library when this closes.
      setError(errorText(e))
      setBusy(false)
      setCurrent(null)
    }
  }

  const label = one ? one.title : t('library.uninstall.gamesCount', { count: games.length })
  const working = games.find((g) => g.id === current)
  const onePlan = one ? plans[one.id] : undefined
  const button = keeper || (one && onePlan && onePlan.kind !== 'delete') || !deleteFiles ? t('game.menu.removeFromLibrary') : allForGood || forGood.length ? t('library.deleteForGood') : t('game.menu.uninstall')
  return (
    <Modal
      title={keeper || onePlan?.kind === 'listOnly' ? t('library.uninstall.removeTitle', { title: label }) : t('library.uninstall.uninstallTitle', { title: label })}
      onClose={busy ? () => {} : onClose}
      footer={
        <>
          <Button variant="ghost" disabled={busy} onClick={onClose}>
            {t('common.cancel')}
          </Button>
          <Button variant="danger" disabled={busy || !planned} onClick={() => void uninstall()}>
            <Trash2 className="size-3.5" />
            {busy ? t('library.uninstalling') : button}
          </Button>
        </>
      }
    >
      {keeper ? (
        <p className="text-xs text-muted-foreground">{t('library.itStaysInstalledInKeeper', { keeper })}</p>
      ) : !planned ? (
        <div className="grid gap-1.5" role="status">
          <Caption>{t('library.checkingWhatWouldBeDeleted')}</Caption>
          <AsciiBar fraction={null} cells={24} showPct={false} />
        </div>
      ) : one && onePlan ? (
        <OnePlan plan={onePlan} deleteFiles={deleteFiles} setDeleteFiles={setDeleteFiles} busy={busy} forGood={forGood.includes(one.id)} />
      ) : (
        <>
          {anyDelete ? <Check checked={deleteFiles} disabled={busy} onChange={setDeleteFiles} label={t('library.deleteTheGamesFiles')} /> : null}
          <ul className="grid gap-1 text-[11px] text-muted-foreground">
            {ours.map((g) => {
              const p = plans[g.id]!
              const what =
                p.kind === 'delete'
                  ? p.bin && !forGood.includes(g.id)
                    ? formatBytes(p.bytes)
                    : t('library.uninstall.sizeForGood', { size: formatBytes(p.bytes) })
                  : p.kind === 'listOnly'
                    ? t('library.onlyLeavesTheLibrary')
                    : t('library.nothingDeleted')
              return (
                <li key={g.id} className="grid min-w-0" title={p.reason ?? p.folder ?? g.installDir}>
                  <span className="truncate">
                    <span className="text-foreground">{g.title}</span> · {what}
                  </span>
                  {p.kind !== 'delete' && p.reason ? <span className="truncate">{p.reason}</span> : null}
                </li>
              )
            })}
          </ul>
          {deleteFiles && ours.some((g) => deleting(g.id) && !plans[g.id]!.bin) ? (
            <p className="text-xs text-warning">{t(binWords('someTooBig'))}</p>
          ) : null}
        </>
      )}
      {hasPrefix ? (
        <Check
          checked={deletePrefix}
          disabled={busy}
          onChange={setDeletePrefix}
          label={t('library.alsoDeleteItsWinePrefix')}
        />
      ) : null}
      {shotTotal ? (
        <div className="grid gap-1">
          <Check
            checked={deleteShots}
            disabled={busy}
            onChange={setDeleteShots}
            label={t(one ? 'library.uninstall.alsoItsScreenshots' : 'library.uninstall.alsoTheirScreenshots', { count: shotTotal })}
          />
          <p className="select-text break-words text-[11px] text-muted-foreground">
            {deleteShots
              ? t(binWords(one ? 'itsFolderTo' : 'theirFoldersTo'))
              : one && shots[one.id]
                ? t('library.uninstall.shotsStayIn', { folder: shots[one.id]!.folder })
                : t('library.theyStayInTheScreenshots')}
          </p>
        </div>
      ) : null}
      {keeper || !planned ? null : (
        <p className="text-xs leading-relaxed text-muted-foreground">
          {t('library.kryotoOnlyDeletesFilesIt')}
        </p>
      )}
      {busy && working && deleting(working.id) ? (
        <div className="kryo-radius grid gap-1.5 border border-border p-3" role="status">
          <Caption>
            {t('library.uninstall.deletingTitle', { title: working.title })}
            {progress && progress.id === working.id && progress.total
              ? ` · ${t('library.uninstall.doneOfTotal', { done: formatBytes(progress.removed), total: formatBytes(progress.total) })}`
              : ''}
          </Caption>
          <AsciiBar
            fraction={progress && progress.id === working.id && progress.total ? progress.removed / progress.total : null}
            cells={36}
          />
        </div>
      ) : null}
      {error ? (
        <p className="text-xs text-destructive">
          {error}
          {forGood.length ? ` ${t(binWords('pressForGood'))}` : ''}
        </p>
      ) : null}
    </Modal>
  )
}

/** One game: the exact folder, how much goes, what stays, and where it goes. */
function OnePlan({
  plan,
  deleteFiles,
  setDeleteFiles,
  busy,
  forGood,
}: {
  plan: UninstallPlan
  deleteFiles: boolean
  setDeleteFiles: (on: boolean) => void
  busy: boolean
  forGood: boolean
}) {
  const t = useT()
  if (plan.kind === 'listOnly') return <p className="text-xs text-muted-foreground">{plan.reason}</p>
  if (plan.kind === 'refused') {
    return (
      <div className="kryo-radius grid gap-1.5 border border-warning/50 bg-warning/10 p-3 text-xs">
        <p className="select-text break-words text-foreground">{plan.reason}</p>
        <p className="text-muted-foreground">{t('library.nothingWillBeDeletedYou')}</p>
      </div>
    )
  }
  return (
    <>
      <Check checked={deleteFiles} disabled={busy} onChange={setDeleteFiles} label={t('library.deleteTheGamesFiles2')} />
      {deleteFiles ? (
        <div className="grid gap-1 text-[11px] text-muted-foreground">
          <p className="kryo-ascii-art select-text break-all text-foreground">{plan.folder}</p>
          <p>
            {plan.whole ? t('library.uninstall.wholeFolder', { files: amount(t, plan.files, plan.bytes) }) : t('library.uninstall.filesGo', { files: amount(t, plan.files, plan.bytes) })}
          </p>
          {plan.keptFiles ? (
            <p>{t('library.uninstall.keptThere', { files: amount(t, plan.keptFiles, plan.keptBytes) })}</p>
          ) : null}
          {plan.bin && !forGood ? (
            <p>{t(binWords('theyGoTo'))}</p>
          ) : (
            <p className="text-warning">{`${plan.binNote ?? t(binWords('didNotTake'))} ${t('library.uninstall.forGoodNote')}`}</p>
          )}
        </div>
      ) : null}
    </>
  )
}
