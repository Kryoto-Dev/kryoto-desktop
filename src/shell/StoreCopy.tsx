import { useEffect, useMemo, useRef, useState } from 'react'
import { Search } from '@/ui/pixel-icons'
import { AsciiBar, Button, Label, Matrix, Segmented } from '@/ui'
import { EmptyState } from '@/ui/EmptyState'
import { Art } from '@/library/Art'
import { RichText } from '@/rich/RichText'
import { useHideAdult, withoutAdult } from '@/lib/adult'
import { copyIndex, nodesApi, noteCopyUsed, type CatalogIndex, type CopyGame } from '@/lib/node-catalog'
import { copyPageItems, orderedGames, rowOf, searchCopy, type CopyOrder, type CopyPageItem } from '@/lib/node-copy'
import type { CatalogHit } from '@/lib/catalog-search'
import { takenLabel } from '@/lib/screenshots'
import { cn } from '@/lib/utils'
import { useT } from '@/i18n'

/**
 * The Store's slot while kryo.to cannot be reached: kryo.to's public catalog
 * as the Kryoto Nodes keep it (lib/node-catalog.ts), read-only and native.
 * Home (kryo.to's popular, new and updated rows), Browse, Search and the
 * catalog's pages; a game opens the Library's own page for it
 * (library/CatalogGamePage.tsx), filled from the copy. The line along the top
 * says whose copy it is and from when, and kryo.to is one press away.
 *
 * Shown by the shell only when nodes are on and a copy is there; otherwise the
 * Store says what it always said (shell/WebView.tsx WebSlot).
 */

let kept: CatalogIndex | null = null

/**
 * The copy's index while `wanted` (the Store cannot reach kryo.to), or null:
 * nodes off, no copy, or kryo.to answering. Asked once each time kryo.to goes.
 */
export function useStoreCopy(wanted: boolean): CatalogIndex | null {
  const [index, setIndex] = useState<CatalogIndex | null>(wanted ? kept : null)
  useEffect(() => {
    if (!wanted) return setIndex(null)
    let live = true
    if (kept) setIndex(kept)
    void copyIndex().then((got) => {
      kept = got
      if (!live) return
      setIndex(got)
      if (got) noteCopyUsed(got.issued)
    })
    return () => {
      live = false
    }
  }, [wanted])
  return index
}

type Screen = { kind: 'home' } | { kind: 'browse'; order: CopyOrder } | { kind: 'search'; q: string } | { kind: 'page'; page: string }

const PAGE_LABEL: Record<string, string> = {
  collections: 'shell.menu.collections',
  requests: 'shell.copy.requests',
  faq: 'shell.copy.faq',
  help: 'shell.copy.help',
}
const PAGE_ORDER = ['collections', 'requests', 'faq', 'help']

/** Where the Store was sent, as a screen of the copy; a game page as its slug. */
export function screenFor(url: string, pages: string[]): { screen: Screen; game: string | null } {
  let u: URL
  try {
    u = new URL(url)
  } catch {
    return { screen: { kind: 'home' }, game: null }
  }
  const game = u.pathname.match(/^\/game\/([a-z0-9-]+)/i)?.[1]?.toLowerCase() ?? null
  if (game) return { screen: { kind: 'home' }, game }
  const q = u.searchParams.get('q')?.trim()
  if (q) return { screen: { kind: 'search', q }, game: null }
  if (/^\/(catalog|browse|games)(\/|$)/.test(u.pathname)) return { screen: { kind: 'browse', order: 'popular' }, game: null }
  const page = u.pathname.split('/')[1] ?? ''
  if (pages.includes(page)) return { screen: { kind: 'page', page }, game: null }
  return { screen: { kind: 'home' }, game: null }
}

const ROW = 12
const BROWSE_STEP = 120

export function StoreCopy({
  index,
  url,
  onGame,
  onRetry,
  onLibrary,
  statusUrl,
  onStatus,
}: {
  index: CatalogIndex
  /** Where the Store was sent: the copy opens on the same place. */
  url: string
  /** Opens a game's page; `replace` when the Store had been sent to it (Back then skips it). */
  onGame: (slug: string, replace: boolean) => void
  onRetry: () => void
  onLibrary: () => void
  /** kryo.to's status page, when it answers. */
  statusUrl: string | null
  onStatus: () => void
}) {
  const t = useT()
  const hideAdult = useHideAdult()
  const pages = useMemo(() => PAGE_ORDER.filter((p) => index.pages.includes(p)), [index.pages])
  const asked = useMemo(() => screenFor(url, pages), [url, pages])
  const [screen, setScreen] = useState<Screen>(asked.screen)
  const [query, setQuery] = useState(asked.screen.kind === 'search' ? asked.screen.q : '')
  // A game page the Store was sent to opens as the Library's page for it, in this entry's place.
  const sent = useRef<string | null>(null)
  useEffect(() => {
    setScreen(asked.screen)
    if (asked.screen.kind === 'search') setQuery(asked.screen.q)
  }, [asked])
  useEffect(() => {
    if (asked.game && sent.current !== url) {
      sent.current = url
      onGame(asked.game, true)
    }
  }, [asked, url, onGame])

  const games = useMemo(() => withoutAdult(index.games, hideAdult), [index.games, hideAdult])
  const shown = useMemo(() => ({ games, orderings: index.orderings }), [games, index.orderings])
  const search = (q: string) => {
    setQuery(q)
    setScreen(q.trim() ? { kind: 'search', q: q.trim() } : { kind: 'home' })
  }
  const tab = (active: boolean) =>
    cn(
      'kryo-pill h-8 px-3 text-[11px] uppercase tracking-wider transition-colors',
      active ? 'bg-secondary text-foreground' : 'text-muted-foreground hover:text-foreground',
    )

  return (
    <div className="absolute inset-0 flex min-h-0 flex-col bg-background">
      <div role="status" className="flex min-h-9 shrink-0 flex-wrap items-center gap-x-3 gap-y-1 border-b border-border px-4 py-1.5 text-[11px] text-muted-foreground">
        <Matrix state="connect" className="size-3 shrink-0" />
        <span className="min-w-0 grow">{t('shell.copy.line', { time: takenLabel(index.issued) })}</span>
        <Button size="sm" onClick={onRetry}>
          {t('shell.webView.tryAgain')}
        </Button>
        {statusUrl ? (
          <Button size="sm" variant="ghost" onClick={onStatus}>
            {t('shell.webView.statusPage')}
          </Button>
        ) : null}
        <Button size="sm" variant="ghost" onClick={onLibrary}>
          {t('shell.webView.goToLibrary')}
        </Button>
      </div>

      <nav className="flex shrink-0 flex-wrap items-center gap-1 border-b border-border px-4 py-2" aria-label={t('shell.copy.nav')}>
        <button type="button" className={tab(screen.kind === 'home')} aria-current={screen.kind === 'home' ? 'page' : undefined} onClick={() => setScreen({ kind: 'home' })}>
          {t('shell.menu.home')}
        </button>
        <button type="button" className={tab(screen.kind === 'browse')} aria-current={screen.kind === 'browse' ? 'page' : undefined} onClick={() => setScreen({ kind: 'browse', order: 'popular' })}>
          {t('shell.tab.browse')}
        </button>
        {pages.map((p) => (
          <button key={p} type="button" className={tab(screen.kind === 'page' && screen.page === p)} aria-current={screen.kind === 'page' && screen.page === p ? 'page' : undefined} onClick={() => setScreen({ kind: 'page', page: p })}>
            {t(PAGE_LABEL[p]!)}
          </button>
        ))}
        <label className="kryo-pill ml-auto flex h-8 min-w-48 items-center gap-2 border border-border bg-card px-3 text-muted-foreground focus-within:border-foreground">
          <Search className="size-3.5 shrink-0" aria-hidden />
          <input
            value={query}
            onChange={(e) => search(e.target.value)}
            placeholder={t('mobile.store.searchGames')}
            aria-label={t('mobile.store.searchGames')}
            spellCheck={false}
            className="kryo-square min-w-0 grow bg-transparent text-xs text-foreground outline-none placeholder:text-muted-foreground"
          />
        </label>
      </nav>

      <div className="min-h-0 grow overflow-auto">
        <div className="mx-auto grid w-full max-w-6xl gap-8 p-6">
          {screen.kind === 'home' ? (
            (['popular', 'new', 'updated'] as const).map((order) => {
              const row = rowOf(shown, order, ROW)
              if (!row.length) return null
              return (
                <section key={order} className="grid gap-3">
                  <div className="flex items-center gap-3">
                    <Label>{t(ORDER_LABEL[order])}</Label>
                    <span className="h-px grow bg-border" />
                    <button type="button" className="text-[11px] text-muted-foreground underline-offset-2 hover:text-foreground hover:underline" onClick={() => setScreen({ kind: 'browse', order })}>
                      {t('shell.seeAll')}
                    </button>
                  </div>
                  <CopyGrid games={row} onGame={(slug) => onGame(slug, false)} />
                </section>
              )
            })
          ) : screen.kind === 'browse' ? (
            <Browse index={shown} order={screen.order} onOrder={(order) => setScreen({ kind: 'browse', order })} onGame={(slug) => onGame(slug, false)} />
          ) : screen.kind === 'search' ? (
            <SearchResults key={screen.q} q={screen.q} games={games} onGame={(slug) => onGame(slug, false)} />
          ) : (
            <CopyPage key={screen.page} kind={screen.page} games={games} onGame={(slug) => onGame(slug, false)} />
          )}
        </div>
      </div>
    </div>
  )
}

const ORDER_LABEL: Record<CopyOrder, string> = {
  popular: 'shell.copy.popular',
  new: 'shell.menu.new',
  updated: 'mobile.profile.recentlyUpdated',
  title: 'mobile.browse.sortAz',
}

/** Covers as the Library draws games away from this PC (library/LibraryHome.tsx): tall, blurred when adult. */
function CopyGrid({ games, onGame }: { games: CopyGame[]; onGame: (slug: string) => void }) {
  const t = useT()
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-4">
      {games.map((g) => (
        <div key={g.slug} className="group/lift grid gap-1.5">
          <button
            type="button"
            onClick={() => onGame(g.slug)}
            aria-label={t('downloads.openGame', { title: g.title })}
            className="kryo-radius group relative aspect-[2/3] overflow-hidden border border-border bg-card transition-[transform,border-color] duration-200 group-hover/lift:-translate-y-1 group-hover/lift:border-foreground/60 focus-visible:-translate-y-1 focus-visible:border-foreground/60"
          >
            <Art adult={g.nsfw || g.adultBlur} src={g.cover} title={g.title} where="node copy" className="size-full object-cover" />
          </button>
          <span className="truncate text-[11px] text-muted-foreground" title={g.title}>
            {g.title}
          </span>
        </div>
      ))}
    </div>
  )
}

function Browse({ index, order, onOrder, onGame }: { index: Pick<CatalogIndex, 'games' | 'orderings'>; order: CopyOrder; onOrder: (o: CopyOrder) => void; onGame: (slug: string) => void }) {
  const t = useT()
  const [count, setCount] = useState(BROWSE_STEP)
  const all = useMemo(() => orderedGames(index, order), [index, order])
  useEffect(() => setCount(BROWSE_STEP), [order])
  return (
    <section className="grid gap-4">
      <div className="flex flex-wrap items-center gap-3">
        <Label>{t('library.home.allGames')}</Label>
        <span className="text-[11px] tabular-nums text-muted-foreground">{all.length}</span>
        <span className="h-px grow bg-border" />
        <Segmented<CopyOrder>
          label={t('common.sortBy')}
          value={order}
          options={(['popular', 'new', 'updated', 'title'] as const).map((o) => ({ value: o, label: t(ORDER_LABEL[o]) }))}
          onChange={onOrder}
        />
      </div>
      {all.length ? <CopyGrid games={all.slice(0, count)} onGame={onGame} /> : <EmptyState scene="search" title={t('mobile.store.noGamesFound')} />}
      {count < all.length ? (
        <Button className="w-fit justify-self-center" onClick={() => setCount((c) => c + BROWSE_STEP)}>
          {t('library.players.showMore')}
        </Button>
      ) : null}
    </section>
  )
}

function SearchResults({ q, games, onGame }: { q: string; games: CopyGame[]; onGame: (slug: string) => void }) {
  const t = useT()
  const [found, setFound] = useState<CopyGame[] | null>(null)
  useEffect(() => {
    let live = true
    const bySlug = new Map(games.map((g) => [g.slug, g]))
    const timer = window.setTimeout(() => {
      // The nodes' search, drawn with the index's covers; the index's own when it has nothing to say.
      void nodesApi
        .search<CatalogHit>(q, 60)
        .then((hits) => hits.map((h) => bySlug.get(h.slug)).filter((g): g is CopyGame => !!g))
        .catch(() => searchCopy(games, q, 60))
        .then((list) => live && setFound(list))
    }, 150)
    return () => {
      live = false
      window.clearTimeout(timer)
    }
  }, [q, games])
  if (!found) return <AsciiBar fraction={null} cells={16} showPct={false} className="text-muted-foreground" />
  if (!found.length) return <EmptyState scene="search" title={t('mobile.store.noGamesFound')} body={t('mobile.store.nothingMatchedQ', { q })} />
  return <CopyGrid games={found} onGame={onGame} />
}

/** FAQ, help, collections, requests: the copy's page as a plain list; people's words through the shared renderer. */
function CopyPage({ kind, games, onGame }: { kind: string; games: CopyGame[]; onGame: (slug: string) => void }) {
  const t = useT()
  const [items, setItems] = useState<CopyPageItem[] | null>(null)
  useEffect(() => {
    let live = true
    void nodesApi
      .page(kind)
      .then((p) => (p ? copyPageItems(p.data) : []))
      .catch(() => [] as CopyPageItem[])
      .then((list) => live && setItems(list))
    return () => {
      live = false
    }
  }, [kind])
  const bySlug = useMemo(() => new Map(games.map((g) => [g.slug, g])), [games])
  if (!items) return <AsciiBar fraction={null} cells={16} showPct={false} className="text-muted-foreground" />
  if (!items.length) return <EmptyState scene="shelf" title={t('shell.copy.emptyPage')} />
  return (
    <section className="grid gap-4">
      <Label>{t(PAGE_LABEL[kind] ?? 'shell.copy.help')}</Label>
      {items.map((item) => {
        const covers = item.slugs.map((s) => bySlug.get(s)).filter((g): g is CopyGame => !!g).slice(0, 6)
        return (
          <article key={item.key} className="kryo-radius grid gap-2 border border-border bg-card p-4">
            <h3 className="m-0 text-sm font-bold text-foreground">{item.title}</h3>
            {item.body ? (
              <div className="break-words text-xs leading-relaxed text-muted-foreground">
                <RichText text={item.body} />
              </div>
            ) : null}
            {covers.length ? <CopyGrid games={covers} onGame={onGame} /> : null}
          </article>
        )
      })}
    </section>
  )
}
