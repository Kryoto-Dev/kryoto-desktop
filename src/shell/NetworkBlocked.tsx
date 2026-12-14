import { useEffect, useState } from 'react'
import { pokeHealth, type ServiceHealth } from '@/lib/health'
import { isLinuxHost, isWindows11, isWindowsHost } from '@/lib/library'
import { ChevronDown } from '@/ui/pixel-icons'
import { Button, Modal } from '@/ui'
import { useI18n } from '@/i18n'
import type { Translator } from '@/i18n/core'

type Tr = Translator['t']

/** The DNS way, which the pop-up follows with how to do it. */
const DNS_WAY = 'shell.network.wayDns'

/** What gets around a network that blocks kryo.to, in the order most players can try them (keys: draw with `t`). */
export const WAYS_AROUND = [
  'shell.network.wayVpn',
  'shell.network.wayHotspot',
  DNS_WAY,
  'shell.network.wayUnblock',
]

/**
 * The three things that matter, said on the screen itself: a player whose
 * network blocks kryo.to may not reach a help page on kryo.to either.
 */
export const ESSENTIAL_STEPS = [
  'Try another DNS, such as 1.1.1.1 (Cloudflare).',
  'Or turn on a VPN.',
  'Your Library and installed games keep working meanwhile.',
]

/**
 * kryo.to's page on what to do when a network blocks it ("More on kryo.to",
 * for when it loads). A constant, so its final address can be set in one place.
 */
export const BLOCKED_HELP_URL = 'https://kryo.to/help/blocked'

/** The one line that says it, for the notice above the footer and the Store. */
export const BLOCKED_LINE = 'Your network seems to be blocking kryo.to. A VPN, your phone’s hotspot or other DNS gets around it.'

/**
 * health.rs says blocked also when the status page, which watches kryo.to
 * from outside, cannot be reached either: a block usually takes both, but so
 * does Kryoto being down with its status page. Then nobody is blamed outright.
 */
export const maybeDown = (h: Pick<ServiceHealth, 'blocked' | 'statusUp'>) => !!h.blocked && !h.statusUp

const UNSURE_LINE =
  'Kryoto may be down, or your network may be blocking kryo.to: its status page cannot be reached either. If it is your network, a VPN, your phone’s hotspot or other DNS gets around it.'

/** The title for a blocked network, or for one where Kryoto may be down as well. */
export const blockedTitle = (h: Pick<ServiceHealth, 'blocked' | 'statusUp'>, t: Tr) => (maybeDown(h) ? t('shell.network.unsureTitle') : t('shell.network.blockedTitle'))
/** `BLOCKED_LINE`, or the line that says Kryoto may be down as well; in English without `t` (the start screen's copy). */
export const blockedLine = (h: Pick<ServiceHealth, 'blocked' | 'statusUp'>, t?: Tr) =>
  maybeDown(h) ? (t ? t('shell.network.unsureLine') : UNSURE_LINE) : t ? t('shell.network.blockedLine') : BLOCKED_LINE
/** Why kryo.to does not answer, for the pop-up and the Store. */
export const blockedWhy = (h: Pick<ServiceHealth, 'blocked' | 'statusUp'>, t: Tr) =>
  maybeDown(h)
    ? t('shell.network.unsureWhy')
    : t('shell.network.blockedWhy')

/**
 * Windows 11's encrypted DNS, step by step (Settings, or four lines in a
 * terminal). Encrypted, so a provider that rewrites plain DNS answers cannot
 * see or change it. 1.1.1.1's DNS over HTTPS address is built into Windows 11.
 * IPv6 too: a network that gives it out would otherwise keep asking the
 * provider's own DNS.
 */
export const WINDOWS_DNS_STEPS = [
  'shell.network.win11Step1',
  'shell.network.win11Step2',
  'shell.network.win11Step3',
  'shell.network.win11Step4',
]
const DOH = 'dohtemplate=https://cloudflare-dns.com/dns-query autoupgrade=yes udpfallback=no'
const SET_DNS = [
  'netsh interface ipv4 set dnsservers name="Wi-Fi" source=static address=1.1.1.1 validate=no',
  'netsh interface ipv6 set dnsservers name="Wi-Fi" source=static address=2606:4700:4700::1111 validate=no',
]
export const WINDOWS_DNS_COMMANDS = [...SET_DNS, `netsh dns set encryption server=1.1.1.1 ${DOH}`, `netsh dns set encryption server=2606:4700:4700::1111 ${DOH}`]
/** Back to the DNS the network hands out (DHCP), as before. */
export const WINDOWS_DNS_UNDO_STEP = 'shell.network.win11Undo'
const UNSET_DNS = [
  'netsh interface ipv4 set dnsservers name="Wi-Fi" source=dhcp',
  'netsh interface ipv6 set dnsservers name="Wi-Fi" source=dhcp',
]
/** Windows 11's own setting for 1.1.1.1 again: plain DNS allowed when the encrypted one cannot be reached. */
export const WINDOWS_DNS_UNDO_COMMANDS = [
  ...UNSET_DNS,
  'netsh dns set encryption server=1.1.1.1 autoupgrade=no udpfallback=yes',
  'netsh dns set encryption server=2606:4700:4700::1111 autoupgrade=no udpfallback=yes',
]
/**
 * Windows 10 has no encrypted DNS: its settings and netsh change plain DNS
 * only, which still gets around a provider that does no more than answer
 * wrongly for kryo.to.
 */
export const WINDOWS_10_DNS_STEPS = [
  'shell.network.win10Step1',
  'shell.network.win10Step2',
  'shell.network.win10Step3',
  'shell.network.win10Step4',
]
export const WINDOWS_10_DNS_COMMANDS = SET_DNS
export const WINDOWS_10_DNS_UNDO_STEP = 'shell.network.win10Undo'
export const WINDOWS_10_DNS_UNDO_COMMANDS = UNSET_DNS
/**
 * systemd-resolved does DNS over TLS. Ubuntu and Fedora run it; Debian, Arch
 * and many others do not unless it was turned on, so the player checks first.
 */
export const LINUX_DNS_LINE = 'shell.network.linuxSteps'
export const LINUX_DNS_UNDO = 'shell.network.linuxUndo'
/** Said before the steps: this is the whole PC's setting, and how to put it back is right below. */
export const DNS_WARNING = 'shell.network.dnsWarning'
/** What DNS cannot do, so a player whose block is deeper does not keep trying it. */
export const DNS_LIMIT = 'shell.network.dnsLimit'

function CommandBlock({ lines }: { lines: string[] }) {
  return (
    <code className="kryo-radius block select-all whitespace-pre-wrap break-all border border-border bg-background px-2 py-1.5 font-mono text-[11px] text-foreground">
      {lines.join('\n')}
    </code>
  )
}

/** The same change as lines to paste, for a player who would rather, and the lines that undo it. */
function Commands({ lines, undo }: { lines: string[]; undo: string[] }) {
  const { t } = useI18n()
  return (
    <>
      <p>{t('shell.network.terminal')}</p>
      <CommandBlock lines={lines} />
      <p>{t('shell.network.terminalUndo')}</p>
      <CommandBlock lines={undo} />
    </>
  )
}

/**
 * How to change DNS, on the screen itself: the help page on kryo.to is on the
 * very name the network blocks, so everything needed is said here. Windows 10
 * gets its own steps: it has no encrypted DNS, and 11's are not there.
 */
function DnsHowTo() {
  const { t } = useI18n()
  const windows = isWindowsHost()
  const [eleven, setEleven] = useState(true)
  useEffect(() => {
    if (windows) void isWindows11().then(setEleven)
  }, [windows])
  return (
    <details className="group mt-1">
      <summary className="inline-flex cursor-pointer list-none items-center gap-1.5 text-xs text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary group-open:text-foreground [&::-webkit-details-marker]:hidden">
        <ChevronDown className="size-3 transition-transform group-open:rotate-180" aria-hidden />
        {t('shell.network.showHow')}
      </summary>
      <div className="mt-1.5 grid gap-1.5 text-xs leading-relaxed text-muted-foreground">
        <p className="text-foreground">{t(DNS_WARNING)}</p>
        {windows ? (
          <>
            <p className="text-foreground">{eleven ? t('shell.network.onWindows11') : t('shell.network.onWindows10')}</p>
            <ol className="grid list-decimal gap-0.5 pl-4">
              {(eleven ? WINDOWS_DNS_STEPS : WINDOWS_10_DNS_STEPS).map((s) => (
                <li key={s}>{t(s)}</li>
              ))}
            </ol>
            <p>{t(eleven ? WINDOWS_DNS_UNDO_STEP : WINDOWS_10_DNS_UNDO_STEP)}</p>
            <Commands lines={eleven ? WINDOWS_DNS_COMMANDS : WINDOWS_10_DNS_COMMANDS} undo={eleven ? WINDOWS_DNS_UNDO_COMMANDS : WINDOWS_10_DNS_UNDO_COMMANDS} />
          </>
        ) : null}
        {isLinuxHost() ? (
          <>
            <p>{t(LINUX_DNS_LINE)}</p>
            <p>{t(LINUX_DNS_UNDO)}</p>
          </>
        ) : null}
        <p>{t(DNS_LIMIT)}</p>
      </div>
    </details>
  )
}

/**
 * Said once a run, the first time this PC reaches the internet but not
 * kryo.to (health.rs `blocked`): internet providers in some countries block
 * sites like Kryoto, and so do some routers, schools and workplaces. Nothing
 * on Kryoto's side can fix that, so the player is told plainly what can.
 */
export function NetworkBlocked({ health }: { health: ServiceHealth }) {
  const { t } = useI18n()
  const [shown, setShown] = useState(false)
  const [open, setOpen] = useState(false)
  useEffect(() => {
    if (health.blocked && !shown) {
      setShown(true)
      setOpen(true)
    }
    // kryo.to answers again: nothing is blocking it any more, so the
    // pop-up does not stay saying it is.
    if (!health.blocked && open) setOpen(false)
  }, [health.blocked, shown, open])
  if (!open) return null
  return (
    <Modal
      title={blockedTitle(health, t)}
      onClose={() => setOpen(false)}
      footer={
        <>
          <Button
            onClick={() => {
              pokeHealth()
              setOpen(false)
            }}
          >
            {t('shell.network.tryAgain')}
          </Button>
          <Button variant="primary" onClick={() => setOpen(false)}>
            {t('shell.network.gotIt')}
          </Button>
        </>
      }
    >
      <p className="text-sm text-foreground">{t('shell.network.reachesInternet', { why: blockedWhy(health, t) })}</p>
      <p className="text-xs font-bold uppercase tracking-wider text-muted-foreground">{t('shell.network.waysHeading')}</p>
      <ul className="grid list-disc gap-1 pl-5 text-sm text-foreground marker:text-muted-foreground">
        {WAYS_AROUND.map((w) => (
          <li key={w}>
            {t(w)}
            {w === DNS_WAY ? <DnsHowTo /> : null}
          </li>
        ))}
      </ul>
      <p className="text-xs text-muted-foreground">{t('shell.network.stillWorks')}</p>
    </Modal>
  )
}
