import { useEffect, useRef, useState, useSyncExternalStore, type FormEvent, type ReactNode } from 'react'
import {
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  BookOpen,
  ExternalLink,
  ImagePlay,
  MessageCircle,
  MessagesSquare,
  Monitor,
  Pin,
  PinOff,
  Radio,
  RotateCw,
  Shrink,
  Users,
  Wrench,
  X,
} from '@/ui/pixel-icons'
import { Busy, Button, Caption, IconButton, Label, inputCls } from '@/ui'
import { EmptyState } from '@/ui/EmptyState'
import { CHAT } from '@/ui/ascii/scenes'
import { noteSite } from '@/lib/popup'
import { isTauri, on } from '@/lib/bridge'
import { callState, subscribe } from '@/lib/calls'
import { useI18n } from '@/i18n'
import { MiniPlayerStrip } from '@/shell/OverlaySites'
import {
  FLUXER_ID,
  MAX_PINNED,
  SUGGESTED,
  isFluxer,
  isKryotoChat,
  isMedia,
  linkedFluxer,
  monogram,
  moveSite,
  pinSite,
  playerSource,
  renameSite,
  siteAction,
  siteAddress,
  siteById,
  siteMount,
  siteName,
  siteNavigate,
  siteOpenOutside,
  sitePopOut,
  siteShow,
  unpinSite,
  useSiteState,
  useSites,
  type PinnedSite,
  type SiteAsk,
} from '@/lib/sites'

/**
 * A pinned site inside Kryoto: its own bar (back, forward, reload, the
 * address it is really on, the mini player, the browser) over the native view
 * sites.rs places in the slot. The view is someone else's page in a profile of
 * its own; nothing of Kryoto's reaches it.
 */

/** A site's mark: a pixel icon for the ones Kryoto knows, else its first letter. */
export function SiteIcon({ site, className = 'size-3.5' }: { site: { title: string; url: string }; className?: string }) {
  const url = site.url
  const host = (() => {
    try {
      return new URL(url).hostname.replace(/^www\./, '')
    } catch {
      return ''
    }
  })()
  if (isFluxer(url)) return <MessagesSquare className={className} aria-hidden />
  if (isKryotoChat(url)) return <MessageCircle className={className} aria-hidden />
  if (/(^|\.)youtube\.com$|^youtu\.be$/.test(host)) return <ImagePlay className={className} aria-hidden />
  if (/(^|\.)twitch\.tv$/.test(host)) return <Radio className={className} aria-hidden />
  if (host === 'pcgamingwiki.com') return <Wrench className={className} aria-hidden />
  if (host === 'protondb.com') return <Monitor className={className} aria-hidden />
  if (/(^|\.)reddit\.com$/.test(host)) return <Users className={className} aria-hidden />
  if (/(^|\.)wikipedia\.org$|(^|\.)fandom\.com$/.test(host)) return <BookOpen className={className} aria-hidden />
  return (
    <span aria-hidden className="grid size-4 place-items-center text-[10px] font-bold leading-none">
      {monogram(site)}
    </span>
  )
}

/**
 * The slot the native view is placed in. While the page loads (or when a
 * dialog hides it) the shell's own placeholder shows through.
 */
function SiteSlot({ id, url, active }: { id: string; url: string; active: boolean }) {
  const { t } = useI18n()
  const slot = useRef<HTMLDivElement | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    const el = slot.current
    if (!el || !isTauri() || !active) return
    let raf: number | null = null
    let last = ''
    const place = (force = false) => {
      const r = el.getBoundingClientRect()
      if (r.width < 2 || r.height < 2) return
      const key = `${r.left}|${r.top}|${r.width}|${r.height}|${window.devicePixelRatio || 1}|${window.innerWidth}`
      if (!force && key === last) return
      last = key
      const box = { x: r.left, y: r.top, width: r.width, height: r.height }
      noteSite(box, true)
      siteMount(id, url, box)
        .then(() => setError(null))
        .catch((e: unknown) => setError(String(e)))
    }
    const schedule = () => {
      if (raf !== null) return
      raf = requestAnimationFrame(() => {
        raf = null
        place()
      })
    }
    place(true)
    const ro = new ResizeObserver(schedule)
    ro.observe(el)
    window.addEventListener('resize', schedule)
    return () => {
      if (raf !== null) cancelAnimationFrame(raf)
      ro.disconnect()
      window.removeEventListener('resize', schedule)
      noteSite(null, false)
      void siteShow(null)
    }
    // A new address is the page's own navigation, not a new view.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, active])
  return (
    <div ref={slot} className="relative min-h-0 grow bg-background">
      <div className="absolute inset-0 grid place-content-center justify-items-center gap-3 p-6 text-center text-xs text-muted-foreground">
        {error ? (
          <>
            <p className="max-w-sm">{t('shell.sites.couldNotOpen', { error })}</p>
            <Button size="sm" onClick={() => void siteOpenOutside(url)}>
              <ExternalLink className="size-3" aria-hidden />
              {t('shell.sites.openInBrowser')}
            </Button>
          </>
        ) : !isTauri() ? (
          <p className="max-w-sm">{t('shell.sites.appOnly')}</p>
        ) : (
          <Busy label={t('shell.sites.loading', { site: siteName(url) })} />
        )}
      </div>
    </div>
  )
}

const subscribeCalls = (changed: () => void) => subscribe(() => changed())

/** One pinned site, open: its bar and its page. `active` false keeps it hidden (a dialog is open). */
export function SitePage({ id, active, top }: { id: string; active: boolean; top?: ReactNode }) {
  const { t } = useI18n()
  const site = siteById(id)
  const state = useSiteState(id)
  const [typed, setTyped] = useState<string | null>(null)
  const [playable, setPlayable] = useState(false)
  // What the page wanted and Kryoto does not do inside: a download, a window
  // on another site. Said here, over the page: a notice would be under it.
  const [ask, setAsk] = useState<SiteAsk | null>(null)
  useEffect(() => {
    let stop: (() => void) | undefined
    let gone = false
    setAsk(null)
    void on<SiteAsk>('site-ask', (a) => a.id === id && setAsk(a)).then((fn) => (gone ? fn() : (stop = fn)))
    return () => {
      gone = true
      stop?.()
    }
  }, [id])
  const inCall = useSyncExternalStore(subscribeCalls, () => callState().phase !== 'idle')
  const here = state?.url || site?.url || ''
  useEffect(() => {
    let alive = true
    if (!isMedia(here)) return setPlayable(false)
    void playerSource(here).then((s) => alive && setPlayable(!!s))
    return () => {
      alive = false
    }
  }, [here])
  if (!site) return null
  const go = (e: FormEvent) => {
    e.preventDefault()
    const url = typed === null ? null : siteAddress(typed)
    if (url) void siteNavigate(id, url).catch(() => {})
    setTyped(null)
  }
  return (
    <div className="flex min-h-0 grow flex-col">
      {top}
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-border bg-card px-2">
        <IconButton label={t('shell.sites.back')} disabled={!state?.canBack} onClick={() => void siteAction(id, 'back')}>
          <ArrowLeft className="size-3.5" aria-hidden />
        </IconButton>
        <IconButton label={t('shell.sites.forward')} disabled={!state?.canForward} onClick={() => void siteAction(id, 'forward')}>
          <ArrowRight className="size-3.5" aria-hidden />
        </IconButton>
        <IconButton label={state?.loading ? t('shell.sites.stop') : t('shell.sites.reload')} onClick={() => void siteAction(id, state?.loading ? 'stop' : 'reload')}>
          {state?.loading ? <X className="size-3.5" aria-hidden /> : <RotateCw className="size-3.5" aria-hidden />}
        </IconButton>
        <form onSubmit={go} className="min-w-0 grow">
          <input
            className={`${inputCls} h-7`}
            aria-label={t('shell.sites.address')}
            spellCheck={false}
            value={typed ?? here}
            onChange={(e) => setTyped(e.target.value)}
            onFocus={(e) => e.currentTarget.select()}
            onBlur={() => setTyped(null)}
          />
        </form>
        {playable ? (
          <Button size="sm" onClick={() => sitePopOut(id)} title={t('shell.sites.miniPlayerHint')}>
            <Shrink className="size-3" aria-hidden />
            {t('shell.sites.miniPlayer')}
          </Button>
        ) : null}
        <IconButton label={t('shell.sites.openInBrowser')} onClick={() => void siteOpenOutside(here).catch(() => {})}>
          <ExternalLink className="size-3.5" aria-hidden />
        </IconButton>
      </div>
      {ask ? (
        <div role="status" className="flex min-h-9 shrink-0 items-center gap-2 border-b border-border bg-background px-3 py-1.5 text-[11px] text-foreground">
          <span className="min-w-0 grow truncate" title={ask.url}>
            {ask.kind === 'download' ? t('shell.sites.askDownload') : t('shell.sites.askWindow')}: <span className="text-muted-foreground">{ask.url}</span>
          </span>
          <Button size="sm" onClick={() => { setAsk(null); return siteOpenOutside(ask.url) }}>
            <ExternalLink className="size-3" aria-hidden />
            {t('shell.sites.openInBrowser')}
          </Button>
          <IconButton label={t('shell.sites.dismiss')} onClick={() => setAsk(null)}>
            <X className="size-3" aria-hidden />
          </IconButton>
        </div>
      ) : null}
      {/* A Kryoto call's card is in the corner: the page, a native view over everything, makes room for it. */}
      <div className={`flex min-h-0 grow flex-col ${inCall ? 'max-md:pb-64 md:pr-88' : ''}`}>
        <SiteSlot id={id} url={site.url} active={active} />
      </div>
    </div>
  )
}

/** Sites worth pinning that are not pinned yet: one press pins it and opens it. */
export function SuggestedSites({ onOpen }: { onOpen: (id: string) => void }) {
  const { t } = useI18n()
  const { pinned } = useSites()
  const bare = (url: string) => url.replace(/\/$/, '')
  const have = new Set(pinned.map((s) => bare(s.url)))
  const suggestions = SUGGESTED.filter((s) => !have.has(bare(s.url)))
  if (!suggestions.length || pinned.length >= MAX_PINNED) return null
  const open = async (s: (typeof SUGGESTED)[number]) => {
    const file = await pinSite(s.url, s.title)
    const made = file.pinned.find((p) => bare(p.url) === bare(s.url))
    if (made) onOpen(made.id)
  }
  return (
    <div className="grid gap-2">
      <Caption>{t('shell.sites.suggested')}</Caption>
      <div className="flex flex-wrap gap-2">
        {suggestions.map((s) => (
          <Button key={s.url} size="sm" onClick={() => open(s)}>
            <SiteIcon site={s} className="size-3" />
            {s.title}
          </Button>
        ))}
      </div>
    </div>
  )
}

/** The list: open, add, rename, reorder, take off; the suggestions on first use. */
export function SitesList({ onOpen }: { onOpen: (id: string) => void }) {
  const { t } = useI18n()
  const sites = useSites()
  const [address, setAddress] = useState('')
  const [name, setName] = useState('')
  const [bad, setBad] = useState(false)
  const [editing, setEditing] = useState<string | null>(null)
  const full = sites.pinned.length >= MAX_PINNED
  const add = async (e: FormEvent) => {
    e.preventDefault()
    const url = siteAddress(address)
    if (!url) return setBad(true)
    await pinSite(url, name)
    setAddress('')
    setName('')
    setBad(false)
  }
  return (
    <div className="flex min-h-0 grow flex-col overflow-y-auto">
      <MiniPlayerStrip />
      <div className="mx-auto grid w-full max-w-2xl gap-6 p-6">
        <div className="grid gap-1.5">
          <Label>{t('shell.sites.title')}</Label>
          <p className="text-xs leading-relaxed text-muted-foreground">{t('shell.sites.intro')}</p>
        </div>

        {sites.pinned.length ? (
          <ul className="grid gap-1.5" aria-label={t('shell.sites.title')}>
            {sites.pinned.map((s, i) => (
              <li key={s.id} className="kryo-radius flex items-center gap-2 border border-border bg-card px-3 py-2">
                <SiteIcon site={s} />
                {editing === s.id ? (
                  <form
                    className="min-w-0 grow"
                    onSubmit={(e) => {
                      e.preventDefault()
                      const v = new FormData(e.currentTarget).get('title')
                      void renameSite(s.id, typeof v === 'string' ? v : '')
                      setEditing(null)
                    }}
                  >
                    <input name="title" autoFocus defaultValue={s.title} maxLength={60} className={`${inputCls} h-7`} aria-label={t('shell.sites.name')} onBlur={() => setEditing(null)} />
                  </form>
                ) : (
                  <button type="button" className="kryo-square grid min-w-0 grow text-left" onClick={() => onOpen(s.id)}>
                    <span className="truncate text-sm font-bold text-foreground">{s.title}</span>
                    <span className="truncate text-[11px] text-muted-foreground">{siteName(s.url)}</span>
                  </button>
                )}
                <Button size="sm" variant="ghost" onClick={() => setEditing(s.id)}>
                  {t('shell.sites.rename')}
                </Button>
                <IconButton label={t('shell.sites.moveUp')} disabled={i === 0} onClick={() => void moveSite(s.id, -1)}>
                  <ArrowUp className="size-3" aria-hidden />
                </IconButton>
                <IconButton label={t('shell.sites.moveDown')} disabled={i === sites.pinned.length - 1} onClick={() => void moveSite(s.id, 1)}>
                  <ArrowDown className="size-3" aria-hidden />
                </IconButton>
                <IconButton label={t('shell.sites.unpin', { site: s.title })} onClick={() => void unpinSite(s.id)}>
                  <PinOff className="size-3" aria-hidden />
                </IconButton>
              </li>
            ))}
          </ul>
        ) : (
          <EmptyState art={CHAT} title={t('shell.sites.emptyTitle')} body={t('shell.sites.emptyBody')} />
        )}

        <form onSubmit={(e) => void add(e)} className="grid gap-2">
          <Caption>{t('shell.sites.add')}</Caption>
          <div className="flex flex-wrap gap-2">
            <input
              className={`${inputCls} min-w-56 grow`}
              placeholder={t('shell.sites.addressPlaceholder')}
              aria-label={t('shell.sites.address')}
              aria-invalid={bad || undefined}
              value={address}
              spellCheck={false}
              onChange={(e) => {
                setAddress(e.target.value)
                setBad(false)
              }}
            />
            <input className={`${inputCls} w-44`} placeholder={t('shell.sites.namePlaceholder')} aria-label={t('shell.sites.name')} maxLength={60} value={name} onChange={(e) => setName(e.target.value)} />
            <Button type="submit" variant="primary" disabled={full || !address.trim()}>
              <Pin className="size-3" aria-hidden />
              {t('shell.sites.pin')}
            </Button>
          </div>
          {bad ? <p className="text-xs text-destructive">{t('shell.sites.badAddress')}</p> : null}
          {full ? <p className="text-xs text-muted-foreground">{t('shell.sites.full', { count: MAX_PINNED })}</p> : null}
        </form>

        <SuggestedSites onOpen={onOpen} />
      </div>
    </div>
  )
}

/**
 * Fluxer as the chat (Settings, Chat provider): Fluxer's own web app in the
 * pinned-site view, with a line over it saying which Fluxer account the
 * Kryoto account is linked to, or offering the link. Kryoto never sees the
 * Fluxer sign-in: it is Fluxer's own page.
 */
export function FluxerChat({ active, signedIn, onLink, onKryotoChat }: { active: boolean; signedIn: boolean; onLink: () => void; onKryotoChat: (() => void) | null }) {
  const { t } = useI18n()
  const [linked, setLinked] = useState<{ name: string } | null | undefined>(undefined)
  const state = useSiteState(FLUXER_ID)
  useEffect(() => {
    if (!signedIn) return setLinked(undefined)
    let alive = true
    void linkedFluxer().then((l) => alive && setLinked(l))
    return () => {
      alive = false
    }
  }, [signedIn])
  // Fluxer's sign-in page is the only one with "login" in its address; once
  // past it, the line has nothing more to say.
  const atSignIn = !state || /\/(login|register)\b/.test(state.url)
  const line = !atSignIn ? null : linked ? (
    <span>{t('shell.sites.fluxerSignInAs', { name: linked.name })}</span>
  ) : signedIn && linked === null ? (
    <>
      <span>{t('shell.sites.fluxerNotLinked')}</span>
      <Button size="sm" onClick={onLink}>
        {t('shell.sites.fluxerLink')}
      </Button>
    </>
  ) : null
  const top =
    line || onKryotoChat ? (
      <div className="flex min-h-9 shrink-0 flex-wrap items-center gap-x-3 gap-y-1 border-b border-border bg-background px-3 py-1.5 text-[11px] text-muted-foreground">
        <MessagesSquare className="size-3 shrink-0" aria-hidden />
        {line}
        {onKryotoChat ? (
          <Button size="sm" variant="ghost" className="ml-auto" onClick={onKryotoChat}>
            {t('shell.sites.kryotoChat')}
          </Button>
        ) : null}
      </div>
    ) : null
  return <SitePage id={FLUXER_ID} active={active} top={top} />
}

/** A pinned site's quick button: its mark, its name as the label, a dot for unread. */
export function SiteButton({ site, active, onOpen, className }: { site: PinnedSite; active: boolean; onOpen: () => void; className: string }) {
  const state = useSiteState(site.id)
  const badge = state?.badge
  return (
    <button
      type="button"
      className={`${className} relative ${active ? 'bg-secondary text-foreground' : ''}`}
      aria-current={active ? 'page' : undefined}
      aria-label={site.title}
      title={site.title}
      onClick={onOpen}
    >
      <SiteIcon site={site} className="size-3" />
      {badge !== null && badge !== undefined ? (
        <span aria-hidden className="kryo-pill absolute -right-0.5 -top-0.5 min-w-3.5 bg-primary px-1 text-[9px] font-bold leading-3.5 text-primary-foreground">
          {badge > 0 ? (badge > 99 ? '99+' : badge) : ''}
        </span>
      ) : null}
    </button>
  )
}

