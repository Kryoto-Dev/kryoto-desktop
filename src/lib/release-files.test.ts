// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { alarms, checkedWhen, countLine, fileName, plainSummary, restoredLine, roleWords, type FileFinding } from './release-files.ts'
import { createTranslator } from '../i18n/core.ts'
import { readFileSync } from 'node:fs'

const words = (area: string) => JSON.parse(readFileSync(new URL(`../i18n/messages/en/${area}.json`, import.meta.url), 'utf8')) as Record<string, string>
const { t } = createTranslator('en', null, { ...words('game'), ...words('library') })

const f = (path: string, role: FileFinding['role'], problem: FileFinding['problem']): FileFinding => ({ path, role, problem })

test('each kind of file is said in a few words', () => {
  assert.equal(roleWords(t, 'game'), 'part of the game')
  assert.equal(roleWords(t, 'emulator-added'), 'added by the emulator')
  assert.equal(roleWords(t, 'emulator-replaced'), "the emulator's Steam file")
  assert.equal(roleWords(t, 'fix'), "part of the game's fix")
  assert.equal(roleWords(t, 'other'), 'part of the game', 'a role from a newer Forge reads as the game')
  assert.equal(fileName('bin/x64/steam_api64.dll'), 'steam_api64.dll')
  assert.equal(fileName('PlayGTAV.exe'), 'PlayGTAV.exe')
})

test('the notification names exactly which files, and what each is', () => {
  const found = [f('bin/steam_api64.dll', 'emulator-replaced', 'missing'), f('PlayGTAV.exe', 'game', 'missing')]
  assert.equal(
    plainSummary(t, found),
    "2 files are missing: steam_api64.dll (the emulator's Steam file), PlayGTAV.exe (part of the game).",
  )
  assert.equal(plainSummary(t, [f('steam_api64.dll', 'emulator-replaced', 'broken')]), "1 file is damaged or replaced: steam_api64.dll (the emulator's Steam file).")
  const many = ['a', 'b', 'c', 'd', 'e'].map((n) => f(`${n}.dll`, 'game', 'missing'))
  assert.match(plainSummary(t, many), /^5 files are missing: a\.dll .*c\.dll \(part of the game\) and 2 more\.$/)
  assert.equal(countLine(t, 1, 'missing'), '1 file is missing')
  assert.equal(plainSummary(t, []), '')
})

test("a mod's changed files never raise the card", () => {
  const found = [f('data.pak', 'game', 'changed'), f('x.dll', 'game', 'missing'), f('steam_api64.dll', 'emulator-replaced', 'broken')]
  assert.deepEqual(alarms(found).map((x) => x.path), ['x.dll', 'steam_api64.dll'])
})

test('a restore says what came back and what it takes to get the rest', () => {
  assert.equal(restoredLine(t, { restored: ['a.dll', 'b.exe'], fromArchive: 2, left: [], downloadSize: null }), '2 files are back from the download Kryoto kept.')
  assert.equal(
    restoredLine(t, { restored: ['a.dll'], fromArchive: 0, left: ['PlayGTAV.exe'], downloadSize: '95.3 GB' }),
    '1 file is back. 1 file is not on this PC any more. Downloading the game again (95.3 GB) brings it back: your saves and settings stay.',
  )
  assert.equal(restoredLine(t, { restored: [], fromArchive: 0, left: [], downloadSize: null }), 'Nothing was missing.')
})

test('when the last check ran', () => {
  assert.equal(checkedWhen(t, 1000, 1030), 'just now')
  assert.equal(checkedWhen(t, 1000, 1000 + 300), '5 minutes ago')
  assert.equal(checkedWhen(t, 1000, 1000 + 3600), '1 hour ago')
  // Midday in UTC: 1 January wherever the tests run.
  assert.match(checkedWhen(t, 43200, 10 * 86400), /^on (1 Jan|Jan 1)$/)
})
