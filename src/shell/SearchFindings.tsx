import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'
import { ArrowDown, ArrowUp, CornerDownRight, X } from '@/ui/pixel-icons'
import { Picture, TitleCard } from '@/ui/Picture'

/** One result of the row's search, ready to draw: everything here is plain data. */
export type Finding = {
  key: string
  label: string
  /** The group's heading, on the first row of each group. */
  heading?: string
  /** Said beside the heading ("Searching..."). */
  headingNote?: string
  hint?: string
  /** An image address already through the art cache; null for a game with none (its initial is drawn), absent for rows that are not games. */
  cover?: string | null
  coverClass?: string
}

/**
 * What the findings panel shows. Plain data, so the same panel can be drawn
 * in the shell's page or, over the Store, in the menu view (`PopupApp`).
 */
export type FindingsView = {
  rows: Finding[]
  active: number
  /** The typed letters, lit in each name. */
  q: string
  /** Shown when there are no rows. */
  empty: string
  label: string
  keys: { move: string; open: string; close: string }
}

/** The typed letters, bold, wherever they are in a name. */
function lit(label: string, q: string): ReactNode {
  if (!q) return label
  const at = label.toLowerCase().indexOf(q)
  if (at < 0) return label
  return (
    <>
      {label.slice(0, at)}
      <span className="font-bold">{label.slice(at, at + q.length)}</span>
      {label.slice(at + q.length)}
    </>
  )
}

/** The row's search results and the keys under them (`RowSearch`). */
export function SearchFindings({ view, onPick, onPoint }: { view: FindingsView; onPick: (index: number) => void; onPoint: (index: number) => void }) {
  return (
    <>
      <div id="row-search-results" role="listbox" aria-label={view.label} className="min-h-0 max-h-[19rem] flex-1 overflow-y-auto">
        {view.rows.length ? (
          view.rows.map((row, i) => (
            <div key={row.key}>
              {row.heading ? (
                <p className="px-2 pb-1 pt-2 text-[9px] uppercase tracking-[0.18em] text-muted-foreground">
                  {row.heading}
                  {row.headingNote ? <span className="ml-2 normal-case tracking-normal">{row.headingNote}</span> : null}
                </p>
              ) : null}
              <button
                id={`row-search-${row.key}`}
                type="button"
                role="option"
                aria-selected={i === view.active}
                onPointerEnter={() => onPoint(i)}
                // Before blur, or closing the field swallows the press.
                onMouseDown={(e) => {
                  e.preventDefault()
                  onPick(i)
                }}
                className={cn(
                  'kryo-radius flex w-full items-center gap-2.5 px-2 py-1.5 text-left text-xs transition-colors',
                  i === view.active ? 'bg-primary text-primary-foreground' : 'text-foreground hover:bg-secondary',
                )}
              >
                {row.cover !== undefined ? (
                  <Picture
                    src={row.cover}
                    blur={row.coverClass}
                    cells={false}
                    className="kryo-radius h-8 w-6 shrink-0"
                    // Too small for the whole title (it is beside it): its initial, as Face does for people.
                    fallback={
                      <span aria-hidden>
                        <TitleCard title={row.label.slice(0, 1).toUpperCase()} className="px-0" />
                      </span>
                    }
                  />
                ) : null}
                <span className="min-w-0 grow truncate">{lit(row.label, view.q)}</span>
                {row.hint ? (
                  <span className={cn('shrink-0 text-[9px] uppercase tracking-wider', i === view.active ? 'text-primary-foreground/70' : 'text-muted-foreground')}>
                    {row.hint}
                  </span>
                ) : null}
              </button>
            </div>
          ))
        ) : (
          <p className="px-2 py-3 text-[11px] text-muted-foreground">{view.empty}</p>
        )}
      </div>
      <p className="mt-1 flex shrink-0 items-center gap-3 border-t border-border px-2 pb-0.5 pt-1.5 text-[9px] uppercase tracking-wider text-muted-foreground">
        <span className="flex items-center gap-1">
          <ArrowUp className="size-2.5" />
          <ArrowDown className="size-2.5" />
          {view.keys.move}
        </span>
        <span className="flex items-center gap-1">
          <CornerDownRight className="size-2.5" />
          {view.keys.open}
        </span>
        <span className="flex items-center gap-1">
          <X className="size-2.5" />
          {view.keys.close}
        </span>
      </p>
    </>
  )
}
