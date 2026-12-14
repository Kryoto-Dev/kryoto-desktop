import { artSrc } from '@/lib/art'
import { cn } from '@/lib/utils'

/** A person's picture, or their initial when they have none. */
export function Face({ url, name, className }: { url: string | null; name: string; className?: string }) {
  return url ? (
    <img decoding="async" src={artSrc(url) ?? undefined} alt="" className={cn('kryo-pill shrink-0 object-cover', className)} />
  ) : (
    <span className={cn('kryo-pill grid shrink-0 place-items-center bg-secondary font-bold text-foreground', className)}>{name.slice(0, 1).toUpperCase()}</span>
  )
}
