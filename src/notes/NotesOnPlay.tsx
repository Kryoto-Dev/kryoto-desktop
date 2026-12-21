import { useEffect, useRef, useState } from 'react'
import { NotebookPen, X } from '@/ui/pixel-icons'
import { Button, Caption, IconButton } from '@/ui'
import { useT } from '@/i18n'
import { useAccount } from '@/hooks/useAccount'
import { RichText } from '@/rich/RichText'
import { notes, type NoteEntry } from '@/lib/notes'
import type { LibraryGame } from '@/lib/library'
import { sameBuild, stampLine, stampOfGame } from '@/notes/NotesPanel'

/** The notes shown when a game starts on another build than they were written for. */
const SHOWN = 3
/** Per game, the build the player already put this card away for. */
const SEEN_KEY = 'kryo:notes-on-play'

function seenFor(id: string): string | null {
  try {
    return (JSON.parse(localStorage.getItem(SEEN_KEY) ?? '{}') as Record<string, string>)[id] ?? null
  } catch {
    return null
  }
}

function markSeen(id: string, build: string) {
  try {
    const map = JSON.parse(localStorage.getItem(SEEN_KEY) ?? '{}') as Record<string, string>
    map[id] = build
    localStorage.setItem(SEEN_KEY, JSON.stringify(map))
  } catch {
    /* Shown again next start: no harm. */
  }
}

/**
 * A game starts on another build than its newest note was written for (an
 * update came, or a kept version): its notes, in the corner, before the game
 * covers the window, since a code or a route may not hold any more. Once per
 * build: put away, it does not come back until the build changes again.
 */
export function NotesOnPlay({ games, running, onOpen }: { games: LibraryGame[]; running: ReadonlySet<string>; onOpen: (id: string) => void }) {
  const t = useT()
  const account = useAccount()
  const before = useRef<Set<string> | null>(null)
  const [shown, setShown] = useState<{ game: LibraryGame; entries: NoteEntry[]; build: string } | null>(null)

  useEffect(() => {
    const prev = before.current
    before.current = new Set(running)
    // What was already running when Kryoto opened is not news.
    if (!prev) return
    for (const id of running) {
      if (prev.has(id)) continue
      const game = games.find((g) => g.id === id)
      if (!game) continue
      const now = stampOfGame(game)
      const build = [now.version, now.build, now.branch].join('|')
      if (seenFor(id) === build) continue
      void notes
        .book(id)
        .then((b) => {
          const newest = b.entries.find((e) => e.stamp)
          if (!newest?.stamp || sameBuild(newest.stamp, now)) return
          setShown({ game, entries: b.entries.slice(0, SHOWN), build })
        })
        .catch(() => {})
    }
  }, [running, games, t])

  if (!shown) return null
  const close = () => {
    markSeen(shown.game.id, shown.build)
    setShown(null)
  }
  const old = shown.entries.find((e) => e.stamp)?.stamp
  const installed = stampLine(stampOfGame(shown.game), t)
  return (
    <aside
      role="status"
      aria-label={t('game.notes.onPlayTitle', { game: shown.game.title })}
      className="kryo-pop kryo-radius grid w-[380px] max-w-[calc(100vw-32px)] gap-3 border border-border bg-card/95 p-4 shadow-2xl shadow-black/60 backdrop-blur"
    >
      <div className="flex items-start justify-between gap-3">
        <Caption>{t('game.notes.title')}</Caption>
        <IconButton label={t('game.notes.onPlayClose')} onClick={close} className="-mr-1 -mt-1 size-7">
          <X className="size-3.5" aria-hidden />
        </IconButton>
      </div>
      <div className="grid gap-1">
        <p className="text-sm font-bold text-foreground">{t('game.notes.onPlayTitle', { game: shown.game.title })}</p>
        <p className="text-xs leading-relaxed text-muted-foreground [overflow-wrap:anywhere]">
          {t('game.notes.onPlayBuilds', { old: old ? stampLine(old, t) : t('game.notes.noVersion'), now: installed })}
        </p>
      </div>
      <ul className="grid gap-px overflow-hidden border border-border bg-border kryo-radius">
        {shown.entries.map((e) => (
          <li key={e.id} className="max-h-24 overflow-hidden whitespace-pre-wrap bg-card px-3 py-2 text-xs leading-relaxed text-foreground [overflow-wrap:anywhere]">
            <RichText text={e.text} effects={!!account?.supporter} rank={account?.rank} />
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          onClick={() => {
            onOpen(shown.game.id)
            close()
          }}
        >
          <NotebookPen className="size-3" aria-hidden />
          {t('game.notes.onPlayOpen')}
        </Button>
        <Button size="sm" variant="ghost" onClick={close}>
          {t('game.notes.onPlayClose')}
        </Button>
      </div>
    </aside>
  )
}
