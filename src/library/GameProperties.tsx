import { useEffect, useRef, useState } from 'react'
import { useT } from '@/i18n'
import { useSettings } from '@/lib/settings'
import { GameParts, useGameParts } from './GameParts'
import { pickPath } from '@/lib/pick'
import { FolderOpen, Glasses, Play, Trash2 } from '@/ui/pixel-icons'
import { Button, Check, CommandLine, Dropdown, Modal, Panes, Section, Segmented, inputCls } from '@/ui'
import { DiscordChip } from '@/library/DiscordChip'
import { GAME_LANGUAGES, PLAYER_NAME_MAX } from '@/lib/settings'
import { CompatPicker } from '@/settings/CompatPicker'
import { errorText, isTauri } from '@/lib/bridge'
import { downloads, formatBytes } from '@/lib/downloads'
import { kdnText } from '@/lib/kdn-text'
import {
  PRESETS,
  fetchCatalogGame,
  hasChoice,
  startEntry,
  waysToPlay,
  isWindowsHost,
  library,
  presetFor,
  slugFrom,
  startFileTypes,
  withExecutable,
  type LibraryGame,
} from '@/lib/library'
import { cn } from '@/lib/utils'
import { openSettingsSection } from '@/lib/window'
import { VersionsList, type GetOurs } from '@/library/Versions'
import { GameRepair } from '@/library/GameRepair'
import { FilesRow, VerifyFiles } from '@/library/FilesRow'
import { GameLogs } from '@/library/GameLogs'
import { GameController } from '@/library/GameController'
import { usePadStore } from '@/hooks/usePads'
import { ArtworkEditor } from '@/library/ArtworkEditor'

type Tab = 'general' | 'artwork' | 'compat' | 'controller' | 'files' | 'versions' | 'kryoto' | 'logs' | 'repair'

const TABS = [
  ['general', 'General'],
  ['artwork', 'Artwork'],
  ...(isWindowsHost() ? [] : ([['compat', 'Compatibility']] as const)),
  ['files', 'Installed files'],
  // The emulator and the fixes: named for what is switched there, not hidden under Repair.
  ['repair', 'Emulator & fixes'],
  ['versions', 'Builds'],
  ['kryoto', 'kryo.to'],
  ['logs', 'Logs'],
] as const as readonly (readonly [Tab, string])[]

/**
 * A game's Properties, in Steam's places:
 *   General          name, which way Play starts, the LAUNCH OPTIONS line and
 *                    the exact command it adds up to
 *   Compatibility    Linux only: force a Proton or Wine for this game
 *   Controller       where the controller feature is on: what a pad does in this
 *                    game; saved as it changes, not by Save
 *   Installed files  size, folder, exe, uninstall
 *   Builds           Steam's Betas: every build on kryo.to, from any of its
 *                    sources, and keeping the installed one over updates
 *   kryo.to          the page it is linked to, refreshed from there
 *   Logs             every launch's log, to read, copy or send to staff
 * Edits a draft; Save writes it, closing is always cancel.
 */
export function GameProperties({
  game,
  startTab = 'general',
  onSaved,
  onUninstall,
  onOurs,
  onClose,
}: {
  game: LibraryGame
  startTab?: Tab
  onSaved: (game: LibraryGame) => void
  onUninstall: () => void
  /** Our own copy of a build, through the Store's sheet. */
  onOurs: GetOurs
  onClose: () => void
}) {
  const [tab, setTab] = useState<Tab>(startTab)
  const { on: padsOn } = usePadStore()
  const [draft, setDraft] = useState<LibraryGame>(game)
  const opened = useRef(draft)
  const usualUpdates = !!useSettings()?.autoUpdateGames
  const [preview, setPreview] = useState('')
  const [size, setSize] = useState<number | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [artBusy, setArtBusy] = useState(false)
  const [link, setLink] = useState(game.slug ? `kryo.to/game/${game.slug}` : '')
  const [languages, setLanguages] = useState<string[]>([])
  const set = <K extends keyof LibraryGame>(key: K, value: LibraryGame[K]) => setDraft((d) => ({ ...d, [key]: value }))

  // Repair (a tab of this dialog) changes the game's source while it is open;
  // show the source it now runs, not the one it had when the dialog opened.
  useEffect(() => {
    setDraft((d) => (d.source === game.source ? d : { ...d, source: game.source }))
  }, [game.source])

  const previewEntry = startEntry(draft)
  useEffect(() => {
    const t = setTimeout(() => {
      library.preview(draft, previewEntry).then(setPreview).catch((e: unknown) => setPreview(errorText(e)))
    }, 150)
    return () => clearTimeout(t)
  }, [draft, previewEntry])

  useEffect(() => {
    void library.languages(game.installDir).then(setLanguages).catch(() => {})
  }, [game.installDir])

  // What else in the folder Play could start, offered under Executable, so
  // changing it needs no file dialog (one that never opened left RDR2 stuck, KB-0288).
  const [startFiles, setStartFiles] = useState<string[]>([])
  useEffect(() => {
    void library.startFiles(draft.installDir).then(setStartFiles).catch(() => setStartFiles([]))
  }, [draft.installDir])
  const exeOptions = (() => {
    const current = draft.executable.replace(/\\/g, '/')
    const list = startFiles.some((f) => f.toLowerCase() === current.toLowerCase()) || !current ? startFiles : [current, ...startFiles]
    return list.map((f) => ({ value: f, label: f }))
  })()
  const pickStartFile = (rel: string) => {
    const root = draft.installDir.replace(/[\\/]+$/, '')
    setDraft((d) => withExecutable(d, `${root}/${rel}`))
  }

  useEffect(() => {
    if (tab !== 'files' || size != null) return
    void library.diskSize(draft.installDir).then(setSize).catch(() => setSize(0))
  }, [tab, size, draft.installDir])

  const t = useT()
  /** DLC and languages ticked anew in Installed files; null: as they are. */
  const [parts, setParts] = useState<ReadonlySet<string> | null>(null)

  const touched = draft !== opened.current || !!parts

  async function save() {
    setBusy(true)
    setError(null)
    try {
      const saved = await library.save(draft)
      if (parts) await downloads.setParts(game.id, [...parts])
      onSaved(saved)
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }

  async function relink() {
    const slug = slugFrom(link)
    setError(null)
    if (!slug) {
      set('slug', null)
      return
    }
    setBusy(true)
    try {
      const c = await fetchCatalogGame(slug, { ask: true })
      setDraft((d) => ({
        ...d,
        slug,
        cover: c.cover ?? d.cover,
        hero: c.hero ?? d.hero,
        entries: c.entries,
        defaultArgs: c.defaultArgs,
        source: c.source,
        executable: c.executable || d.executable,
        short: c.short ?? d.short,
        developer: c.developer ?? d.developer,
        nsfw: c.nsfw,
        preferredEntry: null,
        askEachTime: false,
      }))
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }

  async function browseExe() {
    if (!isTauri()) return
    const picked = await pickPath({ defaultPath: draft.installDir, extensions: startFileTypes() }).catch((e: unknown) => {
      setError(`The file picker did not open: ${errorText(e)}`)
      return null
    })
    if (typeof picked !== 'string') return
    setDraft((d) => withExecutable(d, picked))
  }

  const windows = isWindowsHost()
  const preset = presetFor(draft.source)
  // Behind the same account flag as Settings > Devices, after General's neighbours.
  const tabs = padsOn ? ([...TABS.slice(0, 2), ['controller', 'Controller'], ...TABS.slice(2)] as readonly (readonly [Tab, string])[]) : TABS

  const choiceRow = (selected: boolean, onClick: () => void, title: React.ReactNode, sub?: React.ReactNode, key?: string) => (
    <button
      key={key}
      type="button"
      role="radio"
      aria-checked={selected}
      onClick={onClick}
      className={cn(
        'grid gap-0.5 border p-3 text-left transition-colors',
        selected ? 'border-foreground bg-secondary' : 'border-border hover:border-foreground/50',
      )}
    >
      <span className="text-xs font-bold text-foreground">{title}</span>
      {sub ? <span className="kryo-ascii-art text-[11px] text-muted-foreground">{sub}</span> : null}
    </button>
  )

  return (
    <Modal
      title={game.title}
      onClose={onClose}
      wide
      fill
      footer={
        <>
          {error ? (
            <p className="grow text-xs text-destructive">{kdnText(t, error)}</p>
          ) : (
            <p className="grow text-xs text-muted-foreground">{tab === 'controller' && touched ? 'You have changes on the other pages.' : null}</p>
          )}
          {/* The controller page saves by itself: with nothing else changed there is nothing to save or cancel. */}
          {tab === 'controller' && !touched ? (
            <Button variant="primary" onClick={onClose}>
              Done
            </Button>
          ) : (
            <>
              <Button variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button variant="primary" disabled={busy || artBusy} onClick={() => save()}>
                Save
              </Button>
            </>
          )}
        </>
      }
    >
      <Panes tabs={tabs} current={tab} onChange={setTab}>
        {tab === 'artwork' ? <ArtworkEditor title={draft.title} value={draft} adult={draft.nsfw} onChange={(art) => setDraft((d) => ({ ...d, ...art }))} onBusy={setArtBusy} /> : null}
        {tab === 'general' ? (
          <>
            <Section title="Name">
              <input className={inputCls} aria-label="Name" value={draft.title} onChange={(e) => set('title', e.target.value)} />
            </Section>
            <Section
              title="In-game name"
              hint={
                /kryoto online/i.test(draft.source ?? '')
                  ? 'This build plays through Kryoto Online, which uses your Steam name. This only changes it where the build has its own emulator files.'
                  : 'Written into the game\'s emulator files each time it starts.'
              }
            >
              <div className="grid gap-2">
                <Segmented
                  value={draft.playerNameMode ?? 'settings'}
                  options={[
                    { value: 'settings', label: 'Same as Settings' },
                    { value: 'account', label: 'K// username' },
                    { value: 'custom', label: 'Custom' },
                    { value: 'build', label: "Game's own" },
                  ]}
                  onChange={(v) => set('playerNameMode', v === 'settings' ? null : v)}
                />
                {draft.playerNameMode === 'custom' ? (
                  <input
                    className={inputCls}
                    value={draft.playerName ?? ''}
                    maxLength={PLAYER_NAME_MAX}
                    placeholder="Your name in this game"
                    aria-label="Your name in this game"
                    spellCheck={false}
                    onChange={(e) => set('playerName', e.target.value)}
                  />
                ) : null}
              </div>
            </Section>
            <Section
              title="Language"
              hint={languages.length ? 'Written into the game\'s emulator files each time it starts. These are the languages this build has.' : 'Written into the game\'s emulator files each time it starts. It only changes if the game has that language.'}
            >
              <Dropdown
                label="Language"
                value={draft.gameLanguage ?? 'settings'}
                options={[
                  { value: 'settings', label: 'Same as Settings' },
                  { value: '', label: "Game's own" },
                  ...GAME_LANGUAGES.filter((l) => !languages.length || languages.includes(l.value) || l.value === draft.gameLanguage),
                ]}
                onChange={(v) => set('gameLanguage', v === 'settings' ? null : v)}
              />
            </Section>
            {hasChoice(draft) ? (
              <Section title="When you press Play">
                <div role="radiogroup" aria-label="When you press Play" className="grid gap-2">
                  {waysToPlay(draft).map((w) =>
                    choiceRow(
                      !draft.askEachTime && startEntry(draft) === w.entry,
                      () => setDraft((d) => ({ ...d, preferredEntry: w.entry, askEachTime: false })),
                      <span className="flex items-center gap-2">
                        {w.vr ? <Glasses className="size-3.5" /> : <Play className="size-3.5" />}
                        {w.label}
                      </span>,
                      w.detail,
                      String(w.entry ?? 'normal'),
                    ),
                  )}
                  {choiceRow(draft.askEachTime, () => set('askEachTime', true), 'Ask every time', undefined, 'ask')}
                </div>
              </Section>
            ) : null}
            {draft.slug && !draft.launcher ? (
              <Section title={t('updates.setting')} hint={t('updates.hint')}>
                {draft.unverified || draft.keepFiles || (draft.pinnedVersion && draft.pinnedVersion === draft.version) ? (
                  <p className="text-xs text-muted-foreground">{t(draft.unverified ? 'updates.ownFile' : 'updates.held')}</p>
                ) : (
                  <Segmented
                    label={t('updates.setting')}
                    value={(draft.autoUpdate ?? usualUpdates) ? 'auto' : 'ask'}
                    options={[{ value: 'auto', label: t('updates.automatic') }, { value: 'ask', label: t('updates.ask') }]}
                    onChange={(v) => set('autoUpdate', v === 'auto')}
                  />
                )}
              </Section>
            ) : null}
            <Section title="Executable" hint="The file Play starts. Change it when the game only starts from a different .exe in its folder.">
              <div className="flex items-center gap-2">
                {exeOptions.length > 1 ? (
                  <Dropdown
                    className="min-w-0 grow"
                    label="File Play starts"
                    value={draft.executable.replace(/\\/g, '/')}
                    options={exeOptions}
                    onChange={pickStartFile}
                  />
                ) : (
                  <span className="kryo-ascii-art grow select-text break-all text-[11px] text-muted-foreground">{draft.executable || 'None set'}</span>
                )}
                <Button onClick={() => browseExe()}>{exeOptions.length > 1 ? 'Browse' : 'Change'}</Button>
              </div>
              {windows ? (
                <Check
                  checked={!!draft.runAsAdmin}
                  onChange={(v) => set('runAsAdmin', v)}
                  label="Run as administrator (Windows asks each time you press Play)"
                />
              ) : null}
            </Section>
            <Section
              title="Launch options"
              hint={
                <>
                  Same as Steam&apos;s box: extra arguments like <code className="kryo-ascii-art text-foreground">-windowed</code>, or{' '}
                  <code className="kryo-ascii-art text-foreground">NAME=value %command% -args</code> to set environment
                  variables and wrap the game.
                </>
              }
            >
              <textarea
                rows={2}
                spellCheck={false}
                value={draft.launchOptions}
                onChange={(e) => set('launchOptions', e.target.value)}
                className="kryo-ascii-art kryo-radius min-h-16 w-full resize-y border border-border bg-background p-3 text-xs text-foreground outline-none focus:border-foreground"
              />
              {!windows ? (
              <div className="flex flex-wrap gap-2">
                {PRESETS.map((p) => (
                  <Button key={p.id} size="sm" title={p.line} onClick={() => set('launchOptions', p.line)}>
                    {p.label}
                    {preset?.id === p.id ? ' · this release' : ''}
                  </Button>
                ))}
                {draft.launchOptions ? (
                  <Button size="sm" variant="ghost" onClick={() => set('launchOptions', '')}>
                    Clear
                  </Button>
                ) : null}
              </div>
              ) : null}
            </Section>
            {!windows ? (
              <Section title="MangoHud" hint="The frame rate and load overlay, for this game alone. It shows when MangoHud is installed.">
                <Segmented
                  label="MangoHud in this game"
                  value={draft.mangohud == null ? 'settings' : draft.mangohud ? 'on' : 'off'}
                  options={[
                    { value: 'settings', label: 'Same as Settings' },
                    { value: 'on', label: 'On' },
                    { value: 'off', label: 'Off' },
                  ]}
                  onChange={(v) => set('mangohud', v === 'settings' ? null : v === 'on')}
                />
              </Section>
            ) : null}
            <Section title="Play runs">
              <CommandLine text={preview || '...'} />
            </Section>
            <Section title="Hidden" hint="Moves it to Hidden in your Library. Nobody else sees that you have or play it, and Kryoto keeps it off Discord. It still runs and updates. Collections you share stay as they are.">
              <Check checked={!!game.hidden} onChange={(on) => void library.setHidden([game.id], on).catch((e) => setError(errorText(e)))} label="Hide this game" />
              <p className="text-[11px] text-muted-foreground">Discord can also spot a running game by itself. To stop that, turn off sharing your activity in Discord's own settings, under Activity Privacy.</p>
            </Section>
            <Section title="Discord">
              <DiscordChip id={game.id} />
            </Section>
          </>
        ) : null}

        {tab === 'compat' ? (
          <>
            <Check
              checked={draft.compatTool != null}
              onChange={(v) => set('compatTool', v ? (draft.compatTool ?? '') : null)}
              label="Force the use of a specific compatibility tool"
            />
            {draft.compatTool != null ? (
              <CompatPicker value={draft.compatTool || null} onChange={(v) => set('compatTool', v ?? '')} autoLabel="The default" />
            ) : (
              <p className="text-xs text-muted-foreground">
                Uses the one in{' '}
                <button
                  type="button"
                  className="text-foreground underline-offset-2 hover:underline"
                  onClick={() => {
                    onClose()
                    openSettingsSection('compat', 'run-windows-games-with')
                  }}
                >
                  Settings, Running games
                </button>
                .
              </p>
            )}
            <Check
              checked={draft.applyOverrides}
              onChange={(v) => set('applyOverrides', v)}
              label={preset ? `Load the ${preset.label} files this release needs` : "Load the files this release's online layer needs"}
            />
          </>
        ) : null}

        {tab === 'files' ? (
          <>
            <PartsSection game={game} picked={parts} onPick={setParts} />
            <VerifyFiles game={game} running={false} />
            <Section title="Size on disk">
              <p className="text-sm text-foreground">{size == null ? 'Measuring...' : formatBytes(size)}</p>
            </Section>
            <Section title="Folder">
              <div className="flex items-center gap-2">
                <span className="kryo-ascii-art grow select-text break-all text-[11px] text-muted-foreground">{draft.installDir}</span>
                <Button onClick={() => library.openFolder(draft.installDir)}>
                  <FolderOpen className="size-3.5" />
                  Open folder
                </Button>
              </div>
            </Section>
            {draft.version ? (
              <Section title="Installed build">
                <p className="text-sm text-foreground">{draft.version}</p>
              </Section>
            ) : null}
            <Section
              title="Keep my files"
              hint="For a game you changed, like a mod or an online fix: Kryoto stops offering updates and asking to repair it, and Play always starts what is in the folder. Turn it off to get updates again."
            >
              <Check checked={!!draft.keepFiles} onChange={(v) => set('keepFiles', v)} label="Keep my files as they are" />
            </Section>
            <Section title="Uninstall">
              <Button variant="danger" className="w-fit" onClick={onUninstall}>
                <Trash2 className="size-3.5" />
                Uninstall
              </Button>
            </Section>
          </>
        ) : null}

        {tab === 'repair' ? (
          <>
            {/* Emulator and Online fix (kryo.to's own fix first, then online-fix.me's), off with the auto-fixer. */}
            <GameRepair gameId={game.id} slug={game.slug} onLeave={onClose} view="row" onGetFix={() => onOurs(null)} />
            {/* Outside GameRepair: a release the auto-fixer is off for still has its files checked. */}
            <FilesRow
              game={game}
              running={false}
              onGetFiles={() => {
                onClose()
                onOurs(null)
              }}
            />
          </>
        ) : null}
        {tab === 'versions' ? (
          draft.slug ? (
            <Section title="Builds">
              <VersionsList
                slug={draft.slug}
                title={draft.title}
                installed={draft.version}
                pinned={draft.pinnedVersion ?? null}
                onPin={(v) => set('pinnedVersion', v)}
                onOurs={(id) => {
                  onClose()
                  onOurs(id)
                }}
                onError={setError}
                onStarted={onClose}
              />
            </Section>
          ) : (
            <Section title="Builds" hint="Link this game to its kryo.to page (the kryo.to tab) to see its builds." >
              <Button className="w-fit" onClick={() => setTab('kryoto')}>Link it</Button>
            </Section>
          )
        ) : null}

        {tab === 'kryoto' ? (
          <>
            <Section
              title="Game page"
              hint="Linking brings in the art, the release's launch settings and every way Steam starts it. Refresh picks up changes made on kryo.to since."
            >
              <div className="flex gap-2">
                <input className={inputCls} aria-label="Game page" value={link} placeholder="kryo.to/game/..." onChange={(e) => setLink(e.target.value)} />
                <Button disabled={busy} onClick={() => relink()}>
                  {draft.slug && slugFrom(link) === draft.slug ? 'Refresh' : 'Link'}
                </Button>
              </div>
            </Section>
            {draft.source ? (
              <Section title="Release">
                <p className="text-xs text-foreground">{draft.source}</p>
              </Section>
            ) : null}
          </>
        ) : null}
        {tab === 'controller' ? <GameController game={game} onGeneral={() => setTab('general')} /> : null}
        {tab === 'logs' ? <GameLogs id={game.id} /> : null}
      </Panes>
    </Modal>
  )
}

/** Its DLC and languages, as in the Add-ons & DLC card; nothing for a game without any. */
function PartsSection({ game, picked, onPick }: { game: LibraryGame; picked: ReadonlySet<string> | null; onPick: (next: ReadonlySet<string> | null) => void }) {
  const t = useT()
  const parts = useGameParts(game)
  if (!parts.length) return null
  return (
    <Section title={t('kdn.parts.title')} hint={t('kdn.parts.hint')}>
      <GameParts game={game} choices={parts} draft={{
          picked,
          // Ticked back to what is installed: nothing to save.
          onPick: (next) => onPick(parts.every((c) => next.has(c.id) === c.ticked) ? null : next),
        }} />
    </Section>
  )
}
