import { useEffect } from 'react'
import App from './App'
import { GlobalTooltip } from './ui/GlobalTooltip'
import { PixelIconMotion } from '@/ui/pixel-icons-motion'
import { I18nProvider } from '@/i18n'
import { call, isTauri } from './lib/bridge'
import { webglRenderer } from './lib/settings'

/**
 * The main Desktop window tree, split into its own chunk so auxiliary webviews
 * (`popup`, `pet`, `tray`) never load the main application bundle.
 */
export function MainApp() {
  // The first frame is on screen: tell the Linux build this start drew, so it
  // does not fall back to its compatible renderer next time (display_env.rs),
  // and which renderer WebGL got, so drawing on the CPU is said (report-A). The
  // app says whether to ask: on Linux, once per run (`display_webgl_ask`).
  useEffect(() => {
    if (!isTauri()) return
    const drew = async () => {
      const ask = await call<boolean>('display_webgl_ask').catch(() => false)
      await call('display_rendered', ask ? webglRenderer() : {})
    }
    let raf2 = 0
    const raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => void drew().catch(() => {}))
    })
    return () => {
      cancelAnimationFrame(raf1)
      if (raf2) cancelAnimationFrame(raf2)
    }
  }, [])

  return (
    <I18nProvider>
      <PixelIconMotion />
      <App />
      {/* Every `title` as Kryoto's own tooltip. */}
      <GlobalTooltip />
    </I18nProvider>
  )
}
