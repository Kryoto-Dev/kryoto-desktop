import { useEffect, useRef, useState } from 'react'
import { ImagePlus, Search } from '@/ui/pixel-icons'
import { Button, Section, inputCls } from '@/ui'
import { errorText, isTauri } from '@/lib/bridge'
import { pickPath } from '@/lib/pick'
import { artSrc } from '@/lib/art'
import { bannerLogo, coverFor, fetchArtwork, heroFor, importArtwork, searchArtwork, titleKey, type Artwork, type ArtMatch } from '@/lib/game-artwork'
import { iconsFor } from '@/lib/game-icon'
import { cn } from '@/lib/utils'
import { Art } from '@/library/Art'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { Picture, TitleCard } from '@/ui/Picture'
import { useT } from '@/i18n'

type Slot = 'customCover' | 'customHero' | 'customIcon' | 'customLogo'

/** Message keys. */
const PICK_TITLE: Record<Slot, string> = {
  customCover: 'game.artwork.chooseACoverPicture',
  customHero: 'game.artwork.chooseABannerPicture',
  customIcon: 'game.artwork.chooseAnIconPicture',
  customLogo: 'game.artwork.chooseALogoPicture',
}

/**
 * The pictures a game has, each in its own shape. The icon is the square
 * one on the Library list; without one the list draws the cover, so that is
 * what its box shows until a picture is chosen. The logo is drawn over the
 * banner on the game's page, so its box sits under the banner's.
 */
function slots(value: Artwork) {
  const [icon, ...iconFallback] = iconsFor(value)
  return [
    { slot: 'customCover', label: 'game.artwork.cover', choose: 'game.artwork.chooseCover', useDefault: 'game.artwork.defaultCover', src: coverFor(value), fallback: [value.cover, value.header], shape: 'aspect-[2/3]' },
    { slot: 'customHero', label: 'game.artwork.banner', choose: 'game.artwork.chooseBanner', useDefault: 'game.artwork.defaultBanner', src: heroFor(value), fallback: [value.hero, value.header, coverFor(value)], shape: 'aspect-[96/31]' },
    { slot: 'customIcon', label: 'game.artwork.icon', choose: 'game.artwork.chooseIcon', useDefault: 'game.artwork.defaultIcon', src: icon, fallback: [...iconFallback, value.header], shape: 'aspect-square' },
    { slot: 'customLogo', label: 'game.artwork.logo', choose: 'game.artwork.chooseLogo', useDefault: 'game.artwork.defaultLogo', src: bannerLogo(value, value.logo), fallback: [], shape: 'aspect-[96/31]' },
  ] as const satisfies readonly { slot: Slot; label: string; choose: string; useDefault: string; src: string | null | undefined; fallback: (string | null | undefined)[]; shape: string }[]
}

export function ArtworkEditor({ title, value, adult = false, onChange, onBusy }: {
  title: string
  value: Artwork
  adult?: boolean
  onChange: (art: Partial<Artwork>) => void
  onBusy?: (busy: boolean) => void
}) {
  const t = useT()
  const [query, setQuery] = useState(title)
  const [matches, setMatches] = useState<ArtMatch[] | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [note, setNote] = useState<string | null>(null)
  const active = useRef<AbortController | null>(null)
  const showAdult = useShowAdult()
  useEffect(() => { setQuery(title); setMatches(null); setNote(null) }, [title])
  useEffect(() => { onBusy?.(busy) }, [busy, onBusy])
  useEffect(() => () => { active.current?.abort(); onBusy?.(false) }, [onBusy])

  async function useSteam(match: ArtMatch, signal?: AbortSignal) {
    const art = await fetchArtwork(match.appid, signal)
    signal?.throwIfAborted()
    onChange({ ...art, customCover: null, customHero: null, customIcon: null, customLogo: null })
    setMatches(null)
    setNote(t('game.artwork.usingSteamArtworkForTitle', { title: match.title }))
  }

  async function run(work: (signal: AbortSignal) => Promise<void>) {
    active.current?.abort()
    const controller = new AbortController()
    active.current = controller
    setBusy(true); setError(null); setNote(null)
    try { await work(controller.signal) }
    catch (e) { if (!controller.signal.aborted) setError(errorText(e)) }
    finally { if (!controller.signal.aborted) setBusy(false) }
  }

  async function find(signal: AbortSignal) {
    const results = await searchArtwork(query, signal)
    const exact = results.filter((m) => titleKey(m.title) === titleKey(query))
    const match = exact.length === 1 ? exact[0] : undefined
    if (match) await useSteam(match, signal)
    else {
      setMatches(results)
      if (!results.length) setNote(t('game.artwork.noMatch'))
    }
  }

  async function choose(slot: Slot) {
    // The file window first, outside `run`: busy only while the picture is
    // copied. Held across the window too, a window whose answer never came
    // left Choose picture greyed out for good (KB-0020, firesync).
    setError(null)
    let path: string | null
    try {
      path = await pickPath({ title: t(PICK_TITLE[slot]), extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'avif'] })
    } catch (e) {
      setError(t('game.artwork.windowFailed', { reason: errorText(e) }))
      return
    }
    if (!path) return
    const picked = path
    await run(async (signal) => {
      const uri = await importArtwork(picked)
      if (signal.aborted) return
      onChange({ [slot]: uri })
      setNote(t('game.artwork.copied'))
    })
  }

  return (
    <Section title={t('game.properties.artwork')} hint={t('game.artwork.hint')}>
      <div className="grid grid-cols-[7rem_1fr_7rem] items-start gap-4">
        {slots(value).map(({ slot, label, choose: chooseLabel, useDefault, src, fallback, shape }) => (
          <div key={slot} className={cn('grid min-w-0 gap-2', slot === 'customLogo' && 'col-start-2')}>
            <Art src={src} fallback={fallback} title={t(label)} adult={adult} className={cn(shape, 'w-full', slot === 'customLogo' ? 'object-contain' : 'object-cover')} />
            <span className="text-xs font-bold text-foreground">{t(label)}</span>
            <Button size="sm" disabled={busy || !isTauri()} aria-label={t(chooseLabel)} onClick={() => choose(slot)}>
              <ImagePlus className="size-3.5" /> {t('game.artwork.choosePicture')}
            </Button>
            {value[slot] ? <Button size="sm" variant="ghost" disabled={busy} onClick={() => onChange({ [slot]: null })}>{t(useDefault)}</Button> : null}
          </div>
        ))}
      </div>
      <div className="flex gap-2">
        <input aria-label={t('game.artwork.gameNameForSteamArtwork')} className={inputCls} value={query} maxLength={120} placeholder={t('game.artwork.gameNameOnSteam')} disabled={busy} onChange={(e) => setQuery(e.target.value)} />
        <Button disabled={busy || query.trim().length < 2} onClick={() => run(find)}><Search className="size-3.5" /> {t('game.artwork.findArt')}</Button>
      </div>
      {matches?.length ? <ul className="grid gap-1">
        {matches.map((match) => <li key={match.appid}><button type="button" disabled={busy} onClick={() => void run((signal) => useSteam(match, signal))} className="kryo-radius flex w-full items-center gap-3 p-2 text-left text-xs text-foreground hover:bg-secondary disabled:opacity-40">
          {/* Steam says nothing about adult art: a match is blurred when the game it is for is. */}
          <Picture
            src={artSrc(match.cover)}
            blur={adultBlur(adult, showAdult)}
            cells={false}
            className="h-10 w-20 shrink-0"
            // No cover: the game's title set in the box, never an empty one.
            fallback={
              <TitleCard title={match.title} />
            }
          />
          <span>{match.title}</span>
        </button></li>)}
      </ul> : null}
      {busy ? <p role="status" className="text-xs text-muted-foreground">{t('game.artwork.loadingArtwork')}</p> : null}
      {note ? <p role="status" className="text-xs text-muted-foreground">{note}</p> : null}
      {error ? <p role="alert" className="text-xs text-destructive">{error}</p> : null}
      {!isTauri() ? <p className="text-xs text-muted-foreground">{t('game.artwork.desktopOnly')}</p> : null}
    </Section>
  )
}
