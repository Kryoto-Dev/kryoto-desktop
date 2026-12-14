import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, FileArchive, FolderOpen, Library } from '@/ui/pixel-icons'
import { AsciiBar, Button, Modal } from '@/ui'
import { errorText } from '@/lib/bridge'
import { downloads as api, formatBytes } from '@/lib/downloads'
import { fileVerdict, type ArchiveLook } from '@/lib/from-file'
import { adultBlur, useShowAdult } from '@/lib/adult'
import { artSrc, artTint } from '@/lib/art'
import { Picture, TitleCard } from '@/ui/Picture'
import { GameSearch } from '@/library/AddGameDialog'
import { useT } from '@/i18n'
import { ArchiveDrop, pickArchive } from '@/downloads/ArchiveDrop'

export { ArchiveDrop, pickArchive }

/**
 * Install from a file: a game's archive the player already downloaded (from
 * kryo.to in a browser, or a mirror), installed from where it is instead of
 * downloaded again (src-tauri from_file.rs). The file's name says which game
 * when it can; else the player picks it. One press then queues it in
 * Downloads, where it is checked against kryo.to's copy and unpacked like any
 * download.
 */
export function InstallFromFile({
  path,
  slug,
  onClose,
  onStarted,
  onOpenCatalog,
}: {
  path: string
  /** The game, when the player came from its page. */
  slug: string | null
  onClose: () => void
  /** Queued: Downloads shows it from here. */
  onStarted: () => void
  /** An add-on whose game is not installed: that game's page, to install it first. */
  onOpenCatalog: (slug: string) => void
}) {
  const t = useT()
  const showAdult = useShowAdult()
  const [file, setFile] = useState(path)
  const [chosen, setChosen] = useState<string | null>(slug)
  const [look, setLook] = useState<ArchiveLook | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  // "Which game is this?": by itself when the name says nothing, or "Not this game?".
  const [searching, setSearching] = useState(false)
  const [query, setQuery] = useState('')
  const input = useRef<HTMLInputElement | null>(null)

  useEffect(() => {
    let live = true
    setLook(null)
    setError(null)
    api
      .look(file, chosen)
      .then((l) => {
        if (!live) return
        setLook(l)
        setSearching(!l.slug)
      })
      .catch((e: unknown) => live && setError(errorText(e)))
    return () => {
      live = false
    }
  }, [file, chosen])

  useEffect(() => {
    if (searching) requestAnimationFrame(() => input.current?.focus())
  }, [searching])

  const another = async () => {
    setError(null)
    try {
      const picked = await pickArchive(t)
      if (picked) {
        setFile(picked)
        setChosen(slug)
      }
    } catch (e) {
      setError(t('downloads.file.pickerFailed', { error: errorText(e) }))
    }
  }

  const verdict = look ? fileVerdict(look) : null
  const install = async (anyway: boolean) => {
    if (!look?.slug) return
    setBusy(true)
    setError(null)
    try {
      await api.installFile(look.path, look.slug, look.title, anyway)
      onStarted()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }

  const name = look?.fileName ?? file.split(/[\\/]/).pop() ?? file
  const facts = look ? [look.addon, look.addon ? null : look.version ? t('downloads.meta.build', { version: look.version }) : null, formatBytes(look.size)].filter(Boolean).join(' · ') : ''

  return (
    <Modal
      title={t('downloads.installFromFile')}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" disabled={busy} onClick={() => void another()}>
            <FolderOpen className="size-3.5" />
            {t('downloads.file.anotherFile')}
          </Button>
          {look && verdict?.kind === 'needs-game' && look.slug ? (
            <Button variant="primary" onClick={() => onOpenCatalog(look.slug!)}>
              <Library className="size-3.5" />
              {t('downloads.openGame', { title: look.title ?? t('downloads.file.theGame') })}
            </Button>
          ) : null}
          {look && verdict?.kind === 'install' && !searching ? (
            <Button variant="primary" disabled={busy} onClick={() => void install(verdict.anyway)}>
              <FileArchive className="size-3.5" />
              {busy ? t('downloads.file.adding') : verdict.button}
            </Button>
          ) : null}
        </>
      }
    >
      <p className="flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
        <FileArchive className="size-3.5 shrink-0" />
        <span className="truncate text-foreground" title={look?.path ?? file}>
          {name}
        </span>
      </p>
      {!look && !error ? (
        <div role="status" className="grid gap-1">
          <AsciiBar fraction={null} cells={18} showPct={false} className="text-muted-foreground" />
          <span className="text-xs text-muted-foreground">{t('downloads.file.looking')}</span>
        </div>
      ) : null}
      {look && look.slug && !searching ? (
        <div className="flex gap-4">
          <Picture
            src={artSrc(look.cover)}
            tint={artTint([look.cover])}
            blur={adultBlur(look.nsfw, showAdult)}
            retry
            className="w-20 shrink-0"
            style={{ aspectRatio: '2 / 3', borderRadius: 'min(var(--kryo-radius), 8px)' }}
            fallback={<TitleCard title={look.title ?? look.slug} />}
          />
          <div className="grid content-center gap-1">
            <b className="text-base text-foreground">{look.title ?? look.slug}</b>
            <span className="text-xs text-muted-foreground">{facts}</span>
            <p className="text-xs leading-relaxed text-muted-foreground">{verdict?.line}</p>
            <button
              type="button"
              onClick={() => {
                setQuery(look.title ?? '')
                setSearching(true)
              }}
              className="kryo-square w-fit text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
            >
              {t('downloads.file.notThisGame')}
            </button>
          </div>
        </div>
      ) : null}
      {look && searching ? (
        <>
          <p className="text-xs leading-relaxed text-muted-foreground">
            {verdict?.kind === 'pick' ? verdict.line : t('downloads.file.whichGame')}
          </p>
          <GameSearch
            inputRef={input}
            query={query}
            onQuery={setQuery}
            onPick={(picked) => {
              setSearching(false)
              if (picked === look.slug) return
              setChosen(picked)
            }}
          />
          {look.slug ? (
            <Button variant="ghost" size="sm" className="w-fit" onClick={() => setSearching(false)}>
              <ArrowLeft className="size-3" />
              {t('downloads.file.back')}
            </Button>
          ) : null}
        </>
      ) : null}
      {error ? (
        <p role="alert" className="text-xs leading-relaxed text-destructive">
          {error}
        </p>
      ) : null}
      <p className="text-[11px] text-muted-foreground">{t('downloads.file.staysNote')}</p>
    </Modal>
  )
}
