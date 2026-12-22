import { useEffect, useRef, useState } from 'react'
import { ArrowUpRight, BookOpen, Lock, LockOpen, Plus, RotateCw, ShieldBan, X, Library } from '@/ui/pixel-icons'
import { AsciiBar, Button, Matrix, Modal } from '@/ui'
import { SceneMotion } from '@/ui/ascii/SceneMotion'
import { ADSWEEP } from '@/ui/ascii/motion'
import { settingsApi, useSettings } from '@/lib/settings'
import { logWarn } from '@/lib/log'
import { isTauri, mountStore, openExternal, setMainPlacer, STORE_HOME } from '@/lib/window'
import type { ServiceHealth } from '@/lib/health'
import { BLOCKED_HELP_URL, blockedTitle, blockedWhy, WAYS_AROUND } from '@/shell/NetworkBlocked'
import { resolveUserInputToUrl } from '@/lib/browser'
import { cn } from '@/lib/utils'
import type { BrowserPageState } from '@/hooks/useBrowserPage'
import { useI18n } from '@/i18n'

/**
 * The slot the Store's native web view is laid over.
 *
 * The web view is created once, on first mount, and moved to wherever this
 * slot is whenever the window changes size. Showing and hiding it is the
 * shell's call, since the shell knows when a menu or dialog needs the space.
 * What is drawn here is only ever seen when the view is not: while it first
 * loads, and when a page fails.
 */
export function WebSlot({
  page,
  onRetry,
  offline = false,
  outage = null,
  onLibrary,
}: {
  page: BrowserPageState
  onRetry: () => void
  /** No connection: the Store says so, once, and points at what still works. */
  offline?: boolean
  /** Kryoto is out and its status page cannot stand in: this slot says so instead. */
  outage?: ServiceHealth | null
  onLibrary?: () => void
}) {
  const { t } = useI18n()
  const slot = useRef<HTMLDivElement | null>(null)
  const [mountError, setMountError] = useState<string | null>(null)

  useEffect(() => {
    const el = slot.current
    if (!el || !isTauri()) return
    let raf: number | null = null
    let lastKey = ''
    const place = (force = false) => {
      const r = el.getBoundingClientRect()
      if (r.width < 2 || r.height < 2) return
      const key = `${r.left}|${r.top}|${r.width}|${r.height}|${window.devicePixelRatio || 1}|${window.innerWidth}`
      if (!force && key === lastKey) return
      lastKey = key
      mountStore(page.url || STORE_HOME, { x: r.left, y: r.top, width: r.width, height: r.height }, true)
        .then(() => setMountError(null))
        .catch((e: unknown) => setMountError(String(e)))
    }
    // Coalesce ResizeObserver + window.resize into at most one IPC per animation frame.
    const schedule = () => {
      if (raf !== null) return
      raf = requestAnimationFrame(() => {
        raf = null
        place(false)
      })
    }
    place(true)
    setMainPlacer(() => place(true))
    const ro = new ResizeObserver(schedule)
    ro.observe(el)
    window.addEventListener('resize', schedule)
    // A new display scale (another monitor, a changed Windows setting) can
    // leave the slot's CSS size unchanged; the view still has to be re-placed.
    let dpr: MediaQueryList | null = null
    const watchScale = () => {
      dpr?.removeEventListener('change', onScale)
      dpr = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`)
      dpr.addEventListener('change', onScale)
    }
    const onScale = () => {
      place(true)
      watchScale()
    }
    watchScale()
    return () => {
      if (raf !== null) cancelAnimationFrame(raf)
      ro.disconnect()
      setMainPlacer(null)
      window.removeEventListener('resize', schedule)
      dpr?.removeEventListener('change', onScale)
    }
    // Placed once per mount; later addresses come from navigation.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const problem = mountError ?? page.error?.message ?? null
  // Once kryo.to has shown a page, this slot is only ever seen behind a
  // dialog - where a loading bar would read as "the Store is stuck".
  const [shown, setShown] = useState(false)
  useEffect(() => {
    if (!page.loading) setShown(true)
  }, [page.loading])
  return (
    <div ref={slot} className="absolute inset-0 grid place-content-center justify-items-center gap-4 bg-background text-center">
      {offline ? (
        <>
          <Matrix state="connect" className="size-6 text-muted-foreground" />
          <p className="text-xs uppercase tracking-[0.25em] text-primary">{t('shell.webView.couldNotLoad')}</p>
          <p className="max-w-sm text-xs leading-relaxed text-muted-foreground">{t('shell.webView.offline')}</p>
          {onLibrary ? (
            <Button variant="primary" onClick={onLibrary}>
              {t('shell.webView.goToLibrary')}
            </Button>
          ) : null}
        </>
      ) : outage ? (
        <>
          <Matrix state="connect" className="size-6 text-muted-foreground" />
          <p className="text-xs uppercase tracking-[0.25em] text-primary">
            {outage.blocked ? blockedTitle(outage, t) : outage.state === 'down' ? t('shell.webView.down') : t('shell.webView.notAnswering')}
          </p>
          {outage.blocked ? (
            <div className="grid max-w-sm gap-2 text-left text-xs leading-relaxed text-muted-foreground">
              <p>{blockedWhy(outage, t)}</p>
              <ul className="grid list-disc gap-0.5 pl-5">
                {WAYS_AROUND.map((w) => (
                  <li key={w}>{t(w)}</li>
                ))}
              </ul>
              <p>{t('shell.webView.blockedStillWorks')}</p>
            </div>
          ) : (
            <p className="max-w-sm text-xs leading-relaxed text-muted-foreground">{t('shell.webView.outageStillWorks')}</p>
          )}
          <div className="flex flex-wrap justify-center gap-2">
            {onLibrary ? (
              <Button variant="primary" onClick={onLibrary}>
                {t('shell.webView.goToLibrary')}
              </Button>
            ) : null}
            {outage.statusUp ? <Button onClick={() => openExternal(outage.statusUrl)}>{t('shell.webView.statusPage')}</Button> : null}
            {outage.blocked ? <HelpButton /> : null}
          </div>
        </>
      ) : page.error?.kind === 'blocked' ? (
        <>
          <Matrix state="connect" className="size-6 text-muted-foreground" />
          <p className="text-xs uppercase tracking-[0.25em] text-primary">{t('shell.webView.didNotLoad')}</p>
          <div className="grid max-w-sm gap-2 text-left text-xs leading-relaxed text-muted-foreground">
            <p>{t('shell.webView.answeredInPlace')}</p>
            <ul className="grid list-disc gap-0.5 pl-5">
              {WAYS_AROUND.map((w) => (
                <li key={w}>{t(w)}</li>
              ))}
            </ul>
            <p>{t('shell.webView.filteredStillWorks')}</p>
          </div>
          <div className="flex flex-wrap justify-center gap-2">
            {onLibrary ? (
              <Button variant="primary" onClick={onLibrary}>
                {t('shell.webView.goToLibrary')}
              </Button>
            ) : null}
            <Button onClick={onRetry}>
              <RotateCw className="size-3" />
              {t('shell.webView.tryAgain')}
            </Button>
            <HelpButton />
          </div>
        </>
      ) : problem ? (
        <>
          <p className="text-xs uppercase tracking-[0.25em] text-primary">{t('shell.webView.didNotOpen')}</p>
          <p className="max-w-md text-xs text-muted-foreground">{problem}</p>
          <Button variant="primary" onClick={onRetry}>
            {t('shell.webView.tryAgain')}
          </Button>
        </>
      ) : page.wait === 'slow' ? (
        // Sent to a page that has not come in a long while (lib/store-wait.ts):
        // said in words, with a way on, instead of the page before left up.
        <>
          <Matrix state="connect" className="size-6 text-muted-foreground" />
          <p role="status" className="text-xs uppercase tracking-[0.25em] text-primary">
            {t('shell.webView.notAnswering')}
          </p>
          <p className="max-w-sm text-xs leading-relaxed text-muted-foreground">{t('shell.webView.outageStillWorks')}</p>
          <div className="flex flex-wrap justify-center gap-2">
            <Button variant="primary" onClick={onRetry}>
              <RotateCw className="size-3" />
              {t('shell.webView.tryAgain')}
            </Button>
            {onLibrary ? <Button onClick={onLibrary}>{t('shell.webView.goToLibrary')}</Button> : null}
          </div>
        </>
      ) : page.retrying ? (
        <>
          <Matrix state="busy" className="size-6 text-muted-foreground" />
          <p role="status" className="text-[10px] uppercase tracking-[0.25em] text-muted-foreground">
            {t('shell.webView.tryingAgain')}
          </p>
        </>
      ) : page.wait ? (
        <>
          <AsciiBar fraction={null} cells={24} />
          <p role="status" className="text-[10px] uppercase tracking-[0.25em] text-muted-foreground">
            {t('shell.webView.opening')}
          </p>
        </>
      ) : shown ? null : isTauri() ? (
        <>
          <AsciiBar fraction={null} cells={24} />
          <p className="text-[10px] uppercase tracking-[0.25em] text-muted-foreground">{t('shell.webView.opening')}</p>
        </>
      ) : (
        <>
          <p className="text-xs uppercase tracking-[0.25em] text-primary">{t('shell.webView.opensInApp')}</p>
          <p className="max-w-md text-xs text-muted-foreground">{t('shell.webView.browserPreview')}</p>
        </>
      )}
    </div>
  )
}

/** kryo.to's page on getting past a block, in the browser (which may get through where this app does not); the steps that matter are on the screen already. */
export function HelpButton() {
  const { t } = useI18n()
  return (
    <Button onClick={() => void openExternal(BLOCKED_HELP_URL).catch(() => {})}>
      {t('shell.webView.moreOnKryoto')} <ArrowUpRight className="size-3" aria-hidden />
    </Button>
  )
}

/**
 * A thin line along the pill's foot while a page loads. The web view only
 * says "started" and "finished", so it eases towards 90% and then completes;
 * it animates here, so a load redraws this line and not the whole client.
 */
function LoadLine({ loading }: { loading: boolean }) {
  const [progress, setProgress] = useState<number | null>(null)
  useEffect(() => {
    if (!loading) {
      setProgress((p) => (p === null ? null : 100))
      const t = window.setTimeout(() => setProgress(null), 250)
      return () => window.clearTimeout(t)
    }
    setProgress(8)
    const t = window.setInterval(() => setProgress((p) => Math.min(90, (p ?? 8) + Math.max(0.5, (90 - (p ?? 8)) * 0.08))), 120)
    return () => window.clearInterval(t)
  }, [loading])
  if (progress === null) return null
  return (
    <span
      className="absolute inset-x-0 bottom-0 h-px origin-left bg-foreground transition-[transform,opacity] duration-200"
      style={{ transform: `scaleX(${progress / 100})`, opacity: progress >= 100 ? 0 : 1 }}
    />
  )
}

/**
 * The Store's address, as a pill in the nav row: secure or not, the address
 * (editable - a search falls back to a search engine), reload or stop, a thin
 * load line, the ad blocker's switch, and "Add to Library" on a kryo.to game
 * page.
 */
export function UrlPill({
  page,
  actions,
  onLibrary,
  inLibrary,
  onAdblock,
  compact = false,
  narrow = false,
}: {
  page: BrowserPageState
  actions: { navigate: (url: string) => void; reload: () => void; stop: () => void }
  onLibrary: (() => void) | null
  inLibrary: boolean
  /** Opens `AdblockDialog`. */
  onAdblock: () => void
  /** The row has folded all it can: Add to library is its icon alone. */
  compact?: boolean
  /** Short of room: the address may be narrower than it likes. */
  narrow?: boolean
}) {
  const { t } = useI18n()
  const [draft, setDraft] = useState<string | null>(null)
  const blocking = useSettings()?.blockAds ?? true
  const secure = page.url.startsWith('https://')
  const shown = draft ?? page.url.replace(/^https:\/\//, '')
  return (
    <>
      <div
        className={cn(
          'kryo-pill relative flex h-9 grow items-center gap-2 overflow-hidden border bg-card pl-3 pr-1 transition-colors focus-within:border-foreground/60',
          narrow ? 'min-w-40' : 'min-w-56',
          draft !== null ? 'border-foreground/60' : 'border-border',
        )}
      >
        {secure ? <Lock className="size-3 shrink-0 text-muted-foreground" /> : <LockOpen className="size-3 shrink-0 text-warning" />}
        <input
          aria-label={t('shell.webView.address')}
          spellCheck={false}
          value={shown}
          onFocus={(e) => {
            setDraft(page.url)
            requestAnimationFrame(() => e.target.select())
          }}
          onBlur={() => setDraft(null)}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && draft) {
              actions.navigate(resolveUserInputToUrl(draft))
              ;(e.target as HTMLInputElement).blur()
            } else if (e.key === 'Escape') (e.target as HTMLInputElement).blur()
          }}
          className="kryo-square min-w-0 grow truncate bg-transparent text-[11px] tracking-wide text-muted-foreground outline-none focus:text-foreground"
        />
        <button
          type="button"
          aria-label={blocking ? t('shell.webView.adblockOn') : t('shell.webView.adblockOff')}
          title={blocking ? t('shell.webView.adblockOn') : t('shell.webView.adblockOff')}
          onClick={onAdblock}
          className={`kryo-pill grid size-7 shrink-0 place-items-center transition-colors hover:bg-secondary hover:text-foreground ${blocking ? 'text-primary' : 'text-muted-foreground'}`}
        >
          <ShieldBan className="size-3.5" />
        </button>
        <button
          type="button"
          aria-label={page.loading ? t('shell.webView.stop') : t('shell.webView.reload')}
          onClick={page.loading ? actions.stop : actions.reload}
          className="kryo-pill grid size-7 shrink-0 place-items-center text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
        >
          {page.loading ? <X className="size-3.5" /> : <RotateCw className="size-3.5" />}
        </button>
        <LoadLine loading={page.loading} />
      </div>
      {onLibrary ? (
        <Button variant={inLibrary ? 'outline' : 'primary'} className="shrink-0" onClick={onLibrary} title={compact ? (inLibrary ? t('shell.webView.inLibrary') : t('shell.webView.addToLibrary')) : undefined}>
          {inLibrary ? <Library className="size-3.5" /> : <Plus className="size-3.5" />}
          {compact ? null : inLibrary ? t('shell.webView.inLibrary') : t('shell.webView.addToLibrary')}
        </Button>
      ) : null}
    </>
  )
}

/**
 * The built-in ad blocker, from its shield in the address pill: what it is, and
 * the switch (Settings, General has the same one). It filters requests natively
 * (src-tauri adblock.rs); kryo.to is never filtered, and its own ads open in the
 * player's browser.
 */
export function AdblockDialog({ onClose, onLearnMore }: { onClose: () => void; onLearnMore: () => void }) {
  const { t } = useI18n()
  const on = useSettings()?.blockAds ?? true
  const [saving, setSaving] = useState(false)
  const flip = () => {
    setSaving(true)
    void settingsApi
      .get()
      .then((latest) => settingsApi.save({ ...latest, blockAds: !latest.blockAds }))
      .catch((e: unknown) => logWarn('adblock', `could not switch the ad blocker: ${String(e)}`))
      .finally(() => setSaving(false))
  }
  return (
    <Modal
      title={t('shell.webView.adblockTitle')}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onLearnMore}>
            <BookOpen className="size-3" />
            {t('shell.webView.learnMore')}
          </Button>
          <Button variant={on ? 'outline' : 'primary'} disabled={saving} onClick={flip}>
            {on ? t('shell.webView.turnOff') : t('shell.webView.turnOn')}
          </Button>
        </>
      }
    >
      <div className="grid gap-4">
        <SceneMotion scene={ADSWEEP} className="h-[72px] text-foreground" label={t('shell.webView.adsSwept')} />
        <p className="text-xs leading-relaxed text-foreground">{t('shell.webView.adblockIntro')}</p>
        <p className="text-[11px] leading-relaxed text-muted-foreground">
          {on ? t('shell.webView.adblockIsOn') : t('shell.webView.adblockIsOff')}
        </p>
      </div>
    </Modal>
  )
}
