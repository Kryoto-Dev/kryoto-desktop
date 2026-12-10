import { useEffect, useRef, useState } from 'react'
import { downloadDir } from '@tauri-apps/api/path'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { FileArchive } from '@/ui/pixel-icons'
import { isTauri } from '@/lib/bridge'
import { pickPath } from '@/lib/pick'
import { ARCHIVE_EXTENSIONS, pickDropped } from '@/lib/from-file'
import { useT } from '@/i18n'
import type { Translator } from '@/i18n/core'

/**
 * The system's file picker for a game's archive, opened on the Downloads
 * folder, where a browser puts it. Rejects when it cannot open (KB-0042):
 * callers say so.
 */
export async function pickArchive(t?: Translator['t']): Promise<string | null> {
  const defaultPath = isTauri() ? await downloadDir().catch(() => undefined) : undefined
  return pickPath({
    title: t ? t('downloads.file.pickTitle') : "Pick the game's .7z file",
    extensions: ARCHIVE_EXTENSIONS,
    filterName: t ? t('downloads.file.filterName') : 'Game archive (.7z)',
    defaultPath,
  })
}

/**
 * Drop an archive on the Library or Downloads: the same Install from a file.
 * Tauri hands the window's file drops over as paths (`onDragDropEvent`, on
 * Windows, macOS and Linux alike); the page itself never sees the file. While
 * a file is dragged over, the area says what a drop does.
 */
export function ArchiveDrop({ enabled, onFile }: { enabled: boolean; onFile: (path: string) => void }) {
  const t = useT()
  const [over, setOver] = useState(false)
  const latest = useRef({ enabled, onFile })
  latest.current = { enabled, onFile }
  useEffect(() => {
    if (!isTauri()) return
    let stop: (() => void) | undefined
    let cancelled = false
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        const p = event.payload
        if (!latest.current.enabled) {
          setOver(false)
          return
        }
        if (p.type === 'enter' || p.type === 'over') setOver(true)
        else if (p.type === 'leave') setOver(false)
        else if (p.type === 'drop') {
          setOver(false)
          const file = pickDropped(p.paths)
          if (file) latest.current.onFile(file)
        }
      })
      .then((fn) => {
        if (cancelled) fn()
        else stop = fn
      })
      .catch(() => {})
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
  if (!over || !enabled) return null
  return (
    <div role="status" className="kryo-radius pointer-events-none absolute inset-3 z-40 grid place-items-center border-2 border-dashed border-foreground/60 bg-background/85">
      <div className="grid justify-items-center gap-2 px-6 text-center">
        <FileArchive className="size-8 text-foreground" />
        <b className="text-sm text-foreground">{t('downloads.file.dropTitle')}</b>
        <span className="text-xs text-muted-foreground">{t('downloads.file.dropBody')}</span>
      </div>
    </div>
  )
}
