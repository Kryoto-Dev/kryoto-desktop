import { useEffect, useRef, useState } from 'react'
import { T, useT } from '@/i18n'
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

/** Each page and its name: a message's key, except kryo.to. */
const TABS = [
  ['general', 'shell.settings.general'],
  ['artwork', 'game.properties.artwork'],
  ...(isWindowsHost() ? [] : ([['compat', 'game.properties.compatibility']] as const)),
  ['files', 'game.properties.installedFiles'],
  // The emulator and the fixes: named for what is switched there, not hidden under Repair.
  ['repair', 'game.menu.emulatorFixes'],
  ['versions', 'game.menu.builds'],
  ['kryoto', 'kryo.to'],
  ['logs', 'game.menu.logs'],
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
    let alive = true
    const t = setTimeout(() => {
      library.preview(draft, previewEntry).then((command) => alive && setPreview(command)).catch((e: unknown) => alive && setPreview(errorText(e)))
    }, 150)
    return () => {
      alive = false
      clearTimeout(t)
    }
  }, [draft, previewEntry])

  useEffect(() => {
    let alive = true
    void library.languages(game.installDir).then((list) => alive && setLanguages(list)).catch(() => {})
    return () => {
      alive = false
    }
  }, [game.installDir])

  // What else in the folder Play could start, offered under Executable, so
  // changing it needs no file dialog (one that never opened left RDR2 stuck, KB-0288).
  const [startFiles, setStartFiles] = useState<string[]>([])
  useEffect(() => {
    let alive = true
    void library.startFiles(draft.installDir).then((list) => alive && setStartFiles(list)).catch(() => alive && setStartFiles([]))
    return () => {
      alive = false
    }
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
      setError(t('game.page.pickerFailed', { reason: errorText(e) }))
      return null
    })
    if (typeof picked !== 'string') return
    setDraft((d) => withExecutable(d, picked))
  }

  const windows = isWindowsHost()
  const preset = presetFor(draft.source)
  // Behind the same account flag as Settings > Devices, after General's neighbours.
  const tabs = padsOn ? ([...TABS.slice(0, 2), ['controller', 'game.menu.controller'], ...TABS.slice(2)] as readonly (readonly [Tab, string])[]) : TABS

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
            <p className="grow text-xs text-muted-foreground">{tab === 'controller' && touched ? t('game.properties.changesElsewhere') : null}</p>
          )}
          {/* The controller page saves by itself: with nothing else changed there is nothing to save or cancel. */}
          {tab === 'controller' && !touched ? (
            <Button variant="primary" onClick={onClose}>
              {t('shell.previewReport.done')}
            </Button>
          ) : (
            <>
              <Button variant="ghost" onClick={onClose}>
                {t('common.cancel')}
              </Button>
              <Button variant="primary" disabled={busy || artBusy} onClick={() => save()}>
                {t('game.notes.save')}
              </Button>
            </>
          )}
        </>
      }
    >
      <Panes tabs={tabs.map(([id, label]) => [id, id === 'kryoto' ? label : t(label)] as const)} current={tab} onChange={setTab}>
        {tab === 'artwork' ? <ArtworkEditor title={draft.title} value={draft} adult={draft.nsfw} onChange={(art) => setDraft((d) => ({ ...d, ...art }))} onBusy={setArtBusy} /> : null}
        {tab === 'general' ? (
          <>
            <Section title={t('shell.sites.name')}>
              <input className={inputCls} aria-label={t('shell.sites.name')} value={draft.title} onChange={(e) => set('title', e.target.value)} />
            </Section>
            <Section
              title={t('game.properties.inGameName')}
              hint={
                /kryoto online/i.test(draft.source ?? '')
                  ? t('game.properties.nameKryotoOnline')
                  : t('game.properties.nameWritten')
              }
            >
              <div className="grid gap-2">
                <Segmented
                  value={draft.playerNameMode ?? 'settings'}
                  options={[
                    { value: 'settings', label: t('game.properties.sameAsSettings') },
                    { value: 'account', label: t('game.properties.kUsername') },
                    { value: 'custom', label: t('game.properties.custom') },
                    { value: 'build', label: t('game.properties.gamesOwn') },
                  ]}
                  onChange={(v) => set('playerNameMode', v === 'settings' ? null : v)}
                />
                {draft.playerNameMode === 'custom' ? (
                  <input
                    className={inputCls}
                    value={draft.playerName ?? ''}
                    maxLength={PLAYER_NAME_MAX}
                    placeholder={t('game.properties.yourNameInThisGame')}
                    aria-label={t('game.properties.yourNameInThisGame')}
                    spellCheck={false}
                    onChange={(e) => set('playerName', e.target.value)}
                  />
                ) : null}
              </div>
            </Section>
            <Section
              title={t('settings.language.title')}
              hint={languages.length ? t('game.properties.languageBuild') : t('game.properties.languageWritten')}
            >
              <Dropdown
                label={t('settings.language.title')}
                value={draft.gameLanguage ?? 'settings'}
                options={[
                  { value: 'settings', label: t('game.properties.sameAsSettings') },
                  { value: '', label: t('game.properties.gamesOwn') },
                  ...GAME_LANGUAGES.filter((l) => !languages.length || languages.includes(l.value) || l.value === draft.gameLanguage),
                ]}
                onChange={(v) => set('gameLanguage', v === 'settings' ? null : v)}
              />
            </Section>
            {hasChoice(draft) ? (
              <Section title={t('game.properties.whenYouPressPlay')}>
                <div role="radiogroup" aria-label={t('game.properties.whenYouPressPlay')} className="grid gap-2">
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
                  {choiceRow(draft.askEachTime, () => set('askEachTime', true), t('game.properties.askEveryTime'), undefined, 'ask')}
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
            <Section title={t('game.properties.executable')} hint={t('game.properties.executableHint')}>
              <div className="flex items-center gap-2">
                {exeOptions.length > 1 ? (
                  <Dropdown
                    className="min-w-0 grow"
                    label={t('game.properties.filePlayStarts')}
                    value={draft.executable.replace(/\\/g, '/')}
                    options={exeOptions}
                    onChange={pickStartFile}
                  />
                ) : (
                  <span className="kryo-ascii-art grow select-text break-all text-[11px] text-muted-foreground">{draft.executable || t('game.page.noneSet')}</span>
                )}
                <Button onClick={() => browseExe()}>{exeOptions.length > 1 ? t('shell.menu.browse') : t('game.page.change')}</Button>
              </div>
              {windows ? (
                <Check
                  checked={!!draft.runAsAdmin}
                  onChange={(v) => set('runAsAdmin', v)}
                  label={t('game.properties.runAsAdmin')}
                />
              ) : null}
            </Section>
            <Section
              title={t('game.properties.launchOptions')}
              hint={
                <T
                  k="game.properties.launchHint"
                  tags={{
                    args: () => <code className="kryo-ascii-art text-foreground">-windowed</code>,
                    line: () => <code className="kryo-ascii-art text-foreground">NAME=value %command% -args</code>,
                  }}
                />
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
                    {preset?.id === p.id ? ` · ${t('game.properties.thisRelease')}` : ''}
                  </Button>
                ))}
                {draft.launchOptions ? (
                  <Button size="sm" variant="ghost" onClick={() => set('launchOptions', '')}>
                    {t('library.sidebar.clear')}
                  </Button>
                ) : null}
              </div>
              ) : null}
            </Section>
            {!windows ? (
              <Section title="MangoHud" hint={t('game.properties.mangohudHint')}>
                <Segmented
                  label={t('game.properties.mangohudInThisGame')}
                  value={draft.mangohud == null ? 'settings' : draft.mangohud ? 'on' : 'off'}
                  options={[
                    { value: 'settings', label: t('game.properties.sameAsSettings') },
                    { value: 'on', label: t('game.properties.on') },
                    { value: 'off', label: t('game.properties.off') },
                  ]}
                  onChange={(v) => set('mangohud', v === 'settings' ? null : v === 'on')}
                />
              </Section>
            ) : null}
            <Section title={t('game.properties.playRuns')}>
              <CommandLine text={preview || '...'} />
            </Section>
            <Section title={t('library.sidebar.hidden')} hint={t('game.properties.hiddenHint')}>
              <Check checked={!!game.hidden} onChange={(on) => void library.setHidden([game.id], on).catch((e) => setError(errorText(e)))} label={t('game.properties.hideThisGame')} />
              <p className="text-[11px] text-muted-foreground">{t('game.properties.discordActivity')}</p>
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
              label={t('game.properties.forceCompat')}
            />
            {draft.compatTool != null ? (
              <CompatPicker value={draft.compatTool || null} onChange={(v) => set('compatTool', v ?? '')} autoLabel={t('game.properties.theDefault')} />
            ) : (
              <p className="text-xs text-muted-foreground">
                <T
                  k="game.properties.compatFromSettings"
                  tags={{
                    link: (c) => (
                      <button
                        type="button"
                        className="text-foreground underline-offset-2 hover:underline"
                        onClick={() => {
                          onClose()
                          openSettingsSection('compat', 'run-windows-games-with')
                        }}
                      >
                        {c}
                      </button>
                    ),
                  }}
                />
              </p>
            )}
            <Check
              checked={draft.applyOverrides}
              onChange={(v) => set('applyOverrides', v)}
              label={preset ? t('game.properties.loadFiles', { label: preset.label }) : t('game.properties.loadOnlineFiles')}
            />
          </>
        ) : null}

        {tab === 'files' ? (
          <>
            <PartsSection game={game} picked={parts} onPick={setParts} />
            <VerifyFiles game={game} running={false} />
            <Section title={t('library.home.sizeOnDisk')}>
              <p className="text-sm text-foreground">{size == null ? t('game.properties.measuring') : formatBytes(size)}</p>
            </Section>
            <Section title={t('game.page.folder')}>
              <div className="flex items-center gap-2">
                <span className="kryo-ascii-art grow select-text break-all text-[11px] text-muted-foreground">{draft.installDir}</span>
                <Button onClick={() => library.openFolder(draft.installDir)}>
                  <FolderOpen className="size-3.5" />
                  {t('game.menu.openFolder')}
                </Button>
              </div>
            </Section>
            {draft.version ? (
              <Section title={t('game.properties.installedBuild')}>
                <p className="text-sm text-foreground">{draft.version}</p>
              </Section>
            ) : null}
            <Section
              title={t('game.page.keepMyFiles')}
              hint={t('game.properties.keepMyFilesHint')}
            >
              <Check checked={!!draft.keepFiles} onChange={(v) => set('keepFiles', v)} label={t('game.properties.keepMyFilesAsThey')} />
            </Section>
            <Section title={t('game.menu.uninstall')}>
              <Button variant="danger" className="w-fit" onClick={onUninstall}>
                <Trash2 className="size-3.5" />
                {t('game.menu.uninstall')}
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
            <Section title={t('game.menu.builds')}>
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
            <Section title={t('game.menu.builds')} hint={t('game.properties.linkForBuilds')} >
              <Button className="w-fit" onClick={() => setTab('kryoto')}>{t('game.properties.linkIt')}</Button>
            </Section>
          )
        ) : null}

        {tab === 'kryoto' ? (
          <>
            <Section
              title={t('game.properties.gamePage')}
              hint={t('game.properties.linkHint')}
            >
              <div className="flex gap-2">
                <input className={inputCls} aria-label={t('game.properties.gamePage')} value={link} placeholder="kryo.to/game/..." onChange={(e) => setLink(e.target.value)} />
                <Button disabled={busy} onClick={() => relink()}>
                  {draft.slug && slugFrom(link) === draft.slug ? t('game.properties.refresh') : t('game.properties.link')}
                </Button>
              </div>
            </Section>
            {draft.source ? (
              <Section title={t('game.page.release')}>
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
