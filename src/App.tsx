import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react'
import { Shell } from '@/shell/Shell'
import { Splash, Welcome, connectDue } from '@/boot/Boot'
import { UpdatePrompt } from '@/shell/UpdatePrompt'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { applyWindow, browserNavigate, exitApp, isTauri, mountStore, setStoreVisible, signedOutHereRecently, STORE_HOME } from '@/lib/window'
import { applyLook, effectiveLook, lookSaveFailed, reportedLook, sendUnsentLook, settingsApi, useSettings } from '@/lib/settings'
import { reportedTextSize, useAccountTextSize } from '@/lib/text-size'
import { errorText } from '@/lib/bridge'
import { Button } from '@/ui'
import { setHideAdult, setShowAdult } from '@/lib/adult'
import { GUEST, useAccount, useCatalogAppearance } from '@/hooks/useAccount'
import { useBrowserPage } from '@/hooks/useBrowserPage'
import { useInbox } from '@/hooks/useInbox'
import { call, on } from '@/lib/bridge'
import { emitTo } from '@tauri-apps/api/event'
import { logInfo } from '@/lib/log'
import { useOnline } from '@/lib/online'
import { useRequiredUpdate } from '@/lib/required'
import { RequiredUpdate } from '@/shell/RequiredUpdate'
import { useI18n } from '@/i18n'
import { accountFetch } from '@/lib/friends'

const FirstStart = lazy(() => import('@/setup/FirstStart').then((m) => ({ default: m.FirstStart })))

/** The look last sent to the desktop pet, for when it opens later. */
let petLook: { palette: string; dark: boolean; reducedMotion: boolean; profilePet: string | null } | null = null
/**
 * What the signed-in account's kryo.to profile pet does (its `anim`): the
 * desktop pet wears the sponsor's gold when that one does (src/pet/PetApp.tsx,
 * KB-0437: it stayed white beside his golden one).
 */
let profilePet: string | null = null

type Phase = 'splash' | 'welcome' | 'main'

/** Chose to use the client without an account; kept across starts. */
const GUEST_KEY = 'kryoto.guest'
function loadGuest(): boolean {
  try {
    return localStorage.getItem(GUEST_KEY) === '1'
  } catch {
    return false
  }
}
function saveGuest(on: boolean) {
  try {
    if (on) localStorage.setItem(GUEST_KEY, '1')
    else localStorage.removeItem(GUEST_KEY)
  } catch {
    /* not important */
  }
}

/** How long the splash waits to hear who is signed in before moving on anyway. */
const ACCOUNT_WAIT_MS = 6000

/** The shell's background as [r, g, b]: the window is filled with it behind the menu view's see-through corners. */
function shellColor(): [number, number, number] | null {
  try {
    const css = getComputedStyle(document.documentElement).getPropertyValue('--background').trim()
    const ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true })
    if (!ctx || !css) return null
    ctx.clearRect(0, 0, 1, 1)
    ctx.fillStyle = css
    ctx.fillRect(0, 0, 1, 1)
    const px = ctx.getImageData(0, 0, 1, 1).data
    return px[3] === 255 ? [px[0] ?? 0, px[1] ?? 0, px[2] ?? 0] : null
  } catch {
    return null
  }
}

/**
 * The client's three stages: the splash box, the welcome screen (where you
 * sign in or continue as a guest), and the client itself.
 *
 * The splash moves on by itself: signed in (or a guest last time) goes
 * straight into the client, otherwise to the welcome screen. The Store's web
 * view is made hidden at the very start, so kryo.to has usually said who is
 * signed in by the time the splash has finished drawing.
 *
 * A guest has the library, downloads they already have and the Store as
 * kryo.to shows it to anyone signed out. Signing in on kryo.to at any point
 * turns the guest into that account; signing out of an account brings the
 * welcome screen back.
 */
/** On the sign-in screen nothing can be running. */
const NOT_BUSY = { games: 0, downloads: 0 }

export default function App() {
  const { t } = useI18n()
  const [recoveryFailure, setRecoveryFailure] = useState<string | null>(null)
  const [phase, setPhase] = useState<Phase>('splash')
  const settings = useSettings()
  const account = useAccount()
  const catalogAppearance = useCatalogAppearance()
  const browser = useBrowserPage()
  // Here and not in the shell: the Store says what is new while the splash is up,
  // and the bell's count and the news pill would miss it.
  const inbox = useInbox()
  const online = useOnline()
  const required = useRequiredUpdate()
  const [guest, setGuestState] = useState(loadGuest)
  const setGuest = useCallback((on: boolean) => {
    saveGuest(on)
    setGuestState(on)
  }, [])
  // Signing in makes a guest that account for good.
  useEffect(() => {
    if (account) setGuest(false)
  }, [account, setGuest])

  // The look: the account's when Settings follows it, otherwise the client's.
  useEffect(() => {
    if (!settings) return
    const look = effectiveLook(settings, account, catalogAppearance)
    // System: what the computer itself is set to. The webview's
    // prefers-color-scheme can't say: it reports the window's theme, which
    // follows this page (shell_theme), so it would only ever echo back the
    // last theme shown. Null until the native side answers, or outside it.
    let alive = true
    let systemDark: boolean | null = null
    let asking = false
    let selfThemeAt = 0
    const apply = () => {
      applyLook({ ...look, systemDark })
      if (isTauri()) {
        selfThemeAt = Date.now()
        void call('shell_theme', { dark: document.documentElement.classList.contains('dark'), shell: shellColor() }).catch(() => {})
      }
      // A phone linked to this PC follows the same look.
      if (isTauri()) {
        const dark = document.documentElement.classList.contains('dark')
        // The window's own corners follow the reader's corner style (system.rs).
        void call('window_corners', { radius: look.radius }).catch(() => {})
        void call('phone_report_look', { look: { theme: dark ? 'dark' : 'light', palette: look.palette, radius: look.radius, font: look.font, season: look.season ?? null, reducedMotion: look.reducedMotion === true, classicIcons: look.classicIcons === true, design: look.design ?? 'shelf', density: look.density ?? null, contrast: look.contrast ?? null, transparency: look.transparency ?? null } }).catch(() => {})
        // The desktop pet (src/pet) wears the same palette.
        petLook = { palette: look.palette, dark, reducedMotion: look.reducedMotion === true, profilePet }
        void emitTo('pet', 'pet-look', petLook).catch(() => {})
      }
    }
    apply()
    const system = matchMedia('(prefers-color-scheme: dark)')
    const following = look.theme === 'system'
    // The computer's setting, read on focus and OS theme changes — never on a
    // background polling interval (which forks `gsettings` on Linux).
    const askSystem = () => {
      if (document.hidden || asking) return
      asking = true
      void call<boolean | null>('system_dark')
        .then((dark) => {
          if (alive && dark !== null && dark !== systemDark) {
            systemDark = dark
            apply()
          }
        })
        .catch(() => {})
        .finally(() => {
          asking = false
        })
    }
    let stopTheme: (() => void) | undefined
    if (following) {
      system.addEventListener('change', apply)
      if (isTauri()) {
        askSystem()
        window.addEventListener('focus', askSystem)
        void getCurrentWindow()
          .onThemeChanged(() => {
            if (Date.now() - selfThemeAt > 300) askSystem()
          })
          .then((fn) => (alive ? (stopTheme = fn) : fn()))
          .catch(() => {})
      }
    }
    setShowAdult(look.showAdult)
    setHideAdult(look.hideAdult === true)
    return () => {
      alive = false
      system.removeEventListener('change', apply)
      window.removeEventListener('focus', askSystem)
      stopTheme?.()
    }
  }, [settings, account, catalogAppearance])

  // Design and Shelf's options: kryo.to's, when it says, are this PC's too
  // (mirrored, so the next start's first frame and a later guest keep them),
  // and a choice made here while the Store was elsewhere goes to it now.
  useEffect(() => {
    if (!settings) return
    const mirror = reportedLook(settings, account, catalogAppearance)
    if (Object.keys(mirror).length) void settingsApi.change((latest) => ({ ...latest, ...mirror })).catch(() => {})
  }, [settings, account, catalogAppearance])
  useEffect(() => {
    if (catalogAppearance) sendUnsentLook()
  }, [catalogAppearance])
  useEffect(() => {
    const off = on<string[]>('store-look-failed', lookSaveFailed)
    return () => void off.then((f) => f())
  }, [])
  useAccountTextSize(settings?.followAccount !== false, reportedTextSize(catalogAppearance?.textSize, account?.appearance?.textSize))

  // The account's own kryo.to pet, read again when it changes hands and when
  // the window comes back (the pet may have been changed on kryo.to meanwhile).
  // kryo.to only lets the sponsor keep a golden one (profileLayoutOf).
  const petOwner = account && !account.guest ? account.username : null
  useEffect(() => {
    if (!isTauri()) return
    let alive = true
    let asked = 0
    const wear = (anim: string | null) => {
      if (!alive || anim === profilePet) return
      profilePet = anim
      if (petLook) {
        petLook = { ...petLook, profilePet: anim }
        void emitTo('pet', 'pet-look', petLook).catch(() => {})
      }
    }
    const ask = () => {
      if (!petOwner) return wear(null)
      if (Date.now() - asked < 60_000) return
      asked = Date.now()
      void accountFetch({ method: 'GET', path: '/api/account/profile-layout' })
        .then((d) => {
          const pet = (d?.layout as { pet?: { mascot?: string | null; anim?: string | null } | null } | undefined)?.pet
          // A picture or GIF pet has no gold to share.
          wear(pet?.mascot ? (pet.anim ?? null) : null)
        })
        .catch(() => {})
    }
    ask()
    window.addEventListener('focus', ask)
    return () => {
      alive = false
      window.removeEventListener('focus', ask)
    }
  }, [petOwner])

  // The pet asks for the look when it opens, which can be after the look was sent.
  useEffect(() => {
    if (!isTauri()) return
    const off = on('pet-hello', () => {
      if (petLook) void emitTo('pet', 'pet-look', petLook).catch(() => {})
    })
    return () => void off.then((f) => f())
  }, [])

  useEffect(() => {
    void applyWindow('splash')
    if (!isTauri()) return
    void mountStore(STORE_HOME, { x: 0, y: 0, width: 1, height: 1 }, false).catch(() => {})
    // The Store may already exist (the window was reloaded); ask it again
    // who is signed in, since it will not report on its own.
    void call('store_refresh_account').catch(() => {})
  }, [])

  // Never reload the app itself: that would start over at the splash.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'F5' || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'r')) e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  // Still no answer about the account after a while: load kryo.to again
  // (not while offline: there is nothing to load it from).
  useEffect(() => {
    if (!isTauri() || account !== undefined || !online) return
    const t = window.setTimeout(() => void browserNavigate(STORE_HOME).catch(() => {}), 8000)
    return () => window.clearTimeout(t)
  }, [account, online])

  const enterMain = useCallback(() => {
    void applyWindow('main').then(() => setPhase('main'))
    void call('shell_ready', { ready: true }).catch(() => {})
    logInfo('app', 'signed in, opening the client')
  }, [])

  const toWelcome = useCallback(() => {
    void setStoreVisible(false)
    void call('shell_ready', { ready: false }).catch(() => {})
    void applyWindow('welcome').then(() => setPhase('welcome'))
  }, [])

  // Signed out while in the client: back to the welcome screen. Not signed
  // out here (the sign-in ran out, or ended on kryo.to): straight to the
  // sign-in box, saying so, never a dead end (KB-0409).
  const [ended, setEnded] = useState(false)
  useEffect(() => {
    if (phase === 'main' && account === null && !guest) {
      setEnded(!signedOutHereRecently())
      toWelcome()
    }
    if (account) setEnded(false)
  }, [phase, account, guest, toWelcome])

  const continueAsGuest = useCallback(() => {
    setGuest(true)
    enterMain()
  }, [setGuest, enterMain])

  // The splash goes on by itself once it has drawn and the account is known
  // (or kryo.to has been quiet for too long).
  const [revealed, setRevealed] = useState(false)
  const [waited, setWaited] = useState(false)
  useEffect(() => {
    const t = window.setTimeout(() => setWaited(true), ACCOUNT_WAIT_MS)
    return () => window.clearTimeout(t)
  }, [])
  const leftSplash = useRef(false)
  useEffect(() => {
    if (phase !== 'splash' || leftSplash.current || !settings || !revealed) return
    if (!guest && account === undefined && !waited) return
    leftSplash.current = true
    // A fresh install answers how Kryoto connects first, on the welcome screen, even signed in already.
    if ((account || guest) && !connectDue(settings)) enterMain()
    else toWelcome()
  }, [phase, settings, revealed, account, waited, guest, enterMain, toWelcome])

  if (phase === 'splash') return <Splash onRevealed={() => setRevealed(true)} />
  // A version kryo.to no longer allows: only updating, quitting and playing (src-tauri required.rs).
  if (required?.blocked) return <RequiredUpdate required={required} />
  if (settings?.recoveryError) return <main className="grid h-screen place-items-center bg-background p-6 text-foreground">
    <section role="alert" className="kryo-radius grid max-w-lg gap-4 border border-border bg-card p-6 text-sm">
      <h1 className="text-lg font-bold">{t('shell.recover.title')}</h1>
      <p>{t('shell.recover.unreadable')}</p>
      <p>{t('shell.recover.how')}</p>
      {recoveryFailure ? <p className="text-destructive">{recoveryFailure}</p> : null}
      <Button className="w-fit" onClick={() => { void settingsApi.recover().catch(e => setRecoveryFailure(errorText(e))) }}>{t('shell.recover.useDefaults')}</Button>
      <Button variant="outline" className="w-fit" onClick={() => exitApp()}>{t('shell.recover.quit')}</Button>
    </section>
  </main>
  if (phase === 'welcome' || (!account && !guest)) {
    return (
      <>
        <Welcome
          ended={ended}
          account={account}
          page={browser.state}
          onContinue={enterMain}
          onGuest={continueAsGuest}
          onRetry={browser.actions.retry}
        />
        {/* Updates reach someone who cannot sign in too: a sign-in fix comes as one. */}
        <UpdatePrompt busy={NOT_BUSY} />
      </>
    )
  }
  // A fresh install: the first-start setup, once, before the client itself.
  if (settings && !settings.welcomed) {
    return (
      <Suspense fallback={null}>
        <FirstStart username={account && !account.guest ? account.username : null} onDone={() => logInfo('app', 'first-start setup done')} />
      </Suspense>
    )
  }
  return (
    <>
    <Shell
      startPage={settings?.startPage === 'store' ? 'store' : 'library'}
      account={account ?? GUEST}
      browser={browser}
      inbox={inbox}
    />
    </>
  )
}
