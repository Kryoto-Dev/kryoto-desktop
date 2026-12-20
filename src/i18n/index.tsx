import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { call, isTauri, on } from '@/lib/bridge'
import { catalogApiUrl } from '@/lib/endpoint'
import { useAccount } from '@/hooks/useAccount'
import { createTranslator, type Catalog, type Part, type Translator, type Vars } from './core'
import { DEFAULT_LANGUAGE, PSEUDO, languageInfo } from './languages'
import { pickLanguage, storeLanguage, storeLanguageStep, type LanguageChoice } from './pick'

export type { LanguageChoice }

// Kryoto's language in Kryoto Desktop: the language of the app itself (menus,
// pages, dialogs), not the one games start in (Settings > Running games >
// Game language, lib/game-languages.ts). It never changes what people wrote or
// a game's title.
//
// core.ts, languages.ts and messages/ are copies of kryo.to's (`pnpm sync:i18n`
// there; `pnpm check:i18n` there fails on a drifted copy): edit them in kryo.to.
// This file is Desktop's own.
//
// Which language (pick.ts, tested there):
//   - With the account's `languages` flag off: English, whatever was chosen.
//   - "Follow kryo.to" (the default): the language the Store page is drawn in,
//     which is the account's choice on kryo.to (it reports its <html lang> with
//     its look, lib.rs BROWSER_STATE_SCRIPT), so a choice made in any app
//     reaches this one with nothing to set here.
//   - "Use this device's language": the system's language, when staff have
//     opened it to players (else English).
//   - A language picked here: this PC only.
// Whatever is picked, the Store's pages are drawn in the same language as the
// app: one picked here (or the device's) is told to kryo.to's page, which keeps
// it for this PC over the account's (useStoreLanguage below, lib.rs
// `store_set_language`, kryo.to lib/i18n/choice.ts).
// Only approved words exist: the English is bundled, and a language's approved
// words come from kryo.to (/api/i18n/apps/<lang>) and are kept for offline.
//
// The web chat (chat.kryo.to, src/web/main.tsx) has no Store and no account
// hook: it passes `web` instead, with the account's flag and the language to
// draw in (kryo.to's own page language inside its panel; on its own, the
// choice kryo.to keeps for all of kryo.to or the account's, else the device's).

const english = import.meta.glob<Catalog>('./messages/en/*.json', { eager: true, import: 'default' })
const ENGLISH: Catalog = Object.assign({}, ...Object.values(english))
const reviewed = import.meta.glob<Catalog>('./messages/*.json', { eager: true, import: 'default' })
const FILES: Record<string, Catalog> = Object.fromEntries(
  Object.entries(reviewed).map(([path, catalog]) => [path.replace(/^.*\/(.+)\.json$/, '$1'), catalog]),
)

// Machine translations (kryo.to's messages/apps/drafts), one chunk per language,
// loaded only for a language kryo.to shows machine translated: works offline.
const DRAFTS = import.meta.glob<Catalog>('./messages/drafts/*.json', { import: 'default' })
const draftOf = (lang: string) => DRAFTS[`./messages/drafts/${lang}.json`]

const CHOICE = 'kryoto.language'
const SITE = 'kryoto.language.site'
const OFFERED = 'kryoto.language.offered'
const MACHINE = 'kryoto.language.machine'
const WORDS = 'kryoto.language.words.'

function readStored(key: string): string | null {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}

function store(key: string, value: string | null) {
  try {
    if (value === null) localStorage.removeItem(key)
    else localStorage.setItem(key, value)
  } catch {
    /* remembered for this run only */
  }
}

export function readLanguageChoice(): LanguageChoice {
  const v = readStored(CHOICE)
  return v === 'device' || (v && languageInfo(v)) ? v : 'account'
}

type Context = Translator & {
  choice: LanguageChoice
  /** The language kryo.to is drawn in, when the Store has said. */
  siteLanguage: string | null
  /** The languages staff have opened to players, English first. */
  offered: string[]
  /** The offered languages staff offer machine translated (labelled, with a link to improve them). */
  machine: string[]
  /** The account's `languages` flag. */
  enabled: boolean
  setChoice: (choice: LanguageChoice) => void
}

const ENGLISH_T = createTranslator(DEFAULT_LANGUAGE, null, ENGLISH)
const I18n = createContext<Context>({
  ...ENGLISH_T,
  choice: 'account',
  siteLanguage: null,
  offered: [DEFAULT_LANGUAGE],
  machine: [],
  enabled: false,
  setChoice: () => {},
})

function readJson<T>(key: string): T | null {
  try {
    return JSON.parse(readStored(key) ?? 'null') as T | null
  } catch {
    return null
  }
}

/** The web chat's own say (see above): `choice` is a language code, 'device', or null for English. */
export type WebLanguage = { enabled: boolean; choice: LanguageChoice | null; apiBase: string }

export function I18nProvider({ children, web }: { children: ReactNode; web?: WebLanguage }) {
  return web ? <WebLanguageProvider web={web}>{children}</WebLanguageProvider> : <AppLanguageProvider>{children}</AppLanguageProvider>
}

/**
 * The web chat: no account hook and no Store to listen to (both would start
 * the browser preview's stand-in backend there), only what `web` says. It keeps
 * no choice of its own.
 */
function WebLanguageProvider({ children, web }: { children: ReactNode; web: WebLanguage }) {
  return (
    <Words enabled={web.enabled} choice={web.choice ?? DEFAULT_LANGUAGE} siteLanguage={null} web={web} setChoice={() => {}}>
      {children}
    </Words>
  )
}

function AppLanguageProvider({ children }: { children: ReactNode }) {
  const account = useAccount()
  const enabled = Boolean(account && !account.guest && account.languages)
  const [choice, setChoiceState] = useState<LanguageChoice>(readLanguageChoice)
  const [siteLanguage, setSiteLanguage] = useState<string | null>(() => {
    const v = readStored(SITE)
    return v && languageInfo(v) ? v : null
  })

  // The Store page reports the site's language with its look.
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<{ language?: string | null }>('catalog-appearance', (value) => {
      const lang = value?.language
      if (cancelled || !lang || !languageInfo(lang)) return
      setSiteLanguage(lang)
      store(SITE, lang)
    })
      .then((fn) => {
        if (cancelled) fn()
        else stop = fn
      })
      .catch(() => {})
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])

  const setChoice = useCallback((next: LanguageChoice) => {
    store(CHOICE, next === 'account' ? null : next)
    setChoiceState(next)
  }, [])

  return (
    <Words enabled={enabled} known={account !== undefined} choice={choice} siteLanguage={siteLanguage} setChoice={setChoice}>
      {children}
    </Words>
  )
}

/**
 * The Store's pages are drawn in the app's language. Following kryo.to that is
 * already so. With a language picked for this PC (or the device's), kryo.to's
 * page is told (lib.rs `store_set_language`) and keeps it over the account's;
 * back on "Follow kryo.to" it is told that too. The page says what it keeps
 * with its look (`languageApp`), so it is told again when it lost it, and a
 * language picked on the page itself puts this app back on "Follow kryo.to"
 * (pick.ts `storeLanguageStep`). Not before it is known who is signed in: a
 * start would take the PC's language off the page and put it back.
 */
function useStoreLanguage(active: boolean, wanted: string | null, setChoice: (next: LanguageChoice) => void) {
  const state = useRef<{ wanted: string | null; sent: string | null | undefined; kept: string | null | undefined }>({ wanted, sent: undefined, kept: undefined })
  state.current.wanted = wanted
  const step = useCallback(() => {
    const now = state.current
    const todo = storeLanguageStep(now)
    if (todo === 'follow') setChoice('account')
    if (todo !== 'push') return
    const language = now.wanted
    // False while the Store is on another site: asked again at its next report.
    void call<boolean>('store_set_language', { language })
      .then((took) => {
        if (took) state.current.sent = language
      })
      .catch(() => {})
  }, [setChoice])
  useEffect(() => {
    if (active && isTauri()) step()
  }, [active, wanted, step])
  useEffect(() => {
    if (!active || !isTauri()) return
    let stop: (() => void) | undefined
    let cancelled = false
    void on<{ languageApp?: string | null }>('catalog-appearance', (value) => {
      if (cancelled) return
      state.current.kept = value?.languageApp ?? null
      step()
    })
      .then((fn) => {
        if (cancelled) fn()
        else stop = fn
      })
      .catch(() => {})
    return () => {
      cancelled = true
      stop?.()
    }
  }, [active, step])
}

/** The words for the language picked from what the provider above says. */
function Words({ children, enabled, known = false, choice, siteLanguage, web, setChoice }: { children: ReactNode; enabled: boolean; /** Whether it is known who is signed in (the app only). */ known?: boolean; choice: LanguageChoice; siteLanguage: string | null; web?: WebLanguage; setChoice: (next: LanguageChoice) => void }) {
  const [offered, setOffered] = useState<string[]>(() => readJson<string[]>(OFFERED) ?? [DEFAULT_LANGUAGE])
  const [machine, setMachine] = useState<string[]>(() => readJson<string[]>(MACHINE) ?? [])

  const language = pickLanguage({
    enabled,
    choice,
    siteLanguage,
    deviceLanguages: typeof navigator === 'undefined' ? [] : navigator.languages?.length ? navigator.languages : [navigator.language],
    offered,
  })

  // The Store's pages in the same language as the app (not the web chat, which has no Store).
  useStoreLanguage(!web && known, storeLanguage({ enabled, choice, language }), setChoice)

  // Approved words for the language, kept for offline; and which languages are open.
  const [words, setWords] = useState<Catalog | null>(() => readJson<Catalog>(WORDS + language))
  useEffect(() => {
    if (!enabled) return
    setWords(language === DEFAULT_LANGUAGE ? null : readJson<Catalog>(WORDS + language))
    let active = true
    const lang = language === PSEUDO.code ? DEFAULT_LANGUAGE : language
    void (web ? Promise.resolve(`${web.apiBase.replace(/\/+$/, '')}/api/i18n/apps/${encodeURIComponent(lang)}`) : catalogApiUrl(`/api/i18n/apps/${encodeURIComponent(lang)}`))
      .then((url) => fetch(url, web ? { credentials: 'omit' } : undefined))
      .then((r) => (r.ok ? r.json() : null))
      .then((data: { messages?: Catalog; offered?: string[]; machine?: string[] } | null) => {
        if (!active || !data) return
        if (Array.isArray(data.offered) && data.offered.length) {
          setOffered(data.offered)
          store(OFFERED, JSON.stringify(data.offered))
        }
        if (Array.isArray(data.machine)) {
          setMachine(data.machine)
          store(MACHINE, JSON.stringify(data.machine))
        }
        if (lang !== DEFAULT_LANGUAGE && data.messages) {
          setWords(data.messages)
          store(WORDS + lang, JSON.stringify(data.messages))
        }
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [language, enabled, web?.apiBase])

  const mirrored = Boolean(web)
  useEffect(() => {
    document.documentElement.lang = language
    // The web chat follows kryo.to's page, which is mirrored for a right-to-left language.
    if (mirrored) document.documentElement.dir = languageInfo(language)?.dir ?? 'ltr'
  }, [language, mirrored])

  const [draft, setDraft] = useState<{ lang: string; messages: Catalog } | null>(null)
  const isMachine = enabled && machine.includes(language)
  useEffect(() => {
    const load = isMachine ? draftOf(language) : undefined
    if (!load) return
    let active = true
    void load()
      .then((messages) => {
        if (active) setDraft({ lang: language, messages })
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [isMachine, language])

  const value = useMemo<Context>(() => {
    const machineWords = isMachine && draft?.lang === language ? draft.messages : {}
    const messages = language === DEFAULT_LANGUAGE ? null : { ...machineWords, ...(FILES[language] ?? {}), ...(words ?? {}) }
    const translator = language === DEFAULT_LANGUAGE ? ENGLISH_T : createTranslator(language, messages, ENGLISH)
    return {
      ...translator,
      choice,
      siteLanguage,
      offered,
      machine,
      enabled,
      setChoice,
    }
  }, [language, words, choice, siteLanguage, offered, machine, enabled, isMachine, draft, setChoice])

  return <I18n.Provider value={value}>{children}</I18n.Provider>
}

/** The translator and the language setting: `const { t } = useI18n()`. */
export function useI18n() {
  return useContext(I18n)
}

/** Just `t`. */
export function useT(): Translator['t'] {
  return useContext(I18n).t
}

type Tags = Record<string, (children: ReactNode) => ReactNode>

function draw(parts: Part[], tags: Tags): ReactNode[] {
  return parts.map((part, i) => {
    if (typeof part === 'string') return <span key={i}>{part}</span>
    const children = draw(part.children, tags)
    const render = tags[part.tag]
    return <span key={i}>{render ? render(children) : children}</span>
  })
}

/** A message with marked pieces drawn as elements: `<T k="..." tags={{ b: (c) => <b>{c}</b> }} />`. */
export function T({ k, vars, tags = {} }: { k: string; vars?: Vars; tags?: Tags }) {
  const { parts } = useContext(I18n)
  return <>{draw(parts(k, vars), tags)}</>
}
