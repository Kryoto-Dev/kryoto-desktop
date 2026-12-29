import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { byTitle } from '@/lib/format'
import { adultBlur, useHideAdult, useShowAdult } from '@/lib/adult'
import { artSrc } from '@/lib/art'
import { searchCatalog, type CatalogHit } from '@/lib/catalog-search'
import { storeHits } from '@/lib/search-hits'
import { cn } from '@/lib/utils'
import { isTauri } from '@/lib/bridge'
import { closeSearch, onPopupChange, onPopupHover, onSearchPoint, showSearch, underStore } from '@/lib/popup'
import { useAdultFlags } from '@/hooks/useSaved'
import { Floating, useDismiss } from '@/ui'
import { Search, X } from '@/ui/pixel-icons'
import { useI18n } from '@/i18n'
import { SearchFindings, type FindingsView } from '@/shell/SearchFindings'

/** A game already on this PC (or in the account's kryo.to library). */
/** `savedSlug`: in the account's library and not on this PC, so kryo.to is asked whether it is adult. */
export type SearchGame = { id: string; title: string; cover: string | null; nsfw?: boolean; savedSlug?: string; onOpen: () => void }

/** A place the search can take you: a Settings section, a page, a dialog. */
export type SearchAction = {
  id: string
  label: string
  /** 'Settings', 'Pages': the heading it sits under. */
  group: string
  /** Words that also find it: "theme" for Appearance. */
  keywords?: string
  hint?: string
  onSelect: () => void
}

type Row = {
  key: string
  label: string
  group: string
  hint?: string
  cover?: string | null
  coverClass?: string
  /** A result you opened: what the history remembers, instead of the typing. */
  pick?: Recent
  run: () => void
}

/**
 * One result opened from the search, kept so the history can open it again.
 * `id` is the game's id, the catalogue slug, or the action's id.
 */
type Recent = { label: string; group: string; kind: 'game' | 'hit' | 'action'; id: string }

const RECENT_KEY = 'kryoto.search.recent'
const RECENT_MAX = 6
/** Rows one group may show. Settings hold every setting, so more fit there. */
const GROUP_MAX = 5
const SETTINGS_MAX = 8
/** Games asked of kryo.to: more than are listed, as some are left out (on this PC already, or hidden adult games). */
const HITS_ASKED = 12

const KINDS = new Set<Recent['kind']>(['game', 'hit', 'action'])

function loadRecent(): Recent[] {
  try {
    const raw = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]') as unknown
    if (!Array.isArray(raw)) return []
    // Typed queries from before this were strings: they are not picks.
    return raw
      .filter((v): v is Recent => {
        if (!v || typeof v !== 'object') return false
        const r = v as Partial<Recent>
        return (
          typeof r.label === 'string' &&
          typeof r.group === 'string' &&
          typeof r.id === 'string' &&
          KINDS.has(r.kind as Recent['kind'])
        )
      })
      .slice(0, RECENT_MAX)
  } catch {
    return []
  }
}

function writeRecent(next: Recent[]) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(next.slice(0, RECENT_MAX)))
  } catch {
    /* not important */
  }
}

const samePick = (a: Recent, b: Recent) => a.kind === b.kind && a.id === b.id

function saveRecent(pick: Recent) {
  writeRecent([pick, ...loadRecent().filter((v) => !samePick(v, pick))])
}

function forgetRecent(pick: Recent) {
  writeRecent(loadRecent().filter((v) => !samePick(v, pick)))
}

/** "themes" is "theme"; "Saves" is "save". Both sides of a match get this. */
function singular(word: string): string {
  return word.length > 3 && word.endsWith('s') && !word.endsWith('ss') ? word.slice(0, -1) : word
}

/** Words too common to mean a place: "a", "the", "for". */
const STOP = new Set(['a', 'an', 'the', 'of', 'for', 'and', 'to', 'in', 'on', 'at', 'my', 'your'])

function words(text: string): string[] {
  return text
    .toLowerCase()
    .split(/[\s&:/.(),-]+/)
    .map(singular)
    .filter((w) => w.length > 1 && !STOP.has(w))
}

/** How many letters apart two words are, given up early past `max`. */
function apart(a: string, b: string, max: number): number {
  if (Math.abs(a.length - b.length) > max) return max + 1
  let prev = Array.from({ length: b.length + 1 }, (_, j) => j)
  for (let i = 1; i <= a.length; i++) {
    const cur = [i]
    let rowMin = i
    for (let j = 1; j <= b.length; j++) {
      const step = a[i - 1] === b[j - 1] ? 0 : 1
      cur[j] = Math.min(prev[j]! + 1, cur[j - 1]! + 1, prev[j - 1]! + step)
      rowMin = Math.min(rowMin, cur[j]!)
    }
    if (rowMin > max) return max + 1
    prev = cur
  }
  return prev[b.length]!
}

/** Letters that may be mistyped in a word this long. */
const allowance = (word: string) => (word.length >= 8 ? 3 : word.length >= 6 ? 2 : word.length >= 4 ? 1 : 0)

/** 0 exact, 1 a start, 2+ a miss - the closer the spelling, the lower. */
function fit(typed: string, word: string): number | undefined {
  if (typed === word) return 0
  if (typed.length < 2 || word.length < 2) return undefined
  if (word.startsWith(typed) || typed.startsWith(word)) return 1
  const slack = allowance(typed)
  if (!slack) return undefined
  const missed = apart(typed, word, slack)
  return missed <= slack ? 2 + missed : undefined
}

/** Lower is closer; undefined is no match. A typed name beats its keywords. */
function score(label: string, keywords: string | undefined, q: string): number | undefined {
  const name = label.toLowerCase()
  if (name === q) return 0
  if (name.startsWith(q)) return 1
  if (name.includes(q)) return 2
  const typed = q.split(/\s+/).filter(Boolean).map(singular)
  let best: number | undefined
  const consider = (text: string | undefined, penalty: number) => {
    if (!text) return
    for (const word of words(text)) {
      for (const t of typed) {
        const at = fit(t, word)
        if (at === undefined) continue
        const scored = at + penalty
        if (best === undefined || scored < best) best = scored
      }
    }
  }
  // Its own words first, then the keywords, so a typed name still wins.
  consider(label, 0)
  consider(keywords, 2)
  return best
}

/** The findings panel's width (`w-[23rem]`), for telling whether it would land on the Store. */
const PANEL_W = 368

/**
 * The row's search: games, Settings and pages, grouped and ranked, openable
 * from anywhere with `/` or Ctrl+K. It adds one icon to the row and, opened,
 * grows that icon into a field in place, so the row keeps its tabs and the
 * Store's address and nothing jumps: the findings drop down under the field.
 *
 * The Store is a web view of its own over the shell, so findings drawn in the
 * shell's page would land under it. Over the Store they are drawn by the menu
 * view instead (`lib/popup.ts`, PopupApp), and the Store stays on screen: it
 * used to be hidden while the search was open, which turned the whole page
 * black (Preview 0.4.3-preview.17).
 */
export const RowSearch = memo(function RowSearch({
  games,
  actions,
  onOpenSlug,
  onSeeAll,
  onOpenChange,
  onSettle,
}: {
  games: SearchGame[]
  actions: SearchAction[]
  onOpenSlug: (slug: string) => void
  /** Everything on kryo.to that matches, in the Store. */
  onSeeAll: (query: string) => void
  /** The shell moves the Store out from under the findings. */
  onOpenChange?: (open: boolean) => void
  /** The bar has finished growing or shrinking: the row can fold or unfold. */
  onSettle?: () => void
}) {
  const { t } = useI18n()
  /** A group's heading: the groups are kept (and remembered) in English. */
  const groupName = useCallback(
    (group: string) =>
      group === 'Recent'
        ? t('shell.search.recent')
        : group === 'Games'
          ? t('shell.search.games')
          : group === 'Settings'
            ? t('shell.search.settings')
            : group === 'Pages'
              ? t('shell.search.pages')
              : group,
    [t],
  )
  const showAdult = useShowAdult()
  const hideAdult = useHideAdult()
  const [open, setOpen] = useState(false)
  // The pill grows a frame after it opens, into room the row has already
  // given it: the row's own width (and fold) is settled before it moves.
  const [grown, setGrown] = useState(false)
  const [query, setQuery] = useState('')
  const [hits, setHits] = useState<CatalogHit[]>([])
  /** kryo.to did not answer: said so, never as "nothing found" (KB-0614). */
  const [failed, setFailed] = useState(false)
  const [busy, setBusy] = useState(false)
  const [active, setActive] = useState(0)
  const [recent, setRecent] = useState<Recent[]>(loadRecent)
  // The findings go over the Store, in the menu view, rather than in this page.
  const [overStore, setOverStore] = useState(false)
  // The row has settled after the bar grew: the findings are placed again under it.
  const [settled, setSettled] = useState(0)
  const isOpen = useRef(false)
  const pointerOnPanel = useRef(false)
  const field = useRef<HTMLInputElement | null>(null)
  const trigger = useRef<HTMLButtonElement | null>(null)
  const wrap = useRef<HTMLDivElement | null>(null)
  const panel = useRef<HTMLDivElement | null>(null)
  const asked = useRef(0)
  const raf1 = useRef<number | null>(null)
  const raf2 = useRef<number | null>(null)
  const cancelGrow = useCallback(() => {
    if (raf1.current !== null) cancelAnimationFrame(raf1.current)
    if (raf2.current !== null) cancelAnimationFrame(raf2.current)
    raf1.current = null
    raf2.current = null
  }, [])
  useEffect(() => cancelGrow, [cancelGrow])

  const show = useCallback(() => {
    cancelGrow()
    const at = wrap.current?.getBoundingClientRect()
    setOverStore(!!at && isTauri() && underStore({ left: at.left, right: at.left + PANEL_W, top: at.bottom, bottom: at.bottom + 240 }))
    isOpen.current = true
    setOpen(true)
    setActive(0)
    onOpenChange?.(true)
    raf1.current = requestAnimationFrame(() => {
      raf1.current = null
      raf2.current = requestAnimationFrame(() => {
        raf2.current = null
        setGrown(true)
        field.current?.focus()
      })
    })
  }, [cancelGrow, onOpenChange])
  // The field takes the keyboard the moment it is there, not once the pill
  // has grown two frames later: what is typed right after `/` lands in it
  // instead of being lost (a busy Linux window dropped the first letters).
  useLayoutEffect(() => {
    if (open) field.current?.focus({ preventScroll: true })
  }, [open])

  const hide = useCallback(
    (refocus = true) => {
      cancelGrow()
      isOpen.current = false
      pointerOnPanel.current = false
      closeSearch()
      setGrown(false)
      setOpen(false)
      setQuery('')
      setHits([])
      setFailed(false)
      setActive(0)
      setRecent(loadRecent())
      onOpenChange?.(false)
      if (refocus) trigger.current?.focus()
    },
    [cancelGrow, onOpenChange],
  )

  // `/` or Ctrl+K, from anywhere in the client's pages.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null
      const typing = !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable)
      const slash = e.key === '/' && !typing && !e.ctrlKey && !e.metaKey && !e.altKey
      const chord = (e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'k'
      if (!slash && !chord) return
      e.preventDefault()
      show()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [show])

  // A press outside closes it, and so does Escape from anywhere: right after
  // opening, the field has not taken focus yet.
  useDismiss(open, wrap, () => hide())

  // The row measured its width before the bar had moved; once it has settled,
  // it measures again, so a closed search gives its room back.
  useEffect(() => {
    const timer = window.setTimeout(() => {
      onSettle?.()
      setSettled((n) => n + 1)
    }, 360)
    return () => window.clearTimeout(timer)
  }, [open, onSettle])

  // kryo.to's answers, asked once the typing stops.
  const q = query.trim().toLowerCase()
  useEffect(() => {
    if (!open || q.length < 2) {
      setHits([])
      setFailed(false)
      setBusy(false)
      return
    }
    const mine = ++asked.current
    setBusy(true)
    const timer = window.setTimeout(() => {
      void searchCatalog(q, HITS_ASKED)
        .then((found) => {
          if (asked.current !== mine) return
          setHits(found)
          setFailed(false)
        })
        .catch(() => {
          if (asked.current !== mine) return
          setHits([])
          setFailed(true)
        })
        .finally(() => {
          if (asked.current === mine) setBusy(false)
        })
    }, 200)
    return () => window.clearTimeout(timer)
  }, [open, q])

  // Opening a remembered result re-finds it by id, so a game that has since
  // gone, or a setting that moved, is forgotten rather than opened stale.
  const openRecent = useCallback(
    (pick: Recent) => {
      if (pick.kind === 'action') {
        const action = actions.find((a) => a.id === pick.id)
        action?.onSelect()
        return !!action
      }
      if (pick.kind === 'game') {
        const game = games.find((g) => g.id === pick.id)
        game?.onOpen()
        return !!game
      }
      onOpenSlug(pick.id)
      return true
    },
    [actions, games, onOpenSlug],
  )

  // The player's own games to show: the best matches, or the first few with nothing typed.
  const best = useMemo(() => {
    if (!open) return []
    if (!q) return games.slice(0, 4)
    return games
      .map((g) => ({ g, at: score(g.title, undefined, q) }))
      .filter((x): x is { g: SearchGame; at: number } => x.at !== undefined)
      .sort((a, b) => a.at - b.at || byTitle(a.g, b.g))
      .slice(0, GROUP_MAX)
      .map((x) => x.g)
  }, [open, q, games])
  const bestSaved = useMemo(() => best.flatMap((g) => g.savedSlug ?? []), [best])
  const isAdult = useAdultFlags(bestSaved)
  // As a string, so the rows are only made again when an answer changes them.
  const adultSaved = bestSaved.filter(isAdult).join(' ')

  const rows = useMemo<Row[]>(() => {
    if (!open) return []
    const adult = new Set(adultSaved.split(' '))
    const mine = best
      .filter((g) => !(g.savedSlug && hideAdult && adult.has(g.savedSlug)))
      .map<Row>((g) => ({
        key: `game:${g.id}`,
        label: g.title,
        group: 'Games',
        hint: g.savedSlug ? t('shell.webView.inLibrary') : t('shell.search.onThisPc'),
        cover: g.cover,
        coverClass: adultBlur(g.savedSlug ? adult.has(g.savedSlug) : g.nsfw, showAdult),
        pick: { label: g.title, group: 'Games', kind: 'game', id: g.id },
        run: g.onOpen,
      }))

    if (!q) {
      // A game hidden or removed since is not named again.
      const remembered = recent.filter((p) => p.kind !== 'game' || games.some((g) => g.id === p.id)).map<Row>((pick) => ({
        key: `recent:${pick.kind}:${pick.id}`,
        label: pick.label,
        group: 'Recent',
        hint: groupName(pick.group),
        pick,
        run: () => {
          if (!openRecent(pick)) {
            forgetRecent(pick)
            setRecent(loadRecent())
          }
        },
      }))
      const known = actions
        .filter((a) => a.group === 'Settings')
        .slice(0, 3)
        .map<Row>((a) => ({
          key: a.id,
          label: a.label,
          group: 'Settings',
          hint: a.hint,
          pick: { label: a.label, group: a.group, kind: 'action', id: a.id },
          run: a.onSelect,
        }))
      return [...remembered, ...mine, ...known]
    }

    const here = new Set(mine.map((r) => r.label.toLowerCase()))
    const { shown, more } = storeHits(hits, {
      asked: HITS_ASKED,
      max: GROUP_MAX,
      leaveOut: (h) => here.has(h.title.toLowerCase()) || (hideAdult && h.nsfw),
    })
    const catalog = shown.map<Row>((h) => ({
      key: `hit:${h.slug}`,
      label: h.title,
      group: 'kryo.to',
      hint: [h.developer, h.year ? String(h.year) : null].filter(Boolean).join(' · ') || t('shell.search.catalogue'),
      cover: h.cover_vertical || h.cover || null,
      // An adult game's art is blurred, exactly as Add a game draws it.
      coverClass: adultBlur(h.nsfw, showAdult),
      pick: { label: h.title, group: 'kryo.to', kind: 'hit', id: h.slug },
      run: () => onOpenSlug(h.slug),
    }))
    // Only a few fit here; the Store lists the rest, as its own search does.
    if (more) catalog.push({ key: 'hits:all', label: t('shell.seeAll'), group: 'kryo.to', run: () => onSeeAll(q) })

    const scored = actions
      .map((a) => ({ a, at: score(a.label, a.keywords, q) }))
      .filter((x): x is { a: SearchAction; at: number } => x.at !== undefined)
      .sort((x, y) => x.at - y.at)
    // A loose spelling is a guess: show it only when nothing fits better.
    const found = scored.length && scored[0]!.at <= 2 ? scored.filter((x) => x.at <= 3) : scored

    const group = (name: string) =>
      found
        .filter(({ a }) => a.group === name)
        .slice(0, name === 'Settings' ? SETTINGS_MAX : GROUP_MAX)
        .map<Row>(({ a }) => ({
          key: a.id,
          label: a.label,
          group: a.group,
          hint: a.hint,
          pick: { label: a.label, group: a.group, kind: 'action', id: a.id },
          run: a.onSelect,
        }))

    // Settings before the catalogue: it answers late, so it cannot move rows
    // under the pointer.
    return [...mine, ...group('Settings'), ...group('Pages'), ...catalog]
  }, [open, q, recent, games, best, adultSaved, hits, actions, onOpenSlug, onSeeAll, showAdult, hideAdult, openRecent, t, groupName])

  // `Floating` caps the panel at the height it last measured, and the rows
  // change under it as you type. Give it the room under the trigger again, so
  // it grows with them (and scrolls) instead of spilling out of its own box.
  useLayoutEffect(() => {
    if (!open) return
    const fit = () => {
      const el = panel.current
      const t = trigger.current
      if (!el || !t) return
      // The gap and edge `Floating` places it with.
      const room = window.innerHeight - t.getBoundingClientRect().bottom - 16
      el.style.maxHeight = `${Math.max(140, room)}px`
    }
    fit()
    window.addEventListener('resize', fit)
    return () => window.removeEventListener('resize', fit)
  }, [open, rows])

  // Keep the lit row in view.
  useEffect(() => {
    if (!open) return
    const el = rows[active] ? document.getElementById(`row-search-${rows[active].key}`) : null
    el?.scrollIntoView({ block: 'nearest' })
  }, [active, open, rows])

  const view = useMemo<FindingsView>(
    () => ({
      rows: rows.map((row, i) => ({
        key: row.key,
        label: row.label,
        heading: i === 0 || rows[i - 1]?.group !== row.group ? groupName(row.group) : undefined,
        headingNote: row.group === 'kryo.to' && busy ? t('shell.search.searching') : undefined,
        hint: row.hint,
        // Absent for rows that are not games; null draws a game's initial in place of a cover.
        cover: row.cover === undefined ? undefined : artSrc(row.cover),
        coverClass: row.coverClass,
      })),
      active,
      q,
      empty: q === '' ? t('shell.search.empty') : busy ? t('shell.search.looking') : failed ? 'Search is unavailable right now. Try again.' : t('shell.search.nothing', { query: q }),
      label: t('shell.search.results'),
      keys: { move: t('shell.search.move'), open: t('shell.search.open'), close: t('shell.search.closeKey') },
    }),
    [rows, active, q, busy, failed, groupName, t],
  )

  const take = (row: Row) => {
    // History is the result you opened, not the letters you found it with.
    if (row.pick) saveRecent(row.pick)
    // Picking a result goes to what was picked: the field unmounts and focus
    // falls to the page, so the trigger does not come back wearing its focus
    // ring long after the search is closed.
    hide(false)
    row.run()
  }

  const activeRow = rows[active]
  const latest = useRef({ rows, take })
  latest.current = { rows, take }

  // Over the Store: the menu view draws the findings, again whenever they
  // change, and says what was pointed at and picked.
  useEffect(() => {
    if (!open || !overStore || !grown) return
    const at = wrap.current?.getBoundingClientRect()
    if (!at) return
    showSearch(
      at,
      view,
      (i) => {
        const row = latest.current.rows[i]
        if (row) latest.current.take(row)
      },
    )
  }, [open, overStore, grown, view, settled])

  useEffect(() => {
    if (!open || !overStore) return
    const stops = [
      // Closed from over there: a click on the Store, the window left behind.
      onPopupChange((menu) => {
        if (menu !== 'search' && isOpen.current) hide(false)
      }),
      onPopupHover((inside) => (pointerOnPanel.current = inside)),
      onSearchPoint((i) => setActive(i)),
    ]
    return () => stops.forEach((stop) => stop())
  }, [open, overStore, hide])

  return (
    // Closed, this is the icon's own 9. Opened, it takes the field's width at
    // once, so the row gives that room up before the pill unrolls into it.
    <div
      ref={wrap}
      // Presses here belong to the search, not to "a press outside the menu".
      data-menu-host="search"
      className={cn(
        'relative flex h-9 shrink-0 items-center',
        open ? 'w-60' : 'w-9 transition-[width] duration-300 ease-[cubic-bezier(0.32,0.72,0,1)]',
      )}
    >
      <div
        className={cn(
          'kryo-pill flex h-9 items-center overflow-hidden border bg-card transition-[width,border-color,background-color] duration-300 ease-[cubic-bezier(0.32,0.72,0,1)]',
          open && grown ? 'w-60 border-foreground/60 bg-background' : 'w-9 border-border hover:border-foreground',
        )}
      >
        <button
          ref={trigger}
          type="button"
          aria-label={t('shell.search.label')}
          title={open ? undefined : t('shell.search.title')}
          aria-expanded={open}
          onClick={() => (open ? field.current?.focus() : show())}
          className={cn(
            'grid size-9 shrink-0 place-items-center transition-colors',
            open ? 'text-foreground' : 'text-muted-foreground hover:text-foreground',
          )}
        >
          <Search className="size-3.5" />
        </button>

        {open ? (
          <input
            ref={field}
            role="combobox"
            aria-expanded={rows.length > 0}
            aria-controls="row-search-results"
            aria-activedescendant={activeRow ? `row-search-${activeRow.key}` : undefined}
            aria-autocomplete="list"
            aria-label={t('shell.search.fieldLabel')}
            spellCheck={false}
            // Over the Store, a click on the page does not reach this one, so
            // the field losing the keyboard is what says the reader went there.
            onBlur={() => {
              if (!overStore) return
              window.setTimeout(() => {
                if (!isOpen.current || pointerOnPanel.current) return
                if (document.hasFocus() && document.activeElement === field.current) return
                hide(false)
              }, 150)
            }}
            placeholder={t('shell.search.placeholder')}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value)
              setActive(0)
            }}
            onKeyDown={(e) => {
              if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                e.preventDefault()
                if (!rows.length) return
                const step = e.key === 'ArrowDown' ? 1 : -1
                setActive((i) => (i + step + rows.length) % rows.length)
              } else if (e.key === 'Enter') {
                const row = rows[active]
                if (row) {
                  e.preventDefault()
                  take(row)
                }
              }
            }}
            className="kryo-fade kryo-square min-w-0 grow bg-transparent pr-0.5 text-[11px] text-foreground outline-none placeholder:text-muted-foreground"
          />
        ) : null}

        {open ? (
          <button
            type="button"
            aria-label={query ? t('shell.search.clear') : t('shell.search.close')}
            onClick={() => {
              if (query) {
                setQuery('')
                field.current?.focus()
              } else hide()
            }}
            className="kryo-fade grid size-8 shrink-0 place-items-center text-muted-foreground transition-colors hover:text-foreground"
          >
            <X className="size-3.5" />
          </button>
        ) : null}
      </div>

      {open && !overStore ? (
        <Floating
          anchor={() => wrap.current?.getBoundingClientRect()}
          panelRef={panel}
          gap={8}
          className="k-popover kryo-radius flex w-[23rem] flex-col overflow-hidden border border-border bg-popover p-1 shadow-2xl shadow-black/40"
        >
          <SearchFindings view={view} onPick={(i) => rows[i] && take(rows[i])} onPoint={setActive} />
        </Floating>
      ) : null}
    </div>
  )
})
