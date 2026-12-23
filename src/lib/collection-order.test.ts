// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { arrange, orderSaver, ownIds, step, wholeOrder } from './collection-order.ts'

const c = (id: string, role = 'owner') => ({ id, role })
const ids = (list: { id: string }[]) => list.map((x) => x.id)

test('one place up or down, and nowhere past the ends', () => {
  assert.deepEqual(step(['a', 'b', 'c'], 'b', -1), ['b', 'a', 'c'])
  assert.deepEqual(step(['a', 'b', 'c'], 'b', 1), ['a', 'c', 'b'])
  assert.equal(step(['a', 'b'], 'a', -1), null)
  assert.equal(step(['a', 'b'], 'b', 1), null)
  assert.equal(step(['a', 'b'], 'gone', 1), null)
})

test('only your own collections move; a new one stands on top', () => {
  const list = [c('new'), c('a'), c('b'), c('theirs', 'collaborator'), c('followed', 'following')]
  assert.deepEqual(ownIds(list), ['new', 'a', 'b'])
  assert.deepEqual(ids(arrange(list, ['b', 'a'])), ['new', 'b', 'a', 'theirs', 'followed'])
})

test('collections the app does not show keep their places, deleted ones are left out', () => {
  assert.deepEqual(wholeOrder(['a', 'b', 'c', 'x', 'y'], ['b', 'a', 'c']), ['b', 'a', 'c', 'x', 'y'])
  assert.deepEqual(wholeOrder(['x', 'a', 'y', 'b'], ['b', 'a']), ['x', 'b', 'y', 'a'])
  assert.deepEqual(wholeOrder(['a', 'b'], ['b', 'gone', 'a']), ['b', 'a'])
  // 100 on the account, the first 60 shown.
  const all = Array.from({ length: 100 }, (_, i) => String(i))
  const whole = wholeOrder(all, step(all.slice(0, 60), '59', -1)!)
  assert.equal(new Set(whole).size, 100)
  assert.deepEqual(whole.slice(57, 62), ['57', '59', '58', '60', '61'])
})

/** kryo.to's side, answering when told to. */
function site(start: string[]) {
  const s = { order: start, sent: [] as string[][], shown: start, refuse: null as Error | null, gate: Promise.resolve() as Promise<unknown> }
  const save = orderSaver({
    read: async () => ({ collections: [...s.order.map((id) => ({ id })), { id: 'theirs', ownerName: 'Ren' }] }),
    write: async (order) => {
      await s.gate
      if (s.refuse) throw s.refuse
      s.sent.push(order)
      s.order = order
    },
    show: (order) => (s.shown = order),
  })
  return { s, save }
}

test("a move is shown at once and saved whole, without anyone else's", async () => {
  const { s, save } = site(['a', 'b', 'c'])
  const done = save(['a', 'b'], ['b', 'a'])
  assert.deepEqual(s.shown, ['b', 'a'])
  await done
  assert.deepEqual(s.sent, [['b', 'a', 'c']])
})

test('quick moves end in the newest order, one request at a time', async () => {
  const { s, save } = site(['a', 'b', 'c'])
  let open = () => {}
  s.gate = new Promise<void>((r) => (open = r))
  const first = save(['a', 'b', 'c'], ['b', 'a', 'c'])
  const second = save(['b', 'a', 'c'], ['b', 'c', 'a'])
  const third = save(['b', 'c', 'a'], ['c', 'b', 'a'])
  open()
  await Promise.all([first, second, third])
  assert.deepEqual(s.order, ['c', 'b', 'a'])
  assert.deepEqual(s.shown, ['c', 'b', 'a'])
  assert.ok(s.sent.length <= 2)
})

test('refused: the old order comes back and the reason is said once', async () => {
  const { s, save } = site(['a', 'b', 'c'])
  s.refuse = new Error('Moving collections is not available right now.')
  const first = save(['a', 'b', 'c'], ['b', 'a', 'c'])
  const second = save(['b', 'a', 'c'], ['b', 'c', 'a'])
  await assert.rejects(first, { message: 'Moving collections is not available right now.' })
  await second
  assert.deepEqual(s.shown, ['a', 'b', 'c'])
  assert.deepEqual(s.order, ['a', 'b', 'c'])
  // And it works again afterwards.
  s.refuse = null
  await save(['a', 'b', 'c'], ['a', 'c', 'b'])
  assert.deepEqual(s.order, ['a', 'c', 'b'])
})

test('a second move refused goes back to the first, which was saved', async () => {
  const { s, save } = site(['a', 'b', 'c'])
  let open = () => {}
  s.gate = new Promise<void>((r) => (open = r))
  const first = save(['a', 'b', 'c'], ['b', 'a', 'c'])
  await new Promise((r) => setTimeout(r))
  void save(['b', 'a', 'c'], ['b', 'c', 'a'])
  const refuse = () => (s.refuse = new Error('Could not reach kryo.to.'))
  s.gate.then(() => setTimeout(refuse))
  const wait = s.gate.then(() => new Promise((r) => setTimeout(r, 5)))
  open()
  // The second request waits until the refusal is in place.
  await s.gate
  s.gate = wait
  await assert.rejects(first, { message: 'Could not reach kryo.to.' })
  assert.deepEqual(s.shown, ['b', 'a', 'c'])
  assert.deepEqual(s.order, ['b', 'a', 'c'])
})
