// KDN against a real local kryo.to: publishes a small game whose DLC and
// language are parts, moves an add-on that replaces some of its files, and has
// Desktop's own engine install, change, update, repair and remove them
// (src-tauri/src/kdn_e2e.rs `parts_and_a_layered_addon_from_kryo_to`). Then an
// install paused and resumed, one killed and carried on, and KDN for supporters only, as the site says it.
//
//   node scripts/kdn-site-tests.mjs --exe <test program> --site http://localhost:3107 --work <empty folder>
//
// Needs kryo.to running there on the LOCAL databases (scripts/dev-local-db.mjs)
// with KDN_STORE=standin, and scripts/kdn-standin.mjs on 4710. It makes its own
// account and game, turns the local `kdn` flag on, and puts all of that back.
import { spawn, spawnSync } from 'node:child_process'
import { randomBytes, scryptSync } from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'

const opt = {}
for (let i = 2; i < process.argv.length; i += 2) opt[process.argv[i].replace(/^--/, '')] = process.argv[i + 1]
const need = (n) => opt[n] ?? (console.error(`--${n} is missing`), process.exit(2))
const [exe, site, work] = [path.resolve(need('exe')), need('site'), path.resolve(need('work'))]
if (!/^http:\/\/(localhost|127\.0\.0\.1):\d+$/.test(site)) throw new Error('local sites only')

const SLUG = 'kdn-desktop-e2e'
const USER = 'kdndesktope2e'
const STORE = 'http://127.0.0.1:4710'
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
function sql(db, text) {
  const r = spawnSync('psql', ['-w', '-X', '-q', '-t', '-A', '-v', 'ON_ERROR_STOP=1', '-c', text, `postgresql://postgres:postgres@127.0.0.1:5432/${db}`], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] })
  if (r.status !== 0) throw new Error(r.stderr)
  return r.stdout.trim()
}
function clear() {
  // Its chunks go too (random bytes, so no other game's), or a later publish
  // would point at packs this stand-in had and the next one has not.
  const packs = `SELECT p.pack FROM kdn_manifest_packs p JOIN kdn_manifests m ON m.id = p.manifest_id WHERE m.slug = '${SLUG}'`
  sql(
    'kryo_games',
    `CREATE TEMP TABLE mine AS ${packs}; DELETE FROM games WHERE slug = '${SLUG}'; DELETE FROM kdn_uploads WHERE key IN (SELECT 'packs/' || pack FROM mine);
     DELETE FROM kdn_manifest_packs WHERE pack IN (SELECT pack FROM mine); DELETE FROM kdn_manifests WHERE slug = '${SLUG}';
     DELETE FROM kdn_chunks WHERE pack IN (SELECT pack FROM mine); DELETE FROM kdn_packs WHERE name IN (SELECT pack FROM mine); DELETE FROM kdn_game_keys WHERE slug = '${SLUG}'`,
  )
  sql('kryo_accounts', `DELETE FROM supporters WHERE user_id IN (SELECT id FROM users WHERE username = '${USER}'); DELETE FROM users WHERE username = '${USER}'`)
}
function run(test, job) {
  const r = spawnSync(exe, ['--ignored', '--exact', `kdn::e2e::${test}`, '--nocapture'], { env: { ...process.env, KDN_SITE_E2E: JSON.stringify(job) }, encoding: 'utf8', timeout: 600_000 })
  const said = r.stdout + r.stderr
  console.log(said.trim())
  return r.status === 0 && /1 passed/.test(said)
}

/** The current build installed whole (`a_published_release_installs_from_kdn`), `kill` ending it once that many bytes were sent. */
async function install(what, job, kill) {
  const child = spawn(exe, ['--ignored', '--exact', 'kdn::e2e::a_published_release_installs_from_kdn', '--nocapture'], { env: { ...process.env, KDN_E2E: JSON.stringify(job) }, stdio: ['ignore', 'pipe', 'pipe'] })
  let said = ''
  for (const s of [child.stdout, child.stderr]) s.on('data', (d) => (said += d))
  const done = new Promise((r) => child.once('close', r))
  if (kill) {
    const until = Date.now() + 60_000
    while ((await (await fetch(`${STORE}/stats`)).json()).sent < kill && Date.now() < until) await sleep(100)
    child.kill('SIGKILL')
    await done
    return true
  }
  const code = await done
  const line = said.split('\n').find((l) => /as the manifest says/.test(l))
  console.log(code === 0 && line ? `ok  ${what}: ${line.trim()}` : `${what} failed (${code}):\n${said.slice(-3000)}`)
  return code === 0 && !!line
}

const flag = sql('kryo_accounts', "SELECT enabled || '|' || percent FROM feature_flags WHERE key = 'kdn'").split('|')
const mode = sql('kryo_accounts', 'SELECT direct_downloads FROM site_settings WHERE id')
let ok = false
try {
  clear()
  sql('kryo_accounts', "UPDATE feature_flags SET enabled = true, percent = 100 WHERE key = 'kdn'; UPDATE site_settings SET direct_downloads = 'everyone' WHERE id")
  const password = randomBytes(18).toString('hex')
  const salt = randomBytes(32)
  const hash = `scrypt:${salt.toString('hex')}:${scryptSync(password, salt, 64, { N: 16384, r: 8, p: 1 }).toString('hex')}`
  sql('kryo_accounts', `INSERT INTO users (username, display_name, password_hash, email, staff_role) VALUES ('${USER}', 'KDN Desktop test', '${hash}', '${USER}@localhost', 'owner')`)
  sql('kryo_games', `INSERT INTO games (slug, title, version) VALUES ('${SLUG}', 'KDN Desktop test', '1.1')`)
  const release = (version, kind, age) =>
    sql('kryo_games', `INSERT INTO game_versions (slug, version, kind, label, links, created_at) VALUES ('${SLUG}', '${version}', '${kind}', ${kind === 'addon' ? "'Online'" : 'NULL'}, '[{"host":"Pixeldrain","url":"https://pixeldrain.com/u/kdntest${age}"}]', now() - interval '${age} hours') RETURNING id`)
  release('1.0', 'full', 4)
  release('1.1', 'full', 1)
  const addons = [release('a1', 'addon', 3), release('a2', 'addon', 2)]

  const login = await fetch(`${site}/api/auth/login`, { method: 'POST', headers: { 'content-type': 'application/json', origin: site }, body: JSON.stringify({ username: USER, identifier: USER, password }) })
  const token = /kryo_session=([^;]+)/.exec(login.headers.getSetCookie().join('\n'))?.[1]
  if (!token) throw new Error(`sign-in: ${login.status} ${await login.text()}`)

  fs.rmSync(work, { recursive: true, force: true })
  fs.mkdirSync(work, { recursive: true })
  const job = { site, token, slug: SLUG, work, addons }
  ok = run('parts_and_a_layered_addon_from_kryo_to', job)
  if (ok) {
    // From here an account of some days: a new one answers a proof of work for
    // every ask (lib/download-gate.ts), which the run above did, and which a
    // debug build takes half a minute over.
    sql('kryo_accounts', `UPDATE users SET created_at = now() - interval '3 days' WHERE username = '${USER}'`)
    // Slow enough (about 20 s) that a pause and a kill land in the middle, the
    // kill after the engine's first save at 10 s.
    const { downloadSize: size } = (await (await fetch(`${site}/api/games/${SLUG}/downloads`)).json()).releases.find((r) => r.version === '1.1').kdn
    const post = (where) => fetch(`${STORE}${where}`, { method: 'POST' })
    await post(`/rate?mbit=${(size * 8) / 20 / 1e6}`)
    const one = { site, token, slug: SLUG }
    ok = await install('paused at 40% and resumed', { ...one, work: path.join(work, 'pause'), pauseAt: 0.4 })
    await post('/reset')
    const killed = { ...one, work: path.join(work, 'kill') }
    ok = ok && (await install('killed', killed, size * 0.75)) && (await install('killed at three quarters and carried on', { ...killed, resume: true }))
    await post('/rate?mbit=0')
  }
  if (ok) {
    sql('kryo_accounts', "UPDATE site_settings SET direct_downloads = 'supporters' WHERE id")
    // kryo.to keeps the setting for a while.
    for (let i = 0; i < 14; i++) {
      const s = await (await fetch(`${site}/api/site`)).json()
      if (s.directDownloads === 'supporters') break
      await sleep(5000)
    }
    ok = run('supporters_only_from_kryo_to', job)
  }
} finally {
  sql('kryo_accounts', `UPDATE feature_flags SET enabled = ${flag[0] === 'true'}, percent = ${Number(flag[1])} WHERE key = 'kdn'; UPDATE site_settings SET direct_downloads = '${mode === 'supporters' ? 'supporters' : 'everyone'}' WHERE id`)
  clear()
  fs.rmSync(work, { recursive: true, force: true })
}
process.exit(ok ? 0 : 1)
