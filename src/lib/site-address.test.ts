import { test } from 'node:test'
import assert from 'node:assert/strict'
import { isFluxer, isKryotoChat, isMedia, monogram, siteAddress, siteName } from './site-address.ts'

test('what is typed becomes a web address, or nothing', () => {
  assert.equal(siteAddress('youtube.com'), 'https://youtube.com/')
  assert.equal(siteAddress('  https://web.fluxer.app/channels  '), 'https://web.fluxer.app/channels')
  assert.equal(siteAddress('http://192.168.1.4:8080'), 'http://192.168.1.4:8080/')
  assert.equal(siteAddress('https://me:secret@example.org/'), 'https://example.org/')
  for (const bad of ['', 'not an address', 'javascript:alert(1)', 'file:///C:/x', 'steam://run/1', 'http://tauri.localhost/', 'http://kimg.localhost/x', 'word']) {
    assert.equal(siteAddress(bad), null, bad)
  }
})

test('YouTube and Twitch are told apart from look-alikes', () => {
  assert.ok(isMedia('https://www.youtube.com/watch?v=x'))
  assert.ok(isMedia('https://m.twitch.tv/x'))
  assert.ok(!isMedia('https://youtube.com.evil.example/'))
  assert.ok(!isMedia('https://notyoutube.com/'))
  assert.ok(isFluxer('https://web.fluxer.app/'))
  assert.ok(!isFluxer('https://fluxer.app.example/'))
  assert.ok(isKryotoChat('https://chat.kryo.to/'))
})

test('a site without a title is named by its host', () => {
  assert.equal(siteName('https://www.pcgamingwiki.com/wiki/x'), 'pcgamingwiki.com')
  assert.equal(monogram({ title: '', url: 'https://www.protondb.com/' }), 'P')
  assert.equal(monogram({ title: 'r/kryoto', url: 'https://reddit.com' }), 'R')
})
