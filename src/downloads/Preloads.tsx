import { useEffect, useState } from 'react'
import { Pause, Play, X } from '@/ui/pixel-icons'
import { AsciiBar, Button, Caption, Label } from '@/ui'
import { call, errorText, isTauri, on } from '@/lib/bridge'
import { formatBytes } from '@/lib/downloads'

/** A preload as preload.rs keeps it: a coming-soon game fetched from Steam before Kryoto's release is out. */
export type Preload = {
  slug: string
  title: string
  appid: string
  buildId: string
  dir: string
  state: 'downloading' | 'paused' | 'ready' | 'installing' | 'failed'
  depots: number
  depotsDone: number
  size: number | null
  error: string | null
  startedAt: number
}

/** The list, kept current by preload.rs's `preloads` event. */
export function usePreloads(): Preload[] {
  const [list, setList] = useState<Preload[]>([])
  useEffect(() => {
    if (!isTauri) return
    let live = true
    let stop: (() => void) | undefined
    void call<Preload[]>('preload_list').then((l) => live && setList(l)).catch(() => {})
    void on<Preload[]>('preloads', (l) => setList(l)).then((fn) => (live ? (stop = fn) : fn()))
    return () => {
      live = false
      stop?.()
    }
  }, [])
  return list
}

const SAID: Record<Preload['state'], string> = {
  downloading: 'Downloading from Steam',
  paused: 'Paused',
  ready: "Preloaded: it installs by itself when Kryoto's release is out",
  installing: "Kryoto's release is out: installing what differs",
  failed: 'Stopped',
}

/** Downloads > Preloads: each with Pause or Resume, and Cancel. */
export function Preloads({ list, onOpenCatalog }: { list: Preload[]; onOpenCatalog: (slug: string) => void }) {
  const [error, setError] = useState<string | null>(null)
  if (!list.length) return null
  const act = (command: string, slug: string) => {
    setError(null)
    void call(command, { slug }).catch((e: unknown) => setError(errorText(e)))
  }
  return (
    <section className="grid gap-3" aria-label="Preloads">
      <Label>Preloads · {list.length}</Label>
      {error ? <p role="alert" className="text-xs text-destructive">{error}</p> : null}
      {list.map((p) => {
        const share = p.depots ? p.depotsDone / p.depots : 0
        return (
          <div key={p.slug} className="kryo-radius grid gap-2 border border-border bg-card px-4 py-3">
            <div className="flex items-center gap-3">
              <button type="button" className="kryo-pill grow truncate text-left text-sm font-bold text-foreground hover:underline" onClick={() => onOpenCatalog(p.slug)}>
                {p.title}
              </button>
              {p.state === 'downloading' ? (
                <Button size="sm" onClick={() => act('preload_pause', p.slug)}>
                  <Pause className="size-3" />
                  Pause
                </Button>
              ) : p.state === 'paused' || p.state === 'failed' ? (
                <Button size="sm" onClick={() => act('preload_start', p.slug)}>
                  <Play className="size-3" />
                  {p.state === 'failed' ? 'Try again' : 'Resume'}
                </Button>
              ) : null}
              {p.state !== 'installing' ? (
                <Button size="sm" variant="ghost" onClick={() => act('preload_cancel', p.slug)} title="Stop preloading. The files go too.">
                  <X className="size-3" />
                  Cancel
                </Button>
              ) : null}
            </div>
            {p.state === 'downloading' || p.state === 'paused' ? <AsciiBar fraction={share} /> : null}
            <Caption>
              {SAID[p.state]}
              {p.state === 'downloading' || p.state === 'paused' ? ` · depot ${Math.min(p.depotsDone + 1, p.depots)} of ${p.depots}` : ''}
              {p.size ? ` · ${formatBytes(p.size)}` : ''}
            </Caption>
            {p.state === 'failed' && p.error ? <p className="text-xs text-destructive">{p.error}</p> : null}
          </div>
        )
      })}
    </section>
  )
}
