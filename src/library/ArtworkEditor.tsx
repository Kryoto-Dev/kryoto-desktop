import { useEffect, useRef, useState } from 'react'
import { ImagePlus, Search } from '@/ui/pixel-icons'
import { Button, Section, inputCls } from '@/ui'
import { useT } from '@/i18n'
import { errorText, isTauri } from '@/lib/bridge'
import { pickPath } from '@/lib/pick'
import { artSrc } from '@/lib/art'
import { coverFor, fetchArtwork, heroFor, importArtwork, searchArtwork, titleKey, type Artwork, type ArtMatch } from '@/lib/game-artwork'
import { iconsFor } from '@/lib/game-icon'
import { cn } from '@/lib/utils'
import { Art } from '@/library/Art'

type Slot = 'customCover' | 'customHero' | 'customIcon'

const PICK_TITLE_KEY: Record<Slot, string> = {
  customCover: 'library.artwork.pickCover',
  customHero: 'library.artwork.pickBanner',
  customIcon: 'library.artwork.pickIcon',
}

/**
 * The three pictures a game has, each in its own shape. The icon is the square
 * one on the Library list; without one the list draws the cover, so that is
 * what its box shows until a picture is chosen.
 */
function slots(value: Artwork) {
  const [icon, ...iconFallback] = iconsFor(value)
  return [
    { slot: 'customCover', labelKey: 'library.artwork.cover', chooseKey: 'library.artwork.chooseCover', defaultKey: 'library.artwork.defaultCover', src: coverFor(value), fallback: [value.cover, value.header], shape: 'aspect-[2/3]' },
    { slot: 'customHero', labelKey: 'library.artwork.banner', chooseKey: 'library.artwork.chooseBanner', defaultKey: 'library.artwork.defaultBanner', src: heroFor(value), fallback: [value.hero, value.header, coverFor(value)], shape: 'aspect-[96/31]' },
    { slot: 'customIcon', labelKey: 'library.artwork.icon', chooseKey: 'library.artwork.chooseIcon', defaultKey: 'library.artwork.defaultIcon', src: icon, fallback: [...iconFallback, value.header], shape: 'aspect-square' },
  ] as const satisfies readonly { slot: Slot; labelKey: string; chooseKey: string; defaultKey: string; src: string | null | undefined; fallback: (string | null | undefined)[]; shape: string }[]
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
  useEffect(() => { setQuery(title); setMatches(null); setNote(null) }, [title])
  useEffect(() => { onBusy?.(busy) }, [busy, onBusy])
  useEffect(() => () => { active.current?.abort(); onBusy?.(false) }, [onBusy])

  async function useSteam(match: ArtMatch, signal?: AbortSignal) {
    const art = await fetchArtwork(match.appid, signal)
    signal?.throwIfAborted()
    onChange({ ...art, customCover: null, customHero: null, customIcon: null })
    setMatches(null)
    setNote(t('library.artwork.usingSteam', { title: match.title }))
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
      if (!results.length) setNote(t('library.artwork.noSteamMatch'))
    }
  }

  async function choose(slot: Slot) {
    // The file window first, outside `run`: busy only while the picture is
    // copied. Held across the window too, a window whose answer never came
    // left Choose picture greyed out for good (KB-0020, firesync).
    setError(null)
    let path: string | null
    try {
      path = await pickPath({ title: t(PICK_TITLE_KEY[slot]), extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'avif'] })
    } catch (e) {
      setError(t('library.artwork.fileWindowFailed', { error: errorText(e) }))
      return
    }
    if (!path) return
    const picked = path
    await run(async (signal) => {
      const uri = await importArtwork(picked)
      if (signal.aborted) return
      onChange({ [slot]: uri })
      setNote(t('library.artwork.copiedNote'))
    })
  }

  return (
    <Section title={t('library.artwork.title')} hint={t('library.artwork.hint')}>
      <div className="grid grid-cols-[7rem_1fr_7rem] items-start gap-4">
        {slots(value).map(({ slot, labelKey, chooseKey, defaultKey, src, fallback, shape }) => {
          const label = t(labelKey)
          return (
            <div key={slot} className="grid min-w-0 gap-2">
              <Art src={src} fallback={fallback} title={label} adult={adult} className={cn(shape, 'w-full object-cover')} />
              <span className="text-xs font-bold text-foreground">{label}</span>
              <Button size="sm" disabled={busy || !isTauri()} aria-label={t(chooseKey)} onClick={() => choose(slot)}>
                <ImagePlus className="size-3.5" /> {t('library.artwork.choosePicture')}
              </Button>
              {value[slot] ? <Button size="sm" variant="ghost" disabled={busy} onClick={() => onChange({ [slot]: null })}>{t(defaultKey)}</Button> : null}
            </div>
          )
        })}
      </div>
      <div className="flex gap-2">
        <input aria-label={t('library.artwork.searchLabel')} className={inputCls} value={query} maxLength={120} placeholder={t('library.artwork.searchPlaceholder')} disabled={busy} onChange={(e) => setQuery(e.target.value)} />
        <Button disabled={busy || query.trim().length < 2} onClick={() => run(find)}><Search className="size-3.5" /> {t('library.artwork.findArt')}</Button>
      </div>
      {matches?.length ? <ul className="grid gap-1">
        {matches.map((match) => <li key={match.appid}><button type="button" disabled={busy} onClick={() => void run((signal) => useSteam(match, signal))} className="kryo-radius flex w-full items-center gap-3 p-2 text-left text-xs text-foreground hover:bg-secondary disabled:opacity-40">
          {match.cover ? <img decoding="async" src={artSrc(match.cover) ?? undefined} alt="" className="h-10 w-20 object-cover blur-sm" /> : null}
          <span>{match.title}</span>
        </button></li>)}
      </ul> : null}
      {busy ? <p role="status" className="text-xs text-muted-foreground">{t('library.artwork.loading')}</p> : null}
      {note ? <p role="status" className="text-xs text-muted-foreground">{note}</p> : null}
      {error ? <p role="alert" className="text-xs text-destructive">{error}</p> : null}
      {!isTauri() ? <p className="text-xs text-muted-foreground">{t('library.artwork.desktopOnly')}</p> : null}
    </Section>
  )
}
