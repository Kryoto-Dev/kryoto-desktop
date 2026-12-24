import { test } from 'node:test'
import assert from 'node:assert/strict'
import { byTitle } from './format.ts'

test('titles sort the way people read them', () => {
  const sorted = ['Portal 10', 'Hades', '101 Ways to Die', 'portal 2', '11-11 Memories Retold', 'Émile', 'Far Cry'].map((title) => ({ title })).sort(byTitle)
  assert.deepEqual(sorted.map((g) => g.title), ['11-11 Memories Retold', '101 Ways to Die', 'Émile', 'Far Cry', 'Hades', 'portal 2', 'Portal 10'])
})
