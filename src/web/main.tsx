import { StrictMode, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { ArrowUpRight, Lock, LogOut, MonitorSmartphone } from '@/ui/pixel-icons'
import '../styles.css'
import '../styles/shelf.css'
import { on, useWebBackend } from '@/lib/bridge'
import type { Account } from '@/hooks/useAccount'
import { FriendsPage } from '@/friends/FriendsPage'
import { CallOverlay } from '@/friends/CallOverlay'
import { friendName, useFriends } from '@/hooks/useFriends'
import { useSocialBadge } from '@/hooks/useSocialBadge'
import { accept, decline, hangUp, subscribe as onCall, toggleDeafen, toggleMute } from '@/lib/calls'
import { startActiveBeacon, type ChatMessage } from '@/lib/chat'
import { applyLook, stampStoredLook } from '@/lib/settings'
import { watchImageStates } from '@/lib/image-states'
import { OPEN_STORE_EVENT } from '@/lib/window'
import { I18nProvider, useI18n, type WebLanguage } from '@/i18n'
import { LANGUAGE_COOKIE, languageInfo } from '@/i18n/languages'
import { Busy, Button, Label } from '@/ui'
import { API_BASE, api, startSignIn, waitForToken, type DeviceStart } from './api'
import { createBackend } from './backend'
import { callElsewhere, EMBEDDED, EXPECTED_USER, fromSite, holdEngineLock, setEngineInCall, toSite } from './embed'
import { Store } from './store'

/**
 * chat.kryo.to: Kryoto's end-to-end encrypted chat in a browser. The same
 * chat screens as Kryoto Desktop, with the engine in WebAssembly. It has its
 * own origin (no ads, no analytics, nothing third-party) and its own sign-in:
 * a code approved on kryo.to, never the kryo.to cookie.
 *
 * kryo.to also shows it in its Friends & chat panel, framed (`embed.ts`):
 * there the site approves the code when the reader presses Turn on chat, and
 * the frame shows only the conversations, beside the site's own friends list.
 */

type Me = Account & { id: string; anonymous: boolean; web: boolean }

async function loadMe(token: string): Promise<Me | null> {
  try {
    const r = await api<{ user: Record<string, any> | null }>(token, 'GET', '/api/auth/me')
    const u = r.user
    if (!u) return null
    const f = (u.features ?? {}) as Record<string, boolean>
    return {
      id: String(u.id),
      anonymous: !!u.isAnonymous,
      web: !!f.chat_web,
      username: u.username,
      displayName: u.displayName ?? null,
      avatarUrl: u.avatarUrl ?? null,
      supporter: !!(u.isSupporter || (Array.isArray(u.perks) && u.perks.includes('ad_free'))),
      rank: typeof u.donationTier === 'string' ? u.donationTier : null,
      chat: !!f.chat,
      friends: !!f.friends,
      groups: !!f.chat_groups,
      room: !!f.chat_room,
      voice: !!f.voice,
      languages: !!f.languages,
    }
  } catch (e) {
    if (e && typeof e === 'object' && 'status' in e && (e as { status: number }).status === 401) return null
    throw e
  }
}

function Frame({ children }: { children: React.ReactNode }) {
  return <div className="grid min-h-svh place-items-center bg-background p-6 text-center text-foreground">{children}</div>
}

function SignIn({ onToken, expired }: { onToken: (t: string) => void; expired: boolean }) {
  const { t } = useI18n()
  const [started, setStarted] = useState<DeviceStart | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    if (!started) return
    let cancelled = false
    void waitForToken(started, () => cancelled)
      .then(onToken)
      .catch((e: unknown) => !cancelled && (setError(e instanceof Error ? e.message : String(e)), setStarted(null)))
    return () => {
      cancelled = true
    }
  }, [started, onToken])
  return (
    <Frame>
      <div className="kryo-radius grid w-full max-w-md gap-4 border border-border bg-card p-6 text-left">
        <div className="grid gap-1">
          <Label>{t('chat.web.title')}</Label>
          <p className="text-xl font-bold">{t('chat.web.heading')}</p>
        </div>
        {expired ? <p className="text-sm text-foreground">{t('chat.web.expired')}</p> : null}
        <p className="text-sm text-muted-foreground">{t('chat.web.safety')}</p>
        {started ? (
          <div className="grid gap-3">
            <p className="text-sm">{t('chat.web.approveHere')}</p>
            <code className="kryo-radius border border-border bg-background p-3 text-center font-mono text-2xl tracking-[0.3em]">
              {started.user_code}
            </code>
            <a href={started.verification_uri_complete} target="_blank" rel="noreferrer" className="inline-flex">
              <Button variant="primary">
                {t('chat.web.openToApprove')} <ArrowUpRight className="size-3" aria-hidden />
              </Button>
            </a>
            <p className="text-xs text-muted-foreground">{t('chat.web.waitingApprove')}</p>
          </div>
        ) : (
          <Button
            variant="primary"
            onClick={() => {
              setError(null)
              void startSignIn()
                .then(setStarted)
                .catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)))
            }}
          >
            <Lock className="size-3" aria-hidden /> {t('chat.web.signIn')}
          </Button>
        )}
        {error ? <p className="text-xs text-destructive">{error}</p> : null}
        <MachineNote className="border-t border-border pt-3" />
      </div>
    </Frame>
  )
}

/**
 * Signing in inside kryo.to's panel: the site shows its own Turn on chat
 * button and approves the code itself, so here there is only the wait.
 */
function EmbeddedSignIn({ onToken, expired }: { onToken: (t: string) => void; expired: boolean }) {
  const { t } = useI18n()
  const [error, setError] = useState<string | null>(null)
  const busy = useRef(false)
  useEffect(() => {
    // `expired`: chat was on and its sign-in ran out, so the panel can start
    // a new one by itself from the reader's kryo.to session (KB-0409).
    toSite({ type: 'state', state: 'signin', detail: expired ? 'expired' : undefined })
    let cancelled = false
    const stop = fromSite((m) => {
      if (m.type !== 'signin-start' || busy.current) return
      busy.current = true
      setError(null)
      toSite({ type: 'state', state: 'waiting' })
      void startSignIn()
        .then((s) => {
          toSite({ type: 'signin-code', code: s.user_code })
          return waitForToken(s, () => cancelled)
        })
        .then(onToken)
        .catch((e: unknown) => {
          const text = e instanceof Error ? e.message : String(e)
          setError(text)
          toSite({ type: 'state', state: 'signin', detail: text })
        })
        .finally(() => (busy.current = false))
    })
    return () => {
      cancelled = true
      stop()
    }
  }, [onToken, expired])
  return (
    <Frame>
      <p className="text-xs text-muted-foreground">{error ?? t('chat.web.waitingSite')}</p>
    </Frame>
  )
}

/** Another tab already runs chat in this browser. */
function Elsewhere({ onTake, inCall }: { onTake: () => void; inCall: boolean }) {
  const { t } = useI18n()
  const moved = (() => {
    try {
      return sessionStorage.getItem('kryo.chat.moved') === '1'
    } catch {
      return false
    }
  })()
  return (
    <Frame>
      <div className="grid max-w-sm justify-items-center gap-3">
        <MonitorSmartphone className="size-6 text-muted-foreground" aria-hidden />
        <p className="text-sm font-bold">{inCall ? t('chat.web.elsewhereCall') : moved ? t('chat.web.elsewhereMoved') : t('chat.web.elsewhereOpen')}</p>
        <p className="text-xs text-muted-foreground">
          {inCall ? t('chat.web.elsewhereCallNote') : t('chat.web.elsewhereNote')}
        </p>
        <Button variant="primary" onClick={onTake}>
          {inCall ? t('chat.web.useHereAnyway') : t('chat.web.useHere')}
        </Button>
      </div>
    </Frame>
  )
}

/** One backend (one gateway connection) per sign-in, StrictMode or not. */
let installed: string | null = null
function install(token: string, userId: string, onSignedOut: () => void) {
  if (installed === `${userId}:${token}`) return
  installed = `${userId}:${token}`
  useWebBackend(createBackend(token, userId, onSignedOut))
}

function Chat({ me, token, onSignedOut }: { me: Me; token: string; onSignedOut: () => void }) {
  install(token, me.id, onSignedOut)
  const { t } = useI18n()
  const friends = useFriends()
  const person = (id: string) => friends?.friends.find((x) => x.id === id) ?? friends?.messageRequests.accepted.find((x) => x.id === id) ?? friends?.messageRequests.incoming.find((x) => x.id === id)
  const nameOf = (id: string) => {
    const f = person(id)
    return f ? friendName(f) : t('chat.web.someone')
  }
  const avatarOf = (id: string) => person(id)?.avatarUrl ?? null
  const usernameOf = (id: string) => person(id)?.username ?? null
  const [chatWith, setChatWith] = useState<{ username: string; at: number } | null>(null)
  const open = useCallback((path: string) => (EMBEDDED ? toSite({ type: 'navigate', path }) : window.open(`${API_BASE}${path}`, '_blank', 'noopener')), [])

  useEffect(() => (EMBEDDED ? fromSite((m) => m.type === 'open' && setChatWith({ username: m.username, at: Date.now() })) : undefined), [])
  useEffect(() => {
    const onStore = (e: Event) => {
      const path = (e as CustomEvent<string>).detail
      if (typeof path === 'string' && path.startsWith('/')) open(path)
    }
    window.addEventListener(OPEN_STORE_EVENT, onStore)
    return () => window.removeEventListener(OPEN_STORE_EVENT, onStore)
  }, [open])

  const page = (
    <FriendsPage
      account={me}
      onProfile={() => open(`/user/${encodeURIComponent(me.username)}`)}
      onWeb={open}
      chatWith={chatWith}
      onJoinInvite={(inv) => open(`/game/${encodeURIComponent(inv.slug)}`)}
      list={EMBEDDED ? 'chats' : 'friends'}
    />
  )
  if (EMBEDDED) {
    return (
      <div className="flex h-svh flex-col bg-background text-foreground">
        <SiteBridge nameOf={nameOf} />
        {page}
        {me.voice ? <CallOverlay nameOf={nameOf} avatarOf={avatarOf} usernameOf={usernameOf} /> : null}
      </div>
    )
  }
  return (
    <div className="flex h-svh flex-col bg-background text-foreground">
      <header className="flex items-center justify-between gap-3 border-b border-border px-4 py-2">
        <span className="flex items-center gap-2 text-xs uppercase tracking-[0.2em] text-muted-foreground">
          <Lock className="size-3" aria-hidden /> {t('chat.web.title')}
        </span>
        <div className="flex items-center gap-2">
          <a href={API_BASE} className="inline-flex">
            <Button size="sm" variant="ghost">
              kryo.to <ArrowUpRight className="size-3" aria-hidden />
            </Button>
          </a>
          <Button
            size="sm"
            onClick={async () => {
              const store = await Store.open()
              await store.del('token')
              onSignedOut()
            }}
            title={t('chat.web.signOutHint')}
          >
            <LogOut className="size-3" aria-hidden /> {t('chat.web.signOut')}
          </Button>
        </div>
      </header>
      <MachineNote />
      {page}
      {me.voice ? <CallOverlay nameOf={nameOf} avatarOf={avatarOf} usernameOf={usernameOf} /> : null}
    </div>
  )
}

/**
 * On chat.kryo.to itself, a language shown machine translated says so once, as
 * kryo.to and the apps do under their language setting. Inside kryo.to's panel
 * the site around it already says it.
 */
function MachineNote({ className = 'border-b border-border px-4 py-1.5' }: { className?: string }) {
  const { t, machine, language, enabled } = useI18n()
  if (!enabled || !machine.includes(language)) return null
  return <p className={`${className} text-xs text-muted-foreground`}>{t('settings.language.machineNote')}</p>
}

/**
 * What kryo.to's panel needs from the chat: the counts for its badges, who
 * just wrote (for its notice, never what), the call for its call bar, and the
 * call buttons pressed there.
 */
function SiteBridge({ nameOf }: { nameOf: (id: string) => string }) {
  const badge = useSocialBadge()
  useEffect(() => toSite({ type: 'badge', unread: badge.unread, messageRequests: badge.messageRequests }), [badge.unread, badge.messageRequests])
  const names = useRef(nameOf)
  names.current = nameOf
  useEffect(() => {
    toSite({ type: 'state', state: 'ready' })
    const stops = [
      on<ChatMessage>('chat-message', (m) => {
        if (!m.outgoing && m.senderUser) toSite({ type: 'message', from: names.current(m.senderUser), peer: m.senderUser })
      }),
    ]
    const offCall = onCall((c) =>
      toSite({
        type: 'call',
        phase: c.phase,
        peer: 'peer' in c ? c.peer : '',
        name: 'peer' in c ? names.current(c.peer) : '',
        since: c.phase === 'active' ? c.since : null,
        muted: c.muted,
        deafened: c.deafened,
        reason: c.phase === 'ended' ? c.reason : null,
        reconnecting: c.phase === 'active' && c.reconnecting,
      }),
    )
    const offSite = fromSite((m) => {
      if (m.type !== 'call') return
      if (m.action === 'accept') void accept()
      else if (m.action === 'decline') decline()
      else if (m.action === 'hangup') hangUp()
      else if (m.action === 'mute') toggleMute()
      else if (m.action === 'deafen') toggleDeafen()
    })
    return () => {
      stops.forEach((p) => void p.then((f) => f()))
      offCall()
      offSite()
    }
  }, [])
  return null
}

function App() {
  const [token, setToken] = useState<string | null | undefined>(undefined)
  const [me, setMe] = useState<Me | null | undefined>(undefined)
  const [error, setError] = useState<string | null>(null)
  /** A stored chat sign-in kryo.to no longer knows: it ran out (KB-0409). */
  const [expired, setExpired] = useState(false)
  const [lock, setLock] = useState<'pending' | 'held' | 'elsewhere'>('pending')
  const [busyElsewhere, setBusyElsewhere] = useState(false)
  /** Inside kryo.to's panel: the language kryo.to's page is drawn in, as the site says with its look. */
  const [siteLanguage, setSiteLanguage] = useState<string | null>(null)
  // Other tabs ask before taking chat over; they must not end a call here.
  useEffect(() => onCall((c) => setEngineInCall(c.phase !== 'idle' && c.phase !== 'ended')), [])
  // In use: the tab is in front and someone touched chat in the last two
  // minutes (inside kryo.to the frame only sees its own clicks and keys).
  useEffect(() => {
    let touched = 0
    const touch = () => (touched = Date.now())
    const events = ['pointerdown', 'keydown', 'wheel'] as const
    events.forEach((e) => window.addEventListener(e, touch, { passive: true }))
    const stop = startActiveBeacon(() => document.visibilityState === 'visible' && (EMBEDDED || document.hasFocus()) && Date.now() - touched < 120_000)
    return () => {
      stop()
      events.forEach((e) => window.removeEventListener(e, touch))
    }
  }, [])
  useEffect(() => {
    void Store.open()
      .then((s) => s.get<string>('token'))
      .then((t) => setToken(t ?? null))
      .catch(() => setToken(null))
  }, [])
  useEffect(() => {
    if (!token) return
    // A new token can be another account: the last one's answer, or its
    // account, never stands for it (KB-0309).
    let current = true
    setMe(undefined)
    setError(null)
    // kryo.to busy or out of reach (a 429, a 5xx, offline after sleep) is
    // not a sign-out: asked again, waiting longer each time, with the same
    // sign-in. Only kryo.to saying it does not know the sign-in ends it.
    let wait = 2000
    let timer: ReturnType<typeof setTimeout> | undefined
    const ask = () =>
      void loadMe(token)
        .then((m) => {
          if (!current) return
          setError(null)
          if (!m) {
            setExpired(true)
            setToken(null)
          } else setMe(m)
        })
        .catch(() => {
          if (!current) return
          setMe(undefined)
          timer = setTimeout(ask, wait + Math.random() * wait * 0.25)
          wait = Math.min(wait * 2, 60_000)
        })
    ask()
    return () => {
      current = false
      if (timer) clearTimeout(timer)
    }
  }, [token])
  const ready = !!(token && me && !me.anonymous && me.web && me.chat && me.friends && !(EXPECTED_USER && me.id !== EXPECTED_USER))
  useEffect(() => {
    if (!ready) return
    let alive = true
    const got = () => {
      if (!alive) return
      setLock('held')
      try {
        sessionStorage.removeItem('kryo.chat.moved')
      } catch {
        /* only changes the wording */
      }
    }
    void holdEngineLock('try').then((held) => {
      if (held) return got()
      if (alive) setLock('elsewhere')
      // In kryo.to's panel: take over by itself when the tab with chat closes.
      if (EMBEDDED) void holdEngineLock('wait').then((h) => h && got())
    })
    return () => {
      alive = false
    }
  }, [ready])
  const take = () => void holdEngineLock('steal').then((held) => held && setLock('held'))
  // In kryo.to's panel: opening it here means using chat here.
  const takeRef = useRef(take)
  takeRef.current = take
  const lockRef = useRef(lock)
  lockRef.current = lock
  useEffect(
    () =>
      fromSite((m) => {
        if (m.type === 'look') {
          applyLook({ theme: m.look.theme, palette: m.look.palette as never, radius: m.look.radius as never, font: m.look.font === 'mono' ? 'mono' : 'teletext', season: m.look.season, reducedMotion: m.look.motion === 'reduced', classicIcons: m.look.icons ? m.look.icons === 'classic' : undefined, design: m.look.design === 'classic' ? 'classic' : 'shelf', density: m.look.density === 'compact' ? 'compact' : 'comfortable', contrast: m.look.contrast === 'more' ? 'more' : 'standard', transparency: m.look.transparency === 'solid' ? 'solid' : 'glass' })
          // Text size: the frame zooms itself (styles/shelf.css), except where
          // the app around kryo.to zooms everything already (Kryoto Desktop).
          const size = m.look.textSize
          if ((size === '90' || size === '112' || size === '125') && m.look.client !== 'desktop') document.documentElement.dataset.textSize = size
          else delete document.documentElement.dataset.textSize
        }
        if (m.type === 'look' && m.look.language !== undefined) setSiteLanguage(languageInfo(m.look.language)?.code ?? null)
        // Never by itself while the other tab is in a call: that would cut it off.
        if (m.type === 'focus' && lockRef.current === 'elsewhere') void callElsewhere().then((busy) => (busy ? setBusyElsewhere(true) : takeRef.current()))
      }),
    [],
  )
  const signedOut = useMemo(() => () => window.location.reload(), [])
  const save = useMemo(
    () => (t: string) => {
      void Store.open()
        .then((s) => s.set('token', t))
        .then(() => setToken(t))
    },
    [],
  )

  const state =
    error ? 'unavailable'
    : token === undefined || (token && me === undefined) ? 'loading'
    : !token || !me ? 'signin'
    : me.anonymous ? 'anonymous'
    : EXPECTED_USER && me.id !== EXPECTED_USER ? 'other-account'
    : !me.web || !me.chat || !me.friends ? 'unavailable'
    : lock === 'elsewhere' ? 'elsewhere'
    : lock === 'pending' ? 'loading'
    : 'ready'
  useEffect(() => {
    if (state !== 'signin' && state !== 'ready') toSite({ type: 'state', state, detail: state === 'other-account' ? me?.username : (error ?? undefined) })
  }, [state, me, error])

  // Kryoto's language: kryo.to's choice, never one of the chat's own. Inside its
  // panel, the language kryo.to's page is drawn in; on chat.kryo.to, the choice
  // kryo.to keeps for all of kryo.to (lib/i18n/choice.ts there), else the
  // device's language when kryo.to offers it. Only for an account with the
  // `languages` flag; before the account is known, only when there is a choice.
  const chosen = EMBEDDED ? siteLanguage : sharedLanguageChoice()
  const web = useMemo<WebLanguage>(
    () => ({ enabled: me ? !!me.languages : !!chosen, choice: chosen ?? (EMBEDDED ? null : 'device'), apiBase: API_BASE }),
    [me, chosen],
  )

  return (
    <I18nProvider web={web}>
      {state === 'signin' ? (
        EMBEDDED ? <EmbeddedSignIn onToken={save} expired={expired} /> : <SignIn onToken={save} expired={expired} />
      ) : state === 'elsewhere' ? (
        <Elsewhere onTake={take} inCall={busyElsewhere} />
      ) : state === 'ready' ? (
        <Chat me={me!} token={token!} onSignedOut={signedOut} />
      ) : (
        <Notice state={state} error={error} username={me?.username ?? ''} onSignedOut={signedOut} />
      )}
    </I18nProvider>
  )
}

/** The choice kryo.to keeps for all of kryo.to (its `kryo-lang` cookie), when it names a language. */
function sharedLanguageChoice(): string | null {
  const match = document.cookie.split('; ').find((part) => part.startsWith(`${LANGUAGE_COOKIE}=`))
  try {
    return languageInfo(match ? decodeURIComponent(match.slice(LANGUAGE_COOKIE.length + 1)) : null)?.code ?? null
  } catch {
    return null
  }
}

function Notice({ state, error, username, onSignedOut }: { state: 'unavailable' | 'loading' | 'anonymous' | 'other-account'; error: string | null; username: string; onSignedOut: () => void }) {
  const { t } = useI18n()
  if (state === 'unavailable') return <Frame><p className="max-w-sm text-sm text-muted-foreground">{error ?? t('chat.web.unavailable')}</p></Frame>
  if (state === 'loading') return <Frame><Busy className="size-5 text-muted-foreground" label={t('chat.web.loading')} /></Frame>
  if (state === 'anonymous') return <Frame><p className="max-w-sm text-sm">{t('chat.web.anonymous')}</p></Frame>
  return (
    <Frame>
      <div className="grid max-w-sm justify-items-center gap-3">
        <p className="text-sm">{t('chat.web.otherAccount', { username })}</p>
        <Button
          onClick={async () => {
            const store = await Store.open()
            await store.del('token')
            onSignedOut()
          }}
        >
          <LogOut className="size-3" aria-hidden /> {t('chat.web.signOutHere')}
        </Button>
      </div>
    </Frame>
  )
}

document.documentElement.dataset.window = EMBEDDED ? 'embed' : 'web'
// Design and Shelf's options before the first frame; kryo.to sends its own as soon as it frames this page.
document.documentElement.dataset.frame = 'chat'
stampStoredLook()
watchImageStates()
createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
)
