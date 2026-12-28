import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Download } from './downloads'
import type { LibraryFolder } from '../downloads/FolderChoice'
import { nodeFit, sustainedSpeed } from './node-fit.ts'

const row = (o: Partial<Download>): Download => ({ id: 'a', status: 'installed', kdn: { manifestId: 'm' }, startedAt: 1000, unpackStartedAt: 1100, received: 2e9, ...o }) as Download
const folder = (o: Partial<LibraryFolder>): LibraryFolder => ({ path: 'C:\\Games', drive: 'C:', isDefault: true, exists: true, total: 2e12, free: 1.8e12, hardDisk: false, ...o })

test('a fast finished install on a roomy SSD qualifies, with what was measured', () => {
  // 2 GB in 100 s: 160 Mbit/s.
  assert.deepEqual(nodeFit([row({})], [folder({})]), { bitsPerSec: 160e6, freeBytes: 1.8e12, ssd: true })
})

test('only finished KDN runs long and big enough count', () => {
  assert.equal(sustainedSpeed([row({ status: 'downloading' })]), 0)
  assert.equal(sustainedSpeed([row({ kdn: null })]), 0)
  assert.equal(sustainedSpeed([row({ unpackStartedAt: 1010 })]), 0, 'a 10 s burst is not sustained')
  assert.equal(sustainedSpeed([row({ received: 5e8, unpackStartedAt: 1031 })]), 0, 'too little to count')
  assert.equal(sustainedSpeed([row({}), row({ unpackStartedAt: 1050 })]), 320e6, 'the fastest one')
})

test('a slow line, a full drive or a hard disk shows nothing', () => {
  assert.equal(nodeFit([row({ unpackStartedAt: 1400 })], [folder({})]), null, '40 Mbit/s')
  assert.equal(nodeFit([row({})], [folder({ free: 400e9 })]), null)
  assert.equal(nodeFit([row({})], [folder({ hardDisk: true })]), null)
  assert.equal(nodeFit([row({})], [folder({ exists: false })]), null)
  assert.equal(nodeFit([], [folder({})]), null)
})

test('a drive the PC cannot tell about is not held against it, and goes by the default folder', () => {
  assert.equal(nodeFit([row({})], [folder({ hardDisk: null })])?.ssd, null)
  assert.equal(nodeFit([row({})], [folder({ isDefault: false, free: 2e12 }), folder({ path: 'D:\\', free: 100e9 })]), null)
})
