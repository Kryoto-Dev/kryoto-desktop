// The pictures of Kryoto Desktop on GitHub and kryo.to, taken again from the app
// itself: its browser preview with the sample library of `?shots` (src/lib/preview.ts).
//
//   pnpm dev                                          the page server, in another window
//   node scripts/screenshots.mjs                      docs/screenshots/library.png
//   node scripts/screenshots.mjs --site ../kryo.to    also kryo.to's public/desktop/*.webp
//                                                     and public/perks/cloud-saves.webp
//   ... --community community.png                     and public/desktop/community.webp
//
// The Community page is kryo.to's own, which a browser cannot show inside this one:
// kryo.to's scripts/product-pictures.mjs --community takes it, and it is put where
// the app shows it.
// DESKTOP_TEST_URL: another page server. PLAYWRIGHT_BROWSER_CHANNEL=msedge: an
// installed browser instead of Playwright's own. The covers come from Steam, so
// this needs the internet. Look at every picture before you commit it.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const { chromium } = createRequire(import.meta.url)('playwright')
const root = path.join(path.dirname(fileURLToPath(import.meta.url)), '..')
const base = process.env.DESKTOP_TEST_URL ?? 'http://127.0.0.1:1421'
const at = process.argv.indexOf('--site')
const site = at > 0 ? path.resolve(process.argv[at + 1] ?? '') : null
const from = process.argv.indexOf('--community')
const community = from > 0 ? readFileSync(path.resolve(process.argv[from + 1] ?? '')) : null

const browser = await chromium.launch({ ...(process.env.PLAYWRIGHT_BROWSER_CHANNEL ? { channel: process.env.PLAYWRIGHT_BROWSER_CHANNEL } : {}) })
const newPage = async (deviceScaleFactor) => (await browser.newContext({ deviceScaleFactor, viewport: { width: 1600, height: 1000 }, colorScheme: 'dark', locale: 'en-US', reducedMotion: 'reduce' })).newPage()
let page = await newPage(1)

/** Every picture on screen has arrived, and nothing is still moving. */
async function settle() {
  await page.mouse.move(700, 4)
  await page.waitForFunction(
    () => [...document.images].filter((i) => { const b = i.getBoundingClientRect(); return b.width > 0 && b.bottom > 0 && b.top < innerHeight && b.right > 0 && b.left < innerWidth }).every((i) => i.complete && i.naturalWidth > 0),
    null,
    { timeout: 30_000 },
  )
  await page.waitForTimeout(2500)
}

async function close(name) {
  const button = page.getByRole('button', { name, exact: true }).first()
  if (await button.isVisible().catch(() => false)) await button.click()
}

async function open(query) {
  await page.goto(`${base}/?${query}`)
  // The welcome notes, which come up on their own a few seconds in.
  for (let i = 0; i < 12; i++) {
    await page.waitForTimeout(1000)
    for (const name of ['Later', 'Got it']) await close(name)
  }
}

/** The page as a WebP, encoded by the browser: no image library needed. */
async function webp(png) {
  const data = await page.evaluate(async (url) => {
    const image = new Image()
    image.src = url
    await image.decode()
    const canvas = Object.assign(document.createElement('canvas'), { width: image.naturalWidth, height: image.naturalHeight })
    canvas.getContext('2d').drawImage(image, 0, 0)
    return canvas.toDataURL('image/webp', 0.9)
  }, `data:image/png;base64,${png.toString('base64')}`)
  return Buffer.from(data.split(',')[1], 'base64')
}

async function save(name, readme) {
  await settle()
  const png = await page.screenshot()
  if (readme) {
    mkdirSync(path.join(root, 'docs', 'screenshots'), { recursive: true })
    writeFileSync(path.join(root, 'docs', 'screenshots', readme), png)
    console.log(`docs/screenshots/${readme}`)
  }
  if (site) {
    writeFileSync(path.join(site, 'public', 'desktop', `${name}.webp`), await webp(png))
    console.log(`${name}.webp`)
  }
}

try {
  await open('shots')
  await save('screenshot', 'library.png')

  if (site) {
    await page.setViewportSize({ width: 1440, height: 900 })
    await page.getByRole('button', { name: /^Hollow Knight/ }).first().click()
    await save('game')

    await open('shots=queue')
    await page.getByText(/MB\/s/).last().click()
    await save('downloads')

    await page.getByRole('button', { name: 'Account menu' }).click()
    await page.getByText('Settings', { exact: true }).last().click()
    await page.getByRole('button', { name: 'Storage', exact: true }).first().click()
    await save('storage')
  }

  if (site && community) {
    await page.getByRole('button', { name: 'Community', exact: true }).first().click()
    await settle()
    await close('Stop')
    await page.evaluate(async (data) => {
      const main = document.querySelector('main').getBoundingClientRect()
      const view = Object.assign(new Image(), { src: data })
      await view.decode()
      Object.assign(view.style, { position: 'fixed', left: `${main.x}px`, top: `${main.y}px`, width: `${main.width}px`, height: `${main.height}px`, zIndex: 40 })
      document.body.append(view)
    }, `data:image/png;base64,${community.toString('base64')}`)
    await save('community')
  }

  if (site) {
    // The Saves card of a game, as the perks page shows it.
    page = await newPage(2)
    await page.setViewportSize({ width: 1440, height: 900 })
    await open('shots')
    await page.getByRole('button', { name: /^Hollow Knight/ }).first().click()
    await settle()
    const saves = page.locator('[id$="game-saves"] > *').first()
    await saves.scrollIntoViewIfNeeded()
    await settle()
    writeFileSync(path.join(site, 'public', 'perks', 'cloud-saves.webp'), await webp(await saves.screenshot()))
    console.log('perks/cloud-saves.webp')
  }
} finally {
  await browser.close()
}
