'use client'

import { useEffect, useRef, type CSSProperties } from 'react'
import { cn } from '@/lib/utils'

/**
 * Kryoto's badges, drawn as pixel art 12 cells across, the same cells as the
 * pixel icons, so they read as ours and not as a stock icon set's check.
 *
 * - The team gem: a cut crystal in the reader's accent, and a light that
 *   crosses it now and then. Team membership only.
 * - The verified shield: a check that is drawn across it once. A build
 *   somebody ran and found working.
 * - The seed and the contributor shield, below.
 *
 * All are still with reduced motion (the system's setting or the site's): the
 * `.kryo-px` rules in the app's stylesheet (kryo.to's `app/globals.css`) turn
 * the motion off, and what is left is the finished picture.
 *
 * A badge sits in text of any size, but it is drawn at 12 px, or 24, 36... for
 * text that is that big, so a cell is always a whole pixel.
 *
 * Art legend: `a` the badge, `h` a light facet, `w` the sparkle, `s` a shaded
 * facet, `d` the gem's girdle, `o` the mark on it, `.` empty.
 *
 * THE SAME FILE LIVES IN KRYOTO DESKTOP, MOBILE AND FORGE (`PixelBadges.tsx`
 * or `pixel-badges.tsx` there). This copy is the source: `pnpm
 * sync:pixel-icons` copies it with the icons, and `pnpm check:pixel-icons`
 * fails when a copy has drifted.
 */

// prettier-ignore
const GEM = [
  '............',
  '..hhhaaass..',
  '.hwhhaaasss.',
  'hwhhhaaassss',
  'dddddddddddd',
  '.hhaaaaasss.',
  '..hhaaasss..',
  '...haaass...',
  '....aass....',
  '.....as.....',
  '............',
  '............',
]

// prettier-ignore
const SHIELD = [
  'hhhhhhhhhhha',
  'haaaaaaaaaas',
  'haaaaaaaaoas',
  'haaaaaaaooas',
  'haoaaaaooaas',
  'haooaaooaaas',
  'haaooooaaaas',
  'haaaooaaaass',
  '.aaaaaaaass.',
  '..aaaaaass..',
  '...aaasss...',
  '.....ss.....',
]

// prettier-ignore
const BANG = [
  '............', '............',
  '.....oo.....',
  '.....oo.....',
  '.....oo.....',
  '.....oo.....',
  '............',
  '.....oo.....',
  '.....oo.....',
]

/**
 * The seed: a comment planted while its game was still on its way. A sprout
 * of two leaves over the soil, in the reader's accent; the leaves open once.
 *
 * Legend: `t` the stem and the soil, `s` the soil's shade, `l` a leaf, `h` its lit edge.
 */
// prettier-ignore
const SEED = [
  '............',
  '.hhl....lhh.',
  'hllll..lllll',
  '.llll..llll.',
  '..llllllll..',
  '.....tt.....',
  '.....tt.....',
  '.....tt.....',
  '...tttttt...',
  '..tttttttt..',
  '.ssssssssss.',
  '............',
]

/** The cells of these kinds as one path, each row's runs merged: a board of cards draws one element a layer. */
function layer(art: string[], kinds: string): string {
  let d = ''
  art.forEach((row, y) => {
    for (const run of row.matchAll(new RegExp(`[${kinds}]+`, 'g'))) d += `M${run.index} ${y}h${run[0].length}v1h-${run[0].length}z`
  })
  return d
}

const GEM_LAYERS = { body: layer(GEM, 'awhsd'), light: layer(GEM, 'h'), shade: layer(GEM, 's'), girdle: layer(GEM, 'd'), spark: layer(GEM, 'w') }
// The light's diagonals, top left to bottom right.
const GEM_DIAGONALS = Array.from({ length: 16 }, (_, d) => layer(GEM.map((row, y) => row.split('').map((c, x) => (c !== '.' && x + y === d + 3 ? 'x' : '.')).join('')), 'x')).filter(Boolean)
const SHIELD_LAYERS = { body: layer(SHIELD, 'ahso'), light: layer(SHIELD, 'h'), shade: layer(SHIELD, 's'), check: layer(SHIELD, 'o'), bang: layer(BANG, 'o') }
const SEED_LAYERS = { stem: layer(SEED, 'ts'), shade: layer(SEED, 's'), leaves: layer(SEED, 'lh'), light: layer(SEED, 'h') }

/** 12 px for the text sizes a badge sits in, and whole steps of 12 above that. A browser without `round()` keeps the text's own size. */
const SIZE: CSSProperties = { width: 'max(12px, round(1em, 12px))', height: 'max(12px, round(1em, 12px))' }
const frame = { viewBox: '0 0 12 12', width: '1em', height: '1em', style: SIZE, shapeRendering: 'crispEdges', 'aria-hidden': true, focusable: false } as const

/**
 * The seed glyph on a comment posted while its game was still arriving.
 * `label` is the tooltip and what a screen reader hears.
 */
export function ProgressSeed({
  className,
  label = 'Posted while this game was on its way',
}: {
  className?: string
  label?: string
}) {
  return (
    <span title={label} className={cn('kryo-px kryo-px-seed inline-flex shrink-0 text-primary', className)}>
      <svg {...frame}>
        <path d={SEED_LAYERS.stem} fill="currentColor" />
        <path d={SEED_LAYERS.shade} fill="#000" opacity={0.35} />
        <g className="kryo-px-open">
          <path d={SEED_LAYERS.leaves} fill="currentColor" />
          <path d={SEED_LAYERS.light} fill="#fff" opacity={0.45} />
        </g>
      </svg>
      <span className="sr-only">{label}</span>
    </span>
  )
}

/**
 * The gem's light runs only while the gem is on screen (`data-live`, set here):
 * a page with dozens of gems scrolled away would otherwise keep redrawing them
 * for nothing. One observer for every gem, made on first use in the browser.
 * Until it answers, the light rests (the CSS pauses it without `data-live`).
 */
let gemObserver: IntersectionObserver | null = null
function watchGem(el: HTMLElement): () => void {
  if (typeof IntersectionObserver === 'undefined') {
    el.dataset.live = ''
    return () => {}
  }
  gemObserver ??= new IntersectionObserver((entries) => {
    for (const e of entries) {
      const span = e.target as HTMLElement
      if (e.isIntersecting) span.dataset.live = ''
      else delete span.dataset.live
    }
  })
  gemObserver.observe(el)
  return () => gemObserver?.unobserve(el)
}

/**
 * The Kryoto team gem. `label` is what a screen reader hears and the tooltip
 * says; `decorative` drops both, for a gem inside a chip that names itself.
 */
export function TeamGem({ className, label = 'Kryoto team member', decorative = false }: { className?: string; label?: string; decorative?: boolean }) {
  const ref = useRef<HTMLSpanElement>(null)
  useEffect(() => (ref.current ? watchGem(ref.current) : undefined), [])
  return (
    <span ref={ref} title={decorative ? undefined : label} className={cn('kryo-px kryo-px-gem inline-flex shrink-0 text-primary', className)}>
      <svg {...frame}>
        <path d={GEM_LAYERS.body} fill="currentColor" />
        <path d={GEM_LAYERS.light} fill="#fff" opacity={0.45} />
        <path d={GEM_LAYERS.shade} fill="#000" opacity={0.32} />
        <path d={GEM_LAYERS.girdle} fill="#000" opacity={0.5} />
        <path d={GEM_LAYERS.spark} fill="#fff" opacity={0.9} />
        {/* The light: it passes from one diagonal to the next, then nothing for a while. */}
        <g fill="#fff">
          {GEM_DIAGONALS.map((path, d) => (
            <path key={d} d={path} className="kryo-px-glint" style={{ '--d': d } as CSSProperties} />
          ))}
        </g>
      </svg>
      {decorative ? null : <span className="sr-only">{label}</span>}
    </span>
  )
}

function Shield({ mark, still = false, light = 0.4 }: { mark: string; still?: boolean; light?: number }) {
  return (
    <svg {...frame}>
      <path d={SHIELD_LAYERS.body} fill="currentColor" />
      <path d={SHIELD_LAYERS.light} fill="#fff" opacity={light} />
      <path d={SHIELD_LAYERS.shade} fill="#000" opacity={0.3} />
      <path d={mark} fill="#fff" className={still ? undefined : 'kryo-px-draw'} />
    </svg>
  )
}

/**
 * The verified shield. Decorative beside the word "Verified"; pass `label` when it stands alone.
 * `still` shows the check without drawing it: the canvas mounts hundreds of
 * cards in a zoom, and an animation on each re-styled the board every frame.
 */
export function VerifiedShield({ className, label, still = false }: { className?: string; label?: string; still?: boolean }) {
  return (
    <span title={label} className={cn('kryo-px kryo-px-shield inline-flex shrink-0 text-success', className)}>
      <Shield mark={SHIELD_LAYERS.check} still={still} />
      {label ? <span className="sr-only">{label}</span> : null}
    </span>
  )
}

/**
 * The contributor shield beside a name in a game's credits. Vouched for by
 * staff: the verified shield. Not yet: the same shield in the warning colour,
 * with a bang where the check would be.
 */
export function ContributorShield({ verified, className, label }: { verified: boolean; className?: string; label?: string }) {
  if (verified) return <VerifiedShield className={className} label={label ?? 'Verified community member'} />
  const text = label ?? 'Unverified community member'
  return (
    <span title={text} className={cn('kryo-px kryo-px-shield inline-flex shrink-0 text-destructive', className)}>
      <Shield mark={SHIELD_LAYERS.bang} light={0.35} />
      <span className="sr-only">{text}</span>
    </span>
  )
}
