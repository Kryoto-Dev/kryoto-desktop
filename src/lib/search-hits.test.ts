// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { storeHits } from './search-hits.ts'

const games = (n: number) => Array.from({ length: n }, (_, i) => ({ slug: `g${i}`, nsfw: i % 2 === 1 }))
const none = () => false

test('a search says when kryo.to has more games than the row lists (KB-0614)', () => {
  assert.deepEqual([storeHits(games(3), { asked: 12, max: 5, leaveOut: none }).shown.length, storeHits(games(3), { asked: 12, max: 5, leaveOut: none }).more], [3, false])
  assert.equal(storeHits(games(5), { asked: 12, max: 5, leaveOut: none }).more, false)
  const many = storeHits(games(12), { asked: 12, max: 5, leaveOut: none })
  assert.deepEqual([many.shown.length, many.more], [5, true])
})

test('games left out do not take the place of games that could be listed', () => {
  const kept = storeHits(games(10), { asked: 12, max: 5, leaveOut: (g) => g.nsfw })
  assert.deepEqual([kept.shown.map((g) => g.slug), kept.more], [['g0', 'g2', 'g4', 'g6', 'g8'], false])
  // A full answer may go on past what was asked for, whatever was left out.
  assert.equal(storeHits(games(12), { asked: 12, max: 20, leaveOut: (g) => g.nsfw }).more, true)
})
