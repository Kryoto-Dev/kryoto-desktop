import { useEffect, useState } from 'react'
import { ChevronDown } from '@/ui/pixel-icons'
import { Check, Dropdown, Section, Segmented, inputCls } from '@/ui'
import { useT } from '@/i18n'
import { call, isTauri } from '@/lib/bridge'
import { artSrc } from '@/lib/art'
import type { DiscordPresence, PresenceButton, Settings } from '@/lib/settings'
import { useDiscord } from '@/lib/discord'
import { DiscordChip } from '@/library/DiscordChip'

/**
 * Settings > Running games > Discord: what shows beside the player's name while a
 * game runs (src-tauri discord_rpc/). One switch and a preview on the surface;
 * the words, picture and buttons fold away under it.
 */

type Status = {
  connected: boolean
  preview: {
    details?: string
    state?: string
    assets?: { large_image?: string | null }
    timestamps?: { start: number }
    buttons?: { label: string; url: string }[]
  } | null
}

const KIND_KEYS: { value: PresenceButton['kind']; key: string }[] = [
  { value: 'desktop', key: 'desktopSettings.discord.btn.desktop' },
  { value: 'game', key: 'desktopSettings.discord.btn.game' },
  { value: 'donate', key: 'desktopSettings.discord.btn.donate' },
  { value: 'profile', key: 'desktopSettings.discord.btn.profile' },
  { value: 'custom', key: 'desktopSettings.discord.btn.custom' },
  { value: 'none', key: 'desktopSettings.discord.btn.none' },
]

/** Only the second button: it stays in the list so it can be chosen again. */
const ROTATE_KEY = { value: 'rotate' as const, key: 'desktopSettings.discord.btn.rotate' }

const LABEL_KEYS: Record<PresenceButton['kind'], string | null> = {
  desktop: 'desktopSettings.discord.btn.desktop',
  rotate: null,
  game: 'desktopSettings.discord.btnPlaceholder.game',
  donate: 'desktopSettings.discord.btn.donate',
  profile: 'desktopSettings.discord.btn.profile',
  custom: 'desktopSettings.discord.wordsOnButton',
  none: null,
}

export function DiscordPane({ s, patch }: { s: Settings; patch: (p: Partial<Settings>) => void }) {
  const t = useT()
  const d = s.discord
  const set = (p: Partial<DiscordPresence>) => patch({ discord: { ...d, ...p } })
  const [status, setStatus] = useState<Status | null>(null)

  useEffect(() => {
    let off = false
    const look = () => void call<Status>('discord_presence_status').then((v) => !off && setStatus(v)).catch(() => {})
    look()
    if (!isTauri()) return
    const timer = window.setInterval(look, 5000)
    return () => {
      off = true
      window.clearInterval(timer)
    }
  }, [d])

  const kinds = KIND_KEYS.map((k) => ({ value: k.value, label: t(k.key) }))
  const rotate = { value: ROTATE_KEY.value, label: t(ROTATE_KEY.key) }

  return (
    <Section title={t('desktopSettings.discord.title')} anchor="discord" hint={t('desktopSettings.discord.hint')}>
      <Check checked={d.on} onChange={(on) => set({ on })} label={t('desktopSettings.discord.showWhatIPlay')} />
      {d.on ? (
        <>
          <Preview status={status} />
          <SetDifferently />
          <details className="group grid">
            <summary className="flex w-fit cursor-pointer list-none items-center gap-1.5 text-[10px] uppercase tracking-wider text-muted-foreground transition-colors hover:text-foreground">
              <ChevronDown className="size-3 transition-transform group-open:rotate-180" aria-hidden />
              {t('desktopSettings.discord.customize')}
            </summary>
            <div className="grid gap-5 pt-4">
              <div className="grid gap-2">
                <Line label={t('desktopSettings.discord.firstLine')} value={d.line1} onSave={(line1) => set({ line1 })} />
                <Line label={t('desktopSettings.discord.secondLine')} value={d.line2} onSave={(line2) => set({ line2 })} />
                <p className="text-[11px] text-muted-foreground">
                  {t('desktopSettings.discord.lineHint', { game: '{game}', playtime: '{playtime}', version: '{version}', developer: '{developer}' })}
                </p>
              </div>
              <Segmented
                label={t('desktopSettings.discord.picture')}
                value={d.picture}
                options={[
                  { value: 'cover', label: t('desktopSettings.discord.pictureCover') },
                  { value: 'kryoto', label: t('desktopSettings.discord.pictureKryoto') },
                  { value: 'none', label: t('desktopSettings.discord.pictureNone') },
                ]}
                onChange={(picture) => set({ picture })}
              />
              <div className="grid gap-2">
                <Check checked={d.elapsed} onChange={(elapsed) => set({ elapsed })} label={t('desktopSettings.discord.elapsed')} />
                <Check checked={d.playtime} onChange={(playtime) => set({ playtime })} label={t('desktopSettings.discord.playtime')} />
                <Check checked={d.browsing} onChange={(browsing) => set({ browsing })} label={t('desktopSettings.discord.browsing')} />
                <Check checked={d.adultNames} onChange={(adultNames) => set({ adultNames })} label={t('desktopSettings.discord.adultNames')} />
                <p className="pl-6.5 text-[11px] text-muted-foreground">{t('desktopSettings.discord.adultNamesHint')}</p>
              </div>
              <div className="grid gap-3">
                <ButtonRow name={t('desktopSettings.discord.firstButton')} value={d.button1} kinds={kinds} onChange={(button1) => set({ button1 })} />
                <ButtonRow name={t('desktopSettings.discord.secondButton')} value={d.button2} kinds={[rotate, ...kinds]} onChange={(button2) => set({ button2 })} />
                {d.button2.kind === 'rotate' ? <p className="text-[11px] text-muted-foreground">{t('desktopSettings.discord.rotateHint')}</p> : null}
              </div>
            </div>
          </details>
        </>
      ) : null}
    </Section>
  )
}

/** What other people would see, on the game last played. */
function Preview({ status }: { status: Status | null }) {
  const t = useT()
  const p = status?.preview
  return (
    <div className="grid gap-1.5">
      {p ? (
        <div className="kryo-radius flex w-fit max-w-md items-center gap-3 border border-border p-2.5">
          {p.assets?.large_image ? (
            <img
              src={artSrc(p.assets.large_image) ?? undefined}
              alt=""
              className="size-14 shrink-0 bg-secondary object-cover"
              style={{ borderRadius: 'min(var(--kryo-radius), 4px)' }}
              onError={(e) => (e.currentTarget.style.visibility = 'hidden')}
            />
          ) : null}
          <span className="grid min-w-0 gap-0.5">
            <span className="truncate text-sm font-bold text-foreground">{p.details}</span>
            {p.state ? <span className="truncate text-xs text-muted-foreground">{p.state}</span> : null}
            {p.timestamps ? <span className="text-[11px] text-muted-foreground">{t('desktopSettings.discord.previewElapsed')}</span> : null}
            {p.buttons?.length ? <span className="truncate text-[11px] text-muted-foreground">{p.buttons.map((b) => b.label).join(' · ')}</span> : null}
          </span>
        </div>
      ) : null}
      <Standing />
    </div>
  )
}

/** Where it stands right now, in the same words as a game's page. */
function Standing() {
  const t = useT()
  const d = useDiscord()
  const live = d?.games.find((g) => g.now)
  const text = live
    ? t('desktopSettings.discord.standingLive', { title: live.title })
    : d?.open
      ? t('desktopSettings.discord.standingOpen')
      : t('desktopSettings.discord.standingClosed')
  return <span className="text-[11px] text-muted-foreground">{text}</span>
}

/** The games that do not follow the switches above, to change in one place. */
function SetDifferently() {
  const t = useT()
  const games = useDiscord()?.games.filter((g) => g.set) ?? []
  if (!games.length) return null
  return (
    <div className="grid gap-1.5">
      <span className="text-[10px] uppercase tracking-wider text-muted-foreground">{t('desktopSettings.discord.setDifferently')}</span>
      {games.map((g) => (
        <DiscordChip key={g.id} id={g.id} named />
      ))}
    </div>
  )
}

/** Saved when the box is left, not at every letter. */
function Line({ label, value, placeholder, onSave }: { label: string; value: string; placeholder?: string; onSave: (v: string) => void }) {
  const [text, setText] = useState(value)
  useEffect(() => setText(value), [value])
  return (
    <label className="grid gap-1 text-[11px] text-muted-foreground">
      {label}
      <input className={inputCls} value={text} placeholder={placeholder} onChange={(e) => setText(e.target.value)} onBlur={() => text !== value && onSave(text)} />
    </label>
  )
}

function ButtonRow({ name, value, kinds, onChange }: { name: string; value: PresenceButton; kinds: { value: PresenceButton['kind']; label: string }[]; onChange: (b: PresenceButton) => void }) {
  const t = useT()
  const placeholderKey = LABEL_KEYS[value.kind]
  return (
    <div className="grid gap-1.5">
      <span className="flex items-center gap-3 text-[11px] text-muted-foreground">
        {name}
        <Dropdown size="sm" label={name} value={value.kind} options={kinds} onChange={(kind) => onChange({ ...value, kind })} className="w-52" />
      </span>
      {value.kind !== 'none' && value.kind !== 'rotate' ? <Line label={t('desktopSettings.discord.wordsOnButton')} value={value.label} placeholder={placeholderKey ? t(placeholderKey) : ''} onSave={(label) => onChange({ ...value, label })} /> : null}
      {value.kind === 'custom' ? <Line label={t('desktopSettings.discord.link')} value={value.url} placeholder="https://" onSave={(url) => onChange({ ...value, url })} /> : null}
    </div>
  )
}
