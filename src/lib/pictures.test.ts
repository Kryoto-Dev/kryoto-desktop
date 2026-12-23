import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fitted, isInline, namedSize, realSize, shotAt } from './pictures.ts'

const HASH = 'a'.repeat(40)
const STEAM = `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1/ss_${HASH}`

test('a Steam screenshot is asked for at the size it is drawn', () => {
  assert.equal(shotAt(`${STEAM}.1920x1080.jpg?t=1`, 'thumb'), `${STEAM}.600x338.jpg?t=1`)
  assert.equal(shotAt(`${STEAM}.jpg`, 'full'), `${STEAM}.1920x1080.jpg`)
  assert.equal(shotAt('https://dl.kryo.to/p/abc.jpg', 'thumb'), 'https://dl.kryo.to/p/abc.jpg')
})

test('a picture on our own filehost is drawn small from its small copy, and opens as uploaded', () => {
  const address = (says: object) => `https://dl.kryo.to/d/${Buffer.from(JSON.stringify(says)).toString('base64url')}.c2ln`
  const shot = address({ k: 'ab/AbCdEfGh12345678.png', d: 'inline', n: 'Écran.png' })
  assert.equal(shotAt(`${shot}?x=1`, 'thumb'), `https://kryo.to/api/media/small/640/${shot.slice('https://dl.kryo.to/d/'.length)}.webp`)
  assert.equal(shotAt(shot, 'full'), shot)
  const kept = [{ k: 'ab/AbCdEfGh12345678.gif', d: 'inline' }, { k: 'ab/AbCdEfGh12345678.png', d: 'attachment' }, { k: 'ab/AbCdEfGh12345678.png', d: 'inline', p: 1 }, {}]
  for (const says of kept) assert.equal(shotAt(address(says), 'thumb'), address(says))
  assert.equal(shotAt('https://dl.kryo.to/d/broken', 'thumb'), 'https://dl.kryo.to/d/broken')
})

test('the size is read from the address, also through the image cache', () => {
  const full = { width: 1920, height: 1080 }
  assert.deepEqual(namedSize(`${STEAM}.1920x1080.jpg`), full)
  assert.deepEqual(namedSize(`http://kimg.localhost/${encodeURIComponent(`${STEAM}.1920x1080.jpg`)}`), full)
  assert.equal(namedSize('https://kryo.to/100%.jpg'), null)
  assert.equal(namedSize('data:image/png;base64,AAAA'), null)
})

test('a picture fits whole and is never stretched past its real size', () => {
  assert.deepEqual(fitted({ width: 1920, height: 1080 }, { width: 960, height: 900 }), { width: 960, height: 540 })
  assert.deepEqual(fitted({ width: 400, height: 800 }, { width: 1200, height: 1000 }), { width: 400, height: 800 })
})

test('real size is offered only where it shows more', () => {
  const shot = { width: 1920, height: 1080 }
  assert.deepEqual(realSize(shot, { width: 1200, height: 675 }, 1), shot)
  // A phone: a pixel to a pixel.
  assert.deepEqual(realSize(shot, { width: 390, height: 219 }, 3), { width: 640, height: 360 })
  // A dense screen where that would be smaller than it is now.
  assert.deepEqual(realSize(shot, { width: 1280, height: 720 }, 2), shot)
  assert.equal(realSize(shot, shot, 1), null)
})

test('a picture in its own address has nothing to fetch', () => {
  assert.ok(isInline('data:image/png;base64,AAAA') && isInline('blob:http://x/1'))
  assert.ok(!isInline('kimg://localhost/x'))
})
