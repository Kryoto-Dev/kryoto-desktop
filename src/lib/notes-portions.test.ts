import assert from 'node:assert/strict'
import { test } from 'node:test'
import { portions } from './notes-portions.ts'

const note = (n: number) => ({ text: 'x'.repeat(n) })

test('notes go up in portions a request can carry, in order and none cut', () => {
  const list = [note(60), note(30), note(30), note(200), note(10)]
  const sizes = portions(list, 200, 100).map((p) => p.map((n) => n.text.length))
  assert.deepEqual(sizes, [[60, 30], [30], [200], [10]])
  assert.deepEqual(portions(list, 2, 10_000).map((p) => p.length), [2, 2, 1])
  assert.deepEqual(portions([]), [])
})
