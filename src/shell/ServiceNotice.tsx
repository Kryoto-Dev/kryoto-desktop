import { Matrix } from '@/ui'
import { namedParts, type ServiceHealth } from '@/lib/health'
import { openExternal } from '@/lib/window'
import { blockedLine } from '@/shell/NetworkBlocked'
import { useI18n } from '@/i18n'

/**
 * One quiet line above the footer while Kryoto is not all there. It is outside
 * the Store's web view, so it shows on every tab, and it goes when the problem
 * does. What it promises is what catches up by itself (health.rs, Shell).
 */
export function ServiceNotice({ health, store }: { health: ServiceHealth; store: boolean }) {
  const { t } = useI18n()
  // The internet answers and kryo.to does not: this network blocks it. Say what
  // gets around it, whatever else is known, as the Store does (health.rs never
  // says blocked while the status page says down and nothing gets through).
  if (health.blocked) {
    return (
      <div role="status" className="flex h-7 shrink-0 items-center justify-center gap-2 border-t border-border bg-background px-3 text-[11px] text-muted-foreground">
        <Matrix state="connect" className="size-3 shrink-0" />
        <span className="truncate">{blockedLine(health, t)}</span>
      </div>
    )
  }
  if (health.state === 'ok') return null
  const lead =
    health.state === 'partial'
      ? t('shell.service.partial', { parts: namedParts(health.parts), count: Math.max(1, health.parts.length) })
      : health.state === 'down'
        ? t('shell.service.down')
        : t('shell.service.notAnswering')
  const rest =
    health.state === 'partial'
      ? ''
      : store
        ? ` ${t('shell.service.storeComesBack')}`
        : ` ${t('shell.service.willCatchUp')}`
  return (
    <div role="status" className="flex h-7 shrink-0 items-center justify-center gap-2 border-t border-border bg-background px-3 text-[11px] text-muted-foreground">
      <Matrix state="connect" className="size-3 shrink-0" />
      <span className="truncate">
        {lead}
        {rest}
      </span>
      {health.statusUp ? (
        <button
          type="button"
          onClick={() => void openExternal(health.statusUrl)}
          className="kryo-pill shrink-0 px-1.5 text-foreground/80 underline underline-offset-2 hover:text-foreground"
        >
          {t('shell.service.statusPage')}
        </button>
      ) : null}
    </div>
  )
}
