import { useEffect, useState } from 'react'
import { cn } from '@/lib/utils'
import { LogoMotion, SCENES } from '@/ui/logo/LogoMotion'

type Mode = 'still' | 'press' | 'poke' | 'load'

/**
 * The logo's icon, in the text's colour.
 *
 * - `press`: its D-pad and button pressed once (the quick menu opening).
 * - `poke`: its light hops onto the button and back.
 * - `load`: the same, round and round, while something loads.
 *
 * 14 units square: size it in steps of 14 px (`h-3.5`, `h-7`) so its pixels
 * stay whole. The width follows.
 */
export function KryoMark({ mode = 'still', className, label = 'Kryoto' }: { mode?: Mode; className?: string; label?: string }) {
  return (
    <LogoMotion
      scene={mode === 'still' ? SCENES.icon : SCENES[mode]}
      stage={{ W: 44, H: 44, S: 2, s: 1 }}
      view={[8, 8, 28, 28]}
      title={label}
      className={cn('block w-auto', className)}
    />
  )
}

/** At rest, the corner's light wakes up this often. */
const IDLE_MS = 60_000

/**
 * The icon in a window's corner: its light wakes up now and then, and when
 * `hovers` goes up. `presses` presses it, over whatever it was doing.
 */
export function CornerMark({ hovers = 0, presses = 0, className, label }: { hovers?: number; presses?: number; className?: string; label?: string }) {
  const [play, setPlay] = useState<{ n: number; mode: Mode }>({ n: 0, mode: 'still' })
  useEffect(() => {
    if (hovers) setPlay((p) => ({ n: p.n + 1, mode: 'poke' }))
  }, [hovers])
  useEffect(() => {
    if (presses) setPlay((p) => ({ n: p.n + 1, mode: 'press' }))
  }, [presses])
  useEffect(() => {
    const timer = window.setInterval(() => {
      if (!document.hidden) setPlay((p) => ({ n: p.n + 1, mode: 'poke' }))
    }, IDLE_MS)
    return () => window.clearInterval(timer)
  }, [])
  return <KryoMark key={play.n} mode={play.mode} className={className} label={label} />
}
