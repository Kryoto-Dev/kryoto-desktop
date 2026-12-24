import { useEffect, useState } from 'react'
import { useDesign } from '@/lib/design'
import { cn } from '@/lib/utils'
import { isOnline } from '@/lib/online'
import { gameContext } from './context'
import { FileArchive, FolderOpen, Globe, Layers } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Card, Fact, IconButton, Label, Modal, Stat } from '@/ui'
import { fetchCatalogGame, type CatalogGame } from '@/lib/library'
import { isActive, isWorking, phaseOf, progressOf, type Download as DownloadItem } from '@/lib/downloads'
import { errorText } from '@/lib/bridge'
import { byline, compactCount, GameBanner } from '@/library/Art'
import { ListStatusMenu } from '@/library/GamePage'
import { StoreShots } from '@/library/Screenshots'
import type { SavedStatus } from '@/hooks/useSaved'
import { InstallButton, VersionsList, type GetOurs } from '@/library/Versions'
import { VrTag } from '@/library/VrTag'
import { PlayersHere } from '@/library/PlayersHere'
import { useT } from '@/i18n'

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
        setError(isOnline() ? errorText(e) : 'This PC is offline. Its description and art come from kryo.to and show up once the connection is back.'),
      )
    return () => {
      cancelled = true
    }
  }, [slug])

  const title = game?.title ?? fallback.title
  // Unknown counts as adult until kryo.to has said, like the rail's covers.
  const adult = game ? game.nsfw : true
  const going = download && (isActive(download) || download.status === 'paused') ? download : null
  const shelf = useDesign() === 'shelf'

  // Why the download did not start: under the art in Classic, inside the floating card on Shelf.
  const startProblem = installError ? (
    <div className={cn('k-banner kryo-radius grid gap-1 border border-destructive/50 bg-destructive/10 px-3 py-2 text-xs', shelf ? 'basis-full' : 'mx-6 mt-3')}>
      <p className="text-destructive">{installError}</p>
      {/* The download would not start: a copy from the site or a mirror does the same job. */}
      {onInstallFile ? (
        <button type="button" onClick={onInstallFile} className="kryo-square w-fit text-foreground underline-offset-4 hover:underline">
          Already have the file? Install it from your PC
        </button>
      ) : null}
    </div>
  ) : null

  return (
    <section aria-label={title} className="kryo-view-in min-h-0 grow overflow-auto" {...gameContext(onContext)}>
      <GameBanner
        title={title}
        adult={adult}
        pending={!game && !error}
        subtitle={byline(game?.developer, game?.year)}
        chips={game?.genres}
        thaw={going ? progressOf(going) : undefined}
        thawing={going ? isWorking(going) : false}
        banners={[game?.hero, ...(game?.screenshots.slice(0, 1) ?? []), game?.header, fallback.cover]}
        logo={game?.logo}
        caption={
          <span className="flex items-center gap-2">
            <Caption>Not on this PC</Caption>
            <VrTag vr={game?.vr} />
          </span>
        }
      />

      <div className="k-action kryo-radius relative z-10 mx-6 -mt-2 flex flex-wrap items-center gap-6 border border-border bg-card/90 p-4 backdrop-blur">
        {going ? (
          <button type="button" onClick={onDownloads} className="kryo-square grid min-w-56 gap-1.5 text-left" title="Open Downloads">
            <Caption>{going.status === 'paused' ? 'Paused' : phaseOf(t, going)}</Caption>
            <span className="flex items-center gap-3 text-sm text-foreground">
              <AsciiBar fraction={progressOf(going)} cells={shelf ? 32 : 18} />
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

        {/* Shelf: kryo.to's figures for the game, from the answer the page already has; one it lacks is left out. */}
        {shelf && game && (game.rating || game.views || game.downloads || game.size) ? (
          <dl className="flex flex-wrap gap-x-8 gap-y-3">
            {game.rating ? <Stat label="Rating" value={`${game.rating}%`} /> : null}
            {game.views ? <Stat label="Views" value={compactCount(game.views)} /> : null}
            {game.downloads ? <Stat label="Downloads" value={compactCount(game.downloads)} /> : null}
            {game.size ? <Stat label="Size" value={game.size} /> : null}
          </dl>
        ) : null}

        <div className="ml-auto flex gap-2">
          <IconButton label="Builds" onClick={() => setVersions(true)}>
            <Layers className="size-4" />
          </IconButton>
          <IconButton label="Store page" onClick={onStorePage}>
            <Globe className="size-4" />
          </IconButton>
        </div>
        {shelf ? startProblem : null}
      </div>

      {shelf ? null : startProblem}
      {versions ? (
        <Modal title={`${title}: builds`} onClose={() => setVersions(false)}>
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

      {game ? <StoreShots key={slug} title={title} urls={game.screenshots} adult={adult} /> : null}

      <div className="k-game-cols grid items-start gap-4 p-6 lg:grid-cols-[minmax(0,1fr)_320px] [&>*]:min-w-0">
        <div className="grid gap-4">
        <Card>
          <Label className="mb-3">About</Label>
          {error ? (
            <p className="text-sm leading-relaxed text-destructive">{error}</p>
          ) : !game ? (
            <AsciiBar fraction={null} cells={16} showPct={false} className="text-muted-foreground" />
          ) : (
            <p className="text-sm leading-relaxed text-muted-foreground">
              {game.short ?? 'kryo.to has no description for this one yet. Its store page has everything else.'}
            </p>
          )}
        </Card>
        {onWeb ? <PlayersHere slug={slug} onWeb={onWeb} onChat={onChat} /> : null}
        </div>
        <Card className="grid gap-3">
          <Label>Info</Label>
          {game ? (
            <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-xs">
              {game.developer ? <Fact k="Developer" v={game.developer} /> : null}
              {game.source ? <Fact k="Release" v={game.source} /> : null}
              {game.version ? <Fact k="Build" v={game.version} /> : null}
            </dl>
          ) : null}
          {onHaveIt || onInstallFile ? (
            <div className="flex flex-wrap gap-2">
              {onHaveIt ? (
                <Button variant="ghost" size="sm" onClick={onHaveIt} className="w-fit">
                  <FolderOpen className="size-3" />
                  It's on this PC
                </Button>
              ) : null}
              {onInstallFile ? (
                <Button variant="ghost" size="sm" onClick={onInstallFile} className="w-fit">
                  <FileArchive className="size-3" />
                  Install from its .7z
                </Button>
              ) : null}
            </div>
          ) : null}
        </Card>
      </div>
    </section>
  )
}
