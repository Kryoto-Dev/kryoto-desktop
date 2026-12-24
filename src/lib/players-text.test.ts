// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { agoText, hoursText, sinceText } from './players-text.ts'
import { createTranslator } from '../i18n/core.ts'
import { readFileSync } from 'node:fs'

const words = (area: string) => JSON.parse(readFileSync(new URL(`../i18n/messages/en/${area}.json`, import.meta.url), 'utf8')) as Record<string, string>
const { t } = createTranslator('en', null, { ...words('downloads'), ...words('library') })

const now = Date.parse('2026-12-05T12:00:00Z')

test('hours played read as kryo.to says them', () => {
  assert.equal(hoursText(t, 0), '0 min')
  assert.equal(hoursText(t, 0.25), '15 min')
  assert.equal(hoursText(t, 0.001), '1 min')
  assert.equal(hoursText(t, 12.5), '12.5 h')
  assert.equal(hoursText(t, 1234.4), '1,234 h')
})

test('how long someone has been playing', () => {
  assert.equal(sinceText(t, '2026-12-05T11:59:50Z', now), '1 min')
  assert.equal(sinceText(t, '2026-12-05T11:15:00Z', now), '45 min')
  assert.equal(sinceText(t, '2026-12-05T09:55:00Z', now), '2 h 05 min')
})

test('when they last played or posted', () => {
  assert.equal(agoText(t, '2026-12-05T11:59:45Z', now), 'just now')
  assert.equal(agoText(t, '2026-12-05T11:30:00Z', now), '30 min ago')
  assert.equal(agoText(t, '2026-12-05T07:00:00Z', now), '5 h ago')
  assert.equal(agoText(t, '2026-12-04T10:00:00Z', now), 'yesterday')
  assert.equal(agoText(t, '2026-11-30T12:00:00Z', now), '5 days ago')
})
