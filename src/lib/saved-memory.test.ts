import { test } from 'node:test'
import assert from 'node:assert/strict'
import { recallSaved, rememberSaved } from './saved-memory.ts'

const memory = () => {
  const kept = new Map<string, string>()
  return { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => void kept.set(k, v), removeItem: (k: string) => void kept.delete(k), kept }
}
const favorite = { slug: 'hades', status: 'favorite' }

test('the shelves are there after a restart, before the Store has loaded (KB-0619)', () => {
  const store = memory()
  rememberSaved(store, 'mira', { entries: [favorite], hidden: ['celeste'] })
  assert.deepEqual(recallSaved(store, 'mira'), { entries: [favorite], hidden: ['celeste'] })
})

test('another account, or none, never sees them', () => {
  const store = memory()
  rememberSaved(store, 'mira', { entries: [favorite], hidden: [] })
  assert.deepEqual(recallSaved(store, 'taco').entries, [])
  assert.deepEqual(recallSaved(store, null).entries, [])
  rememberSaved(store, null, { entries: [], hidden: [] })
  assert.equal(store.kept.size, 0)
})

test('a damaged copy reads as none, and a full disk is not an error', () => {
  const store = memory()
  store.setItem('kryoto.saved', '{"username":"mira","entries":[1,null,{"slug":"a"}],"hidden":"x"}')
  assert.deepEqual(recallSaved(store, 'mira'), { entries: [], hidden: [] })
  store.setItem('kryoto.saved', '{oops')
  assert.deepEqual(recallSaved(store, 'mira').entries, [])
  rememberSaved({ ...store, setItem: () => { throw new Error('quota') } }, 'mira', { entries: [], hidden: [] })
})
