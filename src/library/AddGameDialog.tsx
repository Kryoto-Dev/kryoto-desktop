import { useEffect, useRef, useState } from 'react'
import { pickPath } from '@/lib/pick'
import { ArrowLeft, Bookmark, Download, FileArchive, FolderOpen, MessageSquarePlus, Search } from '@/ui/pixel-icons'
import { AsciiBar, Button, Modal, Section, inputCls } from '@/ui'
import { errorText, isTauri } from '@/lib/bridge'
import { fetchCatalogGame, isWindowsHost, library, slugFrom, startFileTypes, type CatalogGame, type LibraryGame } from '@/lib/library'
import { adultBlur, useHideAdult, useShowAdult, withoutAdult } from '@/lib/adult'
import { searchCatalog, type CatalogHit } from '@/lib/catalog-search'
import { artSrc, artTint } from '@/lib/art'
import { Picture, TitleCard } from '@/ui/Picture'
import { ArtworkEditor } from '@/library/ArtworkEditor'
import { type Artwork } from '@/lib/game-artwork'
import { useT } from '@/i18n'

/**
 * Add a game: find it on kryo.to, then point at the copy already on this PC,
 * go and download it, or just keep it in the library for later (Plan to Play
 * on kryo.to, listed under All on Kryoto) without downloading anything. A
 * game kryo.to does not have can still be added from its .exe.
 */
export function AddGameDialog({
  initialSlug,
  onAdded,
  onDownload,
  onSave,
  onImport,
  onInstallFile,
  onRequest,
  onClose,
}: {
  initialSlug: string | null
  /** kryo.to has nothing by that name: Request a game, with it typed in. */
  onRequest?: (title: string) => void
  onAdded: (game: LibraryGame) => void
  onDownload: (slug: string) => void
  /** Keep it in the library without downloading; null for a guest (it needs an account). */
  onSave: ((game: CatalogGame) => void) | null
  /** Bring a whole library in from another launcher instead (Bridge.tsx). */
  onImport?: () => void
  /** Its download is already on this PC (a .7z from kryo.to or a mirror): install from that file. */
  onInstallFile?: (slug: string) => void
  onClose: () => void
}) {
  const t = useT()
  const showAdult = useShowAdult()
  const [query, setQuery] = useState('')
  const [found, setFound] = useState<CatalogGame | null>(null)
  const [manual, setManual] = useState(false)
  const [title, setTitle] = useState('')
  const [artwork, setArtwork] = useState<Artwork>({ cover: null, hero: null })
  const [artBusy, setArtBusy] = useState(false)
  const [looking, setLooking] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const input = useRef<HTMLInputElement | null>(null)

  async function pick(slug: string) {
    setLooking(true)
    setError(null)
    try {
      setFound(await fetchCatalogGame(slug, { ask: true }))
    } catch (e) {
      setError(errorText(e))
    } finally {
      setLooking(false)
    }
  }

  useEffect(() => {
    if (initialSlug) void pick(initialSlug)
    else input.current?.focus()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  // Nothing here waits on the file window but this call: Cancel (null) and a
  // window that cannot open (an error) both leave every button as it was, so
  // the next press opens it again (KB-0020).
  async function chooseExe() {
    setError(null)
    let picked: string | null
    if (isTauri()) {
      try {
        picked = await pickPath({
          title: found?.executable ? t('library.findExecutable', { executable: found.executable }) : isWindowsHost() ? t('library.chooseTheGamesExe') : t('library.chooseWhatStartsTheGame'),
          extensions: startFileTypes(),
        })
      } catch (e) {
        setError(t('library.filePickerDidNotOpen', { error: errorText(e) }))
        return
      }
    } else {
      picked = `C:\\Games\\${title || found?.title || 'Game'}\\${found?.executable || 'Game.exe'}`
    }
    if (!picked) return
    setBusy(true)
    try {
      onAdded(
        await library.add(picked, {
          title: found?.title ?? title.trim(),
          slug: found?.slug ?? null,
          ...artwork,
          cover: found?.cover ?? artwork.cover,
          hero: found?.hero ?? artwork.hero,
          logo: found?.logo ?? artwork.logo,
          header: found?.header ?? artwork.header,
          executable: found?.executable ?? '',
          defaultArgs: found?.defaultArgs ?? '',
          entries: found?.entries ?? [],
          source: found?.source ?? null,
          version: found?.version ?? null,
          short: found?.short ?? null,
          developer: found?.developer ?? null,
          nsfw: found?.nsfw ?? false,
        }),
      )
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }

  const back = () => {
    setFound(null)
    setManual(false)
    setArtwork({ cover: null, hero: null })
    setError(null)
    requestAnimationFrame(() => input.current?.focus())
  }

  return (
    <Modal title={t('shell.footer.addGame')} onClose={onClose}>
      {found ? (
        <>
          <div className="flex gap-4">
            <Picture
              src={artSrc(found.cover)}
              tint={artTint([found.cover])}
              blur={adultBlur(found.nsfw, showAdult)}
              retry
              className="w-20 shrink-0"
              style={{ aspectRatio: '2 / 3', borderRadius: 'min(var(--kryo-radius), 8px)' }}
              fallback={<TitleCard title={found.title} />}
            />
            <div className="grid content-center gap-1">
              <b className="text-base text-foreground">{found.title}</b>
              {found.developer ? <span className="text-xs text-muted-foreground">{found.developer}</span> : null}
              {found.executable ? <span className="text-[11px] text-muted-foreground">{t('library.startsExecutable', { executable: found.executable })}</span> : null}
            </div>
          </div>
          <div className="grid gap-2 sm:grid-cols-3">
            <Choice icon={<FolderOpen />} title={t('game.catalog.itsOnThisPc')} body={found.executable ? t('library.pointAtExecutable', { executable: found.executable }) : t('library.pointAtItsExe')} disabled={busy} onClick={() => void chooseExe()} />
            <Choice icon={<Download />} title={t('library.downloadIt')} body={t('library.opensItsPageInThe')} onClick={() => onDownload(found.slug)} />
            <Choice
              icon={<Bookmark />}
              title={t('game.menu.addToLibrary')}
              body={onSave ? t('library.inYourLibraryAsPlan') : t('library.signInToKeepGames')}
              disabled={busy || !onSave}
              onClick={() => onSave?.(found)}
            />
          </div>
          {onInstallFile ? (
            <button
              type="button"
              onClick={() => onInstallFile(found.slug)}
              className="kryo-square flex w-fit items-center gap-1.5 text-start text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
            >
              <FileArchive className="size-3 shrink-0" />
              {t('library.alreadyDownloadedIts7zFile')}
            </button>
          ) : null}
          <Button variant="ghost" size="sm" className="w-fit" onClick={back}>
            <ArrowLeft className="size-3" />
            {t('downloads.page.anotherGame')}
          </Button>
        </>
      ) : manual ? (
        <>
          <Section title={t('shell.sites.name')}>
            <input className={inputCls} aria-label={t('shell.sites.name')} value={title} autoFocus placeholder={t('library.takenFromTheExeWhen')} onChange={(e) => setTitle(e.target.value)} />
          </Section>
          <p className="text-xs text-muted-foreground">{t('library.steamArtworkIsMatchedAutomatically')}</p>
          <ArtworkEditor title={title} value={artwork} onChange={(art) => setArtwork((current) => ({ ...current, ...art }))} onBusy={setArtBusy} />
          <div className="flex gap-2">
            <Button variant="primary" disabled={busy || artBusy} onClick={() => chooseExe()}>
              <FolderOpen className="size-3.5" />
              {busy ? t('downloads.file.adding') : t('library.findTheExe')}
            </Button>
            <Button variant="ghost" onClick={back}>
              {t('bigpicture.back')}
            </Button>
          </div>
        </>
      ) : (
        <>
          <GameSearch inputRef={input} query={query} onQuery={setQuery} onPick={(slug) => void pick(slug)} onRequest={onRequest} />
          {looking ? <AsciiBar fraction={null} cells={18} showPct={false} className="text-muted-foreground" /> : null}
          <button
            type="button"
            onClick={() => {
              setManual(true)
              setTitle(query.trim())
            }}
            className="kryo-square w-fit text-left text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
          >
            {t('library.notOnKryoToAdd')}
          </button>
          {onImport ? (
            <button
              type="button"
              onClick={onImport}
              className="kryo-square w-fit text-left text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
            >
              {t('library.gamesInAnotherLauncherSteam')}
            </button>
          ) : null}
        </>
      )}
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
    </Modal>
  )
}

/**
 * Find a game on kryo.to by name: what Add a game searches with, and "Which
 * game is this?" when a file's name does not say (downloads/InstallFromFile.tsx).
 * A pasted kryo.to link goes straight to its game. Adult games are left out
 * when the reader hides them, as on the site.
 */
export function GameSearch({
  query,
  onQuery,
  onPick,
  inputRef,
  onRequest,
}: {
  query: string
  onQuery: (q: string) => void
  onPick: (slug: string) => void
  inputRef?: React.RefObject<HTMLInputElement | null>
  /** Nothing found: ask kryo.to for it, with what was typed. */
  onRequest?: (title: string) => void
}) {
  const t = useT()
  const showAdult = useShowAdult()
  const hideAdult = useHideAdult()
  const [hits, setHits] = useState<CatalogHit[] | null>(null)
  const [searchError, setSearchError] = useState(false)
  const [searching, setSearching] = useState(false)
  const [retry, setRetry] = useState(0)

  // Type to search; a pasted kryo.to link goes straight to the game.
  useEffect(() => {
    const q = query.trim()
    const slug = slugFrom(q)
    if (slug && /kryo\.to\/game\//.test(q)) {
      onPick(slug)
      return
    }
    setSearchError(false)
    setHits(null)
    if (q.length < 2) { setSearching(false); return }
    setSearching(true)
    let cancelled = false
    const t = window.setTimeout(() => {
      void searchCatalog(q, 12)
        .then((h) => !cancelled && setHits(withoutAdult(h, hideAdult).slice(0, 6)))
        .catch(() => !cancelled && setSearchError(true))
        .finally(() => !cancelled && setSearching(false))
    }, 180)
    return () => {
      cancelled = true
      window.clearTimeout(t)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query, retry])

  return (
    <>
      <label className="kryo-pill flex h-10 items-center gap-2 border border-border bg-background px-4 text-muted-foreground focus-within:border-foreground">
        <Search className="size-4 shrink-0" />
        <input
          ref={inputRef}
          value={query}
          onChange={(e) => onQuery(e.target.value)}
          placeholder={t('library.sidebar.searchSite')}
          aria-label={t('library.sidebar.searchSite')}
          className="kryo-square min-w-0 grow bg-transparent text-sm text-foreground outline-none placeholder:text-muted-foreground"
        />
      </label>
      {searching ? <p role="status" className="text-xs text-muted-foreground">{t('library.searching')}</p> : null}
      {searchError ? <div role="alert" className="grid gap-2 text-xs text-destructive">
        <p>{t('library.searchIsUnavailableRightNow')}</p>
        <Button size="sm" onClick={() => setRetry(n => n + 1)}>{t('chat.setup.retry')}</Button>
      </div> : null}
      {hits && hits.length ? (
        <ul className="grid gap-1">
          {hits.map((h) => (
            <li key={h.slug}>
              <button
                type="button"
                onClick={() => onPick(h.slug)}
                className="kryo-radius flex w-full items-center gap-3 p-2 text-left hover:bg-secondary"
              >
                <Picture
                  src={artSrc(h.cover_vertical || h.cover)}
                  tint={artTint([h.cover_vertical, h.cover])}
                  blur={adultBlur(h.nsfw, showAdult)}
                  cells={false}
                  className="h-12 w-8 shrink-0"
                  style={{ borderRadius: 'min(var(--kryo-radius), 4px)' }}
                  // No cover: the game's title set in the box, never an empty one.
                  fallback={
                    <TitleCard title={h.title} />
                  }
                />
                <span className="grid min-w-0">
                  <span className="truncate text-sm text-foreground">{h.title}</span>
                  <span className="truncate text-[11px] text-muted-foreground">{[h.developer, h.year].filter(Boolean).join(' · ')}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      ) : hits ? (
        <div className="grid gap-2">
          <p className="text-xs text-muted-foreground">{t('library.nothingOnKryoToBy')}</p>
          {/* kryo.to's Request a game, with the name typed in (lib/game-help.ts). */}
          {onRequest ? (
            <Button size="sm" className="w-fit" onClick={() => onRequest(query.trim())}>
              <MessageSquarePlus className="size-3" />
              {t('game.menu.requestGame')}
            </Button>
          ) : null}
        </div>
      ) : null}
    </>
  )
}

function Choice({ icon, title, body, onClick, disabled }: { icon: React.ReactNode; title: string; body: string; onClick: () => void; disabled?: boolean }) {
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      className="kryo-radius kryo-press grid gap-1.5 border border-border p-4 text-left hover:border-foreground disabled:opacity-40 [&>svg]:size-6"
    >
      {icon}
      <b className="text-sm text-foreground">{title}</b>
      <span className="text-xs text-muted-foreground">{body}</span>
    </button>
  )
}
