import { useEffect, useState } from 'react'
import { Modal } from '@/ui'
import { on } from '@/lib/bridge'
import { busy, runtimesApi, useRuntimesProgress } from '@/lib/runtimes'
import { RuntimesProgressView } from '@/settings/RuntimesPane'
import { useT } from '@/i18n'

/**
 * A KDN game's first start, while the Microsoft runtimes it needs go on this
 * PC (src-tauri first_launch.rs). Nothing to answer here: Windows asks once,
 * then the game starts by itself. Cancel starts it without them.
 */
export function FirstLaunchRuntimes() {
  const t = useT()
  const [game, setGame] = useState<{ gameId: string; title: string } | null>(null)
  const progress = useRuntimesProgress()
  useEffect(() => {
    let stop: (() => void) | undefined
    let cancelled = false
    void on<{ gameId: string; title: string } | null>('first-launch', (g) => !cancelled && setGame(g)).then((fn) => (cancelled ? fn() : (stop = fn)))
    return () => {
      cancelled = true
      stop?.()
    }
  }, [])
  if (!game) return null
  const cancel = () => void runtimesApi.cancel()
  return (
    <Modal title={t('kdn.firstLaunch.title', { title: game.title })} onClose={cancel}>
      <p className="text-xs leading-relaxed text-muted-foreground">{t('kdn.firstLaunch.body')}</p>
      {progress && busy(progress) ? <RuntimesProgressView progress={progress} onCancel={cancel} /> : null}
    </Modal>
  )
}
