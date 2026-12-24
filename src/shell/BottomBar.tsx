import { Bell, Download, FileArchive, MessageCircle, MessagesSquare, Pin, Play, Plus } from '@/ui/pixel-icons'
import { PixelBar } from '@/ui/pixel-scene'
import { formatSpeed, isWorking, phaseOf, progressOf, type Download as Dl } from '@/lib/downloads'
import { useSettings } from '@/lib/settings'
import { leaves } from '@/ui/leave'
import { useDesign } from '@/lib/design'
import { NameProgress } from '@/ui/NameProgress'
import { Num } from '@/ui/Num'
import { ToastActionButton, type Toast } from '@/shell/Toasts'
import { useSocialBadge } from '@/hooks/useSocialBadge'
import { useI18n } from '@/i18n'
import { SiteButton } from '@/shell/SitePage'
import { FLUXER_ID, useSiteState, type PinnedSite } from '@/lib/sites'

const chip =
  'kryo-pill flex h-7 items-center gap-2 px-3 text-[10px] uppercase tracking-wider text-muted-foreground transition-colors max-sm:px-2 hover:bg-secondary hover:text-foreground'

/**
 * The footer: Add a Game and Install from a file, the download in progress drawn as the site's ASCII
 * bar (click for Downloads), the latest notice while the Store covers the
 * corner, and Friends & Chat.
 */
export function BottomBar({
  downloads,
  notice,
  onNotice,
  onDismissNotice,
  onAddGame,
  onInstallFile,
  onDownloads,
  onFriends,
  friendsActive = false,
  fluxerChat = false,
  sites = [],
  siteActive = null,
  onSite,
  onSites,
}: {
  downloads: Dl[]
  notice: Toast | null
  onNotice: (t: Toast) => void
  onDismissNotice: (key: number) => void
  onAddGame: () => void
  /** A game's .7z already on this PC (downloads/InstallFromFile.tsx). */
  onInstallFile: () => void
  onDownloads: () => void
  /** None for an account friends and chat are not on for. */
  onFriends?: () => void
  friendsActive?: boolean
  /** Fluxer is the chat (Settings, General): the chat button opens it. */
  fluxerChat?: boolean
  /** Pinned sites, a button each (the first few), and the list. */
  sites?: PinnedSite[]
  siteActive?: string | null
  onSite?: (id: string) => void
  onSites?: () => void
}) {
  const design = useDesign()
  const { t } = useI18n()
  const kryotoWaiting = useSocialBadge().total
  // Fluxer's own count, from its page's title as a browser tab shows it.
  const fluxerBadge = useSiteState(FLUXER_ID)?.badge ?? null
  const waitingSocial = fluxerChat ? (fluxerBadge ?? 0) : kryotoWaiting
  const bits = !!useSettings()?.speedInBits
  const active = downloads.find(isWorking)
  const count = (status: Dl['status']) => downloads.filter((d) => d.status === status).length
  // A row stopped only for a sign-in carries on by itself once there is one
  // (src-tauri downloads.rs `signed_out`): waiting, not failed.
  const forSignIn = downloads.filter((d) => d.status === 'failed' && /once you are signed in|Sign in and it carries on/i.test(d.error ?? '')).length
  const failed = count('failed') - forSignIn
  const waiting = [
    failed ? t('shell.footer.failed', { count: failed }) : '',
    forSignIn ? t('shell.footer.waitingSignIn', { count: forSignIn }) : '',
    count('paused') ? t('shell.footer.paused', { count: count('paused') }) : '',
    count('queued') ? t('shell.footer.queued', { count: count('queued') }) : '',
  ].filter(Boolean)
  return (
    <footer className="grid h-10 shrink-0 grid-cols-[1fr_auto_1fr] items-center overflow-x-clip border-t border-border bg-background px-2">
      <div className="flex">
        <button type="button" className={chip} onClick={onAddGame} title={t('shell.footer.addGame')}>
          <Plus className="size-3" />
          {/* A narrow window keeps the icon; the name stays for screen readers. */}
          <span className="whitespace-nowrap max-md:sr-only">{t('shell.footer.addGame')}</span>
        </button>
        <button type="button" className={chip} onClick={onInstallFile} title={t('shell.footer.installFileHint')}>
          <FileArchive className="size-3" />
          <span className="whitespace-nowrap max-md:sr-only">{t('shell.footer.installFile')}</span>
        </button>
      </div>

      <button type="button" onClick={onDownloads} className={`${chip} justify-center md:min-w-72`} aria-label={t('shell.footer.downloads')}>
        {active ? (
          <>
            {design === 'shelf' ? (
              // Shelf: the name is the bar, arriving with the real progress (ui/NameProgress); the phase when it is not downloading.
              active.status === 'downloading' ? (
                <NameProgress name={active.meta.title} progress={progressOf(active)} moving={isWorking(active)} maxChars={24} className="text-foreground" />
              ) : (
                <span className="max-w-40 truncate text-foreground">{phaseOf(t, active)}</span>
              )
            ) : (
              <>
                <span className="max-w-40 truncate text-foreground">
                  {active.status === 'downloading' ? active.meta.title : phaseOf(t, active)}
                </span>
                <PixelBar at={progressOf(active)} cells={16} className="text-[11px] text-foreground" />
              </>
            )}
            {/* A fixed width: the whole group is centred, so a figure changing length would slide it. */}
            <span className="w-32 text-left tabular-nums max-sm:w-auto">
              {Math.round(progressOf(active) * 100)}%
              {active.status === 'downloading' && active.speed ? ` · ${formatSpeed(active.speed, bits)}` : ''}
            </span>
          </>
        ) : (
          <>
            <Download className="size-3" />
            {[t('shell.footer.downloads'), ...waiting].join(' · ')}
          </>
        )}
      </button>

      <div className="flex justify-end gap-1">
        {onSites ? (
          <nav aria-label={t('shell.sites.title')} className="flex items-center gap-0.5">
            {sites.slice(0, 6).map((s) => (
              <SiteButton key={s.id} site={s} active={siteActive === s.id} onOpen={() => onSite?.(s.id)} className={`${chip} px-2 max-lg:hidden`} />
            ))}
            <button type="button" className={`${chip} px-2 ${siteActive === '' ? 'bg-secondary text-foreground' : ''}`} aria-label={t('shell.sites.title')} title={t('shell.sites.title')} onClick={onSites}>
              <Pin className="size-3" aria-hidden />
              {sites.length ? null : <span className="max-md:sr-only">{t('shell.sites.short')}</span>}
            </button>
          </nav>
        ) : null}
        {notice ? (
          <button
            type="button"
            onClick={() => onNotice(notice)}
            ref={leaves}
            className="kryo-pill kryo-toast flex h-7 max-w-80 items-center gap-2 bg-primary px-3 text-[10px] font-bold uppercase tracking-wider text-primary-foreground"
          >
            {notice.gameId ? <Play className="size-3" /> : <Bell className="size-3" />}
            <span className="truncate">{notice.title}</span>
          </button>
        ) : null}
        {notice?.action ? <ToastActionButton toast={notice} onDismiss={onDismissNotice} className="kryo-pill h-7 px-3" /> : null}
        {notice?.decline ? <ToastActionButton toast={notice} which="decline" onDismiss={onDismissNotice} className="kryo-pill h-7 px-3 text-muted-foreground" /> : null}
        {onFriends ? <button
          type="button"
          className={`${chip} ${friendsActive ? 'bg-secondary text-foreground' : ''}`}
          aria-current={friendsActive ? 'page' : undefined}
          aria-label={
            fluxerChat
              ? waitingSocial
                ? `Fluxer (${waitingSocial})`
                : 'Fluxer'
              : waitingSocial
                ? t('shell.footer.friendsNew', { count: waitingSocial })
                : t('shell.footer.friends')
          }
          onClick={onFriends}
        >
          {fluxerChat ? 'Fluxer' : t('shell.footer.friends')}
          {waitingSocial ? (
            <span className="kryo-pill bg-primary px-1.5 text-[10px] font-bold tabular-nums tracking-normal text-primary-foreground" aria-hidden>
              <Num value={waitingSocial}>{waitingSocial > 99 ? '99+' : waitingSocial}</Num>
            </span>
          ) : fluxerChat ? (
            <MessagesSquare className="size-3" />
          ) : (
            <MessageCircle className="size-3" />
          )}
        </button> : null}
      </div>
    </footer>
  )
}
