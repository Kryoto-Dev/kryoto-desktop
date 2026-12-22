import { useState } from 'react'
import { useT } from '@/i18n'
import { Button, Section, Segmented } from '@/ui'
import { errorText } from '@/lib/bridge'
import { pickPath } from '@/lib/pick'
import type { Settings } from '@/lib/settings'

/**
 * Settings > Downloads: Updates. What a new game starts with (Automatic or Ask
 * me; each game has its own in Properties), and the backup folder that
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
      const dir = await pickPath({ title: 'Back up game updates to', directory: true, defaultPath: s.updateBackupDir || undefined })
      if (typeof dir === 'string' && dir) set('updateBackupDir', dir)
    } catch (e) {
      setError(errorText(e))
    }
  }

  return (
    <Section
      title={t('updates.setting')}
      hint={t('updates.settingsHint')}
    >
      <Segmented
        label={t('updates.setting')}
        value={s.autoUpdateGames ? 'auto' : 'ask'}
        options={[{ value: 'auto', label: t('updates.automatic') }, { value: 'ask', label: t('updates.ask') }]}
        onChange={(v) => set('autoUpdateGames', v === 'auto')}
      />
      <div className="grid gap-1.5">
        <p className="text-xs leading-relaxed text-muted-foreground">
          Before an update replaces any file, Kryoto can copy the old ones to a folder of your choice. If the update fails or is
          interrupted, they are put back; after it, the game page offers Undo update. Saves and settings the update does not ship
          are never touched.
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="outline" onClick={() => choose()}>
            {s.updateBackupDir ? 'Change folder' : 'Choose a backup folder'}
          </Button>
          {s.updateBackupDir ? (
            <>
              <span className="kryo-ascii-art min-w-0 select-text truncate text-[11px] text-foreground">{s.updateBackupDir}</span>
              <Button size="sm" variant="ghost" onClick={() => set('updateBackupDir', '')}>
                No backups
              </Button>
            </>
          ) : (
            <span className="text-[11px] text-muted-foreground">No backups: an update cannot be undone.</span>
          )}
        </div>
        {error ? <p className="text-[11px] text-destructive">{error}</p> : null}
      </div>
    </Section>
  )
}
