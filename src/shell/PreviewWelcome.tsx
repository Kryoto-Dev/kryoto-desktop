import { useEffect, useState } from 'react'
import { FlaskConical, MessageSquarePlus } from '@/ui/pixel-icons'
import { Button, Modal } from '@/ui'
import { cn } from '@/lib/utils'
import { call, isTauri } from '@/lib/bridge'
import { IS_PREVIEW_BUILD } from '@/lib/endpoint'
import { RichText } from '@/rich/RichText'

/**
 * Kryoto Desktop Preview says what it is (owner, 2026-12-04): a "Preview" pill
 * beside the K// mark, a welcome shown once per install and once more when a
 * new preview round starts, and the same words from the pill and the K// menu
 * ("About the Preview"). Preview builds only (`IS_PREVIEW_BUILD`).
 */

/** The round the account is in (src-tauri preview_report.rs `preview_round`). */
export type PreviewRound = {
  id: string
  slug: string | null
  title: string | null
  /** What to test, as staff wrote it in Admin > Preview (rich text; `/app/...` links go to places in the app). */
  body?: string | null
  rewardKryos: number | null
  endsAt: string | null
}

const SEEN_KEY = 'kryoto.preview-welcome'

/** A short fingerprint of what to test, so new words show the welcome again. */
function wordsKey(text: string): string {
  let h = 5381
  for (let i = 0; i < text.length; i++) h = ((h << 5) + h + text.charCodeAt(i)) | 0
  return (h >>> 0).toString(36)
}

/**
 * What the welcome was last shown for: the round and what it asks to test,
 * else the app's minor version. Staff changing "What to test" mid-round shows
 * it once more, so testers see what is new (owner, 2026-12-05).
 */
export function welcomeKey(round: PreviewRound | null, version: string): string {
  if (!round?.id) return `version:${version.split('.').slice(0, 2).join('.')}`
  const words = round.body?.trim()
  return words ? `round:${round.id}:${wordsKey(words)}` : `round:${round.id}`
}

/** How often a running app asks again, so a new round or new words reach it without a restart. */
const ASK_EVERY_MS = 20 * 60_000

function seen(): string | null {
  try {
    return localStorage.getItem(SEEN_KEY)
  } catch {
    return null
  }
}

function markSeen(key: string) {
  try {
    localStorage.setItem(SEEN_KEY, key)
  } catch {
    /* only a reminder */
  }
}

/**
 * The round, once asked, and whether the welcome is due now. Signed out the
 * round cannot be read and the welcome goes by the version; asked again when
 * the account changes.
 */
export function usePreviewRound(signedIn: boolean) {
  const [round, setRound] = useState<PreviewRound | null>(null)
  const [due, setDue] = useState(false)
  useEffect(() => {
    if (!IS_PREVIEW_BUILD || !isTauri()) return
    let live = true
    const ask = (first: boolean) =>
      void call<PreviewRound | null>('preview_round')
        .catch(() => undefined)
        .then((r) => {
          // A failed ask later on keeps what was shown; only the first decides without a round.
          if (!live || (r === undefined && !first)) return
          setRound(r ?? null)
          setDue(seen() !== welcomeKey(r ?? null, __APP_VERSION__))
        })
    ask(true)
    const timer = window.setInterval(() => ask(false), ASK_EVERY_MS)
    return () => {
      live = false
      window.clearInterval(timer)
    }
  }, [signedIn])
  const dismiss = () => {
    markSeen(welcomeKey(round, __APP_VERSION__))
    setDue(false)
  }
  return { round, due, dismiss }
}

/** The Report button as it looks in the top right, drawn, not pressable. */
function ReportLook() {
  return (
    <span aria-hidden className="kryo-pill inline-flex h-7 items-center gap-1.5 border border-border px-2.5 text-[10px] uppercase tracking-wider text-foreground">
      <MessageSquarePlus className="size-3.5" />
      Report
    </span>
  )
}

/** "Friday 12 December at 18:00 UTC", as preview.kryo.to says when a round ends. */
export function roundEnds(iso: string | null | undefined): string | null {
  if (!iso) return null
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return null
  const day = d.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'UTC' })
  const time = d.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false, timeZone: 'UTC' })
  return `${day} at ${time} UTC`
}

/**
 * What the Preview is and how to help: preview.kryo.to's welcome, word for
 * word where it says the same (the site's "page" is the app's "window"),
 * with the lines only the app needs.
 */
export function PreviewAbout({ round, onClose, onWhatToTest, onWhatsNew }: { round: PreviewRound | null; onClose: () => void; onWhatToTest: () => void; onWhatsNew: () => void }) {
  const reward = typeof round?.rewardKryos === 'number' && round.rewardKryos > 0 ? round.rewardKryos : null
  const words = round?.body?.trim() || null
  const ends = roundEnds(round?.endsAt)
  // What to test comes first when staff wrote it: it is why the welcome is
  // shown again, and the rest is the same as last time.
  const toTest = (
    <div className={cn('grid gap-1.5', words ? 'border-b border-border pb-3' : 'border-t border-border pt-3')}>
      <p className="text-[10px] font-bold uppercase tracking-wider text-muted-foreground">What to test this round</p>
      {words ? (
        // A link in it goes somewhere (a setting, a page, kryo.to), and this
        // closes once the link has been followed. Not before: closing in the
        // capture phase unmounts the link first and the browser follows its href.
        <div onClick={(e) => (e.target as Element).closest('a') && onClose()}>
          <RichText text={words} className="whitespace-pre-line break-words text-xs leading-relaxed text-foreground" />
        </div>
      ) : null}
      <button type="button" onClick={onWhatToTest} className="justify-self-start text-xs text-foreground underline underline-offset-2 hover:text-primary">
        {words ? "The round's page" : 'Everything to test'}
      </button>
    </div>
  )
  return (
    <Modal
      title="You're in the Kryoto Preview"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onWhatsNew}>What&apos;s new in this preview</Button>
          <Button variant="primary" onClick={onClose}>
            Got it
          </Button>
        </>
      }
    >
      <div className="grid gap-3 text-xs leading-relaxed text-foreground">
        {words ? toTest : null}
        <p>This is the next Kryoto update, before everyone else gets it.</p>
        <p>Some things may be broken. Finding them is the point.</p>
        <p>What you do here is real: your account, your library and your comments are the same as on kryo.to.</p>
        <p>Kryoto Desktop Preview installs beside your normal Kryoto Desktop, with its own settings and library.</p>
        <div className="grid justify-items-start gap-2">
          <p>To tell us about something, press Report in the top right. It takes a picture of the window and opens a short form.</p>
          <ReportLook />
          <p className="text-muted-foreground">Report works even when you cannot sign in.</p>
        </div>
        <p>
          {reward !== null
            ? `Every report we accept earns ${reward} Kryos, and your first accepted report earns the Preview tester badge.`
            : 'Your first accepted report earns the Preview tester badge.'}
        </p>
        {ends ? <p>This round ends on {ends}.</p> : null}
        <p className="text-muted-foreground">The app updates itself to newer Preview builds.</p>
        {words ? null : toTest}
      </div>
    </Modal>
  )
}

/** "Preview" beside Report, as preview.kryo.to has it (a flask alone when the row is short): opens what the Preview is. */
export function PreviewPill({ onOpen, compact = false }: { onOpen: () => void; compact?: boolean }) {
  if (!IS_PREVIEW_BUILD) return null
  return (
    <button
      type="button"
      onClick={onOpen}
      title="About Kryoto Desktop Preview"
      aria-label="Preview"
      className="kryo-pill flex h-7 items-center gap-1.5 border border-primary px-2.5 text-[10px] font-bold uppercase tracking-wider text-primary transition-colors hover:bg-primary hover:text-primary-foreground focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-primary"
    >
      <FlaskConical className="size-3.5" aria-hidden />
      {compact ? null : <span>Preview</span>}
    </button>
  )
}
