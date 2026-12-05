import { useEffect, useState } from 'react'
import { ChevronDown, FolderOpen, Play, RotateCcw, Upload } from '@/ui/pixel-icons'
import { Button, Check, Section } from '@/ui'
import { useT } from '@/i18n'
import {
  BIG_PICTURE_SOUNDS,
  bigPictureSoundsOn,
  clearCustomSound,
  customSounds,
  onCustomSounds,
  play,
  setBigPictureSoundsOn,
  setCustomSound,
  setSoundsOn,
  setSoundVolume,
  SOUNDS,
  soundsOn,
  soundVolume,
  type SoundName,
} from '@/lib/sound'
import { call, errorText } from '@/lib/bridge'
import { library } from '@/lib/library'
import { pickPath } from '@/lib/pick'

const AUDIO = ['wav', 'mp3', 'ogg', 'flac', 'm4a']

const SOUND_KEY: Record<SoundName, string> = {
  ready: 'desktopSettings.sounds.item.ready',
  downloadStart: 'desktopSettings.sounds.item.downloadStart',
  downloadFailed: 'desktopSettings.sounds.item.downloadFailed',
  achievement: 'desktopSettings.sounds.item.achievement',
  screenshot: 'desktopSettings.sounds.item.screenshot',
  notify: 'desktopSettings.sounds.item.notify',
  message: 'desktopSettings.sounds.item.message',
  error: 'desktopSettings.sounds.item.error',
  ring: 'desktopSettings.sounds.item.ring',
  calling: 'desktopSettings.sounds.item.calling',
  callJoin: 'desktopSettings.sounds.item.callJoin',
  callEnd: 'desktopSettings.sounds.item.callEnd',
  bpIntro: 'desktopSettings.sounds.item.bpIntro',
  bpMove: 'desktopSettings.sounds.item.bpMove',
  bpSelect: 'desktopSettings.sounds.item.bpSelect',
  bpBack: 'desktopSettings.sounds.item.bpBack',
  bpTab: 'desktopSettings.sounds.item.bpTab',
  bpLaunch: 'desktopSettings.sounds.item.bpLaunch',
  bpExit: 'desktopSettings.sounds.item.bpExit',
}

/**
 * Settings > Display & sound, Sounds: the two switches (everyday sounds, off by default; Big
 * Picture's, on), one volume for all of them, and every sound with a play
 * button, so a choice is made knowing what it sounds like. Any of them can be
 * a file of the player's own, kept in a folder of its own (custom_sounds.rs).
 */
export function SoundsPane() {
  const t = useT()
  const [on, setOn] = useState(soundsOn)
  const [bp, setBp] = useState(bigPictureSoundsOn)
  const [volume, setVolume] = useState(soundVolume)
  const [note, setNote] = useState<string | null>(null)
  const everyday = (Object.keys(SOUNDS) as SoundName[]).filter((n) => !BIG_PICTURE_SOUNDS.includes(n))

  return (
    <>
      <Section title={t('desktopSettings.sounds.title')} anchor="sounds" hint={t('desktopSettings.sounds.hint')}>
        <Check
          checked={on}
          onChange={(v) => {
            setOn(v)
            setSoundsOn(v)
            if (v) play('ready', { force: true })
          }}
          label={t('desktopSettings.sounds.everyday')}
        />
        <Check
          checked={bp}
          onChange={(v) => {
            setBp(v)
            setBigPictureSoundsOn(v)
            if (v) play('bpSelect', { force: true })
          }}
          label={t('desktopSettings.sounds.bigPictureCheck')}
        />
      </Section>
      <Section title={t('desktopSettings.sounds.volumeTitle')} anchor="volume">
        <label className="flex items-center gap-4 text-xs text-muted-foreground">
          <input
            type="range"
            min={0}
            max={100}
            step={5}
            value={Math.round(volume * 100)}
            aria-label={t('desktopSettings.sounds.volumeAria')}
            onChange={(e) => {
              const v = Number(e.target.value) / 100
              setVolume(v)
              setSoundVolume(v)
            }}
            // Hear the new level once the slider is let go.
            onPointerUp={() => play('notify', { force: true })}
            onKeyUp={() => play('notify', { force: true })}
            className="kryo-range w-64 accent-primary"
          />
          <span className="w-10 tabular-nums text-foreground">{Math.round(volume * 100)}%</span>
        </label>
      </Section>
      <details className="group grid">
        <summary className="flex w-fit cursor-pointer list-none items-center gap-1.5 text-[10px] uppercase tracking-wider text-muted-foreground transition-colors hover:text-foreground">
          <ChevronDown className="size-3 transition-transform group-open:rotate-180" aria-hidden />
          {t('desktopSettings.sounds.hearOrChange')}
        </summary>
        <div className="grid gap-7 pt-5">
      <Section title={t('desktopSettings.sounds.hearThemTitle')} anchor="hear-them" hint={t('desktopSettings.sounds.hearThemHint')}>
        <SoundList names={everyday} onNote={setNote} />
      </Section>
      <Section title={t('desktopSettings.sounds.bigPictureTitle')} anchor="big-picture">
        <SoundList names={[...BIG_PICTURE_SOUNDS]} onNote={setNote} />
      </Section>
      <Section title={t('desktopSettings.sounds.ownTitle')} anchor="your-own-sounds" hint={t('desktopSettings.sounds.ownHint')}>
        <Button
          size="sm"
          className="w-fit"
          onClick={() =>
            void call<string>('sound_custom_folder')
              .then((dir) => library.openFolder(dir, true))
              .catch((e: unknown) => setNote(errorText(e)))
          }
        >
          <FolderOpen className="size-3" />
          {t('desktopSettings.sounds.openFolder')}
        </Button>
        {note ? <span className="text-[11px] text-destructive">{note}</span> : null}
      </Section>
        </div>
      </details>
    </>
  )
}

function useCustomSounds() {
  const [list, setList] = useState(customSounds)
  useEffect(() => onCustomSounds(() => setList(customSounds())), [])
  return list
}

function SoundList({ names, onNote }: { names: SoundName[]; onNote: (note: string | null) => void }) {
  const t = useT()
  const own = useCustomSounds()
  const choose = (name: SoundName) => {
    onNote(null)
    void pickPath({ title: t('desktopSettings.sounds.pickTitle', { sound: t(SOUND_KEY[name]) }), extensions: AUDIO, filterName: t('desktopSettings.sounds.filterName') })
      .then((path) => (path ? setCustomSound(name, path).then(() => play(name, { force: true })) : undefined))
      .catch((e: unknown) => onNote(errorText(e)))
  }
  return (
    <ul className="grid gap-1">
      {names.map((n) => {
        const mine = own.find((c) => c.name === n)
        return (
          <li key={n} className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => play(n, { force: true })}
              className="kryo-pill flex h-9 min-w-0 flex-1 items-center gap-3 px-3 text-left text-xs text-foreground hover:bg-secondary focus-visible:outline focus-visible:outline-2 focus-visible:outline-ring"
            >
              <Play className="size-3.5 shrink-0 text-muted-foreground" />
              <span className="truncate">{t(SOUND_KEY[n])}</span>
              {mine ? <span className="ml-auto truncate text-[10px] uppercase tracking-wider text-primary">{mine.file}</span> : null}
            </button>
            {mine ? (
              <Button size="sm" variant="ghost" onClick={() => clearCustomSound(n).catch((e: unknown) => onNote(errorText(e)))}>
                <RotateCcw className="size-3" />
                {t('desktopSettings.sounds.reset')}
              </Button>
            ) : (
              <Button size="sm" variant="ghost" onClick={() => choose(n)}>
                <Upload className="size-3" />
                {t('desktopSettings.sounds.useMyOwn')}
              </Button>
            )}
          </li>
        )
      })}
    </ul>
  )
}
