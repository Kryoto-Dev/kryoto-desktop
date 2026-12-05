// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { pickLanguage } from './pick.ts'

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
