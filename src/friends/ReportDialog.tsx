import { useRef, useState } from 'react'
import { useI18n } from '@/i18n'
import { errorText } from '@/lib/bridge'
import { chatReport, here, type ChatMessage } from '@/lib/chat'
import { EmojiButton, RichTextarea } from '@/rich/RichEditor'
import { plainRich } from '@/rich/rich-text'
import { Button, Caption, Check, Dropdown, Modal } from '@/ui'

/** kryo.to's report reasons (lib/chat-report.ts), for chat and Find players posts alike. */
export const REPORT_REASONS = [
  { value: 'spam', label: 'Spam' },
  { value: 'harassment', label: 'Harassment or threats' },
  { value: 'scam', label: 'Scam or phishing' },
  { value: 'inappropriate', label: 'Inappropriate content' },
  { value: 'other', label: 'Something else' },
] as const
export type ReportReason = (typeof REPORT_REASONS)[number]['value']
type Reason = ReportReason
const REASON_KEYS: Record<ReportReason, string> = {
  spam: 'friends.report.reasonSpam',
  harassment: 'friends.report.reasonHarassment',
  scam: 'friends.report.reasonScam',
  inappropriate: 'friends.report.reasonInappropriate',
  other: 'friends.report.reasonOther',
}

/**
 * Report messages to Kryoto staff. Chat is end-to-end encrypted, so staff can
 * only see what you choose to send from here; it becomes a support ticket.
 */
export function ReportDialog({
  peer,
  messages,
  around,
  onClose,
  onDone,
  conversation,
}: {
  peer: { id: string; name: string }
  /** "g:<id>" when reporting someone in a group. */
  conversation?: string
  messages: ChatMessage[]
  /** The message "Report" was pressed on: it and a few before it start ticked. */
  around: string
  onClose: () => void
  onDone: (blocked: boolean) => void
}) {
  const { t } = useI18n()
  const usable = messages.filter((m) => !m.deleted).slice(-30)
  const at = usable.findIndex((m) => m.msgId === around)
  const [picked, setPicked] = useState<Set<string>>(
    () => new Set(usable.slice(Math.max(0, at - 5), at + 1).map((m) => m.msgId)),
  )
  const [reason, setReason] = useState<Reason>('spam')
  const [note, setNote] = useState('')
  const box = useRef<HTMLTextAreaElement>(null)
  const [block, setBlock] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const toggle = (id: string) =>
    setPicked((s) => {
      const next = new Set(s)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })

  const send = async () => {
    setBusy(true)
    setError(null)
    try {
      await chatReport(peer.id, [...picked], reason, note, block, conversation)
      onDone(block)
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Modal
      title={t('friends.report.title', { name: peer.name })}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t('friends.common.cancel')}</Button>
          <Button variant="danger" disabled={busy || picked.size === 0} onClick={() => send()}>
            {t('friends.report.send')}
          </Button>
        </>
      }
    >
      <p className="text-xs text-muted-foreground">
        {t('friends.report.intro', { here: here(), name: peer.name })}
      </p>
      <div className="grid gap-1.5">
        <Caption>{t('friends.report.why')}</Caption>
        <Dropdown value={reason} onChange={setReason} options={REPORT_REASONS.map((r) => ({ value: r.value, label: t(REASON_KEYS[r.value]) }))} label={t('friends.report.reason')} />
      </div>
      <div className="grid gap-1.5">
        <Caption>{t('friends.report.messagesToSend', { count: String(picked.size) })}</Caption>
        <ul className="kryo-radius grid max-h-56 gap-1 overflow-auto border border-border p-2">
          {usable.map((m) => (
            <li key={m.msgId}>
              <Check
                checked={picked.has(m.msgId)}
                onChange={() => toggle(m.msgId)}
                label={
                  <span className="text-xs">
                    <b>{m.outgoing ? t('friends.common.you') : peer.name}:</b>{' '}
                    {m.kind === 'gif' ? 'GIF' : m.kind === 'invite' ? t('friends.report.gameInvite') : m.kind === 'file' ? t('friends.report.file') : plainRich(m.body).slice(0, 140)}
                  </span>
                }
              />
            </li>
          ))}
        </ul>
      </div>
      <div className="flex items-end gap-2">
        <RichTextarea
          ref={box}
          value={note}
          onValueChange={setNote}
          maxLength={500}
          wrapperClassName="grow"
          rows={2}
          placeholder={t('friends.report.notePlaceholder')}
          aria-label={t('friends.report.noteLabel')}
          className="kryo-radius block w-full resize-none border border-border bg-background px-3 py-2 text-sm text-foreground outline-none focus:border-foreground"
        />
        <EmojiButton target={box} value={note} onValueChange={setNote} stickers={false} />
      </div>
      <Check checked={block} onChange={setBlock} label={t('friends.report.alsoBlock', { name: peer.name })} />
      {error ? <p className="text-xs text-destructive">{error}</p> : null}
    </Modal>
  )
}
