import { useCallback, useEffect, useRef, useState } from 'react'
import { Camera, ChevronLeft, ChevronRight, Copy, ExternalLink, FolderOpen, Trash2 } from '@/ui/pixel-icons'
import { Button, Caption, Card, IconButton, Label, Modal } from '@/ui'
import { EmptyState } from '@/ui/EmptyState'
import { errorText, on } from '@/lib/bridge'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { isWindowsHost, library, type LibraryGame } from '@/lib/library'
import { useSettings } from '@/lib/settings'
import { DEFAULT_SHOT_SETTINGS, keyLabel, screenshots, shotSrc, takenLabel, type AllShots, type Shot, type Taken } from '@/lib/screenshots'
import { openSettingsSection } from '@/lib/window'
import { formatBytes } from '@/lib/downloads'
import { cn } from '@/lib/utils'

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
function useTaken(f: (t: Taken) => void) {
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
function Thumb({ shot, blur, onOpen, className }: { shot: Shot; blur: string; onOpen: () => void; className?: string }) {
  return (
    <button
      type="button"
      onClick={onOpen}
      title={shot.name}
      aria-label={`Screenshot from ${takenLabel(shot.taken)}`}
      className={cn('kryo-radius kryo-press group relative block aspect-video overflow-hidden border border-border bg-muted hover:border-foreground', className)}
    >
      <img src={shotSrc(shot.token, true)} alt="" loading="lazy" decoding="async" draggable={false} className={cn('size-full object-cover transition-transform duration-150 motion-safe:group-hover:scale-[1.03]', blur)} />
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
  const shot = shots[Math.min(at, shots.length - 1)]
  const step = useCallback((d: number) => {
    setNote(null)
    setAt((i) => (shots.length ? (i + d + shots.length) % shots.length : 0))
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
            {note ?? `${at + 1} of ${shots.length} · ${formatBytes(shot.bytes)}`}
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
        <img key={shot.token} src={shotSrc(shot.token)} alt={`${title}, ${takenLabel(shot.taken)}`} draggable={false} className={cn('max-h-full max-w-full object-contain', blurred && adultBlur(true, false))} />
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
 * cannot tell when it is in front) unless it has pictures already.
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

  if (error) return <Card><p className="text-xs text-destructive">{error}</p></Card>
  if (!shots) return null
  const canTake = isWindowsHost() && !game.launcher
  if (!shots.length && !canTake) return null
  const shown = all ? shots : shots.slice(0, FIRST)
  const blur = adultBlur(game.nsfw, showAdult)
  return (
    <Card className="grid gap-3">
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
    </Card>
  )
}

/** The Library's Screenshots page: every game's, newest game first. */
export function ScreenshotsPage({ games, onOpenGame }: { games: LibraryGame[]; onOpenGame: (id: string) => void }) {
  const [data, setData] = useState<AllShots | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [open, setOpen] = useState<{ group: number; at: number } | null>(null)
  const showAdult = useShowAdult()
  const load = useCallback(() => {
    screenshots
      .all()
      .then((d) => {
        setData(d)
        setError(null)
      })
      .catch((e: unknown) => setError(errorText(e)))
  }, [])
  useEffect(load, [load])
  useTaken(load)

  const nsfw = (id: string | null) => !!id && !!games.find((g) => g.id === id)?.nsfw
  const total = data?.games.reduce((n, g) => n + g.shots.length, 0) ?? 0
  const group = open ? data?.games[open.group] : undefined
  return (
    <section aria-label="Screenshots" className="min-h-0 grow overflow-auto">
      <div className="mx-auto grid max-w-5xl gap-6 px-8 py-8">
        <header className="flex flex-wrap items-center justify-between gap-3">
          <span className="grid gap-1">
            <h1 className="text-xl font-bold text-foreground">Screenshots</h1>
            <Caption>
              {data ? `${total} in ${data.games.length} game${data.games.length === 1 ? '' : 's'} · on this PC only` : 'Looking for your screenshots'}
            </Caption>
          </span>
          {data ? (
            <span className="flex flex-wrap gap-2">
              <Button size="sm" onClick={() => void library.openFolder(data.root, true).catch((e: unknown) => setError(errorText(e)))}>
                <FolderOpen className="size-3" />
                Open folder
              </Button>
              <Button size="sm" variant="ghost" onClick={() => openSettingsSection(isWindowsHost() ? 'runtimes' : 'compat', 'screenshots')}>
                Settings
              </Button>
            </span>
          ) : null}
        </header>
        {error ? <p className="text-xs text-destructive">{error}</p> : null}
        {data && !data.games.length ? (
          <EmptyState
            art={CAMERA}
            title="No screenshots yet"
            body={data.supported ? `Press ${keyLabel(data.key)} while a game you started from Kryoto is in front. Each game gets a folder of its own, here on this PC.` : 'Taking screenshots with a key is not on Linux yet. Pictures you put in a game\'s folder here show up too.'}
          />
        ) : null}
        {data?.games.map((g, gi) => (
          <section key={g.folder} className="grid gap-2.5" aria-label={g.title}>
            <header className="flex items-baseline justify-between gap-3">
              {g.id ? (
                <button type="button" className="min-w-0 truncate text-left text-sm font-bold text-foreground hover:underline" onClick={() => onOpenGame(g.id!)}>
                  {g.title}
                </button>
              ) : (
                <span className="min-w-0 truncate text-sm font-bold text-foreground" title="Not in your Library any more">{g.title}</span>
              )}
              <Caption className="shrink-0">{`${g.shots.length} · ${takenLabel(g.shots[0]!.taken)}`}</Caption>
            </header>
            <ul className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-4">
              {g.shots.slice(0, 8).map((s, i) => (
                <li key={s.token}>
                  <Thumb shot={s} blur={adultBlur(nsfw(g.id), showAdult)} onOpen={() => setOpen({ group: gi, at: i })} className="w-full" />
                </li>
              ))}
            </ul>
            {g.shots.length > 8 ? (
              <Button size="sm" variant="ghost" className="w-fit" onClick={() => (g.id ? onOpenGame(g.id) : void library.openFolder(g.folder))}>
                {g.id ? `All ${g.shots.length} on its page` : `All ${g.shots.length} in its folder`}
              </Button>
            ) : null}
          </section>
        ))}
      </div>
      {group && open ? <ShotViewer title={group.title} shots={group.shots} start={open.at} nsfw={nsfw(group.id)} onClose={() => setOpen(null)} onChanged={load} /> : null}
    </section>
  )
}

/** A camera in the ASCII art the empty pages use. */
const CAMERA = [
  '   ______   ',
  ' _|  __  |_ ',
  '|   /  \\   |',
  '|  |    |  |',
  '|   \\__/   |',
  '|__________|',
] as const
