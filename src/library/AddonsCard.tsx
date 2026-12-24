import { useEffect, useState } from 'react'
import { CheckCircle2, Download, ExternalLink, Globe, RotateCw, Undo2 } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Card, Label, Modal } from '@/ui'
import { errorText } from '@/lib/bridge'
import { fetchAddons, library, type KryoAddon, type LibraryGame } from '@/lib/library'
import { downloads, formatBytes, isActive, phaseOf, progressOf, useDownloads, type Download as Dl } from '@/lib/downloads'
import { TakeMirror } from '@/downloads/DownloadsPage'
import { kdnText } from '@/lib/kdn-text'
import { useT } from '@/i18n'
import { GameRepair } from './GameRepair'
import { GameParts, useGameParts } from './GameParts'
import { useSettings } from '@/lib/settings'
import { isLanguagePack, languageAfterRemoving, orderPacks, packLanguage, packName, preferredLanguage } from '@/lib/language-packs'
import { isKryotoOnlineAddon as isOnline } from '@/lib/online-addon'

/** A DLC packed on its own, filed on kryo.to as `DLC: <name>` (kryo.to lib/dlc-addons.ts). */
const isDlc = (a: { label: string | null }) => /^dlc:\s*/i.test(a.label ?? '')
const dlcName = (label: string | null) => (label ?? '').replace(/^dlc:\s*/i, '').trim() || 'DLC'
/** An add-on that is neither a DLC nor a language pack: listed on its own row. */
const isOther = (a: { label: string | null }) => !isDlc(a) && !isLanguagePack(a)
/** More DLC than this and the list folds away behind a button. */
const DLC_SHOWN = 5
/** downloads.rs `ADDON_CHALLENGE`: kryo.to wants its own check for this account. */
const needsWindow = (error: string | null) => !!error && /download window/i.test(error)

/**
 * A game's Add-ons & DLC: what kryo.to has for it (its DLC, language packs,
 * the Online add-on), what is installed, and Kryoto Online set up on this PC.
 *
 * Add downloads it for this game and applies it to the game's folder, with
 * the progress in its row, and the row ends on Installed (addons.rs
 * `addons_get`: the link is minted for this PC, nothing opens and nothing asks
 * which game). Only when the app cannot fetch it itself (signed out, or a host
 * it cannot download from) does Add open the game's download window instead.
 * Remove deletes what the add-on wrote and puts back the game's files it
 * replaced (addons.rs), so a DLC taken out leaves the game as it was.
 */
export function AddonsCard({
  game,
  onGet,
  onChanged,
}: {
  game: LibraryGame
  /** The game's download window in the Store: the way when the app cannot fetch an add-on itself. */
  onGet: () => void
  onChanged: (g: LibraryGame) => void
}) {
  const [available, setAvailable] = useState<KryoAddon[] | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
  // Add presses still being answered, by add-on id ('all' for Add all DLC): one never holds up another.
  const [adding, setAdding] = useState<ReadonlySet<string>>(new Set())
  const [error, setError] = useState<string | null>(null)
  const [repairOpen, setRepairOpen] = useState(false)
  const [allDlc, setAllDlc] = useState(false)
  const [confirm, setConfirm] = useState<{ kind: 'addon'; file: string; label: string; count: number; replaced?: number } | { kind: 'online' } | null>(null)
  const t = useT()
  const { list: rows } = useDownloads()
  // A KDN game's own DLC and languages: parts of its release, ticked like Steam's.
  const parts = useGameParts(game)
  // Whose language leads the language packs: this game's own Language in
  // Properties, else Settings > Game language, else this PC's.
  const settings = useSettings()
  const preferred = preferredLanguage(game.gameLanguage, settings?.gameLanguage, typeof navigator === 'undefined' ? [] : navigator.languages)
  // When an add-on was last removed here (unix seconds): its download, finished
  // before that, no longer says Installed.
  const [removedAt, setRemovedAt] = useState(0)

  useEffect(() => {
    setAvailable(null)
    if (!game.slug) return setAvailable([])
    let cancelled = false
    void fetchAddons(game.slug)
      .then((a) => !cancelled && setAvailable(a))
      .catch(() => !cancelled && setAvailable([]))
    return () => {
      cancelled = true
    }
  }, [game.slug])

  // Kryoto Online is offered where Steam says the game plays online and the
  // release has no way online of its own (online.rs, online_unneeded).
  // Unknown - offline, or kryo.to did not answer - counts as not offered.
  const [onlineOffered, setOnlineOffered] = useState(false)
  useEffect(() => {
    setOnlineOffered(false)
    if (!game.slug || game.online) return
    let cancelled = false
    void library
      .onlineCheck(game.id)
      .then((why) => !cancelled && setOnlineOffered(why === null))
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [game.id, game.slug, game.online])

  const applied = game.addons ?? []
  const appliedFiles = new Set(applied.map((a) => a.file.toLowerCase()))
  // A DLC also by its name: its file's name has changed since some were applied
  // (kryo.to names it `<Game> - DLC <Name> - kryoto`), its label has not.
  const appliedDlc = new Set(applied.filter(isDlc).map((a) => dlcName(a.label).toLowerCase()))
  // A language pack by its label too, for the same reason.
  const appliedPacks = new Set(applied.filter(isLanguagePack).map((a) => packName(a.label).toLowerCase()))
  // From KDN there is no archive to name: its label is what it is known by.
  const appliedLabels = new Set(applied.map((a) => a.label.trim().toLowerCase()))
  const isApplied = (a: KryoAddon) =>
    a.links.some((l) => l.name && appliedFiles.has(l.name.toLowerCase())) ||
    (!!a.kdn && appliedLabels.has((a.label ?? '').trim().toLowerCase())) ||
    (isDlc(a) && appliedDlc.has(dlcName(a.label).toLowerCase())) ||
    (isLanguagePack(a) && appliedPacks.has(packName(a.label).toLowerCase()))
  // The Online add-on only where Kryoto Online is offered at all: Steam lists
  // online play and the release has no way online of its own. kryo.to says
  // so too (`offered`); either one saying no hides it.
  const wanted = (a: KryoAddon) => !isOnline(a) || (onlineOffered && a.offered !== false)
  const offers = (available ?? []).filter((a) => !isApplied(a) && wanted(a))
  const dlcOffers = offers.filter((a) => isDlc(a))
  const otherOffers = offers.filter(isOther)
  const dlcApplied = applied.filter(isDlc)
  const otherApplied = applied.filter(isOther)
  // Language packs, the player's language first (lib/language-packs.ts).
  const packOffers = orderPacks(offers.filter(isLanguagePack), preferred)
  const packsApplied = applied.filter(isLanguagePack)
  const undo = (a: (typeof applied)[number]) =>
    setConfirm({
      kind: 'addon',
      file: a.file,
      label: isDlc(a) ? dlcName(a.label) : isLanguagePack(a) ? t('library.addons.languagePack', { language: packName(a.label) }) : a.label,
      count: a.files.length,
      replaced: a.replaced?.length,
    })
  /** kryo.to's newer build of an installed add-on, both from KDN. */
  const newer = (a: (typeof applied)[number]) =>
    a.kdnManifest ? available?.find((x) => x.kdn && x.kdn.manifestId !== a.kdnManifest && (x.label ?? '').trim().toLowerCase() === a.label.trim().toLowerCase()) : undefined
  const kryoOnline = offers.find(isOnline)
  const showOnline = !!game.online || onlineOffered

  // Each add-on's download, wherever it was started: from this card (by its
  // id on kryo.to) or from the Store's download window (by its label).
  // A finished download says Installed only until the library's own record of
  // it arrives (a moment): one from before a Remove, or from long ago, says nothing.
  const landed = (d: Dl) => {
    const at = d.finishedAt ?? d.addedAt
    return at > removedAt && Date.now() / 1000 - at < 60
  }
  const mine = rows.filter((d) => d.addon && d.slug === game.slug && (!d.gameId || d.gameId === game.id) && d.status !== 'canceled' && (d.status !== 'installed' || landed(d)))
  const rowFor = (a: KryoAddon): Dl | undefined => {
    const label = (a.label ?? '').toLowerCase()
    return mine
      .filter((d) => d.addonRelease === String(a.id) || (!!label && d.addon?.toLowerCase() === label))
      .sort((x, y) => y.addedAt - x.addedAt)[0]
  }
  const going = (a: KryoAddon) => {
    const d = rowFor(a)
    return !!d && (isActive(d) || d.status === 'paused')
  }

  const run = async (key: string, job: () => Promise<LibraryGame>) => {
    setBusy(key)
    setError(null)
    try {
      onChanged(await job())
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(null)
    }
  }

  /** Add these add-ons to this game, here. */
  const add = async (key: string, list: KryoAddon[]) => {
    const ids = list.filter((a) => !going(a)).map((a) => String(a.id))
    if (!ids.length) return
    setAdding((s) => new Set(s).add(key))
    setError(null)
    try {
      // One language pack added by itself: once it lands, a game that follows
      // Settings starts in that language, and its packs lead with it after an
      // update (addons.rs `language_on_landing`). Not before: a pack that
      // fails or is canceled would leave the game in a language it lacks.
      const only = list.length === 1 ? list[0] : undefined
      const lang = only && isLanguagePack(only) ? packLanguage(only) : null
      const got = await library.addonsGet(game.id, ids, only && lang ? { label: only.label ?? '', language: lang } : null)
      // Signed out, or a host only a browser reaches: the download window
      // still adds it to this game when it lands.
      if (got.store) onGet()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setAdding((s) => {
        const next = new Set(s)
        next.delete(key)
        return next
      })
    }
  }

  if (available === null) return null
  const nothing = offers.length === 0 && applied.length === 0 && !showOnline && parts.length === 0
  if (nothing) return null

  /** The right side of a row not installed yet: Add, its progress, or why it stopped. */
  const offerRow = (a: KryoAddon, title: string, sub: string | undefined, verb: string) => {
    const key = String(a.id)
    const d = rowFor(a)
    if (d && (isActive(d) || d.status === 'paused')) {
      const queued = d.status === 'queued'
      const text = d.status === 'paused' ? t('kdn.parts.paused') : queued ? t('kdn.parts.queued') : `${phaseOf(t, d)}${d.total && d.status === 'downloading' ? ` · ${t('downloads.page.sizeOf', { received: formatBytes(d.received), total: formatBytes(d.total) })}` : ''}`
      return (
        <Row
          key={key}
          title={title}
          sub={text}
          live
          action={
            d.status === 'paused' ? (
              <Button size="sm" onClick={() => void downloads.resume(d.id).catch((e) => setError(errorText(e)))}>
                <Download className="size-3" />
                {t('downloads.preloads.resume')}
              </Button>
            ) : (
              <AsciiBar fraction={queued || d.status === 'resolving' ? null : progressOf(d)} cells={12} className="text-muted-foreground" />
            )
          }
        />
      )
    }
    if (d?.status === 'installed') {
      // Landed; the library's own record follows a moment later.
      return <Row key={key} title={title} sub={t('library.addons.installed')} action={<CheckCircle2 className="size-4 text-primary" aria-label={t('library.addons.installed')} />} />
    }
    if (d?.status === 'failed') {
      return (
        <Row
          key={key}
          title={title}
          sub={d.error ?? t('library.addons.stopped')}
          tone="error"
          action={
            d.locked ? (
              <TakeMirror d={d} onError={(e) => setError(kdnText(t, e))} />
            ) : needsWindow(d.error) ? (
              <Button size="sm" onClick={onGet}>
                <ExternalLink className="size-3" />
                {t('library.addons.downloadWindow')}
              </Button>
            ) : (
              <Button size="sm" onClick={() => void downloads.resume(d.id).catch((e) => setError(errorText(e)))}>
                <RotateCw className="size-3" />
                {t('chat.setup.retry')}
              </Button>
            )
          }
        />
      )
    }
    return (
      <Row
        key={key}
        title={title}
        sub={sub}
        action={
          <Button size="sm" busy={adding.has(key) || adding.has('all')} onClick={() => void add(key, [a])}>
            <Download className="size-3" />
            {verb}
          </Button>
        }
      />
    )
  }

  /** An installed add-on's row: Update when kryo.to has a newer build, and taking it out. */
  const appliedRow = (a: (typeof applied)[number], title: string, sub: string, verb: string) => {
    const update = newer(a)
    const d = update && rowFor(update)
    // Going, stopped or just landed: the same row an add-on being added has.
    if (update && d) return offerRow(update, title, undefined, t('updates.fact'))
    return (
      <Row
        key={a.file}
        title={title}
        sub={update ? t('library.addons.updateAvailable', { line: sub }) : sub}
        action={
          <span className="flex items-center gap-2">
            {update ? (
              <Button size="sm" busy={adding.has(String(update.id))} disabled={!!busy} onClick={() => void add(String(update.id), [update])}>
                <Download className="size-3" />
                {t('updates.fact')}
              </Button>
            ) : null}
            <Button size="sm" variant="ghost" disabled={!!busy} onClick={() => undo(a)}>
              <Undo2 className="size-3" />
              {verb}
            </Button>
          </span>
        }
      />
    )
  }

  const dlcIdle = dlcOffers.filter((a) => !going(a) && rowFor(a)?.status !== 'installed')

  return (
    <Card className="grid gap-4">
      <Label>{dlcOffers.length + dlcApplied.length > 0 || parts.some((p) => p.id.startsWith('dlc:')) ? t('library.addons.headingDlc') : t('library.addons.heading')}</Label>

      <GameParts game={game} choices={parts} />

      {/* The game's language packs, each optional like a DLC: the player's
          language first. Remove takes a pack out and puts back the files it
          replaced, as for a DLC (addons.rs). */}
      {packOffers.length + packsApplied.length > 0 ? (
        <div className="grid gap-2">
          <Caption>
            {[t('kdn.parts.languages'), packsApplied.length ? t('library.addons.countInstalled', { count: packsApplied.length }) : '', packOffers.length ? t('library.addons.countToAdd', { count: packOffers.length }) : ''].filter(Boolean).join(' · ')}
          </Caption>
          {packOffers.length > 0 ? (
            <p className="text-xs leading-relaxed text-muted-foreground">
              {t('library.addons.languageHint')}
            </p>
          ) : null}
          {packsApplied.map((a) => appliedRow(a, packName(a.label), t('library.addons.installed'), t('chat.security.remove')))}
          {packOffers.map((a) =>
            offerRow(
              a,
              packName(a.label),
              [preferred !== null && packLanguage(a) === preferred ? t('library.addons.yourLanguage') : '', a.download_size ?? ''].filter(Boolean).join(' · ') || undefined,
              t('shell.previewReport.addFile'),
            ),
          )}
        </div>
      ) : null}

      {/* The game's DLC, each optional. Add (or Add all DLC) downloads each
          for this game and applies it as it lands; Remove takes it out again. */}
      {dlcOffers.length + dlcApplied.length > 0 ? (
        <div className="grid gap-2">
          <div className="flex items-center gap-3">
            <Caption className="grow">
              DLC · {[dlcApplied.length ? t('library.addons.countInstalled', { count: dlcApplied.length }) : '', dlcOffers.length ? t('library.addons.countNotInstalled', { count: dlcOffers.length }) : ''].filter(Boolean).join(' · ')}
            </Caption>
            {dlcIdle.length > 1 ? (
              <Button size="sm" variant="primary" busy={adding.has('all')} onClick={() => void add('all', dlcIdle)}>
                <Download className="size-3" />
                {t('library.addons.addAllDlc', { count: dlcIdle.length })}
              </Button>
            ) : null}
          </div>
          {dlcApplied.map((a) => appliedRow(a, dlcName(a.label), t('library.addons.installed'), t('chat.security.remove')))}
          {(allDlc ? dlcOffers : dlcOffers.slice(0, DLC_SHOWN)).map((a) => offerRow(a, dlcName(a.label), a.download_size ?? undefined, t('shell.previewReport.addFile')))}
          {dlcOffers.length > DLC_SHOWN ? (
            <Button size="sm" variant="ghost" className="justify-self-start" onClick={() => setAllDlc((v) => !v)}>
              {allDlc ? t('shots.card.showFewer') : t('library.addons.showMoreDlc', { count: dlcOffers.length - DLC_SHOWN })}
            </Button>
          ) : null}
        </div>
      ) : null}

      {otherOffers.map((a) => offerRow(a, a.label || t('library.addons.addon'), [a.note, a.download_size].filter(Boolean).join(' · ') || undefined, t('shell.previewReport.addFile')))}

      {otherApplied.map((a) => appliedRow(a, a.label, t('library.addons.installedFiles', { count: a.files.length }), t('common.undo')))}

      {showOnline ? (
        <Row
          title={t('library.addons.onlineHere')}
          sub={
            game.online
              ? t('library.addons.onlineSetUp', { version: game.online.version })
              : kryoOnline
                ? t('library.addons.onlineEither')
                : t('library.addons.onlineIntro')
          }
          action={
            game.online ? (
              <Button size="sm" variant="ghost" disabled={!!busy} onClick={() => setConfirm({ kind: 'online' })}>
                <Undo2 className="size-3" />
                {t('common.undo')}
              </Button>
            ) : (
              <Button size="sm" disabled={!!busy} onClick={() => setRepairOpen(true)}>
                <Globe className="size-3" />
                {busy === 'online' ? t('library.addons.settingUp') : t('library.addons.setUp')}
              </Button>
            )
          }
        />
      ) : null}

      {error ? <p role="alert" className="text-xs text-destructive">{error}</p> : null}
      {repairOpen ? <Modal title={t('game.page.repairGame')} onClose={() => setRepairOpen(false)}><GameRepair gameId={game.id} slug={game.slug} initialOnline onLeave={() => setRepairOpen(false)} /></Modal> : null}

      {confirm ? (
        <Modal
          title={confirm.kind === 'online' ? t('library.addons.removeOnline') : t('library.addons.removeName', { name: confirm.label })}
          onClose={() => setConfirm(null)}
          footer={
            <>
              <Button variant="ghost" onClick={() => setConfirm(null)}>
                {t('common.cancel')}
              </Button>
              <Button
                variant="danger"
                onClick={() => {
                  const c = confirm
                  setConfirm(null)
                  if (c.kind === 'online') void run('online', () => library.onlineUndo(game.id))
                  else
                    void run(c.file, async () => {
                      const g = await library.addonUndo(game.id, c.file)
                      setRemovedAt(Date.now() / 1000)
                      // The language it set when it landed goes with it.
                      const removed = applied.find((a) => a.file === c.file) ?? { label: '' }
                      const lang = languageAfterRemoving(g.gameLanguage, removed, g.addons ?? [])
                      return lang === (g.gameLanguage ?? null) ? g : library.save({ ...g, gameLanguage: lang })
                    })
                }}
              >
                {t('chat.security.remove')}
              </Button>
            </>
          }
        >
          <p className="text-xs leading-relaxed text-muted-foreground">
            {confirm.kind === 'online'
              ? t('library.addons.removeOnlineBody')
              : confirm.replaced === undefined
                ? // Applied before Kryoto kept the originals (0.3.0): nothing to put back.
                  t('library.addons.removeBodyOld', { count: confirm.count })
                : confirm.replaced
                  ? t('library.addons.removeBodyReplaced', { count: confirm.count, replaced: confirm.replaced })
                  : t('library.addons.removeBody', { count: confirm.count })}
          </p>
        </Modal>
      ) : null}
    </Card>
  )
}

function Row({ title, sub, action, live = false, tone }: { title: string; sub?: string; action: React.ReactNode; live?: boolean; tone?: 'error' }) {
  return (
    <div data-addon-row={title} className="kryo-radius flex items-center gap-3 border border-border p-3">
      <span className="grid min-w-0 grow gap-0.5">
        <span className="truncate text-xs font-bold text-foreground">{title}</span>
        {sub ? (
          <Caption className={`normal-case tracking-normal ${tone === 'error' ? 'text-destructive' : ''}`}>
            <span aria-live={live ? 'polite' : undefined}>{sub}</span>
          </Caption>
        ) : null}
      </span>
      <span className="shrink-0">{action}</span>
    </div>
  )
}
