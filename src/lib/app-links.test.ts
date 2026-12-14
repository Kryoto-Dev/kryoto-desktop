import { test } from 'node:test'
import assert from 'node:assert/strict'
import { parseAppLink } from './app-links.ts'

test('a Preview round links to places inside the app', () => {
  assert.deepEqual(parseAppLink('/app/settings/display/text-size'), { action: 'settings', slug: 'display/text-size' })
  assert.deepEqual(parseAppLink('https://kryo.to/app/settings/downloads'), { action: 'settings', slug: 'downloads' })
  assert.deepEqual(parseAppLink('https://preview.kryo.to/app/game/enzyme'), { action: 'game', slug: 'enzyme' })
  assert.deepEqual(parseAppLink('/app/chat/some_tester'), { action: 'chat', slug: 'some_tester' })
  assert.deepEqual(parseAppLink('/app/library'), { action: 'place', slug: 'library' })
  assert.deepEqual(parseAppLink('/app/whats-new/'), { action: 'place', slug: 'whats-new' })
})

test('anything else is not an app link and opens as before', () => {
  assert.equal(parseAppLink('/game/enzyme'), null)
  assert.equal(parseAppLink('https://example.com/app/library'), null)
  assert.equal(parseAppLink('/app/nowhere'), null)
  assert.equal(parseAppLink('/app/library/extra'), null)
  assert.equal(parseAppLink('/app/game/a/b'), null)
  assert.equal(parseAppLink('/app/settings/../logs'), null)
  assert.equal(parseAppLink('/app/settings'), null)
  assert.equal(parseAppLink('/app/game/%E0%A4%A'), null)
  // Never an action: playing is not a place.
  assert.equal(parseAppLink('/app/play/enzyme'), null)
})
