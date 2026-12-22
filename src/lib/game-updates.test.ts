import assert from 'node:assert/strict'
import { test } from 'node:test'
import { buildRow, dueForCheck, gameUpdate, newerBuild, NEW_UPLOAD, ownCopyOffer, updatesByItself } from './game-updates.ts'

const game = { slug: 'hades-ii', version: '1.0', buildSha: 'aa' }
const said = (version: string | null, sha: string | null = 'aa') => ({ version, at: 0, sha })
const row = (status: string, over = {}) => ({ id: 'dl-1', slug: 'hades-ii', url: 'release:hades-ii', status, addon: null, ...over }) as Parameters<typeof buildRow>[1][number]
const of = (g: Parameters<typeof newerBuild>[0], latest: ReturnType<typeof said>, rows: ReturnType<typeof row>[] = [], byItself = false) => gameUpdate(g, latest, rows, () => 0.4, byItself)

test('a newer build is offered, or waits its turn when the game updates by itself', () => {
  assert.equal(of(game, said('1.1'))?.state, 'available')
  assert.equal(of(game, said('1.1'), [], true)?.state, 'waiting')
  assert.equal(of(game, said('1.0')), null)
  assert.equal(of(game, said(null)), null)
})

test('a kept build, files of the player and games of another launcher are left alone', () => {
  assert.equal(of({ ...game, pinnedVersion: '1.0' }, said('1.1')), null)
  assert.equal(of({ ...game, keepFiles: true }, said('1.1')), null)
  // Steam updates its own.
  assert.equal(of({ ...game, launcher: 'steam' }, said('1.1')), null)
})

test('its row in Downloads is the state, whatever kryo.to said', () => {
  assert.equal(of(game, said(null), [row('queued')])?.state, 'queued')
  assert.equal(of(game, said('1.1'), [row('extracting')])?.state, 'going')
  assert.equal(of(game, said('1.1'), [row('paused')])?.state, 'paused')
  // Ended rows leave the button on Update.
  assert.equal(of(game, said('1.1'), [row('failed')])?.state, 'available')
})

test('an add-on or a change of DLC never takes Play away', () => {
  for (const d of [row('downloading', { addon: 'Online' }), row('queued', { addonRelease: '7' }), row('downloading', { url: 'kdn:hades-ii' })]) assert.equal(of(game, said('1.0'), [d]), null)
})

test('the same build uploaded again is an update until that file is installed', () => {
  assert.equal(of(game, said(`1.0${NEW_UPLOAD}`))?.newUpload, true)
  assert.equal(newerBuild({ ...game, buildSha: 'bb' }, said(`1.0${NEW_UPLOAD}`)), null)
})

test('a copy from the player\'s own file keeps Play, and never updates by itself', () => {
  const own = { slug: 'hades-ii', version: '1.0', unverified: true }
  assert.equal(of(own, said(`1.0${NEW_UPLOAD}`, null)), null)
  assert.equal(ownCopyOffer(own, said(`1.0${NEW_UPLOAD}`, null)), true)
  assert.equal(of(own, said('1.1', null))?.state, 'available')
  assert.equal(updatesByItself({ ...own, autoUpdate: true }, true), false)
})

test('a game has its own answer, and a guest is always asked', () => {
  assert.equal(updatesByItself({}, true), true)
  assert.equal(updatesByItself({ autoUpdate: false }, true), false)
  assert.equal(updatesByItself({ autoUpdate: true }, false), true)
  assert.equal(updatesByItself({ autoUpdate: true }, true, true), false)
})

test('kryo.to is asked once a day about a game that asks, every 6 hours about one that does not', () => {
  const h = 60 * 60 * 1000
  assert.equal(dueForCheck(undefined, false, 0), true)
  assert.equal(dueForCheck(said('1'), false, 23 * h), false)
  assert.equal(dueForCheck(said('1'), true, 7 * h), true)
  assert.equal(dueForCheck({ ...said('1'), at: 99 * h }, false, h), true)
})
