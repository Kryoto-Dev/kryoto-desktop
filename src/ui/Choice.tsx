import type { ReactNode } from 'react'
import { Check as CheckIcon } from '@/ui/pixel-icons'
import { anchorId } from '@/lib/setting-anchor'
import { cn } from '@/lib/utils'

/**
 * A setting's choices as kryo.to's Settings > Appearance draws them
 * (components/auth/appearance-section.tsx `ChoiceGroup` and `Choice`): a small
 * capital heading, then the choices two to a row in one frame with the
 * reader's corners, each a check circle, a name and a line saying what it
 * does. An odd last choice takes the whole row. Classic and the New design
 * draw the same layout, each with its own corners and colours.
 *
 * Arrow keys, Home and End move between the choices and pick, as in any radio
 * group; Tab enters at the chosen one.
 */
export function ChoiceGroup({
  label,
  anchor,
  tag,
  className,
  children,
}: {
  label: string
  /** Its address in Settings (lib/settings-links.ts). */
  anchor?: string
  /** Beside the heading: "New", or "(New design only)". */
  tag?: ReactNode
  className?: string
  children: ReactNode
}) {
  return (
    <fieldset id={anchor ? anchorId(anchor) : undefined} className={cn('k-choices m-0 min-w-0 border-0 p-0', className)}>
      <legend className="k-choices__label k-eyebrow mb-2 flex items-center gap-2 p-0 text-[10px] uppercase tracking-[0.2em] text-muted-foreground">
        {label}
        {tag}
      </legend>
      <div
        role="radiogroup"
        aria-label={label}
        onKeyDown={(e) => {
          if (!['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return
          const radios = [...e.currentTarget.querySelectorAll<HTMLButtonElement>('[role="radio"]:not(:disabled)')]
          const at = radios.indexOf(document.activeElement as HTMLButtonElement)
          if (at < 0) return
          e.preventDefault()
          const forward = e.key === 'ArrowRight' || e.key === 'ArrowDown'
          const index = e.key === 'Home' ? 0 : e.key === 'End' ? radios.length - 1 : (at + (forward ? 1 : -1) + radios.length) % radios.length
          radios[index]?.focus()
          radios[index]?.click()
        }}
        className="k-choices__frame kryo-radius grid grid-cols-2 gap-px overflow-hidden border border-border bg-border [&>*:last-child:nth-child(odd)]:col-span-2"
      >
        {children}
      </div>
    </fieldset>
  )
}

/** One choice of a `ChoiceGroup`. */
export function Choice({
  selected,
  label,
  hint,
  icon,
  disabled = false,
  onSelect,
}: {
  selected: boolean
  label: string
  hint?: ReactNode
  icon?: ReactNode
  disabled?: boolean
  onSelect: () => void
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      tabIndex={selected ? 0 : -1}
      disabled={disabled}
      onClick={onSelect}
      className={cn(
        'k-choice kryo-square flex w-full min-w-0 items-center gap-3 bg-card px-4 py-3 text-left transition-colors hover:bg-secondary focus-visible:bg-secondary disabled:opacity-40',
        selected && 'bg-secondary',
      )}
    >
      <span
        aria-hidden
        className={cn(
          'k-choice__mark kryo-radius flex size-5 shrink-0 items-center justify-center border',
          selected ? 'border-primary bg-primary text-primary-foreground' : 'border-muted-foreground/60 bg-background text-transparent',
        )}
      >
        <CheckIcon className="size-3" />
      </span>
      {icon}
      <span className="min-w-0 flex-1">
        <span className="block text-xs text-foreground">{label}</span>
        {hint ? <span className="block text-[11px] text-muted-foreground">{hint}</span> : null}
      </span>
    </button>
  )
}

/**
 * One on-or-off setting as a row of a joined list, kryo.to's `SwitchRow`
 * (Appearance > Behaviour): the check, its name and a line under it. Put
 * several in a `SwitchList`.
 */
export function SwitchRow({ checked, onChange, label, hint, anchor, disabled = false }: { checked: boolean; onChange: (next: boolean) => void; label: string; hint?: ReactNode; anchor?: string; disabled?: boolean }) {
  return (
    <button
      id={anchor ? anchorId(anchor) : undefined}
      type="button"
      role="checkbox"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="k-choice kryo-square flex w-full min-w-0 items-start gap-3 bg-card px-4 py-3 text-left transition-colors hover:bg-secondary focus-visible:bg-secondary disabled:opacity-40"
    >
      <span
        aria-hidden
        data-checked={checked || undefined}
        className={cn(
          'k-check__box mt-px grid size-4 shrink-0 place-items-center border transition-colors',
          checked ? 'border-primary bg-primary text-primary-foreground' : 'border-muted-foreground/60',
        )}
        style={{ borderRadius: 'min(var(--kryo-radius), 5px)' }}
      >
        {checked ? <CheckIcon className="size-3" strokeWidth={3} /> : null}
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-xs text-foreground">{label}</span>
        {hint ? <span className="block text-[11px] leading-relaxed text-muted-foreground">{hint}</span> : null}
      </span>
    </button>
  )
}

/** The frame round a run of `SwitchRow`s, with its heading. */
export function SwitchList({ label, anchor, className, children }: { label: string; anchor?: string; className?: string; children: ReactNode }) {
  return (
    <fieldset id={anchor ? anchorId(anchor) : undefined} className={cn('k-choices m-0 min-w-0 border-0 p-0', className)}>
      <legend className="k-choices__label k-eyebrow mb-2 p-0 text-[10px] uppercase tracking-[0.2em] text-muted-foreground">{label}</legend>
      <div className="k-choices__frame kryo-radius grid gap-px overflow-hidden border border-border bg-border">{children}</div>
    </fieldset>
  )
}
