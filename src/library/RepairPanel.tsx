import { useEffect, useRef, useState } from 'react'
import { Check, FolderOpen, LifeBuoy, RotateCcw, X } from '@/ui/pixel-icons'
import { Button, Busy, Dropdown, Segmented } from '@/ui'
import { useT } from '@/i18n'
import { MARK_H, MARK_PATH, MARK_W } from '@/ui/ascii/mark'
import { errorText } from '@/lib/bridge'
import { stuckCacheFolder } from '@/lib/repair-errors'

export type RepairSource = { id: string; label: string; online: boolean }
export type RepairProgress = { text: string; percent?: number | null; gameId?: string | null }
export type RepairReport = { game: { title: string; slug: string }; source: string; version: string; warnings: string[] }
export type RepairBackend = {
  sources: () => Promise<RepairSource[]>
  state: () => Promise<{ undo_available: boolean; interrupted: boolean; report?: RepairReport | null }>
  apply: (source: string) => Promise<RepairReport>
  undo: () => Promise<void>
  support: () => Promise<string>
  openSupport: () => Promise<void>
  listen: (handler: (progress: RepairProgress) => void) => Promise<() => void>
  /** Shows a folder an error names (Desktop; the portable app has none). */
  openFolder?: (path: string) => Promise<void>
}

/** Open folder, beside a Repair error that names one. */
export function OpenStuckCache({ error, backend }: { error: string | null; backend: RepairBackend }) {
  const t = useT()
  const folder = stuckCacheFolder(error)
  if (!folder || !backend.openFolder) return null
  return <Button size="sm" variant="outline" onClick={() => void backend.openFolder?.(folder)}><FolderOpen className="size-3.5" aria-hidden="true" /> {t('library.common.openFolder')}</Button>
}

/** One panel for Desktop and the portable app; source options come from Rust. */
export function RepairPanel({ backend, portable = false, initialOnline = false, purpose = 'repair' }: { backend: RepairBackend; portable?: boolean; initialOnline?: boolean; purpose?: 'repair' | 'achievements' }) {
  const t = useT()
  const forAchievements = purpose === 'achievements'
  const [sources, setSources] = useState<RepairSource[]>([])
  const [mode, setMode] = useState<'offline' | 'online'>(initialOnline ? 'online' : 'offline')
  const [source, setSource] = useState(!forAchievements && initialOnline ? 'online' : 'gbe_fork')
  const [status, setStatus] = useState(() => (forAchievements ? t('library.repair.statusStartAchievements') : t('library.repair.statusStart')))
  const [busy, setBusy] = useState(false)
  const [undo, setUndo] = useState(false)
  const [result, setResult] = useState<RepairReport | null>(null)
  const [answer, setAnswer] = useState<'working' | 'broken' | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [report, setReport] = useState<string | null>(null)
  const inFlight = useRef(false)

  useEffect(() => {
    let cancelled = false
    let stop: (() => void) | undefined
    void backend.sources().then((all) => !cancelled && setSources(all)).catch((e: unknown) => !cancelled && setError(errorText(e)))
    void backend.state().then((state) => {
      if (cancelled) return
      setUndo(state.undo_available)
      if (state.interrupted) setStatus(t('library.repair.statusInterrupted'))
      else if (state.undo_available && state.report) {
        setResult(state.report)
        setStatus(forAchievements ? t('library.repair.statusBackupAchievements') : t('library.repair.statusDone'))
      }
    }).catch((e: unknown) => !cancelled && setError(errorText(e)))
    void backend.listen((progress) => {
      if (!cancelled) setStatus(progress.text + (progress.percent != null ? ` ${progress.percent}%` : ''))
    }).then((fn) => cancelled ? fn() : (stop = fn)).catch((e: unknown) => !cancelled && setError(errorText(e)))
    return () => { cancelled = true; stop?.() }
  }, [backend, forAchievements, t])
  useEffect(() => {
    const applied = result && sources.find((s) => s.label === result.source)
    if (applied && (!forAchievements || !applied.online)) { setMode(applied.online ? 'online' : 'offline'); setSource(applied.id) }
  }, [sources, result, forAchievements])

  const choices = sources.filter((s) => forAchievements ? !s.online : s.online === (mode === 'online'))
  const selected = choices.find((s) => s.id === source)
  function changeMode(next: 'offline' | 'online') {
    setMode(next)
    setSource(sources.find((s) => s.online === (next === 'online'))?.id ?? '')
  }

  async function run() {
    if (inFlight.current || undo || !selected) return
    inFlight.current = true; setBusy(true); setError(null); setResult(null); setAnswer(null); setReport(null)
    try {
      const fixed = await backend.apply(source)
      setResult(fixed); setUndo(true)
      setStatus(t('library.repair.statusDone'))
    } catch (e) {
      setError(errorText(e)); setStatus(t('library.repair.statusFailed'))
      await backend.state().then((s) => setUndo(s.undo_available)).catch(() => {})
    } finally { inFlight.current = false; setBusy(false) }
  }

  async function restore() {
    if (inFlight.current) return
    inFlight.current = true; setBusy(true); setError(null)
    try { await backend.undo(); setUndo(false); setResult(null); setAnswer(null); setReport(null); setStatus(t('library.repair.statusRestored')) }
    catch (e) { setError(errorText(e)) }
    finally { inFlight.current = false; setBusy(false) }
  }

  async function contact() {
    setAnswer('broken'); setError(null)
    try { setReport(await backend.support()); setStatus(t('library.repair.statusCopied')) }
    catch (e) { setError(errorText(e)); setStatus(t('library.repair.statusCopyFailed')) }
  }

  return (
    <section className="grid justify-items-center gap-3 text-center" aria-label={t('library.repair.sectionLabel')}>
      <fieldset disabled={busy || undo} className="grid justify-items-center gap-2 disabled:opacity-60">
        {!forAchievements ? <Segmented value={mode} options={[{ value: 'offline', label: t('library.repair.modeOffline') }, { value: 'online', label: t('library.repair.modeOnline') }]} onChange={changeMode} label={t('library.repair.playMode')} /> : null}
        <Dropdown value={source} options={choices.map((s) => ({ value: s.id, label: s.label }))} onChange={setSource} label={forAchievements ? t('library.repair.achievementEmulator') : t('library.repair.repairSource')} className="w-56 text-left" />
      </fieldset>
      <p className="max-w-sm text-[11px] leading-relaxed text-muted-foreground">{t('library.repair.warning')}</p>
      {forAchievements ? <p className="max-w-sm text-[11px] leading-relaxed text-muted-foreground">{t('library.repair.achievementsHint')}</p> : mode === 'online' ? <p className="text-[11px] text-muted-foreground">{t('library.repair.onlineHint')}</p> : null}
      {forAchievements ? <Button onClick={() => run()} disabled={busy || undo || !selected}>{busy ? <Busy className="size-4" /> : null} {t('library.repair.switchTo', { label: selected?.label ?? t('library.repair.emulatorFallback') })}</Button> : <button type="button" onClick={() => void run()} disabled={busy || undo || !sources.length} aria-label={t('library.repair.startRepairLabel')} className="grid h-24 w-44 place-items-center text-primary transition-opacity hover:opacity-75 focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-primary disabled:cursor-default disabled:opacity-50">
        {busy ? <Busy className="size-9" /> : <svg viewBox={`0 0 ${MARK_W} ${MARK_H}`} className="w-36" aria-hidden="true"><path d={MARK_PATH} fill="currentColor" /></svg>}
      </button>}
      <p className="min-h-9 max-w-sm text-xs leading-relaxed" role="status" aria-live="polite" aria-atomic="true">{status}</p>
      {result && !answer ? <div className="flex gap-2">
        <Button size="sm" onClick={() => { setAnswer('working'); setStatus(portable ? t('library.repair.portableDone') : t('library.repair.workingDone')) }}><Check className="size-4" aria-hidden="true" /> {t('library.repair.working')}</Button>
        <Button size="sm" variant="outline" onClick={() => contact()}><X className="size-4" aria-hidden="true" /> {t('library.repair.notWorking')}</Button>
      </div> : null}
      {result?.warnings.length ? <details className="max-w-sm text-left text-xs text-muted-foreground"><summary>{t('library.repair.notes')}</summary><ul className="mt-2 grid gap-1">{result.warnings.map((warning, i) => <li key={i}>{warning}</li>)}</ul></details> : null}
      <div className="flex flex-wrap justify-center gap-2">
        {undo ? <Button size="sm" variant="ghost" disabled={busy} onClick={() => restore()}><RotateCcw className="size-3.5" aria-hidden="true" /> {t('library.repair.undo')}</Button> : null}
        <OpenStuckCache error={error} backend={backend} />
        {(answer === 'broken' || error) ? <Button size="sm" variant="ghost" disabled={busy} onClick={() => contact()}><LifeBuoy className="size-3.5" aria-hidden="true" /> {t('library.repair.copySupportReport')}</Button> : null}
        {report ? <Button size="sm" variant="outline" onClick={() => backend.openSupport().catch((e: unknown) => setError(errorText(e)))}>{t('library.repair.contactSupport')}</Button> : null}
      </div>
      {error ? <p className="max-w-sm break-words text-xs text-destructive" role="alert">{error}</p> : null}
    </section>
  )
}
