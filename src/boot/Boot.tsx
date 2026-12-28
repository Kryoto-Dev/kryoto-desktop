import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Face } from '@/ui/Face'
import { ProfileLink, TeamName } from '@/ui/TeamName'
import { ArrowLeft, Minus, RotateCw, X } from '@/ui/pixel-icons'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { AsciiBar, Button, Matrix } from '@/ui'
import { KryoMark } from '@/ui/ascii/KryoMark'
import { LogoMotion, SCENES } from '@/ui/logo/LogoMotion'
import { CoverWall, onWallShown, WALL_SHAPE, WALL_START, wallShown } from '@/ui/CoverWall'
import { SplashScene } from '@/boot/SplashScene'
import { RuntimesPrompt, useStartupRuntimes } from '@/boot/RuntimesPrompt'
import { settledOn, signInShows, SIGN_IN_PATIENCE_MS } from '@/boot/sign-in-page'
import { call, errorText } from '@/lib/bridge'
import { DevEndpointNotice } from '@/ui/DevEndpointNotice'
import { isTauri, exitApp, mountStore, navigateCatalog, openExternal, setStoreBehind, setStoreVisible, setStoreWall, signOut, STORE_HOME } from '@/lib/window'
import { isOutage, pokeHealth, useServiceHealth } from '@/lib/health'
import { BLOCKED_LINE, blockedLine, ESSENTIAL_STEPS } from '@/shell/NetworkBlocked'
import { HelpButton } from '@/shell/WebView'
import type { Account } from '@/hooks/useAccount'
import type { BrowserPageState } from '@/hooks/useBrowserPage'
import { cn } from '@/lib/utils'
import { useDialogCount } from '@/lib/prompts'
import { PreviewReportButton } from '@/shell/PreviewReport'
import { CONNECT_ID, ConnectChoice } from '@/settings/ConnectChoice'
import { settingsApi, useSettings, type Connect, type Settings } from '@/lib/settings'
import { logWarn } from '@/lib/log'
import { useT } from '@/i18n'

/**
 * Before the client: the splash box, then the welcome screen with sign-in.
 *
 * The splash has nothing to press: it moves on by itself (see App). The
 * welcome screen offers a kryo.to account or a guest visit. Sign-in is kryo.to's own page, shown inside the
 * welcome screen in the same web view the Store uses: every way the site
 * signs in (a phone scan, Discord, email) works, and the session it makes is
 * the one the Store then has.
 *
 * A fresh install is asked first, once, how Kryoto connects (Automatic, or
 * only Kryoto's servers: settings/ConnectChoice.tsx), before it signs in.
 */

/** A fresh install that has not said yet how Kryoto connects (asked once, before sign-in). */
export function connectDue(settings: Settings | null): boolean {
  return !!settings && !settings.welcomed && !settings.seenNotices.includes(CONNECT_ID)
}

/** The window's own two buttons, for the frameless boxes. */
function BoxControls() {
  if (!isTauri()) return null
  const btn =
    'no-drag kryo-pill grid size-7 place-items-center text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground'
  return (
    <div className="absolute right-2.5 top-2.5 z-20 flex gap-1">
      <button type="button" aria-label="Minimize" title="Minimize" className={btn} onClick={() => void getCurrentWindow().minimize()}>
        <Minus className="size-3.5" />
      </button>
      <button type="button" aria-label="Quit" title="Quit" className={btn} onClick={() => void exitApp()}>
        <X className="size-3.5" />
      </button>
    </div>
  )
}

/** The box is the whole window; Windows rounds it and draws its shadow. A night scene in every theme. */
export function Box({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <main className={cn('kryo-night drag kryo-square relative h-full overflow-hidden bg-background text-foreground', className)}>
      <BoxControls />
      <DevEndpointNotice className="absolute left-1/2 top-3 z-20 -translate-x-1/2" />
      {children}
    </main>
  )
}

/* ── Splash ─────────────────────────────────────────────── */

export function Splash({ onRevealed }: { onRevealed: () => void }) {
  // The loading bar and the name come in once the mark has lit up.
  const [lit, setLit] = useState(false)
  // On Windows, missing game runtimes are offered here first (RuntimesPrompt),
  // and the splash waits for the answer before moving on.
  const missing = useStartupRuntimes()
  const [answered, setAnswered] = useState(false)
  const prompting = lit && !answered && !!missing?.length
  const told = useRef(false)
  useEffect(() => {
    if (told.current || !lit || missing === null || prompting) return
    told.current = true
    onRevealed()
  }, [lit, missing, prompting, onRevealed])
  return (
    <Box>
      <SplashScene onRevealed={() => setLit(true)} raised={prompting} />
      {prompting ? (
        <div className="no-drag kryo-in absolute inset-x-0 bottom-6 grid place-items-center px-6">
          <RuntimesPrompt missing={missing} onDone={() => setAnswered(true)} />
        </div>
      ) : lit ? (
        <>
          <div className="kryo-in pointer-events-none absolute inset-x-0 bottom-20 grid place-items-center">
            <AsciiBar fraction={null} cells={16} showPct={false} className="text-foreground/60" />
          </div>
          {/* The maker's mark on the line where the app names itself, as the
              site's footer does: which build of Kryoto this is. */}
          <p
            className="kryo-in pointer-events-none absolute inset-x-0 bottom-5 flex items-center justify-center gap-2 text-center text-[10px] uppercase tracking-[0.3em] text-muted-foreground"
            style={{ animationDelay: '120ms' }}
          >
            <span aria-hidden>
              <KryoMark className="h-3.5 text-muted-foreground" />
            </span>
            Kryoto Desktop {__APP_VERSION__}
          </p>
        </>
      ) : null}
    </Box>
  )
}

/* ── Welcome and sign-in ────────────────────────────────── */

/** The welcome screen's logo: the word's own box, which the icon it unfolds from stands a little out of. */
const LOGO_STAGE = { W: 150, H: 50, S: 2, s: 2 }
const LOGO_VIEW: [number, number, number, number] = [31, 14, 88, 22]

/** How long Try again waits for kryo.to before saying it heard nothing. */
const RETRY_WAIT_MS = 12_000

export function Welcome({
  account,
  page,
  onContinue,
  onGuest,
  onRetry,
  ended = false,
}: {
  account: Account | null | undefined
  page: BrowserPageState
  onContinue: () => void
  onGuest: () => void
  onRetry: () => void
  /** The kryo.to sign-in ended while the client was open (not a sign-out here): straight to the box, saying so. */
  ended?: boolean
}) {
  const [signingIn, setSigningIn] = useState(ended)
  const [switching, setSwitching] = useState(false)
  // A check that takes this long is stuck on kryo.to's side: offer the ways on.
  const checking = account === undefined || switching
  const [slow, setSlow] = useState(false)
  useEffect(() => {
    setSlow(false)
    if (!checking) return
    const t = window.setTimeout(() => setSlow(true), 10_000)
    return () => window.clearTimeout(t)
  }, [checking])

  // Try again shows it is trying, until kryo.to answers or the wait runs out.
  const health = useServiceHealth()
  const outage = isOutage(health)
  // This network, not Kryoto: said here as the Store says it, and before "down".
  const blocked = !!health.blocked || page.error?.kind === 'blocked'
  // Something answered in kryo.to's place: a block for certain. Otherwise
  // Kryoto may be down too when its status page cannot be reached either.
  const blockedSay = page.error?.kind === 'blocked' ? BLOCKED_LINE : blockedLine(health)
  const [retrying, setRetrying] = useState(false)
  const [noAnswer, setNoAnswer] = useState(false)
  const retry = useRef(onRetry)
  retry.current = onRetry
  const tryAgain = () => {
    setRetrying(true)
    setNoAnswer(false)
    pokeHealth()
    onRetry()
  }
  useEffect(() => {
    if (!retrying) return
    const t = window.setTimeout(() => {
      setRetrying(false)
      setNoAnswer(true)
    }, RETRY_WAIT_MS)
    return () => window.clearTimeout(t)
  }, [retrying])
  useEffect(() => {
    if (retrying && !checking) setRetrying(false)
  }, [retrying, checking])
  // kryo.to answers again: go on by itself, without being asked.
  const stuck = checking && (!!page.error || slow)
  useEffect(() => {
    if (!stuck || !health.answering || page.loading) return
    setNoAnswer(false)
    retry.current()
  }, [stuck, health.answering, page.loading])

  // Signing in on the page finishes the job: the account arriving is the cue.
  useEffect(() => {
    if (signingIn && account) onContinue()
  }, [signingIn, account, onContinue])
  // "Use another account" signs out first, then opens sign-in.
  useEffect(() => {
    if (switching && account === null) {
      setSwitching(false)
      setSigningIn(true)
    }
  }, [switching, account])

  const name = account ? account.displayName || account.username : ''
  // The first start's one question, before signing in.
  const settings = useSettings()
  const choosing = connectDue(settings) && !signingIn
  const compact = signingIn || choosing

  return (
    <Box>
      <CoverWall />
      {/* Kryoto Desktop Preview: Report reaches here too, signed in or not (sign-in is what breaks most). */}
      <div className="no-drag absolute right-[76px] top-2.5 z-20">
        <PreviewReportButton page={signingIn ? 'sign-in box' : 'welcome'} username={account && !account.guest ? account.username : null} />
      </div>
      <div className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_60%_55%_at_center,rgba(0,0,0,0.85)_30%,rgba(0,0,0,0.55)_70%,rgba(0,0,0,0.2)_100%)]" />
      <div className="pointer-events-none absolute inset-x-0 bottom-0 h-1/2 bg-gradient-to-t from-background to-transparent" />

      <div
        className={cn(
          'relative z-10 grid h-full justify-items-center transition-[padding] duration-500',
          signingIn ? 'grid-rows-[auto_1fr] gap-4 px-8 pb-5 pt-7' : choosing ? 'place-content-center gap-6 px-8' : 'place-content-center gap-10',
        )}
      >
        <div className="grid justify-items-center gap-6">
          {/* Out of the icon the splash left, into the word; smaller over the sign-in box. */}
          <LogoMotion
            scene={compact ? SCENES.word : SCENES.unfold}
            stage={LOGO_STAGE}
            view={LOGO_VIEW}
            unit={compact ? 1 : 3}
            title="kryo.to"
          />
          {!compact ? <p className="text-[11px] uppercase tracking-[0.5em] text-foreground/70">Desktop</p> : null}
        </div>

        {choosing ? (
          <ConnectFirst initial={settings?.connect ?? 'auto'} />
        ) : signingIn ? (
          <SignInPanel
            page={page}
            onBack={() => setSigningIn(false)}
            onRetry={onRetry}
            note={ended ? 'Your kryo.to sign-in on this PC ended. Sign in again to carry on where you were.' : null}
          />
        ) : (
          <div className="no-drag kryo-in grid w-80 justify-items-center gap-3" style={{ animationDelay: '900ms' }}>
            {checking ? (
              <>
                {retrying ? (
                  <Matrix state="busy" className="size-5 text-foreground/70" />
                ) : (
                  <AsciiBar fraction={null} cells={18} showPct={false} className="text-foreground/70" />
                )}
                <p role="status" className="text-[10px] uppercase tracking-[0.25em] text-muted-foreground">
                  {retrying
                    ? 'Trying again'
                    : page.error?.local
                      ? 'The developer endpoint is not answering'
                      : blocked
                      ? 'kryo.to did not load here'
                      : health.state === 'down'
                        ? 'Kryoto is down right now'
                        : noAnswer
                          ? 'Still no answer from kryo.to'
                          : page.error || outage
                            ? 'kryo.to is not answering'
                            : slow
                              ? 'kryo.to is slow to answer'
                              : 'Checking your account'}
                </p>
                {page.error || slow || outage || blocked ? (
                  <>
                    {blocked ? <BlockedLine line={blockedSay} /> : null}
                    {page.error?.local ? <p className="max-w-xs text-center text-xs leading-relaxed text-muted-foreground">{page.error.message}</p> : null}
                    <Button size="sm" busy={retrying} busyLabel="Trying again" onClick={tryAgain}>
                      <RotateCw className="size-3" />
                      Try again
                    </Button>
                    <GuestButton onGuest={onGuest} />
                    {page.error?.local ? null : blocked ? (
                      <HelpButton />
                    ) : (
                      <button
                        type="button"
                        onClick={() => void openExternal(health.statusUrl)}
                        className="kryo-pill px-2 text-[10px] text-muted-foreground underline underline-offset-2 hover:text-foreground"
                      >
                        See what is happening on the status page
                      </button>
                    )}
                  </>
                ) : null}
              </>
            ) : account ? (
              <>
                <ProfileLink username={account.guest ? null : account.username} className="inline-flex max-w-full items-center gap-3 text-sm text-foreground hover:text-primary focus-visible:outline-2 focus-visible:outline-primary">
                  {account.avatarUrl ? <Face url={account.avatarUrl} name={name} className="size-6 text-[10px]" /> : null}
                  <span className="truncate"><TeamName username={account.guest ? null : account.username}>{name}</TeamName></span>
                </ProfileLink>
                <Button variant="primary" size="lg" className="w-full gap-3" onClick={onContinue}>
                  Continue
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    setSwitching(true)
                    void signOut().catch(() => setSwitching(false))
                  }}
                >
                  Use another account
                </Button>
              </>
            ) : (
              <>
                <Button variant="primary" size="lg" className="w-full" onClick={() => setSigningIn(true)}>
                  Sign in with kryo.to
                </Button>
                <GuestButton onGuest={onGuest} />
                {blocked ? (
                  <>
                    <BlockedLine line={blockedSay} />
                    <HelpButton />
                  </>
                ) : null}
              </>
            )}
          </div>
        )}
      </div>
      <p className="pointer-events-none absolute bottom-3 left-4 z-10 text-[10px] uppercase tracking-[0.3em] text-muted-foreground/70">
        {__APP_VERSION__}
      </p>
    </Box>
  )
}

/**
 * The first start's question (kryoto-node docs/CONNECTING.md): Automatic,
 * preselected, or only Kryoto's servers. Next keeps the choice and marks it
 * asked, so it is never shown again; Settings > Downloads > Kryoto Nodes has it.
 */
function ConnectFirst({ initial }: { initial: Connect }) {
  const t = useT()
  const [pick, setPick] = useState<Connect>(initial)
  const [saving, setSaving] = useState(false)
  const next = () => {
    setSaving(true)
    void settingsApi
      .change((now) => ({ ...now, connect: pick, seenNotices: now.seenNotices.includes(CONNECT_ID) ? now.seenNotices : [...now.seenNotices, CONNECT_ID] }))
      .catch((e: unknown) => {
        logWarn('boot', `the connect choice was not saved: ${String(e)}`)
        setSaving(false)
      })
  }
  return (
    <div className="no-drag kryo-in kryo-radius grid w-[min(600px,calc(100vw-64px))] gap-4 border border-border bg-background/90 p-5 text-left">
      <p className="m-0 text-xs leading-relaxed text-muted-foreground">{t('connect.intro')}</p>
      <ConnectChoice value={pick} onChange={setPick} />
      <div className="flex items-center justify-between gap-3">
        <p className="m-0 text-[11px] text-muted-foreground">{t('connect.later')}</p>
        <Button variant="primary" busy={saving} onClick={next}>
          {t('boot.setup.next')}
        </Button>
      </div>
    </div>
  )
}

/** This network blocks kryo.to (or Kryoto may be down as well: `line`), and what gets around it. */
function BlockedLine({ line }: { line: string }) {
  return (
    <div className="grid max-w-72 gap-1 text-[11px] leading-relaxed text-muted-foreground">
      <p className="text-center">{line}</p>
      <ul className="grid list-disc gap-0.5 pl-5 text-left">
        {ESSENTIAL_STEPS.map((s) => (
          <li key={s}>{s}</li>
        ))}
      </ul>
    </div>
  )
}

/** Into the client without an account. */
function GuestButton({ onGuest }: { onGuest: () => void }) {
  return (
    <>
      <Button variant="ghost" size="sm" onClick={onGuest}>
        Continue as guest
      </Button>
      <p className="max-w-64 text-center text-[10px] leading-relaxed text-muted-foreground">
        Your library works without an account. Sign in any time from the top bar.
      </p>
    </>
  )
}

/** How long the box says "Signing you in" before it shows the page again. */
const FINISH_WAIT_MS = 12_000

/** kryo.to's sign-in page in a box, in the Store's web view. */
export function SignInPanel({ page, onBack, onRetry, note }: { page: BrowserPageState; onBack: () => void; onRetry: () => void; note?: string | null }) {
  const slot = useRef<HTMLDivElement | null>(null)
  // The view's load count when the box asked for the sign-in page: only a
  // load after it is the box's page (`settledOn`, KB-0404).
  const [asked, setAsked] = useState<number | null>(null)
  const loadsNow = useRef(page.loads)
  loadsNow.current = page.loads

  // The covers around the box show through it too, lined up with the ones
  // outside: the page draws its dimming and form over the shell's own wall
  // instead of a wall of its own (src-tauri lib.rs `store_behind`).
  const [seeThrough, setSeeThrough] = useState(false)
  useEffect(() => {
    let live = true
    void setStoreBehind(true).then((on) => live && setSeeThrough(on))
    return () => {
      live = false
      void setStoreBehind(false)
    }
  }, [])

  // Linux: the view is opaque, so the page draws the wall itself, from the
  // same covers, start and place as the shell's (CoverWall), lined up with it
  // (route 2 of "## Wall sync (site)"). Only kryo.to's covers: the ones the app
  // ships are not on the site, and with them the page keeps a wall of its own.
  const [synced] = useState(() => isTauri() && document.documentElement.dataset.os === 'linux' && !!wallShown())
  const signInPath = synced ? '/login?next=/&wall=sync' : '/login?next=/'
  useEffect(() => {
    const el = slot.current
    if (!synced || !el) return
    const send = () => {
      const wall = wallShown()
      const r = el.getBoundingClientRect()
      if (!wall?.box || r.width < 2) return
      void setStoreWall({
        type: 'kryo-wall',
        mode: 'sync',
        ...WALL_SHAPE,
        covers: wall.covers,
        start: WALL_START,
        still: wall.still,
        // The wall's anchor (the centre of its box) as the page in the slot sees it.
        x: Math.round(wall.box.left + wall.box.width / 2 - r.left),
        y: Math.round(wall.box.top + wall.box.height / 2 - r.top),
      })
    }
    send()
    const off = onWallShown(send)
    const ro = new ResizeObserver(send)
    ro.observe(el)
    window.addEventListener('resize', send)
    return () => {
      off()
      ro.disconnect()
      window.removeEventListener('resize', send)
      void setStoreWall({ type: 'kryo-wall', mode: 'site' })
    }
  }, [synced])

  useEffect(() => {
    const el = slot.current
    if (!el || !isTauri()) return
    let first = true
    let cancelled = false
    const place = () => {
      if (cancelled) return
      const r = el.getBoundingClientRect()
      if (r.width < 2 || r.height < 2) return
      // Placed hidden: the page shows once it is a sign-in page (`signInShows`).
      void mountStore(`${STORE_HOME}${signInPath.slice(1)}`, { x: r.left, y: r.top, width: r.width, height: r.height }, false).then(() => {
        if (cancelled || !first) return
        first = false
        const before = loadsNow.current
        void navigateCatalog(signInPath).finally(() => {
          if (!cancelled) setAsked(before)
        })
      })
    }
    // After the panel's grow-in has settled, so the page lands where the box is.
    const t = window.setTimeout(place, 320)
    const ro = new ResizeObserver(() => !first && place())
    ro.observe(el)
    return () => {
      cancelled = true
      window.clearTimeout(t)
      ro.disconnect()
      void setStoreVisible(false)
    }
  }, [])

  // How long the page has been on its way: since the box opened, or since
  // Try again. Past `SIGN_IN_PATIENCE_MS` the box says so (KB-0404).
  const [since, setSince] = useState(() => Date.now())
  const [now, setNow] = useState(() => Date.now())
  const settled = settledOn(page, asked)
  // Signed in on the page: it moves on from the sign-in pages while the app
  // takes the account in, said over the page until the account arrives
  // (Welcome then goes on by itself). Somewhere else for long is stuck too.
  const [stale, setStale] = useState(false)
  useEffect(() => {
    setStale(false)
    if (settled !== 'elsewhere') return
    const t = window.setTimeout(() => setStale(true), FINISH_WAIT_MS)
    return () => window.clearTimeout(t)
  }, [settled])
  const shows = signInShows(settled, !!page.error || stale, now - since)
  useEffect(() => {
    if (shows !== 'loading') return
    const t = window.setTimeout(() => setNow(Date.now()), Math.max(0, since + SIGN_IN_PATIENCE_MS - Date.now()) + 50)
    return () => window.clearTimeout(t)
  }, [shows, since])
  // The web view is shown for the sign-in page alone: on its way, failed or
  // somewhere else, the box's own words are what the player sees, never an
  // empty frame. Sent back to a sign-in page later (the site bounced it to
  // /login, or wants the email checked), it shows again.
  // A dialog over the box (an update offered) is drawn below the native view: the page steps aside for it.
  const dialogs = useDialogCount()
  useEffect(() => {
    if (isTauri()) void setStoreVisible(shows === 'page' && dialogs === 0)
  }, [shows, dialogs])
  // Clear only while the page is what shows: the box's own words (on its way,
  // stuck) sit on its usual face.
  const see = seeThrough && shows === 'page'
  const retry = () => {
    setSince(Date.now())
    setNow(Date.now())
    setStale(false)
    // Always ask for the sign-in page itself: retrying the Store's current URL
    // after a failed initial navigation reloads `/` and loops in "Signing you in".
    const before = loadsNow.current
    setAsked(before)
    if (isTauri()) void navigateCatalog(signInPath)
    else onRetry()
  }
  return (
    <section
      className={cn(
        'no-drag kryo-pop kryo-radius grid min-h-0 w-[460px] overflow-hidden border border-border shadow-2xl shadow-black/70',
        // See-through, the box is its edge and its header bar: the page's own dimming is its face.
        see ? 'bg-transparent' : 'bg-background',
        note ? 'grid-rows-[auto_auto_1fr]' : 'grid-rows-[auto_1fr]',
      )}
    >
      <header className="flex items-center gap-2 border-b border-border bg-background px-2 py-2">
        <button
          type="button"
          aria-label="Back"
          title="Back"
          onClick={onBack}
          className="kryo-pill grid size-7 place-items-center text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
        >
          <ArrowLeft className="size-3.5" />
        </button>
        <span className="grow text-[10px] uppercase tracking-[0.25em] text-foreground/80">Sign in to kryo.to</span>
        <button
          type="button"
          aria-label="Reload"
          title="Reload"
          onClick={retry}
          className="kryo-pill grid size-7 place-items-center text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
        >
          <RotateCw className="size-3.5" />
        </button>
      </header>
      {note ? (
        <p role="status" className="border-b border-border bg-background px-3 py-2 text-[11px] leading-relaxed text-foreground">
          {note}
        </p>
      ) : null}
      <div ref={slot} className={cn('relative grid min-h-0 place-content-center justify-items-center gap-3 px-6', see ? 'bg-transparent' : 'bg-background')}>
        {shows === 'stuck' ? (
          <SignInStuck reason={page.error?.message ?? null} local={!!page.error?.local} onRetry={retry} />
        ) : shows === 'finishing' ? (
          <>
            <Matrix state="busy" className="size-5 text-foreground/70" />
            <p role="status" className="text-[10px] uppercase tracking-[0.25em] text-muted-foreground">
              Signing you in
            </p>
          </>
        ) : shows === 'loading' ? (
          <AsciiBar fraction={null} cells={16} showPct={false} className="text-muted-foreground" />
        ) : null}
      </div>
    </section>
  )
}

/**
 * kryo.to's sign-in page did not come (it failed, hung, or went somewhere
 * else): Try again, or sign in in the browser instead, which approves a
 * sign-in code for this app (src-tauri signin_handoff.rs `sign_in_in_browser`)
 * and needs nothing from the box's web view.
 */
function SignInStuck({ reason, local, onRetry }: { reason: string | null; local: boolean; onRetry: () => void }) {
  const [browser, setBrowser] = useState<'idle' | 'waiting' | string>('idle')
  const inBrowser = () => {
    setBrowser('waiting')
    // Signed in, the account arrives as it does from the page, and Welcome goes on by itself.
    void call<void>('sign_in_in_browser')
      .then(() => setBrowser('idle'))
      .catch((e: unknown) => setBrowser(errorText(e)))
  }
  return (
    <>
      <p className="text-xs uppercase tracking-[0.25em] text-primary">The sign-in page did not open</p>
      <p className="max-w-xs text-center text-xs leading-relaxed text-muted-foreground">
        {local
          ? reason
          : `${reason ?? 'kryo.to did not show its sign-in page here.'} Try again, or sign in in your browser: Kryoto signs in by itself once you approve it there.`}
      </p>
      <div className="flex flex-wrap justify-center gap-2">
        <Button variant="primary" onClick={onRetry}>
          Try again
        </Button>
        {/* The browser goes to the same server: no way round a developer endpoint that is not running. */}
        {local ? null : (
          <Button busy={browser === 'waiting'} disabled={browser === 'waiting'} onClick={inBrowser}>
            Sign in in your browser
          </Button>
        )}
      </div>
      {browser === 'waiting' ? (
        <p role="status" className="max-w-xs text-center text-[11px] text-muted-foreground">
          Approve the sign-in on the kryo.to page that opened in your browser.
        </p>
      ) : browser !== 'idle' ? (
        <p role="alert" className="max-w-xs text-center text-[11px] text-destructive">
          {browser}
        </p>
      ) : null}
    </>
  )
}
