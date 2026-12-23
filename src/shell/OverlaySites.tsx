import { useState, type CSSProperties, type ReactNode } from 'react'
import { Eye, Pause, Play, Shrink, Volume2, VolumeX, X } from '@/ui/pixel-icons'
import { Button, Caption, IconButton } from '@/ui'
import { useI18n } from '@/i18n'
import { playerClose, playerControl, usePlayer, type PinnedSite } from '@/lib/sites'
import { SiteIcon, SuggestedSites } from '@/shell/SitePage'

/**
 * The Kryoto Overlay's Sites tab: the pinned sites over the game, one open
 * below the row, and the mini player's controls (the way to take its
 * click-through off again, since a click-through window cannot be clicked).
 */
export function OverlaySites({ sites, slot }: { sites: PinnedSite[]; slot: (id: string) => ReactNode }) {
  const { t } = useI18n()
  const [open, setOpen] = useState<string | null>(sites[0]?.id ?? null)
  const shown = sites.some((s) => s.id === open) ? open : null
  return (
    <div className="flex min-h-0 grow flex-col">
      <MiniPlayerStrip />
      {sites.length ? (
        <div role="tablist" aria-label={t('shell.sites.title')} className="flex shrink-0 gap-1 overflow-x-auto border-b border-border px-3 py-2">
          {sites.map((s) => (
            <Button key={s.id} size="sm" variant={shown === s.id ? 'primary' : 'outline'} role="tab" aria-selected={shown === s.id} onClick={() => setOpen(s.id)}>
              <SiteIcon site={s} className="size-3" />
              <span className="max-w-28 truncate">{s.title}</span>
            </Button>
          ))}
        </div>
      ) : (
        <div className="grid gap-4 p-4">
          <p className="text-xs leading-relaxed text-muted-foreground">{t('shell.sites.overlayEmpty')}</p>
          <SuggestedSites onOpen={setOpen} />
        </div>
      )}
      <div className="relative flex min-h-0 grow flex-col">{shown ? slot(shown) : null}</div>
    </div>
  )
}

/** The mini player's volume, here and on its own bar. */
export function VolumeSlider({ value, onChange, className }: { value: number; onChange: (v: number) => void; className: string }) {
  const { t } = useI18n()
  const at = Math.round(value * 100)
  return <input type="range" min={0} max={100} value={at} aria-label={t('shell.sites.volume')} style={{ '--at': `${at}%` } as CSSProperties} className={`kryo-range shrink-0 ${className}`} onChange={(e) => onChange(Number(e.target.value) / 100)} />
}

/** The mini player's controls, where the player can always click: the overlay and the Pinned sites page. */
export function MiniPlayerStrip() {
  const { t } = useI18n()
  const player = usePlayer()
  return player?.open ? (
    <div className="flex shrink-0 flex-wrap items-center gap-1 border-b border-border px-3 py-2">
      <Shrink className="size-3 shrink-0 text-muted-foreground" aria-hidden />
      <Caption className="mr-auto min-w-0 truncate">{player.title || t('shell.sites.miniPlayer')}</Caption>
      {player.controls ? (
        <IconButton label={player.paused ? t('shell.sites.play') : t('shell.sites.pause')} onClick={() => void playerControl('toggle')}>
          {player.paused ? <Play className="size-3" aria-hidden /> : <Pause className="size-3" aria-hidden />}
        </IconButton>
      ) : null}
      <IconButton label={player.muted ? t('shell.sites.unmute') : t('shell.sites.mute')} onClick={() => void playerControl(player.muted ? 'unmute' : 'mute')}>
        {player.muted ? <VolumeX className="size-3" aria-hidden /> : <Volume2 className="size-3" aria-hidden />}
      </IconButton>
      {player.controls ? <VolumeSlider value={player.muted ? 0 : player.volume} onChange={(v) => void playerControl('volume', v)} className="w-20" /> : null}
      {player.clickThrough ? (
        <Button size="sm" onClick={() => void playerControl('clickThrough', 0)}>
          <Eye className="size-3" aria-hidden />
          {t('shell.sites.clickThroughOff')}
        </Button>
      ) : null}
      <IconButton label={t('shell.sites.closePlayer')} onClick={() => void playerClose()}>
        <X className="size-3" aria-hidden />
      </IconButton>
    </div>
  ) : null
}
