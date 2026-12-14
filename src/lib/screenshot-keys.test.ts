import { test } from 'node:test'
import assert from 'node:assert/strict'
import { heldLabel, keyFromEvent, keyLabel, modifierAloneError } from './screenshot-keys.ts'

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
  for (const bad of [
    press('F4', { altKey: true }),
    press('Delete', { ctrlKey: true, altKey: true }),
    press('KeyS', { metaKey: true }),
    press('Enter'),
    press('Tab'),
    press('Space'),
    press('Tab', { altKey: true }),
    press('Enter', { altKey: true }),
    press('Tab', { ctrlKey: true, shiftKey: true }),
    press('Backquote', { ctrlKey: true }),
  ]) {
    assert.ok(bad && 'error' in bad)
  }
})

// Preview report #13: "pressing Alt or Ctrl nothing worked".
test('Ctrl or Alt with more than letters, and a modifier alone says why', () => {
  assert.deepEqual(press('Numpad5', { ctrlKey: true }), { key: 'Ctrl+Num5' })
  assert.deepEqual(press('Space', { altKey: true }), { key: 'Alt+Space' })
  assert.deepEqual(press('ArrowDown', { ctrlKey: true, shiftKey: true }), { key: 'Ctrl+Shift+Down' })
  assert.deepEqual(press('F9', { ctrlKey: true, altKey: true }), { key: 'Ctrl+Alt+F9' })
  assert.equal(keyLabel('Ctrl+Num5'), 'Ctrl+Num 5')
  assert.match(modifierAloneError('AltLeft'), /Alt alone .* Alt\+S/)
  assert.equal(heldLabel({ ctrlKey: true, altKey: false, shiftKey: true }), 'Ctrl+Shift+')
})

test('a letter is the one the layout puts there', () => {
  // AZERTY: the key in QWERTY's Q place types A, and Windows reports A in the game.
  assert.deepEqual(keyFromEvent({ code: 'KeyQ', key: 'a', ctrlKey: true, altKey: false, shiftKey: false, metaKey: false }), { key: 'Ctrl+A' })
  // AltGr symbols fall back to the key's place.
  assert.deepEqual(keyFromEvent({ code: 'KeyQ', key: '@', ctrlKey: true, altKey: true, shiftKey: false, metaKey: false }), { key: 'Ctrl+Alt+Q' })
})
