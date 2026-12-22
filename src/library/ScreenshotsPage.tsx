import { useCallback, useEffect, useState } from 'react'
import { FolderOpen } from '@/ui/pixel-icons'
import { Button, Caption } from '@/ui'
import { EmptyState } from '@/ui/EmptyState'
import { errorText } from '@/lib/bridge'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { isWindowsHost, library, type LibraryGame } from '@/lib/library'
import { keyLabel, screenshots, takenLabel, type AllShots } from '@/lib/screenshots'
import { openSettingsSection } from '@/lib/window'
import { ShotViewer, Thumb, useTaken } from '@/library/Screenshots'
import { CloudShots } from '@/library/CloudShots'

/** The Library's Screenshots page: every game's, newest game first. */
export function ScreenshotsPage({ games, onOpenGame }: { games: LibraryGame[]; onOpenGame: (id: string) => void }) {
  const [data, setData] = useState<AllShots | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [open, setOpen] = useState<{ folder: string; at: number } | null>(null)
  // A supporter's go to their account too (CloudShots): then they are not on this PC only.
  const [onAccount, setOnAccount] = useState(false)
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
  const group = open ? data?.games.find((g) => g.folder === open.folder) : undefined
  useEffect(() => {
    if (open && data && !group) setOpen(null)
  }, [open, data, group])
  return (
    <section aria-label="Screenshots" className="min-h-0 grow overflow-auto">
      <div className="mx-auto grid max-w-5xl gap-6 px-8 py-8">
        <header className="flex flex-wrap items-center justify-between gap-3">
          <span className="grid gap-1">
            <h1 className="text-xl font-bold text-foreground">Screenshots</h1>
            <Caption>
              {data ? `${total} in ${data.games.length} game${data.games.length === 1 ? '' : 's'}${onAccount ? '' : ' · on this PC only'}` : 'Looking for your screenshots'}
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
        <CloudShots onState={setOnAccount} />
        {data && !data.games.length ? (
          <EmptyState
            art={CAMERA}
            title="No screenshots yet"
            body={data.supported ? `Press ${keyLabel(data.key)} while a game you started from Kryoto is in front. Each game gets a folder of its own, here on this PC.` : 'Taking screenshots with a key is not on Linux yet. Pictures you put in a game\'s folder here show up too.'}
          />
        ) : null}
        {data?.games.map((g) => (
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
                  <Thumb shot={s} blur={adultBlur(nsfw(g.id), showAdult)} onOpen={() => setOpen({ folder: g.folder, at: i })} className="w-full" />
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
      {group && open ? <ShotViewer key={group.folder} title={group.title} shots={group.shots} start={open.at} nsfw={nsfw(group.id)} onClose={() => setOpen(null)} onChanged={load} /> : null}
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
