import { useEffect, useState } from 'react'
import { Button, Modal } from '@/ui'
import { on } from '@/lib/bridge'
import { cloudSaves, formatAgo, formatBytes, type IdFolder, type SavesAnswer, type SavesPrompt } from '@/lib/cloud-saves'
import { useI18n } from '@/i18n'

/**
 * The question Play asks when the account has newer saves than this PC
 * (src-tauri saves/sync.rs `ask`): whose saves the game starts with. Play
 * waits for the answer; closing the dialog starts the game as it is.
 *
 * Also the one for saves left under an earlier Steam id (KB-0376,
 * `offer_stranded`): bring them over, with both folders backed up first.
 */
export function CloudSavesPrompt() {
  const { t } = useI18n()
  const [prompt, setPrompt] = useState<SavesPrompt | null>(null)

  useEffect(() => {
    const stops: (() => void)[] = []
    let cancelled = false
    const keep = (fn: () => void) => (cancelled ? fn() : stops.push(fn))
    void on<SavesPrompt>('cloud-saves-prompt', setPrompt).then(keep)
    void on<{ gameId: string }>('cloud-saves-prompt-done', (e) => setPrompt((p) => (p?.gameId === e.gameId ? null : p))).then(keep)
    return () => {
      cancelled = true
      stops.forEach((s) => s())
    }
  }, [])

  if (!prompt) return null
  const answer = (choice: SavesAnswer) => {
    void cloudSaves.answer(prompt.gameId, choice).catch(() => {})
    setPrompt(null)
  }
  if (prompt.kind === 'idMoved') return <EarlierSaves title={prompt.title} earlier={prompt.earlier} current={prompt.current} answer={answer} />
  const conflict = prompt.kind === 'conflict'
  const from = prompt.cloud.machine ?? t('shell.cloudSaves.anotherPc')

  return (
    <Modal
      title={conflict ? t('shell.cloudSaves.whichTitle', { title: prompt.title }) : t('shell.cloudSaves.newerTitle', { title: prompt.title })}
      onClose={() => answer('later')}
      footer={
        <>
          <Button variant="ghost" onClick={() => answer('later')}>{conflict ? t('shell.cloudSaves.decideLater') : t('shell.cloudSaves.notNow')}</Button>
          {conflict ? <Button onClick={() => answer('local')}>{t('shell.cloudSaves.keepLocal')}</Button> : null}
          <Button variant="primary" onClick={() => answer('cloud')}>{conflict ? t('shell.cloudSaves.useAccount') : t('shell.cloudSaves.putHere')}</Button>
        </>
      }
    >
      <div className="grid gap-4 text-xs leading-relaxed text-muted-foreground">
        <p>
          {conflict
            ? t('shell.cloudSaves.conflictBody', { machine: from })
            : sentence(t('shell.cloudSaves.newerBody', { machine: from }), !prompt.cloud.machine)}
        </p>
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5">
          <dt className="text-[10px] uppercase tracking-wider">{t('shell.cloudSaves.yourAccount')}</dt>
          <dd className="m-0 text-foreground">
            {from}, {formatAgo(t, prompt.cloud.createdAt)} · {t('shell.cloudSaves.files', { count: prompt.cloud.files })} · {formatBytes(prompt.cloud.size)}
          </dd>
          <dt className="text-[10px] uppercase tracking-wider">{t('shell.cloudSaves.thisPc')}</dt>
          <dd className="m-0 text-foreground">
            {prompt.local.changedAt ? t('shell.cloudSaves.changed', { ago: formatAgo(t, prompt.local.changedAt) }) : t('shell.cloudSaves.noSavesYet')} · {t('shell.cloudSaves.files', { count: prompt.local.files })} · {formatBytes(prompt.local.bytes)}
          </dd>
        </dl>
        <p className="text-[11px]">{t(conflict ? 'shell.cloudSaves.decideLaterHint' : 'shell.cloudSaves.notNowHint')}</p>
      </div>
    </Modal>
  )
}

/** "another PC" may start the sentence; a PC's own name keeps its letters. */
const sentence = (text: string, capital: boolean) => (capital ? text.charAt(0).toUpperCase() + text.slice(1) : text)

/** One side of the Steam id question: where, how much, how recent. */
function folderLine(t: ReturnType<typeof useI18n>['t'], f: IdFolder): string {
  return `${f.changedAt ? t('shell.cloudSaves.changed', { ago: formatAgo(t, f.changedAt) }) : t('shell.cloudSaves.noSavesYet')} · ${t('shell.cloudSaves.files', { count: f.files })} · ${formatBytes(f.bytes)}`
}

/**
 * KB-0376: the game was moved to the account's Steam id when the player
 * signed in, and its earlier saves stayed under the id it had as a guest.
 */
function EarlierSaves({ title, earlier, current, answer }: { title: string; earlier: IdFolder; current: IdFolder; answer: (choice: SavesAnswer) => void }) {
  const { t } = useI18n()
  return (
    <Modal
      title={t('shell.cloudSaves.earlierTitle', { title })}
      onClose={() => answer('later')}
      footer={
        <>
          <Button variant="ghost" onClick={() => answer('never')}>
            {t('shell.cloudSaves.dontAskAgain')}
          </Button>
          <Button variant="ghost" onClick={() => answer('later')}>
            {t('shell.cloudSaves.notNow')}
          </Button>
          <Button variant="primary" onClick={() => answer('bring')}>
            {t('shell.cloudSaves.bringOver')}
          </Button>
        </>
      }
    >
      <div className="grid gap-4 text-xs leading-relaxed text-muted-foreground">
        <p>{t('shell.cloudSaves.earlierBody')}</p>
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5">
          <dt className="text-[10px] uppercase tracking-wider">{t('shell.cloudSaves.earlierSaves')}</dt>
          <dd className="m-0 grid min-w-0 text-foreground">
            <span>{folderLine(t, earlier)}</span>
            <span className="kryo-ascii-art select-text break-all text-[11px] text-muted-foreground">{earlier.path}</span>
          </dd>
          <dt className="text-[10px] uppercase tracking-wider">{t('shell.cloudSaves.gameUses')}</dt>
          <dd className="m-0 grid min-w-0 text-foreground">
            <span>{folderLine(t, current)}</span>
            <span className="kryo-ascii-art select-text break-all text-[11px] text-muted-foreground">{current.path}</span>
          </dd>
        </dl>
        <p className="text-[11px]">{t('shell.cloudSaves.bringOverHint')}</p>
      </div>
    </Modal>
  )
}
