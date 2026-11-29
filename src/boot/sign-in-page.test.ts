// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { onSignInPage, settledOn, signInShows, SIGN_IN_PATIENCE_MS } from './sign-in-page.ts'

const at = (url: string, more: { loading?: boolean; error?: unknown } = {}) => ({ url, loading: false, error: null, ...more })

test('the sign-in pages keep the box open', () => {
  assert.equal(onSignInPage('https://kryo.to/login?next=/'), true)
  assert.equal(onSignInPage('https://kryo.to/verify-email'), true)
  assert.equal(onSignInPage('https://kryo.to/'), false)
  assert.equal(onSignInPage('https://kryo.to/loginhelp'), false)
})

test('a page sent back to a sign-in page counts as there once it has loaded', () => {
  // Signed in, it moves on; the site then bounces it back to have the email checked.
  assert.equal(settledOn(at('https://kryo.to/'), true), 'elsewhere')
  assert.equal(settledOn(at('https://kryo.to/verify-email', { loading: true }), true), null)
  assert.equal(settledOn(at('https://kryo.to/verify-email'), true), 'sign-in')
  // Not opened yet, or failed: neither.
  assert.equal(settledOn(at('https://kryo.to/login'), false), null)
  assert.equal(settledOn(at('https://kryo.to/login', { error: { message: 'offline' } }), true), null)
})

test('the box is never an empty frame: the page shows only once it is there, else it says why (KB-0404)', () => {
  // On its way: the box's own loading bar, not the web view.
  assert.equal(signInShows(null, false, 0), 'loading')
  assert.equal(signInShows(null, false, SIGN_IN_PATIENCE_MS - 1), 'loading')
  // Loaded and reported on a sign-in page: the page.
  assert.equal(signInShows('sign-in', false, 0), 'page')
  assert.equal(signInShows('sign-in', false, 60_000), 'page')
  // Signed in on the page: the account is on its way.
  assert.equal(signInShows('elsewhere', false, 60_000), 'finishing')
  // Loaded at the sign-in address but the page never reported (the web view's
  // own error page, nothing drawn): not the page, so it runs out to stuck.
  const silent = settledOn({ url: 'https://kryo.to/login?next=/', loading: false, error: null, answered: false }, true)
  assert.equal(silent, null)
  assert.equal(signInShows(silent, false, SIGN_IN_PATIENCE_MS), 'stuck')
  assert.equal(settledOn({ url: 'https://kryo.to/login?next=/', loading: false, error: null, answered: true }, true), 'sign-in')
  // A load that hangs, or one that failed: Try again and the browser.
  assert.equal(signInShows(null, false, SIGN_IN_PATIENCE_MS), 'stuck')
  assert.equal(signInShows(null, true, 0), 'stuck')
  assert.equal(signInShows('sign-in', true, 0), 'stuck')
})
