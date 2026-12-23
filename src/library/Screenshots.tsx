import { useCallback, useEffect, useRef, useState } from 'react'
import { Camera, Copy, ExternalLink, FolderOpen, Trash2 } from '@/ui/pixel-icons'
import { Button, Caption, Card, IconButton, Label } from '@/ui'
import { PictureThumb, PictureViewer } from '@/ui/PictureViewer'
import { errorText, on } from '@/lib/bridge'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { artSrc } from '@/lib/art'
import { shotAt } from '@/lib/pictures'
import { isWindowsHost, library, type LibraryGame } from '@/lib/library'
import { useSettings } from '@/lib/settings'
import { DEFAULT_SHOT_SETTINGS, keyLabel, screenshots, shotSrc, takenLabel, type Shot, type Taken } from '@/lib/screenshots'
import { openSettingsSection } from '@/lib/window'
import { formatBytes } from '@/lib/downloads'
import { cn } from '@/lib/utils'
import { useT } from '@/i18n'
import { NotesPanel } from '@/notes/NotesPanel'

/**
 * Screenshots of games started from Kryoto (src-tauri screenshots/): a game
 * page's card, what the viewer (ui/PictureViewer.tsx) can do with one, and the
 * Library's Screenshots page for every game. The pictures are files in the game's own folder on this PC;
 * nothing here is sent anywhere.
 */

/** How many a game's card shows before Show all. */
const FIRST = 6

/** The key, as Settings has it. */
export function useShotKey(): string {
  return keyLabel(useSettings()?.screenshots?.key ?? DEFAULT_SHOT_SETTINGS.key)
}

/** Runs `f` when a screenshot is saved (for one game, or any). */
export function useTaken(f: (t: Taken) => void) {
  const ref = useRef(f)
  ref.current = f
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<Taken>('screenshot-taken', (t) => ref.current(t)).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
}

/** The picture as an image on the clipboard: PNG, which every program takes. */
async function copyPicture(token: string): Promise<void> {
  const img = new Image()
  img.crossOrigin = 'anonymous'
  img.src = shotSrc(token)
  await img.decode()
  const canvas = document.createElement('canvas')
  canvas.width = img.naturalWidth
  canvas.height = img.naturalHeight
  canvas.getContext('2d')?.drawImage(img, 0, 0)
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'))
  if (!blob) throw new Error('The picture could not be read.')
  await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })])
}

/** One thumbnail, which opens the viewer. */
export function Thumb({ shot, blur, onOpen, className }: { shot: Shot; blur: string; onOpen: () => void; className?: string }) {
  const t = useT()
  return (
    <PictureThumb
      src={shotSrc(shot.token, true)}
      label={t('shots.takenAt', { when: takenLabel(shot.taken) })}
      title={shot.name}
      onOpen={onOpen}
      blur={blur}
      className={cn('kryo-radius aspect-video border border-border bg-muted', className)}
    />
  )
}

/** The player's own screenshots, big: Open, Show in folder, Copy and Delete act on the one shown. */
export function ShotViewer({ title, shots, start, nsfw = false, onClose, onChanged }: { title: string; shots: Shot[]; start: number; nsfw?: boolean; onClose: () => void; onChanged: () => void }) {
  const t = useT()
  const [at, setAt] = useState(start)
  const [note, setNote] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const index = Math.min(at, shots.length - 1)
  const shot = shots[index]
  useEffect(() => {
    if (!shots.length) onClose()
  }, [shots.length, onClose])
  if (!shot) return null
  const run = async (job: () => Promise<unknown>, done?: string) => {
    setBusy(true)
    setNote(null)
    try {
      await job()
      if (done) setNote(done)
    } catch (e) {
      setNote(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <PictureViewer
      pictures={shots.map((s) => ({ src: shotSrc(s.token), preview: shotSrc(s.token, true), alt: `${title}, ${takenLabel(s.taken)}`, adult: nsfw }))}
      index={index}
      onIndex={(i) => {
        setNote(null)
        setAt(i)
      }}
      onClose={onClose}
      footer={
        <>
          <span className="mr-auto min-w-0 truncate text-[11px] text-muted-foreground" title={shot.name}>
            {note ?? formatBytes(shot.bytes)}
          </span>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run(() => screenshots.open(shot.token))}>
            <ExternalLink className="size-3" />
            {t('shots.cloud.open')}
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run(() => screenshots.reveal(shot.token))}>
            <FolderOpen className="size-3" />
            {t('shots.viewer.showInFolder')}
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run(() => copyPicture(shot.token), t('shots.viewer.copied'))}>
            <Copy className="size-3" />
            {t('shots.viewer.copy')}
          </Button>
          <Button
            size="sm"
            variant="danger"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await screenshots.remove(shot.token)
                onChanged()
              }, isWindowsHost() ? t('shots.viewer.movedRecycleBin') : t('shots.viewer.movedTrash'))
            }
          >
            <Trash2 className="size-3" />
            {t('shots.cloud.delete')}
          </Button>
        </>
      }
    />
  )
}

/**
 * A game's screenshots on its page: the newest few, a count, the folder, and
 * the key that takes them. Nothing for a game another launcher starts (Kryoto
 * cannot tell when it is in front) unless it has pictures already. Under
 * them, the game's notes (src/notes), the same ones the overlay keeps while
 * it runs: what you saw and what you wrote about it, together.
 */
export function ScreenshotsCard({ game, running }: { game: LibraryGame; running: boolean }) {
  const [shots, setShots] = useState<Shot[] | null>(null)
  const [folder, setFolder] = useState<string>('')
  const [all, setAll] = useState(false)
  const [open, setOpen] = useState<number | null>(null)
  const [error, setError] = useState<string | null>(null)
  const key = useShotKey()
  const showAdult = useShowAdult()
  const id = game.id
  const load = useCallback(() => {
    screenshots
      .list(id)
      .then((r) => {
        setShots(r.shots)
        setFolder(r.folder)
        setError(null)
      })
      .catch((e: unknown) => setError(errorText(e)))
  }, [id])
  useEffect(() => {
    setShots(null)
    setAll(false)
    load()
  }, [load])
  useTaken((t) => t.id === id && load())

  const canTake = isWindowsHost() && !game.launcher
  const pictures = !!shots && (shots.length > 0 || canTake)
  return (
    <Card className="k-shots grid gap-3">
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
      {shots && pictures ? <Pictures game={game} running={running} shots={shots} folder={folder} all={all} setAll={setAll} open={open} setOpen={setOpen} onError={setError} onChanged={load} keyLabel={key} canTake={canTake} showAdult={showAdult} /> : null}
      {pictures ? <hr className="border-border" /> : null}
      <NotesSection game={game} />
    </Card>
  )
}

function NotesSection({ game }: { game: LibraryGame }) {
  const t = useT()
  return (
    <div className="grid gap-3">
      <Label>{t('game.notes.title')}</Label>
      <NotesPanel current={game} />
    </div>
  )
}

function Pictures({
  game,
  running,
  shots,
  folder,
  all,
  setAll,
  open,
  setOpen,
  onError,
  onChanged,
  keyLabel: key,
  canTake,
  showAdult,
}: {
  game: LibraryGame
  running: boolean
  shots: Shot[]
  folder: string
  all: boolean
  setAll: (f: (a: boolean) => boolean) => void
  open: number | null
  setOpen: (i: number | null) => void
  onError: (e: string) => void
  onChanged: () => void
  keyLabel: string
  canTake: boolean
  showAdult: boolean
}) {
  const t = useT()
  const setError = onError
  const load = onChanged
  const shown = all ? shots : shots.slice(0, FIRST)
  const blur = adultBlur(game.nsfw, showAdult)
  return (
    <>
      <div className="flex items-center justify-between gap-3">
        <span className="flex items-baseline gap-2">
          <Label>{t('shell.menu.screenshots')}</Label>
          {shots.length ? <Caption>{shots.length}</Caption> : null}
        </span>
        {shots.length ? (
          <IconButton label={t('shots.card.openFolder')} onClick={() => void library.openFolder(folder).catch((e: unknown) => setError(errorText(e)))} className="size-7">
            <FolderOpen className="size-3.5" />
          </IconButton>
        ) : null}
      </div>
      {shots.length ? (
        <>
          <ul className="grid grid-cols-2 gap-2 sm:grid-cols-3">
            {shown.map((s, i) => (
              <li key={s.token}>
                <Thumb shot={s} blur={blur} onOpen={() => setOpen(i)} className="w-full" />
              </li>
            ))}
          </ul>
          {shots.length > FIRST ? (
            <Button size="sm" variant="ghost" className="w-fit" onClick={() => setAll((a) => !a)}>
              {all ? t('shots.card.showFewer') : t('shots.cloud.showAll', { count: shots.length })}
            </Button>
          ) : null}
        </>
      ) : null}
      {canTake ? (
        <p className="flex items-center gap-2 text-[11px] leading-relaxed text-muted-foreground">
          <Camera className="size-3 shrink-0" aria-hidden />
          <span>
            {running ? t('shots.card.pressNow', { key }) : t('shots.card.pressPlaying', { key })}{' '}
            {shots.length ? null : `${t('shots.card.stay')} `}
            <button type="button" className="underline decoration-dotted underline-offset-2 hover:text-foreground" onClick={() => openSettingsSection('runtimes', 'screenshots')}>
              {t('shots.card.changeKey')}
            </button>
          </span>
        </p>
      ) : null}
      {open !== null ? <ShotViewer title={game.title} shots={shots} start={open} nsfw={game.nsfw} onClose={() => setOpen(null)} onChanged={load} /> : null}
    </>
  )
}

/** How many of the Store's show on a game's page; the viewer has the rest. */
const STORE_FIRST = 4

/**
 * kryo.to's screenshots of a game, on its page: the first few small, and a
 * press opens the viewer on all of them. A strip under the art for a game not
 * on this PC; in a card of its own (`card`) for one that is, where the
 * player's own come first.
 */
export function StoreShots({ title, urls, adult, card = false }: { title: string; urls: string[]; adult: boolean; card?: boolean }) {
  const t = useT()
  const showAdult = useShowAdult()
  const blur = adultBlur(adult, showAdult)
  const [open, setOpen] = useState<number | null>(null)
  if (!urls.length) return null
  const small = (u: string) => artSrc(shotAt(u, 'thumb'))
  const more = urls.length - STORE_FIRST
  const strip = (
    <ul aria-label={t('shots.store.label')} className={cn('k-shotstrip m-0 grid list-none grid-cols-2 p-0', card ? 'gap-2 sm:grid-cols-4' : 'mx-6 mt-6 gap-3 lg:grid-cols-4')}>
      {urls.slice(0, STORE_FIRST).map((u, i) => (
        <li key={u}>
          <PictureThumb
            src={small(u)}
            or={artSrc(u)}
            label={t('shots.open', { number: i + 1, count: urls.length })}
            onOpen={() => setOpen(i)}
            blur={blur}
            className="kryo-radius aspect-video border border-border bg-muted"
          >
            {i === STORE_FIRST - 1 && more > 0 ? <span aria-hidden className="kryo-radius absolute bottom-2 right-2 bg-black/75 px-2 py-0.5 text-xs font-bold tabular-nums text-white/90">{`+${more}`}</span> : null}
          </PictureThumb>
        </li>
      ))}
    </ul>
  )
  return (
    <>
      {card ? (
        <Card className="grid gap-3">
          <Label>{t('shots.store.title')}</Label>
          {strip}
        </Card>
      ) : (
        strip
      )}
      {open !== null ? (
        <PictureViewer
          title={title}
          pictures={urls.map((u, i) => ({ src: artSrc(shotAt(u, 'full')) ?? u, preview: small(u), alt: t('shots.alt', { title, number: i + 1 }), adult }))}
          index={open}
          onIndex={setOpen}
          onClose={() => setOpen(null)}
        />
      ) : null}
    </>
  )
}
