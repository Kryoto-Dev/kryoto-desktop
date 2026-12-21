import { useT } from '@/i18n'
import { formatMinute } from '@/lib/downloads'
import type { Settings } from '@/lib/settings'
import { Check, Dropdown, Section, Segmented } from '@/ui'

const HOURS = Array.from({ length: 24 }, (_, h) => h * 60)

/** When downloads may run, and what a running game means for them (src-tauri download_rules.rs). */
export function DownloadTimesSection({ s, set }: { s: Settings; set: <K extends keyof Settings>(key: K, value: Settings[K]) => void }) {
  const t = useT()
  const hour = (key: 'downloadFrom' | 'downloadTo', label: string) => (
    <label className="flex items-center gap-2 text-xs text-muted-foreground">
      {label}
      <Dropdown
        size="sm"
        className="w-28"
        label={label}
        value={String(s[key])}
        options={HOURS.map((m) => ({ value: String(m), label: formatMinute(m) }))}
        onChange={(v) => set(key, Number(v))}
      />
    </label>
  )
  return (
    <>
      <Section title={t('kdn.hours.title')} anchor="download-hours" hint={t('kdn.hours.hint')}>
        <Check checked={s.downloadHours} onChange={(v) => set('downloadHours', v)} label={t('kdn.hours.only')} />
        {s.downloadHours ? (
          <div className="flex flex-wrap items-center gap-4">
            {hour('downloadFrom', t('kdn.hours.from'))}
            {hour('downloadTo', t('kdn.hours.to'))}
          </div>
        ) : null}
      </Section>
      <Section title={t('kdn.playing.title')} anchor="while-playing" hint={t('kdn.playing.hint')}>
        <Segmented
          label={t('kdn.playing.title')}
          value={s.whilePlaying}
          options={[
            { value: 'slow', label: t('kdn.playing.slow') },
            { value: 'pause', label: t('kdn.playing.pause') },
            { value: 'full', label: t('kdn.playing.full') },
          ]}
          onChange={(v) => set('whilePlaying', v)}
        />
      </Section>
    </>
  )
}
