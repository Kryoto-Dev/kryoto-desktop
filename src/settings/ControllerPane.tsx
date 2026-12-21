import { useEffect, useMemo, useRef, useState } from 'react'
import { BatteryCharging, BatteryMedium, Gamepad2, RotateCcw, Vibrate } from '@/ui/pixel-icons'
import { Button, Caption, Check, Dropdown, Matrix, Section, Segmented } from '@/ui'
import { PadArtView, PadBadge, type Callout } from '@/controller/PadArtView'
import { PadSetup } from '@/controller/PadSetup'
import { errorText } from '@/lib/bridge'
import { openExternal } from '@/lib/window'
import { clearPadRequest, savePadConfig, usePadInput, usePadStore } from '@/hooks/usePads'
import { isWindowsHost, library, type LibraryGame } from '@/lib/library'
import {
  actsAs,
  assign,
  backOf,
  confirmOf,
  FAMILY_NAMES,
  familyOf,
  isIdentity,
  padApi,
  padLabel,
  REMAPPABLE,
  VIRTUAL_DRIVER_URL,
  type PadConfig,
  type PadInfo,
  type PadPair,
  type PadPrefs,
} from '@/lib/pad'
import { PAD_FAMILIES, type PadControl, type PadFamily } from '@/lib/pad-art'
import { cn } from '@/lib/utils'
import {
  Saver,
  SCREENSAVER_WAITS,
  screensaverOn,
  screensaverVariant,
  screensaverWait,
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
 * Settings > Devices, Controller (kryo.to feature flag `controller`): the pads that are
 * plugged in or were before, drawn as they look and lit up as you press, what
 * each button is called on it, which job it does in games, and how the pad
 * moves around Kryoto. A pad Kryoto does not know (or reads wrong) is set up
 * here, one button at a time (PadSetup).
 */

const MATCHED: Record<PadInfo['model']['matched'], string> = {
  ids: 'recognized by its USB ids',
  name: 'recognized by its name',
  maker: 'recognized by its maker',
  fallback: 'not recognized, drawn as a universal pad',
}

export function ControllerPane() {
  const { pads, config, requested, startError } = usePadStore()
  const known = useMemo(() => {
    // Plugged in first, then the ones seen before.
    const list: { guid: string; pad: PadInfo | null; name: string }[] = pads.map((p) => ({ guid: p.guid, pad: p, name: p.name }))
    for (const [guid, prefs] of Object.entries(config?.pads ?? {})) {
      // Previous Windows versions saved this inactive WGI alias. Keep its
      // settings on disk, but do not offer a dead interface to configure.
      if (guid.slice(8, 24) === '3810000034140000' && guid.slice(28, 30) === '77') continue
      if (!list.some((k) => k.guid === guid)) list.push({ guid, pad: null, name: prefs.name || 'Controller' })
    }
    return list
  }, [pads, config])

  const [chosen, setChosen] = useState<string | null>(null)
  const [setup, setSetup] = useState(false)
  const [preview, setPreview] = useState<PadFamily>('xbox')
  const current = known.find((k) => k.guid === chosen) ?? known[0] ?? null
  // "Configure" on a pad's notification opens this page on that pad.
  useEffect(() => {
    if (!requested) return
    setChosen(requested.guid)
    // Asked for before the list of pads has come in: wait for it, or a pad
    // Kryoto does not know would open on this page without its setup.
    const pad = pads.find((p) => p.guid === requested.guid)
    if (!pad) return
    clearPadRequest()
    // A pad whose buttons Kryoto does not know goes straight to its setup.
    if (!pad.mapped) setSetup(true)
  }, [requested, pads])

  // A Joy-Con pair just made one controller (or two again): the page follows
  // it to what it became.
  const [follow, setFollow] = useState<'pair' | 'half' | null>(null)
  useEffect(() => {
    // Follow a new connection instead of leaving the test drawing on a
    // saved, disconnected profile after its instance/backend changes.
    // A pad asked for by its notification comes first.
    const waiting = requested && !pads.some((p) => p.guid === requested.guid)
    if ((!requested || waiting) && pads.length && !pads.some(p => p.guid === chosen)) {
      const next = (follow === 'pair' && pads.find((p) => p.pair?.combined)) || (follow === 'half' && pads.find((p) => p.side === 'left')) || pads[0]!
      setChosen(next.guid)
      setSetup(false)
      setFollow(null)
    }
  }, [pads])

  const prefs: PadPrefs = (current && config?.pads[current.guid]) || { name: current?.name ?? '', family: null, remap: {}, mapping: null, base: null, sdl: null }
  const family = current ? familyOf(current.pad, prefs) : preview
  const { pressed, axes, last, clearLast } = usePadInput(current?.pad?.id ?? null)
  const [hover, setHover] = useState<PadControl | null>(null)
  const focus = hover ?? last?.control ?? null
  useEffect(() => {
    if (!last) return
    const t = window.setTimeout(clearLast, 1500)
    return () => window.clearTimeout(t)
  }, [last, clearLast])

  // The last button pressed: its row comes into view.
  useEffect(() => {
    if (last) document.getElementById(`pad-row-${last.control}`)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' })
  }, [last])

  const [failed, setFailed] = useState<string | null>(null)
  const save = (next: PadConfig) => {
    setFailed(null)
    void savePadConfig(next).catch((e: unknown) => setFailed(`Not saved: ${errorText(e)}`))
  }
  const setPrefs = (patch: Partial<PadPrefs>) => {
    if (!config || !current) return
    save({ ...config, pads: { ...config.pads, [current.guid]: { ...prefs, ...patch } } })
  }
  const setFlag = (key: 'navigate' | 'notify' | 'games' | 'haptics' | 'virtualPad', v: boolean) => config && save({ ...config, [key]: v })
  const windows = isWindowsHost()
  const name = (c: PadControl) => padLabel(family, c).long
  const pad = current?.pad ?? null
  const unknown = !!pad && !pad.mapped
  // Windows: is the virtual-controller driver there?
  const [driver, setDriver] = useState<boolean | null>(null)
  const checkDriver = () => void padApi.virtualDriver().then(setDriver).catch(() => setDriver(false))
  useEffect(() => {
    if (!windows) return
    checkDriver()
    const timer = window.setInterval(checkDriver, 5000)
    window.addEventListener('focus', checkDriver)
    return () => { window.clearInterval(timer); window.removeEventListener('focus', checkDriver) }
  }, [windows])
  const forgetSetup = () => {
    if (!pad) return
    setFailed(null)
    void padApi.saveSetup(pad.guid, pad.name, null).then((c) => savePadConfig(c)).catch((e: unknown) => setFailed(`Not saved: ${errorText(e)}`))
  }
  const setPair = (key: string, one: boolean) => {
    setFailed(null)
    setFollow(one ? 'pair' : 'half')
    void padApi.joycons(key, one).then((c) => savePadConfig(c)).catch((e: unknown) => {
      setFollow(null)
      setFailed(`Not saved: ${errorText(e)}`)
    })
  }

  return (
    <>
      {failed ? (
        <p role="alert" className="kryo-radius sticky top-2 z-10 border border-destructive/40 bg-card px-3 py-2 text-xs text-destructive">
          {failed}
        </p>
      ) : null}
      <div className="grid gap-3">
        {startError ? (
          <p role="alert" className="text-xs text-destructive">
            Controllers could not start: {startError}
          </p>
        ) : known.length ? (
          <div role="tablist" aria-label="Controllers" className="flex flex-wrap gap-2">
            {known.map((k) => (
              <button
                key={k.guid}
                type="button"
                role="tab"
                aria-selected={k.guid === current?.guid}
                onClick={() => setChosen(k.guid)}
                className={cn(
                  'kryo-pill flex h-9 items-center gap-2 border px-3 text-[11px]',
                  k.guid === current?.guid ? 'border-foreground text-foreground' : 'border-border text-muted-foreground hover:text-foreground',
                )}
              >
                <span className={cn('size-1.5 rounded-full', k.pad ? 'bg-success' : 'bg-muted-foreground/40')} aria-hidden />
                <span className="font-bold">{k.name}</span>
                {k.pad?.battery != null ? (
                  <span className="flex items-center gap-1 text-muted-foreground">
                    {k.pad.charging ? <BatteryCharging className="size-3.5" /> : <BatteryMedium className="size-3.5" />}
                    {k.pad.battery}%
                  </span>
                ) : null}
                {!k.pad ? <span className="text-muted-foreground">Not connected</span> : null}
              </button>
            ))}
          </div>
        ) : (
          <p className="flex items-center gap-2 text-xs text-muted-foreground">
            <Gamepad2 className="size-4" aria-hidden />
            Plug in a controller, or connect one over Bluetooth. Recognized controllers are ready immediately; others get a guided setup.
          </p>
        )}

        {unknown ? (
          <div className="kryo-radius flex flex-wrap items-center gap-4 border border-primary/50 bg-primary/5 p-4">
            <Matrix state="wait" className="size-5 text-primary" />
            <div className="min-w-0 grow">
              <p className="text-sm font-bold text-foreground">Kryoto does not know this controller&apos;s buttons yet</p>
              <p className="mt-0.5 text-xs text-muted-foreground">
                Set it up once: press each button when it asks. About a minute, and then Kryoto and your games read it right.
              </p>
            </div>
            <Button variant="primary" size="sm" onClick={() => setSetup(true)}>
              Set up controller
            </Button>
          </div>
        ) : null}

        {pad?.pair ? <JoyConPair pair={pad.pair} onChoose={setPair} /> : null}

        <div
          className="kryo-radius relative grid justify-items-center gap-3 border border-border bg-card/40 px-6 pb-5 pt-6"
          // A soft light behind the pad, so a black controller reads on a black page.
          style={{ backgroundImage: 'radial-gradient(closest-side, color-mix(in oklab, var(--foreground) 9%, transparent), transparent)' }}
        >
          <PadArtView
            family={family}
            pressed={pressed}
            axes={axes}
            focus={focus}
            onHover={setHover}
            names={name}
            callouts={callouts(family, prefs.remap, !!current)}
            className={cn('max-w-[960px]', (!current?.pad || unknown) && 'opacity-60')}
          />
          <p className="min-h-4 text-center text-xs text-muted-foreground" aria-live="polite">
            {focus ? (
              <>
                <b className="text-foreground">{padLabel(family, focus).long}</b>
                {REMAPPABLE.includes(focus) && actsAs(prefs.remap, focus) !== focus
                  ? `, acts as ${padLabel(family, actsAs(prefs.remap, focus)).long} in games`
                  : null}
              </>
            ) : unknown ? (
              'Set it up first: until then Kryoto cannot tell its buttons apart.'
            ) : current?.pad ? (
              `${current.pad.name}, ${current.pad.custom ? 'set up here' : MATCHED[current.pad.model.matched]}. Press a button to find it.`
            ) : current ? (
              'Not connected. Its settings are kept for when it is back.'
            ) : (
              'How each kind of controller is drawn and named.'
            )}
          </p>
          {pad && !unknown ? (
            <p className="flex flex-wrap items-center justify-center gap-x-3 gap-y-1 text-[11px] text-muted-foreground">
              <span>Buttons not right?</span>
              <button type="button" className="font-bold text-foreground underline-offset-2 hover:underline" onClick={() => setSetup(true)}>
                Set up this controller again
              </button>
              {pad.custom ? (
                <button type="button" className="underline-offset-2 hover:text-foreground hover:underline" onClick={forgetSetup}>
                  Use the standard setup
                </button>
              ) : null}
            </p>
          ) : null}
        </div>
      </div>
      {setup && pad ? <PadSetup pad={pad} family={family} onClose={() => setSetup(false)} /> : null}

      <Section title="Layout" hint="Which buttons this controller has printed on it. Picked from the controller itself; change it if a pad pretends to be another (many PC pads say they are Xbox ones).">
        {current ? (
          <Segmented<PadFamily | 'auto'>
            label="Layout"
            value={prefs.family ?? 'auto'}
            options={[
              { value: 'auto', label: `Auto (${FAMILY_NAMES[current.pad?.model.family ?? familyOf(null, prefs)]})` },
              ...PAD_FAMILIES.map((f) => ({ value: f, label: FAMILY_NAMES[f] })),
            ]}
            onChange={(v) => setPrefs({ family: v === 'auto' ? null : v })}
          />
        ) : (
          <Segmented<PadFamily> label="Layout" value={preview} options={PAD_FAMILIES.map((f) => ({ value: f, label: FAMILY_NAMES[f] }))} onChange={setPreview} />
        )}
        {current?.pad ? (
          <div className="flex flex-wrap gap-2">
            <Button size="sm" disabled={!current.pad.rumble} onClick={() => current.pad && void padApi.rumble(current.pad.id).catch((e: unknown) => setFailed(`It did not rumble: ${errorText(e)}`))} title={current.pad.rumble ? undefined : 'This controller cannot rumble.'}>
              <Vibrate className="size-3.5" />
              Test rumble
            </Button>
          </div>
        ) : null}
      </Section>

      <Section
        title="Buttons"
        hint={
          windows
            ? 'Give a button another job and the button that had it takes over the old one. Games get it through the virtual Xbox controller (below).'
            : 'Give a button another job and the button that had it takes over the old one. SDL games, Wine and Proton all follow this.'
        }
      >
        <div className="grid gap-x-6 gap-y-1 sm:grid-cols-2">
          {REMAPPABLE.map((c) => {
            const job = actsAs(prefs.remap, c)
            const lit = pressed.has(c) || focus === c
            return (
              <div
                key={c}
                id={`pad-row-${c}`}
                onMouseEnter={() => setHover(c)}
                onMouseLeave={() => setHover(null)}
                className={cn('kryo-radius flex items-center gap-3 px-2 py-1.5 transition-colors', lit ? 'bg-secondary' : 'hover:bg-secondary/60')}
              >
                <PadBadge family={family} control={c} label={padLabel(family, c).long} />
                <span className="min-w-0 grow truncate text-xs text-foreground">{padLabel(family, c).long}</span>
                {!current ? null : (
                  <Dropdown<PadControl>
                    size="sm"
                    className="w-32 shrink-0"
                    label={`${padLabel(family, c).long} acts as`}
                    value={job}
                    emphasis={job !== c}
                    onChange={(v) => setPrefs({ remap: assign(prefs.remap, c, v) })}
                    options={REMAPPABLE.map((j) => ({
                      value: j,
                      label: j === c ? `${padLabel(family, j).short} (own)` : `as ${padLabel(family, j).short}`,
                    }))}
                  />
                )}
              </div>
            )
          })}
        </div>
        {current && !isIdentity(prefs.remap) ? (
          <div className="flex flex-wrap items-center gap-3">
            <Button size="sm" variant="ghost" onClick={() => setPrefs({ remap: {} })}>
              <RotateCcw className="size-3.5" />
              Reset all buttons
            </Button>
            {!windows && current.pad && !prefs.sdl ? (
              <span className="flex flex-wrap items-center gap-2 text-[11px] text-warning">
                Set this controller up first, so games can be given these changes.
                <Button size="sm" onClick={() => setSetup(true)}>
                  Set up controller
                </Button>
              </span>
            ) : null}
          </div>
        ) : null}
      </Section>

      {config ? (
        <Section
          title="In games"
          hint={
            windows
              ? 'While a game from your library runs, a controller that is not an Xbox one plays as a virtual Xbox controller, with its setup and button changes, rumble included. Every game that supports Xbox controllers then works with it.'
              : 'Games get this controller’s setup and button changes: SDL games read them, and so do Wine and Proton.'
          }
        >
          {windows ? (
            <>
              <Check checked={config.virtualPad} onChange={(v) => setFlag('virtualPad', v)} label="Play as an Xbox controller in games" />
              {config.virtualPad ? (
                driver ? (
                  <p className="flex items-center gap-2 text-xs text-muted-foreground">
                    <Matrix state="success" className="size-3.5 text-success" />
                    The virtual-controller driver is installed.
                  </p>
                ) : driver === false ? (
                  <div className="kryo-radius flex flex-wrap items-center gap-3 border border-border p-3">
                    <Matrix state="unavailable" className="size-3.5 text-warning" />
                    <p className="min-w-0 grow text-xs text-muted-foreground">
                      Install ViGEmBus once to play as a virtual Xbox controller. Kryoto checks automatically after installation; you can also press Check again.
                    </p>
                    <Button size="sm" onClick={() => void openExternal(VIRTUAL_DRIVER_URL)}>
                      Get the driver
                    </Button>
                    <Button size="sm" variant="ghost" onClick={checkDriver}>
                      Check again
                    </Button>
                  </div>
                ) : null
              ) : null}
              {pad?.xinput ? (
                <p className="text-[11px] text-muted-foreground">This is an Xbox controller: games read it as it is, so it does not need the virtual one.</p>
              ) : null}
            </>
          ) : (
            <Check checked={config.games} onChange={(v) => setFlag('games', v)} label="Give games my setup and button changes" />
          )}
        </Section>
      ) : null}

      {config ? (
        <Section title="Using a controller">
          <Check checked={config.navigate} onChange={(v) => setFlag('navigate', v)} label="Move around Kryoto with a controller" />
          {config.navigate ? (
            <Check checked={config.haptics} onChange={(v) => setFlag('haptics', v)} label="Feel it in the controller as the selection moves (a light rumble)" />
          ) : null}
          <Check checked={config.notify} onChange={(v) => setFlag('notify', v)} label="Show a notification when a controller connects" />
          {config.navigate ? <NavLegend family={family} /> : null}
        </Section>
      ) : null}
      <BigPictureSection />
    </>
  )
}

/**
 * Big Picture's screensaver (bigpicture/Screensaver.tsx): on, which one, what
 * it shows besides its picture, after how long, and a way to see it now. Each
 * choice is a small live picture of itself in the reader's theme, drawn only
 * while this section is on screen.
 */
function BigPictureSection() {
  const t = useT()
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
    if (!el || !on) return
    const watch = new IntersectionObserver(([entry]) => setSeen(!!entry?.isIntersecting))
    watch.observe(el)
    return () => watch.disconnect()
  }, [on])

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

  return (
    <Section title={t('bigpicture.screensaver.settings.title')} hint={t('bigpicture.screensaver.settings.hint')}>
      <Check
        checked={on}
        onChange={(v) => {
          setOn(v)
          setScreensaverOn(v)
        }}
        label={t('bigpicture.screensaver.settings.on')}
      />
      {on ? (
        <>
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
                  className={cn(
                    'kryo-radius group grid gap-2 border p-2 text-left transition-colors',
                    chosen ? 'border-primary' : 'border-border hover:border-foreground/40',
                  )}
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
          <div className="flex flex-wrap items-center gap-3">
            <Segmented
              label={t('bigpicture.screensaver.settings.after')}
              value={String(wait)}
              options={SCREENSAVER_WAITS.map((m) => ({ value: String(m), label: t('bigpicture.screensaver.settings.minutes', { count: m }) }))}
              onChange={(v) => {
                setWait(Number(v))
                setScreensaverWait(Number(v))
              }}
            />
            <Button size="sm" onClick={() => setNow(true)}>
              {t('bigpicture.screensaver.settings.showNow')}
            </Button>
          </div>
        </>
      ) : null}
      {now ? <Saver games={games} variant={which} onWake={() => setNow(false)} /> : null}
    </Section>
  )
}

/**
 * Two Joy-Cons (suggestion #79): on either half, the offer to use them as one
 * controller; on the pair, the way back to two. Kept for that pair.
 */
function JoyConPair({ pair, onChoose }: { pair: PadPair; onChoose: (key: string, one: boolean) => void }) {
  if (pair.combined) {
    return (
      <div className="kryo-radius flex flex-wrap items-center gap-4 border border-border p-4">
        <Gamepad2 className="size-6 shrink-0 text-success" aria-hidden />
        <div className="min-w-0 grow">
          <p className="text-sm font-bold text-foreground">Two Joy-Cons, one controller</p>
          <p className="mt-0.5 text-xs text-muted-foreground">{pair.reach}</p>
        </div>
        <Button size="sm" onClick={() => onChoose(pair.key, false)}>
          Use as two controllers
        </Button>
      </div>
    )
  }
  if (!pair.canCombine) {
    return <p className="text-[11px] text-muted-foreground">{pair.reach}</p>
  }
  return (
    <div className={cn('kryo-radius flex flex-wrap items-center gap-4 border p-4', pair.keptApart ? 'border-border' : 'border-primary/50 bg-primary/5')}>
      <Gamepad2 className={cn('size-6 shrink-0', pair.keptApart ? 'text-muted-foreground' : 'text-primary')} aria-hidden />
      <div className="min-w-0 grow">
        <p className="text-sm font-bold text-foreground">{pair.keptApart ? 'Two Joy-Cons, kept as two controllers' : 'Use these two Joy-Cons as one controller?'}</p>
        <p className="mt-0.5 text-xs text-muted-foreground">
          {pair.keptApart ? 'One player each, held sideways. ' : 'The left and the right Joy-Con together, held like a full controller. '}
          {pair.reach}
        </p>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button variant={pair.keptApart ? undefined : 'primary'} size="sm" onClick={() => onChoose(pair.key, true)}>
          Use as one controller
        </Button>
        {pair.keptApart ? null : (
          <Button size="sm" variant="ghost" onClick={() => onChoose(pair.key, false)}>
            Keep as two
          </Button>
        )}
      </div>
    </div>
  )
}

/** Named around the pad, in the order they sit. */
const CALLOUTS: PadControl[] = [
  'lefttrigger', 'leftshoulder', 'leftstick', 'dpup', 'back', 'guide', 'start',
  'righttrigger', 'rightshoulder', 'y', 'x', 'b', 'a', 'rightstick', 'touchpad',
]

/**
 * The names beside the drawing: what is printed on each control, and, when a
 * remap gives it another job in games, that job after an arrow.
 */
function callouts(family: PadFamily, remap: PadPrefs['remap'], remaps: boolean): Callout[] {
  const own: Partial<Record<PadControl, string>> = { leftstick: 'Left stick', rightstick: 'Right stick', dpup: 'D-pad', guide: 'Home' }
  return CALLOUTS.filter((c) => c !== 'touchpad' || family === 'playstation').map((c) => {
    const job = remaps ? actsAs(remap, c) : c
    const label = own[c] ?? padLabel(family, c).short
    return job === c ? { control: c, label } : { control: c, label: `${label} > ${padLabel(family, job).short}`, changed: true }
  })
}

/** The navigation controls, with this pad's own names on them. */
function NavLegend({ family }: { family: PadFamily }) {
  const row = (controls: PadControl[], what: string) => (
    <li className="flex items-center gap-2">
      <span className="flex gap-1">
        {controls.map((c) => (
          <PadBadge key={c} family={family} control={c} label={padLabel(family, c).long} />
        ))}
      </span>
      <span className="text-xs text-muted-foreground">{what}</span>
    </li>
  )
  return (
    <div className="grid gap-2 pt-1">
      <Caption>In Kryoto</Caption>
      <ul className="grid gap-2 sm:grid-cols-2">
        {row(['dpup', 'dpdown'], 'Move (or the left stick)')}
        {row([confirmOf(family)], 'Select')}
        {row([backOf(family)], 'Back, or close a menu')}
        {row(['leftshoulder', 'rightshoulder'], 'Previous or next page')}
        {row(['rightstick'], 'Scroll (move the right stick)')}
      </ul>
      <p className="text-[11px] text-muted-foreground">
        On this page the controller is yours to try out; hold {padLabel(family, backOf(family)).short} to leave.
      </p>
    </div>
  )
}
