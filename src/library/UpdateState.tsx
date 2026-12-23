import { useT } from '@/i18n'
import type { GameUpdate } from '@/lib/game-updates'
import { cn } from '@/lib/utils'
import { Download, Pause } from '@/ui/pixel-icons'

type T = ReturnType<typeof useT>
const percent = (u: GameUpdate) => Math.floor(u.progress * 100)

/** What a game's main button says while it has an update. */
export function updateButton(t: T, u: GameUpdate): string {
  return u.state === 'going' ? t('updates.updating', { percent: percent(u) }) : u.state === 'queued' ? t('updates.queued') : u.state === 'paused' ? t('updates.paused') : t('updates.update')
}

/** The same for a tile and a row, which say it before it is pressed too. */
export function updateState(t: T, u: GameUpdate): string {
  return u.state === 'available' ? t('updates.available') : u.state === 'waiting' ? t('updates.queued') : updateButton(t, u)
}

/** Whether pressing the button starts the update; else it opens Downloads. */
export const startsUpdate = (u: GameUpdate) => u.state === 'available' || u.state === 'waiting'

/** The part of a button that is done, behind its words. */
export function UpdateFill({ update: u, onDark = false }: { update: GameUpdate; onDark?: boolean }) {
  if (u.state !== 'going' && u.state !== 'paused') return null
  return <span aria-hidden className={cn('absolute inset-y-0 left-0 transition-[width] duration-300', onDark ? 'bg-foreground/15' : 'bg-primary-foreground/20')} style={{ width: `${percent(u)}%` }} />
}

/** A tile's small word for it. */
export function UpdatePill({ update, className }: { update: GameUpdate | undefined; className?: string }) {
  const t = useT()
  if (!update) return null
  return (
    <span className={cn('kryo-pill pointer-events-none flex items-center gap-1 bg-background/90 px-2 py-0.5 text-[9px] font-bold uppercase tracking-wider tabular-nums text-foreground', className)}>
      {update.state === 'paused' ? <Pause className="size-2.5" /> : <Download className="size-2.5" />}
      {updateState(t, update)}
    </span>
  )
}
