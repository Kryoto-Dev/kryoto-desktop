import { useEffect, useState } from 'react'
import { Button, Section } from '@/ui'
import { ChevronDown, ChevronUp } from '@/ui/pixel-icons'
import { useT } from '@/i18n'
import { call } from '@/lib/bridge'
import { moveIn, orderList, OURS } from '@/lib/download-order'
import type { Settings } from '@/lib/settings'

/**
 * Settings > Downloads: where downloads come from first (suggestion #110).
 * Every host Kryoto downloads from itself, and our own copy, in one list the
 * player moves up and down. The Library's and the Downloads page's buttons
 * start a build from the first one it has; the Store page, phone and
 * collection downloads start from kryo.to's pick. Wherever a download
 * started, a mirror that has lost the file, or fails before any of it came,
 * moves on to the next one below it the build has that opens no web page,
 * then to our copy (src-tauri downloads.rs `hand_on`). Untouched, the order
 * is kryo.to's and nothing moves on.
 */
export function DownloadOrderSection({
  settings: s,
  set,
}: {
  settings: Settings
  set: <K extends keyof Settings>(k: K, v: Settings[K]) => void
}) {
  const t = useT()
  const [hosts, setHosts] = useState<string[]>([])
  useEffect(() => {
    let cancelled = false
    void call<string[]>('download_hosts')
      .then((h) => !cancelled && setHosts(h))
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])
  const order = s.downloadOrder ?? []
  const list = orderList(order, hosts)
  const move = (i: number, by: -1 | 1) => set('downloadOrder', moveIn(list, i, by))
  const label = (name: string): string => (name === OURS ? t('desktopSettings.downloadOrder.kryotoCopy') : name)
  return (
    <Section
      title={t('desktopSettings.downloadOrder.title')}
      anchor="download-order"
      hint={order.length ? t('desktopSettings.downloadOrder.startsAndHandsOn') : t('desktopSettings.downloadOrder.starts')}
    >
      <ol aria-label={t('desktopSettings.downloadOrder.title')} className="kryo-radius grid border border-border">
        {list.map((name, i) => (
          <li key={name} className="flex items-center gap-2 border-b border-border px-3 py-1.5 last:border-b-0">
            <span className="w-5 text-right font-mono text-[11px] text-muted-foreground">{i + 1}</span>
            <span className="grow text-xs text-foreground">{label(name)}</span>
            <Button size="sm" variant="ghost" aria-label={t('desktopSettings.downloadOrder.moveUp', { name: label(name) })} disabled={i === 0} onClick={() => move(i, -1)}>
              <ChevronUp className="size-3" />
            </Button>
            <Button size="sm" variant="ghost" aria-label={t('desktopSettings.downloadOrder.moveDown', { name: label(name) })} disabled={i === list.length - 1} onClick={() => move(i, 1)}>
              <ChevronDown className="size-3" />
            </Button>
          </li>
        ))}
      </ol>
      <div className="flex flex-wrap items-center gap-2">
        {order.length ? (
          <Button size="sm" variant="outline" onClick={() => set('downloadOrder', [])}>
            {t('desktopSettings.downloadOrder.useDefault')}
          </Button>
        ) : (
          <span className="text-[11px] text-muted-foreground">{t('desktopSettings.downloadOrder.defaultHint')}</span>
        )}
      </div>
    </Section>
  )
}
