import { useState } from 'react'
import { SwitchList, SwitchRow } from '@/ui/Choice'
import { useT } from '@/i18n'
import { errorText } from '@/lib/bridge'
import { notes } from '@/lib/notes'
import { syncsAll, withSyncAll } from '@/lib/notes-sync'
import type { Settings } from '@/lib/settings'

/**
 * Settings > Cloud > Notes: every new note kept on the account too (src-tauri
 * notes.rs, lib/notes-sync.ts). Off by default, and each note is asked about
 * when it is kept; on here, every note on this PC goes as well. Off again,
 * the ones already on the account stay there.
 */
export function NotesSyncSection({ who, s, patch }: { /** The signed-in account's id. */ who: string; s: Settings; patch: (p: Partial<Settings>) => void }) {
  const t = useT()
  const [error, setError] = useState<string | null>(null)
  return (
    <div className="grid gap-2">
      <SwitchList label={t('game.notes.title')} anchor="notes-sync">
        <SwitchRow
          checked={syncsAll(s, who)}
          onChange={(on) => {
            setError(null)
            if (!on) {
              patch({ notesSync: withSyncAll(s, who, false) })
              return
            }
            // On only once the notes here are on their way: a switch that says
            // "every note" while none went would be a promise not kept.
            void notes
              .share(null, null)
              .then(() => patch({ notesSync: withSyncAll(s, who, true) }))
              .catch((e: unknown) => setError(errorText(e)))
          }}
          label={t('settings.notesSync.on')}
          hint={t('settings.notesSync.hint')}
        />
      </SwitchList>
      {error ? (
        <p role="alert" className="text-[11px] text-destructive">
          {error}
        </p>
      ) : null}
    </div>
  )
}
