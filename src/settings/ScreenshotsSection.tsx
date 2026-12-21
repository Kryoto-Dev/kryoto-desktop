import { useState } from 'react'
import { Camera, FolderOpen } from '@/ui/pixel-icons'
import { Button, Section, Segmented } from '@/ui'
import { errorText } from '@/lib/bridge'
import { isWindowsHost, library } from '@/lib/library'
import { pickPath } from '@/lib/pick'
import { settingsApi, type Settings } from '@/lib/settings'
import { DEFAULT_SHOT_SETTINGS, keyLabel, screenshots, type ShotSettings } from '@/lib/screenshots'
import { useKeyListen } from '@/settings/useKeyListen'
import { cn } from '@/lib/utils'
import { useT } from '@/i18n'
import { QUIET_KEY } from '@/lib/overlay-notices'

/**
 * Settings > Running games > Screenshots (src-tauri screenshots/): the key, the
 * format and the folder. The key works only while a game Kryoto started is in
 * front; anywhere else it does what it always does. Linux: not yet.
 */
export function ScreenshotsSection({ s, patch, onSaved }: { s: Settings; patch: (p: Partial<Settings>) => void; onSaved: (saved: Settings) => void }) {
  const shots: ShotSettings = { ...DEFAULT_SHOT_SETTINGS, ...s.screenshots }
  const set = (p: Partial<ShotSettings>) => patch({ screenshots: { ...shots, ...p } })
  const sep = isWindowsHost() ? '\\' : '/'
  const folder = shots.dir || `${s.libraryDir.replace(/[\\/]+$/, '')}${sep}Screenshots`
  const t = useT()
  const [listening, setListening] = useState(false)
  const [keyError, setKeyError] = useState<string | null>(null)
  const [keyNote, setKeyNote] = useState<string | null>(null)
  // Ctrl, Alt or Shift held while listening, shown on the button (`Ctrl+Alt+`).
  const [held, setHeld] = useState('')
  const [moving, setMoving] = useState(false)
  const [note, setNote] = useState<string | null>(null)

  // Listening for the new key: the next key pressed anywhere in the window (useKeyListen).
  useKeyListen(listening, {
    onKey: (key) => {
      // Do not disturb's key already (OverlayNoticesSection refuses this one the same way).
      if (s.companion && s.overlayNotices?.on && key === (s.overlayNotices.quietKey || QUIET_KEY)) {
        setKeyError(t('settings.overlayNotices.quietKeyTaken', { key: keyLabel(key) }))
        return
      }
      setListening(false)
      setKeyError(null)
      setKeyNote(`Saved: ${keyLabel(key)}. It takes a screenshot while a game you started from Kryoto is in front.`)
      set({ key })
    },
    onError: (why) => setKeyError(why || null),
    onHeld: setHeld,
    onStop: () => setListening(false),
  })

  const choose = async () => {
    setNote(null)
    let dir: string | null
    try {
      dir = await pickPath({ directory: true, title: 'Keep screenshots in', defaultPath: folder })
    } catch (e) {
      setNote(`The folder picker did not open: ${errorText(e)}`)
      return
    }
    if (typeof dir !== 'string' || !dir) return
    setMoving(true)
    try {
      const moved = await screenshots.setDir(dir)
      onSaved(await settingsApi.get())
      setNote(moved ? `${moved} screenshot${moved === 1 ? '' : 's'} moved there.` : 'New screenshots go there.')
    } catch (e) {
      setNote(errorText(e))
    } finally {
      setMoving(false)
    }
  }

  if (!isWindowsHost()) {
    return (
      <Section title="Screenshots" anchor="screenshots" hint="Taking screenshots with a key is not on Linux yet. Pictures you put in a game's screenshots folder show on its page and under Library, Screenshots.">
        <FolderRow folder={folder} />
      </Section>
    )
  }
  return (
    <Section
      title="Screenshots"
      anchor="screenshots"
      hint="While a game you started from Kryoto is in front, this key saves a picture of it in a folder for that game, on this PC only. Anywhere else the key does what it always does. A game in exclusive full screen cannot be pictured: switch it to borderless."
    >
      <div className="grid gap-1.5">
        <span className="flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            variant={listening ? 'primary' : 'outline'}
            aria-live="polite"
            onClick={() => {
              setKeyError(null)
              setKeyNote(null)
              setHeld('')
              setListening((l) => !l)
            }}
          >
            <Camera className="size-3" />
            {listening ? (held ? `${held}… now the key` : 'Press a key or a combination, Esc to keep it') : `Key: ${keyLabel(shots.key)}`}
          </Button>
          {shots.key !== DEFAULT_SHOT_SETTINGS.key && !listening ? (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                setKeyError(null)
                setKeyNote('Saved: F12.')
                set({ key: DEFAULT_SHOT_SETTINGS.key })
              }}
            >
              Back to F12
            </Button>
          ) : null}
        </span>
        {keyError ? (
          <p role="alert" className="text-[11px] text-destructive">
            {keyError}
          </p>
        ) : keyNote ? (
          <p className="text-[11px] text-muted-foreground">{keyNote}</p>
        ) : listening ? (
          <p className="text-[11px] text-muted-foreground">F-keys, Print Screen, Insert, Home and the like work alone. Letters, digits, the number pad, arrows and Space need Ctrl or Alt.</p>
        ) : null}
      </div>
      <Segmented
        label="Save as"
        value={shots.format}
        options={[
          { value: 'png', label: 'PNG' },
          { value: 'jpeg', label: 'JPEG' },
        ]}
        onChange={(format) => set({ format })}
      />
      <p className="text-[11px] text-muted-foreground">PNG keeps every pixel; JPEG files are several times smaller.</p>
      <div className="grid gap-1.5">
        <FolderRow folder={folder}>
          <Button size="sm" variant="outline" busy={moving} onClick={() => void choose()}>
            <FolderOpen className="size-3" />
            Change folder
          </Button>
        </FolderRow>
        {note ? <p className={cn('text-[11px]', /moved there|go there/.test(note) ? 'text-muted-foreground' : 'text-destructive')}>{note}</p> : null}
        <p className="text-[11px] text-muted-foreground">Changing it moves the screenshots you have. Uninstalling a game keeps its screenshots unless you tick "Also delete its screenshots".</p>
      </div>
    </Section>
  )
}

function FolderRow({ folder, children }: { folder: string; children?: React.ReactNode }) {
  return (
    <span className="flex flex-wrap items-center gap-2">
      {children}
      <span className="kryo-ascii-art min-w-0 select-text truncate text-[11px] text-foreground" title={folder}>
        {folder}
      </span>
      <Button size="sm" variant="ghost" onClick={() => void library.openFolder(folder, true)}>
        Open
      </Button>
    </span>
  )
}
