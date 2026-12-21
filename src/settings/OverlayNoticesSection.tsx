import { useState } from 'react'
import { BellOff } from '@/ui/pixel-icons'
import { Button } from '@/ui'
import { SwitchList, SwitchRow } from '@/ui/Choice'
import { NewHere } from '@/ui/FeatureNotice'
import { useT } from '@/i18n'
import { DEFAULT_OVERLAY_NOTICES, NOTICE_KINDS, OVERLAY_KEY, QUIET_KEY, setQuiet, type NoticeKind, type OverlayNoticeSettings } from '@/lib/overlay-notices'
import { DEFAULT_SHOT_SETTINGS, keyLabel } from '@/lib/screenshots'
import { errorText } from '@/lib/bridge'
import { useKeyListen } from '@/settings/useKeyListen'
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
        {v.on ? <QuietRow v={v} shotKey={s.screenshots?.key || DEFAULT_SHOT_SETTINGS.key} onKey={(quietKey) => set({ quietKey })} /> : null}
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

/**
 * Do not disturb: nothing over games but calls, on and off here, from the
 * overlay, or with its own key over a game (overlay_notices.rs). Its own
 * command, not the page's save: the key changes it while this page is open.
 */
function QuietRow({ v, shotKey, onKey }: { v: OverlayNoticeSettings; shotKey: string; onKey: (key: string) => void }) {
  const t = useT()
  const [listening, setListening] = useState(false)
  const [held, setHeld] = useState('')
  const [error, setError] = useState<string | null>(null)
  const key = v.quietKey || QUIET_KEY
  useKeyListen(listening, {
    onKey: (k) => {
      // Never one the overlay or the screenshot key already has.
      if (k === OVERLAY_KEY || k === shotKey) {
        setError(t('settings.overlayNotices.quietKeyTaken', { key: keyLabel(k) }))
        return
      }
      setListening(false)
      setError(null)
      onKey(k)
    },
    onError: (why) => setError(why || null),
    onHeld: setHeld,
    onStop: () => setListening(false),
  })
  return (
    <div className="grid gap-2 bg-card">
      <SwitchRow
        checked={v.quiet}
        onChange={(on) => void setQuiet(on).catch((e: unknown) => setError(errorText(e)))}
        label={t('settings.overlayNotices.quiet')}
        hint={t('settings.overlayNotices.quietHint', { key: keyLabel(key) })}
      />
      <div className="grid gap-1.5 px-4 pb-3 pl-11">
        <span className="flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            variant={listening ? 'primary' : 'outline'}
            aria-live="polite"
            onClick={() => {
              setError(null)
              setHeld('')
              setListening((l) => !l)
            }}
          >
            <BellOff className="size-3" aria-hidden />
            {listening ? (held ? t('settings.overlayNotices.quietKeyHeld', { held }) : t('settings.overlayNotices.quietKeyListen')) : t('settings.overlayNotices.quietKey', { key: keyLabel(key) })}
          </Button>
          {key !== QUIET_KEY && !listening ? (
            <Button size="sm" variant="ghost" onClick={() => onKey(QUIET_KEY)}>
              {t('settings.overlayNotices.quietKeyReset', { key: QUIET_KEY })}
            </Button>
          ) : null}
        </span>
        {error ? (
          <p role="alert" className="text-[11px] text-destructive">
            {error}
          </p>
        ) : null}
      </div>
    </div>
  )
}
