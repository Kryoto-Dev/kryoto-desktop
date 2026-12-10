import { useEffect, useState } from 'react'
import { ArrowUpRight, RotateCw } from '@/ui/pixel-icons'
import { AsciiBar, Busy, Button, Caption, Modal } from '@/ui'
import { DIRECT_DOWNLOAD, explainUpdateError, updateFraction, updates, useUpdates } from '@/lib/updates'
import { openExternal } from '@/lib/window'
import { errorText } from '@/lib/bridge'
import { usePromptTurn } from '@/lib/prompts'
import { T, useI18n } from '@/i18n'

/**
 * Offer a new version; never take the decision. Installing means restarting,
 * and a game or a download may be running, so the player picks the moment:
 * Update now installs and restarts, Later asks again next launch. Checked
 * once per launch, not on a timer, so it never interrupts a session; except
 * Kryoto Desktop Preview, which looks every 15 minutes, and asks again for a
 * build newer than the one put off.
 */
export function UpdatePrompt({ busy }: { busy: { games: number; downloads: number } }) {
  const { t } = useI18n()
  const state = useUpdates()
  // "Later" is for this version: a newer one (the Preview gets one per push) asks again.
  const [dismissedFor, setDismissedFor] = useState<string | null>(null)
  const [changelogError, setChangelogError] = useState<string | null>(null)

  async function openChangelog() {
    setChangelogError(null)
    try {
      await openExternal('https://kryo.to/changelog')
    } catch (error) {
      setChangelogError(t('update.browserError', { error: errorText(error) }))
    }
  }

  useEffect(() => {
    void updates.loadVersion()
    void updates.checkOnLaunch()
  }, [])

  const { update } = state
  const dismissed = !!update && dismissedFor === update.version
  const setDismissed = (on: boolean) => setDismissedFor(on && update ? update.version : null)
  const working = state.status === 'downloading' || state.status === 'ready'
  // Installing (e.g. from About after clicking "Later") un-dismisses this version
  // so a subsequent install failure stays visible with its error and download link.
  useEffect(() => {
    if (working) setDismissedFor(null)
  }, [working])
  // The check at launch reached neither GitHub nor kryo.to: said once in a few
  // days, with the download by hand, rather than never (KB-0352).
  const [unreachableSeen, setUnreachableSeen] = useState(() => recentlyTold())
  const unreachable = !update && state.status === 'failed' && state.unreachable && !unreachableSeen
  const turn = usePromptTurn('update', (!!update && (!dismissed || working)) || unreachable)
  if (!turn) return null
  if (unreachable) {
    const close = () => {
      remember()
      setUnreachableSeen(true)
    }
    return (
      <Modal
        title={t('update.unreachableTitle')}
        onClose={close}
        footer={
          <>
            <Button onClick={close}>{t('update.later')}</Button>
            <Button
              variant="primary"
              onClick={() => {
                close()
                void openExternal(DIRECT_DOWNLOAD).catch(() => {})
              }}
            >
              {t('update.downloadPage')} <ArrowUpRight className="size-3" aria-hidden />
            </Button>
          </>
        }
      >
        <p className="text-xs leading-relaxed text-foreground">{t('update.unreachableBody')}</p>
      </Modal>
    )
  }
  if (!update) return null
  const problem = state.status === 'failed' ? explainUpdateError(state.error, t) : null
  // The same version: the AppImage for older systems on a system that runs the one for
  // newer systems moves over (src-tauri/src/update_target.rs). Nothing new to read about.
  const moveOver = update.version === state.current

  return (
    <Modal
      title={t('update.available')}
      onClose={() => !working && setDismissed(true)}
      footer={
        <>
          <Button onClick={() => setDismissed(true)} disabled={working}>
            {t('update.later')}
          </Button>
          <Button variant="primary" onClick={() => updates.install()} disabled={working}>
            {state.status === 'failed' ? t('update.tryAgain') : t('update.updateNow')}
          </Button>
        </>
      }
    >
      <div className="grid gap-4">
        <p className="text-xs leading-relaxed text-foreground">
          <T k={moveOver ? 'update.moveOver' : 'update.isOut'} vars={{ version: update.version }} tags={{ b: (c) => <b>{c}</b> }} />
        </p>
        {moveOver ? null : (
          <>
            <dl className="grid gap-1 text-[10px] uppercase tracking-wider">
              <Row k={t('update.youHave')} v={state.current || '-'} />
              <Row k={t('update.newVersion')} v={update.version} strong />
              {update.date && Number.isFinite(Date.parse(update.date)) ? <Row k={t('update.released')} v={new Date(update.date).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })} /> : null}
            </dl>
            <Button size="sm" className="justify-self-start" onClick={() => openChangelog()}>
              {t('update.viewChangelog')} <ArrowUpRight className="size-3" aria-hidden />
            </Button>
          </>
        )}
        {changelogError ? <p role="alert" className="text-[11px] text-destructive">{changelogError}</p> : null}
        {busy.games > 0 || busy.downloads > 0 ? (
          <p className="text-[11px] leading-relaxed text-muted-foreground">
            {busy.games > 0 ? `${t('update.gamesRunning', { count: busy.games })} ` : ''}
            {busy.downloads > 0 ? t('update.downloadsPause') : ''}
          </p>
        ) : null}
        {working ? (
          <div className="grid gap-1.5">
            <AsciiBar fraction={updateFraction(state)} cells={24} />
            <Caption>{state.status === 'ready' ? t('update.restarting') : t('update.downloading')}</Caption>
          </div>
        ) : null}
        {state.status === 'failed' ? (
          <div className="grid gap-2">
            <p role="alert" className="text-[11px] leading-relaxed text-destructive">
              {problem?.headline ?? state.error}
            </p>
            {problem?.manual ? <ManualDownload /> : null}
          </div>
        ) : null}
      </div>
    </Modal>
  )
}

/** "Check for updates" with its answer, for About. `onInstall` closes About: the prompt shows the progress. */
export function UpdateCheck({ onInstall }: { onInstall: () => void }) {
  const { t } = useI18n()
  const state = useUpdates()
  useEffect(() => void updates.loadVersion(), [])
  const problem = state.status === 'failed' ? explainUpdateError(state.error, t) : null
  const line =
    state.status === 'checking'
      ? t('update.checking')
      : state.status === 'current'
        ? t('update.newest')
        : state.status === 'available' && state.update
          ? state.update.version === state.current
            ? t('update.moveOverAvailable')
            : t('update.versionAvailable', { version: state.update.version })
          : state.status === 'downloading' || state.status === 'ready'
            ? t('update.updating')
            : state.status === 'failed'
              ? (problem?.headline ?? state.error ?? t('update.checkFailed'))
              : null
  return (
    <div className="grid justify-items-center gap-2">
      <div className="flex gap-2">
        <Button size="sm" onClick={() => updates.check()} disabled={state.status === 'checking' || state.status === 'downloading'}>
          {state.status === 'checking' ? <Busy className="size-3" /> : <RotateCw className="size-3" />}
          {t('update.check')}
        </Button>
        {state.status === 'available' ? (
          <Button
            size="sm"
            variant="primary"
            onClick={() => {
              void updates.install()
              onInstall()
            }}
          >
            {t('update.updateNow')}
          </Button>
        ) : null}
      </div>
      {line ? <p className="max-w-xs text-[11px] leading-relaxed text-muted-foreground">{line}</p> : null}
      {problem?.manual ? <ManualDownload /> : null}
    </div>
  )
}

/** The newest version's download page, for when the app cannot update itself. */
function ManualDownload() {
  const { t } = useI18n()
  return (
    <Button size="sm" className="justify-self-start" onClick={() => void openExternal(DIRECT_DOWNLOAD).catch(() => {})}>
      {t('update.downloadYourself')} <ArrowUpRight className="size-3" aria-hidden />
    </Button>
  )
}

const TOLD_KEY = 'kryoto.update-unreachable-told'
const TOLD_EVERY_MS = 3 * 24 * 3600 * 1000

function recentlyTold(): boolean {
  try {
    return Date.now() - Number(localStorage.getItem(TOLD_KEY) ?? 0) < TOLD_EVERY_MS
  } catch {
    return false
  }
}

function remember() {
  try {
    localStorage.setItem(TOLD_KEY, String(Date.now()))
  } catch {
    /* only a reminder */
  }
}

function Row({ k, v, strong = false }: { k: string; v: string; strong?: boolean }) {
  return (
    <div className="flex justify-between gap-3">
      <dt className="text-muted-foreground">{k}</dt>
      <dd className={strong ? 'text-foreground' : 'text-foreground/80'}>{v}</dd>
    </div>
  )
}
