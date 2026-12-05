// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { isKryotoOnlineAddon } from './online-addon.ts'

test('the Online add-on is known by its source or its label', () => {
  assert.equal(isKryotoOnlineAddon({ label: 'Online add-on', source: 'Kryoto Online' }), true)
  assert.equal(isKryotoOnlineAddon({ label: null, source: 'Kryoto Online' }), true)
  assert.equal(isKryotoOnlineAddon({ label: 'Online add-on', source: null }), true)
})

test('an Online-Fix add-on or repair fix is not the Online add-on (KB-0392)', () => {
  assert.equal(isKryotoOnlineAddon({ label: 'Online-fix', source: null }), false)
  assert.equal(isKryotoOnlineAddon({ label: 'Fix: Online-Fix (generic)', source: 'Online-Fix' }), false)
  assert.equal(isKryotoOnlineAddon({ label: 'DLC: Online Pass', source: 'DLC' }), false)
})
