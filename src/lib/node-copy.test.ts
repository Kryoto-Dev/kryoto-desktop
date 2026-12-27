// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { authorProfile, copyHit, copyPageItems, copyPeople, copyThread, failedToReach, orderedGames, rowOf, searchCopy, shardAnswer, siteDown, type CopyGame, type GameShard } from './node-copy.ts'

const game = (slug: string, title: string, nsfw = false): CopyGame => ({ slug, title, cover: `https://kryo.to/c/${slug}.jpg`, nsfw, adultBlur: nsfw, updatedAt: null, sizeBytes: null })
const index = {
  games: [game('zeta', 'Zeta'), game('alpha', 'Alpha'), game('mid', 'Middle Earth'), game('adult', 'Adult One', true)],
  orderings: { popular: ['mid', 'zeta', 'gone'], new: ['alpha'], updated: [] as string[] },
}

test('only a server error, a gateway or a timeout stands the copy in; kryo.to saying no is still kryo.to', () => {
  for (const s of [0, 408, 500, 502, 503, 504, 520, 522, 524]) assert.equal(siteDown(s), true, String(s))
  for (const s of [200, 204, 304, 400, 401, 403, 404, 410, 429]) assert.equal(siteDown(s), false, String(s))
  assert.equal(failedToReach(new TypeError('Failed to fetch')), true)
  assert.equal(failedToReach(Object.assign(new Error('t'), { name: 'TimeoutError' })), true)
  assert.equal(failedToReach(new Error('Search is unavailable right now. Try again.')), false)
})

test("a shard answers each route in the shape kryo.to's route does", () => {
  const shard: GameShard = { issued: 1, slug: 'a', game: { game: { title: 'A' } }, releases: [{ id: 1 }], writeups: [{ id: 'w' }], comments: { comments: [] }, compatibility: { summary: {} } }
  assert.deepEqual(shardAnswer(shard, ''), { game: { title: 'A' } })
  assert.deepEqual(shardAnswer(shard, '/downloads'), { releases: [{ id: 1 }] })
  assert.deepEqual(shardAnswer({ ...shard, downloads: { releases: [], hashes: [] } }, '/downloads'), { releases: [], hashes: [] })
  assert.deepEqual(shardAnswer(shard, '/writeups'), { writeups: [{ id: 'w' }] })
  assert.deepEqual(shardAnswer(shard, '/comments'), { comments: [] })
  assert.equal(shardAnswer(shard, '/screenshots'), null)
  assert.equal(shardAnswer(null, ''), null)
})

test("browsing shows every game: kryo.to's order first, the rest by title", () => {
  assert.deepEqual(orderedGames(index, 'popular').map((g) => g.slug), ['mid', 'zeta', 'adult', 'alpha'])
  assert.deepEqual(orderedGames(index, 'title').map((g) => g.slug), ['adult', 'alpha', 'mid', 'zeta'])
  assert.deepEqual(orderedGames(index, 'updated').map((g) => g.slug), ['adult', 'alpha', 'mid', 'zeta'])
  // A home row is only what the order names.
  assert.deepEqual(rowOf(index, 'popular', 12).map((g) => g.slug), ['mid', 'zeta'])
  assert.deepEqual(rowOf(index, 'popular', 1).map((g) => g.slug), ['mid'])
  assert.deepEqual(rowOf(index, 'updated', 12), [])
})

test("the copy's own search finds titles by their words, starts first", () => {
  assert.deepEqual(searchCopy(index.games, 'earth', 10).map((g) => g.slug), ['mid'])
  assert.deepEqual(searchCopy(index.games, 'a', 10).map((g) => g.slug), ['adult', 'alpha', 'mid', 'zeta'])
  assert.deepEqual(searchCopy(index.games, '  ', 10), [])
  assert.deepEqual(copyHit(index.games[1]!), { slug: 'alpha', title: 'Alpha', developer: null, year: null, cover_vertical: 'https://kryo.to/c/alpha.jpg', cover: 'https://kryo.to/c/alpha.jpg', nsfw: false })
})

test('mentions and authors: only a named account has a profile; anonymous and deleted stay plain', () => {
  const who = copyPeople({ '1': { username: 'ann', display_name: 'Ann' }, '2': { username: null }, '3': null, '4': { anonymous: true, username: 'hidden' } })
  assert.deepEqual(who('1'), { state: 'user', id: '1', username: 'ann', displayName: 'Ann' })
  assert.deepEqual(who('2'), { state: 'anonymous' })
  assert.deepEqual(who('3'), { state: 'deleted' })
  assert.deepEqual(who('4'), { state: 'anonymous' })
  assert.equal(who('9'), null)
  assert.equal(copyPeople(undefined)('1'), null)
  assert.equal(authorProfile({ id: '7', username: 'ann' }), 'ann')
  // The site masks an anonymous author to an empty id and username.
  assert.equal(authorProfile({ id: '', username: '', displayName: 'Anonymous' }), null)
  assert.equal(authorProfile(null), null)
})

test('a thread is read whatever list it came in, pinned first, replies kept', () => {
  const thread = copyThread(
    { comments: [{ id: 1, body: 'a', author: { username: 'x', id: '1' }, replies: [{ id: 3, body: 'r' }, null] }, { id: '2', body: 'b', pinned: true }, { body: 'no id' }] },
    'comments',
  )
  assert.deepEqual(thread.map((c) => c.id), ['2', '1'])
  assert.deepEqual(thread[1]!.replies.map((r) => r.id), ['3'])
  assert.deepEqual(copyThread([{ id: 'w', body: 'x', writeup: { recommends: true } }], 'writeups')[0]!.writeup, { recommends: true })
  assert.deepEqual(copyThread(null, 'writeups'), [])
})

test("a page's entries come from its own list or the first list it holds", () => {
  assert.deepEqual(copyPageItems({ faq: [{ question: 'Why?', answer: 'Because.' }, { nothing: 1 }] }), [{ key: '0', title: 'Why?', body: 'Because.', slugs: [] }])
  assert.deepEqual(copyPageItems([{ slug: 'coop', name: 'Co-op', games: [{ slug: 'a' }, 'b', 3] }]), [{ key: 'coop', title: 'Co-op', body: null, slugs: ['a', 'b'] }])
  assert.deepEqual(copyPageItems('nope'), [])
})
