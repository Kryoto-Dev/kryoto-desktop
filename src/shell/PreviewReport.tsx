import { lazy, Suspense, useState, type ComponentProps } from 'react'
import { MessageSquarePlus } from '@/ui/pixel-icons'
import { call } from '@/lib/bridge'
import { IS_PREVIEW_BUILD } from '@/lib/endpoint'
import { useI18n } from '@/i18n'

const LazyReportDialog = lazy(() => import('@/shell/PreviewReportDialog').then((m) => ({ default: m.ReportDialog })))

/** Exported for the UI harness (test/ui.tsx); lazy-loaded so RichEditor stays out of the boot bundle. */
export function ReportDialog(props: ComponentProps<typeof LazyReportDialog>) {
  return (
    <Suspense fallback={null}>
      <LazyReportDialog {...props} />
    </Suspense>
  )
}

/**
 * Report a bug / Suggest something, in Kryoto Desktop Preview's title bar (the
 * same button every page of preview.kryo.to has; kryo.to docs/preview.md).
 *
 * The dialog itself (and its rich-text editor) is lazy-loaded on first click
 * so it stays out of the initial boot bundle.
 */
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
      {open ? (
        <Suspense fallback={null}>
          <ReportDialog page={page} username={username} shot={shot} dropShot={() => setShot(null)} onClose={() => setOpen(false)} />
        </Suspense>
      ) : null}
    </>
  )
}
