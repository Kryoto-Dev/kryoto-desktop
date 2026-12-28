import { useEffect, useSyncExternalStore } from 'react'
import { call } from '@/lib/bridge'
import { downloads } from '@/lib/downloads'
import { accountFetch } from '@/lib/friends'
import { logWarn } from '@/lib/log'
import { nodeFit, type NodeFit } from '@/lib/node-fit'
import type { LibraryFolder } from '@/downloads/FolderChoice'

export { NODE_INVITE, type NodeFit } from '@/lib/node-fit'

/** The new-setting id of the suggestion (ui/FeatureNotice.tsx `NEW_IN_SETTINGS`). */
export const NODE_INVITE_ID = 'node-invite'

/**
 * "Your PC could run a Kryoto node", in Settings > Downloads > Kryoto Nodes,
 * never a pop-up. Shown only when this PC measured up (lib/node-fit.ts) and
 * kryo.to says the account may apply and is no keeper yet (`GET
 * /api/nodes/keeper`, `role: false`; a 404 there is Kryoto Nodes not open to
 * the account). Asked once a session, a while after the start, and again
 * when the Kryoto Nodes settings are opened.
 */
let fit: NodeFit | null = null
let asking: Promise<void> | null = null
let lastAsked = 0
const listeners = new Set<() => void>()

function publish(next: NodeFit | null) {
  if (next?.bitsPerSec === fit?.bitsPerSec && next?.freeBytes === fit?.freeBytes && next?.ssd === fit?.ssd) return
  fit = next
  for (const l of listeners) l()
}

async function measure(): Promise<NodeFit | null> {
  const [rows, folders] = await Promise.all([downloads.list(), call<LibraryFolder[]>('storage_folders')])
  const found = nodeFit(rows, folders)
  if (!found) return null
  const answer = await accountFetch({ method: 'GET', path: '/api/nodes/keeper' })
  const keeper = (answer.keeper ?? null) as { role?: unknown } | null
  return keeper?.role === false ? found : null
}

/** Look again; at most once a minute. */
export function checkNodeInvite(): Promise<void> {
  if (asking) return asking
  if (Date.now() - lastAsked < 60_000) return Promise.resolve()
  lastAsked = Date.now()
  asking = measure()
    .then(publish)
    .catch((e: unknown) => {
      // Signed out, the Store not on kryo.to yet, or Kryoto Nodes not open to the account: nothing to suggest.
      publish(null)
      logWarn('node-invite', `not asked: ${String(e)}`)
    })
    .finally(() => {
      asking = null
    })
  return asking
}

/** What the suggestion says, or null when there is none. `active`: signed in (a guest cannot apply). */
export function useNodeInvite(active: boolean): NodeFit | null {
  const now = useSyncExternalStore(
    (l) => {
      listeners.add(l)
      return () => listeners.delete(l)
    },
    () => fit,
  )
  useEffect(() => {
    if (!active) return
    // Not in the first moments: the Store is still loading kryo.to, and the start has enough to do.
    const timer = window.setTimeout(() => void checkNodeInvite(), 20_000)
    return () => window.clearTimeout(timer)
  }, [active])
  return active ? now : null
}
