import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { completeness, createTranslator, parseMessage, translationProblems } from '../i18n/core.ts'
import { languageInfo } from '../i18n/languages.ts'

// Kryoto's language in the app: the catalogs copied from kryo.to (`pnpm sync:i18n`)
// read, every translation fits its English, and nothing falls through to a key.
const dir = new URL('../i18n/messages/', import.meta.url)
const read = (name: string) => JSON.parse(readFileSync(new URL(name, dir), 'utf8')) as Record<string, string>
const english = read('en.json')

test('every English message reads', () => {
  for (const [key, text] of Object.entries(english)) assert.ok(parseMessage(text), key)
})

test('every translation keeps the English values and marks', () => {
  for (const file of readdirSync(dir).filter((f) => f.endsWith('.json') && f !== 'en.json')) {
    const lang = file.replace(/\.json$/, '')
    assert.ok(languageInfo(lang), `${file}: unknown language`)
    const catalog = read(file)
    for (const [key, text] of Object.entries(catalog)) {
      assert.ok(english[key] !== undefined, `${file} ${key}: not in English`)
      assert.deepEqual(translationProblems(english[key]!, text, lang), [], `${file} ${key}`)
    }
    assert.ok(completeness(english, catalog, lang) > 0, `${file}: empty`)
  }
})

test('a missing translation shows the English, never the key', () => {
  const t = createTranslator('es', {}, english)
  assert.equal(t.t('shell.tab.library'), 'Library')
  const es = createTranslator('es', read('es.json'), english)
  assert.equal(es.t('settings.language.followSite', { name: 'Español' }), 'Igual que kryo.to (Español)')
})
