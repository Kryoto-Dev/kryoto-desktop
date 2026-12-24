import { useEffect, useState } from 'react'
import { AlertTriangle, ArrowRight, ChevronDown, Cloud, Trophy } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Check, Section, Segmented } from '@/ui'
import { call, errorText, on } from '@/lib/bridge'
import { cloudSaves, formatAgo, formatBytes, useCloudSavesStatus } from '@/lib/cloud-saves'
import type { Settings } from '@/lib/settings'
import { openGame, openStorePage } from '@/lib/window'
import { KryotoCloudCard, SavePlace } from '@/settings/SavePlace'
import { useT } from '@/i18n'
import type { Translator } from '@/i18n/core'

/** Where achievements are kept, then how many games and when: "On this PC, in D:\\Saves · 3 games · synced just now." */
const withSync = (t: Translator['t'], place: string, ach: { games: number; lastSync: number | null }) =>
  `${place}${ach.games ? ` · ${t('settings.cloud.gamesSynced', { count: ach.games, when: formatAgo(t, ach.lastSync) })}` : ''}.`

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

  return (
    <>
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="kryo-radius grid content-start gap-2 border border-border p-4">
          <span className="flex items-center gap-2 text-xs font-bold text-foreground">
            <Trophy className="size-3.5" aria-hidden />
            {t('settings.overlayNotices.kind.achievement')}
          </span>
          <p className="text-[11px] leading-relaxed text-muted-foreground">
            {ach?.mode === 'local'
              ? withSync(t, ach.localDir ? t('settings.cloud.inFolder', { folder: ach.localDir }) : t('settings.cloud.inYourFolder'), ach)
              : ach?.endpoint
              ? withSync(t, t('settings.cloud.onServer', { endpoint: ach.endpoint }), ach)
              : ach?.perk === false
              ? t('settings.cloud.achievementsPerk')
              : ach?.games
                ? t('settings.cloud.gamesOnAccount', { count: ach.games, when: formatAgo(t, ach.lastSync) })
                : t('settings.cloud.achievementsSaved')}
          </p>
        </div>
        <div className="kryo-radius grid content-start gap-2 border border-border p-4">
          <span className="flex items-center gap-2 text-xs font-bold text-foreground">
            <Cloud className="size-3.5" aria-hidden />
            {t('game.saves.saves')}
          </span>
          {!feature ? (
            <p className="text-[11px] leading-relaxed text-muted-foreground">{t('settings.cloud.savesBelow')}</p>
          ) : status?.endpoint && !total ? (
            <p className="text-[11px] leading-relaxed text-muted-foreground">{t('settings.cloud.ownServer', { endpoint: status.endpoint })}</p>
          ) : perk === false ? (
            <p className="text-[11px] leading-relaxed text-muted-foreground">{t('settings.cloud.savesPerk')}</p>
          ) : total ? (
            <>
              <AsciiBar fraction={Math.min(1, used / total)} cells={24} />
              <Caption>
                {status?.mode === 'local' ? `${t('shell.search.onThisPc')} · ` : status?.endpoint ? `${status.endpoint} · ` : ''}
                {t('downloads.page.sizeOf', { received: formatBytes(used), total: formatBytes(total) })} ·{' '}
                {t('settings.cloud.gamesSynced', { count: status?.usage?.games ?? 0, when: formatAgo(t, status?.lastSync) })}
              </Caption>
            </>
          ) : (
            <p className="text-[11px] text-muted-foreground">{t('settings.cloud.checkingYourAccount')}</p>
          )}
        </div>
      </div>
      {error ? <p role="alert" className="text-xs text-destructive">{error}</p> : null}

      <Section title={t('settings.cloud.whereYourSavesAreKept')} anchor="where-your-saves-are-kept" hint={t('settings.cloud.savesHint')}>
        <SavePlace what="saves" />
      </Section>
      <Section title={t('settings.cloud.whereYourAchievementsAreKept')} anchor="where-your-achievements-are-kept" hint={t('settings.cloud.achievementsHint')}>
        <SavePlace what="achievements" />
      </Section>
      <KryotoCloudCard />

      {(perk === false && status?.mode === 'account') || (ach?.perk === false && (ach.mode ?? 'account') === 'account') ? (
        <Button size="sm" variant="primary" className="justify-self-start" onClick={() => openStorePage('/donate')}>
          {t('settings.cloud.becomeASupporter')}
        </Button>
      ) : null}

      {feature ? (
        <>
          <Section title={t('game.saves.saveVersions')} anchor="save-versions" hint={t('settings.cloud.versionsHint')}>
            <Check
              checked={s.cloudSaves}
              onChange={(v) => set('cloudSaves', v)}
              label={status?.mode === 'local' ? status.localDir ? t('settings.cloud.keepIn', { folder: status.localDir }) : t('settings.cloud.keepInMyFolder') : status?.endpoint ? t('settings.cloud.syncWith', { endpoint: status.endpoint }) : t('settings.cloud.syncAccount')}
            />
            <Check checked={s.cloudSavesOnExit} disabled={!s.cloudSaves} onChange={(v) => set('cloudSavesOnExit', v)} label={t('settings.cloud.backUpAGamesSaves')} />
          </Section>
          <details className="group grid">
            <summary className="flex w-fit cursor-pointer list-none items-center gap-1.5 text-[10px] uppercase tracking-wider text-muted-foreground transition-colors hover:text-foreground">
              <ChevronDown className="size-3 transition-transform group-open:rotate-180" aria-hidden />
              {t('settings.cloud.moreOptions')}
            </summary>
            <div className="grid gap-7 pt-5">
          <Section title={t('settings.cloud.newerSavesFromAnotherPc')} anchor="newer-saves-from-another-pc">
            <Segmented
              label={t('settings.cloud.newerSavesFromAnotherPc')}
              value={s.cloudSavesRestore}
              options={[
                { value: 'auto', label: t('shell.cloudSaves.putHere') },
                { value: 'ask', label: t('settings.cloud.askMeFirst') },
              ]}
              onChange={(v) => set('cloudSavesRestore', v)}
            />
          </Section>
          <Section
            title={t('settings.cloud.findingSaves')}
            anchor="finding-saves"
            hint={t('settings.cloud.findingHint')}
          >
            <Check checked={s.cloudSavesDetect} disabled={!s.cloudSaves} onChange={(v) => set('cloudSavesDetect', v)} label={t('settings.cloud.watch')} />
            <Segmented
              label={t('settings.cloud.howToFindSaves')}
              value={s.cloudSavesFind}
              options={[
                { value: 'precise', label: t('settings.cloud.precise') },
                { value: 'smart', label: t('settings.cloud.smart') },
              ]}
              onChange={(v) => set('cloudSavesFind', v)}
            />
            <p className="text-[11px] leading-relaxed text-muted-foreground">
              {s.cloudSavesFind === 'precise'
                ? t('settings.cloud.preciseHint')
                : t('settings.cloud.smartHint')}
            </p>
            {status?.mode !== 'account' ? null : (
              <Check checked={s.cloudSavesShare} disabled={!s.cloudSaves || !s.cloudSavesDetect} onChange={(v) => set('cloudSavesShare', v)} label={t('settings.cloud.share')} />
            )}
          </Section>
          <Section title={t('settings.cloud.backupsKeptOnThisPc')} anchor="backups-kept-on-this-pc" hint={t('settings.cloud.localHint')}>
            <Segmented
              label={t('settings.cloud.localBackupsPerGame')}
              value={String(s.cloudSavesKeepLocal)}
              options={['3', '5', '10'].map((v) => ({ value: v, label: v }))}
              onChange={(v) => set('cloudSavesKeepLocal', Number(v))}
            />
          </Section>
            </div>
          </details>
          {notable.length ? (
            <Section title={t('shell.search.games')} anchor="games">
              <ul className="kryo-radius divide-y divide-border overflow-hidden border border-border">
                {notable.slice(0, 50).map((g) => (
                  <li key={g.id} className="flex items-center gap-3 p-3 text-xs">
                    <span className="min-w-0 grow truncate text-foreground">{g.title}</span>
                    <span className={g.conflict || g.error || g.tooBig ? 'flex min-w-0 items-center gap-1.5 text-destructive' : 'shrink-0 text-muted-foreground'}>
                      {g.conflict || g.error || g.tooBig ? <AlertTriangle className="size-3" aria-hidden /> : null}
                      {g.conflict ? t('settings.cloud.twoSetsOfNewerSaves') : g.tooBig ? t('settings.cloud.tooBigToBackUp') : g.error ? g.error : t('settings.cloud.backedUp', { when: formatAgo(t, g.lastBackupAt) })}
                    </span>
                    {g.conflict || g.error || g.tooBig ? (
                      <Button size="sm" className="shrink-0" onClick={() => openGame(g.id, g.tooBig ? 'game-saves-fix' : 'game-saves')}>
                        {t('settings.cloud.resolve')}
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
          {t('settings.cloud.whatIsOnMyAccount')}
          <ArrowRight className="size-3" aria-hidden />
        </Button>
      ) : null}
    </>
  )
}
