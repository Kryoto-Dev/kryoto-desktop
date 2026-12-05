import { useEffect, useMemo, useState } from 'react'
import { AsciiBar, Button, Check, Modal } from '@/ui'
import { useT } from '@/i18n'
import { errorText, on } from '@/lib/bridge'
import { artSrc } from '@/lib/art'
import { adultBlur, useHideAdult, useShowAdult } from '@/lib/adult'
import { formatBytes } from '@/lib/downloads'
import { library, type LibraryGame } from '@/lib/library'
import { collections, installNeeds, onAskInstall, useCollections, type Collection, type CollectionGame, type CollectionUpdate } from '@/lib/collections'
import { useSettings } from '@/lib/settings'
import { usePromptTurn } from '@/lib/prompts'
import { FolderChoice, defaultFolder, useLibraryFolders } from '@/downloads/FolderChoice'
import { cn } from '@/lib/utils'

/**
 * Installing a kryo.to collection, and hearing when one gains a game.
 *
 * One dialog for both. Asked for (the sidebar, a collection's page in the
 * Store) it lists what this PC lacks; a collection that was installed and
 * gained games asks by itself, once, in its turn among the start-up prompts.
 * It shows the download and the room it takes first, and the games then join
 * the normal queue (collections.rs, downloads.rs `enqueue_collection`).
 */
export function CollectionInstall() {
  const state = useCollections()
  const [asked, setAsked] = useState<string | null>(null)
  useEffect(() => onAskInstall(setAsked), [])
  useEffect(() => {
    const off = on<string>('collection-install', setAsked)
    return () => void off.then((f) => f())
  }, [])
  const collection = asked ? (state.collections.find((c) => c.id === asked) ?? null) : null
  const update = state.updates[0] ?? null
  const turn = usePromptTurn('collection', !!update && !collection)

  if (collection) return <Dialog key={collection.id} collection={collection} installed={state.installed.includes(collection.id)} update={null} onClose={() => setAsked(null)} />
  if (!turn || !update) return null
  const owner = state.collections.find((c) => c.id === update.id)
  return owner ? <Dialog key={`${update.id}-update`} collection={owner} installed update={update} onClose={() => {}} /> : null
}

function Dialog({ collection, installed, update, onClose }: { collection: Collection; installed: boolean; update: CollectionUpdate | null; onClose: () => void }) {
  const t = useT()
  const settings = useSettings()
  const showAdult = useShowAdult()
  const hideAdult = useHideAdult()
  const [games, setGames] = useState<LibraryGame[] | null>(null)
  useEffect(() => {
    void library.list().then(setGames).catch(() => setGames([]))
  }, [])
  const onPc = useMemo(() => new Set((games ?? []).map((g) => g.slug).filter(Boolean)), [games])
  const offered = useMemo(() => (update ? update.added : collection.games.filter((g) => !onPc.has(g.slug))).filter((g) => !(hideAdult && g.nsfw)), [update, collection, onPc, hideAdult])
  const [unticked, setUnticked] = useState<Set<string>>(new Set())
  const picked = offered.filter((g) => !unticked.has(g.slug))
  const { folders, error: foldersError } = useLibraryFolders(true, collection.id)
  const [folder, setFolder] = useState<string | null>(null)
  const chosen = folder ?? defaultFolder(folders)?.path ?? null
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const needs = installNeeds(picked, !!settings?.extractInPlace)
  const room = folders?.find((f) => f.path === chosen) ?? null
  const short = !!room && room.total > 0 && room.free < needs.free
  const asks = !!settings?.askInstallFolder && (folders?.length ?? 0) > 1

  const run = (job: Promise<unknown>) => {
    setBusy(true)
    setError(null)
    job
      .then(onClose)
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false))
  }
  const install = () => run(collections.install(collection.id, picked.map((g) => g.slug), asks ? chosen : null))
  // Asked by itself: Later is the answer that stops it asking.
  const later = () => (update ? run(collections.later(collection.id)) : onClose())

  const n = offered.length
  const title = update ? t('library.collection.updatedTitle', { name: collection.name }) : t('library.collection.installTitle', { name: collection.name })
  const everything = !update && n === 0 && games !== null
  const onPcCount = collection.games.length - n
  return (
    <Modal
      title={title}
      onClose={later}
      footer={
        <>
          <Button variant="ghost" disabled={busy} onClick={later}>
            {update ? t('library.collection.later') : t('library.common.cancel')}
          </Button>
          {everything ? (
            installed ? null : (
              <Button variant="primary" disabled={busy} onClick={install}>
                {t('library.collection.watchForNew')}
              </Button>
            )
          ) : (
            <Button variant="primary" disabled={busy || picked.length === 0 || games === null} onClick={install}>
              {update ? t('library.collection.installNow') : t('library.collection.installCount', { count: picked.length })}
            </Button>
          )}
        </>
      }
    >
      {games === null ? <AsciiBar fraction={null} cells={24} showPct={false} className="text-muted-foreground" /> : null}
      {update ? (
        <p className="text-xs leading-relaxed text-muted-foreground">
          {needs.download
            ? t('library.collection.updateBodyWithSize', { count: n, size: formatBytes(needs.download) })
            : t('library.collection.updateBody', { count: n })}
        </p>
      ) : everything ? (
        <p className="text-xs leading-relaxed text-muted-foreground">
          {collection.games.length ? t('library.collection.allOnPc') : t('library.collection.empty')}{' '}
          {installed ? t('library.collection.willAsk') : t('library.collection.canAsk')}
        </p>
      ) : games !== null ? (
        <p className="text-xs leading-relaxed text-muted-foreground">
          {[
            onPcCount > 0 ? t('library.collection.someOnPc', { onPc: onPcCount, total: collection.games.length }) : null,
            onPcCount > 0 ? t('library.collection.restJoin') : t('library.collection.theyJoin'),
            collection.role === 'visitor' ? t('library.collection.alsoFollows') : null,
          ].filter(Boolean).join(' ')}
        </p>
      ) : null}
      {n > 0 ? (
        <ul className="grid max-h-64 min-h-[3.75rem] gap-1 overflow-auto">
          {offered.map((g) => (
            <Row
              key={g.slug}
              game={g}
              blur={!!adultBlur(g.nsfw, showAdult)}
              ticked={!unticked.has(g.slug)}
              onToggle={() =>
                setUnticked((s) => {
                  const next = new Set(s)
                  if (next.has(g.slug)) next.delete(g.slug)
                  else next.add(g.slug)
                  return next
                })
              }
            />
          ))}
        </ul>
      ) : null}
      {picked.length ? (
        <dl className="flex flex-wrap gap-x-6 gap-y-1 text-[10px] uppercase tracking-wider text-muted-foreground">
          <Figure label={t('library.collection.download')} value={needs.download ? formatBytes(needs.download) : t('library.collection.notListed')} />
          <Figure label={t('library.collection.freeSpaceNeeded')} value={needs.free ? t('library.collection.aboutSize', { size: formatBytes(needs.free) }) : t('library.collection.notListed')} warn={short} />
          {room?.total ? <Figure label={t('library.collection.freeOnDrive', { drive: room.drive })} value={formatBytes(room.free)} warn={short} /> : null}
        </dl>
      ) : null}
      {needs.unknown && picked.length ? (
        <p className="text-[11px] text-muted-foreground">
          {needs.unknown === picked.length
            ? t('library.collection.sizeNotListedAll')
            : t('library.collection.sizeNotListedSome', { count: needs.unknown })}
        </p>
      ) : null}
      {short ? <p className="text-[11px] text-warning">{t('library.collection.notEnoughRoom')}</p> : null}
      {asks && folders && picked.length ? <FolderChoice folders={folders} picked={chosen ?? ''} onPick={setFolder} needs={needs.free} /> : null}
      {error || foldersError ? <p className="text-xs text-destructive">{error ?? foldersError}</p> : null}
    </Modal>
  )
}

function Figure({ label, value, warn = false }: { label: string; value: string; warn?: boolean }) {
  return (
    <div className="flex gap-1.5">
      <dt>{label}</dt>
      <dd className={cn('font-bold tabular-nums', warn ? 'text-warning' : 'text-foreground')}>{value}</dd>
    </div>
  )
}

function Row({ game, blur, ticked, onToggle }: { game: CollectionGame; blur: boolean; ticked: boolean; onToggle: () => void }) {
  const t = useT()
  const corners = { borderRadius: 'min(var(--kryo-radius), 4px)' }
  return (
    <li className={cn('kryo-radius flex items-center gap-3 border border-border p-2', !ticked && 'opacity-50')}>
      <Check checked={ticked} onChange={onToggle} label={<span className="sr-only">{t('library.collection.installOne', { title: game.title })}</span>} />
      {game.cover ? (
        <img decoding="async" src={artSrc(game.cover) ?? undefined} alt="" className={cn('h-10 w-7 shrink-0 bg-secondary object-cover', blur && 'blur-[3px]')} style={corners} onError={(e) => (e.currentTarget.style.visibility = 'hidden')} />
      ) : (
        <span className="h-10 w-7 shrink-0 bg-secondary" style={corners} />
      )}
      <span className="min-w-0 grow truncate text-sm text-foreground">{game.title}</span>
      <span className="shrink-0 text-[11px] tabular-nums text-muted-foreground">{game.sizeBytes ? formatBytes(game.sizeBytes) : ''}</span>
    </li>
  )
}
