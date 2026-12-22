import { Button, Caption, Check } from '@/ui'
import { formatBytes, type PartChoice } from '@/lib/downloads'
import { useT } from '@/i18n'

/**
 * The DLC and languages of a KDN release, each with what it takes on the disk
 * ("like Steam"). One list for both places that ask: before an install
 * (InstallFolderPrompt.tsx) and on an installed game (library/AddonsCard.tsx).
 */
export function PartsPicker({ choices, picked, onPick, disabled = false }: { choices: PartChoice[]; picked: ReadonlySet<string>; onPick: (next: Set<string>) => void; disabled?: boolean }) {
  const t = useT()
  const languages = choices.filter((c) => c.id.startsWith('lang:'))
  const groups = [
    { name: t('kdn.parts.languages'), list: languages },
    { name: t('kdn.parts.dlc'), list: choices.filter((c) => !languages.includes(c)) },
  ].filter((g) => g.list.length)
  const set = (list: PartChoice[], on: boolean) => {
    const next = new Set(picked)
    for (const c of list) if (on) next.add(c.id)
    else next.delete(c.id)
    onPick(next)
  }
  return (
    <div className="grid gap-4">
      {groups.map((g) => {
        const all = g.list.every((c) => picked.has(c.id))
        return (
          <div key={g.name} role="group" aria-label={g.name} className="grid gap-2">
            <div className="flex items-center gap-3">
              <Caption className="grow">{g.name}</Caption>
              {g.list.length > 1 ? (
                <Button size="sm" variant="ghost" disabled={disabled} onClick={() => set(g.list, !all)}>
                  {all ? t('kdn.parts.none') : t('kdn.parts.all')}
                </Button>
              ) : null}
            </div>
            <ul className="kryo-radius m-0 grid max-h-56 list-none gap-0 overflow-y-auto border border-border p-0">
              {g.list.map((c) => (
                <li key={c.id} data-part={c.id} className="flex items-center gap-3 border-b border-border px-3 py-2 last:border-b-0">
                  <span className="min-w-0 grow">
                    <Check checked={picked.has(c.id)} disabled={disabled} onChange={(on) => set([c], on)} label={c.name} />
                  </span>
                  <Caption className="shrink-0 normal-case tracking-normal">{formatBytes(c.installSize)}</Caption>
                </li>
              ))}
            </ul>
          </div>
        )
      })}
    </div>
  )
}
