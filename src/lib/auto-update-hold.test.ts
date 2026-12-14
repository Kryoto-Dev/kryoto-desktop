// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { HOLD_SECS, hitsEveryGame, updateHoldLeft } from './auto-update-hold.ts'

const PAGE = "Kryoto's file host (dl.kryo.to) sent a web page instead of the file. Retry in a few minutes, or download it from one of the game's mirrors on its page."

test('a page or a dead connection is about the way to the files, not the game', () => {
  assert.equal(hitsEveryGame(PAGE), true)
  assert.equal(hitsEveryGame("Kryoto's file host timed out (storage_timeout) on every try."), true)
  assert.equal(hitsEveryGame('The connection kept dropping (timed out). Resume to try again.'), true)
  assert.equal(hitsEveryGame('Could not reach kryo.to.'), true)
  assert.equal(hitsEveryGame('There is not enough room on D: for this game.'), false)
  assert.equal(hitsEveryGame(null), false)
})

test("one install's twelve updates: the first failure on a page holds the rest (2026-12-05)", () => {
  const now = 1_000_000
  const tried = new Set(['a'])
  const failed = { slug: 'a', status: 'failed', error: PAGE, finishedAt: now - 5 }
  assert.equal(updateHoldLeft([failed], tried, now), HOLD_SECS - 5)
  // Half an hour on, the next game is tried.
  assert.equal(updateHoldLeft([failed], tried, now + HOLD_SECS), 0)
})

test("a game's own failure, or the player's own download, does not hold the others", () => {
  const now = 1_000_000
  const tried = new Set(['a'])
  assert.equal(updateHoldLeft([{ slug: 'a', status: 'failed', error: 'The file is gone from kryo.to.', finishedAt: now }], tried, now), 0)
  assert.equal(updateHoldLeft([{ slug: 'b', status: 'failed', error: PAGE, finishedAt: now }], tried, now), 0)
  assert.equal(updateHoldLeft([{ slug: 'a', status: 'installed', error: null, finishedAt: now }], tried, now), 0)
})
