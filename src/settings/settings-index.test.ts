// `pnpm test`: node's own runner, which reads TypeScript as it is. The index imports by alias, so it is read as text.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { anchorOf } from '../lib/setting-anchor.ts'

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8')
const folder = (path: string, ext: string) => readdirSync(new URL(path, import.meta.url)).filter((f) => f.endsWith(ext)).map((f) => read(path + f))

const english = Object.assign({}, ...folder('../i18n/messages/en/', '.json').map((s) => JSON.parse(s))) as Record<string, string>
const drawn = [...folder('./', '.tsx'), ...folder('../friends/', '.tsx')].join('\n')
const entries = [...read('./settings-index.ts').matchAll(/section: ([^,\n]+)(?: as const)?,\s+(?:anchor: '([^']+)',\s+)?label: '([^']+)',(?:\s+key: '([^']+)',)?/g)].map(
  ([, section, anchor, label, key]) => ({ section: section!, anchor, label: label!, key }),
)

test('a setting is listed under the words its page draws, in every language', () => {
  assert.ok(entries.length > 80, `${entries.length} entries read`)
  for (const e of entries) if (e.key) assert.equal(english[e.key], e.label, e.key)
  // Names that are the same everywhere, and nothing else, go without a message.
  assert.deepEqual([...new Set(entries.filter((e) => !e.key).map((e) => e.label))].sort(), ['Discord', 'Kryoto Mobile', 'Patchbay', 'Proton', 'VR'])
})

test("a setting's address is its English name, whatever language its title is drawn in", () => {
  const web = ["'profile'", "'appearance'", "'notifications'", "'security'", "'support'"]
  const lost = entries
    .filter((e) => !web.includes(e.section))
    .map((e) => e.anchor ?? anchorOf(e.label))
    .filter((a) => !drawn.includes(`anchor="${a}"`) && !drawn.includes(`anchorId('${a}')`))
  // A title in English in the code gives its own address (ui/index.tsx Section).
  assert.deepEqual(lost.filter((a) => ![...drawn.matchAll(/<Section[^>]*?\btitle="([^"]+)"/g)].some((m) => anchorOf(m[1]!) === a)), [])
})
