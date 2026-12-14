import { useEffect, useState } from 'react'
import { artSrc } from '@/lib/art'
import { cn } from '@/lib/utils'

/**
 * A person's picture, or their initial when they have none.
 *
 * Every in-between state is drawn: while the picture loads, the initial on
 * its plain disc holds the place (the picture fades in over it on Shelf); a
 * picture that fails falls back to the initial for good, never the browser's
 * broken-image box; a new address starts over.
 */
export function Face({ url, name, className }: { url: string | null; name: string; className?: string }) {
  const src = url ? artSrc(url) : null
  const [state, setState] = useState<'loading' | 'loaded' | 'failed'>(src ? 'loading' : 'failed')
  useEffect(() => setState(src ? 'loading' : 'failed'), [src])
  const initial = name.slice(0, 1).toUpperCase()
  if (!src || state === 'failed') {
    return <span className={cn('k-face kryo-pill grid shrink-0 place-items-center bg-secondary font-bold text-foreground', className)}>{initial}</span>
  }
  return (
    <span data-state={state} aria-busy={state === 'loading' || undefined} className={cn('k-face kryo-pill relative grid shrink-0 place-items-center overflow-hidden bg-secondary font-bold text-foreground', className)}>
      {state === 'loading' ? <span aria-hidden>{initial}</span> : null}
      <img
        decoding="async"
        src={src}
        alt=""
        onLoad={() => setState('loaded')}
        onError={() => setState('failed')}
        className={cn('k-face__img absolute inset-0 size-full object-cover', state === 'loading' && 'opacity-0')}
      />
    </span>
  )
}
