import { useCallback, useEffect, useRef, useState } from 'react'
import { cn } from '@/lib/utils'
import { ArrowLeft, ChevronRight, Copy, Smartphone } from '@/ui/pixel-icons'
import { Busy, Button, Caption, Check, Section } from '@/ui'
import { call, errorText, on } from '@/lib/bridge'
import { formatLastPlayed } from '@/lib/format'
import { QrCode } from '@/settings/QrCode'
import { openExternal } from '@/lib/window'
import { PixelSplash } from '@/ui/pixel-icons-motion'
import { useT } from '@/i18n'

const MOBILE_URL = 'https://kryo.to/mobile'

type PhoneStatus = {
  lan: boolean
  addresses: string[]
  code: string | null
  codeExpiresIn: number | null
  /** What the QR code holds; null without a live code. */
  pairUri: string | null
  devices: { id: string; name: string; pairedAt: number; lastSeen: number }[]
  /** When Kryoto Mobile last reached this PC through kryo.to (Unix ms). */
  remoteSeenAt?: number | null
}

/** A phone reaching this PC through kryo.to counts as connected for this long after it last did. */
const REMOTE_LIVE_MS = 2 * 60_000

/** Remote for the signed-in kryo.to account (remote.rs, kryo.to lib/remote-consent.ts). */
type RemoteConsent = { signedIn: boolean; enabled: boolean; decided: boolean }

/**
 * Remote, away from home: off until the account turns it on, here or on
 * kryo.to/remote. The answer is the account's, so turning it on here turns it
 * on in Kryoto Mobile, Kryoto Forge and on kryo.to too, and off stops this PC
 * at once. Separate from pairing on this network, which never goes through
 * kryo.to.
 */
function RemoteSection() {
  const t = useT()
  const [consent, setConsent] = useState<RemoteConsent | null>(null)
  const [saving, setSaving] = useState(false)
  const [note, setNote] = useState<string | null>(null)

  useEffect(() => {
    let alive = true
    void call<RemoteConsent>('remote_status').then((c) => alive && setConsent(c)).catch(() => {})
    const offs = [
      on<RemoteConsent>('remote-consent', (c) => setConsent(c)),
      on<{ ok: boolean; error: string | null }>('remote-consent-done', (r) => {
        setSaving(false)
        setNote(r.ok ? null : (r.error ?? t('settings.phone.notSaved')))
      }),
    ]
    return () => {
      alive = false
      for (const off of offs) void off.then((f) => f())
    }
  }, [t])

  const set = (enabled: boolean) => {
    setSaving(true)
    setNote(null)
    void call('remote_set_consent', { enabled }).catch((e: unknown) => {
      setSaving(false)
      setNote(errorText(e))
    })
  }

  if (!consent) return null
  return (
    <Section
      title={t('settings.phone.remoteAwayFromHome')}
      anchor="remote-away-from-home"
      hint={
        consent.enabled
          ? t('settings.phone.remoteOnHint')
          : t('settings.phone.remoteOffHint')
      }
    >
      {!consent.signedIn ? (
        <span className="text-[11px] text-muted-foreground">{t('settings.phone.signInToChoose')}</span>
      ) : (
        <div className="flex flex-wrap items-center gap-3">
          <Button size="sm" variant={consent.enabled ? 'outline' : 'primary'} disabled={saving} onClick={() => set(!consent.enabled)}>
            {saving ? t('bigpicture.setup.saving') : consent.enabled ? t('settings.phone.turnOffRemote') : t('settings.phone.turnOnRemote')}
          </Button>
          <Caption>{consent.enabled ? t('settings.phone.remoteIsOn') : consent.decided ? t('settings.phone.remoteIsOff') : t('settings.phone.notTurnedOnYet')}</Caption>
        </div>
      )}
      {note ? <span className="text-[11px] text-destructive">{note}</span> : null}
      <span className="text-[11px] text-muted-foreground">{t('settings.phone.pairedWorks')}</span>
    </Section>
  )
}

/**
 * No phone yet: a short setup on top of the page, one step at a time like the
 * controller's. Get the app, let phones on this network in, scan the code; it
 * moves on by itself when the phone connects. The full settings stay below.
 */
function PhoneSetup({ status, run }: { status: PhoneStatus; run: (command: string, args?: Record<string, unknown>) => void }) {
  const t = useT()
  const [step, setStep] = useState<0 | 1 | 2>(0)
  const paired = status.devices.length > 0 || !!status.remoteSeenAt
  const at = paired ? 3 : step
  // A code to scan as soon as the scanning step opens.
  const asked = useRef(false)
  useEffect(() => {
    if (at !== 2 || status.pairUri || asked.current) return
    asked.current = true
    run('phone_new_code')
  }, [at, status.pairUri, run])

  const steps = [
    {
      icon: 'Smartphone' as const,
      title: t('settings.phone.getKryotoMobile'),
      text: t('settings.phone.stepGetText'),
      actions: (
        <>
          <Button variant="primary" onClick={() => openExternal(MOBILE_URL)}>
            {t('settings.phone.getKryotoMobile')}
          </Button>
          <Button onClick={() => setStep(1)}>{t('settings.phone.haveIt')}</Button>
        </>
      ),
    },
    {
      icon: 'MonitorSmartphone' as const,
      title: t('settings.phone.stepLetTitle'),
      text: t('settings.phone.stepLetText'),
      actions: (
        <>
          <Button variant="ghost" onClick={() => setStep(0)}>
            {t('boot.back')}
          </Button>
          <Button
            variant="primary"
            onClick={() => {
              if (!status.lan) run('phone_set_lan', { on: true })
              setStep(2)
            }}
          >
            {status.lan ? t('boot.setup.next') : t('settings.phone.letIn')}
          </Button>
        </>
      ),
    },
    {
      icon: 'QrCode' as const,
      title: t('settings.phone.stepScanTitle'),
      text: t('settings.phone.stepScanText'),
      actions: (
        <>
          <Button variant="ghost" onClick={() => setStep(1)}>
            {t('boot.back')}
          </Button>
          <Button onClick={() => run('phone_new_code')}>{t('settings.phone.newCode')}</Button>
        </>
      ),
    },
    {
      icon: 'Check' as const,
      title: t('settings.phone.stepDoneTitle'),
      text: t('settings.phone.stepDoneText', { name: status.devices[0]?.name ?? 'Kryoto Mobile' }),
      actions: null,
    },
  ][at]!

  return (
    <section aria-label={t('settings.phone.setUpKryotoMobile')} className="kryo-radius kryo-in grid justify-items-center gap-4 border border-border bg-card/60 px-6 py-7 text-center">
      <Caption>{at < 3 ? t('settings.phone.stepOf', { step: at + 1 }) : t('bigpicture.setup.done')}</Caption>
      {at === 2 && status.pairUri ? (
        <QrCode text={status.pairUri} label={t('settings.phone.qrCodeToPairA')} className="kryo-radius size-48 max-w-full shrink-0" />
      ) : (
        <PixelSplash icon={steps.icon} className={at === 3 ? 'size-24 text-success' : 'size-24 text-foreground'} />
      )}
      <div className="grid gap-1.5" aria-live="polite">
        <p className="text-lg font-bold text-foreground">{steps.title}</p>
        <p className="max-w-md text-xs leading-relaxed text-muted-foreground">{steps.text}</p>
      </div>
      {steps.actions ? <div className="flex flex-wrap justify-center gap-2">{steps.actions}</div> : null}
    </section>
  )
}

/**
 * Settings > Devices, Phone: let Kryoto Mobile see the library and start games, on this
 * network (a paired phone talks to this PC directly) or through kryo.to.
 */
export function PhonePane() {
  const t = useT()
  const [status, setStatus] = useState<PhoneStatus | null>(null)
  const [note, setNote] = useState<string | null>(null)
  const [manual, setManual] = useState(false)

  const alive = useRef(true)
  const refresh = useCallback(async () => {
    await call<PhoneStatus>('phone_status')
      .then((status) => alive.current && setStatus(status))
      .catch((e: unknown) => alive.current && setNote(errorText(e)))
  }, [])
  useEffect(() => {
    alive.current = true
    void refresh()
    const t = window.setInterval(() => void refresh(), 2000)
    return () => {
      alive.current = false
      window.clearInterval(t)
    }
  }, [refresh])

  const run = (command: string, args?: Record<string, unknown>) => {
    setNote(null)
    void call(command, args)
      .catch((e: unknown) => setNote(errorText(e)))
      .then(refresh)
  }

  // Decided when the page opens: a PC with no phone yet starts with the setup.
  const setup = useRef<boolean | null>(null)
  if (status && setup.current === null) setup.current = status.devices.length === 0 && !status.remoteSeenAt

  // The setup has the code while it runs: one on the page, not two.
  const settingUp = !!setup.current && status !== null && status.devices.length === 0 && !status.remoteSeenAt

  if (!status) return note ? <p className="text-xs text-destructive">{note}</p> : <Busy className="size-3.5 text-muted-foreground" label={t('chat.web.loading')} />
  return (
    <>
      {setup.current ? (
        <PhoneSetup status={status} run={run} />
      ) : (
        <Section title="Kryoto Mobile" hint={t('settings.phone.mobileHint')}>
          <Button size="sm" className="w-fit" onClick={() => openExternal(MOBILE_URL)}>
            <Smartphone className="size-3" />
            {t('settings.phone.getKryotoMobile')}
          </Button>
        </Section>
      )}
      <RemoteSection />
      <Section
        title={t('settings.phone.onThisNetwork')}
        anchor="on-this-network"
        hint={t('settings.phone.networkHint')}
      >
        <Check checked={status.lan} onChange={(on) => run('phone_set_lan', { on })} label={t('settings.phone.letPhonesOnThisNetwork')} />
        {status.lan ? (
          <div className="grid gap-3">
            {!manual && !settingUp ? <div className="grid justify-items-center gap-3 py-3 text-center">
              <Caption>{t('settings.phone.scanWithKryotoMobile')}</Caption>
              {status.pairUri ? (
                <div className="grid justify-items-center gap-3">
                  <QrCode text={status.pairUri} label={t('settings.phone.qrCodeToPairA')} className="kryo-radius size-64 max-w-full shrink-0" />
                  <span className="max-w-xs text-[11px] leading-relaxed text-muted-foreground">
                    {t('settings.phone.scanHow')}
                  </span>
                </div>
              ) : (
                <span className="text-[11px] text-muted-foreground">
                  {status.addresses.length ? t('settings.phone.makeANewCodeTo') : t('settings.phone.noAddress')}
                </span>
              )}
            </div> : null}
            <Button size="sm" className="w-fit" onClick={() => setManual(!manual)} aria-expanded={manual}>
              {manual ? <ArrowLeft className="size-3" /> : <ChevronRight className="size-3" />}
              {manual ? t('settings.phone.backToQrCode') : t('settings.phone.enterDetailsManually')}
            </Button>
            {manual ? <div className="phone-panel-in grid gap-3">
            <div className="grid gap-1.5">
              <Caption>{t('settings.phone.typeIn')}</Caption>
              {status.addresses.map((a) => (
                <div key={a} className="flex items-center gap-2">
                  <code className="select-text text-sm text-foreground">{a}</code>
                  <Button
                    size="sm"
                    onClick={() =>
                      void navigator.clipboard
                        .writeText(a)
                        .then(() => setNote(t('settings.logs.copied')))
                        .catch(() => setNote(t('settings.logs.couldNotCopy')))
                    }
                  >
                    <Copy className="size-3" />
                    {t('chat.security.copy')}
                  </Button>
                </div>
              ))}
            </div>
            <div className="grid gap-1.5">
              <Caption>{t('settings.phone.code')}</Caption>
              <div className="flex flex-wrap items-center gap-3">
                {status.code ? (
                  <>
                    <span className="select-text text-2xl tracking-[0.3em] text-foreground">{status.code}</span>
                    <span className="text-[11px] text-muted-foreground">{t('settings.phone.expiresIn', { count: Math.max(1, Math.ceil((status.codeExpiresIn ?? 0) / 60)) })}</span>
                  </>
                ) : (
                  <span className="text-[11px] text-muted-foreground">{t('settings.phone.noCode')}</span>
                )}
              </div>
            </div>
            </div> : null}
            <div className={cn('flex items-center gap-3', settingUp && !manual && 'hidden')}>
              <Button size="sm" onClick={() => run('phone_new_code')}>{t('settings.phone.newCode')}</Button>
              <Caption>{status.code ? t('settings.phone.expires', { count: Math.max(1, Math.ceil((status.codeExpiresIn ?? 0) / 60)) }) : t('settings.phone.makeANewCodeTo2')}</Caption>
            </div>
          </div>
        ) : null}
        {note ? <span className="text-[11px] text-muted-foreground">{note}</span> : null}
      </Section>
      <Section title={t('settings.phone.phones')} anchor="phones">
        {status.remoteSeenAt ? (
          <div className="flex items-center justify-between gap-3">
            <div className="grid min-w-0">
              <span className="truncate text-xs text-foreground">{t('settings.phone.kryotoMobileAwayFromHome')}</span>
              <Caption>
                {Date.now() - status.remoteSeenAt < REMOTE_LIVE_MS
                  ? t('settings.phone.remoteNow')
                  : t('settings.phone.remoteSeen', { when: formatLastPlayed(t, Math.floor(status.remoteSeenAt / 1000)) })}
              </Caption>
            </div>
          </div>
        ) : null}
        {status.devices.length ? (
          status.devices.map((d) => (
            <div key={d.id} className="flex items-center justify-between gap-3">
              <div className="grid min-w-0">
                <span className="truncate text-xs text-foreground">{t('settings.phone.nameOnThisNetwork', { name: d.name })}</span>
                <Caption>{t('settings.phone.lastSeen', { when: formatLastPlayed(t, d.lastSeen) })}</Caption>
              </div>
              <Button size="sm" onClick={() => run('phone_revoke', { id: d.id })}>
                {t('chat.security.remove')}
              </Button>
            </div>
          ))
        ) : status.remoteSeenAt ? null : (
          <span className="text-[11px] text-muted-foreground">
            {t('settings.phone.noPhones')}
          </span>
        )}
      </Section>
    </>
  )
}
