import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { on } from '@/lib/bridge'
import { catalogApiUrl } from '@/lib/endpoint'
import { useAccount } from '@/hooks/useAccount'
import { createTranslator, type Catalog, type Part, type Translator, type Vars } from './core'
import { DEFAULT_LANGUAGE, PSEUDO, languageInfo } from './languages'
import { pickLanguage, type LanguageChoice } from './pick'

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
// Only approved words exist: the English is bundled, and a language's approved
// words come from kryo.to (/api/i18n/apps/<lang>) and are kept for offline.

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

export function I18nProvider({ children }: { children: ReactNode }) {
  const account = useAccount()
  const enabled = Boolean(account && !account.guest && account.languages)
  const [choice, setChoiceState] = useState<LanguageChoice>(readLanguageChoice)
  const [siteLanguage, setSiteLanguage] = useState<string | null>(() => {
    const v = readStored(SITE)
    return v && languageInfo(v) ? v : null
  })
  const [offered, setOffered] = useState<string[]>(() => readJson<string[]>(OFFERED) ?? [DEFAULT_LANGUAGE])
  const [machine, setMachine] = useState<string[]>(() => readJson<string[]>(MACHINE) ?? [])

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

  const language = pickLanguage({
    enabled,
    choice,
    siteLanguage,
    deviceLanguages: typeof navigator === 'undefined' ? [] : navigator.languages?.length ? navigator.languages : [navigator.language],
    offered,
  })

  // Approved words for the language, kept for offline; and which languages are open.
  const [words, setWords] = useState<Catalog | null>(() => readJson<Catalog>(WORDS + language))
  useEffect(() => {
    if (!enabled) return
    setWords(language === DEFAULT_LANGUAGE ? null : readJson<Catalog>(WORDS + language))
    let active = true
    const lang = language === PSEUDO.code ? DEFAULT_LANGUAGE : language
    void catalogApiUrl(`/api/i18n/apps/${encodeURIComponent(lang)}`)
      .then((url) => fetch(url))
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
  }, [language, enabled])

  useEffect(() => {
    document.documentElement.lang = language
  }, [language])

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
      setChoice: (next: LanguageChoice) => {
        store(CHOICE, next === 'account' ? null : next)
        setChoiceState(next)
      },
    }
  }, [language, words, choice, siteLanguage, offered, machine, enabled, isMachine, draft])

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
