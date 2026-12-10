import { cn } from '@/lib/utils'

/** Small primary dot marking a new item or setting. */
export function NewDot({ className }: { className?: string }) {
  return <span className={cn('kryo-pill inline-block size-1.5 shrink-0 bg-primary', className)} aria-label="New" role="img" />
}
