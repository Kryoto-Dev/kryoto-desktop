import { useEffect, useState } from 'react'
import { Button, Section, inputCls } from '@/ui'
import { ArrowUpRight, RotateCw, Server } from '@/ui/pixel-icons'
import { errorText } from '@/lib/bridge'
import { formatBytes, formatSpeed } from '@/lib/downloads'
import { NODE_INVITE_ID, checkNodeInvite, useNodeInvite, type NodeFit } from '@/lib/node-invite'
import { openStorePage } from '@/lib/window'
import { NewHere } from '@/ui/FeatureNotice'
import { CONNECT_ID, ConnectChoice } from '@/settings/ConnectChoice'
import { ShareSection } from '@/settings/ShareSection'
import { forgetNodesState, nodesApi, type NodesStatus } from '@/lib/node-catalog'
import { settingsApi, type Settings } from '@/lib/settings'
import { takenLabel } from '@/lib/screenshots'
import { useT } from '@/i18n'

/** Where the directory came from, in words; src-tauri/src/nodes/directory.rs names the places. */
function fromWords(from: string, t: ReturnType<typeof useT>): string {
  if (from === 'kept') return t('settings.nodes.fromKept')
  if (from === 'built in') return t('settings.nodes.fromBuiltIn')
  if (from === 'a directory host') return t('settings.nodes.fromHost')
  if (from === 'a node') return t('settings.nodes.fromNode')
  return from
}

/**
 * "Your PC could run a Kryoto node", with what was measured, and the way to
 * apply on kryo.to (where the local-law check is). Only on a PC that measured
 * up and an account that is no keeper yet (lib/node-invite.ts); never a pop-up,
 * only the "new" dot on Downloads in the Settings rail and here.
 */
function NodeInvite({ fit }: { fit: NodeFit }) {
  const t = useT()
  const speed = formatSpeed(fit.bitsPerSec / 8, true)
  const free = formatBytes(fit.freeBytes)
  return (
    <div className="kryo-radius grid gap-2 border border-border bg-card px-4 py-3">
      <p className="m-0 flex items-center gap-2 text-xs font-bold text-foreground">
        <Server className="size-3.5 shrink-0" aria-hidden />
        {t('settings.nodes.invite.title')}
        <NewHere id={NODE_INVITE_ID} />
      </p>
      <p className="m-0 text-[11px] leading-relaxed text-muted-foreground">
        {t(fit.ssd ? 'settings.nodes.invite.measuredSsd' : 'settings.nodes.invite.measured', { speed, free })} {t('settings.nodes.invite.body')}
      </p>
      <Button size="sm" className="w-fit" onClick={() => openStorePage('/apply?role=node')}>
        {t('settings.nodes.invite.apply')}
        <ArrowUpRight className="size-3" aria-hidden />
      </Button>
    </div>
  )
}

/**
 * Settings > Downloads > Kryoto Nodes: How Kryoto connects (Automatic, or only
 * Kryoto's servers: settings/ConnectChoice.tsx, the same choice the first
 * start asks), the directory the nodes are found through, and what this PC
 * holds from them now. With only Kryoto's servers, everything comes from
 * kryo.to and Kryoto's storage, and the Store has no copy to show when kryo.to
 * is down. Players who had Desktop before the choice get the new-setting dot.
 */
export function NodesSection({
  s,
  set,
  patch,
  signedIn,
  onSaved,
}: {
  s: Settings
  set: <K extends keyof Settings>(k: K, v: Settings[K]) => void
  patch: (p: Partial<Settings>) => void
  signedIn: boolean
  onSaved: (s: Settings) => void
}) {
  const t = useT()
  const [status, setStatus] = useState<NodesStatus | null>(null)
  const [checking, setChecking] = useState(false)
  const [draft, setDraft] = useState(s.nodesDirectoryUrl ?? '')
  const [problem, setProblem] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)
  const on = s.connect !== 'kryoto'
  const invite = useNodeInvite(true)
  // Opening these settings looks again: a fast install may have finished since.
  useEffect(() => void checkNodeInvite(), [])

  useEffect(() => setDraft(s.nodesDirectoryUrl ?? ''), [s.nodesDirectoryUrl])
  // Asked again once a change here has been saved (the page saves a moment after a switch).
  useEffect(() => {
    let live = true
    const timer = window.setTimeout(() => {
      forgetNodesState()
      void nodesApi
        .status()
        .then((st) => live && setStatus(st))
        .catch(() => live && setStatus(null))
    }, 600)
    return () => {
      live = false
      window.clearTimeout(timer)
    }
  }, [on, s.nodesDirectoryUrl])

  const check = () => {
    setChecking(true)
    void nodesApi
      .refresh()
      .then(setStatus)
      .catch((e: unknown) => setProblem(errorText(e)))
      .finally(() => setChecking(false))
  }
  // Saved by itself, not with the page's other switches: src-tauri checks the address and says what is wrong with it.
  const applyDirectory = () => {
    setSaving(true)
    setProblem(null)
    void settingsApi
      .get()
      .then((latest) => settingsApi.save({ ...latest, nodesDirectoryUrl: draft.trim() }))
      .then((saved) => {
        onSaved(saved)
        setDraft(saved.nodesDirectoryUrl ?? '')
      })
      .catch((e: unknown) => setProblem(errorText(e)))
      .finally(() => setSaving(false))
  }

  const dir = status?.directory ?? null
  const copy = status?.catalog ?? null
  return (
    <Section title={t('settings.nodes.title')} anchor="kryoto-nodes" hint={t('settings.nodes.hint')}>
      {invite ? <NodeInvite fit={invite} /> : null}
      <ConnectChoice value={s.connect} onChange={(v) => set('connect', v)} anchor="connect" tag={<NewHere id={CONNECT_ID} />} />
      {/* Share with other players: offered only under Automatic (it says why otherwise). */}
      <ShareSection s={s} set={set} patch={patch} signedIn={signedIn} />
      <label className="grid gap-1.5 text-[10px] uppercase tracking-wider text-muted-foreground">
        {t('settings.nodes.directory')}
        <span className="flex flex-wrap items-center gap-2">
          <input
            className={`${inputCls} min-w-56 grow`}
            type="url"
            value={draft}
            disabled={!on}
            onChange={(e) => setDraft(e.target.value)}
            placeholder="https://"
            spellCheck={false}
          />
          <Button size="sm" onClick={applyDirectory} disabled={!on || saving || draft.trim() === (s.nodesDirectoryUrl ?? '')}>
            {t('settings.nodes.applyDirectory')}
          </Button>
        </span>
      </label>
      <p className="text-[11px] leading-relaxed text-muted-foreground">{t('settings.nodes.directoryHint')}</p>
      {problem ? <p className="text-[11px] text-destructive">{problem}</p> : null}

      {on ? (
        <div className="kryo-radius grid gap-1.5 bg-card px-4 py-3 text-[11px] leading-relaxed text-muted-foreground" role="status">
          <p className="m-0">
            {dir
              ? t('settings.nodes.directoryLine', { seq: dir.seq, from: fromWords(dir.from, t), count: dir.nodes })
              : t('settings.nodes.noDirectory')}
            {dir ? <span className={dir.stale ? 'text-warning' : undefined}> {dir.stale ? t('settings.nodes.stale') : t('settings.nodes.fresh')}</span> : null}
          </p>
          <p className="m-0">{copy ? t('settings.nodes.catalogLine', { time: takenLabel(copy.issued) }) : t('settings.nodes.noCatalog')}</p>
          <p className="m-0">
            {status?.pass
              ? t(status.pass.guest ? 'settings.nodes.guestPass' : 'settings.nodes.pass', { time: takenLabel(status.pass.notAfter) })
              : t('settings.nodes.noPass')}
          </p>
          <p className="m-0">{t('settings.nodes.keys', { count: status?.bundleKeys ?? 0, kept: status?.keptGameKeys ?? 0 })}</p>
          {status?.dropped.length ? (
            <div className="grid gap-0.5">
              <p className="m-0">{t('settings.nodes.dropped', { count: status.dropped.length })}</p>
              <ul className="m-0 grid list-disc gap-0.5 pl-5">
                {status.dropped.map((d, i) => (
                  <li key={`${d.node}-${i}`} className="break-all">
                    {d.node}: {d.why}
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
          <Button size="sm" variant="ghost" className="w-fit" busy={checking} onClick={check}>
            <RotateCw className="size-3" aria-hidden />
            {t('settings.nodes.checkNow')}
          </Button>
        </div>
      ) : null}
    </Section>
  )
}
