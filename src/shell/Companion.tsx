import { useEffect } from 'react'
import { ArrowLeft } from '@/ui/pixel-icons'
import { Button } from '@/ui'
import { call } from '@/lib/bridge'
import { useSettings } from '@/lib/settings'
import { markSeen } from '@/ui/FeatureNotice'

/** The words of the companion panel's notice, the same in Settings (owner, 2026-12-04). */
export const COMPANION_WHERE =
  'The companion panel works over games in borderless or windowed mode. It cannot appear over a game in exclusive fullscreen: switch the game to Borderless (or Windowed) in its own display settings. Ctrl+Shift+Tab shows and hides it.'

const SEEN = 'companion-panel'

/** Back to the game: the window goes back to how it was (companion.rs). */
export const companionBack = () => void call('companion_back').catch(() => {})

/**
 * The top of the main window while it is the companion panel (Suggestion
 * #134): what it is, the way back, and once, where it works. Esc goes back
 * too, unless something open on the page takes Esc first.
 */
export function CompanionBar() {
  const settings = useSettings()
  const fresh = !!settings && !settings.seenNotices.includes(SEEN)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector('[role="dialog"], [role="menu"]')) return
      companionBack()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  return (
    <div className="grid shrink-0 gap-2 border-b border-border bg-card px-3 py-2">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">Kryoto · Ctrl+Shift+Tab</span>
        <Button size="sm" variant="ghost" onClick={companionBack}>
          <ArrowLeft className="size-3" aria-hidden />
          Back to the game
        </Button>
      </div>
      {fresh ? (
        <div role="note" className="grid gap-2 border border-border p-2 text-[11px] leading-relaxed text-muted-foreground">
          <p>{COMPANION_WHERE}</p>
          <Button size="sm" className="w-fit" onClick={() => markSeen(SEEN)}>
            Got it
          </Button>
        </div>
      ) : null}
    </div>
  )
}
