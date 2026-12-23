import { useEffect, useRef, useState } from 'react'
import { REVEAL_MS, SplashScene } from '@/boot/SplashScene'
import { reducedMotion } from '@/lib/motion'
import { play } from '@/lib/sound'
import { useT } from '@/i18n'

/**
 * Big Picture's opening: Kryoto Desktop's own start screen (SplashScene, the
 * same one Kryoto Mobile opens with), full screen. The logo's icon builds
 * itself, BIG PICTURE comes in under it where the start box names the app, the
 * icon unfolds into the word, and it breaks up into the library. Any button,
 * key or click skips it; with reduced motion it moves straight on.
 */

/** How long it holds once the icon stands (the word is whole 1.4 s in), then the steps it breaks up in. */
const HOLD_MS = 1600
const STEP_MS = 67
/** What is left of it at each step: three, two, then one of every four blocks. */
const BREAKS = [
  'conic-gradient(#000 75%, transparent 0)',
  'conic-gradient(#000 25%, transparent 0 50%, #000 0 75%, transparent 0)',
  'conic-gradient(#000 25%, transparent 0)',
]
/** Where the sound's chord sits (sound-recipes.ts, `bpIntro`). */
const CHORD_AT_MS = 900

export function BigPictureIntro({ onDone }: { onDone: () => void }) {
  const t = useT()
  const [lit, setLit] = useState(false)
  const [gone, setGone] = useState(0)
  const done = useRef(false)
  const finish = useRef(() => {})
  finish.current = () => {
    if (done.current) return
    done.current = true
    onDone()
  }
  // Where BIG PICTURE goes, from where the scene says the mark ends: it follows
  // the window, which is still growing as Big Picture opens.
  const [label, setLabel] = useState(0)

  useEffect(() => {
    if (reducedMotion()) {
      finish.current()
      return
    }
    // The chord lands as the icon stands complete.
    const sound = window.setTimeout(() => play('bpIntro', { bigPicture: true }), REVEAL_MS - CHORD_AT_MS)
    const skip = () => finish.current()
    window.addEventListener('keydown', skip, { capture: true, once: true })
    window.addEventListener('pointerdown', skip, { capture: true, once: true })
    window.addEventListener('kryo-pad-back', skip, { once: true })
    window.addEventListener('kryo-pad-confirm', skip, { once: true })
    // A hidden window gets no frames: never wait on them past this.
    const fallback = window.setTimeout(skip, REVEAL_MS + 1500 + HOLD_MS)
    return () => {
      window.clearTimeout(sound)
      window.clearTimeout(fallback)
      window.removeEventListener('keydown', skip, { capture: true })
      window.removeEventListener('pointerdown', skip, { capture: true })
      window.removeEventListener('kryo-pad-back', skip)
      window.removeEventListener('kryo-pad-confirm', skip)
    }
  }, [])

  useEffect(() => {
    if (!lit) return
    const steps = BREAKS.map((_, i) => window.setTimeout(() => setGone(i + 1), HOLD_MS + i * STEP_MS))
    steps.push(window.setTimeout(() => finish.current(), HOLD_MS + BREAKS.length * STEP_MS))
    return () => steps.forEach((id) => window.clearTimeout(id))
  }, [lit])

  return (
    <div
      aria-hidden
      className="kryo-night pointer-events-auto fixed inset-0 z-[660] bg-black text-foreground"
      style={gone ? { maskImage: BREAKS[gone - 1], maskSize: '16px 16px' } : undefined}
    >
      <SplashScene brisk fit={0.85} onMark={(bottom, cell) => setLabel(bottom + cell * 14)} onRevealed={() => setLit(true)} />
      {lit ? (
        <p
          className="kryo-in pointer-events-none absolute inset-x-0 pl-[0.6em] text-center text-sm font-bold uppercase tracking-[0.6em] text-foreground"
          style={{ top: label }}
        >
          {t('bigpicture.title')}
        </p>
      ) : null}
    </div>
  )
}
