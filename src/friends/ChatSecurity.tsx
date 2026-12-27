import { useCallback, useEffect, useState } from 'react'
import { useI18n } from '@/i18n'
import { Copy, KeyRound, Laptop, Globe, Trash2 } from '@/ui/pixel-icons'
import { errorText } from '@/lib/bridge'
import {
  chatBackupCreate,
  chatBackupDelete,
  chatBackupStatus,
  chatDeviceRevoke,
  chatDevices,
  chatExportHistory,
  here,
  Here,
  type BackupStatus,
  type MyDevice,
} from '@/lib/chat'
import { QrCode } from '@/settings/QrCode'
import { Busy, Button, Caption, Check, Modal } from '@/ui'

function day(ms: number, t: ReturnType<typeof useI18n>['t']): string {
  return ms ? new Date(ms).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' }) : t('chat.security.never')
}

/**
 * The account's key backup and chat devices. The recovery code is shown
 * once, here, right after it is made; nothing else ever displays it.
 */
export function ChatSecurity({ onClose }: { onClose: () => void }) {
  const { t } = useI18n()
  const [backup, setBackup] = useState<BackupStatus | null>(null)
  const [devices, setDevices] = useState<MyDevice[] | null>(null)
  const [code, setCode] = useState<string | null>(null)
  const [wroteDown, setWroteDown] = useState(false)
  // A QR is easy to photograph from across a room: shown only when asked for.
  const [showQr, setShowQr] = useState(false)
  const [confirm, setConfirm] = useState<'delete-backup' | 'new-code' | MyDevice | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [saved, setSaved] = useState<string | null>(null)

  const load = useCallback(() => {
    void chatBackupStatus().then(setBackup).catch((e) => setError(errorText(e)))
    void chatDevices().then(setDevices).catch((e) => setError(errorText(e)))
  }, [])
  useEffect(load, [load])

  const act = async (work: () => Promise<void>) => {
    setBusy(true)
    setError(null)
    setConfirm(null)
    try {
      await work()
      load()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }

  const create = () =>
    act(async () => {
      setWroteDown(false)
      setCode(await chatBackupCreate())
    })

  if (code) {
    return (
      <Modal
        title={t('chat.security.codeTitle')}
        onClose={() => wroteDown && setCode(null)}
        footer={
          <Button variant="primary" disabled={!wroteDown} onClick={() => setCode(null)}>
            {t('chat.security.done')}
          </Button>
        }
      >
        <p className="text-sm text-foreground">
          {t('chat.security.codeIntro')}
        </p>
        <code className="kryo-radius block select-all border border-border bg-background p-3 font-mono text-sm leading-relaxed tracking-wider text-foreground">
          {code}
        </code>
        {showQr ? (
          <QrCode text={code} label={t('chat.security.codeAsQr')} className="kryo-radius mx-auto size-44" />
        ) : (
          <Button size="sm" className="mx-auto" onClick={() => setShowQr(true)}>
            {t('chat.security.showQr')}
          </Button>
        )}
        <p className="text-center text-[11px] text-muted-foreground">
          {t('chat.security.addPhone')}
        </p>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <Button size="sm" onClick={() => navigator.clipboard.writeText(code).catch(() => {})}>
            <Copy className="size-3" aria-hidden /> {t('chat.security.copy')}
          </Button>
          <Check checked={wroteDown} onChange={setWroteDown} label={t('chat.security.savedCode')} />
        </div>
        <p className="text-xs text-muted-foreground">
          {t('chat.security.nobodyCanOpen')}
        </p>
      </Modal>
    )
  }

  return (
    <Modal title={t('chat.security.title')} onClose={onClose}>
      {error ? <p className="text-xs text-destructive">{error}</p> : null}

      <section className="grid gap-2">
        <Caption className="flex items-center gap-2">
          <KeyRound className="size-3" aria-hidden /> {t('chat.security.keyBackup')}
        </Caption>
        <p className="text-xs text-muted-foreground">
          {t('chat.security.keyBackupAbout')}
        </p>
        {backup == null ? (
          <p className="flex h-4 items-center" aria-busy="true" aria-label={t('chat.security.checking')}>
            <span className="kryo-radius kryo-shimmer h-3 w-40 bg-secondary" />
          </p>
        ) : backup.exists ? (
          <p className="text-xs text-foreground">
            {t('chat.security.backedUp', { date: day(backup.updatedAtMs, t) })}
            {backup.keptHere ? ` ${t('chat.security.keptHere', { place: Here() })}` : ''}
          </p>
        ) : (
          <p className="text-xs text-foreground">{t('chat.security.noBackup')}</p>
        )}
        <div className="flex flex-wrap gap-2">
          <Button variant="primary" size="sm" disabled={busy || backup == null} onClick={() => (backup?.exists ? setConfirm('new-code') : void create())}>
            {backup?.exists ? t('chat.security.newCode') : t('chat.security.turnOnBackup')}
          </Button>
          {backup?.exists ? (
            <Button variant="danger" size="sm" disabled={busy} onClick={() => setConfirm('delete-backup')}>
              <Trash2 className="size-3" aria-hidden /> {t('chat.security.deleteBackup')}
            </Button>
          ) : null}
        </div>
      </section>

      <section className="grid gap-2">
        <Caption>{t('chat.security.devices')}</Caption>
        {devices == null && !error ? <Busy className="size-3.5 text-muted-foreground" label={t('chat.security.loadingDevices')} /> : null}
        <ul className="grid gap-1.5">
          {devices?.map((d) => (
            <li key={d.deviceId} className="kryo-radius flex items-center justify-between gap-3 border border-border px-3 py-2">
              <span className="flex min-w-0 items-center gap-2.5">
                {d.kind === 'web' ? <Globe className="size-4 shrink-0 text-muted-foreground" aria-hidden /> : <Laptop className="size-4 shrink-0 text-muted-foreground" aria-hidden />}
                <span className="grid min-w-0">
                  <b className="truncate text-xs text-foreground">
                    {d.name || (d.kind === 'web' ? t('chat.security.webBrowser') : t('chat.security.pc'))}
                    {d.current ? ` (${here()})` : ''}
                  </b>
                  <span className="text-[11px] text-muted-foreground">
                    {d.certified ? t('chat.security.deviceDates', { added: day(d.createdAtMs, t), used: day(d.lastSeenDayMs, t) }) : t('chat.security.deviceDatesUncertified', { added: day(d.createdAtMs, t), used: day(d.lastSeenDayMs, t) })}
                  </span>
                </span>
              </span>
              {!d.current ? (
                <Button size="sm" variant="danger" disabled={busy} onClick={() => setConfirm(d)}>
                  {t('chat.security.remove')}
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      </section>

      <section className="grid gap-2">
        <Caption>{t('chat.security.yourMessages')}</Caption>
        <p className="text-xs text-muted-foreground">
          {t('chat.security.historyAbout', { place: here() })}
        </p>
        <div>
          <Button
            size="sm"
            disabled={busy}
            onClick={() =>
              void act(async () => {
                const where = await chatExportHistory()
                if (where) setSaved(where)
              })
            }
          >
            {t('chat.security.saveHistory')}
          </Button>
        </div>
        {saved ? <p className="text-[11px] text-muted-foreground">{t('chat.security.savedTo', { path: saved })}</p> : null}
      </section>

      {confirm === 'delete-backup' ? (
        <Modal
          title={t('chat.security.deleteBackupTitle')}
          onClose={() => setConfirm(null)}
          footer={
            <>
              <Button onClick={() => setConfirm(null)}>{t('chat.security.cancel')}</Button>
              <Button variant="danger" onClick={() => act(chatBackupDelete)}>
                {t('chat.security.delete')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">{t('chat.security.deleteBackupBody', { place: here() })}</p>
        </Modal>
      ) : null}
      {confirm === 'new-code' ? (
        <Modal
          title={t('chat.security.newCodeTitle')}
          onClose={() => setConfirm(null)}
          footer={
            <>
              <Button onClick={() => setConfirm(null)}>{t('chat.security.cancel')}</Button>
              <Button variant="primary" onClick={() => create()}>
                {t('chat.security.makeNewCode')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">{t('chat.security.newCodeBody')}</p>
        </Modal>
      ) : null}
      {confirm && typeof confirm === 'object' ? (
        <Modal
          title={t('chat.security.removeDeviceTitle', { name: confirm.name || t('chat.security.thisDevice') })}
          onClose={() => setConfirm(null)}
          footer={
            <>
              <Button onClick={() => setConfirm(null)}>{t('chat.security.cancel')}</Button>
              <Button variant="danger" onClick={() => act(() => chatDeviceRevoke(confirm.deviceId))}>
                {t('chat.security.remove')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">
            {t('chat.security.removeDeviceBody')}
          </p>
        </Modal>
      ) : null}
    </Modal>
  )
}
