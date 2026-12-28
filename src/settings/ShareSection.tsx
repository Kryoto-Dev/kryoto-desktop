import { useEffect, useState } from 'react'
import { Button, Check, Dropdown, inputCls } from '@/ui'
import { Gauge, Share2, TriangleAlert } from '@/ui/pixel-icons'
import { call, errorText } from '@/lib/bridge'
import { formatBytes } from '@/lib/downloads'
import { NewHere } from '@/ui/FeatureNotice'
import type { Settings } from '@/lib/settings'
import { anchorId } from '@/lib/setting-anchor'
import { useT } from '@/i18n'

/** Its new-setting dot (ui/FeatureNotice.tsx `NEW_IN_SETTINGS`). */
export const SHARE_ID = 'share'

/** src-tauri nodes/share.rs `ShareStatus`. */
type ShareStatus = {
  state: 'off' | 'starting' | 'sharing' | 'trouble'
  problem: string | null
  used: number
  cap: number
  held: number
  players: number
  uploadMbit: number
}

const shareApi = {
  status: () => call<ShareStatus>('share_status'),
  measure: () => call<number>('share_measure_upload'),
}

const CAPS = ['25', '50', '100', '250', '500', '1000']

/**
 * Settings > Downloads > Kryoto Nodes > Share with other players (kryoto-node
 * docs/SHARING.md): the KDN files this PC downloaded go to other players from
 * here, with no role, no Kryoto Node app and no Kryos. Only under Automatic
 * (with only Kryoto's servers no player connects here), only signed in, and
 * the local-law question comes before the first time it turns on. Then: the
 * upload measured once, the space and upload caps, and what it is doing.
 */
export function ShareSection({ s, set, patch, signedIn }: { s: Settings; set: <K extends keyof Settings>(k: K, v: Settings[K]) => void; patch: (p: Partial<Settings>) => void; signedIn: boolean }) {
  const t = useT()
  const [asking, setAsking] = useState(false)
  const [checked, setChecked] = useState(false)
  const [status, setStatus] = useState<ShareStatus | null>(null)
  const [measuring, setMeasuring] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  // src-tauri keeps the measured speed itself; this shows it at once.
  const [measuredNow, setMeasuredNow] = useState<number | null>(null)
  const measured = measuredNow ?? s.shareMeasuredUpMbit
  const auto = s.connect !== 'kryoto'
  const on = s.share && s.shareLaws && auto

  // What it is doing, asked every few seconds while it is on and on screen.
  useEffect(() => {
    let live = true
    const look = () => void shareApi.status().then((st) => live && setStatus(st), () => live && setStatus(null))
    look()
    const timer = on ? window.setInterval(look, 4000) : undefined
    return () => {
      live = false
      if (timer) window.clearInterval(timer)
    }
  }, [on, s.shareCapGb, s.shareUploadMbit])

  const measure = () => {
    setMeasuring(true)
    setProblem(null)
    void shareApi
      .measure()
      .then(setMeasuredNow)
      .catch((e: unknown) => setProblem(errorText(e)))
      .finally(() => setMeasuring(false))
  }

  const turn = (next: boolean) => {
    if (!next) return set('share', false)
    if (!s.shareLaws) return setAsking(true)
    set('share', true)
  }
  const confirmLaws = () => {
    patch({ shareLaws: true, share: true })
    setAsking(false)
    // The upload is measured the first time, for the cap's default.
    if (!measured) measure()
  }

  const measuredSpeed = measured ? `${measured} ${t('settings.share.mbit')}` : null
  const halfSpeed = measured ? `${Math.max(1, Math.floor(measured / 2))} ${t('settings.share.mbit')}` : null
  const uploadMode = s.shareUploadMbit === null ? 'half' : s.shareUploadMbit === 0 ? 'none' : 'custom'

  return (
    <div id={anchorId('share')} className="kryo-radius grid gap-2.5 border border-border bg-card px-4 py-3">
      <p className="m-0 flex items-center gap-2 text-xs font-bold text-foreground">
        <Share2 className="size-3.5 shrink-0" aria-hidden />
        {t('settings.share.title')}
        {/* New only where the switch is offered (FeatureNotice `connectAuto`): seen by a guest or under
            only Kryoto's servers, it would be gone by the time the switch shows. */}
        {auto && signedIn ? <NewHere id={SHARE_ID} /> : null}
      </p>
      <p className="m-0 text-[11px] leading-relaxed text-muted-foreground">
        {t('settings.share.body')} {t('settings.share.whileRuns')}
      </p>
      <p className="m-0 text-[11px] leading-relaxed text-muted-foreground">{t('settings.share.noKryos')}</p>

      {!auto ? (
        <p className="m-0 text-[11px] leading-relaxed text-muted-foreground">{t('settings.share.onlyAuto')}</p>
      ) : !signedIn ? (
        <p className="m-0 text-[11px] leading-relaxed text-muted-foreground">{t('settings.share.signIn')}</p>
      ) : (
        <>
          <Check checked={on} onChange={turn} label={t('settings.share.switch')} />

          {asking ? (
            <div className="kryo-radius grid gap-2 border border-warning/60 px-3 py-2.5" role="group" aria-label={t('settings.share.laws.title')}>
              <p className="m-0 flex items-center gap-2 text-xs font-bold text-foreground">
                <TriangleAlert className="size-3.5 shrink-0 text-warning" aria-hidden />
                {t('settings.share.laws.title')}
              </p>
              <p className="m-0 text-[11px] leading-relaxed text-muted-foreground">{t('settings.share.laws.body')}</p>
              <Check checked={checked} onChange={setChecked} label={t('settings.share.laws.confirm')} />
              <span className="flex flex-wrap gap-2">
                <Button size="sm" disabled={!checked} onClick={confirmLaws}>
                  {t('settings.share.laws.go')}
                </Button>
                <Button size="sm" variant="ghost" onClick={() => setAsking(false)}>
                  {t('common.cancel')}
                </Button>
              </span>
            </div>
          ) : null}

          {on ? (
            <>
              <div className="grid gap-1.5">
                <span className="text-xs text-foreground">{t('settings.share.cap')}</span>
                <Dropdown
                  label={t('settings.share.cap')}
                  value={String(s.shareCapGb)}
                  options={(CAPS.includes(String(s.shareCapGb)) ? CAPS : [...CAPS, String(s.shareCapGb)]).map((v) => ({ value: v, label: t('settings.share.capSize', { size: formatBytes(Number(v) * 1e9) }) }))}
                  onChange={(v) => set('shareCapGb', Number(v))}
                  className="w-fit"
                />
                <p className="m-0 text-[11px] leading-relaxed text-muted-foreground">{t('settings.share.capHint', { used: formatBytes(status?.used ?? 0) })}</p>
              </div>

              <div className="grid gap-1.5">
                <span className="text-xs text-foreground">{t('settings.share.upload')}</span>
                <span className="flex flex-wrap items-center gap-2">
                  <Dropdown
                    label={t('settings.share.upload')}
                    value={uploadMode}
                    options={[
                      { value: 'half', label: halfSpeed ? t('settings.share.uploadHalf', { speed: halfSpeed }) : t('settings.share.uploadHalfUnknown') },
                      { value: 'custom', label: t('settings.share.uploadCustom') },
                      { value: 'none', label: t('settings.share.uploadNone') },
                    ]}
                    onChange={(v) => set('shareUploadMbit', v === 'half' ? null : v === 'none' ? 0 : Math.max(1, Math.floor((measured || 20) / 2)))}
                    className="w-fit"
                  />
                  {uploadMode === 'custom' ? (
                    <label className="flex items-center gap-1.5 text-[11px] text-muted-foreground">
                      <input
                        className={`${inputCls} w-24`}
                        type="number"
                        min={1}
                        max={100000}
                        value={s.shareUploadMbit ?? 1}
                        onChange={(e) => set('shareUploadMbit', Math.max(1, Math.min(100_000, Math.floor(Number(e.target.value) || 1))))}
                        aria-label={t('settings.share.upload')}
                      />
                      {t('settings.share.mbit')}
                    </label>
                  ) : null}
                </span>
                <p className="m-0 text-[11px] leading-relaxed text-muted-foreground">
                  {t('settings.share.uploadHint')} {measuring ? t('settings.share.measuring') : measuredSpeed ? t('settings.share.measured', { speed: measuredSpeed }) : t('settings.share.notMeasured')}
                </p>
                <Button size="sm" variant="ghost" className="w-fit" busy={measuring} onClick={measure}>
                  <Gauge className="size-3" aria-hidden />
                  {t('settings.share.measure')}
                </Button>
              </div>

              <div className="grid gap-0.5 text-[11px] leading-relaxed text-muted-foreground" role="status">
                {status?.state === 'sharing' ? (
                  <>
                    <p className="m-0 text-foreground">{t('settings.share.sharing', { count: status.held })}</p>
                    {status.players ? <p className="m-0">{t('settings.share.players', { count: status.players })}</p> : null}
                  </>
                ) : status?.state === 'trouble' ? (
                  <>
                    <p className="m-0 text-warning">{t('settings.share.trouble', { why: status.problem ?? '' })}</p>
                    <p className="m-0">{t('settings.share.checkingSoon')}</p>
                  </>
                ) : (
                  <p className="m-0">{t('settings.share.starting')}</p>
                )}
              </div>
            </>
          ) : null}
          {problem ? <p className="m-0 text-[11px] text-destructive">{problem}</p> : null}
        </>
      )}
    </div>
  )
}
