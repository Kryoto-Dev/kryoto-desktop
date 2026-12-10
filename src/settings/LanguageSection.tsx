import { Button, Dropdown, Section } from '@/ui'
import { useI18n } from '@/i18n'
import { PSEUDO, languageInfo } from '@/i18n/languages'
import { openStorePage } from '@/lib/window'

/**
 * Settings > Display & sound > Language: Kryoto's language in this app (src/i18n).
 * "Follow kryo.to" (the default) takes the language chosen on the account, so
 * one choice covers every app; the other options are for this PC only. A
 * language staff offer machine translated says so, beside its name and under
 * the menu, next to "Help translate Kryoto". Shown once the account's
 * `languages` flag is on.
 */
export function LanguageSection() {
  const { t, choice, setChoice, offered, machine, enabled, siteLanguage, language } = useI18n()
  if (!enabled) return null
  const codes = [...offered]
  if (choice !== 'account' && choice !== 'device' && !codes.includes(choice)) codes.push(choice)
  const name = (code: string) => languageInfo(code)?.name ?? code
  const options = [
    { value: 'account', label: t('settings.language.followSite'), hint: siteLanguage ? name(siteLanguage) : undefined },
    { value: 'device', label: t('settings.language.device') },
    ...codes.filter((c) => c !== PSEUDO.code).map((code) => ({
      value: code,
      label: name(code),
      hint: [languageInfo(code)?.english, machine.includes(code) ? t('settings.language.machine') : null].filter(Boolean).join(' · ') || undefined,
    })),
  ]
  return (
    <Section title={t('settings.language.title')} anchor="language" hint={t('settings.language.hint')}>
      <Dropdown label={t('settings.language.title')} value={choice} options={options} onChange={(v) => setChoice(v)} />
      {language !== 'en' && !offered.includes(language) ? <p className="text-xs text-muted-foreground">{t('settings.language.notOpen')}</p> : null}
      {machine.includes(language) ? <p className="text-xs text-muted-foreground">{t('settings.language.machineNote')}</p> : null}
      <Button className="w-fit" onClick={() => openStorePage('/translate')}>
        {t('settings.language.helpTranslate')}
      </Button>
    </Section>
  )
}
