import { useEffect, useRef, useState } from 'react'
import { Button, Caption, Check, Section, Segmented } from '@/ui'
import { library, type LibraryGame } from '@/lib/library'
import { cn } from '@/lib/utils'
import {
  IDLE_WAITS,
  idleSaverOn,
  idleSaverWait,
  Saver,
  SCREENSAVER_WAITS,
  screensaverOn,
  screensaverVariant,
  screensaverWait,
  setIdleSaverOn,
  setIdleSaverWait,
  setScreensaverOn,
  setScreensaverVariant,
  setScreensaverWait,
  useSaverTitles,
} from '@/bigpicture/Screensaver'
import { SAVERS, type SaverId } from '@/bigpicture/screensavers'
import { SaverCanvas } from '@/bigpicture/screensavers/SaverCanvas'
import { INFO_IDS, saverInfo, setSaverInfo, type InfoId } from '@/bigpicture/screensavers/info'
import { useT } from '@/i18n'

/** Settings' screensaver pictures: small, so a few frames a second is plenty. */
const THUMB_FPS = 8

/**
 * Settings > Display & sound, Screensaver (bigpicture/Screensaver.tsx): the
 * one place for both screensavers, the normal window's when it is left alone
 * (off until turned on) and Big Picture's (on), each with its own wait; which
 * picture, what it shows besides it, and a way to see it now, shared by both.
 * Each choice is a small live picture of itself in the reader's theme, drawn
 * only while this section is on screen.
 */
export function ScreensaverSection({ bigPicture }: { bigPicture: boolean }) {
  const t = useT()
  const [windowOn, setWindowOn] = useState(idleSaverOn)
  const [windowWait, setWindowWait] = useState(idleSaverWait)
  const [on, setOn] = useState(screensaverOn)
  const [wait, setWait] = useState(screensaverWait)
  const [which, setWhich] = useState(screensaverVariant)
  const [info, setInfo] = useState<Set<InfoId>>(saverInfo)
  const [now, setNow] = useState(false)
  const [games, setGames] = useState<LibraryGame[]>([])
  const { titles, lastPlayed } = useSaverTitles(games)
  const tiles = useRef<HTMLDivElement | null>(null)
  const [seen, setSeen] = useState(false)

  useEffect(() => {
    let live = true
    void library
      .list()
      .then((list) => live && setGames(list))
      .catch(() => {})
    return () => {
      live = false
    }
  }, [])
  // The pictures move only while you can see them.
  useEffect(() => {
    const el = tiles.current
    if (!el) return
    const watch = new IntersectionObserver(([entry]) => setSeen(!!entry?.isIntersecting))
    watch.observe(el)
    return () => watch.disconnect()
  }, [])

  const pick = (id: SaverId) => {
    setWhich(id)
    setScreensaverVariant(id)
  }
  const toggleInfo = (id: InfoId, shown: boolean) => {
    const next = new Set(info)
    if (shown) next.add(id)
    else next.delete(id)
    setInfo(next)
    setSaverInfo(next)
  }
  const minutes = (list: readonly number[]) => list.map((m) => ({ value: String(m), label: t('bigpicture.screensaver.settings.minutes', { count: m }) }))

  return (
    <Section title={t('bigpicture.screensaver.settings.title')} hint={t('bigpicture.screensaver.settings.hint')} anchor="screensaver">
      <Check
        checked={windowOn}
        onChange={(v) => {
          setWindowOn(v)
          setIdleSaverOn(v)
        }}
        label={t('bigpicture.screensaver.settings.window')}
      />
      {windowOn ? (
        <Segmented
          label={t('bigpicture.screensaver.settings.after')}
          value={String(windowWait)}
          options={minutes(IDLE_WAITS)}
          onChange={(v) => {
            setWindowWait(Number(v))
            setIdleSaverWait(Number(v))
          }}
        />
      ) : null}
      {bigPicture ? (
        <>
          <Check
            checked={on}
            onChange={(v) => {
              setOn(v)
              setScreensaverOn(v)
            }}
            label={t('bigpicture.screensaver.settings.on')}
          />
          {on ? (
            <Segmented
              label={t('bigpicture.screensaver.settings.afterBigPicture')}
              value={String(wait)}
              options={minutes(SCREENSAVER_WAITS)}
              onChange={(v) => {
                setWait(Number(v))
                setScreensaverWait(Number(v))
              }}
            />
          ) : null}
        </>
      ) : null}
      <div ref={tiles} role="radiogroup" aria-label={t('bigpicture.screensaver.settings.picture')} className="grid grid-cols-2 gap-3 sm:grid-cols-3">
        {SAVERS.map((s, i) => {
          const id = s.id as SaverId
          const chosen = which === id
          return (
            <button
              key={id}
              type="button"
              role="radio"
              aria-checked={chosen}
              tabIndex={chosen ? 0 : -1}
              title={t(`bigpicture.screensaver.hint.${id}`)}
              onClick={() => pick(id)}
              onKeyDown={(e) => {
                const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0
                if (!step) return
                e.preventDefault()
                const next = SAVERS[(i + step + SAVERS.length) % SAVERS.length]!
                pick(next.id as SaverId)
                e.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>('[role="radio"]').item((i + step + SAVERS.length) % SAVERS.length)?.focus()
              }}
              className={cn('kryo-radius group grid gap-2 border p-2 text-left transition-colors', chosen ? 'border-primary' : 'border-border hover:border-foreground/40')}
            >
              <span className="kryo-radius relative block aspect-video overflow-hidden border border-border/60 bg-background">
                {seen && !now ? <SaverCanvas id={id} fps={THUMB_FPS} titles={titles} lastPlayed={lastPlayed} thumb /> : null}
              </span>
              <span className={cn('px-1 text-[10px] font-bold uppercase tracking-wider', chosen ? 'text-foreground' : 'text-muted-foreground')}>
                {t(`bigpicture.screensaver.name.${id}`)}
              </span>
            </button>
          )
        })}
      </div>
      <Caption>{t(`bigpicture.screensaver.hint.${which}`)}</Caption>
      <div role="group" aria-label={t('bigpicture.screensaver.settings.shows')} className="grid gap-2">
        <span className="text-[10px] uppercase tracking-wider text-muted-foreground">{t('bigpicture.screensaver.settings.shows')}</span>
        <div className="grid gap-2 sm:grid-cols-2">
          {INFO_IDS.map((id) => (
            <Check key={id} checked={info.has(id)} onChange={(v) => toggleInfo(id, v)} label={t(`bigpicture.screensaver.settings.info.${id}`)} />
          ))}
        </div>
      </div>
      <div>
        <Button size="sm" onClick={() => setNow(true)}>
          {t('bigpicture.screensaver.settings.showNow')}
        </Button>
      </div>
      {now ? <Saver games={games} variant={which} onWake={() => setNow(false)} /> : null}
    </Section>
  )
}
