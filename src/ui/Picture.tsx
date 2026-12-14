import { useState, type CSSProperties, type ReactNode } from 'react'
import { Busy } from '@/ui/Busy'
import { RotateCcw } from '@/ui/pixel-icons'
import { useDesign } from '@/lib/design'
import { cn } from '@/lib/utils'

/**
 * One picture that is not a game's art (game art is library/Art.tsx, which
 * also picks among candidates): a screenshot, an achievement icon, a chat
 * picture or GIF, a cover in a search or a picker. It draws every in-between
 * state in its own box:
 *
 * - loading: the box, in the picture's colour when it is known (`tint`), and
 *   on Shelf Kryoto's busy cells a beat later (a cached picture never flashes
 *   them); the picture fades or unblurs in over it;
 * - failed: `fallback` (a game's title set in the card, an icon), else the
 *   words "did not load"; with `retry`, a Try again that asks once more (not
 *   where the picture is itself inside a button: nested buttons);
 * - adult: `blur` is the class from lib/adult.ts `adultBlur`, applied to the
 *   picture only, never to its fallback.
 *
 * Classic keeps its look: no cells, the plain box while loading.
 */
export function Picture({
  src,
  alt = '',
  className,
  imgClassName,
  fallback,
  retry = false,
  blur,
  tint,
  lazy = false,
  cells = true,
  style,
}: {
  src: string | null | undefined
  alt?: string
  /** The box: size, radius, border. */
  className?: string
  /** The picture inside it (object-fit and the like). */
  imgClassName?: string
  /** Drawn when the picture is missing or did not load. */
  fallback?: ReactNode
  /** Offer Try again when it fails. */
  retry?: boolean
  /** lib/adult.ts adultBlur(...) for this picture. */
  blur?: string
  /** The picture's average colour, when known (lib/art.ts artTint). */
  tint?: string
  lazy?: boolean
  /** Busy cells while loading (off for pictures too small to hold them). */
  cells?: boolean
  style?: CSSProperties
}) {
  const design = useDesign()
  const [attempt, setAttempt] = useState(0)
  // The state belongs to one address and attempt. Resetting it in an effect
  // lost a picture already in memory: its load fired first, then the reset
  // put it back on "loading" for good.
  const key = `${src ?? ''}#${attempt}`
  const [held, setHeld] = useState<{ key: string; state: 'loaded' | 'failed' } | null>(null)
  const state: 'loading' | 'loaded' | 'failed' = !src ? 'failed' : held?.key === key ? held.state : 'loading'
  const setState = (next: 'loading' | 'loaded' | 'failed') => setHeld(next === 'loading' ? null : { key, state: next })
  const failed = !src || state === 'failed'
  return (
    <span
      data-state={failed ? 'failed' : state}
      aria-busy={state === 'loading' || undefined}
      data-tint={tint ? '' : undefined}
      style={tint ? ({ ...style, '--ph': tint } as CSSProperties) : style}
      className={cn('k-pic relative block overflow-hidden bg-secondary', className)}
    >
      {src && !failed ? (
        <img
          key={attempt}
          src={src}
          alt={alt}
          loading={lazy ? 'lazy' : undefined}
          decoding="async"
          draggable={false}
          onLoad={() => setState('loaded')}
          onError={() => setState('failed')}
          className={cn('k-pic__img block size-full object-cover', state === 'loading' && 'opacity-0', state === 'loaded' && 'kryo-fade', imgClassName, blur)}
        />
      ) : null}
      {state === 'loading' && !failed && cells && design === 'shelf' ? (
        <span aria-hidden className="k-pic__cells absolute inset-0 grid place-items-center text-muted-foreground">
          <Busy className="size-4" />
        </span>
      ) : null}
      {failed ? (
        <span className="k-pic__failed absolute inset-0 grid place-content-center justify-items-center gap-2 p-1 text-center text-xs text-muted-foreground">
          {fallback ?? (src ? <span>Did not load</span> : null)}
          {retry && src ? (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation()
                setAttempt((n) => n + 1)
                setState('loading')
              }}
              className="k-btn k-btn--ghost k-btn--sm kryo-pill inline-flex items-center gap-1.5 px-3 text-xs text-foreground"
            >
              <RotateCcw className="size-3.5" aria-hidden />
              Try again
            </button>
          ) : null}
        </span>
      ) : null}
    </span>
  )
}

/** A missing or failed game cover: the game's title set in the card, as Art does. Never an empty grey square. */
export function TitleCard({ title, small = false, className }: { title: string; /** A cover only a few cells wide (a list's thumbnail): the title in the smallest size, broken where it must. */ small?: boolean; className?: string }) {
  return (
    <span
      title={title}
      className={cn(
        'k-title-card text-center font-semibold text-foreground',
        small ? 'line-clamp-4 break-words px-0.5 text-[7px] leading-[1.15] [hyphens:auto]' : 'line-clamp-3 px-2 text-xs',
        className,
      )}
    >
      {title}
    </span>
  )
}
