import { useCallback, useEffect, useState } from 'react'
import { ExternalLink, Trash2, UserRound } from '@/ui/pixel-icons'
import { Button, Caption } from '@/ui'
import { PictureViewer } from '@/ui/PictureViewer'
import { useT } from '@/i18n'
import { errorText, on } from '@/lib/bridge'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { formatBytes } from '@/lib/downloads'
import { cloudShots, shotSrc, takenLabel, type CloudShot, type CloudView } from '@/lib/screenshots'
import { openExternal } from '@/lib/window'
import { Thumb, useTaken } from '@/library/Screenshots'

/** How many from other PCs show before Show all. */
const FIRST = 8

/**
 * The Screenshots page's part about the account (src-tauri
 * screenshots/cloud.rs): how much room is used, the way to choose which go
 * on the profile (kryo.to's own page), and the pictures taken on the
 * player's other PCs. This PC's own pictures stay in their game's group
 * below; nothing shows twice. Nothing at all while the player is signed out
 * or the feature is not on for them.
 */
export function CloudShots({ onState }: { onState: (onAccount: boolean) => void }) {
  const t = useT()
  const [view, setView] = useState<CloudView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [all, setAll] = useState(false)
  const [open, setOpen] = useState<number | null>(null)
  const showAdult = useShowAdult()

  const load = useCallback(() => {
    cloudShots
      .view()
      .then((v) => {
        setView(v)
        setError(null)
        onState(v.on && (v.perk || v.shots.length > 0))
      })
      .catch((e: unknown) => setError(errorText(e)))
  }, [onState])
  useEffect(load, [load])
  useTaken(load)
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<number>('cloud-shots-changed', () => load()).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [load])

  if (error) return <p className="text-xs text-destructive">{error}</p>
  if (!view?.on) return null
  const site = (() => {
    try {
      return new URL(view.manageUrl).origin
    } catch {
      return 'https://kryo.to'
    }
  })()

  if (!view.perk && !view.shots.length) {
    return (
      <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
        {t('shots.cloud.offer')}
        <Button size="sm" variant="ghost" onClick={() => void openExternal(`${site}/donate`)}>
          {t('shots.cloud.perks')}
        </Button>
      </p>
    )
  }

  const others = view.shots.filter((s) => !s.local)
  const shown = all ? others : others.slice(0, FIRST)
  const full = view.usage.bytes >= view.allowance.totalBytes
  return (
    <section aria-label={t('shots.cloud.title')} className="grid gap-2.5">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <span className="grid gap-1">
          <h2 className="text-sm font-bold text-foreground">{t('shots.cloud.title')}</h2>
          <Caption>
            {t('shots.cloud.usage', { used: formatBytes(view.usage.bytes), total: formatBytes(view.allowance.totalBytes), count: view.usage.shots })}
          </Caption>
        </span>
        <Button size="sm" onClick={() => void openExternal(view.manageUrl)}>
          <UserRound className="size-3" />
          {t('shots.cloud.choose')}
        </Button>
      </header>
      {!view.perk ? <Caption>{t('shots.cloud.ended')}</Caption> : full ? <Caption>{t('shots.cloud.full')}</Caption> : null}
      {others.length ? (
        <>
          <h3 className="text-[11px] uppercase tracking-wider text-muted-foreground">{t('shots.cloud.otherPcs')}</h3>
          <ul className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-4">
            {shown.map((s, i) => (
              <li key={s.id}>
                <Thumb
                  shot={{ name: s.title, token: s.token, taken: s.taken, bytes: s.bytes }}
                  blur={adultBlur(s.nsfw, showAdult)}
                  onOpen={() => setOpen(i)}
                  className="w-full"
                />
              </li>
            ))}
          </ul>
          {others.length > FIRST && !all ? (
            <Button size="sm" variant="ghost" className="w-fit" onClick={() => setAll(true)}>
              {t('shots.cloud.showAll', { count: others.length })}
            </Button>
          ) : null}
        </>
      ) : null}
      {open !== null && others.length ? <CloudViewer shots={others} start={open} onClose={() => setOpen(null)} onChanged={load} /> : null}
    </section>
  )
}

/** One picture from the account, big: Open in the system's viewer, or Delete (asks once). */
function CloudViewer({ shots, start, onClose, onChanged }: { shots: CloudShot[]; start: number; onClose: () => void; onChanged: () => void }) {
  const t = useT()
  const [at, setAt] = useState(start)
  const [note, setNote] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [confirm, setConfirm] = useState(false)
  const index = Math.min(at, shots.length - 1)
  const shot = shots[index]
  useEffect(() => {
    if (!shots.length) onClose()
  }, [shots.length, onClose])
  if (!shot) return null
  const run = async (job: () => Promise<unknown>) => {
    setBusy(true)
    setNote(null)
    try {
      await job()
    } catch (e) {
      setNote(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <PictureViewer
      pictures={shots.map((s) => ({
        src: shotSrc(s.token),
        preview: shotSrc(s.token, true),
        alt: t('shots.cloud.alt', { title: s.title, when: takenLabel(s.taken) }),
        width: s.width,
        height: s.height,
        adult: s.nsfw,
      }))}
      index={index}
      onIndex={(i) => {
        setNote(null)
        setConfirm(false)
        setAt(i)
      }}
      onClose={onClose}
      footer={
        <>
          <span className="mr-auto min-w-0 truncate text-[11px] text-muted-foreground">
            {note ?? t('shots.cloud.line', { machine: shot.machine || t('shots.cloud.unknownPc'), size: formatBytes(shot.bytes) })}
            {!note && shot.onProfile ? ` · ${t('shots.cloud.onProfile')}` : ''}
          </span>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run(() => cloudShots.open(shot.token))}>
            <ExternalLink className="size-3" />
            {t('shots.cloud.open')}
          </Button>
          <Button
            size="sm"
            variant="danger"
            disabled={busy}
            onBlur={() => setConfirm(false)}
            onClick={() =>
              confirm
                ? void run(async () => {
                    await cloudShots.remove(shot.token)
                    setConfirm(false)
                    onChanged()
                  })
                : setConfirm(true)
            }
          >
            <Trash2 className="size-3" />
            {confirm ? t('shots.cloud.pressAgain') : t('shots.cloud.delete')}
          </Button>
        </>
      }
    />
  )
}
