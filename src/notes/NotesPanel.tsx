import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Cloud, CloudUpload, Globe, NotebookPen, Pencil, Pin, PinOff, Search, Trash2, X } from '@/ui/pixel-icons'
import { Button, Caption, IconButton, Segmented, inputCls } from '@/ui'
import { useT } from '@/i18n'
import { errorText } from '@/lib/bridge'
import { useAccount } from '@/hooks/useAccount'
import { useSettings } from '@/lib/settings'
import { askLater, notesAccount, notNow, syncAlways, syncsAll } from '@/lib/notes-sync'
import { RichText } from '@/rich/RichText'
import { plainRich } from '@/rich/rich-text'
import { EmojiButton, RichTextarea } from '@/rich/RichEditor'
import { GLOBAL_NOTES, importLegacyNotes, notes, onNotesChanged, type NoteEntry, type NoteStamp, type NotesBook, type NotesHit, type NotesShelf } from '@/lib/notes'
import type { LibraryGame } from '@/lib/library'
import { titleWithBranch } from '@/library/BranchTag'
import { cn } from '@/lib/utils'

/** Characters in one note, as notes.rs keeps them. */
const MAX = 10_000
/**
 * What was typed and not kept yet, per notes list, until Kryoto closes: going
 * back to the game closes the overlay, and half a note must be there when it
 * opens again (or on the game's page).
 */
const drafts = new Map<string, string>()
/** Recently played games the switcher offers. */
const RECENT = 5

/**
 * Notes for a game, or Global notes for everything (src-tauri notes.rs): a
 * list of entries, newest first, each with the build of the game that was
 * installed when it was written. Written and drawn as rich text, like
 * everything people write in Kryoto. Kept on this PC.
 *
 * In the overlay (`games` given) it opens on the game that is running, or on
 * Global without one, and switches between Global, that game, recently
 * played games and a search through every note. On a game's page it shows
 * that game's notes only.
 */
export function NotesPanel({ current, games, className }: { current: LibraryGame | null; games?: LibraryGame[]; className?: string }) {
  const t = useT()
  const [book, setBook] = useState<string>(current?.id ?? GLOBAL_NOTES)
  const [data, setData] = useState<NotesBook | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [finding, setFinding] = useState(false)
  const switcher = !!games
  const game = book === GLOBAL_NOTES ? null : (games?.find((g) => g.id === book) ?? (current?.id === book ? current : null))

  const load = useCallback(() => {
    notes
      .book(book)
      .then((b) => {
        setData(b)
        setError(null)
      })
      .catch((e: unknown) => setError(errorText(e)))
  }, [book])
  useEffect(() => {
    setData(null)
    void importLegacyNotes().finally(load)
  }, [load])
  useEffect(() => onNotesChanged((b) => (b === book || b.startsWith('*')) && load()), [book, load])

  const title = book === GLOBAL_NOTES ? t('game.notes.global') : game ? titleWithBranch(t, game.title, game.steamBranch) : (data?.title ?? t('game.notes.removedGame'))
  const options = [
    { value: GLOBAL_NOTES, label: t('game.notes.global') },
    ...(current ? [{ value: current.id, label: current.title }] : []),
    ...(book !== GLOBAL_NOTES && book !== current?.id ? [{ value: book, label: title }] : []),
  ]

  return (
    <section className={cn('grid min-w-0 gap-3', className)} aria-label={t('game.notes.title')}>
      {switcher ? (
        <>
          <div className="flex min-w-0 items-center justify-between gap-2">
            <Caption>{t('game.notes.title')}</Caption>
            <IconButton label={finding ? t('game.notes.closeSwitch') : t('game.notes.switch')} aria-expanded={finding} onClick={() => setFinding((f) => !f)} className="size-7">
              {finding ? <X className="size-3.5" aria-hidden /> : <Search className="size-3.5" aria-hidden />}
            </IconButton>
          </div>
          <div className="min-w-0 overflow-x-auto overflow-y-hidden">
            <Segmented<string> label={t('game.notes.whichNotes')} value={book} onChange={setBook} options={options} />
          </div>
          {finding ? (
            <Switcher
              games={games}
              skip={[GLOBAL_NOTES, current?.id ?? '']}
              onPick={(id) => {
                setBook(id)
                setFinding(false)
              }}
            />
          ) : null}
        </>
      ) : null}
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
      <Composer key={book} book={book} game={game} />
      {data ? <Entries book={book} game={game} entries={data.entries} /> : null}
    </section>
  )
}

/**
 * The overlay's way to other notes: a search through every note, and the
 * games played most recently or written about, each a press away.
 */
function Switcher({ games, skip, onPick }: { games: LibraryGame[]; skip: string[]; onPick: (book: string) => void }) {
  const t = useT()
  const [query, setQuery] = useState('')
  const [hits, setHits] = useState<NotesHit[] | null>(null)
  const [shelves, setShelves] = useState<NotesShelf[]>([])
  useEffect(() => {
    void notes.shelves().then(setShelves).catch(() => {})
  }, [])
  useEffect(() => {
    const q = query.trim()
    if (!q) {
      setHits(null)
      return
    }
    let live = true
    const timer = window.setTimeout(() => {
      void notes
        .search(q)
        .then((h) => live && setHits(h))
        .catch(() => live && setHits([]))
    }, 150)
    return () => {
      live = false
      window.clearTimeout(timer)
    }
  }, [query])
  const count = useMemo(() => new Map(shelves.map((s) => [s.id, s.count])), [shelves])
  // Played lately first, then any other game that has notes.
  const list = useMemo(() => {
    const recent = games
      .filter((g) => g.lastPlayed && !skip.includes(g.id))
      .sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0))
      .slice(0, RECENT)
      .map((g) => ({ id: g.id, title: titleWithBranch(t, g.title, g.steamBranch) }))
    const more = shelves
      .filter((s) => !skip.includes(s.id) && !recent.some((r) => r.id === s.id))
      .map((s) => ({ id: s.id, title: games.find((g) => g.id === s.id)?.title ?? s.title ?? t('game.notes.removedGame') }))
    return [...recent, ...more]
  }, [games, shelves, skip, t])
  const name = (book: string, kept: string | null) => (book === GLOBAL_NOTES ? t('game.notes.global') : (games.find((g) => g.id === book)?.title ?? kept ?? t('game.notes.removedGame')))

  return (
    <div className="kryo-radius grid gap-3 border border-border bg-card p-3">
      <input
        type="search"
        value={query}
        autoFocus
        onChange={(e) => setQuery(e.target.value)}
        placeholder={t('game.notes.searchPlaceholder')}
        aria-label={t('game.notes.search')}
        className={inputCls}
      />
      {hits ? (
        hits.length ? (
          <ul className="grid gap-1">
            {hits.map((h) => (
              <li key={`${h.book}:${h.entry.id}`}>
                <button type="button" onClick={() => onPick(h.book)} className="kryo-square grid w-full min-w-0 gap-0.5 px-2 py-1.5 text-left hover:bg-secondary">
                  <span className="truncate text-[11px] font-bold text-foreground">{name(h.book, h.title)}</span>
                  <span className="line-clamp-2 text-[11px] text-muted-foreground">{plainRich(h.entry.text).replace(/\s+/g, ' ')}</span>
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-[11px] text-muted-foreground">{t('game.notes.noHits')}</p>
        )
      ) : list.length ? (
        <div className="grid gap-1">
          <Caption>{t('game.notes.recent')}</Caption>
          <ul className="grid gap-1">
            {list.map((g) => (
              <li key={g.id}>
                <button type="button" onClick={() => onPick(g.id)} className="kryo-square flex w-full min-w-0 items-center justify-between gap-3 px-2 py-1.5 text-left hover:bg-secondary">
                  <span className="truncate text-xs text-foreground">{g.title}</span>
                  {count.get(g.id) ? <span className="shrink-0 text-[11px] tabular-nums text-muted-foreground">{t('game.notes.count', { count: count.get(g.id) ?? 0 })}</span> : null}
                </button>
              </li>
            ))}
          </ul>
        </div>
      ) : (
        <p className="text-[11px] text-muted-foreground">{t('game.notes.noRecent')}</p>
      )}
    </div>
  )
}

/** The box a new note is written in. Ctrl+Enter keeps it. */
function Composer({ book, game }: { book: string; game: LibraryGame | null }) {
  const t = useT()
  const account = useAccount()
  const settings = useSettings()
  const [text, setText] = useState(() => drafts.get(book) ?? '')
  useEffect(() => {
    if (text) drafts.set(book, text)
    else drafts.delete(book)
  }, [book, text])
  const [error, setError] = useState<string | null>(null)
  // The note just kept, while asking whether it goes to the account too.
  const [asking, setAsking] = useState<string | null>(null)
  const box = useRef<HTMLTextAreaElement>(null)
  const who = notesAccount(account)
  const always = syncsAll(settings, who)
  const save = async () => {
    if (!text.trim()) return
    try {
      const e = await notes.add(book, text, always)
      setText('')
      setError(null)
      // Off by default: asked once in place, never in the way of writing on.
      if (who && !always && !askLater(book)) setAsking(e.id)
    } catch (e) {
      setError(errorText(e))
    }
  }
  // Which build the note will be marked with, said before it is kept.
  const will = game ? stampLine(stampOfGame(game), t) : null
  return (
    <div className="grid gap-2">
      <div className="flex items-start gap-2">
        <RichTextarea
          ref={box}
          value={text}
          onValueChange={(v) => setText(v.slice(0, MAX))}
          effects={!!account?.supporter}
          rank={account?.rank ?? null}
          rows={2}
          maxLength={MAX}
          placeholder={game ? t('game.notes.placeholderGame') : t('game.notes.placeholderGlobal')}
          aria-label={t('game.notes.write')}
          wrapperClassName="grow min-w-0"
          onKeyDown={(e) => {
            if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
              e.preventDefault()
              void save()
            }
          }}
          className="k-field kryo-radius min-h-16 w-full resize-y border border-border bg-background px-3 py-2 text-xs leading-relaxed text-foreground placeholder:text-muted-foreground focus:border-foreground focus:outline-none"
        />
        <EmojiButton target={box} value={text} onValueChange={setText} standard />
      </div>
      <div className="flex min-w-0 items-center justify-between gap-3">
        <span className="min-w-0 text-[11px] leading-snug text-muted-foreground [overflow-wrap:anywhere]">
          {error ?? (will ? t(always ? 'game.notes.willStampAccount' : 'game.notes.willStamp', { build: will }) : t(always ? 'game.notes.willSync' : 'game.notes.onlyHere'))}
        </span>
        <Button size="sm" variant="primary" disabled={!text.trim()} onClick={save} className="shrink-0">
          <NotebookPen className="size-3" aria-hidden />
          {t('game.notes.add')}
        </Button>
      </div>
      {asking && who && !always ? <SyncAsk who={who} book={book} id={asking} onDone={() => setAsking(null)} /> : null}
    </div>
  )
}

/**
 * After a note is kept, signed in, with notes not synced yet: keep it on the
 * account too? This note, every note, every note from now on, or not now
 * (not asked again for these notes for a while). In place, under the box.
 */
function SyncAsk({ who, book, id, onDone }: { who: string; book: string; id: string; onDone: () => void }) {
  const t = useT()
  const [error, setError] = useState<string | null>(null)
  const answer = async (job: () => Promise<unknown>) => {
    try {
      await job()
      onDone()
    } catch (e) {
      setError(errorText(e))
    }
  }
  return (
    <div role="group" aria-label={t('game.notes.syncAsk')} className="kryo-radius grid gap-2 border border-border bg-card p-3">
      <p className="flex items-start gap-2 text-[11px] leading-snug text-foreground">
        <Cloud className="mt-px size-3.5 shrink-0" aria-hidden />
        <span>
          <span className="font-bold">{t('game.notes.syncAsk')}</span> <span className="text-muted-foreground">{t('game.notes.syncAskHint')}</span>
        </span>
      </p>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="primary" onClick={() => answer(() => notes.share(book, id))}>
          {t('game.notes.syncYes')}
        </Button>
        <Button size="sm" onClick={() => answer(() => notes.share(null, null))}>
          {t('game.notes.syncAll')}
        </Button>
        <Button size="sm" onClick={() => answer(() => syncAlways(who))}>
          {t('game.notes.syncAlways')}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            notNow(book)
            onDone()
          }}
        >
          {t('game.notes.syncNotNow')}
        </Button>
      </div>
      {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
    </div>
  )
}

/** A game's build now, as a note written now would be marked (notes.rs `stamp_of`). */
export function stampOfGame(g: LibraryGame): NoteStamp {
  return {
    version: g.version?.trim() || null,
    build: g.buildSha ? g.buildSha.slice(0, 12) : null,
    branch: g.steamBranch && g.steamBranch.toLowerCase() !== 'public' ? g.steamBranch : null,
    source: g.source,
    kept: !!g.pinnedVersion,
    unverified: !!g.unverified,
  }
}

export function sameBuild(a: NoteStamp, b: NoteStamp): boolean {
  return (a.version ?? null) === (b.version ?? null) && (a.build ?? null) === (b.build ?? null) && (a.branch ?? null) === (b.branch ?? null)
}

/** "v1.4.2 · gb27 branch · build abcdef012345 · kept": the build, in words. */
export function stampLine(s: NoteStamp, t: ReturnType<typeof useT>): string {
  return [
    s.version ?? t('game.notes.noVersion'),
    s.branch ? t('game.notes.branch', { branch: s.branch }) : null,
    s.build ? t('game.notes.build', { build: s.build }) : null,
    s.kept ? t('game.notes.kept') : null,
    s.unverified ? t('game.notes.ownFile') : null,
  ]
    .filter(Boolean)
    .join(' · ')
}

function when(ms: number): string {
  return new Date(ms).toLocaleString([], { year: 'numeric', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
}

function Entries({ book, game, entries }: { book: string; game: LibraryGame | null; entries: NoteEntry[] }) {
  const t = useT()
  if (!entries.length) return <p className="text-[11px] text-muted-foreground">{book === GLOBAL_NOTES ? t('game.notes.emptyGlobal') : t('game.notes.emptyGame')}</p>
  const now = game ? stampOfGame(game) : null
  return (
    <ol className="grid gap-2">
      {entries.map((e) => (
        <Entry key={e.id} book={book} entry={e} current={now} />
      ))}
    </ol>
  )
}

function Entry({ book, entry, current }: { book: string; entry: NoteEntry; current: NoteStamp | null }) {
  const t = useT()
  const account = useAccount()
  const [editing, setEditing] = useState<string | null>(null)
  const [asking, setAsking] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const box = useRef<HTMLTextAreaElement>(null)
  const run = async (job: () => Promise<unknown>) => {
    try {
      await job()
      setError(null)
      return true
    } catch (e) {
      setError(errorText(e))
      return false
    }
  }
  const save = async () => {
    if (editing === null) return
    if (await run(() => notes.edit(book, entry.id, editing))) setEditing(null)
  }
  const s = entry.stamp
  const pin = () => run(() => notes.pin(book, entry.id, !entry.pinned))
  // Written for another build than the one installed now: said plainly, since
  // a code or a route may not hold in another version.
  const other = s && current ? !sameBuild(s, current) : false
  return (
    <li className="kryo-radius grid gap-2 border border-border bg-card p-3">
      {editing !== null ? (
        <>
          <div className="flex items-start gap-2">
            <RichTextarea
              ref={box}
              value={editing}
              onValueChange={(v) => setEditing(v.slice(0, MAX))}
              effects={!!account?.supporter}
              rank={account?.rank ?? null}
              rows={3}
              maxLength={MAX}
              autoFocus
              aria-label={t('game.notes.edit')}
              wrapperClassName="grow min-w-0"
              onKeyDown={(e) => {
                if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                  e.preventDefault()
                  void save()
                } else if (e.key === 'Escape') {
                  e.preventDefault()
                  setEditing(null)
                }
              }}
              className="k-field kryo-radius min-h-16 w-full resize-y border border-border bg-background px-3 py-2 text-xs leading-relaxed text-foreground focus:border-foreground focus:outline-none"
            />
            <EmojiButton target={box} value={editing} onValueChange={setEditing} standard />
          </div>
          <div className="flex justify-end gap-2">
            <Button size="sm" variant="ghost" onClick={() => setEditing(null)}>
              {t('game.notes.cancel')}
            </Button>
            <Button size="sm" variant="primary" disabled={!editing.trim()} onClick={save}>
              {t('game.notes.save')}
            </Button>
          </div>
        </>
      ) : (
        <div className="min-w-0 whitespace-pre-wrap text-xs leading-relaxed text-foreground [overflow-wrap:anywhere]">
          <RichText text={entry.text} effects={!!account?.supporter} rank={account?.rank} />
        </div>
      )}
      <div className="flex min-w-0 items-center justify-between gap-2">
        <p className="grid min-w-0 gap-0.5 text-[11px] leading-snug text-muted-foreground">
          {s ? (
            <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5">
              <span className={cn('min-w-0 font-bold [overflow-wrap:anywhere]', other ? 'text-foreground' : 'text-muted-foreground')}>
                {stampLine(s, t)}
              </span>
              {other ? <span className="kryo-pill shrink-0 border border-border px-1.5 text-[10px] uppercase tracking-wider text-foreground">{t('game.notes.otherBuild')}</span> : null}
            </span>
          ) : entry.imported ? (
            <span>{t('game.notes.imported')}</span>
          ) : book === GLOBAL_NOTES ? (
            <span className="flex items-center gap-1">
              <Globe className="size-3 shrink-0" aria-hidden />
              {t('game.notes.global')}
            </span>
          ) : null}
          <span className="flex min-w-0 flex-wrap items-center gap-x-1.5 tabular-nums">
            <span>
              {entry.imported ? null : when(entry.createdAt)}
              {entry.editedAt ? ` · ${t('game.notes.edited', { when: when(entry.editedAt) })}` : ''}
            </span>
            {entry.sync ? (
              <span className="flex items-center gap-1" title={t(entry.dirty ? 'game.notes.waiting' : 'game.notes.onAccount')}>
                {entry.dirty ? <CloudUpload className="size-3 shrink-0" aria-hidden /> : <Cloud className="size-3 shrink-0" aria-hidden />}
                <span className="sr-only">{t(entry.dirty ? 'game.notes.waiting' : 'game.notes.onAccount')}</span>
              </span>
            ) : null}
          </span>
        </p>
        {editing === null ? (
          asking ? (
            <span className="flex shrink-0 items-center gap-1">
              <Button size="sm" variant="danger" onClick={() => run(() => notes.remove(book, entry.id))}>
                {t('game.notes.delete')}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setAsking(false)}>
                {t('game.notes.keep')}
              </Button>
            </span>
          ) : (
            <span className="flex shrink-0 items-center gap-1">
              <IconButton label={entry.pinned ? t('game.notes.unpin') : t('game.notes.pin')} aria-pressed={entry.pinned} onClick={pin} className="size-7">
                {entry.pinned ? <PinOff className="size-3.5" aria-hidden /> : <Pin className="size-3.5" aria-hidden />}
              </IconButton>
              <IconButton label={t('game.notes.edit')} onClick={() => setEditing(entry.text)} className="size-7">
                <Pencil className="size-3.5" aria-hidden />
              </IconButton>
              <IconButton label={t('game.notes.deleteAsk')} onClick={() => setAsking(true)} className="size-7">
                <Trash2 className="size-3.5" aria-hidden />
              </IconButton>
            </span>
          )
        ) : null}
      </div>
      {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
    </li>
  )
}

/**
 * The overlay's first screen: notes pinned from Global and from the game in
 * front, above everything else, each a press away from unpinned.
 */
export function PinnedNotes({ game }: { game: LibraryGame | null }) {
  const t = useT()
  const account = useAccount()
  const [hits, setHits] = useState<NotesHit[]>([])
  const books = useMemo(() => [GLOBAL_NOTES, ...(game ? [game.id] : [])], [game])
  const load = useCallback(() => {
    void notes
      .pinned(books)
      .then(setHits)
      .catch(() => setHits([]))
  }, [books])
  useEffect(() => load(), [load])
  useEffect(() => onNotesChanged((b) => (books.includes(b) || b.startsWith('*')) && load()), [books, load])
  if (!hits.length) return null
  return (
    <section className="grid gap-2" aria-label={t('game.notes.pinned')}>
      <Caption>{t('game.notes.pinned')}</Caption>
      <ul className="grid gap-px overflow-hidden border border-border bg-border kryo-radius">
        {hits.map((h) => (
          <li key={`${h.book}:${h.entry.id}`} className="flex min-w-0 items-start gap-2 bg-card px-3 py-2">
            <div className="min-w-0 grow whitespace-pre-wrap text-xs leading-relaxed text-foreground [overflow-wrap:anywhere]">
              <RichText text={h.entry.text} effects={!!account?.supporter} rank={account?.rank} />
            </div>
            <IconButton label={t('game.notes.unpin')} onClick={() => void notes.pin(h.book, h.entry.id, false).catch(() => {})} className="size-7 shrink-0">
              <PinOff className="size-3.5" aria-hidden />
            </IconButton>
          </li>
        ))}
      </ul>
    </section>
  )
}
