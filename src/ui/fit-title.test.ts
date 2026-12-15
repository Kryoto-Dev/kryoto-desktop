import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fitTitle, initials } from './fit-title.ts'

// A monospace stand-in: every character 0.6 of the size wide.
const mono = (text: string, size: number) => text.length * size * 0.6

test('a cover-sized box sets the name large, broken between words only', () => {
  const fit = fitTitle('Cookie Clicker', 180, 270, mono)
  assert.equal(fit.kind, 'words')
  if (fit.kind !== 'words') return
  assert.ok(fit.size >= 18, String(fit.size))
  assert.deepEqual(fit.lines.join(' '), 'Cookie Clicker')
  for (const line of fit.lines) assert.ok(mono(line, fit.size) <= 180)
})

test('a word never breaks inside: a smaller size is taken instead', () => {
  const fit = fitTitle('Supercalifragilistic', 120, 200, mono)
  assert.equal(fit.kind, 'words')
  if (fit.kind === 'words') assert.ok(mono('Supercalifragilistic', fit.size) <= 120)
})

test('a list icon too small for any readable size gets the initials', () => {
  const fit = fitTitle('HZ Test', 24, 24, mono)
  assert.equal(fit.kind, 'initials')
  if (fit.kind === 'initials') {
    assert.equal(fit.text, 'HT')
    assert.ok(fit.size >= 8 && fit.size <= 12, String(fit.size))
  }
})

test('the lines fit the height at the size picked', () => {
  const fit = fitTitle('The Elder Scrolls V Skyrim Special Edition', 56, 32, mono)
  assert.equal(fit.kind, 'initials')
  const tall = fitTitle('The Elder Scrolls V Skyrim Special Edition', 200, 120, mono)
  assert.equal(tall.kind, 'words')
  if (tall.kind === 'words') assert.ok(tall.lines.length * tall.size * 1.15 <= 120)
})

test('initials take letters and digits, at most three', () => {
  assert.equal(initials('order automatica'), 'OA')
  assert.equal(initials('A Game: of 7 parts'), 'AGO')
  assert.equal(initials('!!!'), '!')
})
