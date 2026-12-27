import type { Translator } from '../i18n/core'

/**
 * What kdn.rs says, in the player's language. Rust writes its messages in
 * English (they also go in the logs, and the page reads some of them), so each
 * is recognised here and said again from the `kdn.said.*` messages. Anything
 * else comes back as it was. `kdn-text.test.ts` reads kdn.rs and fails when a
 * sentence of its own is not in this list.
 */
type Said = { is: RegExp; key: string; vars?: string[] }

const SAID: Said[] = [
  { is: /^Kryoto's storage could not be reached, so this comes from the mirrors instead\.$/, key: 'kdn.said.mirrorsInstead' },
  { is: /^Some pieces of this game are damaged in Kryoto's storage, so this comes from the mirrors instead\. Kryoto has been told\.$/, key: 'kdn.said.mirrorsDamaged' },
  { is: /^Could not fetch the release's file list: (.*?)\.?$/s, key: 'kdn.said.listFetch', vars: ['reason'] },
  { is: /^kryo\.to sent no key for this game\.$/, key: 'kdn.said.noKey' },
  { is: /^The release's file list was refused: (.*?)\.?$/s, key: 'kdn.said.listRefused', vars: ['reason'] },
  { is: /^The release's file list is not the one kryo\.to named\.$/, key: 'kdn.said.listOther' },
  { is: /^Kryoto's own folder cannot be found\.$/, key: 'kdn.said.ownFolder' },
  { is: /^Could not keep the release's file list: (.*)$/s, key: 'kdn.said.listKeep', vars: ['reason'] },
  { is: /^Could not save the progress: (.*)$/s, key: 'kdn.said.saveProgress', vars: ['reason'] },
  {
    is: /^(\d+) pieces of the game kept arriving damaged\. Something on your connection \(an antivirus scanning downloads, a proxy\) may be changing them; press Retry to try again\.$/,
    key: 'kdn.said.damaged',
    vars: ['count'],
  },
  { is: /^Kryoto's storage could not be reached \((.*)\)\. What arrived is kept: press Retry to carry on\.$/s, key: 'kdn.said.unreachable', vars: ['reason'] },
  // While kryo.to is down: the nodes, then Mocha through dl.kryo.to (nodes/sign.rs).
  { is: /^kryo\.to cannot be reached and no Kryoto Node that answered has this piece of the game\. What arrived is kept: press Retry to carry on\.$/, key: 'kdn.said.nodesOnly' },
  { is: /^kryo\.to cannot be reached, and your Kryoto pass has ended, so the rest of this game cannot be fetched\. What arrived is kept: press Retry once kryo\.to is back\.$/, key: 'kdn.said.passEnded' },
  { is: /^dl\.kryo\.to refused the request \((.*)\)\.$/s, key: 'kdn.said.signerRefused', vars: ['reason'] },
  { is: /^dl\.kryo\.to sent a link that is not an HTTPS address\.$/, key: 'kdn.said.signerLink' },
  { is: /^Connection trouble \((.*)\)\. Trying again in (\d+) s\.$/s, key: 'kdn.said.tryingAgain', vars: ['reason', 'seconds'] },
  { is: /^Kryoto's storage sent a whole file for a piece of it$/, key: 'kdn.said.wholeFile' },
  { is: /^Kryoto's storage did not accept this download's pass$/, key: 'kdn.said.pass' },
  { is: /^a piece of this release is missing from Kryoto's storage$/, key: 'kdn.said.pieceMissing' },
  { is: /^the connection closed early$/, key: 'kdn.said.closedEarly' },
  { is: /^no (?:answer|data)$/, key: 'kdn.said.noAnswer' },
  { is: /^it is too big to be one$/, key: 'kdn.said.tooBig' },
  { is: /^Writing the game's files failed: (.*)$/s, key: 'kdn.said.writing', vars: ['reason'] },
  { is: /^Could not make room for the game: (.*)$/s, key: 'kdn.said.room', vars: ['reason'] },
  { is: /^(.*) is not an install's own folder\.$/s, key: 'kdn.said.notOwnFolder', vars: ['folder'] },
  { is: /^What an earlier install left in (.*) could not be deleted: (.*)$/s, key: 'kdn.said.leftovers', vars: ['folder', 'reason'] },
  { is: /^(?:That|The) download is gone\.$/, key: 'kdn.said.downloadGone' },
  { is: /^That game is not in the library\.$/, key: 'kdn.said.notInLibrary' },
  { is: /^This game is not linked to kryo\.to\.$/, key: 'kdn.said.notLinked' },
  { is: /^Keep my files is on for this game\. Turn it off in Properties to change its DLC and languages\.$/, key: 'kdn.said.keepFiles' },
  { is: /^This game's file list is missing\. Install the game again over its folder: only what is damaged downloads\.$/, key: 'kdn.said.listMissing' },
  { is: /^Those are the ones installed now\.$/, key: 'kdn.said.sameParts' },
  { is: /^This game is in Downloads already\. Change its DLC and languages once that is done\.$/, key: 'kdn.said.inDownloads' },
  { is: /^Looking at the files you already have\.$/, key: 'kdn.said.looking' },
  { is: /^Kryoto's storage no longer accepts this download\. Press Retry to ask kryo\.to for it again: what arrived is kept\.$/, key: 'kdn.said.passExpired' },
  { is: /^Updated: only what changed was downloaded\.$/, key: 'kdn.said.updated' },
  { is: /^Already up to date$/, key: 'kdn.said.upToDate' },
  { is: /^(.*) has this build\. To check its files, use Verify files in its Properties\.$/s, key: 'kdn.said.hasBuild', vars: ['title'] },
  { is: /^Installed and added to your library\.$/, key: 'kdn.said.installed' },
  { is: /^(.*) is ready to play$/s, key: 'kdn.said.ready', vars: ['title'] },
  { is: /^Installing into (.*?) failed: (.*)$/s, key: 'kdn.said.installing', vars: ['folder', 'reason'] },
  { is: /^The update could not be applied \((.*)\), so the previous build was put back\.$/s, key: 'kdn.said.putBack', vars: ['reason'] },
  { is: /^The update could not be applied \((.*)\), and putting the previous build back failed: (.*)$/s, key: 'kdn.said.notPutBack', vars: ['reason', 'second'] },
  { is: /^This game was not installed with KDN\.$/, key: 'kdn.said.notKdn' },
  { is: /^The game's folder cannot be found\.$/, key: 'kdn.said.noFolder' },
  { is: /^kryo\.to could not be reached, so nothing was changed\. Try again in a moment\.$/, key: 'kdn.said.siteUnreachable' },
  { is: /^kryo\.to does not hand out this game's files right now, so nothing was changed\. Try again later\.$/, key: 'kdn.said.notNow' },
  { is: /^Install (.*) first, then add this to it\.$/s, key: 'kdn.said.gameFirst', vars: ['title'] },
  { is: /^This release is not on a mirror yet\. Try again later\.$/, key: 'kdn.said.noMirror' },
  { is: /^kryo\.to does not hand out this game's files to this account now, so nothing was changed\.$/, key: 'kdn.said.notForAccount' },
  { is: /^(.*) was moved to another folder while this downloaded\. Press Retry to update it there\.$/s, key: 'kdn.said.movedMeanwhile', vars: ['title'] },
  { is: /^(.*) was changed while this downloaded, so nothing was put in\. Press Retry: what still fits is kept\.$/s, key: 'kdn.said.changedMeanwhile', vars: ['title'] },
  { is: /^(.*) is not there any more, so nothing was put in\. Press Retry\.$/s, key: 'kdn.said.folderGone', vars: ['folder'] },
  // Play on a game whose update was cut off halfway (put_in.rs).
  { is: /^The last update of (.*) stopped halfway, so it cannot start yet\. Press Resume or Retry in Downloads to finish it\.$/s, key: 'kdn.said.halfResume', vars: ['title'] },
  { is: /^The last update of (.*) stopped halfway, so it cannot start yet\. Press Reinstall to finish it\.$/s, key: 'kdn.said.halfReinstall', vars: ['title'] },
  { is: /^The last update of (.*) stopped halfway, so it cannot start yet\. Press Reinstall to finish it, or use Verify files in its Properties\.$/s, key: 'kdn.said.halfVerify', vars: ['title'] },
]

/** The message key for what kdn.rs said, with what was in it; null when it is not one of its sentences. */
export function kdnSaid(text: string): { key: string; vars: Record<string, string> } | null {
  for (const s of SAID) {
    const m = s.is.exec(text)
    if (m) return { key: s.key, vars: Object.fromEntries((s.vars ?? []).map((name, i) => [name, m[i + 1] ?? ''])) }
  }
  return null
}

export function kdnText(t: Translator['t'], text: string): string
export function kdnText(t: Translator['t'], text: string | null | undefined): string | null
export function kdnText(t: Translator['t'], text: string | null | undefined): string | null {
  if (!text) return text ?? null
  const said = kdnSaid(text)
  if (!said) return text
  // A reason can be a sentence of its own ("no answer").
  const vars: Record<string, string | number> = Object.fromEntries(Object.entries(said.vars).map(([k, v]) => [k, k === 'reason' || k === 'second' ? kdnText(t, v) : v]))
  if (said.vars.count) vars.count = Number(said.vars.count)
  return t(said.key, vars)
}
