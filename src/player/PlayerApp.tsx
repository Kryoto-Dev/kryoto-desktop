import { useEffect, useState, type ReactNode } from 'react'
import { ExternalLink, EyeOff, MessageSquare, Pause, Play, Volume2, VolumeX, X } from '@/ui/pixel-icons'
import { call, on } from '@/lib/bridge'
import { I18nProvider, useI18n } from '@/i18n'
import type { PlayerState } from '@/lib/sites'
import { VolumeSlider } from '@/shell/OverlaySites'
import { SiteIcon } from '@/shell/SitePage'

/**
 * The mini player's bar (sites.rs `player`): the top of a small window that
 * stays over games. On Windows it lies over the top of the video while somebody
 * points at it (sites.rs `follow_pointer`), elsewhere it has a strip of its own
 * above YouTube's or Twitch's player. Drag it by the title; the window's edges resize it. Its commands are its own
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
    void call<PlayerState>('player_state').then((state) => gone || setS(state)).catch(() => {})
    void on<PlayerState>('player-state', setS).then((fn) => (gone ? fn() : (stop = fn)))
    return () => {
      gone = true
      stop?.()
    }
  }, [])
  const control = (action: string, value?: number) => void call('player_control', { action, value: value ?? null }).catch(() => {})
  const btn = 'kryo-pill grid size-8 shrink-0 place-items-center text-foreground transition-colors hover:bg-secondary focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-foreground'
  const volume = s?.muted ? 0 : (s?.volume ?? 1)
  const site = s?.chatAvailable || /twitch\.tv/.test(s?.page ?? '') ? 'Twitch' : 'YouTube'
  // The page's own title ends in the site's name, which stands under it here.
  const title = s?.title.replace(/\s+[-–]\s+(YouTube|Twitch)$/, '') || t('shell.sites.miniPlayer')
  const button = (label: string, icon: ReactNode, onClick: () => void, hint = label) => (
    <button type="button" className={btn} aria-label={label} title={hint} onClick={onClick}>
      {icon}
    </button>
  )
  return (
    <div className="@container h-screen overflow-hidden bg-background text-foreground">
      <div className="flex h-full items-center gap-0.5 pl-2.5 pr-2">
        <div className="drag flex h-full min-w-0 grow cursor-move items-center gap-2.5 pr-2" title={s?.title}>
          <span className="pointer-events-none hidden size-7 shrink-0 place-items-center kryo-radius bg-foreground text-background @[340px]:grid">
            <SiteIcon site={{ title: site, url: s?.page || 'https://www.youtube.com/' }} className="size-4" />
          </span>
          <span className="pointer-events-none grid min-w-0 leading-tight">
            <span className="truncate text-[13px] font-bold">{title}</span>
            <span className="truncate text-[11px] text-muted-foreground">{site}</span>
          </span>
        </div>
        {s?.controls ? button(s.paused ? t('shell.sites.play') : t('shell.sites.pause'), s.paused ? <Play className="size-4" aria-hidden /> : <Pause className="size-4" aria-hidden />, () => control('toggle')) : null}
        <div className="group/volume flex shrink-0 items-center">
          {button(s?.muted ? t('shell.sites.unmute') : t('shell.sites.mute'), s?.muted ? <VolumeX className="size-4" aria-hidden /> : <Volume2 className="size-4" aria-hidden />, () => control(s?.muted ? 'unmute' : 'mute'))}
          {s?.controls ? (
            <span className="flex w-0 items-center overflow-hidden transition-[width] duration-150 group-focus-within/volume:w-20 group-hover/volume:w-20">
              <VolumeSlider value={volume} onChange={(v) => control('volume', v)} className="mx-1 w-[72px]" />
            </span>
          ) : null}
        </div>
        {s?.chatAvailable ? (
          <button type="button" className={`${btn} ${s.chat ? 'bg-secondary' : ''}`} aria-pressed={s.chat} aria-label={t('shell.sites.chatBeside')} title={t('shell.sites.chatBeside')} onClick={() => control('chat', s.chat ? 0 : 1)}>
            <MessageSquare className="size-4" aria-hidden />
          </button>
        ) : null}
        {button(t('shell.sites.clickThrough'), <EyeOff className="size-4" aria-hidden />, () => control('clickThrough', 1), t('shell.sites.clickThroughHint'))}
        {button(t('shell.sites.openInKryoto'), <ExternalLink className="size-4" aria-hidden />, () => void call('player_show_page').catch(() => {}))}
        <span className="mx-1 h-5 w-px shrink-0 bg-border" aria-hidden />
        {button(t('shell.sites.closePlayer'), <X className="size-4" aria-hidden />, () => void call('player_close').catch(() => {}))}
      </div>
    </div>
  )
}
