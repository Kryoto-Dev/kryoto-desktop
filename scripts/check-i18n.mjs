#!/usr/bin/env node
/**
 * Kryoto's language in Kryoto Desktop: every key the app's code asks for exists
 * in English. Part of `pnpm check`.
 *
 * The English is in src/i18n/messages/en/*.json, a copy of kryo.to's
 * messages/apps/en/ (`pnpm sync:i18n` in kryo.to, whose `pnpm check:i18n` fails
 * when the copy drifts). A key missing here would draw as the key itself, so a
 * new key goes into kryo.to first and is synced over.
 */
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url))
const enDir = join(root, 'src', 'i18n', 'messages', 'en')
const english = {}
for (const f of readdirSync(enDir).filter((n) => n.endsWith('.json'))) Object.assign(english, JSON.parse(readFileSync(join(enDir, f), 'utf8')))

const USES = [/\bt\(\s*'([\w.-]+)'/g, /\bt\(\s*"([\w.-]+)"/g, /<T\s+k="([\w.-]+)"/g, /\bparts\(\s*'([\w.-]+)'/g]
/** The first part of every key: a quoted `area.name` anywhere in the source (a table of labels, a ternary) is one too. */
const AREAS = [...new Set(Object.keys(english).map((k) => k.split('.')[0]))].join('|')
const QUOTED = new RegExp(`['"]((?:${AREAS})(?:\\.[A-Za-z0-9_]+)+)['"]`, 'g')
/** Look like a key and are none: a kind of notification, a site's address. */
const NOT_KEYS = new Set(['game.writeup', 'chat.kryo.to'])
/** Every key a line of code could ask for. */
function keysOf(source, asks) {
  const keys = new Set()
  if (asks) for (const pattern of USES) for (const m of source.matchAll(pattern)) keys.add(m[1])
  for (const m of source.matchAll(QUOTED)) keys.add(m[1])
  // t(shared ? 'one.key' : 'another.key', …)
  for (const call of source.matchAll(/\bt\(([^()`]*?\?[^()`]*?)[,)]/g)) for (const m of call[1].matchAll(/[?:]\s*'([\w.-]+\.[\w.-]+)'/g)) keys.add(m[1])
  // `area.name.${this ? 'one' : 'another'}`
  for (const m of source.matchAll(new RegExp(`\`((?:${AREAS})\\.[\\w.]*)\\$\\{([^{}\`]*)\\}([\\w.]*)\``, 'g'))) for (const w of m[2].matchAll(/[?:]\s*'([\w.]+)'/g)) keys.add(m[1] + w[1] + m[3])
  return keys
}
const problems = []
function walk(dir) {
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules' || name === 'pkg' || name.startsWith('.')) continue
    const file = join(dir, name)
    if (statSync(file).isDirectory()) walk(file)
    else if (/\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name)) {
      const source = readFileSync(file, 'utf8')
      const asks = /from '@\/i18n'|from '\.\/index'|useI18n|useT\(/.test(source)
      for (const key of keysOf(source, asks)) {
        if (/^[a-z]/i.test(key) && key.includes('.') && !NOT_KEYS.has(key) && english[key] === undefined) problems.push(`${relative(root, file)}: t('${key}') is not in src/i18n/messages/en/ (add it in kryo.to's messages/apps/en/, then pnpm sync:i18n there)`)
      }
    }
  }
}
walk(join(root, 'src'))
if (problems.length) {
  for (const p of problems) console.error(`  FAIL  ${p}`)
  process.exit(1)
}
console.log(`i18n: every key the app asks for is in English (${Object.keys(english).length} messages)`)
