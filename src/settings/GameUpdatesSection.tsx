import { useState } from 'react'
import { Button, Check, Section } from '@/ui'
import { useT } from '@/i18n'
import { errorText } from '@/lib/bridge'
import { pickPath } from '@/lib/pick'
import type { Settings } from '@/lib/settings'

/**
 * Settings > Downloads: game updates. Automatic updates are opt-in, with the
 * reason they are not on by default said out loud, and the backup folder that
 * makes an update undoable (src-tauri game_update.rs).
 */
export function GameUpdatesSection({
  settings: s,
  set,
}: {
  settings: Settings
  set: <K extends keyof Settings>(k: K, v: Settings[K]) => void
}) {
  const t = useT()
  const [error, setError] = useState<string | null>(null)

  async function choose() {
    setError(null)
    try {
      const dir = await pickPath({ title: t('desktopSettings.gameUpdates.pickTitle'), directory: true, defaultPath: s.updateBackupDir || undefined })
      if (typeof dir === 'string' && dir) set('updateBackupDir', dir)
    } catch (e) {
      setError(errorText(e))
    }
  }

  return (
    <Section
      title={t('desktopSettings.gameUpdates.title')}
      anchor="game-updates"
      hint={t('desktopSettings.gameUpdates.hint')}
    >
      <Check checked={s.autoUpdateGames} onChange={(v) => set('autoUpdateGames', v)} label={t('desktopSettings.gameUpdates.autoUpdate')} />
      <div className="grid gap-1.5">
        <p className="text-xs leading-relaxed text-muted-foreground">
          {t('desktopSettings.gameUpdates.backupBody')}
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="outline" onClick={() => choose()}>
            {s.updateBackupDir ? t('desktopSettings.gameUpdates.changeFolder') : t('desktopSettings.gameUpdates.chooseFolder')}
          </Button>
          {s.updateBackupDir ? (
            <>
              <span className="kryo-ascii-art min-w-0 select-text truncate text-[11px] text-foreground">{s.updateBackupDir}</span>
              <Button size="sm" variant="ghost" onClick={() => set('updateBackupDir', '')}>
                {t('desktopSettings.gameUpdates.noBackups')}
              </Button>
            </>
          ) : (
            <span className="text-[11px] text-muted-foreground">{t('desktopSettings.gameUpdates.noBackupsHint')}</span>
          )}
        </div>
        {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
      </div>
    </Section>
  )
}
