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
