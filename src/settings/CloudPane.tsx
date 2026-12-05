import { useEffect, useState } from 'react'
import { AlertTriangle, ArrowRight, ChevronDown, Cloud, Trophy } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Check, Section, Segmented } from '@/ui'
import { useT } from '@/i18n'
import { call, errorText, on } from '@/lib/bridge'
import { cloudSaves, formatAgo, formatBytes, useCloudSavesStatus } from '@/lib/cloud-saves'
import type { Settings } from '@/lib/settings'
import { openGame, openStorePage } from '@/lib/window'
import { KryotoCloudCard, SavePlace } from '@/settings/SavePlace'

type AchievementsStatus = { perk: boolean | null; games: number; lastSync: number | null; endpoint?: string | null; mode?: 'account' | 'local' | 'patchbay'; localDir?: string | null }

/**
 * Settings > Cloud: achievements and saves side by side, and where each is
 * kept: in a folder on this PC or on a server of your own, for everyone, or
 * on the kryo.to account for supporters (SavePlace.tsx). What is stored and
 * how much room is left; how this PC syncs; and, for the account, the way to
 * what it holds (kryo.to's Support > Cloud), where both can be removed.
 */
export function CloudPane({ s, set, onManage }: { s: Settings; set: <K extends keyof Settings>(k: K, v: Settings[K]) => void; onManage: () => void }) {
  const t = useT()
  const status = useCloudSavesStatus()
  const [ach, setAch] = useState<AchievementsStatus | null>(null)
  const [games, setGames] = useState<Awaited<ReturnType<typeof cloudSaves.library>>>([])
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    const failed = (e: unknown) => !cancelled && setError(errorText(e))
    void call<AchievementsStatus>('cloud_achievements_status').then((v) => !cancelled && setAch(v)).catch(failed)
    void on<AchievementsStatus>('cloud-achievements', (v) => !cancelled && setAch(v)).then((fn) => (cancelled ? fn() : (stop = fn)))
    void cloudSaves.library().then((g) => !cancelled && setGames(g)).catch(failed)
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])

  // What the account holds and its room, asked for each time the page opens.
  useEffect(() => {
    if (status?.feature) void cloudSaves.refresh().catch((e: unknown) => setError(errorText(e)))
  }, [status?.feature])

  const feature = !!status?.feature
  const perk = status?.perk
  const used = status?.usage?.bytes ?? 0
  const total = status?.allowance?.totalBytes ?? 0
  const notable = games.filter((g) => g.conflict || g.error || g.tooBig || g.lastBackupAt)

  const achSummary =
    ach?.mode === 'local'
      ? ach.games
        ? t('desktopSettings.cloud.achLocalSynced', { dir: ach.localDir ?? t('desktopSettings.cloud.yourFolder'), count: ach.games, ago: formatAgo(ach.lastSync) })
        : t('desktopSettings.cloud.achLocal', { dir: ach.localDir ?? t('desktopSettings.cloud.yourFolder') })
      : ach?.endpoint
        ? ach.games
          ? t('desktopSettings.cloud.achServerSynced', { endpoint: ach.endpoint, count: ach.games, ago: formatAgo(ach.lastSync) })
          : t('desktopSettings.cloud.achServer', { endpoint: ach.endpoint })
        : ach?.perk === false
          ? t('desktopSettings.cloud.achPerk')
          : ach?.games
            ? t('desktopSettings.cloud.achAccountSynced', { count: ach.games, ago: formatAgo(ach.lastSync) })
            : t('desktopSettings.cloud.achAccountEmpty')

  const savesUsageText =
    status?.mode === 'local'
      ? t('desktopSettings.cloud.savesUsageLocal', { used: formatBytes(used), total: formatBytes(total), count: status?.usage?.games ?? 0, ago: formatAgo(status?.lastSync) })
      : status?.endpoint
        ? t('desktopSettings.cloud.savesUsageServer', { endpoint: status.endpoint, used: formatBytes(used), total: formatBytes(total), count: status?.usage?.games ?? 0, ago: formatAgo(status?.lastSync) })
        : t('desktopSettings.cloud.savesUsageAccount', { used: formatBytes(used), total: formatBytes(total), count: status?.usage?.games ?? 0, ago: formatAgo(status?.lastSync) })

  return (
    <>
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="kryo-radius grid content-start gap-2 border border-border p-4">
          <span className="flex items-center gap-2 text-xs font-bold text-foreground">
            <Trophy className="size-3.5" aria-hidden />
            {t('desktopSettings.cloud.achievements')}
          </span>
          <p className="text-[11px] leading-relaxed text-muted-foreground">
            {achSummary}
          </p>
        </div>
        <div className="kryo-radius grid content-start gap-2 border border-border p-4">
          <span className="flex items-center gap-2 text-xs font-bold text-foreground">
            <Cloud className="size-3.5" aria-hidden />
            {t('desktopSettings.cloud.saves')}
          </span>
          {!feature ? (
            <p className="text-[11px] leading-relaxed text-muted-foreground">{t('desktopSettings.cloud.savesNoFeature')}</p>
          ) : status?.endpoint && !total ? (
            <p className="text-[11px] leading-relaxed text-muted-foreground">{t('desktopSettings.cloud.savesServer', { endpoint: status.endpoint })}</p>
          ) : perk === false ? (
            <p className="text-[11px] leading-relaxed text-muted-foreground">{t('desktopSettings.cloud.savesPerk')}</p>
          ) : total ? (
            <>
              <AsciiBar fraction={Math.min(1, used / total)} cells={24} />
              <Caption>{savesUsageText}</Caption>
            </>
          ) : (
            <p className="text-[11px] text-muted-foreground">{t('desktopSettings.cloud.checkingAccount')}</p>
          )}
        </div>
      </div>
      {error ? <p role="alert" className="text-xs text-destructive">{error}</p> : null}

      <Section title={t('desktopSettings.cloud.whereSavesTitle')} anchor="where-your-saves-are-kept" hint={t('desktopSettings.cloud.whereSavesHint')}>
        <SavePlace what="saves" />
      </Section>
      <Section title={t('desktopSettings.cloud.whereAchTitle')} anchor="where-your-achievements-are-kept" hint={t('desktopSettings.cloud.whereAchHint')}>
        <SavePlace what="achievements" />
      </Section>
      <KryotoCloudCard />

      {(perk === false && status?.mode === 'account') || (ach?.perk === false && (ach.mode ?? 'account') === 'account') ? (
        <Button size="sm" variant="primary" className="justify-self-start" onClick={() => openStorePage('/donate')}>
          {t('desktopSettings.cloud.becomeSupporter')}
        </Button>
      ) : null}

      {feature ? (
        <>
          <Section title={t('desktopSettings.cloud.saveVersionsTitle')} anchor="save-versions" hint={t('desktopSettings.cloud.saveVersionsHint')}>
            <Check
              checked={s.cloudSaves}
              onChange={(v) => set('cloudSaves', v)}
              label={
                status?.mode === 'local'
                  ? t('desktopSettings.cloud.keepVersionsIn', { dir: status.localDir ?? t('desktopSettings.cloud.myFolder') })
                  : status?.endpoint
                    ? t('desktopSettings.cloud.syncWithServer', { endpoint: status.endpoint })
                    : t('desktopSettings.cloud.syncWithAccount')
              }
            />
            <Check checked={s.cloudSavesOnExit} disabled={!s.cloudSaves} onChange={(v) => set('cloudSavesOnExit', v)} label={t('desktopSettings.cloud.backupOnExit')} />
          </Section>
          <details className="group grid">
            <summary className="flex w-fit cursor-pointer list-none items-center gap-1.5 text-[10px] uppercase tracking-wider text-muted-foreground transition-colors hover:text-foreground">
              <ChevronDown className="size-3 transition-transform group-open:rotate-180" aria-hidden />
              {t('desktopSettings.cloud.moreOptions')}
            </summary>
            <div className="grid gap-7 pt-5">
          <Section title={t('desktopSettings.cloud.newerSavesTitle')} anchor="newer-saves-from-another-pc">
            <Segmented
              label={t('desktopSettings.cloud.newerSavesTitle')}
              value={s.cloudSavesRestore}
              options={[
                { value: 'auto', label: t('desktopSettings.cloud.putThemHere') },
                { value: 'ask', label: t('desktopSettings.cloud.askMeFirst') },
              ]}
              onChange={(v) => set('cloudSavesRestore', v)}
            />
          </Section>
          <Section
            title={t('desktopSettings.cloud.findingSavesTitle')}
            anchor="finding-saves"
            hint={t('desktopSettings.cloud.findingSavesHint')}
          >
            <Check checked={s.cloudSavesDetect} disabled={!s.cloudSaves} onChange={(v) => set('cloudSavesDetect', v)} label={t('desktopSettings.cloud.watchGames')} />
            <Segmented
              label={t('desktopSettings.cloud.howToFindSaves')}
              value={s.cloudSavesFind}
              options={[
                { value: 'precise', label: t('desktopSettings.cloud.precise') },
                { value: 'smart', label: t('desktopSettings.cloud.smart') },
              ]}
              onChange={(v) => set('cloudSavesFind', v)}
            />
            <p className="text-[11px] leading-relaxed text-muted-foreground">
              {s.cloudSavesFind === 'precise'
                ? t('desktopSettings.cloud.preciseHint')
                : t('desktopSettings.cloud.smartHint')}
            </p>
            {status?.mode !== 'account' ? null : (
              <Check checked={s.cloudSavesShare} disabled={!s.cloudSaves || !s.cloudSavesDetect} onChange={(v) => set('cloudSavesShare', v)} label={t('desktopSettings.cloud.shareSaveFolders')} />
            )}
          </Section>
          <Section title={t('desktopSettings.cloud.backupsKeptTitle')} anchor="backups-kept-on-this-pc" hint={t('desktopSettings.cloud.backupsKeptHint')}>
            <Segmented
              label={t('desktopSettings.cloud.localBackupsLabel')}
              value={String(s.cloudSavesKeepLocal)}
              options={['3', '5', '10'].map((v) => ({ value: v, label: v }))}
              onChange={(v) => set('cloudSavesKeepLocal', Number(v))}
            />
          </Section>
            </div>
          </details>
          {notable.length ? (
            <Section title={t('desktopSettings.cloud.gamesTitle')} anchor="games">
              <ul className="kryo-radius divide-y divide-border overflow-hidden border border-border">
                {notable.slice(0, 50).map((g) => (
                  <li key={g.id} className="flex items-center gap-3 p-3 text-xs">
                    <span className="min-w-0 grow truncate text-foreground">{g.title}</span>
                    <span className={g.conflict || g.error || g.tooBig ? 'flex min-w-0 items-center gap-1.5 text-destructive' : 'shrink-0 text-muted-foreground'}>
                      {g.conflict || g.error || g.tooBig ? <AlertTriangle className="size-3" aria-hidden /> : null}
                      {g.conflict ? t('desktopSettings.cloud.conflict') : g.tooBig ? t('desktopSettings.cloud.tooBig') : g.error ? g.error : t('desktopSettings.cloud.backedUpAgo', { ago: formatAgo(g.lastBackupAt) })}
                    </span>
                    {g.conflict || g.error || g.tooBig ? (
                      <Button size="sm" className="shrink-0" onClick={() => openGame(g.id, g.tooBig ? 'game-saves-fix' : 'game-saves')}>
                        {t('desktopSettings.cloud.resolve')}
                      </Button>
                    ) : null}
                  </li>
                ))}
              </ul>
            </Section>
          ) : null}
        </>
      ) : null}

      {status?.mode === 'account' ? (
        <Button size="sm" className="justify-self-start" onClick={onManage}>
          {t('desktopSettings.cloud.whatOnAccount')}
          <ArrowRight className="size-3" aria-hidden />
        </Button>
      ) : null}
    </>
  )
}
