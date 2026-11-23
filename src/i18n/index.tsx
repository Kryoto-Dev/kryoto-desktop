import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { on } from '@/lib/bridge'
import { catalogApiUrl } from '@/lib/endpoint'
import { completeness, createTranslator, mergeCatalogs, type Catalog, type Translator, type Vars } from './core'
import { DEFAULT_LANGUAGE, LANGUAGES, LISTED_AT, PSEUDO, languageInfo, matchAcceptLanguage } from './languages'

// Kryoto's language in Kryoto Desktop: the language of the app itself (menus,
// pages, dialogs), not the one games start in (Settings > Games, game-languages.ts).
//
// core.ts, languages.ts and messages/*.json are copies of kryo.to's
// (`pnpm sync:i18n` there): edit them in kryo.to. This file is Desktop's own.
//
// Which language: by default the same as kryo.to, read from the Store page
// (its <html lang>), so the account's choice on the site reaches the app with
// nothing to set here. A language picked in Settings > Kryoto's language
// overrides that on this PC only. The words come with the app; ones saved on
// the site's translator page since are fetched at start and kept for offline.

const files = import.meta.glob<Catalog>('./messages/*.json', { eager: true, import: 'default' })
const FILES: Record<string, Catalog> = Object.fromEntries(
  Object.entries(files).map(([path, catalog]) => [path.replace(/^.*\/(.+)\.json$/, '$1'), catalog]),
)
const ENGLISH: Catalog = FILES[DEFAULT_LANGUAGE] ?? {}

const CHOICE = 'kryoto.language'
const SITE = 'kryoto.language.site'
const WORDS = 'kryoto.language.words.'

/** 'site' (follow kryo.to) or a language code chosen on this PC. */
export function readLanguageChoice(): string {
  try {
    const v = localStorage.getItem(CHOICE)
    return v && languageInfo(v) ? v : 'site'
  } catch {
    return 'site'
  }
}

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

/** The languages the apps are complete enough in to offer, English first. */
export function offeredLanguages(extra: Record<string, Catalog> = {}): string[] {
  return LANGUAGES.filter((l) => l.dir === 'ltr')
    .filter((l) => completeness(ENGLISH, mergeCatalogs(FILES[l.code] ?? null, extra[l.code] ?? null), l.code) >= LISTED_AT)
    .map((l) => l.code)
}

type Context = Translator & {
  /** 'site' or this PC's own choice. */
  choice: string
  /** kryo.to's language, when the Store has said. */
  siteLanguage: string | null
  setChoice: (choice: string) => void
}

const ENGLISH_T = createTranslator(DEFAULT_LANGUAGE, null, ENGLISH)
const I18n = createContext<Context>({ ...ENGLISH_T, choice: 'site', siteLanguage: null, setChoice: () => {} })

export function I18nProvider({ children }: { children: ReactNode }) {
  const [choice, setChoiceState] = useState(readLanguageChoice)
  const [siteLanguage, setSiteLanguage] = useState<string | null>(() => {
    const v = readStored(SITE)
    return v && languageInfo(v) ? v : null
  })

  // The Store page reports kryo.to's language with its look (lib.rs, reportAppearance).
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

  const language =
    choice !== 'site'
      ? choice
      : siteLanguage ?? matchAcceptLanguage(navigator.languages?.join(',') || navigator.language, offeredLanguages()) ?? DEFAULT_LANGUAGE

  // Words saved on the translator page since this build: kept for offline.
  const [saved, setSaved] = useState<Catalog | null>(() => {
    try {
      return JSON.parse(readStored(WORDS + language) ?? 'null') as Catalog | null
    } catch {
      return null
    }
  })
  useEffect(() => {
    if (language === DEFAULT_LANGUAGE || language === PSEUDO.code) return
    try {
      setSaved(JSON.parse(readStored(WORDS + language) ?? 'null') as Catalog | null)
    } catch {
      setSaved(null)
    }
    let active = true
    void catalogApiUrl(`/api/i18n/apps/${encodeURIComponent(language)}`)
      .then((url) => fetch(url))
      .then((r) => (r.ok ? r.json() : null))
      .then((data: { messages?: Catalog } | null) => {
        if (!active || !data?.messages) return
        setSaved(data.messages)
        store(WORDS + language, JSON.stringify(data.messages))
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [language])

  useEffect(() => {
    document.documentElement.lang = language
  }, [language])

  const value = useMemo<Context>(() => {
    const messages = language === DEFAULT_LANGUAGE ? null : mergeCatalogs(FILES[language] ?? null, saved)
    const translator = language === DEFAULT_LANGUAGE ? ENGLISH_T : createTranslator(language, messages, ENGLISH)
    return {
      ...translator,
      choice,
      siteLanguage,
      setChoice: (next: string) => {
        store(CHOICE, next === 'site' ? null : next)
        setChoiceState(next)
      },
    }
  }, [language, saved, choice, siteLanguage])

  return <I18n.Provider value={value}>{children}</I18n.Provider>
}

export function useI18n() {
  return useContext(I18n)
}

export function useT(): Translator['t'] {
  return useContext(I18n).t
}

/** A message with marked pieces drawn as elements: `<T k="..." tags={{ b: (c) => <b>{c}</b> }} />`. */
export function T({ k, vars, tags = {} }: { k: string; vars?: Vars; tags?: Record<string, (children: ReactNode) => ReactNode> }) {
  const { parts } = useContext(I18n)
  const draw = (list: ReturnType<Translator['parts']>): ReactNode[] =>
    list.map((part, i) => {
      if (typeof part === 'string') return <span key={i}>{part}</span>
      const children = draw(part.children)
      const render = tags[part.tag]
      return <span key={i}>{render ? render(children) : children}</span>
    })
  return <>{draw(parts(k, vars))}</>
}
