import { useCallback, useEffect, useMemo, useState } from 'react'
import { Check as CheckIcon, Download, RotateCw, ShieldCheck, Trash2 } from '@/ui/pixel-icons'
import { AsciiBar, Button, Check, Section } from '@/ui'
import { errorText } from '@/lib/bridge'
import { formatBytes } from '@/lib/downloads'
import { asksAtStartup, busy, runtimesApi, setAskAtStartup, useRuntimesProgress, type Runtime, type RuntimesProgress } from '@/lib/runtimes'
import { cn } from '@/lib/utils'
import { useT } from '@/i18n'

/**
 * Settings > Game runtimes: what is installed, what is missing, and one
 * button for the missing ones (or every ticked one, to repair a broken copy).
 * Windows asks for permission once per install; the installers come from
 * Microsoft and are checked for Microsoft's signature before they run.
 */
export function RuntimesPane() {
  const t = useT()
  const [list, setList] = useState<Runtime[] | null>(null)
  const [picked, setPicked] = useState<Set<string>>(new Set())
  const [note, setNote] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [ask, setAsk] = useState(asksAtStartup)
  const progress = useRuntimesProgress()
  const running = busy(progress)

  const refresh = useCallback(() => {
    void runtimesApi
      .list()
      .then((l) => {
        setList(l)
        // Start with the missing recommended ones ticked.
        setPicked((cur) => (cur.size ? cur : new Set(l.filter((r) => !r.installed && r.recommended).map((r) => r.id))))
      })
      .catch((e: unknown) => setError(errorText(e)))
  }, [])
  useEffect(refresh, [refresh])
  // A finished job changes what is installed.
  useEffect(() => {
    if (progress && !busy(progress)) refresh()
  }, [progress, refresh])

  const groups = useMemo(() => {
    const m = new Map<string, Runtime[]>()
    for (const r of list ?? []) m.set(r.group, [...(m.get(r.group) ?? []), r])
    return [...m.entries()]
  }, [list])
  const missing = (list ?? []).filter((r) => !r.installed)
  const chosen = (list ?? []).filter((r) => picked.has(r.id))
  const repairing = chosen.some((r) => r.installed)
  const mb = chosen.filter((r) => !r.cached).reduce((n, r) => n + r.mb, 0)

  const toggle = (id: string, on: boolean) =>
    setPicked((cur) => {
      const next = new Set(cur)
      if (on) next.add(id)
      else next.delete(id)
      return next
    })
  const install = (ids: string[], repair: boolean) => {
    setNote(null)
    setError(null)
    void runtimesApi.install(ids, repair).catch((e: unknown) => setError(errorText(e)))
  }

  if (list && !list.length) {
    return (
      <Section title={t('boot.runtimes.heading')} anchor="game-runtimes">
        <p className="text-xs leading-relaxed text-muted-foreground">{t('settings.runtimes.onlyWindows')}</p>
      </Section>
    )
  }

  return (
    <>
      <Section
        title={t('shell.search.onThisPc')}
        anchor="on-this-pc"
        hint={t('settings.runtimes.hint')}
      >
        {list === null ? (
          <AsciiBar fraction={null} cells={16} showPct={false} />
        ) : (
          <p className="text-xs text-foreground">
            {missing.length ? t('settings.runtimes.missingCount', { count: missing.length, total: list.length }) : t('settings.runtimes.everythingIsInstalled')}
          </p>
        )}
      </Section>

      {progress && progress.phase !== 'idle' ? <RuntimesProgressView progress={progress} onCancel={() => void runtimesApi.cancel()} /> : null}

      {groups.map(([group, items]) => (
        <Section key={group} title={group}>
          <ul className="grid gap-1.5">
            {items.map((r) => (
              <li key={r.id} className="grid grid-cols-[1fr_auto] items-start gap-4">
                <div className="grid gap-0.5">
                  <Check disabled={running} checked={picked.has(r.id)} onChange={(v) => toggle(r.id, v)} label={r.name} />
                  <p className="pl-[26px] text-[11px] leading-relaxed text-muted-foreground">{r.detail}</p>
                </div>
                <span className={cn('flex items-center gap-1.5 pt-0.5 text-[10px] font-bold uppercase tracking-wider', r.installed ? 'text-success' : 'text-muted-foreground')}>
                  {r.installed ? <CheckIcon className="size-3" /> : null}
                  {r.installed ? t('downloads.page.installed') : t('downloads.folder.missing')}
                </span>
              </li>
            ))}
          </ul>
        </Section>
      ))}

      {list?.length ? (
        <Section title={t('boot.runtimes.install')} anchor="install">
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="primary" disabled={running || !chosen.length} onClick={() => install(chosen.map((r) => r.id), repairing)}>
              {repairing ? <RotateCw className="size-3" /> : <Download className="size-3" />}
              {repairing ? t('settings.runtimes.installOrRepair', { count: chosen.length }) : chosen.length ? t('settings.runtimes.installCount', { count: chosen.length }) : t('settings.runtimes.pickSomeToInstall')}
            </Button>
            <Button disabled={running || !missing.length} onClick={() => install(missing.map((r) => r.id), false)}>
              {t('settings.runtimes.installEverythingMissing')}
            </Button>
            <Button variant="ghost" disabled={running} onClick={refresh}>
              {t('settings.runtimes.checkAgain')}
            </Button>
          </div>
          <p className="flex items-center gap-1.5 text-[11px] text-muted-foreground">
            <ShieldCheck className="size-3.5" />
            {mb ? `${t('settings.runtimes.downloadSize', { mb })} ` : ''}
            {t('settings.runtimes.repairs')}
          </p>
        </Section>
      ) : null}

      <Section title={t('settings.runtimes.atStartup')} anchor="at-startup">
        <Check
          checked={ask}
          onChange={(v) => {
            setAsk(v)
            setAskAtStartup(v)
          }}
          label={t('settings.runtimes.offerMissingRuntimesWhenKryoto')}
        />
      </Section>

      <Section title={t('settings.runtimes.downloadedInstallers')} anchor="downloaded-installers" hint={t('settings.runtimes.installersHint')}>
        <div>
          <Button
            size="sm"
            disabled={running}
            onClick={() =>
              void runtimesApi
                .clearCache()
                .then((n) => {
                  setError(null)
                  setNote(n ? t('settings.runtimes.freedSize', { size: formatBytes(n) }) : t('settings.runtimes.nothingToClear'))
                  refresh()
                })
                .catch((e: unknown) => setError(errorText(e)))
            }
          >
            <Trash2 className="size-3" />
            {t('settings.runtimes.clearDownloadedInstallers')}
          </Button>
        </div>
      </Section>

      {note ? <p className="text-xs text-muted-foreground" role="status">{note}</p> : null}
      {error ? <p className="text-xs text-destructive" role="alert">{error}</p> : null}
    </>
  )
}

/** Message keys. */
const PHASE: Record<RuntimesProgress['phase'], string> = {
  idle: '',
  downloading: 'bigpicture.screensaver.downloading',
  permission: 'settings.runtimes.waitingForPermission',
  installing: 'bigpicture.screensaver.installing',
  done: 'bigpicture.setup.done',
  failed: 'settings.runtimes.notFinished',
  canceled: 'settings.runtimes.canceled',
}

/**
 * Where an install has got to, in the ASCII bar: the step, the runtime, and
 * Cancel while it runs. Shared with the start-screen prompt.
 */
export function RuntimesProgressView({ progress: p, onCancel, compact = false, children }: { progress: RuntimesProgress; onCancel?: () => void; compact?: boolean; children?: React.ReactNode }) {
  const t = useT()
  const running = busy(p)
  const failed = p.results.filter((r) => !r.ok)
  return (
    <div role="status" aria-live="polite" className={cn('grid gap-2', compact ? 'justify-items-center text-center' : 'kryo-radius border border-border bg-card/60 p-4')}>
      <p className="text-[10px] font-bold uppercase tracking-[0.25em] text-muted-foreground">
        {PHASE[p.phase] ? t(PHASE[p.phase]) : ''}
        {running && p.steps ? ` · ${t('settings.runtimes.stepOf', { step: Math.max(1, p.step), total: p.steps })}` : ''}
      </p>
      <AsciiBar fraction={p.phase === 'permission' ? null : p.fraction} cells={compact ? 18 : 28} showPct={!compact || running} />
      <p className={cn('text-xs', p.phase === 'failed' ? 'text-destructive' : 'text-foreground')}>
        {running ? (p.phase === 'permission' ? t('settings.runtimes.sayYesInTheWindows') : p.current) : p.message}
      </p>
      {!running && failed.length ? (
        <ul className={cn('grid gap-0.5 text-[11px] text-muted-foreground', compact && 'hidden')}>
          {failed.map((f) => (
            <li key={f.id}>
              {f.name}: {f.detail}
            </li>
          ))}
        </ul>
      ) : null}
      {running && onCancel ? (
        <div className="flex gap-2">
          <Button size="sm" variant="ghost" onClick={onCancel}>
            {t('common.cancel')}
          </Button>
          {children}
        </div>
      ) : (
        children
      )}
    </div>
  )
}
