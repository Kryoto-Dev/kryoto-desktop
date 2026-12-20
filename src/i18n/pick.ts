import { DEFAULT_LANGUAGE, languageInfo, matchAcceptLanguage } from './languages.ts'

/** 'account' (follow kryo.to), 'device' (this PC's language), or a language code. */
export type LanguageChoice = string

/**
 * The language to draw Kryoto Desktop in (src/i18n/index.tsx). Pure, so it is
 * tested (pick.test.ts):
 *   - the account's `languages` flag off: English, whatever was chosen;
 *   - 'account' (the default): the language kryo.to is drawn in, which is the
 *     account's choice there; English until the Store has said;
 *   - 'device': the system's language when staff opened it, else English;
 *   - a code: that language, on this PC only.
 */
export function pickLanguage(input: {
  enabled: boolean
  choice: LanguageChoice
  siteLanguage: string | null
  deviceLanguages: readonly string[]
  offered: readonly string[]
}): string {
  if (!input.enabled) return DEFAULT_LANGUAGE
  if (input.choice === 'device') return matchAcceptLanguage(input.deviceLanguages.join(','), input.offered) ?? DEFAULT_LANGUAGE
  if (input.choice !== 'account') return languageInfo(input.choice)?.code ?? DEFAULT_LANGUAGE
  const site = input.siteLanguage ? languageInfo(input.siteLanguage)?.code : null
  return site ?? DEFAULT_LANGUAGE
}

/**
 * The language the Store's pages are asked to be drawn in: Desktop's own when
 * one was picked for this PC, null while it follows kryo.to. Without this the
 * app was in two languages at once: its menus in the language picked here and
 * the game page under them in the account's (a Preview tester's report,
 * 2026-12: English picked here, the page stayed French).
 */
export function storeLanguage(input: { enabled: boolean; choice: LanguageChoice; language: string }): string | null {
  return input.enabled && input.choice !== 'account' ? input.language : null
}

/**
 * What to do when the Store's page reports its look (src/i18n/index.tsx):
 *   - 'follow': the reader picked a language on the page itself (it says
 *     'page'), so that is the choice and Desktop follows kryo.to again;
 *   - 'push': the page has not been told what Desktop wants, or no longer
 *     keeps it (another page, a sign-in, cleared storage): tell it;
 *   - null: nothing.
 * `sent` is what the Store last took (undefined: nothing yet this run).
 */
export function storeLanguageStep(input: {
  wanted: string | null
  sent: string | null | undefined
  /** What the page keeps as the app's language: a code, 'page', or null. */
  kept: string | null | undefined
}): 'push' | 'follow' | null {
  if (input.wanted !== null && input.kept === 'page') return 'follow'
  // Following already: the page's mark is cleared, so it is not read as a new choice later.
  if (input.kept === 'page') return 'push'
  if (input.sent !== input.wanted) return 'push'
  if (input.wanted !== null && input.kept !== input.wanted) return 'push'
  return null
}
