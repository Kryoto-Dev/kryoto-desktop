// The languages Kryoto can be shown in. Copied into every app with core.ts
// (`pnpm sync:i18n` in kryo.to); edit it in kryo.to.
//
// "Kryoto's language" is the language of Kryoto itself: menus, buttons, pages.
// It is not the language a game starts in (Desktop's game-languages.ts), and
// it never changes what people wrote or a game's title.
//
// Every language below is open to contributors on kryo.to/translate. Players
// are offered one only once staff open it (Staff Tools > Languages), which they
// can do from `OPEN_AT` of the English approved, with a reviewer for it. Which
// languages are open is the site's to say (`/api/i18n/<book>/<lang>` answers
// `offered`), so the apps follow without an update.
//
// Adding a language is one line in LANGUAGES below: contributors can start the
// day it ships. `pnpm messages:export <code>` writes its approved words into the
// repo (messages/<code>.json) so a fresh install has them offline.

export type LanguageInfo = {
  /** BCP 47 code: what the cookie, the account and `Intl` use. */
  code: string
  /**
   * Its own name for itself: what the switcher shows. Lower case where the
   * language writes its own name that way in a menu (CLDR: the self-name has no
   * `uiListOrMenu` capitalisation for Polish, Romanian, Hungarian and Norwegian
   * Bokmål; Spanish, French, Russian and the others capitalise it there).
   */
  name: string
  /** Its name in English, for staff pages. */
  english: string
  /**
   * Right-to-left scripts (Arabic, Hebrew) need the layout mirrored, which no
   * page does yet: such a language can be translated but not offered until then.
   */
  dir: 'ltr' | 'rtl'
}

export const LANGUAGES: readonly LanguageInfo[] = [
  { code: 'en', name: 'English', english: 'English', dir: 'ltr' },
  // Latin American neutral Spanish, informal "tú". Every language here has a
  // machine translation (messages/drafts, docs/languages.md) until reviewers replace it.
  { code: 'es', name: 'Español', english: 'Spanish', dir: 'ltr' },
  { code: 'pt-BR', name: 'Português (Brasil)', english: 'Portuguese (Brazil)', dir: 'ltr' },
  { code: 'fr', name: 'Français', english: 'French', dir: 'ltr' },
  { code: 'de', name: 'Deutsch', english: 'German', dir: 'ltr' },
  { code: 'it', name: 'Italiano', english: 'Italian', dir: 'ltr' },
  { code: 'pl', name: 'polski', english: 'Polish', dir: 'ltr' },
  { code: 'ru', name: 'Русский', english: 'Russian', dir: 'ltr' },
  { code: 'uk', name: 'Українська', english: 'Ukrainian', dir: 'ltr' },
  { code: 'tr', name: 'Türkçe', english: 'Turkish', dir: 'ltr' },
  { code: 'id', name: 'Bahasa Indonesia', english: 'Indonesian', dir: 'ltr' },
  { code: 'vi', name: 'Tiếng Việt', english: 'Vietnamese', dir: 'ltr' },
  // Chinese, Japanese and Korean set no capitals or letter-spacing and wrap
  // between characters: the layout rules for that are in globals.css (:lang).
  { code: 'zh-CN', name: '简体中文', english: 'Chinese (Simplified)', dir: 'ltr' },
  { code: 'zh-TW', name: '繁體中文', english: 'Chinese (Traditional)', dir: 'ltr' },
  { code: 'ar', name: 'العربية', english: 'Arabic', dir: 'rtl' },
  // Added 2026-12-05 with the machine pass (docs/languages.md), by how often
  // players' countries and browsers ask for them.
  { code: 'ja', name: '日本語', english: 'Japanese', dir: 'ltr' },
  { code: 'ko', name: '한국어', english: 'Korean', dir: 'ltr' },
  { code: 'nl', name: 'Nederlands', english: 'Dutch', dir: 'ltr' },
  { code: 'sv', name: 'Svenska', english: 'Swedish', dir: 'ltr' },
  { code: 'cs', name: 'Čeština', english: 'Czech', dir: 'ltr' },
  { code: 'ro', name: 'română', english: 'Romanian', dir: 'ltr' },
  { code: 'hu', name: 'magyar', english: 'Hungarian', dir: 'ltr' },
  { code: 'el', name: 'Ελληνικά', english: 'Greek', dir: 'ltr' },
  { code: 'th', name: 'ไทย', english: 'Thai', dir: 'ltr' },
  { code: 'hi', name: 'हिन्दी', english: 'Hindi', dir: 'ltr' },
  { code: 'da', name: 'Dansk', english: 'Danish', dir: 'ltr' },
  { code: 'fi', name: 'Suomi', english: 'Finnish', dir: 'ltr' },
  // Browsers send "no" and "nn" as often as "nb": matchAcceptLanguage maps them here.
  { code: 'nb', name: 'norsk bokmål', english: 'Norwegian', dir: 'ltr' },
  // Browsers may send the older "tl" (Tagalog): matched here too.
  { code: 'fil', name: 'Filipino', english: 'Filipino', dir: 'ltr' },
  { code: 'he', name: 'עברית', english: 'Hebrew', dir: 'rtl' },
]

/** Codes a browser sends for a language listed under another code. */
const ALIASES: Record<string, string> = { no: 'nb', nn: 'nb', tl: 'fil', iw: 'he', in: 'id' }

/** The language every key exists in, and the one anything missing falls back to. */
export const DEFAULT_LANGUAGE = 'en'

/** The made-up layout-testing language (accents, 30% longer). Staff only. */
export const PSEUDO = { code: 'en-XA', name: '[Ƥšéúðó]', english: 'Pseudo (layout test)', dir: 'ltr' } as const satisfies LanguageInfo

/**
 * Staff may open a language to players from this share of the English approved,
 * in both the website's and the apps' words. What is left shows in English.
 */
export const OPEN_AT = 0.9

/** The cookie (site) and local setting (apps) that hold the reader's choice on one device. */
export const LANGUAGE_COOKIE = 'kryo-lang'

/** Scripts written right to left, by language subtag. */
const RTL = new Set(['ar', 'he', 'fa', 'ur', 'ps', 'yi', 'dv', 'sd', 'ug', 'ckb'])

/**
 * A language code in its standard form ("ZH-cn" is "zh-CN"), or null when it is
 * not one: a language, then optionally a script ("Hant") and a region ("BR", "419").
 */
export function canonicalLanguage(code: string): string | null {
  if (!/^[a-zA-Z]{2,3}(-[a-zA-Z0-9]{2,8}){0,2}$/.test(code)) return null
  try {
    const [canonical] = Intl.getCanonicalLocales(code)
    return canonical && /^[a-z]{2,3}(-[A-Z][a-z]{3})?(-([A-Z]{2}|\d{3}))?$/.test(canonical) ? canonical : null
  } catch {
    return null
  }
}

const described = new Map<string, LanguageInfo>()

/** A language not in the list, named by `Intl`: for the translator page before its line is added. */
function describe(code: string): LanguageInfo {
  const hit = described.get(code)
  if (hit) return hit
  const named = (locale: string) => {
    try {
      return new Intl.DisplayNames([locale], { type: 'language' }).of(code) ?? code
    } catch {
      return code
    }
  }
  const info: LanguageInfo = { code, name: named(code), english: named('en'), dir: RTL.has(code.split('-')[0]!) ? 'rtl' : 'ltr' }
  described.set(code, info)
  return info
}

/** How `Intl` names a listed code: by script for Chinese, which is how the list tells them apart. */
const DISPLAY_CODE: Record<string, string> = { 'zh-CN': 'zh-Hans', 'zh-TW': 'zh-Hant' }

/**
 * A language's name in the reader's language ("Polish" for an English reader,
 * "polonês" for a Brazilian one), shown beside its own name in a picker. English
 * readers get the list's own English names; others `Intl`'s, or the English when
 * it has none.
 */
export function languageNameIn(code: string, reader: string): string {
  const info = languageInfo(code)
  if (!info) return code
  if (reader === DEFAULT_LANGUAGE || reader === PSEUDO.code || code === PSEUDO.code) return info.english
  try {
    return new Intl.DisplayNames([reader], { type: 'language', fallback: 'none' }).of(DISPLAY_CODE[info.code] ?? info.code) ?? info.english
  } catch {
    return info.english
  }
}

/** Whether a code has its line in LANGUAGES (and so can be offered to players). */
export function isListedLanguage(code: string): boolean {
  return LANGUAGES.some((l) => l.code === code)
}

/** A language by code: one in the list, the pseudo language, or any other valid code. */
export function languageInfo(code: string | null | undefined): LanguageInfo | null {
  if (!code) return null
  if (code === PSEUDO.code) return PSEUDO
  const canonical = canonicalLanguage(code)
  if (!canonical) return null
  return LANGUAGES.find((l) => l.code === canonical) ?? (knownLanguage(canonical) ? describe(canonical) : null)
}

/** Whether `Intl` knows the language at all ("xx" is well formed and means nothing). */
function knownLanguage(code: string): boolean {
  try {
    return new Intl.DisplayNames(['en'], { type: 'language', fallback: 'none' }).of(code.split('-')[0]!) !== undefined
  } catch {
    return false
  }
}

export function isLanguageCode(value: unknown): value is string {
  return typeof value === 'string' && languageInfo(value) !== null
}

/**
 * The best of `offered` for a browser's Accept-Language header ("es-MX,es;q=0.9,en;q=0.8"),
 * or null when none fits. "es-MX" finds "es"; "pt" finds "pt-BR".
 */
export function matchAcceptLanguage(header: string | null | undefined, offered: readonly string[]): string | null {
  if (!header) return null
  const wanted = header
    .split(',')
    .map((part, index) => {
      const [tag, ...params] = part.trim().split(';')
      const q = params.map((p) => /^\s*q=([\d.]+)/.exec(p)?.[1]).find(Boolean)
      return { tag: (tag ?? '').trim().toLowerCase(), q: q === undefined ? 1 : Number(q), index }
    })
    .filter((w) => w.tag && w.tag !== '*' && w.q > 0)
    .sort((a, b) => b.q - a.q || a.index - b.index)
  for (const { tag } of wanted) {
    const exact = offered.find((code) => code.toLowerCase() === tag)
    if (exact) return exact
    const first = tag.split('-')[0]!
    const base = ALIASES[first] ?? first
    const near = offered.find((code) => code.toLowerCase().split('-')[0] === base)
    if (near) return near
  }
  return null
}
