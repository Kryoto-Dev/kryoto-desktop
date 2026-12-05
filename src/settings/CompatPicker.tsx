import { useEffect, useState } from 'react'
import { Dropdown, inputCls } from '@/ui'
import { useT } from '@/i18n'
import { call } from '@/lib/bridge'

export type CompatTool = { name: string; path: string; kind: 'proton' | 'umu' | 'wine' }

const AUTO = '__auto__'
const CUSTOM = '__custom__'

/** Every Wine and Proton found on this computer, for the dropdowns. */
export function useCompatTools() {
  const [tools, setTools] = useState<CompatTool[] | null>(null)
  useEffect(() => {
    void call<CompatTool[]>('compat_tools')
      .then(setTools)
      .catch(() => setTools([]))
  }, [])
  return tools
}

/**
 * Steam's compatibility-tool list: the Proton and Wine builds on this
 * computer, newest Proton first, or a path of your own. "Automatic" uses the
 * first one found.
 */
export function CompatPicker({
  value,
  onChange,
  autoLabel,
}: {
  value: string | null
  onChange: (v: string | null) => void
  autoLabel?: string
}) {
  const t = useT()
  const tools = useCompatTools()
  const known = tools?.some((tool) => tool.path === value)
  const [custom, setCustom] = useState(!!value && tools !== null && !known)
  /** Picked just now (not restored from a saved path): the field takes the cursor. */
  const [picked, setPicked] = useState(false)
  useEffect(() => {
    if (tools && value && !tools.some((tool) => tool.path === value)) setCustom(true)
  }, [tools, value])

  const effectiveAutoLabel = autoLabel ?? t('desktopSettings.compatPicker.automatic')
  const first = tools?.[0]
  const options = [
    { value: AUTO, label: first ? t('desktopSettings.compatPicker.autoWithFirst', { label: effectiveAutoLabel, name: first.name }) : effectiveAutoLabel },
    ...(tools ?? []).map((tool) => ({ value: tool.path, label: tool.name, hint: tool.kind === 'proton' ? 'Proton' : tool.kind === 'umu' ? 'umu' : 'Wine' })),
    { value: CUSTOM, label: t('desktopSettings.compatPicker.anotherOne') },
  ]
  const current = custom ? CUSTOM : value && known ? value : AUTO

  return (
    <div className="grid gap-2">
      <Dropdown
        label={t('desktopSettings.compatPicker.label')}
        value={current}
        options={options}
        onChange={(v) => {
          if (v === CUSTOM) {
            setPicked(true)
            return setCustom(true)
          }
          setCustom(false)
          onChange(v === AUTO ? null : v)
        }}
      />
      {custom ? (
        <input
          className={inputCls}
          autoFocus={picked}
          value={value ?? ''}
          placeholder={t('desktopSettings.compatPicker.placeholder')}
          onChange={(e) => onChange(e.target.value || null)}
        />
      ) : null}
      {tools && tools.length === 0 ? (
        <p className="text-xs text-muted-foreground">{t('desktopSettings.compatPicker.noneFound')}</p>
      ) : null}
    </div>
  )
}
