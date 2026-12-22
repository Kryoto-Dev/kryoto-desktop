import { call, isTauri } from '@/lib/bridge'
import type { NoticeKind } from '@/lib/overlay-notices'
import type { SoundName } from '@/lib/sound'

/**
 * System notifications - the ones Windows and Linux show in the corner, like a
 * browser's. Used for kryo.to's own notifications as they arrive and for the
 * app's news (a game ready to play), so nothing is only in the app.
 *
 * Sent by the native side (`os_notify`), never through a plugin that patches
 * `window.Notification`: the Store's pages must keep the browser's own, or
 * Cloudflare's download check fails (see `system.rs`).
 */
export async function notify(title: string, body?: string, kind: NoticeKind = 'other', sound?: SoundName, about?: string) {
  if (!isTauri()) return
  try {
    // `kind` and `sound`: with the overlay's notices on, Kryoto draws it over
    // the game in front instead (lib/overlay-notices.ts), with that sound; a click on it opens the overlay on `about`.
    await call('os_notify', { title, body: body ?? null, kind, sound: sound ?? null, about: about ?? null })
  } catch {
    /* the system said no; the in-app list still has it */
  }
}
