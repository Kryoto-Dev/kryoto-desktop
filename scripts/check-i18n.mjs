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
const problems = []
function walk(dir) {
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules' || name === 'pkg' || name.startsWith('.')) continue
    const file = join(dir, name)
    if (statSync(file).isDirectory()) walk(file)
    else if (/\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name)) {
      const source = readFileSync(file, 'utf8')
      if (!/from '@\/i18n'|from '\.\/index'|useI18n|useT\(/.test(source)) continue
      for (const pattern of USES) {
        for (const m of source.matchAll(pattern)) {
          if (/^[a-z]/i.test(m[1]) && m[1].includes('.') && english[m[1]] === undefined) problems.push(`${relative(root, file)}: t('${m[1]}') is not in src/i18n/messages/en/ (add it in kryo.to's messages/apps/en/, then pnpm sync:i18n there)`)
        }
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
