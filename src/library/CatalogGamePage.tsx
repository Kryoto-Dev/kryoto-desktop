import { useEffect, useState } from 'react'
import { isOnline } from '@/lib/online'
import { gameContext } from './context'
import { FileArchive, FolderOpen, Globe, Layers } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Card, Fact, IconButton, Label, Modal } from '@/ui'
import { useT } from '@/i18n'
import { fetchCatalogGame, type CatalogGame } from '@/lib/library'
import { isActive, phaseOf, progressOf, type Download as DownloadItem } from '@/lib/downloads'
import { errorText } from '@/lib/bridge'
import { GameBanner } from '@/library/Art'
import { ListStatusMenu } from '@/library/GamePage'
import type { SavedStatus } from '@/hooks/useSaved'
import { InstallButton, VersionsList, type GetOurs } from '@/library/Versions'
import { VrTag } from '@/library/VrTag'
import { PlayersHere } from '@/library/PlayersHere'

/**
 * A kryo.to game that is on one of your lists but not on this PC, opened in
 * the Library like any other game instead of sending you to the Store: its
 * art, what kryo.to says about it, its place on your list, and Install. The
 * Store page stays one press away for everything else it has.
 *
 * Once it is installed the Library shows its real game page in its place.
 */
export function CatalogGamePage({
  slug,
  fallback,
  download,
  savedStatus,
  onSetStatus,
  onInstall,
  onStorePage,
  onDownloads,
  onContext,
  onHaveIt,
  onInstallFile,
  onWeb,
  onChat,
}: {
  slug: string
  /** What the list already knows, drawn while kryo.to answers. */
  fallback: { title: string; cover: string | null }
  /** Its download, when one is going. */
  download: DownloadItem | null
  savedStatus: SavedStatus | null
  onSetStatus: (status: SavedStatus | null) => void
  /** Our own copy, through the Store's sheet; `releaseId` for a build other than the current one. */
  onInstall: GetOurs
  onStorePage: () => void
  onDownloads: () => void
  onContext?: (x: number, y: number) => void
  /** It is already on this PC: point at its .exe instead of downloading (Add a game). */
  onHaveIt?: () => void
  /** Its .7z is already downloaded (kryo.to in a browser, a mirror): install from that file. */
  onInstallFile?: () => void
  /** Opens a kryo.to page (a path) in the Store view: profiles from Players. */
  onWeb?: (path: string) => void
  /** Opens a chat with this account on the Friends page. */
  onChat?: (username: string) => void
}) {
  const t = useT()
  const [game, setGame] = useState<CatalogGame | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [versions, setVersions] = useState(false)
  const [installError, setInstallError] = useState<string | null>(null)

  useEffect(() => {
    setGame(null)
    setError(null)
    let cancelled = false
    fetchCatalogGame(slug)
      .then((g) => !cancelled && setGame(g))
      .catch((e) =>
        !cancelled &&
        setError(isOnline() ? errorText(e) : t('library.catalog.offline')),
      )
    return () => {
      cancelled = true
    }
  }, [slug, t])

  const title = game?.title ?? fallback.title
  // Unknown counts as adult until kryo.to has said, like the rail's covers.
  const adult = game ? game.nsfw : true
  const going = download && (isActive(download) || download.status === 'paused') ? download : null

  return (
    <section aria-label={title} className="min-h-0 grow overflow-auto" {...gameContext(onContext)}>
      <GameBanner
        title={title}
        adult={adult}
        pending={!game && !error}
        banners={[game?.hero, ...(game?.screenshots.slice(0, 1) ?? []), game?.header, fallback.cover]}
        logo={game?.logo}
        caption={
          <span className="flex items-center gap-2">
            <Caption>{t('library.catalog.notOnPc')}</Caption>
            <VrTag vr={game?.vr} />
          </span>
        }
      />

      <div className="kryo-radius relative z-10 mx-6 -mt-2 flex flex-wrap items-center gap-6 border border-border bg-card/90 p-4 backdrop-blur">
        {going ? (
          <button type="button" onClick={onDownloads} className="kryo-square grid min-w-56 gap-1.5 text-left" title={t('library.catalog.openDownloads')}>
            <Caption>{going.status === 'paused' ? t('library.catalog.paused') : phaseOf(going)}</Caption>
            <span className="flex items-center gap-3 text-sm text-foreground">
              <AsciiBar fraction={progressOf(going)} cells={18} />
            </span>
          </button>
        ) : (
          <InstallButton
            slug={slug}
            title={title}
            onOurs={onInstall}
            onError={setInstallError}
            disabled={!game && !error}
          />
        )}

        <ListStatusMenu status={savedStatus} onSet={onSetStatus} />

        <div className="ml-auto flex gap-2">
          <IconButton label={t('library.common.builds')} onClick={() => setVersions(true)}>
            <Layers className="size-4" />
          </IconButton>
          <IconButton label={t('library.common.storePage')} onClick={onStorePage}>
            <Globe className="size-4" />
          </IconButton>
        </div>
      </div>

      {installError ? (
        <div className="kryo-radius mx-6 mt-3 grid gap-1 border border-destructive/50 bg-destructive/10 px-3 py-2 text-xs">
          <p className="text-destructive">{installError}</p>
          {/* The download would not start: a copy from the site or a mirror does the same job. */}
          {onInstallFile ? (
            <button type="button" onClick={onInstallFile} className="kryo-square w-fit text-foreground underline-offset-4 hover:underline">
              {t('library.catalog.installFromPcLink')}
            </button>
          ) : null}
        </div>
      ) : null}
      {versions ? (
        <Modal title={t('library.common.buildsModalTitle', { title })} onClose={() => setVersions(false)}>
          <VersionsList
            slug={slug}
            title={title}
            installed={null}
            pinned={null}
            onOurs={(id) => {
              setVersions(false)
              onInstall(id)
            }}
            onError={setInstallError}
            onStarted={() => setVersions(false)}
          />
        </Modal>
      ) : null}

      <div className="grid items-start gap-4 p-6 lg:grid-cols-[minmax(0,1fr)_320px] [&>*]:min-w-0">
        <div className="grid gap-4">
        <Card>
          <Label className="mb-3">{t('library.common.about')}</Label>
          {error ? (
            <p className="text-sm leading-relaxed text-destructive">{error}</p>
          ) : !game ? (
            <AsciiBar fraction={null} cells={16} showPct={false} className="text-muted-foreground" />
          ) : (
            <p className="text-sm leading-relaxed text-muted-foreground">
              {game.short ?? t('library.catalog.noDescription')}
            </p>
          )}
        </Card>
        {onWeb ? <PlayersHere slug={slug} onWeb={onWeb} onChat={onChat} /> : null}
        </div>
        <Card className="grid gap-3">
          <Label>{t('library.common.info')}</Label>
          {game ? (
            <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-xs">
              {game.developer ? <Fact k={t('library.common.developer')} v={game.developer} /> : null}
              {game.source ? <Fact k={t('library.common.release')} v={game.source} /> : null}
              {game.version ? <Fact k={t('library.common.build')} v={game.version} /> : null}
            </dl>
          ) : null}
          {onHaveIt || onInstallFile ? (
            <div className="flex flex-wrap gap-2">
              {onHaveIt ? (
                <Button variant="ghost" size="sm" onClick={onHaveIt} className="w-fit">
                  <FolderOpen className="size-3" />
                  {t('library.catalog.onThisPc')}
                </Button>
              ) : null}
              {onInstallFile ? (
                <Button variant="ghost" size="sm" onClick={onInstallFile} className="w-fit">
                  <FileArchive className="size-3" />
                  {t('library.catalog.installFromArchive')}
                </Button>
              ) : null}
            </div>
          ) : null}
        </Card>
      </div>
    </section>
  )
}
