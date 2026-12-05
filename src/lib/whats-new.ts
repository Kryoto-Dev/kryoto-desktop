/**
 * Which version What's new is written for (ui/FeatureNotice.tsx `WHATS_NEW`),
 * and the id an update's What's new is recorded under once it is seen
 * (setup/FirstStart.tsx `SETUP_ID`). Pure, for `pnpm test`.
 *
 * The id used to be fixed at `setup-0-3-0`: 0.4.0 then showed nobody
 * anything, and the dialog opened from the account menu listed 0.3.0's news
 * under "What's new in 0.4.x". `whats-new.test.ts` fails when the app's
 * version moves to a new minor and this does not, so a release cannot ship
 * the last one's list again.
 */

/** The major.minor `WHATS_NEW` describes. Rewrite the list when this changes. */
export const WHATS_NEW_FOR = '0.4'

/** `0.4.2` to `0.4`. */
export function minorOf(version: string): string {
  return version.split('.').slice(0, 2).join('.')
}

/** The seen-notice id for the What's new of `minor` (`setup-0-4`). */
export function setupId(minor: string): string {
  return `setup-${minor.replace(/\./g, '-')}`
}
