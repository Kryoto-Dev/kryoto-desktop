import { TeamName } from '@/ui/TeamName'
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { Download, Play, Square } from '@/ui/pixel-icons'
import { Matrix } from '@/ui'
import { CornerMark } from '@/ui/ascii/KryoMark'
import { byTitle } from '@/lib/format'
import { Art } from '@/library/Art'
import { PadBadge } from '@/controller/PadArtView'
import { usePadStore } from '@/hooks/usePads'
import { backOf, confirmOf, familyOf, padLabel } from '@/lib/pad'
import type { PadControl, PadFamily } from '@/lib/pad-art'
import type { LibraryGame } from '@/lib/library'
import { isTauri, setFullscreen } from '@/lib/window'
import { cn } from '@/lib/utils'
import { gameContext } from '@/library/context'
import { startsUpdate, updateButton, UpdateFill, UpdatePill } from '@/library/UpdateState'
import type { GameUpdate } from '@/lib/game-updates'
import { useT } from '@/i18n'
import { play } from '@/lib/sound'
import { move, type Dir } from '@/lib/pad-nav'
import { dialogCount } from '@/ui/dialog-focus'
import { BigPictureIntro } from './BigPictureIntro'
import { Screensaver } from './Screensaver'

/**
 * Big Picture: Kryoto for the couch, made for a controller.
 *
 * Full screen, the games big, every action a button: the d-pad or stick
 * moves (lib/pad-nav.ts, scoped to this as a dialog), A opens and plays,
 * B goes back (detail, then the grid, then out), the bumpers switch rows,
 * Home leaves. The buttons are named the way the pad in hand prints them, in
 * the bar along the bottom. Works with a mouse and keyboard too (Esc leaves).
 * It opens with its own short intro (BigPictureIntro.tsx) and every move,
 * open, back and launch has its sound (lib/sound.ts, Big Picture's own switch).
 */

type Tab = 'library' | 'recent' | 'hidden'

const ARROWS: Record<string, Dir | undefined> = { ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right' }

const TAB_LABEL: Record<Tab, string> = { library: 'Library', recent: 'Recently played', hidden: 'Hidden' }

export function BigPicture({
  games,
  running,
  onPlay,
  onUpdate,
  updates,
  onStop,
  onExit,
  playerName,
  playerUsername,
  onProfile,
  onContext,
}: {
  games: LibraryGame[]
  running: Set<string>
  onPlay: (g: LibraryGame) => void
  onUpdate: (g: LibraryGame) => void
  /** By game id (lib/game-updates.ts). */
  updates: ReadonlyMap<string, GameUpdate>
  onStop: (g: LibraryGame) => void
  onExit: () => void
  playerName: string
  playerUsername?: string
  onProfile?: () => void
  onContext?: (g: LibraryGame, x: number, y: number) => void
}) {
  const t = useT()
  const exit = useRef(onExit)
  exit.current = () => {
    play('bpExit', { bigPicture: true })
    onExit()
  }
  const leave = () => exit.current()
  const { pads, config } = usePadStore()
  const pad = pads[0] ?? null
  const family: PadFamily = familyOf(pad, pad ? config?.pads[pad.guid] : null)
  const [tab, setTab] = useState<Tab>('library')
  const [open, setOpenState] = useState<LibraryGame | null>(null)
  const openUpdate = (open && updates.get(open.id)) || null
  const [intro, setIntro] = useState(true)
  const introOn = useRef(true)
  introOn.current = intro
  const root = useRef<HTMLDivElement>(null)
  // Focus that this moves on its own (a new row, the detail) makes no move sound.
  const quietFocus = useRef(false)
  const setOpen = (g: LibraryGame | null) => {
    play(g ? 'bpSelect' : 'bpBack', { bigPicture: true })
    setOpenState(g)
  }
  const switchTab = (t: Tab) => {
    play('bpTab', { bigPicture: true })
    setOpenState(null)
    setTab(t)
  }
  const clock = useClock()

  // Games the player hid have a row of their own, offered only while there are any.
  const inView = useMemo(() => games.filter((g) => !g.hidden), [games])
  const secret = useMemo(() => games.filter((g) => g.hidden), [games])
  const tabs: Tab[] = secret.length ? ['library', 'recent', 'hidden'] : ['library', 'recent']
  useEffect(() => {
    if (tab === 'hidden' && !secret.length) setTab('library')
  }, [tab, secret.length])
  const recent = useMemo(() => inView.filter((g) => g.lastPlayed).sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0)), [inView])
  const shown = useMemo(() => {
    if (tab === 'recent') return recent
    return (tab === 'hidden' ? secret : inView).slice().sort(byTitle)
  }, [tab, inView, secret, recent])
  const hero = recent[0] ?? shown[0] ?? null

  // Full screen while it is open, as it was before afterwards.
  useEffect(() => {
    if (!isTauri()) return
    const win = getCurrentWindow()
    let entered = false
    void win.isFullscreen().then((fs) => {
      if (fs) return
      entered = true
      void setFullscreen(true)
    })
    return () => {
      if (entered) void setFullscreen(false)
    }
  }, [])

  // The controller starts on something: the open game's Play, else the hero.
  useLayoutEffect(() => {
    const first = root.current?.querySelector<HTMLElement>('[data-bp-first]')
    quietFocus.current = true
    first?.focus({ preventScroll: true })
    quietFocus.current = false
    document.documentElement.classList.add('kryo-pad')
  }, [open, tab])

  // The d-pad or stick moving the focus: a little tick.
  useEffect(() => {
    const el = root.current
    if (!el) return
    const moved = () => {
      if (!quietFocus.current && !introOn.current) play('bpMove', { bigPicture: true })
    }
    el.addEventListener('focusin', moved)
    return () => el.removeEventListener('focusin', moved)
  }, [])

  // B (lib/pad-nav.ts asks first), Esc, the bumpers and Home. While the intro
  // plays, these only skip it (BigPictureIntro listens for them itself).
  useEffect(() => {
    const back = (e: Event) => {
      // A dialog over Big Picture (a question Play asks) takes B itself.
      if (dialogCount()) return
      if (introOn.current) return e.preventDefault()
      if (document.activeElement?.closest('[role="menu"], [role="listbox"]')) return
      e.preventDefault()
      if (open) setOpen(null)
      else leave()
    }
    const page = (e: Event) => {
      e.preventDefault()
      if (introOn.current || dialogCount()) return
      switchTab(tabs[(tabs.indexOf(tab) + 1) % tabs.length] ?? 'library')
    }
    // Home is Big Picture's way in only (lib/pad-nav.ts): Game Bar opens on
    // the same press, and Big Picture stays put under it.
    const guide = (e: Event) => e.preventDefault()
    // View and Menu held together: the way out from anywhere in it.
    const hold = (e: Event) => {
      e.preventDefault()
      if (introOn.current || dialogCount()) return
      leave()
    }
    const key = (e: KeyboardEvent) => {
      if (introOn.current) return
      // The arrow keys move as the d-pad does; Enter presses. A menu, a dialog or a field keeps its own.
      const dir = ARROWS[e.key]
      if (dir) {
        if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || dialogCount()) return
        if (e.target instanceof Element && e.target.closest('[role="menu"], [role="listbox"], input, textarea, select')) return
        e.preventDefault()
        move(dir)
        return
      }
      if (e.key !== 'Escape') return
      if (e.target instanceof Element && e.target.closest('[role="menu"], [role="listbox"]')) return
      e.preventDefault()
      if (open) setOpen(null)
      else leave()
    }
    window.addEventListener('kryo-pad-back', back)
    window.addEventListener('kryo-pad-tab', page)
    window.addEventListener('kryo-pad-guide', guide)
    window.addEventListener('kryo-pad-leave', hold)
    window.addEventListener('keydown', key)
    return () => {
      window.removeEventListener('kryo-pad-back', back)
      window.removeEventListener('kryo-pad-tab', page)
      window.removeEventListener('kryo-pad-guide', guide)
      window.removeEventListener('kryo-pad-leave', hold)
      window.removeEventListener('keydown', key)
    }
    // setOpen, switchTab and leave only read refs and setters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, tab, tabs.length])

  const hint = (c: PadControl, what: string) => (
    <span className="flex items-center gap-2 whitespace-nowrap">
      <PadBadge family={family} control={c} label={padLabel(family, c).long} className="h-7 min-w-7 text-[11px]" />
      {what}
    </span>
  )

  return (
    <div
      ref={root}
      role="dialog"
      aria-modal="true"
      aria-label="Big Picture"
      className="kryo-bp fixed inset-0 z-[450] grid grid-rows-[auto_1fr_auto] overflow-hidden bg-background text-foreground"
    >
      {/* Top: the mark, the rows, the time. */}
      <header className="flex items-center gap-8 px-12 pb-4 pt-8">
        <CornerMark className="h-7" />
        <nav aria-label="Big Picture rows" className="flex gap-2">
          {tabs.map((t) => (
            <button
              key={t}
              type="button"
              onClick={() => {
                if (t !== tab) switchTab(t)
              }}
              aria-current={tab === t ? 'page' : undefined}
              className={cn(
                'kryo-pill h-10 px-5 text-sm font-bold uppercase tracking-wider transition-colors',
                tab === t ? 'bg-primary text-primary-foreground' : 'text-muted-foreground hover:text-foreground',
              )}
            >
              {TAB_LABEL[t]}
            </button>
          ))}
        </nav>
        <div className="grow" />
        <span className="flex items-center gap-2 text-sm text-muted-foreground">
          {pad ? <Matrix state="online" className="size-3.5 text-success" /> : null}
          {pad ? pad.name : 'No controller'}
        </span>
        <span className="text-lg font-bold tabular-nums">{clock}</span>
        {playerUsername ? <a href={`https://kryo.to/user/${encodeURIComponent(playerUsername)}`} onClick={e => { if (onProfile) { e.preventDefault(); onProfile() } }} className="kryo-pill text-sm text-muted-foreground hover:text-foreground focus-visible:outline focus-visible:outline-2 focus-visible:outline-ring"><TeamName username={playerUsername}>{playerName}</TeamName></a> : <span className="text-sm text-muted-foreground">{playerName}</span>}
      </header>

      <main className="min-h-0 overflow-auto px-12 pb-8 pt-3">
        {open ? (
          <Detail
            game={open}
            running={running.has(open.id)}
            onPlay={() => {
              play('bpLaunch', { bigPicture: true })
              onPlay(open)
            }}
            update={openUpdate}
            onUpdate={() => onUpdate(open)}
            onStop={() => {
              play('bpBack', { bigPicture: true })
              onStop(open)
            }}
            family={family}
            onContext={onContext ? (x, y) => onContext(open, x, y) : undefined}
          />
        ) : (
          <div className="grid gap-10">
            {hero && tab === 'library' ? (
              <button
                type="button"
                data-bp-first
                onClick={() => setOpen(hero)}
                {...gameContext(onContext ? (x, y) => onContext(hero, x, y) : undefined)}
                // A wide tile grows less, so it stays inside the page.
                style={{ ['--bp-grow' as string]: 1.012 }}
                className="kryo-bp-tile kryo-radius relative h-[38vh] min-h-56 overflow-hidden border border-border text-left"
              >
                <Art adult={hero.nsfw} src={hero.hero} fallback={[hero.header, hero.cover]} title={hero.title} lettered={false} className="absolute inset-0 size-full object-cover" />
                <span className="hero-side absolute inset-0" />
                <span className="absolute bottom-8 left-10 grid gap-2">
                  <span className="text-xs uppercase tracking-[0.25em] text-muted-foreground">{hero.lastPlayed ? 'Continue playing' : 'In your library'}</span>
                  <span className="text-4xl font-bold">{hero.title}</span>
                </span>
              </button>
            ) : null}
            {shown.length ? (
              <section aria-label={tab === 'library' ? 'All games' : TAB_LABEL[tab]} className="grid grid-cols-[repeat(auto-fill,minmax(180px,1fr))] gap-6">
                {shown.map((g, i) => (
                  <button
                    key={g.id}
                    type="button"
                    data-bp-first={!(hero && tab === 'library') && i === 0 ? true : undefined}
                    onClick={() => setOpen(g)}
                    {...gameContext(onContext ? (x, y) => onContext(g, x, y) : undefined)}
                    className="kryo-bp-tile kryo-radius group relative aspect-[2/3] overflow-hidden border border-border bg-card text-left"
                  >
                    <Art adult={g.nsfw} src={g.cover} fallback={[g.header, g.hero]} title={g.title} className="absolute inset-0 size-full object-cover" />
                    <span className="kryo-bp-caption absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/85 to-transparent px-3 pb-3 pt-10 text-sm font-bold text-white">
                      {g.title}
                    </span>
                    {running.has(g.id) ? (
                      <span className="kryo-pill absolute right-2 top-2 flex items-center gap-1.5 bg-success px-2.5 py-1 text-[10px] font-bold uppercase text-background">
                        <Matrix state="busy" className="size-2.5" />
                        Running
                      </span>
                    ) : (
                      <UpdatePill update={updates.get(g.id)} className="absolute right-2 top-2 px-2.5 py-1 text-[10px]" />
                    )}
                  </button>
                ))}
              </section>
            ) : (
              <p className="py-20 text-center text-lg text-muted-foreground">
                {tab === 'recent' ? 'Nothing played yet.' : 'No games yet. Get some from the Store, then come back here.'}
              </p>
            )}
          </div>
        )}
      </main>

      {/* What each button does here, named the way this pad prints it. Narrow (a small
          window, or a large text size) it drops the shoulder buttons: the tabs above show them. */}
      <footer className="flex items-center gap-8 border-t border-border bg-card/60 px-12 py-4 text-sm text-muted-foreground">
        {hint(confirmOf(family), open ? (running.has(open.id) ? t('game.menu.stop') : openUpdate && startsUpdate(openUpdate) ? updateButton(t, openUpdate) : t('game.menu.play')) : t('shots.cloud.open'))}
        {hint(backOf(family), open ? 'Back' : 'Leave Big Picture')}
        {open ? null : (
          <span className="hidden items-center gap-2 whitespace-nowrap lg:flex">
            <PadBadge family={family} control="leftshoulder" label={padLabel(family, 'leftshoulder').long} className="h-7 min-w-7 text-[11px]" />
            <PadBadge family={family} control="rightshoulder" label={padLabel(family, 'rightshoulder').long} className="h-7 min-w-7 text-[11px]" />
            Library or Recently played
          </span>
        )}
        <span className="grow" />
        <button type="button" onClick={leave} className="flex items-center gap-2 whitespace-nowrap hover:text-foreground">
          <PadBadge family={family} control="back" label={padLabel(family, 'back').long} className="h-7 min-w-7 text-[11px]" />
          <PadBadge family={family} control="start" label={padLabel(family, 'start').long} className="h-7 min-w-7 text-[11px]" />
          Hold to leave
        </button>
      </footer>
      {intro ? <BigPictureIntro onDone={() => setIntro(false)} /> : <Screensaver games={games} running={running.size > 0} />}
    </div>
  )
}

function Detail({ game, running, onPlay, update, onUpdate, onStop, family, onContext }: { game: LibraryGame; running: boolean; onPlay: () => void; update: GameUpdate | null; onUpdate: () => void; onStop: () => void; family: PadFamily; onContext?: (x: number, y: number) => void }) {
  const t = useT()
  // Update stands where Play is; on its way it only tells, and Play is beside it.
  const waits = !running && !!update && startsUpdate(update)
  const under = !running && !!update && !waits
  const hours = Math.floor(game.playtimeSeconds / 3600)
  const minutes = Math.floor((game.playtimeSeconds % 3600) / 60)
  return (
    <div {...gameContext(onContext)} className="kryo-in relative grid min-h-full content-end overflow-hidden">
      <Art adult={game.nsfw} src={game.hero} fallback={[game.header, game.cover]} title={game.title} className="kryo-radius absolute inset-0 size-full object-cover opacity-70" />
      <span className="hero-fade absolute inset-0" />
      <div className="relative grid gap-5 p-10">
        <h1 className="text-5xl font-bold">{game.title}</h1>
        <p className="text-sm text-muted-foreground">
          {game.playtimeSeconds ? `${hours ? `${hours} h ` : ''}${minutes} min played` : 'Not played yet'}
          {game.developer ? ` · ${game.developer}` : ''}
        </p>
        {game.short ? <p className="max-w-2xl text-sm leading-relaxed text-muted-foreground">{game.short}</p> : null}
        <div className="flex gap-3">
          <button
            type="button"
            data-bp-first
            onClick={running ? onStop : waits ? onUpdate : onPlay}
            className={cn(
              'kryo-bp-tile kryo-pill flex h-14 items-center gap-3 px-10 text-base font-bold uppercase tracking-wider',
              running ? 'bg-secondary text-foreground' : 'bg-primary text-primary-foreground',
            )}
          >
            <PadBadge family={family} control={confirmOf(family)} label={padLabel(family, confirmOf(family)).long} className="h-7 min-w-7" />
            {running ? (
              <>
                <Square className="size-6" /> Stop
              </>
            ) : waits ? (
              <>
                <Download className="size-6" /> {updateButton(t, update)}
              </>
            ) : (
              <>
                <Play className="size-6" /> {under ? t('updates.playWithout') : t('game.menu.play')}
              </>
            )}
          </button>
          {waits ? (
            <button type="button" onClick={onPlay} className="kryo-bp-tile kryo-pill flex h-14 items-center gap-3 bg-secondary px-8 text-base font-bold uppercase tracking-wider text-foreground">
              <Play className="size-6" /> {t('updates.playWithout')}
            </button>
          ) : under ? (
            <span role="status" className="kryo-pill relative flex h-14 items-center gap-3 overflow-hidden border border-border px-8 text-base font-bold uppercase tracking-wider tabular-nums text-muted-foreground">
              <UpdateFill update={update} onDark />
              <Download className="size-6" /> {updateButton(t, update)}
            </span>
          ) : null}
        </div>
      </div>
    </div>
  )
}

function useClock() {
  const now = () => new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  const [t, setT] = useState(now)
  useEffect(() => {
    const i = window.setInterval(() => setT(now()), 10_000)
    return () => window.clearInterval(i)
  }, [])
  return t
}
