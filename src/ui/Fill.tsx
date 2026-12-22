import { cn } from '@/lib/utils'

/**
 * How far along something is: the filled part of a track, its front the
 * wordmark's dissolving edge. kryo.to's components/ui/fill.tsx, with a run for
 * work that has no total (`at={null}`). Its parent is the track: positioned,
 * clipped, and in the colour the fill should be.
 */
export function Fill({ at, className }: { at: number | null; className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={cn('kx-fill', at === null && 'kx-fill--run', className)}
      data-full={at !== null && at >= 1 ? '' : undefined}
      style={at === null ? undefined : ({ '--p': at } as React.CSSProperties)}
    />
  )
}
