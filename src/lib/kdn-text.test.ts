import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { kdnSaid, kdnText } from './kdn-text.ts'

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8').replace(/\r\n/g, '\n')
const english = JSON.parse(read('../i18n/messages/en/kdn.json')) as Record<string, string>

/** Every sentence in kdn.rs a player can be shown: what it returns as an error, puts in a row or a notice. */
function sentences(): string[] {
  const code = read('../../src-tauri/src/kdn.rs').split('#[cfg(test)]\nmod tests')[0]!.replace(/^\s*\/\/.*$/gm, '')
  const logged = /logging::\w+\([^;]*;/g
  return [...code.replace(logged, '').matchAll(/"((?:[^"\\\n]|\\.)*)"/g)]
    .map((m) => m[1]!)
    .filter((s) => /^(?:[A-Z{]|kryo\.to ).* .*/.test(s) && s.length > 14)
}

/** Said only in the log or in a development build. */
const NOT_SHOWN = [/^kryo\.to answered/, /^kryo\.to sent a KDN release that does not match/, /^Only in development builds/, /behind a link in the game's folder/, /is not in the new build and could not be removed/]

test('everything kdn.rs tells the player has a message of its own', () => {
  const said = sentences().filter((s) => !NOT_SHOWN.some((r) => r.test(s)))
  assert.ok(said.length > 25, `only ${said.length} sentences found: does this test still read kdn.rs right?`)
  for (const s of said) {
    const text = s.replace(/\{(?:wait|damaged)\}|^\{\}(?= pieces)/g, '7').replace(/\{\w*\}/g, 'X')
    const found = kdnSaid(text)
    assert.ok(found, `no kdn.said message for: ${text}`)
    assert.ok(english[found.key], `${found.key} is not in en/kdn.json`)
  }
})

test('the mirrors notices of downloads.rs too', () => {
  const code = read('../../src-tauri/src/downloads.rs')
  for (const name of ['STORAGE_FALLBACK', 'DAMAGE_FALLBACK']) {
    const text = new RegExp(`const ${name}: &str = "([^"]+)"`).exec(code)?.[1]
    assert.ok(text && kdnSaid(text), name)
  }
  for (const [text] of code.matchAll(/(?:kryo\.to does not hand out|This release is not on a mirror|This game is in Downloads already)[^"]+/g)) assert.ok(kdnSaid(text), text)
})

test('and why Play cannot start a game whose update stopped halfway (put_in.rs)', () => {
  const code = read('../../src-tauri/src/put_in.rs')
  const said = [...code.matchAll(/format!\("(The last update of [^"]+)"\)/g)].map((m) => m[1]!)
  assert.equal(said.length, 3)
  const keys = said.map((s) => kdnSaid(s.replace('{title}', 'Hades II'))).map((f) => (assert.equal(f?.vars.title, 'Hades II'), f!.key))
  assert.equal(new Set(keys).size, 3)
  for (const key of keys) assert.ok(english[key], `${key} is not in en/kdn.json`)
})

test('what was in the sentence is kept, and a reason is said in the same language', () => {
  const t = (key: string, vars?: Record<string, unknown>) => `${key}${vars && Object.keys(vars).length ? JSON.stringify(vars) : ''}`
  assert.equal(kdnText(t as never, 'Connection trouble (no answer). Trying again in 8 s.'), 'kdn.said.tryingAgain{"reason":"kdn.said.noAnswer","seconds":"8"}')
  assert.equal(kdnText(t as never, '12 pieces of the game kept arriving damaged. Something on your connection (an antivirus scanning downloads, a proxy) may be changing them; press Retry to try again.'), 'kdn.said.damaged{"count":12}')
  assert.equal(kdnText(t as never, 'Not enough space on D:.'), 'Not enough space on D:.')
  assert.equal(kdnText(t as never, null), null)
})
