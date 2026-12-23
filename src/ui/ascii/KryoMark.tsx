import { cn } from '@/lib/utils'
import { LogoMotion, SCENES } from '@/ui/logo/LogoMotion'

/**
 * The logo's icon, in the text's colour.
 *
 * - `press`: its D-pad and button pressed once (the quick menu opening).
 * - `load`: the same, round and round, while something loads.
 *
 * 14 units square: size it in steps of 14 px (`h-3.5`, `h-7`) so its pixels
 * stay whole. The width follows.
 */
export function KryoMark({ mode = 'still', className, label = 'Kryoto' }: { mode?: 'still' | 'press' | 'load'; className?: string; label?: string }) {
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
