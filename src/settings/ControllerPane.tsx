import { useEffect, useMemo, useState } from 'react'
import { BatteryCharging, BatteryMedium, Gamepad2, RotateCcw, Vibrate } from '@/ui/pixel-icons'
import { Button, Caption, Check, Dropdown, Matrix, Section, Segmented } from '@/ui'
import { PadArtView, PadBadge, type Callout } from '@/controller/PadArtView'
import { PadSetup } from '@/controller/PadSetup'
import { errorText } from '@/lib/bridge'
import { openExternal } from '@/lib/window'
import { clearPadRequest, savePadConfig, usePadInput, usePadStore } from '@/hooks/usePads'
import { isWindowsHost } from '@/lib/library'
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
import { T, useT } from '@/i18n'
import type { Translator } from '@/i18n/core'


/**
 * Settings > Devices, Controller (kryo.to feature flag `controller`): the pads that are
 * plugged in or were before, drawn as they look and lit up as you press, what
 * each button is called on it, which job it does in games, and how the pad
 * moves around Kryoto. A pad Kryoto does not know (or reads wrong) is set up
 * here, one button at a time (PadSetup).
 */

/** Message keys. */
const MATCHED: Record<PadInfo['model']['matched'], string> = {
  ids: 'settings.controller.recognizedByItsUsbIds',
  name: 'settings.controller.recognizedByItsName',
  maker: 'settings.controller.recognizedByItsMaker',
  fallback: 'settings.controller.notRecognizedDrawnAsA',
}

export function ControllerPane() {
  const t = useT()
  const { pads, config, requested, startError } = usePadStore()
  const known = useMemo(() => {
    // Plugged in first, then the ones seen before.
    const list: { guid: string; pad: PadInfo | null; name: string }[] = pads.map((p) => ({ guid: p.guid, pad: p, name: p.name }))
    for (const [guid, prefs] of Object.entries(config?.pads ?? {})) {
      // Previous Windows versions saved this inactive WGI alias. Keep its
      // settings on disk, but do not offer a dead interface to configure.
      if (guid.slice(8, 24) === '3810000034140000' && guid.slice(28, 30) === '77') continue
      if (!list.some((k) => k.guid === guid)) list.push({ guid, pad: null, name: prefs.name || t('game.menu.controller') })
    }
    return list
  }, [pads, config, t])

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
    void savePadConfig(next).catch((e: unknown) => setFailed(t('game.controller.notSaved', { reason: errorText(e) })))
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
    void padApi.saveSetup(pad.guid, pad.name, null).then((c) => savePadConfig(c)).catch((e: unknown) => setFailed(t('game.controller.notSaved', { reason: errorText(e) })))
  }
  const setPair = (key: string, one: boolean) => {
    setFailed(null)
    setFollow(one ? 'pair' : 'half')
    void padApi.joycons(key, one).then((c) => savePadConfig(c)).catch((e: unknown) => {
      setFollow(null)
      setFailed(t('game.controller.notSaved', { reason: errorText(e) }))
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
            {t('settings.controller.couldNotStart', { reason: startError })}
          </p>
        ) : known.length ? (
          <div role="tablist" aria-label={t('settings.controller.controllers')} className="flex flex-wrap gap-2">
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
                <span data-tone={k.pad ? 'on' : 'off'} className={cn('k-lamp size-1.5 rounded-full', k.pad ? 'bg-success' : 'bg-muted-foreground/40')} aria-hidden />
                <span className="font-bold">{k.name}</span>
                {k.pad?.battery != null ? (
                  <span className="flex items-center gap-1 text-muted-foreground">
                    {k.pad.charging ? <BatteryCharging className="size-3.5" /> : <BatteryMedium className="size-3.5" />}
                    {k.pad.battery}%
                  </span>
                ) : null}
                {!k.pad ? <span className="text-muted-foreground">{t('settings.controller.notConnected')}</span> : null}
              </button>
            ))}
          </div>
        ) : (
          <p className="flex items-center gap-2 text-xs text-muted-foreground">
            <Gamepad2 className="size-4" aria-hidden />
            {t('settings.controller.plugIn')}
          </p>
        )}

        {unknown ? (
          <div className="kryo-radius flex flex-wrap items-center gap-4 border border-primary/50 bg-primary/5 p-4">
            <Matrix state="wait" className="size-5 text-primary" />
            <div className="min-w-0 grow">
              <p className="text-sm font-bold text-foreground">{t('settings.controller.unknown')}</p>
              <p className="mt-0.5 text-xs text-muted-foreground">
                {t('settings.controller.setUpOnce')}
              </p>
            </div>
            <Button variant="primary" size="sm" onClick={() => setSetup(true)}>
              {t('settings.controller.setUpController')}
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
            callouts={callouts(t, family, prefs.remap, !!current)}
            className={cn('max-w-[960px]', (!current?.pad || unknown) && 'opacity-60')}
          />
          <p className="min-h-4 text-center text-xs text-muted-foreground" aria-live="polite">
            {focus ? (
              <>
                {REMAPPABLE.includes(focus) && actsAs(prefs.remap, focus) !== focus ? (
                  <T
                    k="settings.controller.actsAsInGames"
                    vars={{ button: padLabel(family, focus).long, other: padLabel(family, actsAs(prefs.remap, focus)).long }}
                    tags={{ b: (c) => <b className="text-foreground">{c}</b> }}
                  />
                ) : (
                  <b className="text-foreground">{padLabel(family, focus).long}</b>
                )}
              </>
            ) : unknown ? (
              t('settings.controller.setUpFirst')
            ) : current?.pad ? (
              t('settings.controller.pressToFind', { name: current.pad.name, how: t(current.pad.custom ? 'settings.controller.setUpHere' : MATCHED[current.pad.model.matched]) })
            ) : current ? (
              t('settings.controller.keptFor')
            ) : (
              t('settings.controller.eachKind')
            )}
          </p>
          {pad && !unknown ? (
            <p className="flex flex-wrap items-center justify-center gap-x-3 gap-y-1 text-[11px] text-muted-foreground">
              <span>{t('settings.controller.buttonsNotRight')}</span>
              <button type="button" className="font-bold text-foreground underline-offset-2 hover:underline" onClick={() => setSetup(true)}>
                {t('settings.controller.setUpThisControllerAgain')}
              </button>
              {pad.custom ? (
                <button type="button" className="underline-offset-2 hover:text-foreground hover:underline" onClick={forgetSetup}>
                  {t('settings.controller.useTheStandardSetup')}
                </button>
              ) : null}
            </p>
          ) : null}
        </div>
      </div>
      {setup && pad ? <PadSetup pad={pad} family={family} onClose={() => setSetup(false)} /> : null}

      <Section title={t('game.controller.layout')} anchor="layout" hint={t('settings.controller.layoutHint')}>
        {current ? (
          <Segmented<PadFamily | 'auto'>
            label={t('game.controller.layout')}
            value={prefs.family ?? 'auto'}
            options={[
              { value: 'auto', label: t('settings.controller.auto', { name: FAMILY_NAMES[current.pad?.model.family ?? familyOf(null, prefs)] }) },
              ...PAD_FAMILIES.map((f) => ({ value: f, label: FAMILY_NAMES[f] })),
            ]}
            onChange={(v) => setPrefs({ family: v === 'auto' ? null : v })}
          />
        ) : (
          <Segmented<PadFamily> label={t('game.controller.layout')} value={preview} options={PAD_FAMILIES.map((f) => ({ value: f, label: FAMILY_NAMES[f] }))} onChange={setPreview} />
        )}
        {current?.pad ? (
          <div className="flex flex-wrap gap-2">
            <Button size="sm" disabled={!current.pad.rumble} onClick={() => current.pad && void padApi.rumble(current.pad.id).catch((e: unknown) => setFailed(t('settings.controller.noRumble', { reason: errorText(e) })))} title={current.pad.rumble ? undefined : t('settings.controller.thisControllerCannotRumble')}>
              <Vibrate className="size-3.5" />
              {t('settings.controller.testRumble')}
            </Button>
          </div>
        ) : null}
      </Section>

      <Section
        title={t('game.controller.buttons')}
        anchor="buttons"
        hint={
          windows
            ? t('settings.controller.buttonsWindows')
            : t('settings.controller.buttonsLinux')
        }
      >
        <div className="grid gap-x-6 gap-y-1 lg:grid-cols-2">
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
                <span className="min-w-0 grow text-xs leading-tight text-foreground">{padLabel(family, c).long}</span>
                {!current ? null : (
                  <Dropdown<PadControl>
                    size="sm"
                    className="w-44 shrink-0"
                    label={t('game.controller.actsAs', { button: padLabel(family, c).long })}
                    value={job}
                    emphasis={job !== c}
                    onChange={(v) => setPrefs({ remap: assign(prefs.remap, c, v) })}
                    options={REMAPPABLE.map((j) => ({
                      value: j,
                      label: j === c ? t('game.controller.ownButton', { button: padLabel(family, j).short }) : t('game.controller.asButton', { button: padLabel(family, j).short }),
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
              {t('game.controller.resetAllButtons')}
            </Button>
            {!windows && current.pad && !prefs.sdl ? (
              <span className="flex flex-wrap items-center gap-2 text-[11px] text-warning">
                {t('settings.controller.setUpForGames')}
                <Button size="sm" onClick={() => setSetup(true)}>
                  {t('settings.controller.setUpController')}
                </Button>
              </span>
            ) : null}
          </div>
        ) : null}
      </Section>

      {config ? (
        <Section
          title={t('settings.controller.inGames')}
          anchor="in-games"
          hint={
            windows
              ? t('settings.controller.inGamesWindows')
              : t('settings.controller.inGamesLinux')
          }
        >
          {windows ? (
            <>
              <Check checked={config.virtualPad} onChange={(v) => setFlag('virtualPad', v)} label={t('settings.controller.playAsAnXboxController')} />
              {config.virtualPad ? (
                driver ? (
                  <p className="flex items-center gap-2 text-xs text-muted-foreground">
                    <Matrix state="success" className="size-3.5 text-success" />
                    {t('settings.controller.driverInstalled')}
                  </p>
                ) : driver === false ? (
                  <div className="kryo-radius flex flex-wrap items-center gap-3 border border-border p-3">
                    <Matrix state="unavailable" className="size-3.5 text-warning" />
                    <p className="min-w-0 grow text-xs text-muted-foreground">
                      {t('settings.controller.driverHow')}
                    </p>
                    <Button size="sm" onClick={() => void openExternal(VIRTUAL_DRIVER_URL)}>
                      {t('settings.controller.getTheDriver')}
                    </Button>
                    <Button size="sm" variant="ghost" onClick={checkDriver}>
                      {t('settings.runtimes.checkAgain')}
                    </Button>
                  </div>
                ) : null
              ) : null}
              {pad?.xinput ? (
                <p className="text-[11px] text-muted-foreground">{t('settings.controller.isXbox')}</p>
              ) : null}
            </>
          ) : (
            <Check checked={config.games} onChange={(v) => setFlag('games', v)} label={t('settings.controller.giveGamesMySetupAnd')} />
          )}
        </Section>
      ) : null}

      {config ? (
        <Section title={t('settings.controller.usingAController')} anchor="using-a-controller">
          <Check checked={config.navigate} onChange={(v) => setFlag('navigate', v)} label={t('settings.controller.moveAroundKryotoWithA')} />
          {config.navigate ? (
            <Check checked={config.haptics} onChange={(v) => setFlag('haptics', v)} label={t('settings.controller.feelIt')} />
          ) : null}
          <Check checked={config.notify} onChange={(v) => setFlag('notify', v)} label={t('settings.controller.showANotificationWhenA')} />
          {config.navigate ? <NavLegend family={family} /> : null}
        </Section>
      ) : null}
    </>
  )
}


/**
 * Two Joy-Cons (suggestion #79): on either half, the offer to use them as one
 * controller; on the pair, the way back to two. Kept for that pair.
 */
function JoyConPair({ pair, onChoose }: { pair: PadPair; onChoose: (key: string, one: boolean) => void }) {
  const t = useT()
  if (pair.combined) {
    return (
      <div className="kryo-radius flex flex-wrap items-center gap-4 border border-border p-4">
        <Gamepad2 className="size-6 shrink-0 text-success" aria-hidden />
        <div className="min-w-0 grow">
          <p className="text-sm font-bold text-foreground">{t('settings.controller.twoJoyConsOneController')}</p>
          <p className="mt-0.5 text-xs text-muted-foreground">{pair.reach}</p>
        </div>
        <Button size="sm" onClick={() => onChoose(pair.key, false)}>
          {t('settings.controller.useAsTwoControllers')}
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
        <p className="text-sm font-bold text-foreground">{pair.keptApart ? t('settings.controller.twoJoyConsKeptAs') : t('settings.controller.useTheseTwoJoyCons')}</p>
        <p className="mt-0.5 text-xs text-muted-foreground">
          {pair.keptApart ? `${t('settings.controller.eachSideways')} ` : `${t('settings.controller.together')} `}
          {pair.reach}
        </p>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button variant={pair.keptApart ? undefined : 'primary'} size="sm" onClick={() => onChoose(pair.key, true)}>
          {t('settings.controller.useAsOneController')}
        </Button>
        {pair.keptApart ? null : (
          <Button size="sm" variant="ghost" onClick={() => onChoose(pair.key, false)}>
            {t('settings.controller.keepAsTwo')}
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
function callouts(t: Translator['t'], family: PadFamily, remap: PadPrefs['remap'], remaps: boolean): Callout[] {
  const own: Partial<Record<PadControl, string>> = { leftstick: 'game.controller.leftStick', rightstick: 'game.controller.rightStick', dpup: 'settings.controller.dPad', guide: 'Home' }
  return CALLOUTS.filter((c) => c !== 'touchpad' || family === 'playstation').map((c) => {
    const job = remaps ? actsAs(remap, c) : c
    const label = own[c] ? (c === 'guide' ? own[c] : t(own[c])) : padLabel(family, c).short
    return job === c ? { control: c, label } : { control: c, label: `${label} > ${padLabel(family, job).short}`, changed: true }
  })
}

/** The navigation controls, with this pad's own names on them. */
function NavLegend({ family }: { family: PadFamily }) {
  const t = useT()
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
      <Caption>{t('settings.controller.inKryoto')}</Caption>
      <ul className="grid gap-2 sm:grid-cols-2">
        {row(['dpup', 'dpdown'], t('settings.controller.moveOrTheLeftStick'))}
        {row([confirmOf(family)], t('bigpicture.hints.select'))}
        {row([backOf(family)], t('settings.controller.backOrCloseAMenu'))}
        {row(['leftshoulder', 'rightshoulder'], t('settings.controller.previousOrNextPage'))}
        {row(['rightstick'], t('settings.controller.scrollMoveTheRightStick'))}
      </ul>
      <p className="text-[11px] text-muted-foreground">
        {t('settings.controller.tryOut', { button: padLabel(family, backOf(family)).short })}
      </p>
    </div>
  )
}
