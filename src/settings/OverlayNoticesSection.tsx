import { SwitchList, SwitchRow } from '@/ui/Choice'
import { NewHere } from '@/ui/FeatureNotice'
import { useT } from '@/i18n'
import { DEFAULT_OVERLAY_NOTICES, NOTICE_KINDS, type NoticeKind, type OverlayNoticeSettings } from '@/lib/overlay-notices'
import type { Settings } from '@/lib/settings'

/**
 * Settings > Running games > Kryoto Overlay: notices over games, an
 * experimental part of the overlay (src-tauri overlay_notices.rs). Off by
 * default; on, each kind can be left out, and Kryoto's sound can go with
 * them (the sounds and volume of Settings > Sounds, never a second set).
 */
export function OverlayNoticesSection({ s, patch }: { s: Settings; patch: (p: Partial<Settings>) => void }) {
  const t = useT()
  const v: OverlayNoticeSettings = { ...DEFAULT_OVERLAY_NOTICES, ...s.overlayNotices }
  const set = (p: Partial<OverlayNoticeSettings>) => patch({ overlayNotices: { ...v, ...p } })
  const label: Record<NoticeKind, string> = {
    achievement: t('settings.overlayNotices.kind.achievement'),
    message: t('settings.overlayNotices.kind.message'),
    call: t('settings.overlayNotices.kind.call'),
    friendRequest: t('settings.overlayNotices.kind.friendRequest'),
    friendOnline: t('settings.overlayNotices.kind.friendOnline'),
    friendPlaying: t('settings.overlayNotices.kind.friendPlaying'),
    download: t('settings.overlayNotices.kind.download'),
    screenshot: t('settings.overlayNotices.kind.screenshot'),
    site: t('settings.overlayNotices.kind.site'),
    controller: t('settings.overlayNotices.kind.controller'),
    other: t('settings.overlayNotices.kind.other'),
  }
  return (
    <div className="grid gap-4">
      <SwitchList label={t('settings.overlayNotices.title')} anchor="overlay-notices">
        <SwitchRow
          checked={v.on}
          onChange={(on) => set({ on })}
          label={t('settings.overlayNotices.on')}
          hint={
            <span className="flex flex-wrap items-center gap-2">
              {t('settings.overlayNotices.hint')}
              <NewHere id="overlay-notices" />
            </span>
          }
        />
        {v.on ? <SwitchRow checked={v.sound} onChange={(sound) => set({ sound })} label={t('settings.overlayNotices.sound')} hint={t('settings.overlayNotices.soundHint')} /> : null}
      </SwitchList>
      {v.on ? (
        <SwitchList label={t('settings.overlayNotices.kinds')}>
          {NOTICE_KINDS.map((k) => (
            <SwitchRow key={k} checked={v[k]} onChange={(on) => set({ [k]: on })} label={label[k]} />
          ))}
        </SwitchList>
      ) : null}
    </div>
  )
}
