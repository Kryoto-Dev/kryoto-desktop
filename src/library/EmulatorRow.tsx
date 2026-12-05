import { useCallback, useEffect, useRef, useState } from 'react'
import { Check, LifeBuoy, RotateCcw, X } from '@/ui/pixel-icons'
import { Busy, Button, Section } from '@/ui'
import { T, useT } from '@/i18n'
import { errorText, on } from '@/lib/bridge'
import { library, type GameEmulators } from '@/lib/library'
import { OpenStuckCache, type RepairBackend, type RepairProgress } from './RepairPanel'

/**
 * Properties > Emulator: which Steam emulator the game uses now, in plain
 * words, and every other one that fits it, one press each, with what each is
 * good for. The owner asked for switching to be easy to find, not hidden
 * behind Repair (2026-11-22).
 *
 * Everything comes from one call (repair.rs `game_emulators`), and a switch is
 * the existing engine (`repair_switch`: Undo of what Kryoto put in, then
 * Repair's `apply`, which keeps a copy of every file it replaces). Progress
 * shows in place; after it, Working / Not working, and Back to the release's
 * own files whenever Kryoto has a copy.
 */
export function EmulatorRow({ gameId, backend }: { gameId: string; backend: RepairBackend }) {
  const t = useT()
  const [state, setState] = useState<GameEmulators | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
  const [status, setStatus] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [done, setDone] = useState<string | null>(null)
  const [answer, setAnswer] = useState<'working' | 'broken' | null>(null)
  /** What the switch noted, in a player's words (repair.rs `plain_warning`): a DRM wrapper it could not take off. */
  const [notes, setNotes] = useState<string[]>([])
  const inFlight = useRef(false)

  const load = useCallback(() => {
    void library
      .emulators(gameId)
      .then(setState)
      .catch((e: unknown) => setError(errorText(e)))
  }, [gameId])
  useEffect(load, [load])
  useEffect(() => {
    const stops: (() => void)[] = []
    let cancelled = false
    const keep = (fn: () => void) => (cancelled ? fn() : stops.push(fn))
    void on<RepairProgress>('repair-progress', (p) => {
      if (p.gameId === gameId) setStatus(p.text + (p.percent != null ? ` ${p.percent}%` : ''))
    }).then(keep)
    // A fix from kryo.to applied below, or a switch made elsewhere: read again.
    void on('library-changed', () => { if (!inFlight.current) load() }).then(keep)
    // The release's file list arrived (Files, below): what it came with.
    void on<string>('files-checked', (id) => { if (id === gameId && !inFlight.current) load() }).then(keep)
    return () => {
      cancelled = true
      stops.forEach((f) => f())
    }
  }, [gameId, load])

  const act = async (label: string, work: () => Promise<unknown>, after: string) => {
    if (inFlight.current) return
    inFlight.current = true
    setBusy(label)
    setError(null)
    setDone(null)
    setAnswer(null)
    setStatus(null)
    setNotes([])
    try {
      await work()
      setDone(after)
    } catch (e) {
      setError(errorText(e))
    } finally {
      inFlight.current = false
      setBusy(null)
      setStatus(null)
      load()
    }
  }
  const switchTo = (id: string, label: string) =>
    act(
      label,
      async () => setNotes((await library.switchEmulator(gameId, id)).warnings.filter((w) => /No licenses|DRM wrapper/.test(w))),
      t('library.emulator.nowUsing', { label }),
    )
  const restore = () => act('restore', () => backend.undo(), t('library.repair.backToOwnDone'))
  const report = async () => {
    setAnswer('broken')
    try {
      await backend.support()
      setDone(t('library.emulator.reportCopied'))
    } catch (e) {
      setError(errorText(e))
    }
  }

  if (!state) {
    return (
      <Section title={t('library.emulator.title')}>
        {error ? <p role="alert" className="text-xs text-destructive">{error}</p> : <p role="status" className="flex items-center gap-2 text-xs text-muted-foreground"><Busy className="size-3.5" /> {t('library.emulator.looking')}</p>}
      </Section>
    )
  }

  const now = state.current ?? t('library.emulator.notKnown')
  return (
    <Section
      title={t('library.emulator.title')}
      hint={t('library.emulator.hint')}
    >
      <div className="grid gap-1">
        <p className="text-sm text-foreground">
          <T k="library.emulator.now" vars={{ now }} tags={{ b: (c) => <b>{c}</b> }} />
        </p>
        {state.switched ? (
          <p className="text-[11px] text-muted-foreground">
            {state.release
              ? t('library.emulator.putInRelease', { release: state.release })
              : state.original
                ? t('library.emulator.putInOriginal', { original: state.original.replace(/^Steam \+ /, '') })
                : t('library.emulator.putInBack')}
          </p>
        ) : state.release ? (
          <p className="text-[11px] text-muted-foreground">{t('library.emulator.releaseCameWith', { release: state.release })}</p>
        ) : null}
        {state.releaseOff ? <p className="text-[11px] text-muted-foreground">{t('library.emulator.releaseOff')}</p> : null}
        {state.keptOwn.length ? (
          <p className="text-[11px] text-muted-foreground">
            {state.keptOwn.length > 3 ? (
              <T
                k="library.emulator.keptOwnMore"
                vars={{ files: state.keptOwn.slice(0, 3).join(', '), more: state.keptOwn.length - 3 }}
                tags={{ files: (c) => <span className="select-text break-all font-mono">{c}</span> }}
              />
            ) : (
              <T
                k="library.emulator.keptOwn"
                vars={{ count: state.keptOwn.length, files: state.keptOwn.slice(0, 3).join(', ') }}
                tags={{ files: (c) => <span className="select-text break-all font-mono">{c}</span> }}
              />
            )}
          </p>
        ) : null}
      </div>
      {state.interrupted ? <p role="alert" className="text-xs text-destructive">{t('library.emulator.interrupted')}</p> : null}
      {state.blocked ? (
        <p className="text-xs text-muted-foreground">{state.blocked}</p>
      ) : (
        <ul className="grid gap-2" aria-label={t('library.emulator.switchToLabel')}>
          {state.choices.map((c) => (
            <li key={c.id} className="kryo-radius flex items-center gap-3 border border-border p-3">
              <span className="grid min-w-0 grow gap-0.5">
                <span className="text-xs font-bold text-foreground">{c.label}</span>
                <span className="text-[11px] leading-snug text-muted-foreground">{c.purpose}</span>
              </span>
              <Button size="sm" variant="outline" disabled={!!busy || state.interrupted} busy={busy === c.label} onClick={() => void switchTo(c.id, c.label)}>
                {t('library.emulator.switch')}
              </Button>
            </li>
          ))}
        </ul>
      )}
      {busy && status ? (
        <p role="status" aria-live="polite" className="text-xs text-muted-foreground">
          {status}
        </p>
      ) : null}
      {done ? (
        <p role="status" className="text-xs text-foreground">
          {done}
        </p>
      ) : null}
      {notes.map((n) => (
        <p key={n} className="text-[11px] leading-snug text-warning">
          {n}
        </p>
      ))}
      {done && state.switched && !answer && !busy ? (
        <div className="flex flex-wrap gap-2">
          <Button size="sm" onClick={() => { setAnswer('working'); setDone(t('library.emulator.workingDone')) }}>
            <Check className="size-3.5" aria-hidden /> {t('library.repair.working')}
          </Button>
          <Button size="sm" variant="outline" onClick={() => void report()}>
            <X className="size-3.5" aria-hidden /> {t('library.repair.notWorking')}
          </Button>
        </div>
      ) : null}
      <div className="flex flex-wrap gap-2">
        {state.undo ? (
          <Button size="sm" variant="ghost" disabled={!!busy} busy={busy === 'restore'} onClick={() => void restore()}>
            <RotateCcw className="size-3.5" aria-hidden /> {t('library.repair.backToOwn')}
          </Button>
        ) : null}
        <OpenStuckCache error={error} backend={backend} />
        {answer === 'broken' || error ? (
          <Button size="sm" variant="ghost" onClick={() => backend.openSupport().catch((e: unknown) => setError(errorText(e)))}>
            <LifeBuoy className="size-3.5" aria-hidden /> {t('library.repair.contactSupport')}
          </Button>
        ) : null}
      </div>
      {error ? <p role="alert" className="break-words text-xs text-destructive">{error}</p> : null}
    </Section>
  )
}
