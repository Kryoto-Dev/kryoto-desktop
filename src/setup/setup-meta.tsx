import { lazy, Suspense, useEffect, useState } from 'react'
import { isWindowsHost } from '@/lib/library'
import { useSettings } from '@/lib/settings'
import { setupId, WHATS_NEW_FOR } from '@/lib/whats-new'
import type { WhatsNewPlace } from '@/ui/FeatureNotice'

export type SetupStep = 'welcome' | 'news' | 'folder' | 'unpack' | 'defender' | 'proton' | 'extras' | 'games' | 'done'

export const SETUP_ID = setupId(WHATS_NEW_FOR)
export const PLATFORM_STEP: SetupStep = isWindowsHost() ? 'defender' : 'proton'
export const SETUP_AGAIN: readonly SetupStep[] = ['folder', PLATFORM_STEP, 'extras', 'games']
export const SETUP_NEWS: readonly SetupStep[] = ['news']
export const BRIDGE_AFTER_SETUP = 'kryoto.bridgeAfterSetup'

const LazySetupPrompt = lazy(() => import('@/setup/FirstStart').then((m) => ({ default: m.SetupPrompt })))

/**
 * Lightweight gate for `SetupPrompt`: only loads the full `FirstStart` module
 * (Defender, Proton, ReleaseIntro) when this update's setup is actually due,
 * and stays mounted once armed so marking `SETUP_ID` seen on open (KB-0259)
 * does not unmount the open dialog.
 */
export function SetupPromptGate({ onPlace, username }: { onPlace: (place: WhatsNewPlace) => void; username: string | null }) {
  const settings = useSettings()
  const [armed, setArmed] = useState(false)
  const due = !!settings && settings.welcomed && !settings.seenNotices.includes(SETUP_ID)
  useEffect(() => {
    if (due && !armed) setArmed(true)
  }, [due, armed])
  if (!due && !armed) return null
  return (
    <Suspense fallback={null}>
      <LazySetupPrompt onPlace={onPlace} username={username} />
    </Suspense>
  )
}
