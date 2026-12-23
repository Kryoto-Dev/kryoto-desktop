// KDN installs of real games on this PC, by Desktop's own engine over the local
// stand-in: a pause and resume, a program killed half way and carried on, an
// update between two builds with Undo, the release over Steam's own files (how a
// preload ends), and a new install on each disk given.
// Every one ends with all files hashed against the manifest.
//
//   node scripts/kdn-install-tests.mjs --exe <test program> --publish <publish.exe>
//       --root <store folder> --work <empty folder>[,<one on another disk>]
//       --game <folder> [--old <folder of an older build>] [--steam <the game as Steam has it>] [--mbit 400]
//
//   the programs: cargo test --lib --no-run --manifest-path src-tauri/Cargo.toml
//                 cargo build --example publish (in crates/kryoto-depot)
//
// LINKS=1 LINK_SECONDS=2 in front runs it as from Mocha, by links that keep ending
// (kdn-standin.mjs).
//
// Nothing leaves this PC. The folders it makes under --root and --work are its own and go again.
import { spawn, spawnSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const opt = {}
for (let i = 2; i < process.argv.length; i += 2) opt[process.argv[i].replace(/^--/, '')] = process.argv[i + 1]
const need = (name) => opt[name] ?? (console.error(`--${name} is missing`), process.exit(2))
const [exe, publish, root, game] = ['exe', 'publish', 'root', 'game'].map((n) => path.resolve(need(n)))
const works = need('work').split(',').map((w) => path.resolve(w))
const PORT = Number(opt.port ?? 4712)
const base = `http://127.0.0.1:${PORT}`
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

function put(folder, slug) {
  if (fs.existsSync(path.join(root, 'releases', `${slug}.json`))) return
  const r = spawnSync(publish, [folder, root, slug, '1'], { encoding: 'utf8', maxBuffer: 1 << 26 })
  if (r.status !== 0) throw new Error(`publish ${folder}: ${r.stderr}`)
  const about = JSON.parse(r.stdout)
  console.log(`published ${path.basename(folder)}: ${(about.installSize / 1e6).toFixed(0)} MB, ${(about.downloadSize / 1e6).toFixed(0)} MB to download`)
}

function start(job) {
  const child = spawn(exe, ['--ignored', '--exact', 'kdn::e2e::a_published_release_installs_from_kdn', '--nocapture'], {
    env: { ...process.env, KDN_E2E: JSON.stringify({ site: base, token: 'local', ...job }) },
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  let said = ''
  for (const s of [child.stdout, child.stderr]) s.on('data', (d) => (said += d))
  const done = new Promise((r) => child.once('close', (code) => r({ code, said })))
  return { child, done }
}

async function run(what, job) {
  const { code, said } = await start(job).done
  const line = said.split('\n').find((l) => /as the (new )?manifest says/.test(l))
  if (code !== 0 || !line) throw new Error(`${what} failed (${code}):\n${said.slice(-3000)}`)
  console.log(`ok  ${what}: ${line.trim()}`)
  // At once, so only one install is on the disk at a time.
  fs.rmSync(job.work, { recursive: true, force: true })
}

const post = (where) => fetch(`${base}${where}`, { method: 'POST' })
const stats = async () => (await fetch(`${base}/stats`)).json()

fs.mkdirSync(root, { recursive: true })
put(game, 'game-new')
if (opt.old) put(path.resolve(opt.old), 'game-old')
const size = JSON.parse(fs.readFileSync(path.join(root, 'releases', 'game-new.json'), 'utf8')).downloadSize
const server = spawn(process.execPath, [path.join(here, 'kdn-standin.mjs')], { env: { ...process.env, ROOT: root, PORT: String(PORT), MBIT: opt.mbit ?? '400', MEMORY: '1' }, stdio: ['ignore', 'pipe', 'inherit'] })
const made = []
const fresh = (work, name) => {
  const dir = path.join(work, `kdn-${name}-${process.pid}`)
  fs.mkdirSync(dir, { recursive: true })
  made.push(dir)
  return dir
}
let current = null
try {
  await new Promise((ok, no) => {
    server.stdout.once('data', ok)
    server.once('exit', () => no(new Error('the stand-in did not start')))
  })
  for (const work of works) await run(`new install on ${work.slice(0, 2)}`, { slug: 'game-new', work: fresh(work, 'new') })

  await run('paused at 40% and resumed', { slug: 'game-new', work: fresh(works[0], 'pause'), pauseAt: 0.4 })

  // Killed outright, as a crash or a power cut would: no goodbye to save anything in.
  // The engine saves what it has every 10 s, so the line is slowed until half
  // way is 16 s in: what came before the last save must not come again.
  const slow = (size * 8) / 32 / 1e6
  await post(`/rate?mbit=${slow}`)
  await post('/reset')
  const dir = fresh(works[0], 'kill')
  current = start({ slug: 'game-new', work: dir })
  while ((await stats()).sent < size * 0.5) await sleep(50)
  current.child.kill('SIGKILL')
  await current.done
  const before = (await stats()).sent
  await run('killed at half way and carried on', { slug: 'game-new', work: dir, resume: true })
  const again = (await stats()).sent - size
  console.log(`    killed after ${(before / 1e6).toFixed(0)} MB of ${(size / 1e6).toFixed(0)} MB; ${(again / 1e6).toFixed(1)} MB came twice`)
  // At most one save's worth, and a little for a slow one.
  if (again > (slow / 8) * 1e6 * 12) throw new Error('more than the last 12 seconds came twice')
  await post(`/rate?mbit=${opt.mbit ?? '400'}`)

  const { asks, ended } = await stats()
  if (process.env.LINKS === '1') console.log(`    links asked for ${asks} times, ${ended} refused as ended`)
  if (opt.old) await run('update between two builds, then Undo', { slug: 'game-new', from: 'game-old', work: fresh(works[0], 'update') })
  if (opt.steam) await run('over Steam\'s files, as a preload ends', { slug: 'game-new', over: path.resolve(opt.steam), work: fresh(works[0], 'preload') })
} finally {
  current?.child.kill()
  server.kill()
  for (const dir of made) fs.rmSync(dir, { recursive: true, force: true })
}
