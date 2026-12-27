import { useCallback, useEffect, useRef, useState } from 'react'
import { Camera, Check as CheckIcon, CloudUpload, Download, ImagePlus } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Card, Check, Label } from '@/ui'
import { call, errorText, on } from '@/lib/bridge'
import { pickPath } from '@/lib/pick'
import type { LibraryGame } from '@/lib/library'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { offerShotSrc } from '@/lib/screenshots'
import { PictureThumb, PictureViewer } from '@/ui/PictureViewer'
import { CommunityBuildInfo } from './CommunityBuildInfo'
import { RichText } from '@/rich/RichText'
import { useT } from '@/i18n'

/** src-tauri community_offer.rs `OfferState`. */
type OfferState = {
  shown: boolean
  toVersion: string
  kryotoVersion: string | null
  playedSeconds: number
  needSeconds: number
  exitCode: number | null
  shots: string[]
  autoShots: boolean
  offerId: string | null
  offerState: string | null
  reasons: string[]
  /** Staff's note on a refused offer: rich text, mentions resolved by kryo.to. */
  note: string | null
}

type Progress = { id: string; stage: string; done: number; total: number }

/** src-tauri community_update.rs `UpdateCheck`. */
type UpdateCheck = { available: boolean; steamBuildId: string | null; kryotoBuildId: string | null; reason: string | null }

/** Message keys. */
const OFFER_STATE: Record<string, string> = {
  offered: 'library.offer.state.offered',
  uploading: 'library.offer.state.uploading',
  review: 'library.offer.state.review',
  rejected_auto: 'library.offer.state.rejectedAuto',
  approved: 'library.offer.state.approved',
  rejected: 'library.offer.state.rejected',
  withdrawn: 'mobile.requests.withdrawn',
}

const minutes = (s: number) => Math.floor(s / 60)

/** The screenshots that go with the offer, so whoever sends them has seen them. */
function OfferShots({ game, shots }: { game: LibraryGame; shots: string[] }) {
  const t = useT()
  const [open, setOpen] = useState<number | null>(null)
  const blur = adultBlur(game.nsfw, useShowAdult())
  return (
    <>
      <ul aria-label={t('library.screenshotsSentWithTheOffer')} className="m-0 grid list-none grid-cols-3 gap-2 p-0">
        {shots.map((path, i) => (
          <li key={path}>
            <PictureThumb src={offerShotSrc(path)} label={t('library.openScreenshotIOfCount', { i: i + 1, count: shots.length })} onOpen={() => setOpen(i)} blur={blur} className="kryo-radius aspect-video border border-border bg-muted" />
          </li>
        ))}
      </ul>
      {open !== null ? (
        <PictureViewer
          title={game.title}
          pictures={shots.map((path, i) => ({ src: offerShotSrc(path), alt: t('library.titleScreenshotI', { title: game.title, i: i + 1 }), adult: game.nsfw }))}
          index={open}
          onIndex={setOpen}
          onClose={() => setOpen(null)}
        />
      ) : null}
    </>
  )
}

/**
 * Community updates on a game's page (kryo.to flag `community_updates`), in
 * two steps:
 *   - "Your copy can be updated: try it": Steam has a newer build than
 *     Kryoto's release of this gbe_fork game; Kryoto updates this copy
 *     (src-tauri community_update.rs).
 *   - "Your copy is newer than Kryoto's: offer it": after that update; the
 *     playtest, the screenshot and both confirmations come before the button
 *     does anything (community_offer.rs).
 */
export function CommunityOfferCard({ game, running = false }: { game: LibraryGame; running?: boolean }) {
  const t = useT()
  const [state, setState] = useState<OfferState | null>(null)
  const [works, setWorks] = useState(false)
  const [version, setVersion] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [progress, setProgress] = useState<Progress | null>(null)
  const [check, setCheck] = useState<UpdateCheck | null>(null)

  // The page keeps this card when it switches games, so every answer is for
  // the game it was asked for: a late one about the last game is dropped
  // rather than drawn over this one (KB-0309). `request` counts the loads,
  // `shown` is the game on screen now, for the buttons' answers.
  const request = useRef(0)
  const shown = useRef(game.id)
  useEffect(() => {
    shown.current = game.id
    setState(null)
    setCheck(null)
    setWorks(false)
    setVersion(false)
    setBusy(false)
    setError(null)
    setProgress(null)
    return () => {
      request.current++
    }
  }, [game.id])
  const load = useCallback(() => {
    const revision = ++request.current
    const current = () => revision === request.current
    call<OfferState>('community_offer_state', { id: game.id }).then(
      (s) => {
        if (!current()) return
        setState(s)
        if (!s.shown)
          call<UpdateCheck>('community_update_check', { id: game.id }).then(
            (c) => current() && setCheck(c),
            () => current() && setCheck(null),
          )
      },
      () => current() && setState(null),
    )
  }, [game.id])
  // Again after each session: the playtest and the screenshots change then.
  useEffect(() => {
    if (!running) load()
  }, [load, running])
  useEffect(() => {
    const off = on<Progress>('community-offer', (p) => {
      if (p.id === game.id) setProgress(p)
    })
    return () => {
      void off.then((f) => f())
    }
  }, [game.id])

  async function tryUpdate() {
    const id = game.id
    const here = () => shown.current === id
    setBusy(true)
    setError(null)
    try {
      const next = await call<OfferState>('community_update_try', { id })
      if (!here()) return
      setState(next)
      setCheck(null)
    } catch (e) {
      if (here()) setError(errorText(e))
    } finally {
      if (here()) {
        setBusy(false)
        setProgress(null)
      }
    }
  }

  if (!state?.shown) {
    if (!check?.available) return null
    return (
      <Card className="grid gap-3">
        <div className="flex items-center justify-between gap-2">
          <Label>{t('library.yourCopyCanBeUpdated')}</Label>
          <Download className="size-4 text-primary" aria-hidden />
        </div>
        <p className="text-xs leading-relaxed text-muted-foreground">
          {check.steamBuildId && check.kryotoBuildId
            ? t('library.offer.steamNewerBuilds', { steam: check.steamBuildId, kryoto: check.kryotoBuildId })
            : t('library.offer.steamNewer')}{' '}
          {t('library.offer.tryItHow')}
        </p>
        <CommunityBuildInfo />
        {progress ? (
          <div className="grid gap-1">
            <Caption>{progress.stage}</Caption>
            {progress.total ? <AsciiBar fraction={progress.done / progress.total} /> : null}
          </div>
        ) : null}
        <Button variant="primary" disabled={busy || running} onClick={() => tryUpdate()}>
          <Download className="size-3.5" /> {busy ? t('library.updating') : t('library.tryIt')}
        </Button>
        {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
      </Card>
    )
  }
  const played = state.playedSeconds >= state.needSeconds
  const cleanExit = state.exitCode == null || state.exitCode === 0
  const hasShot = state.shots.length > 0
  const sent = state.offerId != null

  async function addShot() {
    const id = game.id
    const here = () => shown.current === id
    setError(null)
    try {
      const path = await pickPath({ title: t('library.chooseAScreenshotOfThe'), extensions: ['png', 'jpg', 'jpeg'] })
      if (typeof path !== 'string' || !path) return
      const next = await call<OfferState>('community_offer_add_shot', { id, path })
      if (here()) setState(next)
    } catch (e) {
      if (here()) setError(errorText(e))
    }
  }

  async function send() {
    const id = game.id
    const here = () => shown.current === id
    setBusy(true)
    setError(null)
    try {
      const next = await call<OfferState>('community_offer_send', { id, confirmedWorks: works, confirmedVersion: version })
      if (here()) setState(next)
    } catch (e) {
      if (!here()) return
      setError(errorText(e))
      // The offer may exist by now: show it, with the way to send it again.
      load()
    } finally {
      if (here()) {
        setBusy(false)
        setProgress(null)
      }
    }
  }

  // Stops a send under way, or takes back an offer that is waiting.
  async function cancel() {
    const id = game.id
    const here = () => shown.current === id
    setError(null)
    try {
      const next = await call<OfferState>('community_offer_cancel', { id })
      if (here()) setState(next)
    } catch (e) {
      if (here()) setError(errorText(e))
    }
  }

  const bar = progress ? (
    <div className="grid gap-1">
      <Caption>{progress.stage}</Caption>
      {progress.total ? <AsciiBar fraction={progress.done / progress.total} /> : null}
    </div>
  ) : null
  const unfinished = state.offerState === 'offered' || state.offerState === 'uploading'
  const shots = hasShot ? <OfferShots key={game.id} game={game} shots={state.shots} /> : null

  return (
    <Card className="grid gap-3">
      <div className="flex items-center justify-between gap-2">
        <Label>{t('library.yourCopyIsNewerThan')}</Label>
        <CloudUpload className="size-4 text-primary" aria-hidden />
      </div>
      <p className="text-xs leading-relaxed text-muted-foreground">
        {state.toVersion && state.kryotoVersion
          ? t('library.offer.yoursAndKryotos', { yours: state.toVersion, kryoto: state.kryotoVersion })
          : state.toVersion
            ? t('library.offer.yours', { yours: state.toVersion })
            : state.kryotoVersion
              ? t('library.offer.newerThan', { kryoto: state.kryotoVersion })
              : t('library.offer.newer')}{' '}
        {t('library.offer.canOffer')}
      </p>
      <CommunityBuildInfo />

      {sent ? (
        <div className="grid gap-1.5">
          <p className="text-xs text-foreground">{OFFER_STATE[state.offerState ?? ''] ? t(OFFER_STATE[state.offerState ?? '']!) : t('mobile.notify.sent')}</p>
          {shots}
          {state.reasons.length ? (
            <ul className="grid list-disc gap-1 pl-4 text-[11px] text-destructive">
              {state.reasons.map((r) => <li key={r}>{r}</li>)}
            </ul>
          ) : null}
          {state.note ? <RichText text={state.note} className="block text-xs text-foreground" /> : null}
          {bar}
          {unfinished && !busy ? (
            <Button variant="primary" onClick={() => send()}>
              <CloudUpload className="size-3.5" /> {t('library.sendTheUploadAgain')}
            </Button>
          ) : null}
          {unfinished || state.offerState === 'review' ? (
            <Button variant="outline" onClick={() => cancel()}>
              {busy ? t('library.cancelTheUpload') : t('library.withdrawTheOffer')}
            </Button>
          ) : null}
        </div>
      ) : (
        <>
          <ul className="grid gap-1.5 text-xs">
            <li className="flex items-start gap-2">
              <CheckIcon className={played && cleanExit ? 'mt-0.5 size-3.5 text-success' : 'mt-0.5 size-3.5 text-muted-foreground'} aria-hidden />
              <span>
                {t('library.offer.playItFor', { need: minutes(state.needSeconds), played: minutes(state.playedSeconds) })}
                {!cleanExit ? <span className="text-destructive"> {t('library.offer.endedWithError', { code: String(state.exitCode) })}</span> : null}
              </span>
            </li>
            <li className="flex items-start gap-2">
              <Camera className={hasShot ? 'mt-0.5 size-3.5 text-success' : 'mt-0.5 size-3.5 text-muted-foreground'} aria-hidden />
              <span className="grid gap-1">
                {hasShot
                  ? t('library.offer.shots', { count: state.shots.length })
                  : state.autoShots
                    ? t('library.aScreenshotOfItRunning')
                    : t('library.aScreenshotOfItRunning2')}
                {!state.autoShots || (!hasShot && played) ? (
                  <Button size="sm" variant="outline" className="justify-self-start" onClick={() => addShot()}>
                    <ImagePlus className="size-3.5" /> {t('library.addAScreenshot')}
                  </Button>
                ) : null}
              </span>
            </li>
          </ul>
          {shots}
          <div className="grid gap-1.5">
            <Check checked={works} onChange={setWorks} label={t('library.theGameWorksOnThis')} />
            <Check checked={version} onChange={setVersion} label={state.toVersion ? t('library.offer.itReallyIs', { version: state.toVersion }) : t('library.offer.itReallyIsNewer')} />
          </div>
          {state.reasons.length ? (
            <ul className="grid list-disc gap-1 pl-4 text-[11px] text-destructive">
              {state.reasons.map((r) => <li key={r}>{r}</li>)}
            </ul>
          ) : null}
          {bar}
          <Button variant="primary" disabled={busy || running || !played || !cleanExit || !hasShot || !works || !version} onClick={() => send()}>
            <CloudUpload className="size-3.5" /> {busy ? t('library.offering') : t('library.offerItToKryoto')}
          </Button>
          {busy ? (
            <Button variant="outline" onClick={() => cancel()}>
              {t('library.cancelTheUpload')}
            </Button>
          ) : null}
        </>
      )}
      {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
    </Card>
  )
}
