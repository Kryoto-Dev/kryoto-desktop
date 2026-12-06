import { useEffect, useRef, useState } from 'react'
import { getVersion } from '@tauri-apps/api/app'
import { Camera, Inbox, MessageSquarePlus, Paperclip, Send, Sparkles, TriangleAlert, X } from '@/ui/pixel-icons'
import { Button, Label, Modal } from '@/ui'
import { EmojiButton, RichTextarea } from '@/rich/RichEditor'
import { RichText } from '@/rich/RichText'
import { call } from '@/lib/bridge'
import { IS_PREVIEW_BUILD } from '@/lib/endpoint'
import { cn } from '@/lib/utils'
import { clearDraft, readDraft, saveDraft, type ReportDraft } from '@/shell/report-draft'
import { T, useI18n } from '@/i18n'

/**
 * Report a bug / Suggest something, in Kryoto Desktop Preview's title bar (the
 * same button every page of preview.kryo.to has; kryo.to docs/preview.md).
 *
 * Pressing it takes a picture of the window first (src-tauri preview_report.rs,
 * Store included), then opens a short form. The version, the OS, where in the
 * app it happened and the account go with it by themselves, and the form says
 * so. It is a submission: staff decide it in Admin > Preview and Yours shows
 * what they said.
 */

type Kind = 'bug' | 'idea' | 'yours'
type Report = { id: string; kind: 'bug' | 'idea'; what: string; status: string; staffNote: string | null; rewardKryos: number; paid: boolean; createdAt: string }

const STATUS: Record<string, string> = {
  new: 'shell.previewReport.statusNew',
  accepted: 'shell.previewReport.statusAccepted',
  fixed: 'shell.previewReport.statusFixed',
  duplicate: 'shell.previewReport.statusDuplicate',
  declined: 'shell.previewReport.statusDeclined',
}
const TYPES = ['image/png', 'image/jpeg', 'image/webp', 'image/gif', 'video/mp4', 'video/webm']
/** A box of several lines takes the reader's box corners: the one-line field's pill would make it a capsule. */
const BOX = 'kryo-radius block w-full resize-y border border-border bg-background px-3 py-2 text-sm text-foreground outline-none transition-colors placeholder:text-muted-foreground focus:border-foreground'

/**
 * This build's version as the report sends it (src-tauri channel.rs `version`):
 * a Preview build's own, `0.4.3-preview.7`, not package.json's `0.4.2`.
 */
function useBuildVersion(): string {
  const [version, setVersion] = useState(__APP_VERSION__)
  useEffect(() => {
    void getVersion()
      .then(setVersion)
      .catch(() => {})
  }, [])
  return version
}

/** This window's session storage, or none where the browser refuses it. Gone when the app closes. */
function session(): Storage | null {
  try {
    return window.sessionStorage
  } catch {
    return null
  }
}

export function PreviewReportButton({ page, username }: { page: string; username: string | null }) {
  const { t } = useI18n()
  const [open, setOpen] = useState(false)
  const [taking, setTaking] = useState(false)
  const [shot, setShot] = useState<string | null>(null)
  // Signed out too: a tester who cannot sign in reports exactly that.
  if (!IS_PREVIEW_BUILD) return null

  async function press() {
    setTaking(true)
    // The picture first, so it shows the app and not the form.
    const png = await call<string | null>('preview_report_screenshot').catch(() => null)
    setTaking(false)
    setShot(png)
    setOpen(true)
  }

  return (
    <>
      <button
        type="button"
        onClick={() => void press()}
        disabled={taking}
        title={t('shell.previewReport.buttonTitle')}
        aria-label={t('shell.previewReport.buttonTitle')}
        className="kryo-pill flex h-7 items-center gap-1.5 px-2.5 text-[10px] uppercase tracking-wider text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
      >
        <MessageSquarePlus className="size-3.5" />
        <span>{taking ? t('shell.previewReport.takingPicture') : t('shell.previewReport.report')}</span>
      </button>
      {open ? <ReportDialog page={page} username={username} shot={shot} dropShot={() => setShot(null)} onClose={() => setOpen(false)} /> : null}
    </>
  )
}

/** Exported for the UI harness (test/ui.tsx); the app opens it from the button above. */
export function ReportDialog({ page, username, shot, dropShot, onClose }: { page: string; username: string | null; shot: string | null; dropShot: () => void; onClose: () => void }) {
  // Signed out (or a guest): kept on this PC and sent after the next sign-in,
  // the words at once with this PC's diagnostic id (src-tauri preview_report.rs).
  const { t } = useI18n()
  const version = useBuildVersion()
  const signedOut = !username
  const draftKey = username ?? ''
  const [contact, setContact] = useState('')
  const [diagnostic, setDiagnostic] = useState<{ id: string; sent: boolean } | null>(null)
  // What was typed before the dialog last closed comes back with it.
  const [draft] = useState(() => readDraft(session(), draftKey))
  const [kind, setKind] = useState<Kind>(draft?.kind ?? 'bug')
  const [what, setWhat] = useState(draft?.what ?? '')
  const [steps, setSteps] = useState(draft?.steps ?? '')
  const [files, setFiles] = useState<{ name: string; mime: string; data: string }[]>([])
  const [error, setError] = useState<string | null>(null)
  const [sent, setSent] = useState(false)
  const picker = useRef<HTMLInputElement>(null)
  const box = useRef<HTMLTextAreaElement>(null)
  const stepsBox = useRef<HTMLTextAreaElement>(null)
  const unsaved = useRef<ReportDraft | null>(null)
  // Set the moment kryo.to takes the report, before the dialog redraws: a
  // save still waiting from a key pressed while it was sending must not bring
  // the sent words back as a draft.
  const gone = useRef(false)

  // Kept a moment after the last key, and at once if the dialog closes first.
  useEffect(() => {
    if (sent || kind === 'yours') return
    const now: ReportDraft = { kind, what, steps }
    unsaved.current = now
    const timer = window.setTimeout(() => {
      if (!gone.current) saveDraft(session(), draftKey, now)
      unsaved.current = null
    }, 400)
    return () => window.clearTimeout(timer)
  }, [kind, what, steps, sent, draftKey])
  useEffect(() => () => {
    if (unsaved.current && !gone.current) saveDraft(session(), draftKey, unsaved.current)
  }, [draftKey])

  async function add(list: FileList) {
    for (const f of [...list].slice(0, 4 - files.length)) {
      if (!TYPES.includes(f.type)) {
        setError(t('shell.previewReport.fileTypes'))
        continue
      }
      if (f.size > 25 * 1024 * 1024) {
        setError(t('shell.previewReport.fileTooLarge', { name: f.name }))
        continue
      }
      const data = await new Promise<string>((resolve, reject) => {
        const r = new FileReader()
        r.onload = () => resolve(String(r.result).replace(/^data:[^,]*,/, ''))
        r.onerror = () => reject(r.error)
        r.readAsDataURL(f)
      })
      setFiles((x) => [...x, { name: f.name, mime: f.type, data }])
    }
  }

  async function send() {
    setError(null)
    if (!what.trim()) return setError(kind === 'bug' ? t('shell.previewReport.sayWhatHappened') : t('shell.previewReport.sayWhatYouWouldLike'))
    const all = [...(shot ? [{ name: 'screenshot.png', mime: 'image/png', data: shot }] : []), ...files]
    try {
      const report = { kind, what, steps: kind === 'bug' ? steps : '', page, files: all }
      if (signedOut) setDiagnostic(await call<{ id: string; sent: boolean }>('preview_report_signed_out', { report, contact: contact.trim() || null }))
      else await call('preview_report_send', { report })
      gone.current = true
      unsaved.current = null
      clearDraft(session(), draftKey)
      setSent(true)
    } catch (e) {
      setError(typeof e === 'string' ? e : e instanceof Error ? e.message : t('shell.previewReport.couldNotSend'))
    }
  }

  return (
    <Modal title={kind === 'yours' ? t('shell.previewReport.titleYours') : kind === 'bug' ? t('shell.previewReport.titleBug') : t('shell.previewReport.titleIdea')} onClose={onClose}>
      <div role="tablist" className="kryo-pill flex w-fit items-center gap-1 border border-border p-0.5">
        {(signedOut ? (['bug', 'idea'] as const) : (['bug', 'idea', 'yours'] as const)).map((k) => (
          <button
            key={k}
            type="button"
            role="tab"
            aria-selected={kind === k}
            onClick={() => setKind(k)}
            className={cn('kryo-pill flex h-7 items-center gap-1.5 px-3 text-[11px] uppercase tracking-wider', kind === k ? 'bg-primary font-bold text-primary-foreground' : 'text-muted-foreground hover:text-foreground')}
          >
            {k === 'bug' ? <TriangleAlert className="size-3.5" /> : k === 'idea' ? <Sparkles className="size-3.5" /> : <Inbox className="size-3.5" />}
            {k === 'bug' ? t('shell.previewReport.tabBug') : k === 'idea' ? t('shell.previewReport.tabIdea') : t('shell.previewReport.tabYours')}
          </button>
        ))}
      </div>
      {kind === 'yours' ? (
        <Yours />
      ) : sent && signedOut ? (
        <div className="grid justify-items-center gap-2 py-6 text-center">
          <Send className="size-6 text-muted-foreground" />
          <p className="text-sm font-bold text-foreground">{diagnostic?.sent ? t('shell.previewReport.sentThanks') : t('shell.previewReport.savedHere')}</p>
          <p className="max-w-xs text-xs text-muted-foreground">
            {diagnostic?.sent ? t('shell.previewReport.signedOutSent') : t('shell.previewReport.signedOutSaved')}
          </p>
          {diagnostic ? (
            <p className="text-[11px] text-muted-foreground">
              <T k="shell.previewReport.diagnosticId" vars={{ id: diagnostic.id }} tags={{ b: (c) => <span className="select-all font-bold text-foreground">{c}</span> }} />
            </p>
          ) : null}
          <Button onClick={onClose}>{t('shell.previewReport.done')}</Button>
        </div>
      ) : sent ? (
        <div className="grid justify-items-center gap-2 py-6 text-center">
          <Send className="size-6 text-muted-foreground" />
          <p className="text-sm font-bold text-foreground">{t('shell.previewReport.sentThanks')}</p>
          <p className="max-w-xs text-xs text-muted-foreground">{t('shell.previewReport.staffReadEvery')}</p>
          <Button onClick={() => setKind('yours')}>{t('shell.previewReport.seeUnderYours')}</Button>
        </div>
      ) : (
        <>
          <div className="grid gap-1.5">
            <Label>{kind === 'bug' ? t('shell.previewReport.whatHappenedLabel') : t('shell.previewReport.whatYouWouldLikeLabel')}</Label>
            <div className="relative">
              <RichTextarea ref={box} aria-label={kind === 'bug' ? t('shell.previewReport.whatHappened') : t('shell.previewReport.whatYouWouldLike')} rows={4} maxLength={4000} className={BOX} value={what} onValueChange={setWhat} />
              <EmojiButton target={box} value={what} onValueChange={setWhat} className="absolute bottom-1.5 right-1.5" />
            </div>
          </div>
          {kind === 'bug' ? (
            <div className="grid gap-1.5">
              <Label>{t('shell.previewReport.stepsLabel')}</Label>
              <div className="relative">
                <RichTextarea ref={stepsBox} aria-label={t('shell.previewReport.steps')} rows={3} maxLength={4000} className={BOX} value={steps} onValueChange={setSteps} />
                <EmojiButton target={stepsBox} value={steps} onValueChange={setSteps} className="absolute bottom-1.5 right-1.5" />
              </div>
            </div>
          ) : null}
          <div className="grid gap-1.5">
            <Label>{t('shell.previewReport.picture')}</Label>
            {shot ? (
              <div className="kryo-radius relative overflow-hidden border border-border">
                <img src={`data:image/png;base64,${shot}`} alt={t('shell.previewReport.pictureAlt')} className="block max-h-40 w-full object-cover object-top" />
                <div className="absolute inset-x-0 bottom-0 flex items-center gap-2 bg-background/85 px-2 py-1 text-[11px] text-muted-foreground">
                  <span className="flex-1">{t('shell.previewReport.pictureTaken')}</span>
                  <button type="button" className="hover:text-foreground" onClick={dropShot} aria-label={t('shell.previewReport.leavePictureOut')}>
                    <X className="size-3" />
                  </button>
                </div>
              </div>
            ) : (
              <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
                <Camera className="size-3.5" /> {t('shell.previewReport.noPicture')}
              </p>
            )}
          </div>
          <div className="grid gap-1.5">
            <div className="flex items-center gap-2">
              <Label>{t('shell.previewReport.files')}</Label>
              <Button size="sm" onClick={() => picker.current?.click()} disabled={files.length >= 4}>
                <Paperclip className="size-3.5" /> {t('shell.previewReport.addFile')}
              </Button>
              <input ref={picker} type="file" multiple hidden accept={TYPES.join(',')} onChange={(e) => {
                if (e.target.files?.length) void add(e.target.files)
                e.target.value = ''
              }} />
            </div>
            {files.map((f, i) => (
              <p key={`${f.name}-${i}`} className="flex items-center gap-2 text-xs text-foreground">
                <span className="min-w-0 flex-1 truncate">{f.name}</span>
                <button type="button" className="text-muted-foreground hover:text-foreground" onClick={() => setFiles((x) => x.filter((_, j) => j !== i))} aria-label={t('shell.previewReport.removeFile', { name: f.name })}>
                  <X className="size-3" />
                </button>
              </p>
            ))}
          </div>
          {signedOut ? (
            <div className="grid gap-1.5">
              <Label>{t('shell.previewReport.contactLabel')}</Label>
              <input
                aria-label={t('shell.previewReport.contact')}
                maxLength={120}
                value={contact}
                onChange={(e) => setContact(e.target.value)}
                placeholder={t('shell.previewReport.contactPlaceholder')}
                className="kryo-pill h-8 w-full border border-border bg-background px-3 text-sm text-foreground outline-none placeholder:text-muted-foreground focus:border-foreground"
              />
            </div>
          ) : null}
          <p className="text-[11px] leading-relaxed text-muted-foreground">
            {signedOut
              ? t('shell.previewReport.sentWithSignedOut', { page, version })
              : t('shell.previewReport.sentWith', { page, version, username })}
          </p>
          {error ? <p className="text-xs text-destructive" role="alert">{error}</p> : null}
          <div>
            <Button variant="primary" busyLabel={t('shell.previewReport.sending')} onClick={send}>
              <Send className="size-3.5" /> {kind === 'bug' ? t('shell.previewReport.sendReport') : t('shell.previewReport.sendSuggestion')}
            </Button>
          </div>
        </>
      )}
    </Modal>
  )
}

function Yours() {
  const { t } = useI18n()
  const [reports, setReports] = useState<Report[] | null>(null)
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    call<{ reports: Report[] }>('preview_reports_mine')
      .then((d) => setReports(d.reports))
      .catch(() => setFailed(true))
  }, [])
  if (failed) return <p className="text-xs text-destructive">{t('shell.previewReport.couldNotLoad')}</p>
  if (!reports) return <p className="text-xs text-muted-foreground">{t('shell.previewReport.loading')}</p>
  if (!reports.length) return <p className="text-xs text-muted-foreground">{t('shell.previewReport.nothingSent')}</p>
  return (
    <ul className="grid gap-3">
      {reports.map((r) => (
        <li key={r.id} className="grid gap-1 border-b border-border pb-3 last:border-b-0">
          <div className="flex items-center gap-2 text-[11px] text-muted-foreground">
            {r.kind === 'bug' ? <TriangleAlert className="size-3.5" /> : <Sparkles className="size-3.5" />}
            <span>{new Date(r.createdAt).toLocaleDateString()}</span>
            <span className="grow" />
            {r.paid && r.rewardKryos > 0 ? <span className="font-bold text-foreground">{t('shell.previewReport.reward', { kryos: String(r.rewardKryos) })}</span> : null}
            <span className="kryo-pill border border-border px-1.5 py-0.5 text-[10px] font-bold uppercase tracking-wider">{STATUS[r.status] ? t(STATUS[r.status]!) : r.status}</span>
          </div>
          <RichText text={r.what} className="line-clamp-3 text-sm text-foreground" />
          {r.staffNote ? (
            <div className="border-l-2 border-primary bg-secondary/40 px-2.5 py-1.5 text-xs">
              <span className="mr-1 text-[10px] uppercase tracking-wider text-muted-foreground">{t('shell.previewReport.staff')}</span>
              <RichText text={r.staffNote} className="text-foreground" />
            </div>
          ) : null}
        </li>
      ))}
    </ul>
  )
}
