// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { minorOf, setupId, WHATS_NEW_FOR } from './whats-new.ts'

const version = (path: string) => JSON.parse(readFileSync(new URL(path, import.meta.url), 'utf8')).version as string

test("What's new is written for the version the app is", () => {
  // Both places a release takes its version from.
  for (const v of [version('../../package.json'), version('../../src-tauri/tauri.conf.json')]) {
    assert.equal(minorOf(v), WHATS_NEW_FOR, `the app is ${v}: rewrite WHATS_NEW in ui/FeatureNotice.tsx and set WHATS_NEW_FOR`)
  }
})

test("an update's What's new has an id of its own, once per minor version", () => {
  assert.equal(setupId('0.4'), 'setup-0-4')
  assert.equal(minorOf('0.4.2'), '0.4')
  assert.equal(minorOf('1.10.0'), '1.10')
  // Never the old fixed one, which everybody who updated before has seen.
  assert.notEqual(setupId(WHATS_NEW_FOR), 'setup-0-3-0')
})
