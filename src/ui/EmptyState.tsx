import type { ReactNode } from 'react'
import { PixelScene, type SceneName } from '@/ui/pixel-scene'

/** An empty page: a small pixel drawing (`pixel-scene.tsx`), a heading, a line, and what to do next. */
export function EmptyState({ scene, title, body, children }: { scene: SceneName; title: string; body?: string; children?: ReactNode }) {
  return (
    <div className="grid grow place-content-center justify-items-center gap-5 p-8 text-center">
      <PixelScene name={scene} className="text-foreground" />
      <div className="grid gap-1.5">
        <p className="text-sm font-bold text-foreground">{title}</p>
        {body ? <p className="max-w-sm text-xs leading-relaxed text-muted-foreground">{body}</p> : null}
      </div>
      {children ? <div className="flex flex-wrap justify-center gap-2">{children}</div> : null}
    </div>
  )
}
