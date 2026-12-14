// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { WAIT_SHOW_MS, WAIT_SLOW_MS, waitOver, waitShown, waitsFor } from './store-wait.ts'

test('a page that comes quickly covers nothing; a slow one is covered, then said in words', () => {
  assert.equal(waitShown(null), null)
  assert.equal(waitShown(0), null)
  assert.equal(waitShown(WAIT_SHOW_MS - 1), null)
  assert.equal(waitShown(WAIT_SHOW_MS), 'opening')
  assert.equal(waitShown(WAIT_SLOW_MS - 1), 'opening')
  assert.equal(waitShown(WAIT_SLOW_MS), 'slow')
  // Two whole minutes, as reported: still said, never the page before.
  assert.equal(waitShown(120_000), 'slow')
})

test("only the site's own pages are waited for", () => {
  const site = 'https://kryo.to'
  assert.equal(waitsFor('https://kryo.to/community', site), true)
  assert.equal(waitsFor('https://kryo.to/', site), true)
  assert.equal(waitsFor('https://kryo.to/catalog?q=standable', site), true)
  assert.equal(waitsFor('https://kryo.to/user/turtlez', site), true)
  // The Preview build's site is its own.
  assert.equal(waitsFor('https://preview.kryo.to/community', 'https://preview.kryo.to'), true)
  assert.equal(waitsFor('https://kryo.to/community', 'https://preview.kryo.to'), false)
  // Files, the API and other sites: the view may never show them as a page.
  assert.equal(waitsFor('https://dl.kryo.to/d/abc/game.7z', site), false)
  assert.equal(waitsFor('https://kryo.to/api/games/x/downloads', site), false)
  assert.equal(waitsFor('https://kryo.to/desktop/download/windows', site), false)
  assert.equal(waitsFor('https://kryo.to/files/shot.png', site), false)
  assert.equal(waitsFor('https://duckduckgo.com/?q=hollow+knight', site), false)
  assert.equal(waitsFor('not an address', site), false)
})

test('the wait ends when the next page begins or says where it is, not when the page before speaks', () => {
  const target = 'https://kryo.to/community'
  // The view began a load: the page before is off the screen.
  assert.equal(waitOver(target, { url: 'https://kryo.to/community', loading: true }), true)
  // A redirect on the way begins a load somewhere else: still the next page.
  assert.equal(waitOver(target, { url: 'https://kryo.to/community/updates', loading: true }), true)
  // The page saying it is there (a move inside one page begins no load).
  assert.equal(waitOver(target, { url: 'https://kryo.to/community/', loading: false }), true)
  assert.equal(waitOver(target, { url: 'https://kryo.to/community#top', loading: false }), true)
  // The page before: its own load ending, its title, its account report.
  assert.equal(waitOver(target, { url: 'https://kryo.to/', loading: false }), false)
  assert.equal(waitOver(target, { url: 'https://kryo.to/' }), false)
  assert.equal(waitOver(target, {}), false)
})
