// The languages Kryoto can be shown in. Copied into every app with core.ts
// (`pnpm sync:i18n` in kryo.to); edit it in kryo.to.
//
// "Kryoto's language" is the language of Kryoto itself: menus, buttons, pages.
// It is not the language a game starts in (Desktop's game-languages.ts), and
// it never changes what people wrote or a game's title.
//
// A language is offered to players once it is complete enough (`LISTED_AT`).
// Until then staff with the translate permission can still pick it, to see
// their work in place. Adding a language is one line here; its words can then
// be written on the translator page (Admin > System > Languages) without a
// file, and exported into `messages/<code>.json` later.

export type LanguageInfo = {
  /** BCP 47 code: what the cookie, the account and `Intl` use. */
  code: string
  /** Its own name for itself: what the switcher shows. */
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
  // Latin American neutral Spanish, informal "tú". First pass: waiting for a
  // native speaker's review on the translator page (Kirigaya offered).
  { code: 'es', name: 'Español', english: 'Spanish', dir: 'ltr' },
  { code: 'pt-BR', name: 'Português (Brasil)', english: 'Portuguese (Brazil)', dir: 'ltr' },
  { code: 'fr', name: 'Français', english: 'French', dir: 'ltr' },
  { code: 'de', name: 'Deutsch', english: 'German', dir: 'ltr' },
  { code: 'it', name: 'Italiano', english: 'Italian', dir: 'ltr' },
  { code: 'pl', name: 'Polski', english: 'Polish', dir: 'ltr' },
  { code: 'ru', name: 'Русский', english: 'Russian', dir: 'ltr' },
  { code: 'uk', name: 'Українська', english: 'Ukrainian', dir: 'ltr' },
  { code: 'tr', name: 'Türkçe', english: 'Turkish', dir: 'ltr' },
  { code: 'id', name: 'Bahasa Indonesia', english: 'Indonesian', dir: 'ltr' },
  { code: 'vi', name: 'Tiếng Việt', english: 'Vietnamese', dir: 'ltr' },
  { code: 'ar', name: 'العربية', english: 'Arabic', dir: 'rtl' },
]

/** The language every key exists in, and the one anything missing falls back to. */
export const DEFAULT_LANGUAGE = 'en'

/** The made-up layout-testing language (accents, 30% longer). Staff only. */
export const PSEUDO = { code: 'en-XA', name: '[Ƥšéúðó]', english: 'Pseudo (layout test)', dir: 'ltr' } as const satisfies LanguageInfo

/** Offered to players from this share of the English translated. Staff see the percentage. */
export const LISTED_AT = 0.9

/** The cookie (site) and local setting (apps) that hold the reader's choice on one device. */
export const LANGUAGE_COOKIE = 'kryo-lang'

export function languageInfo(code: string | null | undefined): LanguageInfo | null {
  if (!code) return null
  if (code === PSEUDO.code) return PSEUDO
  return LANGUAGES.find((l) => l.code === code) ?? null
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
    const base = tag.split('-')[0]
    const near = offered.find((code) => code.toLowerCase().split('-')[0] === base)
    if (near) return near
  }
  return null
}
