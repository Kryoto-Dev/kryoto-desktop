// Kryoto Shelf's tokens, made by kryo.to's own generator (one source for every
// app: kryo.to design/shelf/, CONTRACT.md in design-handoff/shelf-mono).
//
//   node scripts/shelf-tokens.mjs           writes src/styles/shelf-tokens.css and .json
//   node scripts/shelf-tokens.mjs --check   fails when they differ from what kryo.to makes
//
// kryo.to is looked for beside this repository (KRYO_TO_DIR, ../kryo.to, then
// ../kryo.to-shelf). Without it (CI checks out this repository alone) the
// check says so and passes: the files are committed, so the app builds anyway.
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

const here = path.resolve(import.meta.dirname, '..')
const css = path.join(here, 'src', 'styles', 'shelf-tokens.css')
const json = path.join(here, 'src', 'styles', 'shelf-tokens.json')
const check = process.argv.includes('--check')

const candidates = [process.env.KRYO_TO_DIR, path.join(here, '..', 'kryo.to'), path.join(here, '..', 'kryo.to-shelf')].filter(Boolean)
const site = candidates.find((dir) => fs.existsSync(path.join(dir, 'scripts', 'shelf-tokens.mjs')))
if (!site) {
  console.log('shelf-tokens: kryo.to is not beside this repository; the committed tokens are kept as they are.')
  process.exit(0)
}
const generator = path.join(site, 'scripts', 'shelf-tokens.mjs')

// The owner's rule (design-handoff/shelf-mono/OWNER-CORRECTIONS.md 2): a
// calendar season looks the same in both designs. Any season rule in the
// generated file is left out of Desktop's copy, so styles.css's own seasons
// apply on Shelf exactly as on Classic.
function withoutSeasons(file) {
  const text = fs.readFileSync(file, 'utf8')
  const kept = text
    .replace(/\/\*[^*]*\bseason\b[^*]*\*\/\s*/gi, '')
    .replace(/[^{}]*\[data-season[^{}]*\{[^}]*\}\s*/g, '\n')
  if (kept !== text) fs.writeFileSync(file, kept)
}

if (!check) {
  execFileSync(process.execPath, [generator, '--css', css, '--json', json], { stdio: 'inherit' })
  withoutSeasons(css)
  process.exit(0)
}

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'shelf-tokens-'))
try {
  const outCss = path.join(tmp, 'shelf-tokens.css')
  const outJson = path.join(tmp, 'shelf-tokens.json')
  execFileSync(process.execPath, [generator, '--css', outCss, '--json', outJson], { stdio: 'ignore' })
  withoutSeasons(outCss)
  const same = (a, b) => fs.readFileSync(a, 'utf8').replace(/\r\n/g, '\n') === fs.readFileSync(b, 'utf8').replace(/\r\n/g, '\n')
  const stale = [[css, outCss], [json, outJson]].filter(([mine, made]) => !fs.existsSync(mine) || !same(mine, made)).map(([mine]) => path.relative(here, mine))
  if (stale.length) {
    console.error(`shelf-tokens: ${stale.join(' and ')} differ from kryo.to's (${path.relative(here, site)}). Run node scripts/shelf-tokens.mjs.`)
    process.exit(1)
  }
  console.log(`shelf-tokens: in step with ${path.relative(here, site)}.`)
} finally {
  fs.rmSync(tmp, { recursive: true, force: true })
}
