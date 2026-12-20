// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { pickLanguage, storeLanguage, storeLanguageStep } from './pick.ts'

const base = { enabled: true, choice: 'account', siteLanguage: null, deviceLanguages: ['en-GB'], offered: ['en', 'es'] }

test('English while the languages flag is off, whatever was chosen', () => {
  assert.equal(pickLanguage({ ...base, enabled: false, choice: 'es', siteLanguage: 'pl' }), 'en')
})

test('follows kryo.to by default: the account choice wherever it was made', () => {
  assert.equal(pickLanguage({ ...base, siteLanguage: 'es' }), 'es')
  // Before the Store has said: English, not a guess.
  assert.equal(pickLanguage(base), 'en')
  // A language still being translated is honoured when the account chose it.
  assert.equal(pickLanguage({ ...base, siteLanguage: 'pl' }), 'pl')
})

test("this device's language only when staff opened it", () => {
  assert.equal(pickLanguage({ ...base, choice: 'device', deviceLanguages: ['es-MX', 'en'] }), 'es')
  assert.equal(pickLanguage({ ...base, choice: 'device', deviceLanguages: ['pl-PL'] }), 'en')
})

test('a language picked on this PC wins over kryo.to', () => {
  assert.equal(pickLanguage({ ...base, choice: 'es', siteLanguage: 'pl' }), 'es')
  assert.equal(pickLanguage({ ...base, choice: 'zz-nonsense' }), 'en')
})

// A Preview tester's report, 2026-12: English picked in Settings, the Store's
// game page stayed French under English menus.
test('the Store is asked for the language picked on this PC, and for none while following kryo.to', () => {
  assert.equal(storeLanguage({ enabled: true, choice: 'en', language: 'en' }), 'en')
  assert.equal(storeLanguage({ enabled: true, choice: 'device', language: 'es' }), 'es')
  assert.equal(storeLanguage({ enabled: true, choice: 'account', language: 'fr' }), null)
  assert.equal(storeLanguage({ enabled: false, choice: 'es', language: 'en' }), null)
})

test('the Store is told once, and again when its page no longer keeps it', () => {
  // Not told yet this run, whichever way.
  assert.equal(storeLanguageStep({ wanted: 'en', sent: undefined, kept: null }), 'push')
  assert.equal(storeLanguageStep({ wanted: null, sent: undefined, kept: null }), 'push')
  // Told and kept: nothing more.
  assert.equal(storeLanguageStep({ wanted: 'en', sent: 'en', kept: 'en' }), null)
  assert.equal(storeLanguageStep({ wanted: null, sent: null, kept: null }), null)
  // Another language picked here, or back to Follow kryo.to.
  assert.equal(storeLanguageStep({ wanted: 'de', sent: 'en', kept: 'en' }), 'push')
  assert.equal(storeLanguageStep({ wanted: null, sent: 'en', kept: 'en' }), 'push')
  // The page lost it (cleared storage, a page that was not listening yet).
  assert.equal(storeLanguageStep({ wanted: 'en', sent: 'en', kept: null }), 'push')
  assert.equal(storeLanguageStep({ wanted: 'en', sent: 'en', kept: undefined }), 'push')
})

test('a language picked on the page itself wins: Desktop follows kryo.to again', () => {
  assert.equal(storeLanguageStep({ wanted: 'en', sent: 'en', kept: 'page' }), 'follow')
  // Already following: the mark is cleared.
  assert.equal(storeLanguageStep({ wanted: null, sent: null, kept: 'page' }), 'push')
})
