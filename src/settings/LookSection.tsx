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
      <Section title="Design" anchor="design" hint={`New is Kryoto Shelf: soft, round and image-first, with the games as the colour. Classic is Kryoto as it was. ${synced}`}>
        <Segmented
          label="Design"
          value={look.design}
          options={[
            { value: 'shelf', label: 'New' },
            { value: 'classic', label: 'Classic' },
          ]}
          onChange={(design) => pick({ design })}
        />
        <LookPreview />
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
 * A small picture of the look as chosen, drawn with the live variables: a
 * frosted bar over two cards. It changes with every option above, and with
 * the theme, palette and corners.
 */
function LookPreview() {
  return (
    <div aria-hidden className="k-look-preview kryo-radius relative h-44 w-full max-w-md overflow-hidden border border-border bg-background">
      <div className="absolute inset-x-3 top-3 grid grid-cols-2 gap-3 pt-12">
        {[0, 1].map((i) => (
          <div key={i} className="k-card kryo-radius grid gap-1.5 border border-border bg-card p-2.5">
            <span className={cn('k-look-art kryo-radius block h-8', i ? 'k-look-art--b' : 'k-look-art--a')} />
            <span className="block h-2 w-3/4 kryo-pill bg-foreground/80" />
            <span className="block h-2 w-1/2 kryo-pill bg-muted-foreground/70" />
          </div>
        ))}
      </div>
      <div className="k-dock kryo-pill absolute inset-x-6 top-3 flex h-9 items-center gap-2 border border-border px-3">
        <span className="kryo-pill block h-5 w-12 bg-primary" />
        <span className="block h-2 w-10 kryo-pill bg-muted-foreground/70" />
        <span className="block h-2 w-8 kryo-pill bg-muted-foreground/70" />
      </div>
    </div>
  )
}
