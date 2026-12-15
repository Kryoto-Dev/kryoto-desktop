import { useEffect, useState } from 'react'
import { Button, Card } from '@/ui'
import { Choice, ChoiceGroup } from '@/ui/Choice'
import { NewTag } from '@/ui/FeatureNotice'
import { Download } from '@/ui/pixel-icons'
import { chooseLook, LOOK_DEFAULTS, type LookOptions, type Theme } from '@/lib/settings'
import { TEXT_SIZES, useTextSize, ZOOM_MODIFIER } from '@/lib/text-size'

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
 * Design, mode, text size and Shelf's three options (Settings > Display &
 * sound), laid out as kryo.to's Settings > Appearance lays them out
 * (components/auth/appearance-section.tsx) and in its words: a heading, the
 * choices two to a row in one frame, and under Design the same live preview.
 * Each applies at once; the look goes to the account, so the site, the phone
 * and every other app follow (lib/settings.ts `chooseLook`). Signed out, it
 * stays on this PC. Mode adds Follow kryo.to, which only an app can offer.
 */
export function LookSection({ signedIn, theme, onTheme }: { signedIn: boolean; theme: Theme; onTheme: (theme: Theme) => void }) {
  const look = useShownLook()
  const [size, pickSize] = useTextSize()
  const pick = (patch: Partial<LookOptions>) => chooseLook(patch, look)
  // Density, contrast and transparency are drawn by the New design's stylesheet.
  const newOnly = look.design === 'classic' ? <span className="normal-case tracking-normal text-muted-foreground/70">(New design only)</span> : null
  return (
    <div className="grid gap-8">
      <div className="grid gap-3">
        <ChoiceGroup label="Design" anchor="design" tag={<NewTag id="shelf-design" />}>
          <Choice selected={look.design === 'shelf'} label="New" hint="The new Kryoto look. Default." onSelect={() => pick({ design: 'shelf' })} />
          <Choice selected={look.design === 'classic'} label="Classic" hint="How Kryoto looked before." onSelect={() => pick({ design: 'classic' })} />
        </ChoiceGroup>
        {/* Drawn with the window's own stylesheet, so every choice here shows in it at once. */}
        <LookPreview />
        <p className="text-[11px] text-muted-foreground">{signedIn ? 'Follows your kryo.to account to every app.' : 'Kept on this PC until you sign in.'}</p>
      </div>
      <ChoiceGroup label="Mode" anchor="desktop-theme">
        <Choice selected={theme === 'account'} label="Follow kryo.to" hint="The mode you picked on kryo.to, under Appearance." onSelect={() => onTheme('account')} />
        <Choice selected={theme === 'system'} label="System" onSelect={() => onTheme('system')} />
        <Choice selected={theme === 'light'} label="Light" onSelect={() => onTheme('light')} />
        <Choice selected={theme === 'dark'} label="Dark" onSelect={() => onTheme('dark')} />
      </ChoiceGroup>
      {size !== null ? (
        <div className="grid gap-2">
          <ChoiceGroup label="Text size" anchor="text-size">
            {TEXT_SIZES.map((v) => (
              <Choice key={v} selected={size === v} label={`${v}%`} hint={TEXT_SIZE_HINTS[v]} onSelect={() => pickSize(v)} />
            ))}
          </ChoiceGroup>
          <p className="text-[11px] leading-relaxed text-muted-foreground">
            Everything in Kryoto, the Store included. {ZOOM_MODIFIER} + and {ZOOM_MODIFIER} - change it anywhere, and {ZOOM_MODIFIER} 0 goes back to 100%.
          </p>
        </div>
      ) : null}
      <ChoiceGroup label="Density" anchor="density" tag={newOnly}>
        <Choice selected={look.density === 'comfortable'} label="Comfortable" hint="Room around everything. Default." onSelect={() => pick({ density: 'comfortable' })} />
        <Choice selected={look.density === 'compact'} label="Compact" hint="Tighter spacing and smaller cards. Buttons stay just as easy to press." onSelect={() => pick({ density: 'compact' })} />
      </ChoiceGroup>
      <ChoiceGroup label="Contrast" anchor="contrast" tag={newOnly}>
        <Choice selected={look.contrast === 'standard'} label="Standard" hint="Default." onSelect={() => pick({ contrast: 'standard' })} />
        <Choice selected={look.contrast === 'more'} label="More" hint="Stronger borders, clearer secondary text and a thicker focus ring." onSelect={() => pick({ contrast: 'more' })} />
      </ChoiceGroup>
      <ChoiceGroup label="Transparency" anchor="transparency" tag={newOnly}>
        <Choice selected={look.transparency === 'glass'} label="Glass" hint="Frosted bars over the page. Default." onSelect={() => pick({ transparency: 'glass' })} />
        <Choice selected={look.transparency === 'solid'} label="Solid" hint="Solid bars and backdrops. Also used when your system asks for less transparency." onSelect={() => pick({ transparency: 'solid' })} />
      </ChoiceGroup>
    </div>
  )
}

/** kryo.to's words for each size; 150% is Desktop's own, kept on this PC. */
const TEXT_SIZE_HINTS: Record<(typeof TEXT_SIZES)[number], string> = {
  90: 'Smaller.',
  100: 'Default.',
  112: 'Larger.',
  125: 'Largest.',
  150: 'For a screen across the room. Kept on this PC.',
}

/**
 * kryo.to's look preview (appearance-section.tsx `LookPreview`): a frosted
 * Browse pill over a striped page and two game cards with Download and
 * Wishlist, built from the app's own Card and Button and the window's live
 * variables, so design, mode, palette, corners, text size, density, contrast
 * and transparency all show in it the moment they change. Decoration: inert,
 * nothing in it can be pressed or reached with Tab.
 */
function LookPreview() {
  const games = [
    { title: 'Your next game', size: '12.4 GB' },
    { title: 'An old favourite', size: '3.1 GB' },
  ]
  return (
    <div
      aria-hidden
      inert
      className="k-look-preview kryo-radius overflow-hidden border border-border"
      style={{
        backgroundImage: 'repeating-linear-gradient(135deg, var(--muted) 0 10px, var(--background) 10px 20px)',
        padding: 'var(--shelf-pad-panel, 1rem)',
        display: 'grid',
        gap: 'var(--shelf-grid-gap, 1rem)',
      }}
    >
      <span
        className="kryo-pill inline-flex items-center gap-2 justify-self-start border border-border px-4 py-2 text-xs text-foreground"
        style={{
          background: 'var(--shelf-glass-bg, color-mix(in oklab, var(--card) 80%, transparent))',
          backdropFilter: 'var(--shelf-glass-filter, blur(12px))',
          WebkitBackdropFilter: 'var(--shelf-glass-filter, blur(12px))',
          boxShadow: 'var(--shelf-shadow-3, none)',
        }}
      >
        Browse
      </span>
      <div style={{ display: 'grid', gap: 'var(--shelf-grid-gap, 1rem)', gridTemplateColumns: 'repeat(auto-fill, minmax(min(100%, calc(var(--shelf-card-min, 11rem) + 3rem)), 1fr))' }}>
        {games.map((game) => (
          <Card key={game.title} className="grid min-w-0" style={{ padding: 'var(--shelf-pad-card, 0.75rem)', gap: 'var(--shelf-gap, 0.5rem)' }}>
            <span
              className="k-look-art kryo-radius block aspect-[16/9] w-full"
              style={{ background: 'linear-gradient(135deg, var(--muted), var(--accent))', borderRadius: 'var(--shelf-radius, var(--kryo-radius))' }}
            />
            <span className="block truncate text-sm font-bold text-foreground">{game.title}</span>
            <span className="block text-xs text-muted-foreground">
              Ready to play · <span className="tabular-nums">{game.size}</span>
            </span>
            <span className="flex flex-wrap items-center gap-2">
              <Button variant="primary" size="sm">
                <Download className="size-3" aria-hidden />
                Download
              </Button>
              <Button size="sm">Wishlist</Button>
            </span>
          </Card>
        ))}
      </div>
    </div>
  )
}
