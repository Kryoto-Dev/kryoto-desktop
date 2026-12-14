/**
 * The Online add-on (Kryoto Online over the release, as Forge publishes it:
 * label "Online add-on", source "Kryoto Online"), the only add-on held back
 * where it does nothing. The same test as kryo.to's `isKryotoOnlineAddon`
 * (lib/online-addon.ts).
 *
 * An Online-Fix fix has "online" in its name too and is listed like any other
 * add-on: matching any "online" hid one uploaded to an OFME game (KB-0392).
 */
export function isKryotoOnlineAddon(a: { label?: string | null; source?: string | null }): boolean {
  return /kryoto ?online|\bkryotoo\b/i.test(a.source ?? '') || /^\s*online add-?on\s*$/i.test(a.label ?? '')
}
