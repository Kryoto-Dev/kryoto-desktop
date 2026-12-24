import { useEffect, useState } from 'react'
import { Button, Card } from '@/ui'
import { Choice, ChoiceGroup } from '@/ui/Choice'
import { NewTag } from '@/ui/FeatureNotice'
import { Download } from '@/ui/pixel-icons'
import { chooseLook, LOOK_DEFAULTS, type LookOptions, type Theme } from '@/lib/settings'
import { TEXT_SIZES, useTextSize, ZOOM_MODIFIER } from '@/lib/text-size'
import { useT } from '@/i18n'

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
  const t = useT()
  const look = useShownLook()
  const [size, pickSize] = useTextSize()
  const pick = (patch: Partial<LookOptions>) => chooseLook(patch, look)
  // Density and contrast are drawn by the New design's stylesheet.
  const newOnly = look.design === 'classic' ? <span className="normal-case tracking-normal text-muted-foreground/70">{t('settings.look.newOnly')}</span> : null
  return (
    <div className="grid gap-8">
      <div className="grid gap-3">
        <ChoiceGroup label={t('settings.look.design')} anchor="design" tag={<NewTag id="shelf-design" />}>
          <Choice selected={look.design === 'shelf'} label={t('settings.look.designNew')} hint={t('settings.look.theNewKryotoLookDefault')} onSelect={() => pick({ design: 'shelf' })} />
          <Choice selected={look.design === 'classic'} label={t('settings.look.classic')} hint={t('settings.look.howKryotoLookedBefore')} onSelect={() => pick({ design: 'classic' })} />
        </ChoiceGroup>
        {/* Drawn with the window's own stylesheet, so every choice here shows in it at once. */}
        <LookPreview />
        <p className="text-[11px] text-muted-foreground">{signedIn ? t('settings.look.followsAccount') : t('settings.look.keptHere')}</p>
      </div>
      <ChoiceGroup label={t('settings.look.mode')} anchor="desktop-theme">
        <Choice selected={theme === 'account'} label={t('settings.language.followSite')} hint={t('settings.look.followHint')} onSelect={() => onTheme('account')} />
        <Choice selected={theme === 'system'} label={t('settings.look.system')} onSelect={() => onTheme('system')} />
        <Choice selected={theme === 'light'} label={t('settings.look.light')} onSelect={() => onTheme('light')} />
        <Choice selected={theme === 'dark'} label={t('settings.look.dark')} onSelect={() => onTheme('dark')} />
      </ChoiceGroup>
      {size !== null ? (
        <div className="grid gap-2">
          <ChoiceGroup label={t('settings.look.textSize')} anchor="text-size">
            {TEXT_SIZES.map((v) => (
              <Choice key={v} selected={size === v} label={`${v}%`} hint={t(TEXT_SIZE_HINTS[v])} onSelect={() => pickSize(v)} />
            ))}
          </ChoiceGroup>
          <p className="text-[11px] leading-relaxed text-muted-foreground">
            {t('settings.look.textSizeHint', { key: ZOOM_MODIFIER })}
          </p>
        </div>
      ) : null}
      <ChoiceGroup label={t('settings.look.density')} anchor="density" tag={newOnly}>
        <Choice selected={look.density === 'comfortable'} label={t('settings.look.comfortable')} hint={t('settings.look.roomAroundEverythingDefault')} onSelect={() => pick({ density: 'comfortable' })} />
        <Choice selected={look.density === 'compact'} label={t('settings.look.compact')} hint={t('settings.look.compactHint')} onSelect={() => pick({ density: 'compact' })} />
      </ChoiceGroup>
      <ChoiceGroup label={t('settings.look.contrast')} anchor="contrast" tag={newOnly}>
        <Choice selected={look.contrast === 'standard'} label={t('settings.look.standard')} hint={t('settings.look.default')} onSelect={() => pick({ contrast: 'standard' })} />
        <Choice selected={look.contrast === 'more'} label={t('settings.look.contrastMore')} hint={t('settings.look.contrastMoreHint')} onSelect={() => pick({ contrast: 'more' })} />
      </ChoiceGroup>
    </div>
  )
}

/** kryo.to's words for each size, as message keys; 150% is Desktop's own, kept on this PC. */
const TEXT_SIZE_HINTS: Record<(typeof TEXT_SIZES)[number], string> = {
  90: 'settings.look.smaller',
  100: 'settings.look.default',
  112: 'settings.look.larger',
  125: 'settings.look.largest',
  150: 'settings.look.acrossRoom',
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
  const t = useT()
  const games = [
    { title: t('settings.look.yourNextGame'), size: '12.4 GB' },
    { title: t('settings.look.anOldFavourite'), size: '3.1 GB' },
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
          background: 'var(--shelf-glass-bg, var(--card))',
          boxShadow: 'var(--shelf-shadow-3, none)',
        }}
      >
        {t('shell.menu.browse')}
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
              {t('settings.look.readyToPlay')} · <span className="tabular-nums">{game.size}</span>
            </span>
            <span className="flex flex-wrap items-center gap-2">
              <Button variant="primary" size="sm">
                <Download className="size-3" aria-hidden />
                {t('settings.look.download')}
              </Button>
              <Button size="sm">{t('settings.look.wishlist')}</Button>
            </span>
          </Card>
        ))}
      </div>
    </div>
  )
}
