import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { Busy } from '@/ui/Busy'
import { RotateCcw } from '@/ui/pixel-icons'
import { useDesign } from '@/lib/design'
import { mayResolve } from '@/lib/picture-reveal'
import { cn } from '@/lib/utils'
import { fitTitle, TITLE_LINE, type TitleFit } from '@/ui/fit-title'
import { useT } from '@/i18n'

/**
 * One picture that is not a game's art (game art is library/Art.tsx, which
 * also picks among candidates): a screenshot, an achievement icon, a chat
 * picture or GIF, a cover in a search or a picker. It draws every in-between
 * state in its own box:
 *
 * - loading: the box, in the picture's colour when it is known (`tint`), and
 *   on Shelf Kryoto's busy cells a beat later (a cached picture never flashes
 *   them); the picture resolves in over it, cell by cell (styles/motion.css);
 * - failed: `fallback` (a game's title set in the card, an icon), else the
 *   words "did not load"; with `retry`, a Try again that asks once more (not
 *   where the picture is itself inside a button: nested buttons);
 * - adult: `blur` is the class from lib/adult.ts `adultBlur`, applied to the
 *   picture only, never to its fallback.
 *
 * One that opens big on a press is ui/PictureViewer.tsx `PictureThumb`.
 *
 * Classic keeps its look: no cells, the plain box while loading.
 */
export function Picture({
  src: wanted,
  or,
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
  onState,
  onSize,
}: {
  src: string | null | undefined
  /** Asked for when `src` fails: the picture as it was given, where a smaller size of it is not there. */
  or?: string | null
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
  /** Told when it is loading, in or failed. */
  onState?: (state: 'loading' | 'loaded' | 'failed') => void
  /** Told its real size once it is in. */
  onSize?: (width: number, height: number) => void
}) {
  const t = useT()
  const design = useDesign()
  const [attempt, setAttempt] = useState(0)
  const [gaveUp, setGaveUp] = useState<string | null>(null)
  const src = or && wanted && gaveUp === wanted ? or : wanted
  // The state belongs to one address and attempt. Resetting it in an effect
  // lost a picture already in memory: its load fired first, then the reset
  // put it back on "loading" for good.
  const key = `${src ?? ''}#${attempt}`
  const [held, setHeld] = useState<{ key: string; state: 'loaded' | 'failed' } | null>(null)
  const state: 'loading' | 'loaded' | 'failed' = !src ? 'failed' : held?.key === key ? held.state : 'loading'
  const setState = (next: 'loading' | 'loaded' | 'failed') => setHeld(next === 'loading' ? null : { key, state: next })
  const failed = !src || state === 'failed'
  const tell = useRef(onState)
  tell.current = onState
  useEffect(() => tell.current?.(state), [state])
  // Asked for at: a picture that was nearly here already only fades in.
  const asked = useRef({ key, at: performance.now() })
  if (asked.current.key !== key) asked.current = { key, at: performance.now() }
  const [quick, setQuick] = useState(false)
  // Resolved: the picture is whole, with no mask left on it.
  const [whole, setWhole] = useState('')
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
          onLoad={(e) => {
            onSize?.(e.currentTarget.naturalWidth, e.currentTarget.naturalHeight)
            // Too small a box for the cells to be read as a picture arriving.
            setQuick(performance.now() - asked.current.at < 250 || e.currentTarget.clientWidth < 72 || !mayResolve(e.currentTarget))
            setState('loaded')
          }}
          data-kx-reveal={state !== 'loaded' ? 'pending' : whole === key ? undefined : 'in'}
          onAnimationEnd={() => setWhole(key)}
          data-quick={quick ? '' : undefined}
          onError={() => (or && wanted && or !== src ? setGaveUp(wanted) : setState('failed'))}
          className={cn('k-pic__img block size-full object-cover', imgClassName, blur)}
        />
      ) : null}
      {state === 'loading' && !failed && cells && design === 'shelf' ? (
        <span aria-hidden className="k-pic__cells absolute inset-0 grid place-items-center text-muted-foreground">
          <Busy className="size-4" />
        </span>
      ) : null}
      {failed ? (
        <span className="k-pic__failed absolute inset-0 flex flex-col items-center justify-center gap-2 p-1 text-center text-xs text-muted-foreground">
          {fallback ?? (src ? <span>{t('viewer.notLoaded')}</span> : null)}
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
              {t('viewer.tryAgain')}
            </button>
          ) : null}
        </span>
      ) : null}
    </span>
  )
}

/** A missing or failed game cover: the game's title set in the card, as Art does. Never an empty grey square. */
export function TitleCard({ title, className }: { title: string; /** Kept for callers; the size is now fitted to the box. */ small?: boolean; className?: string }) {
  return <FittedTitle title={title} className={cn('k-title-card', className)} />
}

/** A canvas for measuring type, made once. */
let ruler: CanvasRenderingContext2D | null = null

/**
 * A game's name set to fill the box it is in (ui/fit-title.ts): the largest
 * size at which every word fits, broken only between words, and the initials
 * when the box is an icon too small for words. It fills its parent (a flex
 * column grows it), measures itself, and sets again when the box changes size
 * or the font arrives.
 */
export function FittedTitle({ title, className }: { title: string; className?: string }) {
  const box = useRef<HTMLSpanElement>(null)
  const [fit, setFit] = useState<TitleFit | null>(null)
  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    const set = () => {
      const css = getComputedStyle(el)
      const width = el.clientWidth - parseFloat(css.paddingLeft) - parseFloat(css.paddingRight)
      const height = el.clientHeight - parseFloat(css.paddingTop) - parseFloat(css.paddingBottom)
      ruler ??= document.createElement('canvas').getContext('2d')
      const spacing = parseFloat(css.letterSpacing) || 0
      const measure = (text: string, size: number) => {
        if (!ruler) return text.length * size * 0.6
        ruler.font = `700 ${size}px ${css.fontFamily}`
        return ruler.measureText(text).width + spacing * text.length
      }
      const next = fitTitle(title, width, height, measure)
      setFit((was) => (JSON.stringify(was) === JSON.stringify(next) ? was : next))
    }
    set()
    const watch = new ResizeObserver(set)
    watch.observe(el)
    let live = true
    void document.fonts?.ready.then(() => live && set())
    return () => {
      live = false
      watch.disconnect()
    }
  }, [title])
  return (
    <span ref={box} title={title} className={cn('relative block min-h-0 w-full grow self-stretch overflow-hidden p-[8%] text-foreground', className)}>
      {fit ? (
        <span aria-hidden className="absolute inset-0 grid place-content-center p-[inherit] text-center font-bold">
          {fit.kind === 'words' ? (
            fit.lines.map((line, i) => (
              <span key={i} className="block whitespace-nowrap" style={{ fontSize: fit.size, lineHeight: TITLE_LINE }}>
                {line}
              </span>
            ))
          ) : (
            <span className="block whitespace-nowrap tracking-wider" style={{ fontSize: fit.size, lineHeight: 1 }}>
              {fit.text}
            </span>
          )}
        </span>
      ) : null}
      <span className="sr-only">{title}</span>
    </span>
  )
}
