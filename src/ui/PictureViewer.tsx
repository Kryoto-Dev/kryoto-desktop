import { useEffect, useLayoutEffect, useReducer, useRef, useState, type CSSProperties, type MouseEvent, type PointerEvent, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { Busy } from '@/ui/Busy'
import { Button } from '@/ui'
import { Picture } from '@/ui/Picture'
import { containDialog, isTopDialog } from '@/ui/dialog-focus'
import { useLeave } from '@/ui/leave'
import { ChevronLeft, ChevronRight, Expand, RotateCcw, Shrink, X } from '@/ui/pixel-icons'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { isTauri } from '@/lib/bridge'
import { useT } from '@/i18n'
import { fitted, isReady, knownSize, letGo, namedSize, preload, realSize, type Size } from '@/lib/pictures'
import { cn } from '@/lib/utils'

/** One picture the viewer can show. */
export type ViewerPicture = {
  src: string
  /** What it shows: its alt text, and the line at the top. */
  alt: string
  /** The small copy already on the page, shown at once while `src` is fetched. */
  preview?: string | null
  /** Its real size, when known ahead. */
  width?: number | null
  height?: number | null
  /** Adult art: blurred until the reader shows it here, or shows adult art everywhere. */
  adult?: boolean
}

const BAR_BUTTON = 'kryo-pill grid size-9 shrink-0 place-items-center text-white/80 transition-colors hover:bg-white/15 hover:text-white/95 focus-visible:outline-2 focus-visible:outline-white/90 pointer-coarse:size-11'
const ARROW = 'kryo-pill absolute top-1/2 z-[1] grid size-10 -translate-y-1/2 place-items-center border border-white/25 bg-black/70 text-white/90 transition-colors hover:border-white/80 focus-visible:outline-2 focus-visible:outline-white/90 pointer-coarse:sr-only'

/**
 * The one way a picture opens big, in Kryoto Desktop and Kryoto Mobile (the
 * file is shared): a game's screenshots, the player's own, one on the account,
 * a picture in a chat or a comment, one about to be sent. As kryo.to's
 * components/ui/picture-viewer.tsx does it.
 *
 * It fills the window. The picture is fitted, never past its real size; a
 * press on it shows it 1:1 around the spot pressed, to pan with a finger, a
 * drag or the arrow keys, and another press fits it again. Several are stepped
 * through with a swipe, the arrows at the sides or the arrow keys. Escape (on
 * Android, Back: App.tsx follows `watchDialogs`), Close and the space around
 * the picture leave, and the focus goes back to what opened it.
 *
 * `preview`, the small copy the page already has, is there at once in the
 * place of the big one, which takes over when it is decoded without anything
 * moving; the ones either side are fetched ahead. One that does not load says
 * so, with Try again.
 *
 * Whoever opens it holds the index, so buttons in `footer` act on the one shown.
 */
export function PictureViewer({
  pictures,
  index,
  onIndex,
  onClose,
  title,
  footer,
}: {
  pictures: readonly ViewerPicture[]
  index: number
  onIndex?: (index: number) => void
  onClose: () => void
  /** The line at the top, when it is not what the picture shows. */
  title?: string
  /** Under the picture: what can be done with it. */
  footer?: ReactNode
}) {
  const t = useT()
  const overlay = useRef<HTMLDivElement>(null)
  const track = useRef<HTMLDivElement>(null)
  const pan = useRef<HTMLDivElement>(null)
  const close = useRef(onClose)
  close.current = onClose
  const [view, setView] = useState<Size>({ width: 0, height: 0 })
  const [zoom, setZoom] = useState(false)
  const [canZoom, setCanZoom] = useState(false)
  const [revealed, setRevealed] = useState(false)
  const showAdult = useShowAdult()
  const count = pictures.length
  const at = Math.min(Math.max(0, index), count - 1)
  const picture = pictures[at]
  const name = title ?? picture?.alt ?? ''

  useLayoutEffect(() => {
    if (!overlay.current) return
    return containDialog(overlay.current, overlay.current, () => close.current())
  }, [])
  useLeave(overlay)
  useEffect(() => letGo, [])

  useLayoutEffect(() => {
    const el = track.current
    if (!el) return
    const measure = () => setView((was) => (was.width === el.clientWidth && was.height === el.clientHeight ? was : { width: el.clientWidth, height: el.clientHeight }))
    measure()
    const watch = new ResizeObserver(measure)
    watch.observe(el)
    return () => watch.disconnect()
  }, [])

  // On the one shown: when it opens, on a step, and after the window or the list changed. A swipe is there already.
  const placed = useRef(0)
  useLayoutEffect(() => {
    const el = track.current
    if (!el || !view.width) return
    if (placed.current !== view.width || Math.round(el.scrollLeft / view.width) !== at) el.scrollLeft = at * view.width
    placed.current = view.width
  }, [at, view.width, count])

  const go = (to: number) => {
    setZoom(false)
    onIndex?.(to)
  }
  const step = (by: number) => count > 1 && go((at + by + count) % count)
  const keys = useRef((_: KeyboardEvent) => {})
  keys.current = (e) => {
    if (!isTopDialog(overlay.current) || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return
    const [x, y] = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key] ?? [0, 0]
    if (!x && !y) return
    if (zoom) pan.current?.scrollBy(x! * 80, y! * 80)
    else if (x) step(x)
    else return
    e.preventDefault()
  }
  useEffect(() => {
    const key = (e: KeyboardEvent) => keys.current(e)
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [])

  if (!picture) return null
  return createPortal(
    <div
      ref={overlay}
      role="dialog"
      aria-modal="true"
      aria-label={name}
      tabIndex={-1}
      // It hangs off the page that opened it: a press here is not one on that page's row or card.
      onClick={(e) => e.stopPropagation()}
      onContextMenu={(e) => {
        e.stopPropagation()
        if (isTauri()) e.preventDefault()
      }}
      // `no-drag`: over Desktop's title bar, whose empty parts move the window.
      className="k-viewer no-drag fixed inset-0 z-[500] flex flex-col bg-black/100 text-white/90 outline-none"
    >
      <header className="z-[2] flex shrink-0 items-center gap-2 px-3 pb-2 pt-[calc(var(--sat,0px)+0.5rem)] [@media(max-height:500px)]:absolute [@media(max-height:500px)]:inset-x-0 [@media(max-height:500px)]:top-0 [@media(max-height:500px)]:bg-gradient-to-b [@media(max-height:500px)]:from-black/80 [@media(max-height:500px)]:to-transparent">
        <p className="m-0 min-w-0 truncate pl-1 text-xs" title={name}>
          {name}
        </p>
        {count > 1 ? (
          <span dir="auto" aria-live="polite" className="shrink-0 text-xs tabular-nums text-white/60">
            {t('viewer.count', { at: at + 1, count })}
          </span>
        ) : null}
        <span className="grow" />
        {canZoom ? (
          <button type="button" onClick={() => setZoom((z) => !z)} aria-pressed={zoom} aria-label={zoom ? t('viewer.fitPicture') : t('viewer.showRealSize')} title={zoom ? t('viewer.fit') : t('viewer.realSize')} className={BAR_BUTTON}>
            {zoom ? <Shrink className="size-4" aria-hidden /> : <Expand className="size-4" aria-hidden />}
          </button>
        ) : null}
        <button type="button" onClick={onClose} aria-label={t('viewer.close')} title={t('viewer.close')} className={BAR_BUTTON}>
          <X className="size-5" aria-hidden />
        </button>
      </header>

      <div className="relative min-h-0 grow">
        <div
          ref={track}
          // Always this way round, also in a language read from the right: the arrows and the swipe say so.
          dir="ltr"
          onScroll={(e) => {
            const el = e.currentTarget
            const i = Math.round(el.scrollLeft / Math.max(el.clientWidth, 1))
            // Only a swipe: a window changing its width scrolls too, and is put right above.
            if (i !== at && el.clientWidth === placed.current && pictures[i]) go(i)
          }}
          className={cn('absolute inset-0 flex snap-x snap-mandatory overscroll-contain [scrollbar-width:none] [&::-webkit-scrollbar]:hidden', zoom ? 'overflow-hidden' : 'overflow-x-auto overflow-y-hidden')}
        >
          {pictures.map((p, i) => (
            <div key={`${i}:${p.src.slice(0, 300)}`} inert={i !== at} className="relative h-full w-full shrink-0 snap-center snap-always">
              {Math.abs(i - at) <= 1 && view.width ? (
                <Slide
                  picture={p}
                  view={view}
                  shown={i === at}
                  zoom={zoom && i === at}
                  onZoom={setZoom}
                  onCanZoom={setCanZoom}
                  blurred={!!p.adult && !showAdult && !revealed}
                  onReveal={() => {
                    setRevealed(true)
                    // The button goes: the keyboard stays in the viewer.
                    overlay.current?.focus()
                  }}
                  onClose={onClose}
                  pan={pan}
                />
              ) : null}
            </div>
          ))}
        </div>
        {count > 1 ? (
          <>
            <button type="button" aria-label={t('viewer.previousPicture')} title={t('viewer.previous')} onClick={() => step(-1)} className={cn(ARROW, 'left-3')}>
              <ChevronLeft className="size-5" aria-hidden />
            </button>
            <button type="button" aria-label={t('viewer.nextPicture')} title={t('viewer.next')} onClick={() => step(1)} className={cn(ARROW, 'right-3')}>
              <ChevronRight className="size-5" aria-hidden />
            </button>
          </>
        ) : null}
      </div>

      <footer className="flex shrink-0 justify-center px-3 pb-[calc(var(--sab,0px)+0.75rem)] pt-2 empty:pt-0">
        {footer ? <div className="kryo-radius flex w-full max-w-3xl flex-wrap items-center gap-2 border border-border bg-card px-3 py-2 text-foreground">{footer}</div> : null}
      </footer>
    </div>,
    document.body,
  )
}

function Slide({
  picture,
  view,
  shown,
  zoom,
  onZoom,
  onCanZoom,
  blurred,
  onReveal,
  onClose,
  pan,
}: {
  picture: ViewerPicture
  view: Size
  shown: boolean
  zoom: boolean
  onZoom: (on: boolean) => void
  onCanZoom: (can: boolean) => void
  blurred: boolean
  onReveal: () => void
  onClose: () => void
  pan: React.RefObject<HTMLDivElement | null>
}) {
  const t = useT()
  const { src, preview } = picture
  const [, repaint] = useReducer((n: number) => n + 1, 0)
  const [failed, setFailed] = useState(false)
  const [tries, setTries] = useState(0)
  const [noPreview, setNoPreview] = useState(false)
  const [learnt, setLearnt] = useState<Size | null>(null)

  useEffect(() => {
    let live = true
    void preload(src, shown ? 'high' : 'low').then((ok) => {
      if (!live) return
      if (!ok) setFailed(true)
      repaint()
    })
    return () => {
      live = false
    }
    // Not `shown`: it is asked for once, and again on Try again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [src, tries])

  const whole = isReady(src)
  const draw = whole ? src : preview && !noPreview ? preview : null
  const size = picture.width && picture.height ? { width: picture.width, height: picture.height } : (knownSize(src) ?? namedSize(src) ?? learnt)
  // Not known yet: the whole room, the picture as large as it goes in it.
  const fit = size ? fitted(size, view) : view
  const real = size && !blurred && !failed ? realSize(size, fit, window.devicePixelRatio || 1) : null

  const can = !!real
  useEffect(() => {
    if (shown) onCanZoom(can)
  }, [shown, can, onCanZoom])

  /** The spot pressed, kept where it is when the picture grows. Without one, its middle. */
  const spot = useRef<{ fx: number; fy: number; x: number; y: number } | null>(null)
  const big = zoom && real ? real : null
  useLayoutEffect(() => {
    const el = pan.current
    if (!big || !el) return
    const a = spot.current ?? { fx: 0.5, fy: 0.5, x: view.width / 2, y: view.height / 2 }
    spot.current = null
    el.scrollLeft = a.fx * big.width - a.x
    el.scrollTop = a.fy * big.height - a.y
    // Once as it grows, not again when the window changes under it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [!!big])

  /** A drag with the mouse, which is not a press. */
  const drag = useRef<{ x: number; y: number; left: number; top: number } | null>(null)
  const dragged = useRef(false)
  const down = (e: PointerEvent<HTMLDivElement>) => {
    dragged.current = false
    if (big && e.pointerType === 'mouse' && e.button === 0) drag.current = { x: e.clientX, y: e.clientY, left: e.currentTarget.scrollLeft, top: e.currentTarget.scrollTop }
  }
  const move = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current
    if (!d) return
    if (!(e.buttons & 1)) return void (drag.current = null)
    if (!dragged.current && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 4) return
    dragged.current = true
    e.currentTarget.scrollLeft = d.left - (e.clientX - d.x)
    e.currentTarget.scrollTop = d.top - (e.clientY - d.y)
  }
  const press = (e: MouseEvent<HTMLButtonElement>) => {
    if (dragged.current) return void (dragged.current = false)
    if (!big && e.detail > 0) {
      const box = e.currentTarget.getBoundingClientRect()
      const room = pan.current?.getBoundingClientRect() ?? { left: 0, top: 0 }
      spot.current = { fx: (e.clientX - box.left) / box.width, fy: (e.clientY - box.top) / box.height, x: e.clientX - room.left, y: e.clientY - room.top }
    }
    onZoom(!big)
  }
  // The space around the picture, not the picture.
  const outside = (e: MouseEvent) => {
    if (e.target !== e.currentTarget || dragged.current) return void (dragged.current = false)
    onClose()
  }

  if (failed) {
    return (
      <div className="absolute inset-0 grid place-items-center p-6" onClick={outside}>
        <div role="status" className="grid justify-items-center gap-3 text-center text-sm">
          {t('viewer.failed')}
          <button
            type="button"
            onClick={() => {
              setFailed(false)
              setNoPreview(false)
              setTries((n) => n + 1)
            }}
            className="kryo-pill inline-flex h-9 items-center gap-2 border border-white/40 px-4 text-xs transition-colors hover:border-white/90 focus-visible:outline-2 focus-visible:outline-white/90"
          >
            <RotateCcw className="size-3.5" aria-hidden />
            {t('viewer.tryAgain')}
          </button>
        </div>
      </div>
    )
  }

  const image = draw ? (
    <img
      src={draw}
      alt={picture.alt}
      draggable={false}
      onError={() => (whole ? setFailed(true) : setNoPreview(true))}
      onLoad={(e) => whole && !size && setLearnt({ width: e.currentTarget.naturalWidth, height: e.currentTarget.naturalHeight })}
      className={cn('block size-full max-w-none object-contain', blurred && adultBlur(true, false))}
    />
  ) : null
  const box: CSSProperties = big ?? fit
  return (
    <div
      ref={shown ? pan : undefined}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={() => (drag.current = null)}
      className={cn('absolute inset-0', big ? 'overflow-auto overscroll-contain' : 'overflow-hidden')}
    >
      <div className="grid place-items-center" style={{ width: Math.max(box.width as number, view.width), height: Math.max(box.height as number, view.height) }} onClick={outside}>
        {real ? (
          <button
            type="button"
            onClick={press}
            aria-pressed={!!big}
            aria-label={`${picture.alt}. ${big ? t('viewer.fitPicture') : t('viewer.showRealSize')}`}
            style={box}
            className={cn('kryo-square relative block overflow-hidden focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-white/90', big ? 'cursor-grab active:cursor-grabbing' : 'cursor-zoom-in')}
          >
            {image}
          </button>
        ) : (
          <div style={box} className="relative overflow-hidden">
            {image}
          </div>
        )}
      </div>
      {!whole ? (
        // A beat later, so one that is nearly here never flashes it.
        <span className={cn('pointer-events-none absolute grid', draw ? 'right-4 top-4' : 'inset-0 place-items-center')} style={{ animation: 'kryo-fade 150ms ease-out 300ms both' }}>
          <Busy className="size-5" />
        </span>
      ) : null}
      {blurred ? (
        <span className="absolute inset-0 grid place-items-center">
          <Button size="sm" variant="primary" onClick={onReveal}>
            {t('viewer.showAdult')}
          </Button>
        </span>
      ) : null}
    </div>
  )
}

/**
 * A picture on a page that opens in the viewer: the picture in its box, and
 * over it (beside it for a screen reader, never around it) the button that
 * opens it. So one that did not load can have its own Try again, and there is
 * nothing to open until it has.
 */
export function PictureThumb({
  src,
  or,
  label,
  title,
  onOpen,
  onSize,
  blur,
  lazy = true,
  retry = true,
  cells,
  fallback,
  className,
  imgClassName,
  style,
  children,
}: {
  /** The small copy. */
  src: string | null | undefined
  /** The picture as it was given, for when there is no small copy after all. */
  or?: string | null
  /** What the press does: "Open screenshot 2 of 8". */
  label: string
  title?: string
  onOpen: () => void
  onSize?: (width: number, height: number) => void
  blur?: string
  lazy?: boolean
  /** Off where the box is too small to hold Try again. */
  retry?: boolean
  cells?: boolean
  fallback?: ReactNode
  className?: string
  imgClassName?: string
  style?: CSSProperties
  /** Over the picture ("+8"), under the press. */
  children?: ReactNode
}) {
  const [failed, setFailed] = useState(!src)
  return (
    <span className={cn('group relative block overflow-hidden', !failed && 'kryo-press', className)} style={style}>
      <Picture src={src} or={or} lazy={lazy} retry={retry} blur={blur} cells={cells} fallback={fallback} onState={(s) => setFailed(s === 'failed')} onSize={onSize} className="size-full bg-transparent" imgClassName={cn('transition-transform duration-150 motion-safe:group-hover:scale-[1.03]', imgClassName)} />
      {children}
      {failed ? null : (
        <button
          type="button"
          onClick={onOpen}
          aria-label={label}
          title={title}
          className="kryo-radius absolute inset-0 cursor-zoom-in border border-transparent transition-colors group-hover:border-foreground focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
        />
      )}
    </span>
  )
}
