import { test } from 'node:test'
import assert from 'node:assert/strict'
import { keyFromEvent, keyLabel } from './screenshot-keys.ts'

const press = (code: string, mods: Partial<{ ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean }> = {}) =>
  keyFromEvent({ code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods })

test('function keys and quiet keys work alone', () => {
  assert.deepEqual(press('F12'), { key: 'F12' })
  assert.deepEqual(press('F24', { shiftKey: true }), { key: 'Shift+F24' })
  assert.deepEqual(press('PrintScreen'), { key: 'PrintScreen' })
  assert.equal(keyLabel('Ctrl+PrintScreen'), 'Ctrl+Print Screen')
})

test('letters and digits need Ctrl or Alt', () => {
  assert.ok('error' in (press('KeyS') ?? {}))
  assert.deepEqual(press('KeyS', { ctrlKey: true, shiftKey: true }), { key: 'Ctrl+Shift+S' })
  assert.deepEqual(press('Digit7', { altKey: true }), { key: 'Alt+7' })
})

test('keys a game or Windows needs are refused, modifiers alone wait', () => {
  assert.equal(press('ShiftLeft', { shiftKey: true }), null)
  for (const bad of [press('F4', { altKey: true }), press('Delete', { ctrlKey: true, altKey: true }), press('KeyS', { metaKey: true }), press('Enter'), press('Tab'), press('Space')]) {
    assert.ok(bad && 'error' in bad)
  }
})
