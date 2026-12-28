import { useId, useState, type ReactNode } from 'react'
import { ChevronDown, ShieldCheck } from '@/ui/pixel-icons'
import { Choice, ChoiceGroup } from '@/ui/Choice'
import type { Connect } from '@/lib/settings'
import { cn } from '@/lib/utils'
import { useT } from '@/i18n'

/**
 * "How Kryoto connects" (kryoto-node docs/CONNECTING.md): Automatic, or only
 * Kryoto's servers. One choice, drawn the same in the two places it lives:
 * the first start (boot/Boot.tsx `Welcome`, once, before sign-in) and
 * Settings > Downloads > Kryoto Nodes. The words are the shared `connect.*`
 * ones, the same in Desktop, Mobile and the Minecraft launcher.
 */

/** Seen-notices id: the choice was made on the first start, or the setting's dot was seen. */
export const CONNECT_ID = 'connect'

export function ConnectChoice({ value, onChange, anchor, tag, className }: { value: Connect; onChange: (next: Connect) => void; anchor?: string; tag?: ReactNode; className?: string }) {
  const t = useT()
  return (
    <div className={cn('grid gap-2', className)}>
      <ChoiceGroup label={t('connect.title')} anchor={anchor} tag={tag}>
        <Choice selected={value !== 'kryoto'} label={`${t('connect.auto')} · ${t('connect.recommended')}`} hint={t('connect.autoSays')} onSelect={() => onChange('auto')} />
        <Choice selected={value === 'kryoto'} label={t('connect.kryoto')} hint={t('connect.kryotoSays')} onSelect={() => onChange('kryoto')} />
      </ChoiceGroup>
      <HowItIsSafe />
    </div>
  )
}

/** "How is it safe?": four short lines, opened in place. */
export function HowItIsSafe() {
  const t = useT()
  const [open, setOpen] = useState(false)
  const id = useId()
  return (
    <div className="grid gap-1.5 text-left">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen((o) => !o)}
        className="kryo-pill inline-flex w-fit items-center gap-1.5 px-1 text-[11px] text-muted-foreground underline underline-offset-2 hover:text-foreground focus-visible:outline-2 focus-visible:outline-primary"
      >
        <ShieldCheck className="size-3" aria-hidden />
        {t('connect.safe.title')}
        <ChevronDown className={cn('size-3 transition-transform', open && 'rotate-180')} aria-hidden />
      </button>
      {open ? (
        <ul id={id} className="kryo-in kryo-radius m-0 grid list-disc gap-1 border border-border bg-card py-3 pl-8 pr-4 text-[11px] leading-relaxed text-muted-foreground">
          {(['connect.safe.encrypted', 'connect.safe.signed', 'connect.safe.cannot', 'connect.safe.worst'] as const).map((k) => (
            <li key={k}>{t(k)}</li>
          ))}
        </ul>
      ) : null}
    </div>
  )
}
