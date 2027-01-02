import { useLayoutEffect, useRef, useState } from 'react'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { artTint, rememberArt, useArt, withSharpHeroes } from '@/lib/art'
import { mayResolve } from '@/lib/picture-reveal'
import { cn } from '@/lib/utils'
import { Busy } from '@/ui'
import { ArrivingCover } from '@/ui/ArrivingCover'
import { RotateCcw } from '@/ui/pixel-icons'
import { FittedTitle } from '@/ui/Picture'
import { useDesign } from '@/lib/design'

/**
 * Art on its way, on Shelf: the box in its own shape, then Kryoto's busy cells
 * after a beat (a picture from the cache never flashes them). Classic keeps
 * its sweep. ASCII motion only: no shimmer, sweep or glow (owner's rule).
 */
export function ArtLoading({ className, tint }: { className?: string; tint?: string }) {
  const design = useDesign()
  if (design === 'classic') return <span aria-hidden className={cn('kryo-shimmer block bg-secondary', className)} />
  return (
    <span
      role="img"
      aria-label="Loading"
      aria-busy="true"
      data-tint={tint ? '' : undefined}
      style={tint ? ({ '--ph': tint } as React.CSSProperties) : undefined}
      className={cn('k-art k-art--loading grid place-items-center bg-secondary text-muted-foreground', className)}
    >
      <Busy className="k-art__cells size-4" />
    </span>
  )
}

/**
 * A picture that did not load, on Shelf: its title, as a game with no art
 * shows, and Try again where the picture is not itself a button. Classic
 * keeps its plain card.
 */
function ArtFailed({ title, className, onRetry, small = false, lettered = true }: { title: string; className?: string; onRetry?: () => void; small?: boolean; lettered?: boolean }) {
  return (
    <span className={cn('k-art k-art--failed relative flex flex-col items-center justify-center gap-2 overflow-hidden bg-secondary text-center', small ? 'p-0.5' : 'p-2', className)}>
      {lettered ? <FittedTitle title={title} className="k-art__title" /> : null}
      {onRetry ? (
        <button type="button" onClick={onRetry} className="k-btn k-btn--ghost k-btn--sm kryo-pill inline-flex items-center gap-1.5 px-3 text-xs text-muted-foreground hover:text-foreground">
          <RotateCcw className="size-3.5" aria-hidden />
          Try again
        </button>
      ) : null}
    </span>
  )
}

/** When the wait for a picture began. */
function useAsked(loading: boolean) {
  const asked = useRef({ loading, at: performance.now() })
  if (loading && !asked.current.loading) asked.current.at = performance.now()
  asked.current.loading = loading
  return asked.current.at
}

/**
 * A picture that is here: it resolves out of its own colour, cell by cell
 * (styles/motion.css), and one that was nearly here already only fades, so a
 * library out of the cache does not perform (nor does more than a few at a
 * time: lib/picture-reveal.ts).
 */
function Arrived({ src, tint, asked, className, fit = 'object-cover', blur }: { src: string; tint?: string; asked: number; className?: string; fit?: string; blur?: string }) {
  const [quick, setQuick] = useState(true)
  const img = useRef<HTMLImageElement>(null)
  useLayoutEffect(() => {
    if (img.current && performance.now() - asked >= 250 && mayResolve(img.current)) setQuick(false)
    // Decided as it arrives, once.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  const [settled, setSettled] = useState(false)
  return (
    <span className={cn('relative block overflow-hidden', className)} style={settled || !tint ? undefined : { background: tint }}>
      <img
        ref={img}
        decoding="async"
        loading="lazy"
        src={src}
        alt=""
        data-kx-reveal={settled ? undefined : 'in'}
        data-quick={quick ? '' : undefined}
        onAnimationEnd={() => setSettled(true)}
        onLoad={(e) => rememberArt(src, e.currentTarget.naturalWidth, e.currentTarget.naturalHeight)}
        className={cn('block size-full', fit, blur)}
      />
    </span>
  )
}

/**
 * A game's picture: the first of `src` and `fallback` that exists, through
 * the art cache. Its own colour while it loads; the title on a plain card
 * only when there is no picture at all.
 */
export function Art({
  src,
  fallback = [],
  title,
  className,
  adult = false,
  where = 'library',
  thaw,
  thawing = false,
  retry = false,
  small = false,
  lettered = true,
}: {
  /**
   * Set the title in the card when there is no picture. Off where the caller
   * already writes the title over the art (Big Picture's hero), or it was
   * there twice.
   */
  lettered?: boolean
  /** A thumbnail too small for the title at its usual size (the sidebar's downloads). */
  small?: boolean
  src: string | null | undefined
  /** Tried in order when `src` does not load. */
  fallback?: (string | null | undefined)[]
  title: string
  className?: string
  /** An adult game: blurred unless Settings says to show it. */
  adult?: boolean
  /** Named in the log when nothing loads. */
  where?: string
  /**
   * A game on its way (Downloads): the picture arriving in blocks, from 0 to
   * 1 with the real progress (`ui/ArrivingCover.tsx`).
   */
  thaw?: number
  /** The download is working, so a light passes over what is still to come; otherwise it is a still picture. */
  thawing?: boolean
  /**
   * Offer Try again when it fails (Shelf). Only where the art is not inside a
   * button already: a cover that opens its game tries again by itself instead
   * (lib/art.ts, a minute on, or when the connection is back).
   */
  retry?: boolean
}) {
  const showAdult = useShowAdult()
  const art = useArt([src, ...fallback], where)
  const design = useDesign()
  const tint = artTint([src, ...fallback])
  const asked = useAsked(art.status === 'loading')
  if (art.status === 'loading') return <ArtLoading className={className} tint={tint} />
  if (!art.src && design === 'shelf') return <ArtFailed title={title} className={className} small={small} lettered={lettered} onRetry={retry && art.failed && !small ? art.retry : undefined} />
  if (!art.src) {
    return (
      <span className={cn('k-art--failed grid place-items-center bg-secondary p-3 text-center text-xs font-bold uppercase tracking-wider text-muted-foreground', className)}>
        {lettered ? title : null}
      </span>
    )
  }
  const blur = adultBlur(adult, showAdult)
  if (thaw !== undefined && thaw < 1) {
    return (
      <span className={cn('relative block overflow-hidden', className)}>
        <img decoding="async" src={art.src} alt="" className={cn('block size-full object-cover', blur)} data-kx-reveal="in" data-quick="" />
        <ArrivingCover src={art.src} at={thaw} live={thawing} masked={!!blur} />
      </span>
    )
  }
  return <Arrived key={art.src} src={art.src} tint={tint} asked={asked} className={className} blur={blur} />
}

/** The banner's byline: developer · year, whichever kryo.to has said. */
export function byline(developer: string | null | undefined, year: number | null | undefined): string | null {
  return [developer?.trim(), year ? String(year) : null].filter(Boolean).join(' · ') || null
}

/** 12,345 as 12K, as kryo.to's game page writes its figures. */
export function compactCount(n: number): string {
  return new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 }).format(n)
}

/**
 * The wide banner across the top of a game's page, Steam's library hero with
 * the title logo on it. It never shows a stand-in and then swaps: a spinner
 * until the real banner is in, then it fades up. The logo, when there is one,
 * is the title; otherwise the title in the page's own type.
 *
 * The box keeps the hero's own shape (Steam draws them 96:31, key art in the
 * middle) and only stops growing at about half the window's height, so a wide
 * window shows the picture instead of a strip off its top. It used to be a
 * fixed 320px cut from the top edge, which on a 1600px-wide page kept a third
 * of the art. A picture too small to fill the width without going soft (a
 * game with only Steam's 460px header) is drawn at its own size over a
 * blurred wash of itself, never stretched.
 */
export function GameBanner({
  title,
  banners,
  logo,
  adult,
  caption,
  pending = false,
  thaw,
  thawing = false,
  subtitle,
  chips,
}: {
  title: string
  /** Under the title on Shelf (the reference's byline): developer · year, as far as kryo.to has said. */
  subtitle?: string | null
  /** Shelf: the genres kryo.to lists, as chips under the byline. */
  chips?: string[]
  /** Best first: the hero, then whatever else is wide enough (a screenshot, the header). */
  banners: (string | null | undefined)[]
  logo: string | null | undefined
  adult: boolean
  caption?: React.ReactNode
  /** Better art is on its way: keep the spinner until it arrives. */
  pending?: boolean
  /** How much of the game's download is done (0..1): the banner arrives with it, like its card in Downloads. */
  thaw?: number
  /** The download is working, so a light passes over it; otherwise it holds still. */
  thawing?: boolean
}) {
  const showAdult = useShowAdult()
  const design = useDesign()
  const found = useArt(pending ? [] : withSharpHeroes(banners), 'banner')
  const heroTint = artTint(banners)
  const hero = pending ? { src: null, status: 'loading' as const, width: undefined } : found
  const asked = useAsked(hero.status === 'loading')
  const mark = useArt(pending ? [] : [logo], 'logo')
  const blur = adultBlur(adult, showAdult)
  // Under 1200px wide, filling a page that is usually wider means stretching it.
  const small = !!hero.width && hero.width < 1200
  return (
    <div className="k-hero relative aspect-[96/31] max-h-[min(52vh,36rem)] min-h-56 w-full overflow-hidden bg-card">
      {hero.status === 'loading' ? (
        <div
          className="k-art--loading absolute inset-0 grid place-items-center text-muted-foreground"
          aria-busy="true"
          data-tint={heroTint ? '' : undefined}
          style={heroTint ? ({ '--ph': heroTint } as React.CSSProperties) : undefined}
        >
          <Busy className="size-5" />
        </div>
      ) : hero.src && small ? (
        <>
          <img decoding="async" src={hero.src} alt="" aria-hidden className={cn('kryo-fade-up absolute inset-0 size-full scale-110 object-cover opacity-50 blur-2xl', blur)} />
          <img decoding="async" src={hero.src} alt="" className={cn('absolute inset-y-0 right-0 h-full w-auto max-w-[70%] object-contain', blur)} data-kx-reveal="in" data-quick="" onLoad={(e) => rememberArt(hero.src!, e.currentTarget.naturalWidth, e.currentTarget.naturalHeight)} />
        </>
      ) : hero.src && thaw !== undefined && thaw < 1 ? (
        <span className="absolute inset-0 block overflow-hidden">
          <img decoding="async" src={hero.src} alt="" className={cn('block size-full object-cover object-center', blur)} data-kx-reveal="in" data-quick="" onLoad={(e) => rememberArt(hero.src!, e.currentTarget.naturalWidth, e.currentTarget.naturalHeight)} />
          <ArrivingCover src={hero.src} at={thaw} live={thawing} masked={!!blur} />
        </span>
      ) : hero.src ? (
        <Arrived key={hero.src} src={hero.src} tint={heroTint} asked={asked} className="absolute inset-0" fit="object-cover object-center" blur={blur} />
      ) : (
        <div className="absolute inset-0 bg-[radial-gradient(ellipse_at_top_left,var(--secondary),transparent_70%)]" />
      )}
      <div className="hero-fade k-hero__scrim absolute inset-0" />
      {/* The banner did not load (not: the game has none): Try again, top right, clear of the title. */}
      {!pending && hero.status === 'none' && found.failed && design === 'shelf' ? (
        <button type="button" onClick={found.retry} className="k-btn k-btn--outline k-btn--sm kryo-pill absolute right-4 top-4 z-[1] inline-flex items-center gap-1.5 px-3 text-xs">
          <RotateCcw className="size-3.5" aria-hidden />
          Banner did not load. Try again
        </button>
      ) : null}
      <div className="k-hero__body absolute inset-x-8 bottom-8 grid gap-2">
        {caption}
        {pending ? (
          <div className="h-14" />
        ) : mark.status === 'ready' && mark.src ? (
          <img decoding="async" src={mark.src} alt={title} className="kryo-fade max-h-36 max-w-[42%] object-contain object-left drop-shadow-[0_6px_18px_rgba(0,0,0,0.7)]" />
        ) : mark.status === 'loading' ? (
          <div className="h-14" />
        ) : (
          <h1 className="max-w-3xl text-4xl font-bold leading-tight text-foreground [overflow-wrap:anywhere] drop-shadow-[0_4px_20px_rgba(0,0,0,0.8)]">{title}</h1>
        )}
        {design === 'shelf' && subtitle && !pending ? <p className="k-hero__sub m-0 max-w-3xl text-sm text-muted-foreground">{subtitle}</p> : null}
        {design === 'shelf' && chips?.length && !pending ? (
          <ul aria-label="Genres" className="k-hero__chips m-0 flex list-none flex-wrap gap-2 p-0">
            {chips.map((c) => (
              <li key={c} className="k-chip">
                {c}
              </li>
            ))}
          </ul>
        ) : null}
      </div>
    </div>
  )
}
