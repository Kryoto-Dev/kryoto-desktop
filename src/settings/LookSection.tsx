import { useEffect, useState } from 'react'
import { Section, Segmented } from '@/ui'
import { chooseLook, LOOK_DEFAULTS, type LookOptions } from '@/lib/settings'
import { cn } from '@/lib/utils'

/** The options as the window shows them now (<html>, stamped by lib/settings.ts), kept up to date. */
export function useShownLook(): LookOptions {
  const read = (): LookOptions => {
    const d = document.documentElement.dataset
    return {
      design: d.design === 'classic' ? 'classic' : 'shelf',
      density: d.density === 'compact' ? 'compact' : LOOK_DEFAULTS.density,
      contrast: d.contrast === 'more' ? 'more' : LOOK_DEFAULTS.contrast,
      transparency: d.transparency === 'solid' ? 'solid' : LOOK_DEFAULTS.transparency,
    }
  }
  const [look, setLook] = useState(read)
  useEffect(() => {
    const watch = new MutationObserver(() => setLook(read()))
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ['data-design', 'data-density', 'data-contrast', 'data-transparency'] })
    return () => watch.disconnect()
  }, [])
  return look
}

/**
 * Design and Shelf's three options (Settings > Display & sound), the same as
 * kryo.to's Appearance: each applies at once and goes to the account, so the
 * site, the phone and every other app follow (lib/settings.ts `chooseLook`).
 * Signed out, they stay on this PC.
 */
export function LookSection({ signedIn }: { signedIn: boolean }) {
  const look = useShownLook()
  const pick = (patch: Partial<LookOptions>) => chooseLook(patch, look)
  const shelfOnly = look.design === 'classic' ? ' (New design only)' : ''
  const synced = signedIn ? 'Follows your kryo.to account to every app.' : 'Kept on this PC until you sign in.'
  return (
    <>
      <Section title="Design" anchor="design" hint={`New: the new Kryoto look. Default. Classic: how Kryoto looked before. ${synced}`}>
        <Segmented
          label="Design"
          value={look.design}
          options={[
            { value: 'shelf', label: 'New' },
            { value: 'classic', label: 'Classic' },
          ]}
          onChange={(design) => pick({ design })}
        />
        <LookPreview look={look} />
      </Section>
      <Section title={`Density${shelfOnly}`} anchor="density" hint="Compact fits more on the screen: tighter spacing and smaller cards. Buttons stay as easy to press.">
        <Segmented label="Density" value={look.density} options={[{ value: 'comfortable', label: 'Comfortable' }, { value: 'compact', label: 'Compact' }]} onChange={(density) => pick({ density })} />
      </Section>
      <Section title={`Contrast${shelfOnly}`} anchor="contrast" hint="More makes edges, secondary words and the focus ring stronger.">
        <Segmented label="Contrast" value={look.contrast} options={[{ value: 'standard', label: 'Standard' }, { value: 'more', label: 'More' }]} onChange={(contrast) => pick({ contrast })} />
      </Section>
      <Section title={`Transparency${shelfOnly}`} anchor="transparency" hint="Glass frosts the bars and menus over what is behind them. Solid draws them opaque.">
        <Segmented label="Transparency" value={look.transparency} options={[{ value: 'glass', label: 'Glass' }, { value: 'solid', label: 'Solid' }]} onChange={(transparency) => pick({ transparency })} />
      </Section>
    </>
  )
}

/**
 * A small picture of the look as chosen, drawn from the options themselves
 * rather than from the page's styles, so a switch shows at once and the two
 * designs are told apart at a glance:
 * - New: a floating bar (frosted over the art behind it with Glass, opaque
 *   with Solid) above cards led by their art, with the design's card corners;
 * - Classic: a bar along the whole top edge with small capital tabs, the
 *   side list, and smaller cards with the corners chosen under Appearance.
 * Density changes the gaps, Contrast the edges. Text size needs nothing of
 * its own: the whole window, the picture included, is drawn at that size.
 */
function LookPreview({ look }: { look: LookOptions }) {
  const shelf = look.design === 'shelf'
  const compact = shelf && look.density === 'compact'
  const more = shelf && look.contrast === 'more'
  const glass = shelf && look.transparency === 'glass'
  const gap = compact ? 6 : 10
  const edge = more ? 'border-foreground/60' : 'border-border'
  const quiet = more ? 'bg-muted-foreground' : 'bg-muted-foreground/70'
  const cardRadius = shelf ? { borderRadius: 'var(--shelf-radius-card, 16px)' } : undefined
  return (
    <div
      aria-hidden
      data-preview={look.design}
      className={cn('k-look-preview relative h-44 w-full max-w-md overflow-hidden border bg-background transition-[border-radius] duration-200', edge, shelf ? '' : 'kryo-radius')}
      style={shelf ? { borderRadius: 'var(--shelf-radius-lg, 20px)' } : undefined}
    >
      {shelf ? (
        <>
          {/* The art the bar floats over: Glass lets it through. */}
          <span className="k-look-art k-look-art--b absolute inset-x-0 top-0 block h-16 opacity-60" />
          <div className="absolute inset-x-3 grid grid-cols-2" style={{ top: compact ? 52 : 60, gap }}>
            {[0, 1].map((i) => (
              <div key={i} className={cn('grid border bg-card', edge)} style={{ ...cardRadius, gap: compact ? 4 : 6, padding: compact ? 6 : 9 }}>
                <span className={cn('k-look-art block', i ? 'k-look-art--b' : 'k-look-art--a')} style={{ height: compact ? 30 : 40, borderRadius: 'var(--shelf-radius, 12px)' }} />
                <span className="block h-2 w-3/4 kryo-pill bg-foreground/80" />
                <span className={cn('block h-2 w-1/2 kryo-pill', quiet)} />
              </div>
            ))}
          </div>
          <div
            className={cn('absolute inset-x-6 top-3 flex h-9 items-center gap-2 border px-3 shadow-lg shadow-black/30', edge, glass ? 'bg-card/55 backdrop-blur-md' : 'bg-card')}
            style={{ borderRadius: 'var(--shelf-radius-pill, 9999px)' }}
          >
            <span className="block h-5 w-12 bg-primary" style={{ borderRadius: 'var(--shelf-radius-pill, 9999px)' }} />
            <span className={cn('block h-2 w-10 kryo-pill', quiet)} />
            <span className={cn('block h-2 w-8 kryo-pill', quiet)} />
          </div>
        </>
      ) : (
        <>
          <div className="absolute inset-x-0 top-0 flex h-7 items-center gap-1.5 border-b border-border bg-card px-2">
            <span className="kryo-square block h-1.5 w-3 bg-foreground" />
            {[10, 12, 9].map((w, i) => (
              <span key={i} className={cn('kryo-radius block h-3.5 px-1.5', i === 0 ? 'bg-primary' : '')} style={{ width: w * 2.4 }}>
                <span className={cn('mt-[5px] block h-1 w-full', i === 0 ? 'bg-primary-foreground/80' : 'bg-muted-foreground/70')} />
              </span>
            ))}
          </div>
          <div className="absolute bottom-0 left-0 top-7 grid w-16 content-start gap-2 border-r border-border bg-card/40 p-2">
            {[1, 0.7, 0.85, 0.6].map((w, i) => (
              <span key={i} className="kryo-square block h-1.5 bg-muted-foreground/70" style={{ width: `${w * 100}%` }} />
            ))}
          </div>
          <div className="absolute left-20 right-3 top-10 grid grid-cols-2 gap-2">
            {[0, 1].map((i) => (
              <div key={i} className="kryo-radius grid gap-1.5 border border-border bg-card p-2">
                <span className={cn('k-look-art kryo-radius block h-6', i ? 'k-look-art--b' : 'k-look-art--a')} />
                <span className="kryo-square block h-1.5 w-3/4 bg-foreground/80" />
                <span className="kryo-square block h-1.5 w-1/2 bg-muted-foreground/70" />
              </div>
            ))}
          </div>
        </>
      )}
    </div>
  )
}
