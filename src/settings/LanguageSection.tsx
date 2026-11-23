import { Dropdown, Section } from '@/ui'
import { offeredLanguages, useI18n } from '@/i18n'
import { LANGUAGES, languageInfo } from '@/i18n/languages'

/**
 * Kryoto's language: the app's own menus and pages. It follows the account's
 * choice on kryo.to (read from the Store) unless one is picked here, which then
 * holds on this PC only. Not the language games start in (Game language, below).
 */
export function LanguageSection() {
  const { t, choice, siteLanguage, setChoice } = useI18n()
  const offered = offeredLanguages()
  // A language picked here stays listed even if it is not offered yet.
  const codes = LANGUAGES.map((l) => l.code).filter((code) => offered.includes(code) || code === choice)
  const site = languageInfo(siteLanguage)?.name ?? languageInfo('en')!.name
  return (
    <Section title={t('settings.language.label')} anchor="language" hint={t('settings.language.hint')}>
      <Dropdown
        label={t('settings.language.label')}
        value={choice}
        options={[
          { value: 'site', label: t('settings.language.followSite', { name: site }) },
          ...codes.map((code) => ({ value: code, label: languageInfo(code)!.name })),
        ]}
        onChange={setChoice}
      />
    </Section>
  )
}
