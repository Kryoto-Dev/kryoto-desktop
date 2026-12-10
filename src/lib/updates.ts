import { useSyncExternalStore } from 'react'
import { isOnline, whenOnline } from '@/lib/online'
import { getVersion } from '@tauri-apps/api/app'
import { relaunch } from '@tauri-apps/plugin-process'
import { check as tauriCheck, Update } from '@tauri-apps/plugin-updater'
import { call, errorText, isTauri } from '@/lib/bridge'
import { IS_PREVIEW_BUILD } from '@/lib/endpoint'
import type { useT } from '@/i18n'

/**
 * The in-app updater, the same way Kryoto Forge does it (kryoto-forge
 * src/lib/updates.ts): one store outside the component tree, so the prompt on
 * launch and "Check for updates" in About can never download the same
 * installer twice, and errors are kept rather than swallowed.
 *
 * Where it looks: `latest.json` on the newest GitHub release
 * (`plugins.updater` in tauri.conf.json), written by the release workflow and
 * signed with the key whose public half is in that file. When GitHub cannot be
 * reached (a network that filters it), kryo.to's copy of the same release,
 * over this app's own way past such networks (src-tauri update_mirror.rs).
 * When nothing works, the player is told so in plain words with the direct
 * download (`DIRECT_DOWNLOAD`), never left with nothing.
 */

/** The newest release's page, where the installer can be downloaded by hand. */
export const DIRECT_DOWNLOAD = IS_PREVIEW_BUILD
  ? 'https://github.com/Kryoto-Dev/kryoto-desktop/releases/tag/preview'
  : 'https://github.com/Kryoto-Dev/kryoto-desktop/releases/latest'

export type UpdateStatus = 'idle' | 'checking' | 'current' | 'available' | 'downloading' | 'ready' | 'failed'

export type UpdateState = {
  status: UpdateStatus
  current: string
  update: Update | null
  error: string | null
  checkedAt: number | null
  got: number
  total: number | null
  /** The last check reached neither GitHub nor kryo.to. */
  unreachable: boolean
}

/**
 * What the shell shows, for the copy after the update to open again (set by
 * the Shell; src-tauri window_place.rs keeps it across the restart).
 */
let currentView: (() => unknown) | null = null
export function setRestartView(get: (() => unknown) | null) {
  currentView = get
}

/**
 * Just before the installer runs: the copy after the update comes back the
 * way this window is, open and on this page, even when this copy was started
 * at sign-in with `--tray`, which the updater passes on to the restart.
 */
async function prepareRestart() {
  let view: string | null = null
  try {
    view = currentView ? JSON.stringify(currentView()) : null
  } catch {
    view = null
  }
  await call('update_restart_prepare', { view }).catch(() => {})
}

/** How often Kryoto Desktop Preview asks for a newer build. */
const PREVIEW_RECHECK_MS = 15 * 60_000

/** latest.json's two AppImage keys, as src-tauri update_target.rs names them (NEWER_KEY, USUAL_KEY). */
export const NEWER_APPIMAGE_KEY = 'linux-x86_64-appimage-glibc2.39'
export const USUAL_APPIMAGE_KEY = 'linux-x86_64-appimage'

/** A check must not spin forever on a server that accepts and then stalls. */
const CHECK_TIMEOUT_MS = 20_000

let state: UpdateState = { status: 'idle', current: '', update: null, error: null, checkedAt: null, got: 0, total: null, unreachable: false }
const listeners = new Set<() => void>()

function set(patch: Partial<UpdateState>) {
  state = { ...state, ...patch }
  for (const l of listeners) l()
}

const busy = () => state.status === 'checking' || state.status === 'downloading' || state.status === 'ready'

let launchChecked = false
let rechecking = false

async function fetchAvailableUpdate(): Promise<Update | null> {
  try {
    return await tauriCheck({ timeout: CHECK_TIMEOUT_MS }).catch((e: unknown) => {
      // The AppImage for newer systems is asked for by a key of its own (src-tauri
      // update_target.rs); a release from before there were two has only the usual one.
      if (!errorText(e).includes(NEWER_APPIMAGE_KEY)) throw e
      return tauriCheck({ timeout: CHECK_TIMEOUT_MS, target: USUAL_APPIMAGE_KEY })
    })
  } catch (e) {
    const first = errorText(e)
    // GitHub out of reach: kryo.to's copy, the app's own way past filters.
    if (!unreachableError(first)) throw { message: first, unreachable: false }
    try {
      return await checkThroughKryoto()
    } catch (e2) {
      throw { message: `${first} (kryo.to: ${errorText(e2)})`, unreachable: true }
    }
  }
}

export const updates = {
  snapshot: () => state,

  async loadVersion() {
    if (state.current || !isTauri()) return
    try {
      set({ current: await getVersion() })
    } catch {
      // Only a label.
    }
  },

  async check() {
    if (!isTauri()) {
      set({ status: 'failed', error: 'The browser preview has no updater. Run the app to check for updates.', checkedAt: Date.now() })
      return
    }
    if (busy()) return
    const prior = state.update
    set({ status: 'checking', error: null, unreachable: false })
    try {
      const found = await fetchAvailableUpdate()
      const next = found && prior && found.version === prior.version ? prior : found
      set({ update: next, status: next ? 'available' : 'current', error: null, checkedAt: Date.now(), got: 0, total: null })
    } catch (e) {
      const err = e as { message?: string; unreachable?: boolean }
      set({
        status: 'failed',
        update: null,
        error: err.message ?? errorText(e),
        checkedAt: Date.now(),
        ...(err.unreachable ? { unreachable: true } : {}),
      })
    }
  },

  /** Once per launch, quietly: an unreachable server is not worth a dialog. */
  /** Once per run, as soon as there is a connection (offline, it waits for one). */
  async checkOnLaunch() {
    if (launchChecked || !isTauri()) return
    if (!isOnline()) {
      void whenOnline().then(() => updates.checkOnLaunch())
      return
    }
    launchChecked = true
    await updates.check()
    // Kryoto Desktop Preview: testers get each new build within minutes,
    // without looking for it (a push to `preview` is a new build).
    if (IS_PREVIEW_BUILD) setInterval(() => void updates.recheck(), PREVIEW_RECHECK_MS)
  },

  /** Asked again on a timer (Preview only): quietly, even if an earlier version was put off. */
  async recheck() {
    if (!isOnline() || busy() || rechecking) return
    if (state.status !== 'available' || !state.update) {
      await updates.check()
      return
    }
    // An update is already available (possibly dismissed with "Later"): check
    // quietly for a newer Preview build without flashing status or clobbering
    // the existing update on a transient error.
    rechecking = true
    try {
      const found = await fetchAvailableUpdate()
      if (busy()) return
      if (!found) {
        set({ update: null, status: 'current', error: null, checkedAt: Date.now(), got: 0, total: null })
      } else if (state.update && found.version === state.update.version) {
        set({ checkedAt: Date.now() })
      } else {
        set({ update: found, status: 'available', error: null, checkedAt: Date.now(), got: 0, total: null })
      }
    } catch {
      // Quiet recheck: keep the already-available update intact on transient failures.
    } finally {
      rechecking = false
    }
  },

  /** Download, install, restart. The restart is the point of no return. */
  async install() {
    const found = state.update
    if (!found || state.status === 'downloading' || state.status === 'ready') return
    set({ status: 'downloading', error: null, got: 0, total: null })
    const run = (u: Update) =>
      prepareRestart().then(() => u.downloadAndInstall((event) => {
        if (event.event === 'Started') set({ total: event.data.contentLength ?? null, got: 0 })
        else if (event.event === 'Progress') set({ got: state.got + event.data.chunkLength })
        else if (event.event === 'Finished') set({ status: 'ready' })
      }))
    try {
      await run(found)
      await relaunch()
    } catch (e) {
      const first = errorText(e)
      // The file could not be fetched from GitHub: the same release through kryo.to.
      // Only while the file was coming: an installer Windows refused (status
      // 'ready') is not something another copy of it gets past.
      if (unreachableError(first) && (state.status as UpdateStatus) === 'downloading') {
        try {
          const again = await checkThroughKryoto()
          if (again) {
            set({ update: again, got: 0, total: null })
            await run(again)
            await relaunch()
            return
          }
        } catch (e2) {
          set({ status: 'failed', error: `${first} (kryo.to: ${errorText(e2)})`, unreachable: true })
          return
        }
      }
      set({ status: 'failed', error: first })
    }
  },
}

/** The update as kryo.to's copy of the release offers it (src-tauri update_mirror.rs). */
async function checkThroughKryoto(): Promise<Update | null> {
  const found = await call<ConstructorParameters<typeof Update>[0] | null>('update_check_mirror')
  return found ? new Update(found) : null
}

/** A failure to reach the server or fetch the file, which another way in might get past. */
export function unreachableError(error: string): boolean {
  const e = error.toLowerCase()
  return [
    'timed out',
    'timeout',
    'dns',
    'connect',
    'network',
    'error sending request',
    'os error 10054',
    'forcibly closed',
    'connection reset',
    'certificate',
    'unknownissuer',
    'handshake',
    'proxy',
  ].some((w) => e.includes(w))
}

function subscribe(cb: () => void) {
  listeners.add(cb)
  return () => {
    listeners.delete(cb)
  }
}

export function useUpdates(): UpdateState {
  return useSyncExternalStore(subscribe, updates.snapshot, updates.snapshot)
}

/** Download progress as 0..1, or null while the size is unknown. */
export function updateFraction(s: UpdateState): number | null {
  if (!s.total || s.total <= 0) return null
  return Math.min(1, s.got / s.total)
}

/**
 * What a failure means, not just what threw. The same cases as Forge's: a
 * signature from a key this build does not trust is a publishing mistake
 * that retrying cannot fix, not a network problem.
 */
export function explainUpdateError(error: string | null, t: ReturnType<typeof useT>): { headline: string; retryable: boolean; manual?: boolean } | null {
  if (!error) return null
  const e = error.toLowerCase()
  // Windows refused to run the downloaded installer: Smart App Control, or a
  // policy set on the PC (application control). Nothing here gets past it.
  if (e.includes('os error 4551') || e.includes('application control')) {
    return {
      headline: t('update.error.blocked'),
      retryable: false,
      manual: true,
    }
  }
  if (e.includes('different key') || e.includes('signature verification failed') || e.includes('unexpected signature algorithm') || e.includes('invalid encoding in minisign')) {
    return {
      headline: t('update.error.untrustedKey'),
      retryable: false,
    }
  }
  if (e.includes('was not found in the response') || e.includes('platforms` object')) {
    return { headline: t('update.error.noBuild'), retryable: false }
  }
  if (e.includes('could not fetch a valid release json')) {
    return { headline: t('update.error.notARelease'), retryable: true }
  }
  if (unreachableError(error)) {
    return {
      headline: t('update.error.unreachable'),
      retryable: true,
      manual: true,
    }
  }
  // Anything else, Windows' own error numbers among them ("The resource id ...
  // is invalid"): said plainly, with the way that always works.
  return { headline: t('update.error.failed'), retryable: true, manual: true }
}
