import { useEffect, useState } from 'react'
import { AsciiBar, Button, Caption } from '@/ui'
import { errorText } from '@/lib/bridge'
import { downloads, formatBytes, isActive, progressOf, useDownloads, type PartChoice } from '@/lib/downloads'
import type { LibraryGame } from '@/lib/library'
import { kdnText } from '@/lib/kdn-text'
import { PartsPicker } from '@/downloads/PartsPicker'
import { useT } from '@/i18n'

/** The DLC and languages an installed KDN game can have; empty for any other. */
export function useGameParts(game: LibraryGame): PartChoice[] {
  const [choices, setChoices] = useState<PartChoice[]>([])
  const installed = (game.kdnParts ?? []).join()
  useEffect(() => {
    if (!game.kdnManifest) return setChoices([])
    let cancelled = false
    void downloads
      .gameParts(game.id)
      .then((c) => !cancelled && setChoices(c))
      .catch(() => !cancelled && setChoices([]))
    return () => {
      cancelled = true
    }
  }, [game.id, game.kdnManifest, installed])
  return choices
}

/**
 * An installed KDN game's DLC and languages, in its Add-ons & DLC card and in
 * Properties: tick and untick, then Apply. The ticked ones download, the
 * unticked ones' files go, as an update (src-tauri kdn.rs `kdn_set_parts`), so
 * the game stays playable until the end and Undo update takes it back.
 *
 * `draft`: Properties keeps the ticks with its other changes, and its Save
 * applies them (there is no Apply here then).
 */
export function GameParts({ game, choices, draft }: { game: LibraryGame; choices: PartChoice[]; draft?: { picked: ReadonlySet<string> | null; onPick: (next: ReadonlySet<string>) => void } }) {
  const t = useT()
  const { list } = useDownloads()
  const [own, setPicked] = useState<ReadonlySet<string>>(new Set())
  const picked = draft?.picked ?? own
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => setPicked(new Set(choices.filter((c) => c.ticked).map((c) => c.id))), [choices])

  if (!choices.length) return null
  const going = list.find((d) => d.slug === game.slug && !!d.parts && (isActive(d) || d.status === 'paused' || d.status === 'failed'))
  const added = choices.filter((c) => picked.has(c.id) && !c.ticked)
  const removed = choices.filter((c) => !picked.has(c.id) && c.ticked)
  const changed = added.length + removed.length > 0
  const sum = (l: PartChoice[], of: 'downloadSize' | 'installSize') => formatBytes(l.reduce((n, c) => n + c[of], 0))
  const act = (job: () => Promise<unknown>) => {
    setBusy(true)
    setError(null)
    void job().catch((e: unknown) => setError(errorText(e))).finally(() => setBusy(false))
  }
  return (
    <div data-game-parts className="grid gap-3">
      <PartsPicker choices={choices} picked={picked} onPick={draft?.onPick ?? setPicked} disabled={busy || (!!going && going.status !== 'failed')} />
      {going && going.status !== 'failed' ? (
        <div role="status" className="flex flex-wrap items-center gap-3">
          <Caption className="normal-case tracking-normal">
            {going.status === 'paused' ? t('kdn.parts.paused') : going.status === 'queued' ? t('kdn.parts.queued') : t('kdn.parts.going')}
          </Caption>
          {going.status === 'paused' ? (
            <Button size="sm" disabled={busy} onClick={() => act(() => downloads.resume(going.id))}>
              {t('kdn.parts.resume')}
            </Button>
          ) : (
            <AsciiBar fraction={going.status === 'queued' || going.status === 'resolving' ? null : progressOf(going)} cells={16} className="text-muted-foreground" />
          )}
        </div>
      ) : changed ? (
        <div className="flex flex-wrap items-center gap-3">
          <Caption className="grow normal-case tracking-normal">
            {[added.length ? t('kdn.parts.adds', { size: sum(added, 'downloadSize') }) : '', removed.length ? t('kdn.parts.frees', { size: sum(removed, 'installSize') }) : ''].filter(Boolean).join(' · ')}
          </Caption>
          <span className={draft ? 'hidden' : 'ml-auto flex items-center gap-2'}>
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => setPicked(new Set(choices.filter((c) => c.ticked).map((c) => c.id)))}>
              {t('common.cancel')}
            </Button>
            <Button size="sm" variant="primary" busy={busy} onClick={() => act(() => downloads.setParts(game.id, [...picked]))}>
              {t('kdn.parts.apply')}
            </Button>
          </span>
        </div>
      ) : null}
      {going?.status === 'failed' && going.error ? <p role="alert" className="text-xs text-destructive">{kdnText(t, going.error)}</p> : null}
      {error ? <p role="alert" className="text-xs text-destructive">{kdnText(t, error)}</p> : null}
    </div>
  )
}
