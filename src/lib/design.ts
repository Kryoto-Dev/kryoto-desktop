import { useSyncExternalStore } from 'react'
import type { Design } from '@/lib/settings'

/**
 * The design the window shows now (`data-design` on <html>, stamped by
 * lib/settings.ts), for the few parts that draw something different on Shelf
 * rather than only looking different (an image's loading state). One watcher
 * for the whole window, however many parts ask.
 */
const listeners = new Set<() => void>()
let watcher: MutationObserver | null = null

function subscribe(fn: () => void) {
  listeners.add(fn)
  if (!watcher && typeof MutationObserver !== 'undefined') {
    watcher = new MutationObserver(() => listeners.forEach((l) => l()))
    watcher.observe(document.documentElement, { attributes: true, attributeFilter: ['data-design'] })
  }
  return () => {
    listeners.delete(fn)
    if (!listeners.size) {
      watcher?.disconnect()
      watcher = null
    }
  }
}

export function currentDesign(): Design {
  return typeof document !== 'undefined' && document.documentElement.dataset.design === 'classic' ? 'classic' : 'shelf'
}

export function useDesign(): Design {
  return useSyncExternalStore(subscribe, currentDesign, () => 'shelf')
}
