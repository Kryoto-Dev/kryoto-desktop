import { useEffect, useRef } from 'react'
import { H, W, makeColors, render, toRGBA, type MascotId } from '@/pet/engine'
import { pageTheme } from '@/pet/stage'

/**
 * A mascot's still face, for its choice in Settings: kryo.to's
 * components/mascot/mascot-canvas.tsx `MascotIcon`, drawn by the same engine
 * in the window's palette and mode, and again when either changes. Loaded
 * only by Settings (lazily), so the engine stays out of the main window.
 */
export default function MascotIcon({ mascot, size = 20 }: { mascot: MascotId; size?: number }) {
  const ref = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const c = ref.current
    if (!c) return
    const draw = () => {
      const theme = pageTheme()
      const grid = render(mascot, 'idle', 0, { ...theme, extras: false })
      c.getContext('2d')!.putImageData(new ImageData(toRGBA(grid, makeColors(theme.theme, theme.mode)), W, H), 0, 0)
    }
    draw()
    const watch = new MutationObserver(draw)
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'data-palette'] })
    return () => watch.disconnect()
  }, [mascot])
  // The mascot stands in the lower half of its frame: show that part.
  return (
    <span aria-hidden className="inline-block shrink-0 overflow-hidden" style={{ width: size, height: size }}>
      <canvas
        ref={ref}
        width={W}
        height={H}
        className="block"
        style={{ width: size * 1.6, height: size * 1.6, marginLeft: -size * 0.3, marginTop: -size * 0.52, imageRendering: 'pixelated' }}
      />
    </span>
  )
}
