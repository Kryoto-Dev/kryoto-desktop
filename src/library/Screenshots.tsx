import { useCallback, useEffect, useRef, useState } from 'react'
import { Camera, ChevronLeft, ChevronRight, Copy, ExternalLink, FolderOpen, Trash2 } from '@/ui/pixel-icons'
import { Button, Caption, Card, IconButton, Label, Modal } from '@/ui'
import { Picture } from '@/ui/Picture'
import { errorText, on } from '@/lib/bridge'
import { adultBlur, useShowAdult } from '@/lib/adult'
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
 * page's card, the viewer it opens, and the Library's Screenshots page for
 * every game. The pictures are files in the game's own folder on this PC;
 * nothing here is sent anywhere.
 */

const BIN = isWindowsHost() ? 'Recycle Bin' : 'Trash'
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

/** One thumbnail: a button that opens the viewer. */
export function Thumb({ shot, blur, onOpen, className }: { shot: Shot; blur: string; onOpen: () => void; className?: string }) {
  return (
    <button
      type="button"
      onClick={onOpen}
      title={shot.name}
      aria-label={`Screenshot from ${takenLabel(shot.taken)}`}
      className={cn('kryo-radius kryo-press group relative block aspect-video overflow-hidden border border-border bg-muted hover:border-foreground', className)}
    >
      <Picture
        src={shotSrc(shot.token, true)}
        lazy
        blur={blur}
        className="size-full bg-transparent"
        imgClassName="transition-transform duration-150 motion-safe:group-hover:scale-[1.03]"
      />
    </button>
  )
}

/**
 * The big picture, one at a time: arrows (and the arrow keys) go through the
 * list; Open, Show in folder, Copy and Delete act on the one shown.
 */
export function ShotViewer({ title, shots, start, nsfw = false, onClose, onChanged }: { title: string; shots: Shot[]; start: number; nsfw?: boolean; onClose: () => void; onChanged: () => void }) {
  const [at, setAt] = useState(start)
  const [note, setNote] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const showAdult = useShowAdult()
  const [revealed, setRevealed] = useState(false)
  const index = shots.length ? Math.min(Math.max(0, at), shots.length - 1) : 0
  const shot = shots[index]
  useEffect(() => {
    if (shots.length && at >= shots.length) setAt(shots.length - 1)
  }, [shots.length, at])
  const step = useCallback((d: number) => {
    setNote(null)
    setAt((i) => {
      if (!shots.length) return 0
      const cur = Math.min(Math.max(0, i), shots.length - 1)
      return (cur + d + shots.length) % shots.length
    })
  }, [shots.length])
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === 'ArrowLeft') step(-1)
      else if (e.key === 'ArrowRight') step(1)
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [step])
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
  const blurred = nsfw && !showAdult && !revealed
  return (
    <Modal
      title={`${title}, ${takenLabel(shot.taken)}`}
      wide
      fill
      onClose={onClose}
      footer={
        <>
          <span className="mr-auto min-w-0 truncate text-[11px] text-muted-foreground" title={shot.name}>
            {note ?? `${index + 1} of ${shots.length} · ${formatBytes(shot.bytes)}`}
          </span>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run(() => screenshots.open(shot.token))}>
            <ExternalLink className="size-3" />
            Open
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run(() => screenshots.reveal(shot.token))}>
            <FolderOpen className="size-3" />
            Show in folder
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run(() => copyPicture(shot.token), 'Copied. Paste it anywhere.')}>
            <Copy className="size-3" />
            Copy
          </Button>
          <Button
            size="sm"
            variant="danger"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await screenshots.remove(shot.token)
                onChanged()
              }, `Moved to the ${BIN}.`)
            }
          >
            <Trash2 className="size-3" />
            Delete
          </Button>
        </>
      }
    >
      <div className="relative grid min-h-0 place-items-center overflow-hidden bg-black/40">
        <Picture
          key={shot.token}
          src={shotSrc(shot.token)}
          alt={`${title}, ${takenLabel(shot.taken)}`}
          retry
          blur={blurred ? adultBlur(true, false) : undefined}
          className="absolute inset-0 bg-transparent"
          imgClassName="object-contain"
        />
        {blurred ? (
          <Button size="sm" className="absolute" onClick={() => setRevealed(true)}>
            Show adult picture
          </Button>
        ) : null}
        {shots.length > 1 ? (
          <>
            <IconButton label="Previous screenshot" onClick={() => step(-1)} className="absolute left-3 top-1/2 -translate-y-1/2 bg-card/80 backdrop-blur">
              <ChevronLeft className="size-4" />
            </IconButton>
            <IconButton label="Next screenshot" onClick={() => step(1)} className="absolute right-3 top-1/2 -translate-y-1/2 bg-card/80 backdrop-blur">
              <ChevronRight className="size-4" />
            </IconButton>
          </>
        ) : null}
      </div>
    </Modal>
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
  const setError = onError
  const load = onChanged
  const shown = all ? shots : shots.slice(0, FIRST)
  const blur = adultBlur(game.nsfw, showAdult)
  return (
    <>
      <div className="flex items-center justify-between gap-3">
        <span className="flex items-baseline gap-2">
          <Label>Screenshots</Label>
          {shots.length ? <Caption>{shots.length}</Caption> : null}
        </span>
        {shots.length ? (
          <IconButton label="Open the screenshots folder" onClick={() => void library.openFolder(folder).catch((e: unknown) => setError(errorText(e)))} className="size-7">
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
              {all ? 'Show fewer' : `Show all ${shots.length}`}
            </Button>
          ) : null}
        </>
      ) : null}
      {canTake ? (
        <p className="flex items-center gap-2 text-[11px] leading-relaxed text-muted-foreground">
          <Camera className="size-3 shrink-0" aria-hidden />
          <span>
            {running ? `Press ${key} now to take one.` : `Press ${key} while you play to take one.`}{' '}
            {shots.length ? null : 'They stay on this PC, in a folder for this game. '}
            <button type="button" className="underline decoration-dotted underline-offset-2 hover:text-foreground" onClick={() => openSettingsSection('runtimes', 'screenshots')}>
              Change the key
            </button>
          </span>
        </p>
      ) : null}
      {open !== null ? <ShotViewer title={game.title} shots={shots} start={open} nsfw={game.nsfw} onClose={() => setOpen(null)} onChanged={load} /> : null}
    </>
  )
}

/**
 * Shelf, a game not on this PC: kryo.to's screenshots of it as a strip under
 * the art, the reference's place for them. Pictures only: the Store page has
 * the full gallery.
 */
export function StoreShots({ urls, adult }: { urls: string[]; adult: boolean }) {
  const showAdult = useShowAdult()
  const blur = adultBlur(adult, showAdult)
  const shown = urls.slice(0, 4)
  if (!shown.length) return null
  return (
    <ul aria-label="Screenshots" className="k-shotstrip m-0 mx-6 mt-6 grid list-none grid-cols-2 gap-3 p-0 lg:grid-cols-4">
      {shown.map((u) => (
        <li key={u} className="kryo-radius aspect-video overflow-hidden border border-border bg-muted">
          <Picture src={u} lazy blur={blur} className="size-full bg-transparent" />
        </li>
      ))}
    </ul>
  )
}
