import { useCallback, useEffect, useState } from 'react'
import { Download, ShieldAlert, ShieldCheck } from '@/ui/pixel-icons'
import { AsciiBar, Button, Card, Label } from '@/ui'
import { call, errorText, isTauri, on } from '@/lib/bridge'
import { isWindowsHost, library, type LibraryGame } from '@/lib/library'
import { restoredLine, type FileFinding, type FilesRestored, type RestoreProgress } from '@/lib/release-files'
import { openSettingsSection } from '@/lib/window'
import { ManualSteps, covered, knownExcluded, type DefenderStatus, type ExcludeResult } from '@/settings/DefenderSection'
import { FoundList } from './FilesRow'
import { T, useT } from '@/i18n'

/** src-tauri antivirus.rs `Hit` and `Report`. */
type Hit = { file: string; threat: string; action: string; at: number }
/**
 * `fromList`: the release has a file list (release_files.rs), and `files`
 * names each missing or broken file with what it is.
 */
type Report = { missing: string[]; missingCount: number; hits: Hit[]; canRestore: boolean; fromList: boolean; files: FileFinding[] }

/** Play's own words when Windows said an antivirus stopped a file as a threat (library.rs, useLibrary.ts). */
const THREAT = /antivirus blocked/i
/** Play's own words for a file Kryoto installed that has gone: worth reading Windows Security's log for. */
const GONE = /is gone from the game's folder/i

const name = (file: string) => file.split('/').pop() ?? file
const when = (at: number) => new Date(at * 1000).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })
const did = (action: string) => {
  const a = action.toLowerCase()
  if (a.includes('quarantine')) return 'quarantined'
  if (a.includes('remove') || a.includes('clean')) return 'removed'
  if (a.includes('block')) return 'blocked'
  if (a.includes('allow')) return 'allowed'
  return 'flagged'
}

/** What it did, as a message's key. */
const DID: Record<ReturnType<typeof did>, string> = {
  quarantined: 'game.antivirus.didQuarantine',
  removed: 'game.antivirus.didRemove',
  blocked: 'game.antivirus.didBlock',
  allowed: 'game.antivirus.didAllow',
  flagged: 'game.antivirus.didFlag',
}

/**
 * What an antivirus did to this game, said plainly, with the way back: the
 * folder exclusion (the same one as Settings > Storage > Windows Security,
 * with Windows' administrator prompt) and the files fetched again over the
 * folder, which leaves saves and settings alone.
 *
 * Only Windows Security's own log is called Windows Security; files that are
 * gone with nothing in its log are only "missing" (src-tauri antivirus.rs).
 * Shows nothing when nothing is wrong.
 */
export function AntivirusCard({ game, running, error, onGetFiles }: { game: LibraryGame; running: boolean; error: string | null; onGetFiles: () => void }) {
  const t = useT()
  const [report, setReport] = useState<Report | null>(null)
  const [status, setStatus] = useState<DefenderStatus | null>(null)
  const [busy, setBusy] = useState<'exclude' | 'restore' | 'download' | null>(null)
  const [result, setResult] = useState<ExcludeResult | null>(null)
  const [failure, setFailure] = useState<string | null>(null)
  /** Get the files back from this PC: how far, and what it left. */
  const [restoring, setRestoring] = useState<RestoreProgress | null>(null)
  const [restored, setRestored] = useState<FilesRestored | null>(null)
  // Windows said so: an antivirus stopped it. Gone only: something took it, and the log may say what.
  const blocked = !!error && THREAT.test(error)
  const deep = blocked || (!!error && GONE.test(error))

  const load = useCallback(() => {
    if (!isTauri() || game.launcher) return
    void call<Report>('game_antivirus', { id: game.id, deep })
      .then(setReport)
      .catch(() => setReport(null))
  }, [game.id, game.launcher, deep])

  useEffect(() => {
    setReport(null)
    setResult(null)
    setFailure(null)
    setRestored(null)
    load()
  }, [load])
  useEffect(() => {
    const stops: (() => void)[] = []
    let cancelled = false
    const keep = (fn: () => void) => (cancelled ? fn() : stops.push(fn))
    void on('library-changed', load).then(keep)
    // A check against the release's file list finished (after an install, a failed start, Properties).
    void on<string>('files-checked', (id) => id === game.id && load()).then(keep)
    void on<RestoreProgress>('files-restore-progress', (p) => p.gameId === game.id && setRestoring(p)).then(keep)
    return () => {
      cancelled = true
      stops.forEach((f) => f())
    }
  }, [load, game.id])

  const found = !!report && (report.missingCount > 0 || report.hits.length > 0 || report.files.length > 0)
  // Asked only once there is something to say: it starts PowerShell.
  useEffect(() => {
    if (!isWindowsHost() || !(found || blocked)) return
    let cancelled = false
    void call<DefenderStatus>('defender_status').then((s) => !cancelled && setStatus(s)).catch(() => {})
    return () => {
      cancelled = true
    }
  }, [found, blocked])

  if (!report || !(found || blocked)) return null

  const hits = report.hits
  const byDefender = hits.length > 0
  const gone = hits.some((h) => ['quarantined', 'removed'].includes(did(h.action)))
  // Only broken emulator files, nothing missing: they are there, but not the release's.
  const onlyBroken = report.fromList && report.missingCount === 0 && report.files.length > 0
  const title = byDefender
    ? gone
      ? t('game.antivirus.removed')
      : t('game.antivirus.blockedFile')
    : blocked
      ? t('game.antivirus.blockedGame')
      : onlyBroken
        ? t('game.antivirus.damaged')
        : t('game.antivirus.missing')
  // Something to put back: a missing file, or one listed as broken.
  const restorable = report.missingCount > 0 || (report.fromList && report.files.length > 0)
  const defenderOn = !!status?.supported && !status.passive
  const excluded = !!status && (result?.ok || covered(game.installDir, knownExcluded(status)))
  const others = status?.others ?? []

  const exclude = async () => {
    setBusy('exclude')
    setFailure(null)
    setResult(null)
    try {
      const r = await call<ExcludeResult>('defender_exclude', { kind: 'game', game: game.id })
      setResult(r)
      if (r.ok) void call<DefenderStatus>('defender_status').then(setStatus).catch(() => {})
    } catch (e) {
      setFailure(errorText(e))
    } finally {
      setBusy(null)
    }
  }
  /** The whole game again over its folder: saves and settings stay. */
  const download = async () => {
    setBusy('download')
    setFailure(null)
    try {
      await call<string>('game_restore_files', { id: game.id })
      onGetFiles()
    } catch (e) {
      setFailure(errorText(e))
    } finally {
      setBusy(null)
    }
  }
  /**
   * With the release's file list, from this PC first (another copy of the
   * same bytes, the emulator Kryoto keeps, the kept download): only what is
   * not here needs the download. Without one, the download, as before.
   */
  const restore = async () => {
    if (!report.fromList) return download()
    setBusy('restore')
    setFailure(null)
    setRestored(null)
    setRestoring(null)
    try {
      setRestored(await library.filesRestore(game.id))
    } catch (e) {
      setFailure(errorText(e))
    } finally {
      setBusy(null)
      setRestoring(null)
      load()
    }
  }

  return (
    <Card className="grid gap-3 border-warning/50">
      <Label>{t('game.antivirus.antivirus')}</Label>
      <p className="flex items-center gap-2 text-sm font-bold text-foreground">
        <ShieldAlert className="size-4 shrink-0 text-warning" />
        {title}
      </p>

      {/* The release's file list names each file and what it is. */}
      {report.fromList && report.files.length > 0 ? <FoundList found={report.files} /> : null}
      {byDefender ? (
        <ul className="grid gap-1 text-xs text-muted-foreground">
          {hits.slice(0, 3).map((h) => (
            <li key={h.file} className="min-w-0">
              <b className="select-text break-all font-mono text-[11px] text-foreground">{h.file}</b> {t(DID[did(h.action)])}{' '}
              {h.at ? t('game.antivirus.onDate', { when: when(h.at) }) : ''}
              {h.threat ? <span className="block select-text text-[11px]">{t('game.antivirus.asThreat', { threat: h.threat })}</span> : null}
            </li>
          ))}
          {hits.length > 3 ? <li>{t('library.players.andMore', { count: hits.length - 3 })}</li> : null}
        </ul>
      ) : report.missingCount > 0 && !report.fromList ? (
        <p className="text-xs leading-relaxed text-muted-foreground">
          <T
            k="game.antivirus.goneNow"
            vars={{ count: report.missingCount }}
            tags={{
              files: () => (
                <>
                  <b className="select-text break-all font-mono text-[11px] text-foreground">{report.missing.slice(0, 3).map(name).join(', ')}</b>
                  {report.missingCount > 3 ? ` ${t('library.players.andMore', { count: report.missingCount - 3 })}` : ''}
                </>
              ),
            }}
          />
        </p>
      ) : null}

      <p className="text-xs leading-relaxed text-muted-foreground">
        {byDefender || blocked
          ? `${t('game.antivirus.oftenFlagged')} `
          : others.length > 0
            ? `${t('game.antivirus.others', { count: others.length, names: others.join(', ') })} `
            : onlyBroken
              ? `${t('game.antivirus.mayHaveChanged')} `
              : isWindowsHost()
                ? `${t('game.antivirus.notNamed')} `
                : `${t('game.antivirus.somethingRemovedThem')} `}
        {byDefender || blocked
          ? excluded
            ? t('game.antivirus.excluded')
            : t('game.antivirus.risk')
          : ''}
      </p>

      <div className="flex flex-wrap items-center gap-2">
        {isWindowsHost() && defenderOn && !excluded && (byDefender || blocked) ? (
          <Button size="sm" variant="primary" disabled={!!busy} onClick={() => void exclude()}>
            <ShieldCheck className="size-3" />
            {busy === 'exclude' ? t('settings.defender.waiting') : t('game.antivirus.excludeTheFolder')}
          </Button>
        ) : null}
        {restorable && report.canRestore && !restored?.left.length ? (
          <Button size="sm" variant={excluded || !(byDefender || blocked) ? 'primary' : 'outline'} disabled={!!busy || running} busy={busy === 'restore'} onClick={() => void restore()}>
            <Download className="size-3" />
            {t('game.repair.getTheFilesBack')}
          </Button>
        ) : null}
        {/* Not on this PC any more: the game again, over its folder. */}
        {restored?.left.length && report.canRestore ? (
          <Button size="sm" variant="primary" disabled={!!busy || running} busy={busy === 'download'} onClick={() => void download()}>
            <Download className="size-3" />
            {t('game.repair.downloadAgain')}{restored.downloadSize ? ` (${restored.downloadSize})` : ''}
          </Button>
        ) : null}
        {isWindowsHost() ? (
          <Button size="sm" variant="ghost" onClick={() => openSettingsSection('storage', 'defender')}>
            {t('game.antivirus.windowsSecuritySettings')}
          </Button>
        ) : null}
      </div>
      {isWindowsHost() && defenderOn && !excluded && (byDefender || blocked) ? (
        <p className="text-[10px] text-muted-foreground">{t('settings.defender.asksPermission')}</p>
      ) : null}
      {busy === 'restore' && restoring ? (
        <div role="status" aria-live="polite" className="grid gap-1.5">
          <p className="text-[11px] text-muted-foreground">{restoring.text}</p>
          <AsciiBar fraction={restoring.percent == null ? null : restoring.percent / 100} cells={24} />
        </div>
      ) : null}
      {restored ? <p role="status" className="text-[11px] text-foreground">{restoredLine(t, restored)}</p> : null}
      {restorable && !report.canRestore ? (
        <p className="text-[11px] text-muted-foreground">{t('game.antivirus.notFromKryo')}</p>
      ) : null}
      {restorable && report.canRestore && running ? <p className="text-[11px] text-muted-foreground">{t('game.repair.closeTheGameBeforeGetting')}</p> : null}
      {result?.ok ? (
        <p className="flex items-center gap-2 text-[11px] text-success">
          <ShieldCheck className="size-3.5" />
          {t('game.antivirus.skipsNow')}
        </p>
      ) : null}
      {result && !result.ok ? <ManualSteps reason={result.reason} message={result.message} paths={[game.installDir]} /> : null}
      {failure ? <p className="text-[11px] text-destructive">{failure}</p> : null}
    </Card>
  )
}
