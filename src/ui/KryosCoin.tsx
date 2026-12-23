import { cn } from '@/lib/utils'
import { coin, toPaths } from '@/ui/logo/scenes.mjs'

/** Builds for 12, 14 and 16 px, a whole pixel to the cell; bigger in multiples of 16. */
const BUILDS = [
  { box: 12, d: 10 },
  { box: 14, d: 12 },
  { box: 16, d: 14 },
].map((b) => ({ box: b.box, ...toPaths(coin(b)) }))

/**
 * The Kryos coin, as kryo.to draws it: a stepped round face with the logo's K
 * cut out of it and its edge under it, in the current colour. Only ever beside
 * a balance.
 */
export function KryosCoin({ size = 14, className }: { size?: number; className?: string }) {
  const build = BUILDS[size < 14 ? 0 : size < 16 ? 1 : 2]!
  return (
    <svg width={size} height={size} viewBox={`0 0 ${build.box} ${build.box}`} shapeRendering="crispEdges" aria-hidden className={cn('shrink-0', className)}>
      <path d={build.side} fill="currentColor" fillOpacity="0.45" />
      <path d={build.ink} fill="currentColor" />
    </svg>
  )
}

/** 12,345 below ten thousand, then 12.3k, 123k, 1.2M: as kryo.to shows it. */
export function compactKryos(n: number): string {
  if (n < 10_000) return n.toLocaleString('en-GB')
  if (n < 1_000_000) return `${(n / 1000).toFixed(n < 100_000 ? 1 : 0).replace(/\.0$/, '')}k`
  return `${(n / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`
}
