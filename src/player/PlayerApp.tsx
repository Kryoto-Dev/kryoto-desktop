import { useEffect, useState } from 'react'
import { ExternalLink, EyeOff, MessageSquare, Pause, Play, Volume2, VolumeX, X } from '@/ui/pixel-icons'
import { call, on } from '@/lib/bridge'
import { I18nProvider, useI18n } from '@/i18n'
import type { PlayerState } from '@/lib/sites'

/**
 * The mini player's bar (sites.rs `player`): the top of a small window that
 * stays over games, above YouTube's or Twitch's own player. Drag it by the
 * title; the window's edges resize it. Its commands are its own
 * (capabilities/player.json): it reaches nothing else of Kryoto's. Its words
 * are in the app's language (the main window's stored choice).
 */
export function PlayerApp() {
  return (
    <I18nProvider>
      <PlayerBar />
    </I18nProvider>
  )
}

function PlayerBar() {
  const { t } = useI18n()
  const [s, setS] = useState<PlayerState | null>(null)
  useEffect(() => {
    let stop: (() => void) | undefined
    let gone = false
    void call<PlayerState>('player_state').then(setS).catch(() => {})
    void on<PlayerState>('player-state', setS).then((fn) => (gone ? fn() : (stop = fn)))
    return () => {
      gone = true
      stop?.()
    }
  }, [])
  const control = (action: string, value?: number) => void call('player_control', { action, value: value ?? null }).catch(() => {})
  const btn = 'kryo-pill grid size-7 shrink-0 place-items-center text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground'
  const volume = s?.muted ? 0 : (s?.volume ?? 1)
  return (
    <div className="flex h-screen items-center gap-1 overflow-hidden bg-background px-1.5 text-foreground">
      <span className="drag min-w-0 grow cursor-move truncate px-1 text-[11px] text-muted-foreground" title={s?.title}>
        {s?.title || t('shell.sites.miniPlayer')}
      </span>
      <button type="button" className={btn} aria-label={s?.paused ? t('shell.sites.play') : t('shell.sites.pause')} title={s?.paused ? t('shell.sites.play') : t('shell.sites.pause')} onClick={() => control('toggle')}>
        {s?.paused ? <Play className="size-3" aria-hidden /> : <Pause className="size-3" aria-hidden />}
      </button>
      <button type="button" className={btn} aria-label={s?.muted ? t('shell.sites.unmute') : t('shell.sites.mute')} title={s?.muted ? t('shell.sites.unmute') : t('shell.sites.mute')} onClick={() => control(s?.muted ? 'unmute' : 'mute')}>
        {s?.muted ? <VolumeX className="size-3" aria-hidden /> : <Volume2 className="size-3" aria-hidden />}
      </button>
      <input
        type="range"
        min={0}
        max={100}
        value={Math.round(volume * 100)}
        aria-label={t('shell.sites.volume')}
        className="w-16 shrink-0 accent-foreground"
        onChange={(e) => control('volume', Number(e.target.value) / 100)}
      />
      {s?.chatAvailable ? (
        <button type="button" className={`${btn} ${s.chat ? 'bg-secondary text-foreground' : ''}`} aria-pressed={s.chat} aria-label={t('shell.sites.chatBeside')} title={t('shell.sites.chatBeside')} onClick={() => control('chat', s.chat ? 0 : 1)}>
          <MessageSquare className="size-3" aria-hidden />
        </button>
      ) : null}
      <button type="button" className={btn} aria-label={t('shell.sites.clickThrough')} title={t('shell.sites.clickThroughHint')} onClick={() => control('clickThrough', 1)}>
        <EyeOff className="size-3" aria-hidden />
      </button>
      <button type="button" className={btn} aria-label={t('shell.sites.openInKryoto')} title={t('shell.sites.openInKryoto')} onClick={() => void call('player_show_page').catch(() => {})}>
        <ExternalLink className="size-3" aria-hidden />
      </button>
      <button type="button" className={btn} aria-label={t('shell.sites.closePlayer')} title={t('shell.sites.closePlayer')} onClick={() => void call('player_close').catch(() => {})}>
        <X className="size-3" aria-hidden />
      </button>
    </div>
  )
}
