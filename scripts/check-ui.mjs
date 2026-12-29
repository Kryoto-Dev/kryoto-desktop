// Requires Playwright with Chromium. Run against `pnpm dev`: node scripts/check-ui.mjs.
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { createRequire } from 'node:module'
const { chromium } = createRequire(import.meta.url)('playwright')
const browser = await chromium.launch({ headless: true, ...(process.env.PLAYWRIGHT_BROWSER_CHANNEL ? { channel: process.env.PLAYWRIGHT_BROWSER_CHANNEL } : {}) })
const page = await browser.newPage({ viewport: { width: 1280, height: 1000 } })
const base = process.env.DESKTOP_TEST_URL ?? 'http://127.0.0.1:1421'
const failures = []
page.on('pageerror', e => failures.push(e.message))
const check = async (name, fn) => { await fn(); console.log(`PASS ${name}`) }
// A game's row in Your games: its name, then its update when it has one.
const gameRow = title => new RegExp(`^${title}(?: (?:Update|Updating)\\b.*)?$`)
const expectText = async (selector, text) => page.waitForFunction(([s, t]) => document.querySelector(s)?.textContent?.includes(t), [selector, text])
try {
  await check('pending launch cancellation returns Stop to Play without a process event', async () => {
    const launch = await browser.newPage()
    launch.on('pageerror', e => failures.push(e.message))
    await launch.goto(`${base}/test/launch.html`)
    await launch.waitForFunction(() => document.querySelector('#loaded')?.textContent === 'true')
    const button = launch.locator('#play-stop')
    await button.click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Stop')
    await button.click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Play')
    assert.equal((await launch.evaluate(() => window.launchFixture.stats())).stops, 1)
    await launch.evaluate(() => window.launchFixture.fail('Launch cancelled.'))
    assert.equal(await launch.locator('#error').textContent(), '')
    await launch.close()
  })
  await check('a late start after cancellation is stopped without reviving the Stop button', async () => {
    const launch = await browser.newPage()
    await launch.goto(`${base}/test/launch.html`)
    await launch.waitForFunction(() => document.querySelector('#loaded')?.textContent === 'true')
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Stop')
    await launch.evaluate(() => window.launchFixture.stopError('It is not running.'))
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Play')
    await launch.evaluate(() => {
      window.launchFixture.stopError(null)
      window.launchFixture.live(true)
      window.launchFixture.event(true)
      window.launchFixture.acknowledge()
    })
    await launch.waitForFunction(() => window.launchFixture.stats().stops >= 2)
    assert.equal(await launch.locator('#play-stop').textContent(), 'Play')
    assert.equal(await launch.locator('#error').textContent(), '')
    await launch.close()
  })
  await check('Play can retry after cancellation while the old launch finishes', async () => {
    const launch = await browser.newPage()
    await launch.goto(`${base}/test/launch.html`)
    await launch.waitForFunction(() => document.querySelector('#loaded')?.textContent === 'true')
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Stop')
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Play')
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => window.launchFixture.stats().launches === 2)
    await launch.evaluate(() => window.launchFixture.fail('Launch cancelled.'))
    await launch.evaluate(() => new Promise(requestAnimationFrame))
    assert.equal(await launch.locator('#play-stop').textContent(), 'Stop')
    assert.equal(await launch.locator('#error').textContent(), '')
    await launch.evaluate(() => { window.launchFixture.live(true); window.launchFixture.event(true); window.launchFixture.acknowledge() })
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Play')
    await launch.close()
  })
  await check('missed start and exit events reconcile with native state; stale reads cannot revive Stop', async () => {
    const launch = await browser.newPage()
    await launch.goto(`${base}/test/launch.html`)
    await launch.waitForFunction(() => document.querySelector('#loaded')?.textContent === 'true')
    await launch.locator('#play-stop').click()
    await launch.evaluate(() => { window.launchFixture.live(true); window.launchFixture.acknowledge() })
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Stop')
    await launch.evaluate(() => window.launchFixture.live(false))
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Play')
    await launch.evaluate(() => { window.launchFixture.live(true); window.launchFixture.event(true); window.launchFixture.deferRunning() })
    await launch.locator('#reload').click()
    await launch.evaluate(() => { window.launchFixture.live(false); window.launchFixture.event(false, true) })
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Play')
    await launch.evaluate(() => window.launchFixture.staleRunning())
    await launch.evaluate(() => new Promise(requestAnimationFrame))
    assert.equal(await launch.locator('#play-stop').textContent(), 'Play')
    assert.equal(await launch.locator('#error').textContent(), '')
    await launch.close()
  })
  await check('while a game runs, the poll asks which games run, not for the whole library', async () => {
    const launch = await browser.newPage()
    await launch.goto(`${base}/test/launch.html`)
    await launch.waitForFunction(() => document.querySelector('#loaded')?.textContent === 'true')
    const lists = () => launch.evaluate(() => window.launchFixture.stats().lists)
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Stop')
    let before = await lists()
    // Only starting, not running in Rust yet: the poll keeps it.
    await launch.waitForTimeout(3_000)
    assert.equal(await launch.locator('#play-stop').textContent(), 'Stop')
    assert.equal(await lists(), before)
    await launch.evaluate(() => { window.launchFixture.live(true); window.launchFixture.acknowledge() })
    await launch.waitForFunction(n => window.launchFixture.stats().lists > n, before)
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Stop')
    before = await lists()
    await launch.waitForTimeout(3_000)
    assert.equal(await launch.locator('#play-stop').textContent(), 'Stop')
    assert.equal(await lists(), before)
    // A lost exit event: back to Play, and the list once for the new playtime.
    await launch.evaluate(() => window.launchFixture.live(false))
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Play')
    assert.equal(await lists(), before + 1)
    await launch.close()
  })
  await check('a game started from elsewhere reads the list once, for its new lastPlayed', async () => {
    const launch = await browser.newPage()
    await launch.goto(`${base}/test/launch.html`)
    await launch.waitForFunction(() => document.querySelector('#loaded')?.textContent === 'true')
    const lists = () => launch.evaluate(() => window.launchFixture.stats().lists)
    const before = await lists()
    // Started from the phone: only its event reaches this window.
    await launch.evaluate(() => { window.launchFixture.live(true); window.launchFixture.event(true) })
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Stop')
    await launch.waitForFunction(() => document.querySelector('#last')?.textContent === '1700000000')
    assert.equal(await lists(), before + 1)
    await launch.waitForTimeout(3_000)
    assert.equal(await lists(), before + 1)
    await launch.close()
  })
  await check('a missed start event is caught by the poll, and the list read once for lastPlayed', async () => {
    const launch = await browser.newPage()
    await launch.goto(`${base}/test/launch.html`)
    await launch.waitForFunction(() => document.querySelector('#loaded')?.textContent === 'true')
    const lists = () => launch.evaluate(() => window.launchFixture.stats().lists)
    const before = await lists()
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Stop')
    // Running in Rust, but neither its event nor the launch's acknowledgement came.
    await launch.evaluate(() => window.launchFixture.live(true))
    await launch.waitForFunction(() => document.querySelector('#last')?.textContent === '1700000000')
    assert.equal(await lists(), before + 1)
    await launch.waitForTimeout(3_000)
    assert.equal(await launch.locator('#play-stop').textContent(), 'Stop')
    assert.equal(await lists(), before + 1)
    await launch.close()
  })
  await check('failed launch and failed termination are visible and retryable', async () => {
    const launch = await browser.newPage()
    await launch.goto(`${base}/test/launch.html`)
    await launch.waitForFunction(() => document.querySelector('#loaded')?.textContent === 'true')
    await launch.locator('#play-stop').click()
    await launch.evaluate(() => window.launchFixture.fail('Could not start the executable.'))
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Play')
    assert.equal(await launch.locator('#error').textContent(), 'Could not start the executable.')
    await launch.locator('#play-stop').click()
    await launch.evaluate(() => { window.launchFixture.live(true); window.launchFixture.event(true); window.launchFixture.acknowledge() })
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Stop')
    await launch.evaluate(() => window.launchFixture.stopError('Access denied.'))
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => document.querySelector('#error')?.textContent === 'Access denied.')
    assert.equal(await launch.locator('#play-stop').textContent(), 'Stop')
    await launch.evaluate(() => window.launchFixture.stopError(null))
    await launch.locator('#play-stop').click()
    await launch.waitForFunction(() => document.querySelector('#play-stop')?.textContent === 'Play')
    await launch.close()
  })
  await check('desktop hover menus survive live download updates and retain selection', async () => {
    const nav = await browser.newPage()
    nav.on('pageerror', e => failures.push(e.message))
    await nav.goto(`${base}/test/nav.html`)
    const library = nav.getByRole('button', { name: 'library', exact: true })
    await library.hover()
    const item = nav.getByRole('menuitem', { name: 'Downloads', exact: true })
    await item.waitFor(); await item.hover(); await item.focus()
    for (let i = 1; i <= 30; i++) {
      await nav.evaluate(() => window.navFixture.tick())
      await nav.waitForFunction(n => document.querySelector('#progress')?.textContent === String(n), i)
      assert.equal(await library.getAttribute('aria-expanded'), 'true')
      assert.equal(await nav.evaluate(() => document.activeElement?.textContent), 'Downloads')
      await nav.waitForTimeout(50)
    }
    assert.equal(await nav.evaluate(() => window.navFixture.calls.filter(c => c.startsWith('menu_')).length), 0)
    await nav.keyboard.press('Enter')
    assert.equal(await nav.evaluate(() => window.navFixture.selected()), 30)
    await library.focus(); await nav.keyboard.press('ArrowDown')
    await item.waitFor(); await nav.keyboard.press('Escape')
    assert.equal(await nav.getByRole('menu').count(), 0)
    assert.equal(await nav.evaluate(() => document.activeElement?.textContent), 'library')
    await library.hover(); await item.waitFor(); await nav.locator('#progress').hover()
    await nav.waitForFunction(() => !document.querySelector('[role="menu"]'))
    await nav.getByRole('button', { name: 'store', exact: true }).click()
    await library.hover()
    await nav.waitForFunction(() => window.navFixture.calls.includes('menu_open'))
    assert.equal(await nav.getByRole('menu').count(), 0)
    await nav.locator('#local').click()
    await library.hover(); await item.waitFor()
    assert(await nav.evaluate(() => window.navFixture.calls.includes('menu_close')))
    await nav.close()
  })
  await check('row search finds a game through a misspelling and opens it', async () => {
    // Short window: the panel has more rows than room and must stay its own.
    const nav = await browser.newPage({ viewport: { width: 1240, height: 240 } })
    nav.on('pageerror', e => failures.push(e.message))
    // No catalogue to ask: the games already on this PC answer by themselves.
    await nav.route('**/api/games/search**', route => route.fulfill({ json: { results: [] } }))
    await nav.goto(`${base}/test/nav.html`)
    await nav.getByRole('button', { name: 'Search', exact: true }).click()
    const field = nav.getByRole('combobox', { name: 'Search games, settings and pages' })
    await field.waitFor()
    assert.equal(await nav.getByRole('listbox').isVisible(), true)
    const fit = await nav.evaluate(() => {
      const panel = document.querySelector('[data-kryo-float]')
      const list = document.getElementById('row-search-results')
      const box = panel.getBoundingClientRect()
      const foot = panel.lastElementChild.getBoundingClientRect()
      return {
        rows: list.querySelectorAll('[role=option]').length,
        inside: box.bottom <= window.innerHeight && foot.bottom <= box.bottom + 1,
        scrolls: list.scrollHeight > list.clientHeight,
      }
    })
    assert(fit.rows >= 5)
    assert.equal(fit.inside, true)
    assert.equal(fit.scrolls, true)
    await field.fill('enzme')
    await nav.getByRole('option', { name: /Enzyme/ }).waitFor()
    await nav.keyboard.press('Enter')
    assert.equal(await nav.evaluate(() => window.navFixture.searched()), 'enzyme')
    assert.equal(await nav.getByRole('listbox').count(), 0)
    // `/` opens it from anywhere, and Escape closes it.
    await nav.keyboard.press('/')
    await field.waitFor()
    await nav.keyboard.press('Escape')
    await nav.waitForFunction(() => !document.querySelector('#row-search-results'))
    await nav.close()
  })
  await check('the sign-in box shows its page again when sent back to a sign-in page', async () => {
    const signin = await browser.newPage({ viewport: { width: 1280, height: 1000 } })
    signin.on('pageerror', e => failures.push(e.message))
    await signin.goto(`${base}/test/signin.html`)
    // KB-0404: the box opens with the Store still on the home page. That page
    // is not the box's answer: no "Signing you in", the view stays hidden for
    // the box's own load, and the first open shows the sign-in page once it
    // has loaded. 0.4.0 and 0.4.1 hid the view here and never showed it again.
    await signin.waitForTimeout(900)
    assert.notEqual(await signin.evaluate(() => window.signinFixture.shown()), true)
    assert.equal(await signin.getByText('Signing you in').count(), 0)
    await signin.evaluate(() => window.signinFixture.at('https://kryo.to/login?next=/', true))
    await signin.waitForTimeout(300)
    assert.notEqual(await signin.evaluate(() => window.signinFixture.shown()), true)
    await signin.evaluate(() => window.signinFixture.at('https://kryo.to/login?next=/'))
    await signin.waitForFunction(() => window.signinFixture.shown() === true, null, { timeout: 5_000 })
    // Signed in: the page moves on, and the box says so over a hidden page.
    await signin.evaluate(() => window.signinFixture.at('https://kryo.to/'))
    await signin.waitForFunction(() => window.signinFixture.shown() === false)
    // The site sends it back to have the email checked: shown once it has loaded there.
    await signin.evaluate(() => window.signinFixture.at('https://kryo.to/verify-email', true))
    await signin.waitForTimeout(300)
    assert.equal(await signin.evaluate(() => window.signinFixture.shown()), false)
    await signin.evaluate(() => window.signinFixture.at('https://kryo.to/verify-email'))
    await signin.waitForFunction(() => window.signinFixture.shown() === true, null, { timeout: 5_000 })
    await signin.close()
  })
  await page.goto(`${base}/test/ui.html`)
  await check('loading is distinct from an empty download list', async () => {
    await expectText('#downloads', 'Loading downloads')
    assert(!await page.locator('#downloads').innerText().then(t => t.includes('No downloads')))
    await page.evaluate(() => window.fixture.reject('downloads_list'))
    await expectText('#downloads', 'Downloads unavailable')
    await page.locator('#downloads').getByRole('button', { name: 'Retry', exact: true }).click()
    await expectText('#downloads', 'Loading downloads')
    await page.evaluate(() => window.fixture.resolve('downloads_list', []))
    await expectText('#downloads', 'No downloads')
  })
  await check('quick-exit explanation survives a successful refresh', async () => {
    await page.evaluate(() => window.fixture.resolve('library_list', []))
    await page.evaluate(() => window.fixture.emit('game-state', { id: 'fixture', running: false, seconds: 1, code: 0 }))
    await expectText('#library-error', 'closed again')
    await page.evaluate(() => window.fixture.resolve('library_list', []))
    await expectText('#library-error', 'closed again')
  })
  await check('a stale library response cannot replace the latest one', async () => {
    await page.locator('#reload-library').click(); await page.locator('#reload-library').click()
    await page.evaluate(() => window.fixture.resolve('library_list', [{ ...window.fixture.game, title: 'Newest' }], true))
    await expectText('#library-games', 'Newest')
    await page.evaluate(() => window.fixture.resolve('library_list', [{ ...window.fixture.game, title: 'Stale' }]))
    assert.equal(await page.locator('#library-games').textContent(), 'Newest')
  })
  await check('dialogs isolate the background, wrap focus, and restore the trigger', async () => {
    await page.locator('#open').click()
    assert(await page.locator('#root').evaluate(el => el.inert))
    await page.locator('#last').focus(); await page.keyboard.press('Tab')
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), 'Close')
    await page.keyboard.press('Shift+Tab')
    assert.equal(await page.evaluate(() => document.activeElement?.id), 'last')
    await page.locator('#nested').click()
    await page.locator('#nested-last').focus(); await page.keyboard.press('Tab')
    assert(await page.getByRole('dialog', { name: 'Nested fixture', exact: true }).evaluate(el => el.contains(document.activeElement)))
    await page.keyboard.press('Escape')
    assert.equal(await page.evaluate(() => document.activeElement?.id), 'nested')
    await page.keyboard.press('Escape')
    assert.equal(await page.evaluate(() => document.activeElement?.id), 'open')
    assert(!await page.locator('#root').evaluate(el => el.inert))
  })
  await check('choice and menu keyboard behavior', async () => {
    await page.locator('#open').click()
    await page.getByRole('radio', { name: 'Alpha', exact: true }).focus()
    await page.keyboard.press('ArrowRight')
    assert.equal(await page.getByRole('radio', { name: 'Beta', exact: true }).getAttribute('aria-checked'), 'true')
    assert.equal(await page.getByRole('radio', { name: 'Alpha', exact: true }).getAttribute('tabindex'), '-1')
    const dropdown = page.getByRole('button', { name: 'Fixture dropdown', exact: true })
    await dropdown.focus(); await page.keyboard.press('ArrowDown')
    assert.equal(await page.evaluate(() => document.activeElement?.textContent?.trim()), 'Beta')
    await page.keyboard.press('Home'); await page.keyboard.press('Enter')
    assert.equal(await page.getByRole('radio', { name: 'Alpha', exact: true }).getAttribute('aria-checked'), 'true')
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), 'Fixture dropdown')
    await dropdown.click(); await page.keyboard.press('Escape')
    assert.equal(await page.getByRole('dialog').count(), 1)
    const menu = page.getByRole('button', { name: 'Fixture menu', exact: true })
    await menu.focus(); await page.keyboard.press('ArrowDown'); await page.keyboard.press('End')
    assert.equal(await page.evaluate(() => document.activeElement?.textContent?.trim()), 'Last action')
    await page.keyboard.press('Escape')
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), 'Fixture menu')
    await page.keyboard.press('Escape')
  })
  await check('Play is visible on keyboard focus and touch', async () => {
    const play = page.locator('#library').getByRole('button', { name: 'Play Fixture game', exact: true })
    await play.focus()
    await page.waitForFunction(() => {
      const el = [...document.querySelectorAll('#library button')].find(b => b.getAttribute('aria-label') === 'Play Fixture game')
      return el && getComputedStyle(el).opacity === '1'
    })
    const context = await browser.newContext({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } })
    const touch = await context.newPage(); await touch.goto(`${base}/test/ui.html`)
    const target = touch.locator('#library').getByRole('button', { name: 'Play Fixture game', exact: true })
    await target.waitFor()
    assert.equal(await target.evaluate(el => getComputedStyle(el).opacity), '1')
    await touch.waitForFunction(() => {
      const el = document.querySelector('[aria-label="Play Fixture game"]')
      const box = el?.getBoundingClientRect()
      return box && box.width >= 44 && box.height >= 44
    })
    const box = await target.boundingBox(); assert(box && box.width >= 44 && box.height >= 44)
    await context.close()
  })
  await check('failed search offers Retry instead of saying no games matched', async () => {
    let failed = true
    await page.route('**/api/games/search?**', route => route.fulfill({ status: failed ? 503 : 200, contentType: 'application/json', body: JSON.stringify(failed ? { error: 'Search unavailable' } : { results: [] }) }))
    await page.locator('#search').click()
    await page.getByPlaceholder(/Search|search/).fill('Fixture title')
    await expectText('[role="dialog"]', 'Try again')
    failed = false
    await page.getByRole('dialog').getByRole('button', { name: 'Retry', exact: true }).click()
    await expectText('[role="dialog"]', 'Nothing on kryo.to by that name')
    // Nothing found: Request a game, with what was typed (F8).
    await page.getByRole('dialog').getByRole('button', { name: 'Request a game', exact: true }).click()
    assert.equal(await page.evaluate(() => window.requested), 'Fixture title')
    await page.keyboard.press('Escape')
  })
  await check("What's new counts as seen when it opens, and stays until it is closed (KB-0259)", async () => {
    // A window that went down while it was up (the Linux video crash) opened it again, in a loop.
    const news = await browser.newPage({ viewport: { width: 1280, height: 900 } })
    news.on('pageerror', e => failures.push(e.message))
    // The boot's game-runtimes question comes first otherwise, as in the checks below.
    await news.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    try {
      await news.goto(`${base}/?whatsnew`)
      const dialog = news.getByRole('dialog', { name: /^What's new in Kryoto Desktop/ })
      await dialog.waitFor()
      const seen = () => news.evaluate(async () => (await (await import('/src/lib/bridge.ts')).call('settings_get')).seenNotices)
      // This version's id (lib/whats-new.ts), never the old fixed one.
      const id = await news.evaluate(async () => (await import('/src/setup/FirstStart.tsx')).SETUP_ID)
      assert.notEqual(id, 'setup-0-3-0')
      let saved = []
      for (let i = 0; i < 20 && !saved.includes(id); i++) {
        await news.waitForTimeout(100)
        saved = await seen()
      }
      assert.ok(saved.includes(id), `saved as seen while open: ${JSON.stringify(saved)}`)
      assert.equal(await dialog.count(), 1)
    } finally {
      await news.close()
    }
  })
  await check('prompts that open by themselves take turns and never land on a dialog', async () => {
    const want = id => page.evaluate(i => document.getElementById(`want-${i}`).click(), id)
    const only = async title => {
      await page.getByRole('dialog', { name: title }).waitFor()
      assert.equal(await page.getByRole('dialog').count(), 1)
    }
    const notice = page.locator('#notice-shown')
    await want('notice')
    await notice.waitFor()
    await want('found')
    await only('Prompt found')
    assert.equal(await notice.count(), 0)
    await want('intro')
    await want('update')
    await only('Prompt found')
    await page.keyboard.press('Escape')
    await only('Prompt update')
    await page.keyboard.press('Escape')
    await only('Prompt intro')
    await page.keyboard.press('Escape')
    await notice.waitFor()
    await page.locator('#open').click()
    await only('Fixture controls')
    assert.equal(await notice.count(), 0)
    await want('found')
    await page.waitForTimeout(100)
    await only('Fixture controls')
    await page.keyboard.press('Escape')
    await only('Prompt found')
    await page.evaluate(() => window.holdPrompts(true))
    await page.getByRole('dialog').waitFor({ state: 'detached' })
    assert.equal(await notice.count(), 0)
    await page.evaluate(() => window.holdPrompts(false))
    await only('Prompt found')
    await page.keyboard.press('Escape')
    await notice.waitFor()
    await want('notice')
  })
  await check('native and web bridges never load preview fixtures or start simulation timers', async () => {
    for (const mode of ['native', 'web', 'preview']) {
      const probe = await browser.newPage()
      const requests = []
      probe.on('request', r => { if (r.url().includes('/src/lib/preview.ts')) requests.push(r.url()) })
      await probe.goto(`${base}/test/bridge.html?mode=${mode}`)
      await probe.waitForFunction(() => document.querySelector('#result')?.textContent === 'Ready')
      const state = await probe.evaluate(() => window.bridgeResult)
      assert.equal(state.intervals, mode === 'preview' ? 1 : 0)
      assert.equal(state.cleared, mode === 'preview' ? 1 : 0)
      assert.equal(requests.length, mode === 'preview' ? 1 : 0)
      if (mode !== 'preview') assert.equal(state.result, mode)
      await probe.close()
    }
  })
  await check('settings recovery precedes normal controls and retains privacy choices on failure', async () => {
    const recovery = await browser.newPage({ viewport: { width: 1100, height: 800 } })
    recovery.on('pageerror', e => failures.push(e.message))
    await recovery.goto(`${base}/test/recovery.html`)
    const button = recovery.getByRole('button', { name: 'Use defaults', exact: true })
    await button.waitFor()
    assert.equal(await recovery.getByRole('button', { name: 'Quit Kryoto', exact: true }).count(), 1)
    await button.click()
    await recovery.getByText('Synthetic permission refusal. Original kept.', { exact: true }).waitFor()
    assert.equal(await button.count(), 1)
    await button.click()
    await recovery.waitForFunction(() => window.recoveryFixture.saved?.recoveryError === null)
    const saved = await recovery.evaluate(() => window.recoveryFixture.saved)
    assert.equal(saved.sendReports, false); assert.equal(saved.sharePlaytime, false)
    await recovery.waitForFunction(() => ![...document.querySelectorAll('button')].some(b => b.textContent === 'Use defaults'))
    await recovery.close()
  })
  await check('Play starts without a launch-choice dialog and alternate modes remain available', async () => {
    const game = await browser.newPage({ viewport: { width: 1280, height: 1000 } })
    game.on('pageerror', e => failures.push(e.message))
    await game.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    try {
      await game.goto(base)
      await game.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Captain Hardcore') }).click()
      const region = game.getByRole('region', { name: 'Captain Hardcore', exact: true })
      await region.getByRole('button', { name: 'Ways to play', exact: true }).click()
      await game.getByText('Captain Hardcore Desktop Mode', { exact: true }).waitFor()
      await game.keyboard.press('Escape')
      // Its new build makes the button Update; playing the installed one is in the menu.
      await region.getByRole('button', { name: 'Update', exact: true }).waitFor()
      await region.getByRole('button', { name: 'Ways to play', exact: true }).click()
      await game.getByRole('menuitem', { name: 'Play without updating', exact: true }).click()
      // The sample game has hours its folder remembers: Play asks about those first.
      await game.getByRole('dialog', { name: 'Welcome back', exact: true }).getByRole('button', { name: 'Later', exact: true }).click()
      await region.getByRole('button', { name: 'Stop', exact: true }).waitFor()
      assert.equal(await game.getByRole('dialog', { name: 'Play Captain Hardcore', exact: true }).count(), 0)
      await game.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: 'Stop Captain Hardcore', exact: true }).click()
      await region.getByRole('button', { name: 'Update', exact: true }).waitFor()
    } finally { await game.close() }
  })
  await check('a failed Play is told where it was pressed, and only its own game page keeps it', async () => {
    const game = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    game.on('pageerror', e => failures.push(e.message))
    await game.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    try {
      await game.goto(base)
      const rail = game.getByRole('complementary', { name: 'Your games' })
      await rail.waitFor()
      await game.evaluate(async () => {
        // The addresses the app loaded: an edit gives them a ?t= and a plain import a second copy.
        const loaded = name => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(`/src/lib/${name}.ts`))
        const bridge = await import(loaded('bridge'))
        const preview = await import(loaded('preview'))
        bridge.useWebBackend({
          call: (c, a) => (c === 'game_launch' ? Promise.reject(`Synthetic ${c} failure`) : preview.previewCall(c, a)),
          on: (e, h) => preview.previewBus.on(e, h),
        })
      })
      await game.getByRole('button', { name: 'Play Hades', exact: true }).click()
      const notice = game.locator('.kryo-toast').filter({ hasText: 'Synthetic game_launch failure' })
      await notice.getByText('Hades', { exact: true }).waitFor()
      await rail.getByRole('button', { name: gameRow('Celeste') }).click()
      const other = game.getByRole('region', { name: 'Celeste', exact: true })
      await other.waitFor()
      assert.equal(await other.getByText('Synthetic game_launch failure').count(), 0)
      await notice.getByRole('button').first().click()
      await game.getByRole('region', { name: 'Hades', exact: true }).getByText('Synthetic game_launch failure').waitFor()
    } finally { await game.close() }
  })
  await check('a question Play asks in Big Picture opens over it and B answers the question', async () => {
    const game = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    game.on('pageerror', e => failures.push(e.message))
    await game.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    try {
      await game.goto(base)
      await game.getByRole('complementary', { name: 'Your games' }).waitFor()
      // No menu bar (F5): what it held that has no tab is in the account menu.
      assert.equal(await game.getByRole('group', { name: 'Menus' }).count(), 0)
      for (const name of ['View', 'Games', 'Help']) assert.equal(await game.getByRole('button', { name, exact: true }).count(), 0, name)
      // The logo: a button with the quick menu (owner, 2026-12-04), from the keyboard too.
      const mark = game.getByRole('button', { name: 'Kryoto menu', exact: true })
      await mark.focus()
      await game.keyboard.press('Enter')
      for (const name of ['Store home', 'Search your games', 'Downloads', 'Add a game', 'Settings', "What's new", 'Exit Kryoto']) await game.getByRole('menuitem', { name: new RegExp(`^${name}`) }).first().waitFor()
      await game.keyboard.press('Escape')
      assert.equal(await game.getByRole('menuitem', { name: /^Store home/ }).count(), 0)
      await game.getByRole('button', { name: 'Account menu' }).click()
      for (const name of ['Support', 'About Kryoto Desktop']) await game.getByRole('menuitem', { name, exact: true }).waitFor()
      await game.getByRole('menuitem', { name: /^Settings/ }).waitFor()
      await game.getByRole('menuitem', { name: 'Big Picture' }).click()
      const couch = game.getByRole('dialog', { name: 'Big Picture', exact: true })
      await couch.waitFor()
      await game.keyboard.press('Shift')
      await couch.getByRole('region', { name: 'All games' }).getByRole('button', { name: /Captain Hardcore/ }).click()
      await couch.getByRole('button', { name: /Play/ }).click()
      const question = game.getByRole('dialog', { name: 'Welcome back', exact: true })
      await question.waitFor()
      const open = name => game.evaluate(n => window.dispatchEvent(new CustomEvent(n, { cancelable: true })), name)
      assert.equal(await open('kryo-pad-back'), true)
      assert.equal(await open('kryo-pad-guide'), false)
      assert.equal(await game.locator('[aria-label="Big Picture"]').count(), 1)
      // Inert layers do not take hits, so what is on top only shows with the app's lifted.
      assert(await question.evaluate(dialog => {
        const root = document.getElementById('root')
        const box = dialog.getBoundingClientRect()
        root.inert = false
        const top = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2)
        root.inert = true
        return dialog.contains(top)
      }))
      await question.getByRole('button', { name: 'Later', exact: true }).click()
      await couch.getByRole('button', { name: /Stop/ }).click()
      await couch.getByRole('button', { name: /Play/ }).waitFor()
    } finally { await game.close() }
  })
  await check('Controller settings: a failed save says so, and a pad asked for opens its setup', async () => {
    const pads = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    pads.on('pageerror', e => failures.push(e.message))
    await pads.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    try {
      await pads.goto(base)
      await pads.getByRole('complementary', { name: 'Your games' }).waitFor()
      await pads.evaluate(async () => {
        const loaded = name => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(name))
        const bridge = await import(loaded('/src/lib/bridge.ts'))
        const preview = await import(loaded('/src/lib/preview.ts'))
        window.padFails = new Set()
        window.padStore = await import(loaded('/src/hooks/usePads.ts'))
        bridge.useWebBackend({
          call: (c, a) => (window.padFails.has(c) ? Promise.reject(`Synthetic ${c} failure`) : preview.previewCall(c, a)),
          on: (e, h) => preview.previewBus.on(e, h),
        })
      })
      const open = async () => {
        await pads.getByRole('button', { name: 'Account menu' }).click()
        await pads.getByRole('menuitem', { name: /Settings/ }).click()
        await pads.getByRole('button', { name: 'Devices', exact: true }).click()
      }
      await pads.evaluate(() => window.padStore.requestPad('03008231110100003414000000000000'))
      await open()
      const setup = pads.getByRole('dialog', { name: 'Set up SteelSeries controller' })
      await setup.waitFor()
      await setup.getByRole('button', { name: 'Close' }).click()
      assert.equal(await pads.getByRole('tab', { name: /SteelSeries/ }).getAttribute('aria-selected'), 'true')
      await pads.evaluate(() => window.padFails.add('pad_config_set'))
      const notify = pads.getByRole('checkbox', { name: 'Show a notification when a controller connects' })
      await notify.click()
      await pads.getByRole('alert').getByText('Synthetic pad_config_set failure').waitFor()
      assert.equal(await notify.isChecked(), false)
    } finally { await pads.close() }
  })
  const saverPage = async () => {
    const saver = await browser.newPage({ viewport: { width: 800, height: 450 } })
    saver.on('pageerror', e => failures.push(e.message))
    await saver.goto(`${base}/test/saver.html`)
    await saver.waitForFunction(() => document.querySelector('#loaded')?.textContent === 'true')
    return saver
  }
  await check("the screensaver holds a still frame with Kryoto's own Reduce motion on", async () => {
    const saver = await saverPage()
    try {
      // Only Kryoto's setting: the system still allows motion.
      assert.equal(await saver.evaluate(() => matchMedia('(prefers-reduced-motion: reduce)').matches), false)
      const frames = await saver.evaluate(async () => {
        document.documentElement.dataset.motion = 'reduced'
        const stop = window.saverFixture.mount('mark')
        await new Promise(r => setTimeout(r, 1500))
        stop()
        return window.saverFixture.frames
      })
      assert.equal(frames, 1)
    } finally { await saver.close() }
  })
  await check("the screensaver's cards hold their words and the download's percent", async () => {
    const saver = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    saver.on('pageerror', e => failures.push(e.message))
    await saver.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await saver.goto(base)
      await saver.getByRole('button', { name: 'Account menu' }).click()
      await saver.getByRole('menuitem', { name: /Settings/ }).click()
      await saver.getByRole('button', { name: /^Display & sound/ }).click()
      await saver.getByRole('button', { name: 'Show it now', exact: true }).click()
      const cards = saver.locator('[aria-hidden] section.k-card')
      await cards.filter({ hasText: /\d+%/ }).waitFor()
      const out = await cards.evaluateAll(all => all.flatMap(card => {
        const edge = card.getBoundingClientRect().right
        return [...card.querySelectorAll('*')].filter(e => e.getBoundingClientRect().right > edge || (e.classList.contains('truncate') && e.scrollWidth > e.clientWidth)).map(e => e.textContent)
      }))
      assert.deepEqual(out, [])
    } finally { await saver.close() }
  })
  await check("Field's start-screen scene moves only with the still frame when Kryoto's Reduce motion is on", async () => {
    const saver = await browser.newPage({ viewport: { width: 800, height: 450 } })
    saver.on('pageerror', e => failures.push(e.message))
    try {
      await saver.clock.install()
      await saver.goto(`${base}/test/saver.html`)
      await saver.clock.runFor(500)
      // Each move mounts the scene anew, at another size.
      const place = () => saver.evaluate(() => { const scene = document.querySelector('#shown .opacity-45 > *'); return scene ? (scene.dataset.turn ??= String(window.turns = (window.turns ?? 0) + 1)) : null })
      await saver.evaluate(() => {
        document.documentElement.dataset.motion = 'reduced'
        window.stopSaver = window.saverFixture.show('field')
      })
      await saver.clock.runFor(1_000)
      const first = await place()
      assert.ok(first, 'the start-screen scene is underneath')
      // Past the 90 seconds it moves after with motion allowed.
      await saver.clock.runFor(100_000)
      assert.equal(await place(), first)
      // And on once the still frame's few minutes are up.
      await saver.clock.runFor(90_000)
      assert.notEqual(await place(), first)
      await saver.evaluate(() => window.stopSaver())
    } finally { await saver.close() }
  })
  await check('the screensaver redraws for a new palette, not for every write to the page class', async () => {
    const saver = await saverPage()
    try {
      const drawn = await saver.evaluate(async () => {
        // Sprites are drawn into a sheet that is never on the page: count those draws.
        let sprites = 0
        const ctx = CanvasRenderingContext2D.prototype
        for (const name of ['fill', 'fillText']) {
          const draw = ctx[name]
          ctx[name] = function (...args) {
            if (!this.canvas.isConnected) sprites++
            return draw.apply(this, args)
          }
        }
        const wait = ms => new Promise(r => setTimeout(r, ms))
        const during = async (fn) => {
          sprites = 0
          const churn = fn && setInterval(fn, 16)
          await wait(1000)
          clearInterval(churn)
          return sprites
        }
        const stop = window.saverFixture.mount('mark')
        await wait(800)
        const still = await during()
        // What pad-nav does on every mouse move.
        const moves = await during(() => document.documentElement.classList.remove('kryo-pad'))
        document.documentElement.style.setProperty('--primary', 'rgb(200, 40, 40)')
        const palette = await during()
        stop()
        return { still, moves, palette, frames: window.saverFixture.frames }
      })
      assert(drawn.frames > 20, `${drawn.frames} frames`)
      assert(drawn.moves <= drawn.still + 10, `sprites drawn again on mouse moves: ${JSON.stringify(drawn)}`)
      assert(drawn.palette > 0, `a new palette redraws: ${JSON.stringify(drawn)}`)
    } finally { await saver.close() }
  })
  await check("a new window size starts the screensaver over without the last one's start-screen scene", async () => {
    const saver = await saverPage()
    try {
      // As Shuffle on Field, starting over on a screensaver that wants nothing underneath.
      await saver.evaluate(() => {
        let starts = 0
        const spec = { id: 'test', name: 'Test', make: scene => { if (starts++ === 0) scene.underlay('splash'); return { frame: () => {} } } }
        window.stopSaver = window.saverFixture.mount(spec)
      })
      assert.deepEqual(await saver.evaluate(() => window.saverFixture.underlays), ['splash'])
      await saver.setViewportSize({ width: 640, height: 360 })
      await saver.waitForFunction(() => window.saverFixture.underlays.length > 1)
      assert.equal(await saver.evaluate(() => window.saverFixture.underlays.at(-1)), null)
      await saver.evaluate(() => window.stopSaver())
    } finally { await saver.close() }
  })
  await check('a Settings switch does not undo where saves are kept, chosen on the same page', async () => {
    const cloud = await browser.newPage({ viewport: { width: 1280, height: 900 } })
    cloud.on('pageerror', e => failures.push(e.message))
    await cloud.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    try {
      await cloud.goto(base)
      await cloud.getByRole('complementary', { name: 'Your games' }).waitFor()
      const saveOver = (fields, read) => cloud.evaluate(async ([fields, read]) => {
        const loaded = n => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(n))
        const { settingsApi } = await import(loaded('/src/lib/settings.ts'))
        const latest = await settingsApi.get()
        // A notice marked seen joins the ones already seen (What's new among them, which would open again).
        await settingsApi.save({ ...latest, ...fields, ...(fields.seenNotices ? { seenNotices: [...latest.seenNotices, ...fields.seenNotices] } : {}) })
        return latest[read]
      }, [fields, read])
      // Saves kept with the account, as the app's own settings always say.
      await saveOver({ savesMode: '', savesLocalDir: '' }, 'savesMode')
      await cloud.getByRole('button', { name: 'Account menu' }).click()
      await cloud.getByRole('menuitem', { name: /Settings/ }).click()
      await cloud.getByRole('button', { name: 'Cloud', exact: true }).click()
      const onExit = cloud.getByRole('checkbox', { name: "Back up a game's saves when it closes" })
      await onExit.waitFor()
      // As "Where your saves are kept" and a notice marked seen save: on top of what is saved, past the page.
      const was = await saveOver({ savesMode: 'local', savesLocalDir: 'D:/Saves', seenNotices: ['check-seen'] }, 'cloudSavesOnExit')
      await onExit.click()
      const saved = () => cloud.evaluate(async () => (await (await import('/src/lib/bridge.ts')).call('settings_get')))
      let now = await saved()
      for (let i = 0; i < 20 && now.cloudSavesOnExit === was; i++) {
        await cloud.waitForTimeout(100)
        now = await saved()
      }
      assert.equal(now.cloudSavesOnExit, !was)
      assert.deepEqual([now.savesMode, now.savesLocalDir], ['local', 'D:/Saves'])
      assert.ok(now.seenNotices.includes('check-seen'), `seen: ${JSON.stringify(now.seenNotices)}`)
    } finally { await cloud.close() }
  })
  await check('the download order in Settings ranks every host, and a build downloads from the first one it has', async () => {
    const order = await browser.newPage({ viewport: { width: 1280, height: 900 } })
    order.on('pageerror', e => failures.push(e.message))
    await order.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    await order.route('**/api/games/celeste/downloads', route => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ releases: [
      { id: 2, version: '1.4', primary: true, links: [{ url: '/api/download/v/2' }, { url: 'https://pixeldrain.com/u/abc' }, { url: 'https://gofile.io/d/xyz' }] },
    ] }) }))
    try {
      await order.goto(base)
      const rail = order.getByRole('complementary', { name: 'Your games' })
      await rail.waitFor()
      // Every mirror download asked for, by its page.
      await order.evaluate(async () => {
        const loaded = name => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(`/src/lib/${name}.ts`))
        const bridge = await import(loaded('bridge'))
        const preview = await import(loaded('preview'))
        window.mirrorsAsked = []
        bridge.useWebBackend({
          call: (c, a) => { if (c === 'download_mirror') window.mirrorsAsked.push(a.url); return preview.previewCall(c, a) },
          on: (e, h) => preview.previewBus.on(e, h),
        })
      })
      await order.getByRole('button', { name: 'Account menu' }).click()
      await order.getByRole('menuitem', { name: /Settings/ }).click()
      // The Settings section, not the top bar's Downloads; tagged New while How
      // Kryoto connects is unseen (NEW_IN_SETTINGS in ui/FeatureNotice.tsx).
      await order.getByRole('navigation', { name: 'Settings', exact: true }).getByRole('button', { name: /^Downloads( New)?$/ }).click()
      const list = order.getByRole('list', { name: 'Download order' })
      const names = () => list.getByRole('listitem').allInnerTexts().then(t => t.map(x => x.replace(/^\d+\s*/, '').trim()))
      // Untouched: kryo.to's order, our copy first, every host the app fetches from after it.
      await list.getByRole('listitem').filter({ hasText: 'Gofile' }).waitFor()
      assert.deepEqual((await names()).slice(0, 4), ["Kryoto's own copy", 'filez.stream', 'Pixeldrain', 'Gofile'])
      assert.equal(await list.getByRole('button', { name: "Move Kryoto's own copy up" }).isDisabled(), true)
      // Nothing is handed on in kryo.to's order, and the hint does not say it is.
      const handsOn = order.getByText(/the next one below it that the build has takes over/)
      assert.equal(await handsOn.count(), 0)
      for (let i = 0; i < 3; i++) await list.getByRole('button', { name: 'Move Gofile up', exact: true }).click()
      await order.waitForFunction(() => document.querySelector('[aria-label="Download order"] li')?.textContent?.includes('Gofile'))
      assert.deepEqual((await names()).slice(0, 4), ['Gofile', "Kryoto's own copy", 'filez.stream', 'Pixeldrain'])
      const saved = () => order.evaluate(async () => (await (await import('/src/lib/bridge.ts')).call('settings_get')).downloadOrder)
      for (let i = 0; i < 20 && (await saved())?.[0] !== 'Gofile'; i++) await order.waitForTimeout(100)
      assert.deepEqual((await saved()).slice(0, 2), ['Gofile', 'kryoto'])
      await order.getByRole('button', { name: "Use kryo.to's order", exact: true }).waitFor()
      await handsOn.waitFor()
      // Celeste's build has our copy, Pixeldrain and Gofile: its download starts from Gofile.
      await order.getByRole('button', { name: 'Library', exact: true }).click()
      await rail.getByRole('button', { name: gameRow('Celeste') }).click()
      const region = order.getByRole('region', { name: 'Celeste', exact: true })
      await region.locator('button[aria-label="Manage"]').click()
      await order.getByRole('menuitem', { name: 'Properties', exact: true }).click()
      await order.getByRole('button', { name: 'Builds', exact: true }).click()
      const build = order.getByRole('dialog').getByRole('listitem').filter({ hasText: 'Current' })
      await build.getByText('from Gofile').waitFor()
      await build.getByRole('button', { name: 'Download from', exact: true }).click()
      const menu = await order.getByRole('menu').getByRole('menuitem').allInnerTexts()
      assert.deepEqual(menu.map(t => t.split('\n')[0].trim()), ['Gofile', 'kryo.to', 'Pixeldrain'])
      await order.keyboard.press('Escape')
      await build.getByRole('button', { name: /from Gofile/ }).click()
      await order.waitForFunction(() => window.mirrorsAsked.length > 0)
      assert.deepEqual(await order.evaluate(() => window.mirrorsAsked), ['https://gofile.io/d/xyz'])
    } finally { await order.close() }
  })
  await check('the Troubleshooting log stays where it was scrolled, and Refresh goes to the newest lines', async () => {
    const logs = await browser.newPage({ viewport: { width: 1280, height: 900 } })
    logs.on('pageerror', e => failures.push(e.message))
    await logs.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    try {
      await logs.goto(base)
      await logs.getByRole('complementary', { name: 'Your games' }).waitFor()
      // A log longer than the 400 lines the box shows, so each new line drops one off the top.
      await logs.evaluate(async () => {
        const loaded = name => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(name))
        const bridge = await import(loaded('/src/lib/bridge.ts'))
        const preview = await import(loaded('/src/lib/preview.ts'))
        window.logLines = Array.from({ length: 500 }, (_, i) => `2026-09-25 14:03:07Z INFO  preview: line ${i}`)
        window.addLog = n => { for (let i = 0; i < n; i++) window.logLines.push(`2026-09-25 14:03:08Z INFO  preview: line ${window.logLines.length}`) }
        bridge.useWebBackend({
          call: (c, a) => (c === 'logs_tail' ? Promise.resolve(window.logLines.slice(-a.lines).join('\n')) : preview.previewCall(c, a)),
          on: (e, h) => preview.previewBus.on(e, h),
        })
      })
      await logs.getByRole('button', { name: 'Account menu' }).click()
      await logs.getByRole('menuitem', { name: /Settings/ }).click()
      await logs.getByRole('button', { name: 'Troubleshooting', exact: true }).click()
      const box = logs.locator('pre', { hasText: 'preview: line 499' })
      await box.waitFor()
      const pre = await box.elementHandle()
      const atBottom = () => logs.waitForFunction(el => el.scrollHeight - el.scrollTop - el.clientHeight < 2, pre)
      const shows = line => logs.waitForFunction(([el, line]) => el.textContent.includes(line), [pre, line])
      // The first line in view, read from the rows themselves.
      const top = () => box.evaluate(el => [...el.children].find(r => r.getBoundingClientRect().bottom > el.getBoundingClientRect().top + 1).textContent)
      await atBottom()
      // Read from the middle while new lines come in: the same line stays at the top.
      await box.evaluate(el => { el.style.height = '120px'; el.scrollTop = el.children[50].offsetTop - el.firstElementChild.offsetTop })
      const reading = await top()
      assert.match(reading, /line 1[45]\d$/)
      await logs.evaluate(() => window.addLog(5))
      await shows('line 504')
      await logs.waitForTimeout(100)
      assert.equal(await top(), reading)
      // A selection dragged into the box from outside it holds the box as it is.
      await box.evaluate(el => document.getSelection().setBaseAndExtent(el.parentElement, 0, el.children[60].firstChild, 5))
      await logs.evaluate(() => window.addLog(1))
      await logs.waitForTimeout(3500)
      assert.ok(!(await box.textContent()).includes('line 505'))
      await logs.evaluate(() => document.getSelection().removeAllRanges())
      await shows('line 505')
      // At the bottom, the box follows new lines.
      await box.evaluate(el => { el.scrollTop = el.scrollHeight })
      await logs.evaluate(() => window.addLog(3))
      await shows('line 508')
      await atBottom()
      // Refresh goes to the newest lines from anywhere.
      await box.evaluate(el => { el.scrollTop = 0 })
      await logs.getByRole('button', { name: 'Refresh', exact: true }).click()
      await atBottom()
    } finally { await logs.close() }
  })
  await check('uninstalling several games deletes first, and one that keeps its files never shares a folder', async () => {
    const storage = await browser.newPage({ viewport: { width: 1280, height: 900 } })
    storage.on('pageerror', e => failures.push(e.message))
    await storage.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    try {
      await storage.goto(base)
      await storage.getByRole('complementary', { name: 'Your games' }).waitFor()
      await storage.evaluate(async () => {
        const loaded = name => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(name))
        const bridge = await import(loaded('/src/lib/bridge.ts'))
        const preview = await import(loaded('/src/lib/preview.ts'))
        window.removes = []
        bridge.useWebBackend({
          call: (c, a) => {
            // Added by hand: it only leaves the Library, its files stay.
            if (c === 'library_uninstall_plan' && a.id === 'stardew-valley') {
              return Promise.resolve({ kind: 'listOnly', reason: 'You added this game yourself, so its files stay where they are.', folder: null, whole: false, files: 0, bytes: 0, keptFiles: 0, keptBytes: 0, bin: false, binNote: null })
            }
            if (c === 'library_remove') {
              // Too large for the Recycle Bin, as Windows finds out only while moving it.
              if (a.id === 'celeste' && !a.permanent) return Promise.reject('Could not move it to the Recycle Bin: it is too large.')
              window.removes.push([a.id, a.deleteFiles, a.together])
            }
            return preview.previewCall(c, a)
          },
          on: (e, h) => preview.previewBus.on(e, h),
        })
      })
      await storage.getByRole('button', { name: 'Account menu' }).click()
      await storage.getByRole('menuitem', { name: /Settings/ }).click()
      await storage.getByRole('button', { name: 'Storage', exact: true }).click()
      await storage.getByRole('checkbox', { name: /^Select stardew/i }).click()
      await storage.getByRole('checkbox', { name: /^Select celeste/i }).click()
      await storage.getByRole('button', { name: 'Uninstall', exact: true }).click()
      const dialog = storage.getByRole('dialog')
      await dialog.getByText('only leaves the Library').waitFor()
      await dialog.getByRole('button', { name: 'Uninstall', exact: true }).click()
      // It says which game, and the button is the one the words name.
      await dialog.getByText('Celeste: Could not move it to the Recycle Bin', { exact: false }).waitFor()
      await dialog.getByRole('button', { name: 'Delete for good', exact: true }).click()
      await storage.waitForFunction(() => window.removes.length === 2)
      assert.deepEqual(await storage.evaluate(() => window.removes), [['celeste', true, ['celeste']], ['stardew-valley', false, ['celeste']]])
    } finally { await storage.close() }
  })
  await check('achievement repair offers gbe_fork and every RUNE profile with Undo between attempts', async () => {
    const achievements = await browser.newPage({ viewport: { width: 1100, height: 860 } })
    // This journey starts after startup setup; Windows otherwise waits at the
    // preview's missing-runtime prompt before the library can open.
    await achievements.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    achievements.on('pageerror', e => failures.push(e.message))
    try {
      await achievements.goto(base)
      await achievements.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Hades') }).click()
      const notice = achievements.getByText('Achievement tracking is unavailable', { exact: true })
      await notice.waitFor()
      await achievements.getByRole('button', { name: 'Try another emulator', exact: true }).click()
      const dialog = achievements.getByRole('dialog', { name: 'Switch emulator for achievements', exact: true })
      const dropdown = dialog.getByRole('button', { name: 'Achievement emulator', exact: true })
      const labels = ['gbe_fork', 'RUNE', 'RUNE (Steakclient)', 'RUNE (Steamclient)']
      await dropdown.getByText('gbe_fork', { exact: true }).waitFor()
      await dropdown.focus(); await achievements.keyboard.press('ArrowDown')
      await achievements.getByRole('listbox', { name: 'Achievement emulator', exact: true }).waitFor()
      await achievements.getByRole('option', { name: 'RUNE (Steamclient)', exact: true }).waitFor()
      assert.deepEqual(await achievements.getByRole('option').allTextContents(), labels)
      await achievements.keyboard.press('Home'); await achievements.keyboard.press('ArrowDown'); await achievements.keyboard.press('Enter')
      await dropdown.getByText('RUNE', { exact: true }).waitFor()
      assert.equal(await dropdown.innerText(), 'RUNE')
      for (const label of ['RUNE', 'gbe_fork', 'RUNE (Steakclient)', 'RUNE (Steamclient)']) {
        await dropdown.click()
        await achievements.getByRole('option', { name: label, exact: true }).click()
        const apply = dialog.getByRole('button', { name: `Switch to ${label}`, exact: true })
        await apply.click()
        const undo = dialog.getByRole('button', { name: 'Undo repair', exact: true })
        await undo.waitFor()
        await achievements.getByText('1 of 2', { exact: true }).waitFor()
        await achievements.getByRole('region', { name: 'Hades', exact: true }).getByText(`Steam + ${label}`, { exact: true }).waitFor()
        assert.equal(await notice.count(), 0)
        assert.equal(await dropdown.isDisabled(), true)
        assert.equal(await apply.isDisabled(), true)
        await undo.click()
        await notice.waitFor()
      }
      await achievements.keyboard.press('Escape')
      await dialog.waitFor({ state: 'hidden' })
      assert.equal(await dialog.count(), 0)
    } finally { await achievements.close() }
  })
  await check('a DRM-free game turns achievements on with one button, and one with no Steam API shows no card', async () => {
    const page = await browser.newPage({ viewport: { width: 1100, height: 860 } })
    await page.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    page.on('pageerror', e => failures.push(e.message))
    try {
      await page.goto(base)
      const sidebar = page.getByRole('complementary', { name: 'Your games' })
      await sidebar.getByRole('button', { name: gameRow('Hollow Knight') }).click()
      await page.getByRole('region', { name: 'Hollow Knight', exact: true }).waitFor()
      await page.waitForTimeout(300)
      assert.equal(await page.getByText('This copy does not record achievements', { exact: true }).count(), 0)
      assert.equal(await page.getByText('Achievement tracking is unavailable', { exact: true }).count(), 0)
      await sidebar.getByRole('button', { name: gameRow('Captain Hardcore') }).click()
      const region = page.getByRole('region', { name: 'Captain Hardcore', exact: true })
      await region.getByText('This copy does not record achievements', { exact: true }).waitFor()
      await region.getByText('2 on Steam', { exact: true }).waitFor()
      assert.equal(await region.getByRole('button', { name: 'Try another emulator', exact: true }).count(), 0)
      await region.getByRole('button', { name: 'Turn on achievements', exact: true }).click()
      await region.getByText('1 of 2', { exact: true }).waitFor()
      await region.getByText('Steam + gbe_fork', { exact: true }).waitFor()
      assert.equal(await region.getByText('This copy does not record achievements', { exact: true }).count(), 0)
    } finally { await page.close() }
  })
  await check("a copy from the player's own file is offered kryo.to's in its menu, under the same number", async () => {
    const own = await browser.newPage({ viewport: { width: 1280, height: 1000 } })
    own.on('pageerror', e => failures.push(e.message))
    await own.addInitScript(() => { localStorage.setItem('kryo:runtimes-ask', 'never') })
    await own.route('**/api/games/stardew-valley', route => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ game: { title: 'Stardew Valley', version: '1.6' } }) }))
    try {
      await own.goto(base)
      await own.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Stardew Valley') }).click()
      const region = own.getByRole('region', { name: 'Stardew Valley', exact: true })
      await region.getByText("from your own file, not verified against Kryoto's copy").waitFor()
      // Not behind: Play stays Play, and Kryoto's copy is in the menu.
      await region.getByRole('button', { name: 'Play', exact: true }).waitFor()
      await region.getByRole('button', { name: 'Ways to play', exact: true }).click()
      await own.getByRole('menuitem', { name: "Get Kryoto's copy", exact: true }).waitFor()
    } finally { await own.close() }
  })
  await check("a game's row in the list shows its square icon, its cover when the icon does not load, and Properties has an Icon slot", async () => {
    const page = await browser.newPage({ viewport: { width: 1100, height: 860 } })
    await page.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    page.on('pageerror', e => failures.push(e.message))
    const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=', 'base64')
    let iconMissing = false
    await page.route('**/api/steam/image.jpg?**', route => {
      const url = new URL(route.request().url()).searchParams.get('url') ?? ''
      if (iconMissing && url.includes('/community_assets/')) return route.fulfill({ status: 404, body: '' })
      return route.fulfill({ status: 200, contentType: 'image/png', body: png })
    })
    const sidebar = page.getByRole('complementary', { name: 'Your games' })
    const thumb = (name) => sidebar.getByRole('button', { name: gameRow(name) }).locator('img').first()
    const shown = async (name) => decodeURIComponent((await thumb(name).getAttribute('src')) ?? '')
    try {
      await page.goto(base)
      await thumb('Hollow Knight').waitFor()
      assert.match(await shown('Hollow Knight'), /community_assets\/images\/apps\/367520\/f6ab055c\w+\.jpg/)
      // A game from before icons draws its cover, as the list always did.
      assert.match(await shown('Celeste'), /\/504230\/library_600x900\.jpg/)
      await sidebar.getByRole('button', { name: gameRow('Hollow Knight') }).click({ button: 'right' })
      await page.getByRole('menu').getByText('Properties', { exact: true }).click()
      const dialog = page.getByRole('dialog', { name: 'Hollow Knight', exact: true })
      await dialog.getByText('Artwork', { exact: true }).first().click()
      await dialog.getByText('Icon', { exact: true }).waitFor()
      const choose = dialog.getByRole('button', { name: 'Choose icon picture', exact: true })
      assert.equal(await choose.isDisabled(), true, 'local pictures only in the desktop app')
      const art = choose.locator('xpath=..').locator('img').first()
      await art.waitFor()
      const box = await art.boundingBox()
      assert.ok(box && Math.abs(box.width - box.height) <= 1, `the icon box is square: ${JSON.stringify(box)}`)
      await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
      iconMissing = true
      await page.reload()
      await page.waitForFunction(() => {
        const row = [...document.querySelectorAll('aside button')].find((b) => b.textContent?.trim() === 'Hollow Knight')
        return decodeURIComponent(row?.querySelector('img')?.getAttribute('src') ?? '').includes('/367520/library_600x900.jpg')
      })
    } finally { await page.close() }
  })
  await check('a game shows its Linux compatibility and setup through the shared renderer, and an untested game shows none', async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 1000 }, userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36' })
    const linux = await context.newPage()
    linux.on('pageerror', e => failures.push(e.message))
    const stranger = []
    linux.on('request', r => { if (r.url().includes('evil.example')) stranger.push(r.url()) })
    const empty = { status: 'untested', reports: 0, older: 0, detail: null }
    const report = (id, extra) => ({ id, platform: 'linux', outcome: 'setup', version: 'b1', current: true, env: { layer: 'proton_ge', layerVersion: '9-20', osVersion: 'Arch Linux' }, instructions: null, tester: { name: 'Tess', username: 'tess_t' }, testedAt: '2026-10-10T00:00:00Z', ...extra })
    await linux.route('**/api/games/*/compatibility', route => {
      if (route.request().url().includes('/hades/')) return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ summary: { headline: 'Works on Linux.', platforms: { windows: empty, linux: { ...empty, status: 'works', reports: 1 }, steamdeck: empty, macos: empty }, unspecified: empty }, reports: [report('3', { outcome: 'works', instructions: 'Nothing to change.' })] }) })
      if (!route.request().url().includes('/hollow-knight/')) return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ summary: { headline: 'Nobody has tested it yet.', platforms: { windows: empty, linux: empty, steamdeck: empty, macos: empty }, unspecified: empty }, reports: [] }) })
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({
        summary: { headline: 'Works on Windows and Linux.', platforms: { windows: { ...empty, status: 'works', reports: 1 }, linux: { ...empty, status: 'setup', reports: 2 }, steamdeck: empty, macos: empty }, unspecified: empty },
        reports: [
          report('2', { instructions: 'Set **PROTON_USE_WINED3D=1**\n![shot](https://evil.example/x.png) <img src="https://evil.example/y.png">', tester: { name: 'Anonymous tester', username: null } }),
          report('1', { current: false, instructions: 'older steps' }),
        ],
      }) })
    })
    try {
      await linux.goto(base)
      const sidebar = linux.getByRole('complementary', { name: 'Your games' })
      await sidebar.getByRole('button', { name: gameRow('Hollow Knight') }).click()
      const region = linux.getByRole('region', { name: 'Hollow Knight', exact: true })
      await region.getByText('On Linux', { exact: true }).waitFor()
      await region.getByText('Working, setup needed', { exact: true }).waitFor()
      await region.getByText('Works on Windows and Linux.', { exact: true }).waitFor()
      assert.equal(await region.getByRole('link', { name: '2 reports', exact: true }).getAttribute('href'), 'https://kryo.to/game/hollow-knight#compatibility-linux')
      await region.locator('strong', { hasText: 'PROTON_USE_WINED3D=1' }).waitFor()
      assert.equal(await region.getByText(/\*\*PROTON/).count(), 0)
      assert.equal(await region.locator('img[src*="evil.example"]').count(), 0)
      assert.equal(await region.getByRole('link', { name: 'Anonymous tester' }).count(), 0)
      await region.getByText(/GE-Proton 9-20, Arch Linux, build b1/).waitFor()
      assert.deepEqual(stranger, [])
      await sidebar.getByRole('button', { name: gameRow('Hades') }).click()
      const hades = linux.getByRole('region', { name: 'Hades', exact: true })
      await hades.getByText('Setup that worked').click()
      assert.equal(await hades.getByRole('link', { name: 'Tess', exact: true }).getAttribute('href'), 'https://kryo.to/user/tess_t')
      await sidebar.getByRole('button', { name: gameRow('Celeste') }).click()
      await linux.getByRole('region', { name: 'Celeste', exact: true }).getByText('Launch command').waitFor()
      await linux.waitForTimeout(300)
      assert.equal(await linux.getByText('On Linux', { exact: true }).count(), 0)
    } finally { await context.close() }
  })
  await check("a release the auto-fixer is off for still takes what Kryoto put in back out", async () => {
    const page = await browser.newPage({ viewport: { width: 1100, height: 860 } })
    await page.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    page.on('pageerror', e => failures.push(e.message))
    // kryo.to marks the release only after the player switched its emulator.
    let marked = false
    await page.route('**/api/games/celeste', route => route.fulfill({
      status: 200,
      contentType: 'application/json',
      headers: { 'access-control-allow-origin': '*' },
      body: JSON.stringify({ game: { title: 'Celeste', source: 'Steam + gbe_fork' }, ...(marked ? { hypervisor: true } : {}) }),
    }))
    try {
      await page.goto(base)
      await page.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Celeste') }).click()
      const region = page.getByRole('region', { name: 'Celeste', exact: true })
      const dialog = page.getByRole('dialog', { name: 'Celeste', exact: true })
      const open = async () => {
        await region.getByLabel('Manage', { exact: true }).click()
        await page.getByRole('menuitem', { name: 'Properties', exact: true }).click()
        await dialog.getByRole('button', { name: 'Emulator & fixes', exact: true }).click()
      }
      const back = dialog.getByRole('button', { name: "Back to the release's own files", exact: true })
      await open()
      await dialog.getByRole('list', { name: 'Switch to', exact: true }).getByRole('button', { name: 'Switch', exact: true }).first().click()
      await back.waitFor()
      await dialog.getByRole('button', { name: 'Cancel', exact: true }).click()
      await dialog.waitFor({ state: 'hidden' })
      marked = true
      await open()
      await dialog.getByText("Kryoto's repair is off for this release", { exact: false }).waitFor()
      await back.waitFor()
      assert.equal(await dialog.getByRole('list', { name: 'Switch to', exact: true }).count(), 0)
      await back.click()
      await dialog.getByText("The release's own files are back.", { exact: true }).waitFor()
      assert.equal(await back.count(), 0)
    } finally { await page.close() }
  })
  await check("a language pack sets the game's Language once it lands, and one that fails leaves it", async () => {
    // The preview backend's own record of the game, as the app would reload it.
    const languageOf = (p, id) => p.evaluate(async (id) => {
      const loaded = name => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(`/src/lib/${name}.ts`))
      const preview = await import(loaded('preview'))
      return (await preview.previewCall('library_list', {})).find(g => g.id === id)?.gameLanguage ?? null
    }, id)
    for (const failing of [true, false]) {
      const page = await browser.newPage({ viewport: { width: 1280, height: 1000 } })
      page.on('pageerror', e => failures.push(e.message))
      await page.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
      try {
        await page.goto(failing ? `${base}?addonchallenge` : base)
        await page.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Hollow Knight') }).click()
        const row = page.getByRole('region', { name: 'Hollow Knight', exact: true }).locator('[data-addon-row="Polish"]')
        await row.getByRole('button', { name: 'Add', exact: true }).click()
        await row.getByRole('button', { name: 'Add', exact: true }).waitFor({ state: 'detached' })
        // Queued is not in: the game still follows Settings.
        assert.equal(await languageOf(page, 'hollow-knight'), null)
        if (failing) {
          await row.getByRole('button', { name: 'Download window', exact: true }).waitFor()
          assert.equal(await languageOf(page, 'hollow-knight'), null)
        } else {
          await row.getByRole('button', { name: 'Remove', exact: true }).waitFor({ timeout: 30_000 })
          assert.equal(await languageOf(page, 'hollow-knight'), 'polish')
        }
      } finally { await page.close() }
    }
  })
  await check('removing a language pack puts back only the Language it set, never one the player picked', async () => {
    const backend = (p, fn, arg) => p.evaluate(async ([fn, arg]) => {
      const loaded = name => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(`/src/lib/${name}.ts`))
      const preview = await import(loaded('preview'))
      const game = (await preview.previewCall('library_list', {})).find(g => g.id === 'hollow-knight')
      if (fn === 'pick') await preview.previewCall('library_save', { game: { ...game, gameLanguage: arg } })
      return game.gameLanguage ?? null
    }, [fn, arg])
    for (const picked of [null, 'polish']) {
      const page = await browser.newPage({ viewport: { width: 1280, height: 1000 } })
      page.on('pageerror', e => failures.push(e.message))
      await page.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
      try {
        await page.goto(base)
        const rail = page.getByRole('complementary', { name: 'Your games' })
        await rail.waitFor()
        if (picked) await backend(page, 'pick', picked)
        await rail.getByRole('button', { name: gameRow('Hollow Knight') }).click()
        const row = page.getByRole('region', { name: 'Hollow Knight', exact: true }).locator('[data-addon-row="Polish"]')
        await row.getByRole('button', { name: 'Add', exact: true }).click()
        await row.getByRole('button', { name: 'Remove', exact: true }).click({ timeout: 30_000 })
        assert.equal(await backend(page, 'read'), 'polish')
        await page.getByRole('dialog', { name: 'Remove the Polish language pack', exact: true }).getByRole('button', { name: 'Remove', exact: true }).click()
        await row.getByRole('button', { name: 'Add', exact: true }).waitFor()
        // Set by the pack: back on Settings. Picked in Properties first: still the player's.
        assert.equal(await backend(page, 'read'), picked)
      } finally { await page.close() }
    }
  })
  await check('Art and Contribute open from the Community menu and light its tab', async () => {
    const shell = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    shell.on('pageerror', e => failures.push(e.message))
    await shell.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await shell.goto(base)
      await shell.getByRole('complementary', { name: 'Your games' }).waitFor()
      const community = shell.getByRole('button', { name: 'Community', exact: true })
      assert.equal(await community.getAttribute('aria-current'), null)
      await community.hover()
      await shell.getByRole('menuitem', { name: 'Contribute', exact: true }).waitFor()
      await shell.getByRole('menuitem', { name: 'Art', exact: true }).click()
      // kryo.to/art is a Community page, not the Store's.
      await shell.waitForFunction(() => [...document.querySelectorAll('button[aria-current="page"]')].some(b => b.textContent === 'Community'))
    } finally { await shell.close() }
  })
  await check('Screenshots open from the Library menu, a game page shows its own, and the viewer steps through them', async () => {
    const shell = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    shell.on('pageerror', e => failures.push(e.message))
    await shell.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await shell.goto(base)
      await shell.getByRole('complementary', { name: 'Your games' }).waitFor()
      await shell.getByRole('button', { name: 'Library', exact: true }).hover()
      await shell.getByRole('menuitem', { name: 'Screenshots', exact: true }).click()
      const page = shell.getByRole('region', { name: 'Screenshots', exact: true })
      await page.getByText('9 in 2 games').waitFor()
      // A game no longer in the Library keeps its folder, listed by name and not a link.
      await page.getByText('An old game', { exact: true }).waitFor()
      // Those on this PC, below the ones on the account.
      await page.locator(`button[aria-label^="Screenshot from"]:not([aria-label="On your account"] *)`).first().click()
      const viewer = shell.getByRole('dialog')
      await viewer.getByText('1 of 8').waitFor()
      await shell.keyboard.press('ArrowRight')
      await viewer.getByText('2 of 8').waitFor()
      await viewer.getByRole('button', { name: 'Delete', exact: true }).click()
      await viewer.getByText('Moved to the').waitFor()
      await viewer.getByRole('button', { name: 'Close', exact: true }).click()
      await page.getByText('8 in 2 games').waitFor()
      // The game's own page: its card with the count, and the key that takes them.
      await page.getByRole('button', { name: 'Captain Hardcore', exact: true }).click()
      // Found by its folder button: the key line ("Press F12 while you play...") is drawn on Windows
      // only (taking one is Windows-only), and CI runs these on Linux.
      const card = shell.locator('section').filter({ has: shell.getByRole('button', { name: 'Open the screenshots folder' }) }).last()
      await card.getByText('7', { exact: true }).waitFor()
      await card.getByRole('button', { name: 'Show all 7' }).waitFor()
      const onWindows = await shell.evaluate(() => /Windows/i.test(navigator.userAgent))
      if (onWindows) await card.getByText('while you play to take one', { exact: false }).waitFor()
      else if (await card.getByText('while you play to take one', { exact: false }).count()) throw new Error('the key to take a screenshot is offered off Windows')
    } finally { await shell.close() }
  })
  await check("a game's Store screenshots open in the viewer, installed or not: the small copy first, then the big one", async () => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    page.on('pageerror', e => failures.push(e.message))
    await page.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    const urls = Array.from({ length: 6 }, (_, i) => `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1/ss_${String(i).repeat(40)}.1920x1080.jpg?t=1`)
    await page.route(/\/api\/games\/(celeste|hades-ii|captain-hardcore)$/, route => route.fulfill({ json: { game: { title: 'Fixture', nsfw: route.request().url().includes('captain') }, art: { screenshots: urls } } }))
    // Both sizes are 16:9, as Steam's are; the big one waits until it is let through.
    const picture = (w, h) => `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><rect width="${w}" height="${h}" fill="#666"/></svg>`
    const asked = []
    let broken = false
    let letThrough
    const held = new Promise(done => { letThrough = done })
    await page.route('**/api/steam/image.jpg?**', async route => {
      const m = /ss_(\d)\d+\.(\d+)x(\d+)/.exec(decodeURIComponent(route.request().url()))
      if (!m) return route.fulfill({ status: 404 })
      asked.push(`${m[2]}/${m[1]}`)
      if (m[2] === '1920' && m[1] !== '0') await held
      if (m[2] === '1920' && broken) return route.fulfill({ status: 503 })
      await route.fulfill({ contentType: 'image/svg+xml', body: picture(m[2], m[3]) })
    })
    const viewer = page.getByRole('dialog').last()
    const strip = page.getByRole('list', { name: 'Screenshots from the Store' })
    // The picture being looked at; its neighbours wait beside it, inert.
    const current = page.locator('[role="dialog"] .snap-center:not([inert])')
    try {
      await page.goto(base)
      await page.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Celeste') }).first().click()
      const second = strip.getByRole('button').nth(1)
      await second.locator('xpath=..').locator('img').waitFor()
      // Drawn small, so only the small ones were asked for (the first big one is the page's banner).
      assert.deepEqual(asked.filter(a => a.startsWith('1920') && a !== '1920/0'), [])
      await second.focus()
      await page.keyboard.press('Enter')
      await viewer.getByText('2 of 6').waitFor()
      const shown = current.getByAltText('Celeste, screenshot 2')
      await shown.waitFor()
      await page.waitForTimeout(400)
      assert.match(decodeURIComponent(await shown.getAttribute('src')), /600x338/)
      const before = await shown.boundingBox()
      letThrough()
      await page.waitForFunction(() => /1920x1080/.test(decodeURIComponent(document.querySelector('[role="dialog"] .snap-center:not([inert]) img')?.src ?? '')))
      assert.deepEqual(await shown.boundingBox(), before, 'the picture moved when the big one came')
      await page.keyboard.press('ArrowRight')
      await viewer.getByText('3 of 6').waitFor()
      for (let i = 0; i < 4; i++) {
        await page.keyboard.press('Tab')
        assert.ok(await page.evaluate(() => !!document.activeElement?.closest('[role="dialog"]')), 'Tab left the viewer')
      }
      await page.keyboard.press('Escape')
      await viewer.waitFor({ state: 'detached' })
      assert.ok(await second.evaluate(e => e === document.activeElement), 'the keyboard did not go back to the thumbnail')
      // One not on this PC has the same.
      await page.getByRole('button', { name: 'Library', exact: true }).click()
      await page.getByRole('checkbox', { name: /Show games not on this PC/ }).click()
      await page.getByRole('button', { name: 'Open Hades II', exact: true }).click()
      await strip.getByRole('button').nth(3).click()
      await viewer.getByText('4 of 6').waitFor()
      await viewer.getByRole('button', { name: 'Close', exact: true }).click()
      await viewer.waitFor({ state: 'detached' })
      // An adult game's stay blurred until asked for, each time they are opened.
      await page.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Captain Hardcore') }).first().click()
      await strip.getByRole('button').nth(1).click()
      await current.getByRole('button', { name: 'Show adult picture' }).click()
      await current.getByRole('button', { name: 'Show adult picture' }).waitFor({ state: 'detached' })
      await page.keyboard.press('Escape')
      await strip.getByRole('button').nth(1).click()
      await current.getByRole('button', { name: 'Show adult picture' }).waitFor()
      await page.keyboard.press('Escape')
      // One that does not come says so, and Try again fetches it.
      broken = true
      await page.reload()
      await page.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Celeste') }).first().click()
      await strip.getByRole('button').nth(1).click()
      await current.getByText('This picture did not load.').waitFor()
      broken = false
      await current.getByRole('button', { name: 'Try again' }).click()
      await current.getByAltText('Celeste, screenshot 2').waitFor()
    } finally { await page.close() }
  })
  await check('a picture and a GIF in chat open in the viewer, and the picture can be saved from it', async () => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    page.on('pageerror', e => failures.push(e.message))
    await page.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    await page.route('**/api/steam/image.jpg?**', route => route.fulfill({ contentType: 'image/svg+xml', body: '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="180"><rect width="320" height="180" fill="#666"/></svg>' }))
    const viewer = page.getByRole('dialog').last()
    try {
      await page.goto(base)
      await page.getByRole('button', { name: /^Friends/ }).last().click()
      await page.getByRole('button', { name: 'Turn on chat' }).click()
      await page.getByRole('button', { name: 'Turn on', exact: true }).click()
      // Until chat is on, a friend's row opens the profile.
      await page.getByRole('button', { name: 'New message' }).waitFor()
      // The GIF is put in the conversation: only a supporter can send one, and this account is not.
      await page.evaluate(async () => {
        const { call } = await import('/src/lib/bridge.ts')
        await call('chat_send_gif', { peer: '2', gif: { id: 'dance', url: 'https://media.giphy.com/media/dance/giphy.gif', width: 320, height: 180, title: 'Dance' } })
      })
      await page.getByRole('button', { name: /^Bobby\b/ }).first().click()
      await page.getByRole('button', { name: 'Send a file' }).click()
      const picture = page.getByRole('button', { name: 'Open tall-screenshot.svg' })
      await picture.click()
      await viewer.getByRole('button', { name: 'Save' }).waitFor()
      await viewer.getByAltText('tall-screenshot.svg').waitFor()
      await page.keyboard.press('Escape')
      await viewer.waitFor({ state: 'detached' })
      assert.ok(await picture.evaluate(e => e === document.activeElement))
      await page.getByRole('button', { name: 'Open Dance' }).click()
      await viewer.getByAltText('Dance').waitFor()
      await viewer.getByRole('button', { name: 'Close', exact: true }).click()
      await viewer.waitFor({ state: 'detached' })
    } finally { await page.close() }
  })
  await check('the picture on a Preview report, and those sent with a community update, open in the viewer', async () => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    page.on('pageerror', e => failures.push(e.message))
    await page.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await page.goto(`${base}/test/ui.html`)
      await page.locator('#report-shot').click()
      const report = page.getByRole('dialog', { name: 'Report a bug', exact: true })
      await report.getByRole('button', { name: 'Kryoto Desktop when you pressed Report' }).click()
      const picture = page.getByRole('dialog', { name: 'Kryoto Desktop when you pressed Report' })
      await picture.getByAltText('Kryoto Desktop when you pressed Report').waitFor()
      // Escape leaves the picture, not the report under it.
      await page.keyboard.press('Escape')
      await picture.waitFor({ state: 'detached' })
      await report.waitFor()
      await page.goto(base)
      await page.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Captain Hardcore') }).first().click()
      await page.getByRole('list', { name: 'Screenshots sent with the offer' }).getByRole('button').nth(1).click()
      await page.getByRole('dialog').getByText('2 of 2').waitFor()
    } finally { await page.close() }
  })
  await check('a game page shows Playing now, Looking to play and Played, and Find players asks before posting (#133)', async () => {
    const shell = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    shell.on('pageerror', e => failures.push(e.message))
    await shell.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await shell.goto(base)
      await shell.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Captain Hardcore') }).first().click()
      const card = shell.locator('div').filter({ has: shell.getByText('Looking to play', { exact: true }) }).filter({ hasText: 'Playing now' }).last()
      await card.getByText('Playing now · 1').waitFor()
      // Names and pictures go through ProfileLink (a link to the profile in the
      // app; fixture names stay plain text here); the buttons sit beside it.
      await card.getByText('Bo', { exact: true }).waitFor()
      await card.getByRole('button', { name: 'Message Bo' }).waitFor()
      // A post's note is drawn by the rich-text renderer.
      await card.locator('strong', { hasText: 'two more' }).waitFor()
      await card.getByText('Fluxer: sol_').waitFor()
      await card.getByRole('button', { name: 'Show more' }).click()
      await card.getByText('Kit', { exact: true }).waitFor()
      // Find players says what it posts, and where, before anything goes up.
      await card.getByRole('button', { name: 'Find players' }).click()
      await card.getByText('This posts your name and this game on kryo.to and in our Fluxer.', { exact: false }).waitFor()
      await card.getByRole('textbox', { name: 'Note', exact: true }).fill('Two more for a run')
      await card.getByRole('button', { name: 'Post it' }).click()
      await card.getByText('Your post is up for two hours.').waitFor()
      await card.getByRole('button', { name: 'Take it down' }).click()
      await card.getByText('Taken down.').waitFor()
      // Someone else's post can be reported; it becomes a ticket.
      await card.getByRole('button', { name: 'Report this post' }).click()
      await shell.getByRole('dialog').getByRole('button', { name: 'Send report' }).click()
      await card.getByText('Report sent. Staff will look at it.').waitFor()
    } finally { await shell.close() }
  })
  await check('Bridge lists Epic Games and GOG beside the other launchers', async () => {
    const shell = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    shell.on('pageerror', e => failures.push(e.message))
    await shell.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await shell.goto(base)
      await shell.getByRole('complementary', { name: 'Your games' }).waitFor()
      await shell.getByRole('button', { name: 'Library', exact: true }).hover()
      await shell.getByRole('menuitem', { name: 'Bridge', exact: true }).click()
      for (const name of ['Epic Games', 'GOG', 'Steam', 'Hydra']) await shell.getByText(name, { exact: true }).first().waitFor()
      // Open, Epic can still be read: its Bring in is not held back.
      const epic = shell.locator('li', { hasText: 'Epic Games' })
      assert.equal(await epic.getByRole('button', { name: 'Bring in' }).isDisabled(), false)
    } finally { await shell.close() }
  })
  await check("a Preview round's What to test shows staff's words, and an /app/ link closes the welcome and goes to that setting", async () => {
    const ui = await browser.newPage()
    ui.on('pageerror', e => failures.push(e.message))
    try {
      await ui.goto(`${base}/test/ui.html`)
      await ui.locator('#preview').click()
      const dialog = ui.getByRole('dialog', { name: "You're in the Kryoto Preview", exact: true })
      await dialog.getByText('a search bar in the top row.').waitFor()
      assert.equal(await dialog.locator('strong', { hasText: 'New:' }).count(), 1)
      await dialog.getByRole('link', { name: 'Text size', exact: true }).click()
      await dialog.waitFor({ state: 'detached' })
      assert.deepEqual(await ui.evaluate(() => window.appLink), { action: 'settings', slug: 'display/text-size' })
    } finally {
      await ui.close()
    }
  })
  await check('a Preview report keeps its text when closed, for that account only, and starts empty once sent', async () => {
    const ui = await browser.newPage()
    ui.on('pageerror', e => failures.push(e.message))
    try {
      await ui.goto(`${base}/test/ui.html`)
      await ui.locator('#report').click()
      const dialog = ui.getByRole('dialog', { name: 'Report a bug', exact: true })
      await dialog.getByRole('textbox', { name: 'What happened', exact: true }).fill('The Store went white')
      await dialog.getByRole('textbox', { name: 'Steps to see it', exact: true }).fill('Open Downloads')
      // Closed at once, before the pause that saves it.
      await dialog.getByRole('button', { name: 'Close', exact: true }).click()
      await dialog.waitFor({ state: 'detached' })
      // Another account signed in on this PC starts empty: the report would go out under its name.
      await ui.locator('#report-other').click()
      assert.equal(await dialog.getByRole('textbox', { name: 'What happened', exact: true }).inputValue(), '')
      await dialog.getByRole('button', { name: 'Close', exact: true }).click()
      await dialog.waitFor({ state: 'detached' })
      await ui.locator('#report').click()
      assert.equal(await dialog.getByRole('textbox', { name: 'What happened', exact: true }).inputValue(), 'The Store went white')
      assert.equal(await dialog.getByRole('textbox', { name: 'Steps to see it', exact: true }).inputValue(), 'Open Downloads')
      await dialog.getByRole('button', { name: 'Send the report' }).click()
      await dialog.getByText('Sent. Thank you.').waitFor()
      await dialog.getByRole('button', { name: 'Close', exact: true }).click()
      await dialog.waitFor({ state: 'detached' })
      await ui.locator('#report').click()
      assert.equal(await dialog.getByRole('textbox', { name: 'What happened', exact: true }).inputValue(), '')
    } finally { await ui.close() }
  })
  await check("a game kryo.to will not put in a collection says why, in kryo.to's words", async () => {
    const shelf = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    shelf.on('pageerror', e => failures.push(e.message))
    await shelf.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await shelf.goto(base)
      const rail = shelf.getByRole('complementary', { name: 'Your games' })
      const collect = async (title, list) => {
        await rail.getByRole('button', { name: title, exact: true }).click({ button: 'right' })
        await shelf.getByRole('menuitem', { name: 'Add to collection' }).click()
        await shelf.getByRole('menuitem', { name: list }).click()
      }
      // The preview's kryo.to refuses Hollow Knight, as it once did a game (plan 01).
      await collect('Hollow Knight', 'Cozy nights')
      await shelf.locator('.kryo-toast').filter({ hasText: 'A game slug is required.' }).waitFor()
      // Another game goes in, and the menu shows it there.
      await collect('Hades', 'Finished in a weekend')
      await rail.getByRole('button', { name: gameRow('Hades') }).click({ button: 'right' })
      await shelf.getByRole('menuitem', { name: /^Add to collection\s*1$/ }).waitFor()
    } finally { await shelf.close() }
  })
  await check('your own collections move up and down, and a refused move puts the old order back', async () => {
    const shelf = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    shelf.on('pageerror', e => failures.push(e.message))
    await shelf.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await shelf.goto(base)
      const rail = shelf.getByRole('complementary', { name: 'Your games' })
      const row = (name) => rail.getByRole('button', { name: new RegExp(`^${name}`) })
      const above = async (a, b) => {
        const [one, two] = [await row(a).boundingBox(), await row(b).boundingBox()]
        return one.y < two.y
      }
      const menu = async (name) => {
        await row(name).click({ button: 'right' })
        return { up: shelf.getByRole('menuitem', { name: 'Move up' }), down: shelf.getByRole('menuitem', { name: 'Move down' }) }
      }
      await row('Cozy nights').scrollIntoViewIfNeeded()
      assert.equal(await above('Cozy nights', 'Finished in a weekend'), true)
      const first = await menu('Cozy nights')
      assert.equal(await first.up.isDisabled(), true)
      await first.down.click()
      assert.equal(await above('Finished in a weekend', 'Cozy nights'), true)
      const last = await menu('Cozy nights')
      assert.equal(await last.down.isDisabled(), true)
      await last.up.click()
      assert.equal(await above('Cozy nights', 'Finished in a weekend'), true)
      // Someone else's list has no place of its own here.
      const theirs = await menu('Best of the decade')
      assert.equal(await theirs.up.count() + await theirs.down.count(), 0)
      await shelf.keyboard.press('Escape')
      // A kryo.to that cannot keep an order yet says so, and nothing has moved.
      await shelf.goto(`${base}/?collectionorder=none`)
      await row('Cozy nights').scrollIntoViewIfNeeded()
      await (await menu('Cozy nights')).down.click()
      await shelf.locator('.kryo-toast').filter({ hasText: 'Moving collections is not available right now.' }).waitFor()
      assert.equal(await above('Cozy nights', 'Finished in a weekend'), true)
    } finally { await shelf.close() }
  })
  await check('a blocked network shows how to change DNS on this PC, without kryo.to', async () => {
    // Windows 10 and 11 both say "Windows NT 10.0": only the platform version tells them apart.
    for (const [os, platformVersion] of [['Windows NT 10.0; Win64; x64', '15.0.0'], ['Windows NT 10.0; Win64; x64', '10.0.0'], ['X11; Linux x86_64', null]]) {
      const context = await browser.newContext({ userAgent: `Mozilla/5.0 (${os}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36` })
      if (platformVersion) {
        await context.addInitScript((v) => Object.defineProperty(navigator, 'userAgentData', { value: { getHighEntropyValues: async () => ({ platformVersion: v }) } }), platformVersion)
      }
      const ui = await context.newPage()
      ui.on('pageerror', e => failures.push(e.message))
      try {
        await ui.goto(`${base}/test/ui.html`)
        await ui.locator('#blocked').click()
        const dialog = ui.getByRole('dialog', { name: 'Your network is blocking kryo.to', exact: true })
        const how = dialog.getByText('Show me how', { exact: true })
        assert.equal(await dialog.getByText('SNI or IP block', { exact: false }).isVisible(), false)
        await how.click()
        await dialog.getByText('SNI or IP block', { exact: false }).waitFor()
        const eleven = platformVersion === '15.0.0'
        const ten = platformVersion === '10.0.0'
        if (eleven) await dialog.getByText('On Windows 11, encrypted DNS:', { exact: true }).waitFor()
        if (ten) await dialog.getByText('On Windows 10:', { exact: true }).waitFor()
        assert.equal(await dialog.getByText('Preferred DNS: 1.1.1.1', { exact: false }).isVisible(), eleven)
        assert.equal(await dialog.getByText('Turn on IPv6', { exact: false }).isVisible(), eleven)
        assert.equal(await dialog.getByText('netsh dns set encryption server=1.1.1.1 dohtemplate=', { exact: false }).isVisible(), eleven)
        assert.equal(await dialog.getByText('Network and Sharing Center', { exact: false }).isVisible(), ten)
        assert.equal(await dialog.getByText('netsh interface ipv6 set dnsservers name="Wi-Fi" source=static', { exact: false }).isVisible(), eleven || ten)
        assert.equal(await dialog.getByText('DNSOverTLS=yes', { exact: false }).isVisible(), !platformVersion)
        // A whole-PC change is said as one, with the way back beside every way there.
        await dialog.getByText('This changes DNS for your whole PC', { exact: false }).waitFor()
        assert.equal(await dialog.getByText('Automatic (DHCP)', { exact: false }).isVisible(), eleven)
        assert.equal(await dialog.getByText('Obtain DNS server address automatically', { exact: false }).isVisible(), ten)
        assert.equal(await dialog.getByText('netsh interface ipv6 set dnsservers name="Wi-Fi" source=dhcp', { exact: false }).isVisible(), eleven || ten)
        assert.equal(await dialog.getByText('udpfallback=yes', { exact: false }).isVisible(), eleven)
        assert.equal(await dialog.getByText('take those two lines out', { exact: false }).isVisible(), !platformVersion)
        assert.equal(await dialog.getByText('Debian, Arch and many others', { exact: false }).isVisible(), !platformVersion)
      } finally { await context.close() }
    }
  })
  await check('with the status page unreachable too, the pop-up says Kryoto may be down instead of blaming the network', async () => {
    const ui = await browser.newPage()
    ui.on('pageerror', e => failures.push(e.message))
    try {
      await ui.goto(`${base}/test/ui.html`)
      await ui.locator('#blocked-unsure').click()
      const dialog = ui.getByRole('dialog', { name: 'kryo.to cannot be reached', exact: true })
      await dialog.getByText('Kryoto may be down, or this network blocks it', { exact: false }).waitFor()
      assert.equal(await dialog.getByText('Kryoto itself is up', { exact: false }).count(), 0)
      // What gets around a block is still there, for when it is one.
      await dialog.getByText('Turn on a VPN.', { exact: true }).waitFor()
    } finally { await ui.close() }
  })
  await check('a saved game whose adult lookup failed once is asked again, and its cover clears', async () => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 1000 } })
    page.on('pageerror', e => failures.push(e.message))
    await page.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    let asked = 0
    await page.route('**/api/games/hades-ii', route => {
      asked += 1
      return asked === 1
        ? route.fulfill({ status: 503, body: 'busy' })
        : route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ game: { title: 'Hades II', nsfw: false } }) })
    })
    const pixel = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=', 'base64')
    await page.route('**/api/steam/image.jpg?**', route => route.fulfill({ status: 200, contentType: 'image/png', body: pixel }))
    try {
      await page.goto(base)
      await page.getByRole('checkbox', { name: /Show games not on this PC/ }).click()
      const cover = page.getByRole('button', { name: 'Open Hades II', exact: true }).locator('img')
      await cover.waitFor()
      // Unknown counts as adult; the second answer, not a restart, says otherwise.
      await page.waitForFunction(() => {
        const img = document.querySelector('button[aria-label="Open Hades II"] img')
        return !!img && !img.className.includes('blur-2xl')
      }, null, { timeout: 30_000 })
      assert.ok(asked >= 2)
    } finally { await page.close() }
  })
  await check('a saved game that failed once and then turns out gone is not asked about over and over', async () => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 1000 } })
    page.on('pageerror', e => failures.push(e.message))
    await page.addInitScript(() => {
      localStorage.setItem('kryo:runtimes-ask', 'never')
      // A hook that keeps waking itself shows up as timers set back to back.
      const set = window.setTimeout
      window.timersSet = 0
      window.setTimeout = (...a) => { window.timersSet += 1; return set(...a) }
    })
    let asked = 0
    await page.route('**/api/games/hades-ii', route => {
      asked += 1
      return route.fulfill({ status: asked === 1 ? 503 : 404, body: '' })
    })
    try {
      await page.goto(base)
      await page.getByRole('checkbox', { name: /Show games not on this PC/ }).click()
      for (const end = Date.now() + 30_000; asked < 2 && Date.now() < end;) await page.waitForTimeout(250)
      assert.ok(asked >= 2)
      await page.waitForTimeout(500)
      const before = await page.evaluate(() => window.timersSet)
      await page.waitForTimeout(1_000)
      assert.ok(await page.evaluate(n => window.timersSet - n, before) < 50)
    } finally { await page.close() }
  })
  await check('a saved game lookup that fails while the list changes is still asked again', async () => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 1000 } })
    page.on('pageerror', e => failures.push(e.message))
    await page.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    let asked = 0
    let answer = () => {}
    const held = new Promise(resolve => { answer = resolve })
    await page.route('**/api/games/hades-ii', async route => {
      asked += 1
      if (asked === 1) {
        await held
        return route.fulfill({ status: 503, body: 'busy' })
      }
      return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ game: { title: 'Hades II', nsfw: false } }) })
    })
    const pixel = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=', 'base64')
    await page.route('**/api/steam/image.jpg?**', route => route.fulfill({ status: 200, contentType: 'image/png', body: pixel }))
    try {
      await page.goto(base)
      const notHere = page.getByRole('checkbox', { name: /Show games not on this PC/ })
      await notHere.click()
      for (const end = Date.now() + 10_000; asked < 1 && Date.now() < end;) await page.waitForTimeout(100)
      // The list changes while the lookup is out, so the run that asked is gone when it fails.
      await notHere.click()
      await notHere.click()
      await page.getByRole('button', { name: 'Open Hades II', exact: true }).locator('img').waitFor()
      answer()
      await page.waitForFunction(() => {
        const img = document.querySelector('button[aria-label="Open Hades II"] img')
        return !!img && !img.className.includes('blur-2xl')
      }, null, { timeout: 30_000 })
      assert.ok(asked >= 2)
    } finally { await page.close() }
  })
  await check('Settings > Graphics says when the Linux build draws on the CPU, and only there', async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15' })
    await context.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    const graphics = async (page, query) => {
      page.on('pageerror', e => failures.push(e.message))
      await page.goto(`${base}${query}`)
      await page.getByRole('complementary', { name: 'Your games' }).waitFor()
      await page.getByRole('button', { name: 'Account menu' }).click()
      await page.getByRole('menuitem', { name: /Settings/ }).click()
      await page.getByRole('button', { name: /^Display & sound( New)?$/ }).click()
      await page.getByText('Desktop pet', { exact: true }).first().waitFor()
    }
    try {
      const software = await context.newPage()
      await graphics(software, '?software')
      await software.getByText("Drawing on the CPU: the graphics driver is not in use. WebGL's renderer is llvmpipe (LLVM 19.1.7, 256 bits).", { exact: true }).waitFor()
      const gpu = await context.newPage()
      await graphics(gpu, '')
      await gpu.getByText('Graphics', { exact: true }).waitFor()
      await gpu.getByText(/^Now: Automatic/).waitFor()
      assert.equal(await gpu.getByText(/Drawing on the CPU/).count(), 0)
    } finally { await context.close() }
    // Windows has no graphics modes, so no section.
    const winContext = await browser.newContext({ viewport: { width: 1280, height: 900 }, userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0' })
    await winContext.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    const windows = await winContext.newPage()
    try {
      await graphics(windows, '?software')
      await windows.waitForTimeout(300)
      assert.equal(await windows.getByText(/^Now: /).count(), 0)
      assert.equal(await windows.getByText(/Drawing on the CPU/).count(), 0)
    } finally { await winContext.close() }
  })
  await check('Still backgrounds is on by itself while Linux draws on the CPU, and holds the welcome wall still', async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15' })
    await context.addInitScript(() => {
      performance.setResourceTimingBufferSize(4000)
      localStorage.setItem('kryo:runtimes-ask', 'never')
      localStorage.setItem('kryoto.wall', JSON.stringify(Array.from({ length: 12 }, (_, i) => `/brand/wall/01.webp?${i}`)))
    })
    // The welcome screen's wall, drawn on its own: its last column's drift.
    const wall = page => page.evaluate(async () => {
      const loaded = n => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(n))
      // Vite serves React as CommonJS wrapped in a default export.
      const react = await import(loaded('/deps/react.js'))
      const dom = await import(loaded('/deps/react-dom_client.js'))
      const createElement = react.createElement ?? react.default.createElement
      const createRoot = dom.createRoot ?? dom.default.createRoot
      const { CoverWall } = await import(loaded('/src/ui/CoverWall.tsx'))
      const host = document.body.appendChild(document.createElement('div'))
      host.id = 'wall-check'
      createRoot(host).render(createElement(CoverWall))
    })
    const drift = page => page.waitForFunction(() => {
      const track = document.querySelector('#wall-check .kryo-wall-track')
      return track && getComputedStyle(track).animationName
    }).then(h => h.jsonValue())
    const settings = async page => {
      page.on('pageerror', e => failures.push(e.message))
      await page.getByRole('complementary', { name: 'Your games' }).waitFor()
      await page.getByRole('button', { name: 'Account menu' }).click()
      await page.getByRole('menuitem', { name: /Settings/ }).click()
      await page.getByRole('button', { name: /^Display & sound( New)?$/ }).click()
      return page.getByRole('checkbox', { name: 'Still backgrounds' })
    }
    try {
      const software = await context.newPage()
      await software.goto(`${base}?software`)
      const still = await settings(software)
      await still.waitFor()
      assert.equal(await still.isChecked(), true)
      await wall(software)
      // Held still by the reduced-motion rule, not hidden.
      await software.waitForFunction(() => getComputedStyle(document.querySelector('#wall-check .kryo-wall-track') ?? document.body).animationName === 'none')
      assert.equal(await software.locator('#wall-check .kryo-wall').evaluate(el => getComputedStyle(el).opacity), '0.45')
      // The player's choice wins: off, and the wall moves again.
      await still.click()
      await software.waitForFunction(async () => (await (await import('/src/lib/bridge.ts')).call('settings_get')).stillBackgrounds === false)
      await software.waitForFunction(() => getComputedStyle(document.querySelector('#wall-check .kryo-wall-track')).animationName === 'kryo-wall-drift')
      assert.equal(await still.isChecked(), false)
      await software.close()
      // A graphics driver in use: off until picked.
      const gpu = await context.newPage()
      await gpu.goto(base)
      const moving = await settings(gpu)
      await moving.waitFor()
      assert.equal(await moving.isChecked(), false)
      await wall(gpu)
      assert.equal(await drift(gpu), 'kryo-wall-drift')
    } finally { await context.close() }
  })
  await check('Settings > Graphics points to compatible graphics when Automatic on NVIDIA gets no driver for WebGL', async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15' })
    await context.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    const hint = async (query) => {
      const page = await context.newPage()
      page.on('pageerror', e => failures.push(e.message))
      await page.goto(`${base}${query}`)
      await page.getByRole('complementary', { name: 'Your games' }).waitFor()
      await page.getByRole('button', { name: 'Account menu' }).click()
      await page.getByRole('menuitem', { name: /Settings/ }).click()
      await page.getByRole('button', { name: /^Display & sound( New)?$/ }).click()
      await page.getByText(/^Now: Automatic/).waitFor()
      return page.locator('p', { hasText: 'Window black or flickering?' })
    }
    try {
      for (const query of ['?nowebgl', '?software']) {
        const said = await hint(query)
        assert.match(await said.textContent(), /^WebGL could not use the NVIDIA driver, so the window may stay black until something moves\. Window black/)
        assert.match(await said.getAttribute('class'), /text-foreground/)
      }
      // The driver drew: the way out stays, quietly.
      const quiet = await hint('')
      assert.equal(await quiet.count(), 1)
      assert.doesNotMatch(await quiet.textContent(), /WebGL could not/)
      assert.match(await quiet.getAttribute('class'), /text-muted-foreground/)
    } finally { await context.close() }
  })
  await check('a dialog that starts in a field gives the keyboard back to the button that opened it', async () => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    page.on('pageerror', e => failures.push(e.message))
    await page.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await page.goto(base)
      await page.getByRole('button', { name: /^Friends/ }).last().click()
      const add = page.getByRole('button', { name: 'Add a friend', exact: true })
      await add.click()
      await page.waitForFunction(() => document.activeElement?.id === 'add-friend-username')
      await page.keyboard.press('Escape')
      await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Add a friend')
    } finally { await page.close() }
  })
  await check('a long word in chat wraps instead of pushing the messages off the side', async () => {
    const page = await browser.newPage({ viewport: { width: 1000, height: 640 } })
    page.on('pageerror', e => failures.push(e.message))
    await page.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await page.goto(base)
      await page.getByRole('button', { name: /^Friends/ }).last().click()
      await page.getByRole('button', { name: 'Turn on chat' }).first().click()
      await page.getByRole('button', { name: 'Turn on', exact: true }).click()
      await page.getByRole('button', { name: 'New message' }).waitFor()
      await page.getByRole('button', { name: /^Bobby\b/ }).first().click()
      const box = page.locator('textarea, [contenteditable=true]').last()
      await box.fill('x'.repeat(300))
      await box.press('Enter')
      const list = page.locator('[aria-live="polite"]').filter({ hasText: 'x'.repeat(300) }).last()
      await list.waitFor()
      assert.ok(await list.evaluate(el => el.scrollWidth <= el.clientWidth + 1), 'the conversation scrolls sideways')
    } finally { await page.close() }
  })
  await check('the top search says which games are not on this PC, and names no hidden one', async () => {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    page.on('pageerror', e => failures.push(e.message))
    // Unknown counts as adult: the saved game's cover stays blurred.
    await page.route('**/api/games/**', route => route.fulfill({ status: 503, body: 'busy' }))
    await page.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await page.goto(base)
      await page.getByRole('complementary', { name: 'Your games' }).waitFor()
      const rows = () => page.locator('[id^="row-search-game:"]').evaluateAll(all => all.map(el => el.innerText.replace(/\s*\n\s*/g, ': ')))
      await page.keyboard.press('/')
      await page.keyboard.type('hades')
      await page.waitForFunction(() => document.querySelectorAll('[id^="row-search-game:"]').length === 2)
      assert.deepEqual((await rows()).sort(), ['Hades II: In your library', 'Hades: On this PC'])
      assert.match(await page.locator('[id^="row-search-game:saved:"] img').getAttribute('class'), /blur-2xl/)
      await page.keyboard.press('Escape')
      await page.evaluate(async () => {
        const { library } = await import('/src/lib/library.ts')
        const { call } = await import('/src/lib/bridge.ts')
        const games = await call('library_list')
        await library.setHidden(games.filter(g => g.title === 'Hades').map(g => g.id), true)
      })
      await page.keyboard.press('/')
      await page.keyboard.type('hades')
      await page.waitForFunction(() => document.querySelectorAll('[id^="row-search-game:"]').length === 1)
      assert.deepEqual(await rows(), ['Hades II: In your library'])
    } finally { await page.close() }
  })
  await check("the tray's panel and the mini player follow a light theme, and a Classic notice over a game shows its time bar", async () => {
    // The app's other windows: the same page, told by its label which it is.
    const other = async (label, answers) => {
      const page = await browser.newPage({ viewport: { width: 360, height: 500 } })
      page.on('pageerror', e => failures.push(e.message))
      await page.addInitScript(([label, answers]) => {
        localStorage.setItem('kryo-look-applied', JSON.stringify({ dark: false, palette: 'monochrome', radius: 'pill', season: null, font: null, motion: null }))
        localStorage.setItem('kryo-design', 'classic')
        let n = 0
        window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
        window.__TAURI_INTERNALS__ = {
          metadata: { currentWindow: { label }, currentWebview: { windowLabel: label, label } },
          transformCallback: () => ++n, unregisterCallback() {}, convertFileSrc: x => x,
          invoke: async cmd => (cmd in answers ? answers[cmd] : cmd.startsWith('plugin:') ? ++n : null),
        }
      }, [label, answers])
      await page.goto(base)
      return page
    }
    const tray = await other('tray', { library_list: [], pet_shown: false })
    try {
      await tray.getByRole('menuitem', { name: /Exit Kryoto/ }).waitFor()
      assert.equal(await tray.evaluate(() => document.documentElement.classList.contains('dark')), false)
    } finally { await tray.close() }
    const player = await other('player', { player_state: { title: 'A video - YouTube', page: 'https://www.youtube.com/watch?v=1', controls: true, paused: false, muted: false, volume: 1, chat: false, chatAvailable: false } })
    try {
      await player.getByText('A video', { exact: true }).waitFor()
      assert.equal(await player.evaluate(() => document.documentElement.classList.contains('dark')), false)
    } finally { await player.close() }
    const notices = await other('notices', { overlay_notices_take: [{ kind: 'message', title: 'Mira', body: 'hello', sound: null, open: null, about: null }] })
    try {
      const bar = notices.locator('.kp-bar')
      await bar.waitFor({ state: 'attached' })
      const at = await bar.boundingBox()
      assert.ok(at && at.width > 50 && at.height > 3, `the time bar is ${at?.width}x${at?.height}`)
    } finally { await notices.close() }
  })
  await check('the arrow keys move around Big Picture, and the controller page of Properties has nothing to save', async () => {
    const pc = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    pc.on('pageerror', e => failures.push(e.message))
    await pc.addInitScript(() => localStorage.setItem('kryo:runtimes-ask', 'never'))
    try {
      await pc.goto(base)
      await pc.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Hollow Knight') }).first().click()
      await pc.getByLabel('Manage', { exact: true }).first().click()
      await pc.getByRole('menuitem', { name: 'Properties' }).click()
      const props = pc.getByRole('dialog', { name: 'Hollow Knight', exact: true })
      await props.getByRole('button', { name: 'Save', exact: true }).waitFor()
      await props.getByRole('button', { name: 'Controller', exact: true }).or(props.getByRole('tab', { name: 'Controller' })).first().click()
      await props.getByRole('button', { name: 'Done', exact: true }).waitFor()
      assert.equal(await props.getByRole('button', { name: 'Save', exact: true }).count(), 0)
      await props.getByRole('button', { name: 'Done', exact: true }).click()
      await pc.getByRole('button', { name: 'Account menu' }).click()
      await pc.getByRole('menuitem', { name: 'Big Picture' }).click()
      const couch = pc.getByRole('dialog', { name: 'Big Picture', exact: true })
      await couch.waitFor()
      await pc.keyboard.press('Shift')
      const lit = () => pc.evaluate(() => document.activeElement?.closest('section[aria-label="All games"]') ? document.activeElement.textContent : null)
      await pc.waitForTimeout(400)
      await pc.keyboard.press('ArrowDown')
      const first = await lit()
      assert.ok(first, 'Down goes from the big tile to the games')
      await pc.keyboard.press('ArrowRight')
      const second = await lit()
      assert.ok(second && second !== first, 'Right goes to the next game')
      await pc.keyboard.press('Enter')
      await couch.getByRole('region', { name: 'All games' }).waitFor({ state: 'detached' })
    } finally { await pc.close() }
  })
  await check('a game whose update stopped halfway says so when you press Play, with the button that finishes it', async () => {
    const pc = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    pc.on('pageerror', e => failures.push(e.message))
    await pc.addInitScript(() => { performance.setResourceTimingBufferSize(4000); localStorage.setItem('kryo:runtimes-ask', 'never') })
    try {
      await pc.goto(base)
      await pc.getByRole('complementary', { name: 'Your games' }).waitFor()
      await pc.evaluate(async () => {
        const loaded = name => performance.getEntriesByType('resource').map(r => r.name).find(url => url.includes(`/src/lib/${name}.ts`))
        const bridge = await import(loaded('bridge'))
        const preview = await import(loaded('preview'))
        // What put_in.rs says, by where the rest of the update is.
        window.press = 'Press Resume or Retry in Downloads to finish it.'
        bridge.useWebBackend({
          call: (c, a) => (c === 'game_launch' ? Promise.reject(`The last update of Hades stopped halfway, so it cannot start yet. ${window.press}`) : preview.previewCall(c, a)),
          on: (e, h) => preview.previewBus.on(e, h),
        })
      })
      const hades = pc.getByRole('region', { name: 'Hades', exact: true })
      await pc.getByRole('complementary', { name: 'Your games' }).getByRole('button', { name: gameRow('Hades') }).first().click()
      await hades.waitFor()
      const play = hades.getByRole('button', { name: /^(Play|Retry|Try again)$/ }).first()
      await play.click()
      await hades.getByText('stopped halfway', { exact: false }).waitFor()
      const show = hades.getByRole('button', { name: 'Show in Downloads', exact: true })
      await show.waitFor()
      assert.equal(await hades.getByRole('button', { name: 'Reinstall', exact: true }).count(), 0)
      await pc.evaluate(() => { window.press = 'Press Reinstall to finish it, or use Verify files in its Properties.' })
      await play.click()
      await hades.getByText('Verify files in its Properties', { exact: false }).waitFor()
      await hades.getByRole('button', { name: 'Reinstall', exact: true }).waitFor()
      assert.equal(await show.count(), 0)
    } finally { await pc.close() }
  })
  // The window's own minimum is 1000 px (MAIN_MIN), which 150% text makes 667;
  // a Linux tiling window manager ignores it and gives a third of the screen.
  // Everything fits from 420 up, in the languages with the longest words too.
  await check('every page, setting and Properties tab fits a narrow window in English, German and Arabic', async () => {
    const messages = new URL('../src/i18n/messages/', import.meta.url)
    const read = file => JSON.parse(readFileSync(new URL(file, messages), 'utf8'))
    const english = Object.assign({}, ...readdirSync(new URL('en/', messages)).filter(f => f.endsWith('.json')).map(f => read(`en/${f}`)))
    // Text or a control that ends past the side of the window, or of the box
    // that cuts it off. A box that scrolls sideways on purpose says so in its class.
    const past = () => {
      const out = new Set()
      const own = e => [...e.childNodes].some(n => n.nodeType === 3 && n.data.trim())
      for (const e of document.querySelectorAll('body *')) {
        const control = e.matches('button,a[href],input,select,textarea,[role=button],[role=switch],[role=tab]')
        if ((!control && !own(e)) || e.closest('pre,[aria-hidden=true],.sr-only') || !e.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) continue
        let box = e.getBoundingClientRect()
        if (box.width < 2 || box.height < 2) continue
        if (!control && getComputedStyle(e).textOverflow !== 'ellipsis') {
          const range = document.createRange()
          range.selectNodeContents(e)
          box = range.getBoundingClientRect()
        }
        if (box.top >= innerHeight || box.bottom <= 0) continue
        let left = 0, right = innerWidth, aside = false
        for (let n = e.parentElement; n; n = n.parentElement) {
          const css = getComputedStyle(n), at = n.getBoundingClientRect()
          if (/overflow-x-(auto|scroll)|snap-x/.test(String(n.className)) || (css.overflowX === 'auto' && css.overflowY === 'hidden')) { aside = true; break }
          if (css.overflowY !== 'visible' && (box.top >= at.bottom - 1 || box.bottom <= at.top + 1)) { aside = true; break }
          if (css.overflowX !== 'visible') { left = Math.max(left, at.left); right = Math.min(right, at.right) }
          if (css.position === 'fixed') break
        }
        if (!aside && (box.right > right + 1.5 || box.left < left - 1.5)) out.add(`${e.tagName.toLowerCase()} "${(e.getAttribute('aria-label') ?? e.textContent).trim().slice(0, 40)}" ${Math.round(box.left)}..${Math.round(box.right)} of ${Math.round(left)}..${Math.round(right)}`)
      }
      return [...out]
    }
    const found = []
    const walk = async (language, width, design) => {
      const words = language === 'en' ? english : { ...english, ...read(`drafts/${language}.json`) }
      const pc = await browser.newPage({ viewport: { width, height: 1400 }, reducedMotion: 'reduce' })
      pc.on('pageerror', e => failures.push(e.message))
      await pc.route('**/api/i18n/apps/**', route => route.fulfill({ json: { messages: {}, offered: ['en', language], machine: [language] }, headers: { 'access-control-allow-origin': '*' } }))
      await pc.addInitScript(lang => {
        performance.setResourceTimingBufferSize(4000)
        localStorage.setItem('kryo:runtimes-ask', 'never')
        if (lang === 'en') return
        localStorage.setItem('kryoto.language', lang)
        localStorage.setItem('kryoto.language.offered', JSON.stringify(['en', lang]))
        localStorage.setItem('kryoto.language.machine', JSON.stringify([lang]))
      }, language)
      const look = async name => { await pc.waitForTimeout(350); for (const what of await pc.evaluate(past)) found.push(`${language} ${width} ${design ?? 'new'} ${name}: ${what}`) }
      const go = async place => {
        await pc.evaluate(async to => {
          const url = performance.getEntriesByType('resource').map(r => r.name).find(u => u.includes('/src/lib/app-links.ts'))
          ;(await import(url)).followAppLink(`https://kryo.to/app/${to}`)
        }, place)
        await pc.waitForTimeout(500)
      }
      try {
        await pc.goto(base)
        await pc.getByRole('button', { name: words['shell.accountMenu'], exact: true }).waitFor()
        if (design) {
          await pc.evaluate(async design => {
            const url = performance.getEntriesByType('resource').map(r => r.name).find(u => u.includes('/src/lib/settings.ts'))
            await (await import(url)).settingsApi.change(s => ({ ...s, design }))
          }, design)
          await pc.waitForFunction(d => document.documentElement.dataset.design === d, design)
        }
        for (const place of ['library', 'downloads', 'friends', 'screenshots', ...['general', 'display', 'devices', 'storage', 'downloads', 'sounds', 'chat', 'runtimes', 'phone', 'controller', 'compat', 'logs', 'cloud', 'patchbay'].map(s => `settings/${s}`)]) {
          await go(place)
          await look(place)
        }
        await go('game/hollow-knight')
        await look('game')
        await pc.getByLabel(words['game.page.manage'], { exact: true }).first().click()
        await pc.getByRole('menuitem', { name: words['game.menu.properties'], exact: true }).click()
        const tabs = pc.getByRole('dialog').locator('nav button')
        await tabs.first().waitFor()
        const count = await tabs.count()
        assert.ok(count >= 6, `Properties has its tabs (${count})`)
        for (let i = 0; i < count; i++) {
          await tabs.nth(i).click()
          await look(`Properties ${await tabs.nth(i).innerText()}`)
        }
      } finally { await pc.close() }
    }
    await Promise.all(['en', 'de', 'ar'].flatMap(language => [420, 667].map(width => walk(language, width))))
    // Classic's capitals are the widest words of all.
    await walk('de', 420, 'classic')
    assert.deepEqual(found, [])
  })
  assert.deepEqual(failures, [])
  console.log('All Desktop UI regressions passed')
} finally { await browser.close() }
