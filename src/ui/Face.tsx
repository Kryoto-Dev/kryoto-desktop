import { useState } from 'react'
import { artSrc } from '@/lib/art'
import { cn } from '@/lib/utils'

/** The letter for somebody without a picture: a whole character, never half of one. */
export const initialOf = (name: string): string => ([...name.trim()][0] ?? '?').toUpperCase()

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
  // The state belongs to one address: a picture already in memory can load
  // before an effect would run, and a reset there left it on "loading".
  const [held, setHeld] = useState<{ src: string; state: 'loaded' | 'failed' } | null>(null)
  const state: 'loading' | 'loaded' | 'failed' = !src ? 'failed' : held?.src === src ? held.state : 'loading'
  const setState = (next: 'loaded' | 'failed') => { if (src) setHeld({ src, state: next }) }
  const initial = initialOf(name)
  if (!src || state === 'failed') {
    return <span className={cn('k-face kryo-pill grid shrink-0 place-items-center bg-secondary font-bold text-foreground', className)}>{initial}</span>
  }
  return (
    <span data-state={state} aria-busy={state === 'loading' || undefined} className={cn('k-face kryo-pill relative grid shrink-0 place-items-center overflow-hidden bg-secondary font-bold text-foreground', className)}>
      {state === 'loading' ? <span aria-hidden>{initial}</span> : null}
      <img
        decoding="async"
        loading="lazy"
        src={src}
        alt=""
        onLoad={() => setState('loaded')}
        onError={() => setState('failed')}
        className={cn('k-face__img absolute inset-0 size-full object-cover', state === 'loading' && 'opacity-0')}
      />
    </span>
  )
}
