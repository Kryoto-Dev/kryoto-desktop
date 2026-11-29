// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { onSignInPage, settledOn, signInShows, SIGN_IN_PATIENCE_MS } from './sign-in-page.ts'

// The Store's page as the shell sees it; `loads` counts the loads it has started.
type Page = { url: string; loading: boolean; error: unknown; answered: boolean; loads: number }
const at = (url: string, more: Partial<Page> = {}): Page => ({ url, loading: false, error: null, answered: true, loads: 1, ...more })

test('the sign-in pages keep the box open', () => {
  assert.equal(onSignInPage('https://kryo.to/login?next=/'), true)
  assert.equal(onSignInPage('https://kryo.to/verify-email'), true)
  assert.equal(onSignInPage('https://kryo.to/'), false)
  assert.equal(onSignInPage('https://kryo.to/loginhelp'), false)
})

test('a page sent back to a sign-in page counts as there once it has loaded', () => {
  // The box asked at load 1; this is load 2 and later.
  // Signed in, it moves on; the site then bounces it back to have the email checked.
  assert.equal(settledOn(at('https://kryo.to/', { loads: 2 }), 1), 'elsewhere')
  assert.equal(settledOn(at('https://kryo.to/verify-email', { loading: true, loads: 3 }), 1), null)
  assert.equal(settledOn(at('https://kryo.to/verify-email', { loads: 3 }), 1), 'sign-in')
  // Not asked yet, or failed: neither.
  assert.equal(settledOn(at('https://kryo.to/login', { loads: 2 }), null), null)
  assert.equal(settledOn(at('https://kryo.to/login', { error: { message: 'offline' }, loads: 2 }), 1), null)
})

/**
 * KB-0404, as reproduced in the dev app on 0.4.0's frontend: the Store sat on
 * kryo.to's home page (loaded, reported) when the box opened. Between the box's
 * navigation and the load's start, that page read as "signed in, moved on":
 * the view was hidden for "Signing you in", the load then began, and nothing
 * showed it again. The box stayed empty; Back and Sign in worked because the
 * Store was on /login by then. Fails on the old reading, where any loaded
 * page counted from the moment the box opened.
 */
test("the Store's page from before the box asked is never read as the box's answer (KB-0404)", () => {
  // The box opens with the Store on the home page; its load count is 4.
  const before = at('https://kryo.to/', { loads: 4 })
  assert.equal(settledOn(before, 4), null, 'the old page is not "signed in, moved on"')
  assert.equal(signInShows(settledOn(before, 4), false, 300), 'loading', 'so no "Signing you in", and the view stays for the page')
  // The box's own load starts, then lands on the sign-in page and reports.
  assert.equal(settledOn(at('https://kryo.to/', { loading: true, answered: false, loads: 5 }), 4), null)
  assert.equal(settledOn(at('https://kryo.to/login?next=/', { answered: false, loads: 5 }), 4), null)
  const landed = settledOn(at('https://kryo.to/login?next=/', { loads: 5 }), 4)
  assert.equal(landed, 'sign-in')
  assert.equal(signInShows(landed, false, 2000), 'page', 'the first open shows the page')
  // The second open (the Store already on /login) reads the same way.
  assert.equal(settledOn(at('https://kryo.to/login?next=/', { loads: 5 }), 5), null)
  assert.equal(settledOn(at('https://kryo.to/login?next=/', { loads: 6 }), 5), 'sign-in')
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
  const silent = settledOn(at('https://kryo.to/login?next=/', { answered: false, loads: 2 }), 1)
  assert.equal(silent, null)
  assert.equal(signInShows(silent, false, SIGN_IN_PATIENCE_MS), 'stuck')
  // The last resort: a load that hangs, or one that failed: Try again and the browser.
  assert.equal(signInShows(null, false, SIGN_IN_PATIENCE_MS), 'stuck')
  assert.equal(signInShows(null, true, 0), 'stuck')
  assert.equal(signInShows('sign-in', true, 0), 'stuck')
})
