import { useEffect, useState } from 'react'
import { Camera, FolderOpen } from '@/ui/pixel-icons'
import { Button, Section, Segmented } from '@/ui'
import { useT } from '@/i18n'
import { errorText } from '@/lib/bridge'
import { isWindowsHost, library } from '@/lib/library'
import { pickPath } from '@/lib/pick'
import { settingsApi, type Settings } from '@/lib/settings'
import { DEFAULT_SHOT_SETTINGS, keyFromEvent, keyLabel, screenshots, type ShotSettings } from '@/lib/screenshots'
import { cn } from '@/lib/utils'

/**
 * Settings > Running games > Screenshots (src-tauri screenshots/): the key, the
 * format and the folder. The key works only while a game Kryoto started is in
 * front; anywhere else it does what it always does. Linux: not yet.
 */
export function ScreenshotsSection({ s, patch, onSaved }: { s: Settings; patch: (p: Partial<Settings>) => void; onSaved: (saved: Settings) => void }) {
  const t = useT()
  const shots: ShotSettings = { ...DEFAULT_SHOT_SETTINGS, ...s.screenshots }
  const set = (p: Partial<ShotSettings>) => patch({ screenshots: { ...shots, ...p } })
  const sep = isWindowsHost() ? '\\' : '/'
  const folder = shots.dir || `${s.libraryDir.replace(/[\\/]+$/, '')}${sep}Screenshots`
  const [listening, setListening] = useState(false)
  const [keyError, setKeyError] = useState<string | null>(null)
  const [moving, setMoving] = useState(false)
  const [note, setNote] = useState<{ text: string; ok?: boolean } | null>(null)

  // Listening for the new key: the next key pressed anywhere in the window.
  useEffect(() => {
    if (!listening) return
    const press = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()
      if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey) {
        setListening(false)
        return
      }
      const got = keyFromEvent(e)
      if (!got) return
      setListening(false)
      if ('error' in got) {
        setKeyError(got.error)
        return
      }
      setKeyError(null)
      set({ key: got.key })
    }
    window.addEventListener('keydown', press, true)
    return () => window.removeEventListener('keydown', press, true)
    // `set` changes with every render; the listener reads the latest through `shots`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [listening, shots.key, shots.format, shots.dir])

  const choose = async () => {
    setNote(null)
    let dir: string | null
    try {
      dir = await pickPath({ directory: true, title: t('desktopSettings.screenshots.pickTitle'), defaultPath: folder })
    } catch (e) {
      setNote({ text: t('desktopSettings.screenshots.pickerFailed', { error: errorText(e) }) })
      return
    }
    if (typeof dir !== 'string' || !dir) return
    setMoving(true)
    try {
      const moved = await screenshots.setDir(dir)
      onSaved(await settingsApi.get())
      setNote({
        text: moved ? t('desktopSettings.screenshots.moved', { count: moved }) : t('desktopSettings.screenshots.newGoThere'),
        ok: true,
      })
    } catch (e) {
      setNote({ text: errorText(e) })
    } finally {
      setMoving(false)
    }
  }

  if (!isWindowsHost()) {
    return (
      <Section title={t('desktopSettings.screenshots.title')} anchor="screenshots" hint={t('desktopSettings.screenshots.linuxHint')}>
        <FolderRow folder={folder} />
      </Section>
    )
  }
  return (
    <Section
      title={t('desktopSettings.screenshots.title')}
      anchor="screenshots"
      hint={t('desktopSettings.screenshots.hint')}
    >
      <div className="grid gap-1.5">
        <span className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant={listening ? 'primary' : 'outline'} aria-live="polite" onClick={() => { setKeyError(null); setListening((l) => !l) }}>
            <Camera className="size-3" />
            {listening ? t('desktopSettings.screenshots.pressKey') : t('desktopSettings.screenshots.keyLabel', { key: keyLabel(shots.key) })}
          </Button>
          {shots.key !== DEFAULT_SHOT_SETTINGS.key && !listening ? (
            <Button size="sm" variant="ghost" onClick={() => set({ key: DEFAULT_SHOT_SETTINGS.key })}>
              {t('desktopSettings.screenshots.backToF12')}
            </Button>
          ) : null}
        </span>
        {keyError ? <p className="text-[11px] text-destructive">{keyError}</p> : null}
      </div>
      <Segmented
        label={t('desktopSettings.screenshots.saveAs')}
        value={shots.format}
        options={[
          { value: 'png', label: 'PNG' },
          { value: 'jpeg', label: 'JPEG' },
        ]}
        onChange={(format) => set({ format })}
      />
      <p className="text-[11px] text-muted-foreground">{t('desktopSettings.screenshots.formatHint')}</p>
      <div className="grid gap-1.5">
        <FolderRow folder={folder}>
          <Button size="sm" variant="outline" busy={moving} onClick={() => void choose()}>
            <FolderOpen className="size-3" />
            {t('desktopSettings.screenshots.changeFolder')}
          </Button>
        </FolderRow>
        {note ? <p className={cn('text-[11px]', note.ok ? 'text-muted-foreground' : 'text-destructive')}>{note.text}</p> : null}
        <p className="text-[11px] text-muted-foreground">{t('desktopSettings.screenshots.folderHint')}</p>
      </div>
    </Section>
  )
}

function FolderRow({ folder, children }: { folder: string; children?: React.ReactNode }) {
  const t = useT()
  return (
    <span className="flex flex-wrap items-center gap-2">
      {children}
      <span className="kryo-ascii-art min-w-0 select-text truncate text-[11px] text-foreground" title={folder}>
        {folder}
      </span>
      <Button size="sm" variant="ghost" onClick={() => void library.openFolder(folder, true)}>
        {t('desktopSettings.screenshots.open')}
      </Button>
    </span>
  )
}
