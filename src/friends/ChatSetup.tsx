import { useEffect, useState } from 'react'
import { T, useI18n } from '@/i18n'
import { Bell, BellOff, KeyRound, Lock, Monitor, Power, RotateCcw, ScanLine, ShieldCheck, Smartphone, Trash2 } from '@/ui/pixel-icons'
import { errorText, isWeb } from '@/lib/bridge'
import {
  chatAccountDeviceRemove,
  chatAccountDevices,
  chatBackupStatus,
  chatEnable,
  chatPushDisable,
  chatPushEnable,
  chatPushState,
  chatRemoveDevice,
  chatResetIdentity,
  chatRestore,
  chatStatusText,
  chatUnlock,
  Here,
  here,
  useChatStatus,
  type AccountDevice,
  type AccountDevices,
  type PushState,
} from '@/lib/chat'
import { Button, Caption, inputCls, Modal } from '@/ui'
import { ChatSecurity } from './ChatSecurity'

type Asking = 'enable' | 'remove' | 'reset' | 'restore' | null

/**
 * Turning chat on for this PC, and taking it off again; unlocking it where
 * a passphrase protects it; and, when the account already has chat on
 * another device, restoring its identity from the key backup or starting a
 * new one.
 *
 * Every step that signs in, deletes or replaces something asks first.
 */
/** "Today", "Yesterday", "12 days ago": when a device last connected. */
function lastUsed(d: AccountDevice, t: ReturnType<typeof useI18n>['t']): string {
  if (d.online) return t('chat.setup.connectedNow')
  if (!d.lastSeenMs) return t('chat.setup.neverConnected')
  const days = Math.floor((Date.now() - d.lastSeenMs) / 86_400_000)
  return days <= 0 ? t('chat.setup.usedToday') : days === 1 ? t('chat.setup.usedYesterday') : t('chat.setup.usedDaysAgo', { days: String(days) })
}

/**
 * The account's chat devices, listed and removed with no chat on this device:
 * how a device turned away at the limit makes room. Removing one is what
 * Remove in that device's own settings does.
 */
function YourChatDevices({ onRemoved }: { onRemoved: () => void }) {
  const { t } = useI18n()
  const [list, setList] = useState<AccountDevices | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [removing, setRemoving] = useState<AccountDevice | null>(null)
  const load = () => {
    setError(null)
    chatAccountDevices().then(setList).catch((e: unknown) => setError(errorText(e)))
  }
  useEffect(load, [])
  const name = (d: AccountDevice) => d.name || (d.kind === 'desktop' ? t('chat.setup.aPc') : t('chat.setup.aPhoneOrBrowser'))
  return (
    <div className="grid gap-2 border-t border-border pt-3">
      <Caption>{t('chat.setup.yourDevices')}</Caption>
      {error ? (
        <div className="flex flex-wrap items-center gap-2">
          <p className="text-xs text-destructive">{error}</p>
          <Button size="sm" onClick={load}>
            {t('chat.setup.retry')}
          </Button>
        </div>
      ) : !list ? (
        <ul className="grid gap-1.5" aria-busy="true" aria-label={t('chat.setup.loading')}>
          {[28, 20].map((w) => (
            <li key={w} className="flex h-9 items-center gap-2.5">
              <span className="kryo-radius kryo-shimmer size-3.5 shrink-0 bg-secondary" />
              <span className="kryo-radius kryo-shimmer h-3 bg-secondary" style={{ width: `${w / 4}rem` }} />
            </li>
          ))}
        </ul>
      ) : (
        <ul className="grid gap-1.5">
          {list.devices.map((d) => (
              <li key={d.id} className="flex items-center gap-2.5">
                {d.kind === 'desktop' ? <Monitor className="size-3.5 shrink-0 text-muted-foreground" aria-hidden /> : <Smartphone className="size-3.5 shrink-0 text-muted-foreground" aria-hidden />}
                <span className="grid min-w-0 grow">
                  <span className="truncate text-xs text-foreground">{name(d)}</span>
                  <span className="text-[11px] text-muted-foreground">{lastUsed(d, t)}</span>
                </span>
                <Button size="sm" variant="danger" onClick={() => setRemoving(d)}>
                  <Trash2 className="size-3" aria-hidden />
                  {t('chat.setup.remove')}
                </Button>
              </li>
            ))}
        </ul>
      )}
      {removing ? (
        <Modal
          title={t('chat.setup.removeDeviceTitle', { name: name(removing) })}
          onClose={() => setRemoving(null)}
          footer={
            <>
              <Button onClick={() => setRemoving(null)}>{t('chat.setup.cancel')}</Button>
              <Button
                variant="danger"
                onClick={() =>
                  chatAccountDeviceRemove(removing.id).then(() => {
                    setRemoving(null)
                    load()
                    onRemoved()
                  })
                }
              >
                {t('chat.setup.remove')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">
            {t('chat.setup.removeDeviceBody')}
          </p>
        </Modal>
      ) : null}
    </div>
  )
}

export function ChatSetup({ available, onScan }: { available: boolean; onScan?: () => Promise<string | null> }) {
  const { t } = useI18n()
  const status = useChatStatus()
  const [asking, setAsking] = useState<Asking>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [security, setSecurity] = useState(false)
  const [scanHelp, setScanHelp] = useState(false)
  const [passphrase, setPassphrase] = useState('')
  const [repeat, setRepeat] = useState('')
  const [code, setCode] = useState('')
  // null: not known (offline, or not asked yet). False: a second device has nothing to link from.
  const [hasBackup, setHasBackup] = useState<boolean | null>(null)
  const online = status?.state === 'online'

  const refreshBackup = () => {
    if (!online) {
      setHasBackup(null)
      return
    }
    void chatBackupStatus()
      .then((b) => setHasBackup(b.exists))
      .catch(() => {})
  }
  useEffect(refreshBackup, [online])

  if (!status) return null
  // Ships dark: shown only to accounts chat is rolled out to, or where chat
  // was already turned on (so it can still be removed).
  if (!available && status.state === 'off') return null
  const on = status.state !== 'off'
  const canEnable = ['off', 'signInNeeded', 'unavailable', 'disabled', 'anonymousMode'].includes(status.state)
  const signBackIn = status.state === 'signInNeeded' && status.why !== 'storeSignedOut' && status.why !== 'otherAccount'

  const run = async (work: () => Promise<unknown>) => {
    setAsking(null)
    setBusy(true)
    setError(null)
    try {
      await work()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }

  const unlock = (creating: boolean) =>
    run(async () => {
      if (creating && passphrase !== repeat) throw new Error(t('chat.setup.passphrasesDiffer'))
      const next = await chatUnlock(passphrase)
      setPassphrase('')
      setRepeat('')
      // A new passphrase is the first step of turning chat on.
      if (next.state === 'off') await chatEnable()
    })

  // A QR code from a device that already has the identity: its text is the recovery code.
  const scanCode = async () => {
    if (!onScan) return
    setError(null)
    try {
      const found = await onScan()
      if (!found) return
      setCode(found)
      setAsking('restore')
    } catch (e) {
      setError(errorText(e))
    }
  }

  return (
    <div className="kryo-radius grid w-full max-w-md gap-3 border border-border p-4 text-left">
      <div className="flex items-center gap-2">
        <Lock className="size-3.5 text-muted-foreground" aria-hidden />
        <Caption>{t('chat.setup.chatOn', { place: here() })}</Caption>
      </div>
      <p className="text-xs text-foreground" aria-live="polite">
        {busy ? t('chat.setup.working') : chatStatusText(status)}
      </p>
      {error ? <p className="text-xs text-destructive">{error}</p> : null}

      {status.state === 'locked' ? (
        <form
          className="grid gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            void unlock(status.creating)
          }}
        >
          <input
            type="password"
            autoFocus
            value={passphrase}
            onChange={(e) => setPassphrase(e.target.value)}
            placeholder={status.creating ? t('chat.setup.choosePassphrase') : t('chat.setup.passphrase')}
            aria-label={t('chat.setup.passphrase')}
            className={inputCls}
          />
          {status.creating ? (
            <input
              type="password"
              value={repeat}
              onChange={(e) => setRepeat(e.target.value)}
              placeholder={t('chat.setup.typeAgain')}
              aria-label={t('chat.setup.repeatPassphrase')}
              className={inputCls}
            />
          ) : null}
          <div className="flex items-center gap-2">
            <Button type="submit" variant="primary" size="sm" disabled={busy || !passphrase}>
              {status.creating ? t('chat.setup.setPassphrase') : t('chat.setup.unlock')}
            </Button>
            {status.creating ? (
              <span className="text-[11px] text-muted-foreground">{t('chat.setup.forgetIt', { place: here() })}</span>
            ) : null}
          </div>
        </form>
      ) : null}

      {status.state === 'unavailable' ? <YourChatDevices onRemoved={() => void run(chatEnable)} /> : null}

      {status.state === 'needsLink' ? (
        <div className="flex flex-wrap gap-2">
          {onScan ? (
            <Button variant="primary" size="sm" disabled={busy} onClick={() => setScanHelp(true)}>
              <ScanLine className="size-3" aria-hidden />
              {t('chat.setup.scanQr')}
            </Button>
          ) : null}
          <Button variant={onScan ? 'outline' : 'primary'} size="sm" disabled={busy} onClick={() => setAsking('restore')}>
            <KeyRound className="size-3" aria-hidden />
            {t('chat.setup.useRecoveryCode')}
          </Button>
          <Button size="sm" disabled={busy} onClick={() => setAsking('reset')}>
            <RotateCcw className="size-3" aria-hidden />
            {t('chat.setup.startNewIdentity')}
          </Button>
        </div>
      ) : null}

      <div className="flex flex-wrap gap-2">
        {signBackIn ? (
          // The sign-in ran out: one press, no questions (the keys and messages stay).
          <Button variant="primary" size="sm" disabled={busy} onClick={() => void run(() => chatEnable())}>
            <Power className="size-3" aria-hidden />
            {t('chat.setup.signBackIn')}
          </Button>
        ) : canEnable ? (
          <Button variant="primary" size="sm" disabled={busy} onClick={() => setAsking('enable')}>
            <Power className="size-3" aria-hidden />
            {t('chat.setup.turnOnChat')}
          </Button>
        ) : null}
        {online ? (
          <Button size="sm" disabled={busy} onClick={() => setSecurity(true)}>
            <ShieldCheck className="size-3" aria-hidden />
            {t('chat.setup.backupAndDevices')}
          </Button>
        ) : null}
        {on && status.state !== 'connecting' ? (
          <Button variant="danger" size="sm" disabled={busy} onClick={() => setAsking('remove')}>
            <Trash2 className="size-3" aria-hidden />
            {t('chat.setup.removeFrom', { place: here() })}
          </Button>
        ) : null}
      </div>

      {/* Browser pushes: a phone has its own, under Profile > Notifications. */}
      {online && isWeb() && here() !== 'this phone' ? <BrowserNotifications /> : null}

      {online && hasBackup === false ? (
        <div className="flex flex-wrap items-center gap-2 border-t border-border pt-3">
          <p className="min-w-0 grow text-[11px] text-muted-foreground">
            {t('chat.setup.noCodeYet')}
          </p>
          <Button size="sm" disabled={busy} onClick={() => setSecurity(true)}>
            <KeyRound className="size-3" aria-hidden />
            {t('chat.setup.makeCode')}
          </Button>
        </div>
      ) : null}

      {scanHelp ? (
        <Modal
          title={t('chat.setup.whereQr')}
          onClose={() => setScanHelp(false)}
          footer={
            <>
              <Button onClick={() => setScanHelp(false)}>{t('chat.setup.cancel')}</Button>
              <Button
                variant="primary"
                onClick={() => {
                  setScanHelp(false)
                  void scanCode()
                }}
              >
                <ScanLine className="size-3" aria-hidden />
                {t('chat.setup.startScanning')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">
            {t('chat.setup.whereQrIntro')}
          </p>
          <ol className="grid list-decimal gap-2 pl-5 text-sm text-foreground marker:text-muted-foreground">
            <li>
              <T k="chat.setup.step1" tags={{ b: (c) => <b className="font-semibold">{c}</b> }} />
            </li>
            <li>
              <T k="chat.setup.step2" tags={{ b: (c) => <b className="font-semibold">{c}</b> }} />
            </li>
            <li>
              <T k="chat.setup.step3" tags={{ b: (c) => <b className="font-semibold">{c}</b> }} />
            </li>
            <li>{t('chat.setup.step4')}</li>
          </ol>
          <p className="text-xs text-muted-foreground">
            {t('chat.setup.alreadyHaveBackup')}
          </p>
        </Modal>
      ) : null}

      {security ? (
        <ChatSecurity
          onClose={() => {
            setSecurity(false)
            refreshBackup()
          }}
        />
      ) : null}

      {asking === 'enable' ? (
        <Modal
          title={t('chat.setup.enableTitle', { place: here() })}
          onClose={() => setAsking(null)}
          footer={
            <>
              <Button onClick={() => setAsking(null)}>{t('chat.setup.cancel')}</Button>
              <Button variant="primary" onClick={() => run(chatEnable)}>
                {t('chat.setup.turnOn')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">
            {t('chat.setup.enableBody', { place: Here() })}
          </p>
          <p className="text-xs text-muted-foreground">
            {t('chat.setup.enableKeys', { place: here() })}
          </p>
        </Modal>
      ) : null}

      {asking === 'restore' ? (
        <Modal
          title={t('chat.setup.restoreTitle')}
          onClose={() => setAsking(null)}
          footer={
            <>
              <Button onClick={() => setAsking(null)}>{t('chat.setup.cancel')}</Button>
              <Button
                variant="primary"
                disabled={code.replace(/[^0-9a-z]/gi, '').length < 52}
                onClick={() =>
                  void run(async () => {
                    await chatRestore(code)
                    setCode('')
                  })
                }
              >
                {t('chat.setup.restore')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">
            {t('chat.setup.restoreBody', { place: Here() })}
          </p>
          <textarea
            autoFocus
            value={code}
            onChange={(e) => setCode(e.target.value)}
            rows={3}
            spellCheck={false}
            placeholder="XXXX-XXXX-XXXX-..."
            aria-label={t('chat.setup.recoveryCode')}
            className="kryo-radius w-full resize-none border border-border bg-background px-3 py-2 font-mono text-sm uppercase tracking-wider text-foreground outline-none focus:border-foreground"
          />
          <p className="text-xs text-muted-foreground">
            {t('chat.setup.restoreHistory')}
          </p>
        </Modal>
      ) : null}

      {asking === 'reset' ? (
        <Modal
          title={t('chat.setup.resetTitle')}
          onClose={() => setAsking(null)}
          footer={
            <>
              <Button onClick={() => setAsking(null)}>{t('chat.setup.cancel')}</Button>
              <Button variant="danger" onClick={() => run(chatResetIdentity)}>
                {t('chat.setup.startOver')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">
            {t('chat.setup.resetBody')}
          </p>
        </Modal>
      ) : null}

      {asking === 'remove' ? (
        <Modal
          title={t('chat.setup.removeChatTitle', { place: here() })}
          onClose={() => setAsking(null)}
          footer={
            <>
              <Button onClick={() => setAsking(null)}>{t('chat.setup.cancel')}</Button>
              <Button variant="danger" onClick={() => run(chatRemoveDevice)}>
                {t('chat.setup.remove')}
              </Button>
            </>
          }
        >
          <p className="text-sm text-foreground">
            {t('chat.setup.removeChatBody', { place: here() })}
          </p>
          <p className="text-xs text-muted-foreground">{t('chat.setup.notAffected')}</p>
        </Modal>
      ) : null}
    </div>
  )
}

/**
 * The web chat's notifications while its tab is closed. The push carries no
 * message (it is end-to-end encrypted and stays on the server), so the notice
 * only says that something is waiting.
 */
function BrowserNotifications() {
  const { t } = useI18n()
  const [state, setState] = useState<PushState | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    void chatPushState()
      .then(setState)
      .catch(() => setState(null))
  }, [])
  if (!state?.supported) return null
  if (state.embedded) {
    return (
      <div className="grid gap-1.5 border-t border-border pt-3">
        <div className="flex items-center justify-between gap-3">
          <span className="text-xs text-foreground">{state.on ? t('chat.setup.pushOnEmbedded') : t('chat.setup.pushOfferEmbedded')}</span>
          {state.on ? null : (
            <Button
              size="sm"
              disabled={busy || state.permission === 'denied'}
              onClick={() => {
                setBusy(true)
                setError(null)
                void chatPushEnable()
                  .then(() => chatPushState().then(setState))
                  .catch((e: unknown) => setError(errorText(e)))
                  .finally(() => setBusy(false))
              }}
            >
              <Bell className="size-3" aria-hidden />
              {t('chat.setup.turnOn')}
            </Button>
          )}
        </div>
        <p className="text-[11px] text-muted-foreground">
          {state.permission === 'denied'
            ? t('chat.setup.pushBlockedEmbedded')
            : t('chat.setup.pushHowEmbedded')}
        </p>
        {error ? <p className="text-xs text-destructive">{error}</p> : null}
      </div>
    )
  }
  const flip = () => {
    setBusy(true)
    setError(null)
    // No await before this: the permission prompt must open inside the click.
    void (state.on ? chatPushDisable() : chatPushEnable())
      .then(() => chatPushState().then(setState))
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => setBusy(false))
  }
  return (
    <div className="grid gap-1.5 border-t border-border pt-3">
      <div className="flex items-center justify-between gap-3">
        <span className="text-xs text-foreground">{state.on ? t('chat.setup.pushOn') : t('chat.setup.pushOffer')}</span>
        <Button size="sm" disabled={busy || (!state.on && state.permission === 'denied')} onClick={flip}>
          {state.on ? <BellOff className="size-3" aria-hidden /> : <Bell className="size-3" aria-hidden />}
          {state.on ? t('chat.setup.turnOff') : t('chat.setup.turnOn')}
        </Button>
      </div>
      {state.permission === 'denied' && !state.on ? (
        <p className="text-[11px] text-muted-foreground">{t('chat.setup.pushBlocked')}</p>
      ) : (
        <p className="text-[11px] text-muted-foreground">{t('chat.setup.pushPrivate')}</p>
      )}
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
    </div>
  )
}
