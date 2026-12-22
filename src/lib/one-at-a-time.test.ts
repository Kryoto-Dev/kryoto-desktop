// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { oneAtATime } from './one-at-a-time.ts'

type Saved = { seen: string[]; pet: boolean }
function store() {
  const s = { writes: 0, now: { seen: ['a'], pet: true } as Saved }
  // A new object each time, as the native side answers.
  const change = oneAtATime<Saved>(async () => ({ ...s.now }), async (next) => { s.writes++; s.now = next; return next })
  return { s, change }
}

test('writes nothing when the change gives the same settings back', async () => {
  const { s, change } = store()
  await change((now) => (now.seen.includes('a') ? now : { ...now, seen: [...now.seen, 'a'] }))
  assert.equal(s.writes, 0)
})

test('two changes at once both stay, each written once', async () => {
  const { s, change } = store()
  await Promise.all([change((now) => ({ ...now, pet: false })), change((now) => ({ ...now, seen: [...now.seen, 'b'] }))])
  assert.equal(s.writes, 2)
  assert.deepEqual(s.now, { pet: false, seen: ['a', 'b'] })
})

test('a failed save does not hold up the next change', async () => {
  let fail = true
  const change = oneAtATime<number>(async () => 1, async (n) => { if (fail) { fail = false; throw new Error('disk full') } return n })
  await assert.rejects(change((n) => n + 1))
  assert.equal(await change((n) => n + 2), 3)
})
