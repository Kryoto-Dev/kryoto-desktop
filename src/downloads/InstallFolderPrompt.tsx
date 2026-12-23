import { useEffect, useState } from 'react'
import { Busy, Button, Check, Label, Modal, Segmented } from '@/ui'
import { errorText } from '@/lib/bridge'
import { downloads, formatBytes, useDownloads, type RowParts } from '@/lib/downloads'
import { FolderChoice, defaultFolder, useLibraryFolders } from '@/downloads/FolderChoice'
import { PartsPicker } from '@/downloads/PartsPicker'
import { preferredLanguage } from '@/lib/language-packs'
import { useSettings } from '@/lib/settings'
import { T, useT } from '@/i18n'

/**
 * What a new install asks before it starts, in one dialog.
 *
 * "Where should it go?" (suggestion #59): with two library folders or more, a
 * new download waits (queued, `askFolder`) until the player picks one. The
 * default is picked, each folder shows its free space, and "Always use the
 * default" stops the question (Settings > Storage turns it back on).
 *
 * "What should be installed?": a KDN release with DLC or languages to choose
 * from waits (`askParts`) with its usual ones and the player's language
 * ticked. When the folder is asked too, both are answered at once.
 */
export function InstallFolderPrompt() {
  const t = useT()
  const { list } = useDownloads()
  const waiting = list.find((d) => (d.askFolder || d.askParts) && d.status === 'queued') ?? null
  const id = waiting?.id
  const asksFolder = !!waiting?.askFolder
  const { folders, error: foldersError } = useLibraryFolders(asksFolder, waiting?.id)
  const [picked, setPicked] = useState('')
  const [always, setAlways] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  // null while kryo.to is asked; empty when there is nothing to choose.
  const [release, setRelease] = useState<RowParts | null>(null)
  const choices = release?.parts ?? null
  const [parts, setParts] = useState<ReadonlySet<string>>(new Set())
  // Also ticked: Settings > Game language, else this PC's, when the release has it.
  const settings = useSettings()
  const [auto, setAuto] = useState<boolean | null>(null)
  const updates = auto ?? settings?.autoUpdateGames ?? false
  const mine = `lang:${preferredLanguage(null, settings?.gameLanguage, navigator.languages) ?? ''}`

  useEffect(() => {
    setError(null)
    setAlways(false)
    setPicked(defaultFolder(folders)?.path ?? '')
  }, [folders])

  useEffect(() => {
    setRelease(null)
    setError(null)
    setAuto(null)
    if (!id) return
    let cancelled = false
    void downloads
      .rowParts(id)
      .catch((): RowParts => ({ parts: [], installSize: 0, downloadSize: 0 }))
      .then((r) => {
        if (cancelled) return
        setRelease(r)
        setParts(new Set(r.parts.filter((p) => p.ticked || p.id === mine).map((p) => p.id)))
      })
    return () => {
      cancelled = true
    }
    // Not on `mine`: settings that arrive or change later must not undo the player's ticks.
  }, [id])

  // Asked for its parts, and by now nothing can be said of them (the
  // connection went): it installs with the usual ones rather than wait on an
  // empty dialog.
  const nothingToAsk = !!waiting && !asksFolder && choices?.length === 0
  useEffect(() => {
    if (nothingToAsk && id) void downloads.pickParts(id, null).catch(() => {})
  }, [nothingToAsk, id])

  if (!waiting || nothingToAsk) return null
  const chosen = (choices ?? []).filter((c) => parts.has(c.id))
  // With DLC or languages to pick, exactly what the ticks come to; else what the listing says.
  const sum = (of: 'downloadSize' | 'installSize') => (release ? chosen.reduce((n, c) => n + c[of], release[of]) : 0)
  const size = choices?.length ? sum('downloadSize') : (waiting.total ?? waiting.meta.sizeBytes ?? null)
  // What the drive needs: the game, as it is unpacked in place (HatchZip eats the
  // archive as the game appears), plus a little; the same sum the download checks
  // before it starts (src-tauri storage.rs check_download_room).
  const needs = size ? Math.max(size, choices?.length ? sum('installSize') : (waiting.meta.installBytes ?? size)) + 1.5 * 2 ** 30 + size / 50 : null
  const answer = (job: () => Promise<void>) => {
    setBusy(true)
    setError(null)
    void job().catch((e: unknown) => setError(errorText(e))).finally(() => setBusy(false))
  }
  const install = (folder: string, alwaysDefault: boolean) =>
    answer(async () => {
      await downloads.setUpdates(waiting.id, updates)
      // The parts first: picking the folder is what starts it.
      if (choices?.length) await downloads.pickParts(waiting.id, chosen.map((c) => c.id))
      if (asksFolder) await downloads.pickFolder(waiting.id, folder, alwaysDefault)
    })

  return (
    <Modal
      title={asksFolder ? t('downloads.folder.whereTitle') : t('kdn.parts.pickTitle')}
      onClose={() => install(defaultFolder(folders)?.path ?? picked, false)}
      footer={
        <>
          <Button variant="ghost" disabled={busy} onClick={() => answer(() => downloads.cancel(waiting.id))}>
            {t('downloads.folder.cancelDownload')}
          </Button>
          <Button variant="primary" disabled={busy || (asksFolder ? !picked : choices === null)} onClick={() => install(picked, always)}>
            {asksFolder ? t('downloads.folder.installHere') : t('kdn.parts.install')}
          </Button>
        </>
      }
    >
      <p className="text-xs leading-relaxed text-muted-foreground">
        <T
          k={!asksFolder ? 'kdn.parts.pickBody' : size ? 'downloads.folder.promptBodySized' : 'downloads.folder.promptBody'}
          vars={{ title: waiting.meta.title, size: size ? formatBytes(size) : '' }}
          tags={{ title: (c) => <span className="font-bold text-foreground">{c}</span> }}
        />
      </p>
      {asksFolder ? <FolderChoice folders={folders ?? []} picked={picked} onPick={setPicked} needs={needs} /> : null}
      {choices?.length ? <PartsPicker choices={choices} picked={parts} onPick={setParts} disabled={busy} /> : null}
      {!asksFolder && choices === null ? (
        <p role="status" className="flex items-center gap-2 text-xs text-muted-foreground">
          <Busy className="size-3" />
          {t('kdn.parts.reading')}
        </p>
      ) : null}
      {!asksFolder && choices?.length && size ? <p className="text-xs text-muted-foreground">{t('kdn.parts.adds', { size: formatBytes(size) })}</p> : null}
      {asksFolder ? (
        <Check
          checked={always}
          onChange={(v) => {
            setAlways(v)
            const def = defaultFolder(folders)
            if (v && def) setPicked(def.path)
          }}
          label={t('downloads.folder.alwaysDefault')}
        />
      ) : null}
      <div className="grid gap-2">
          <Label>{t('updates.setting')}</Label>
          <Segmented label={t('updates.setting')} value={updates ? 'auto' : 'ask'} options={[{ value: 'auto', label: t('updates.automatic') }, { value: 'ask', label: t('updates.ask') }]} onChange={(v) => setAuto(v === 'auto')} />
          <p className="text-[11px] leading-relaxed text-muted-foreground">{t('updates.hint')}</p>
      </div>
      {error || (asksFolder && foldersError) ? <p className="text-xs text-destructive">{error ?? foldersError}</p> : null}
    </Modal>
  )
}
