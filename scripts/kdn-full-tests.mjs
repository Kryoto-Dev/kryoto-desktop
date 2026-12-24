// KDN from end to end on this machine alone: made-up games published by Forge's
// code, stored by dl.kryo.to's Worker, listed by kryo.to, and installed, updated,
// broken, verified, repaired and undone by Desktop's code (its real queue and
// library, src-tauri/src/kdn_full.rs). After every step each file of the game is
// compared byte for byte with the folder that was published, the player's own
// files too, and the bytes that came are held against what was new.
//
//   node scripts/kdn-full-tests.mjs --desktop <test exe> --forge <test exe> \
//     [--move <test exe> --seven <7z.exe>] --site <kryo.to checkout, built> --dl <dl.kryo.to checkout> --work <empty folder> \
//     [--only name,name] [--skip name] [--big] [--list]
//
//   --desktop  cargo test --lib --no-run in src-tauri (the test program it names)
//   --forge    cargo test -p kryoto-core --test kdn_e2e --no-run in kryoto-uploader
//   --move     cargo test -p kryoto-jobs --test kdn_move --no-run in kryoto-uploader, and
//   --seven    7-Zip: both only for the `carry` case
//   --big      also the games of a few GB (needs about 40 GB of disk and 12 GB of memory)
//
// It starts kryo.to and dl.kryo.to itself and stops them again. dl.kryo.to runs in
// Miniflare with a stand-in for Mocha's API and storage (dl.kryo.to
// scripts/kdn-local.mjs), so what this does not test is Mocha itself, Cloudflare,
// https and real network speeds. kryo.to runs on databases of its own, made from
// its migrations on the Postgres at 127.0.0.1:5432 (kryo_kdntest_<run>_*) and
// dropped at the end, with connections to any other machine refused
// (kdn-no-way-out.cjs).
import { spawn, spawnSync } from 'node:child_process'
import { createCipheriv, createHash, createPrivateKey, createPublicKey, randomBytes, scryptSync, sign } from 'node:crypto'
import fs from 'node:fs'
import net from 'node:net'
import path from 'node:path'
import readline from 'node:readline'
import { fileURLToPath } from 'node:url'
import { gunzipSync, gzipSync } from 'node:zlib'

const flags = new Set(['big', 'list'])
const opt = {}
for (let i = 2; i < process.argv.length; i++) {
  const name = process.argv[i].replace(/^--/, '')
  opt[name] = flags.has(name) ? true : process.argv[++i]
}
const need = (n) => opt[n] ?? (console.error(`--${n} is missing`), process.exit(2))
const HERE = path.dirname(fileURLToPath(import.meta.url))
const MB = 1 << 20
const RUN = randomBytes(3).toString('hex')
const PREFIX = `kdnfull-${RUN}`
const PG = 'postgresql://postgres:postgres@127.0.0.1:5432'
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const say = (text) => console.log(`${new Date().toISOString().slice(11, 19)}  ${text}`)
const mb = (n) => `${(n / MB).toFixed(n < 10 * MB ? 2 : 0)} MB`

/* ── The made-up games ─────────────────────────────────────── */

/** `size` bytes nothing compresses, the same for the same seed in one run and never another run's. */
function noise(seed, size) {
  const cipher = createCipheriv('aes-128-ctr', createHash('md5').update(`${RUN}:${seed}`).digest(), Buffer.alloc(16))
  return cipher.update(Buffer.alloc(size))
}
/** A long path: the whole of it is far past Windows' old 260 characters. */
const DEEP = Array.from({ length: 22 }, (_, i) => `level ${String(i).padStart(2, '0')} folder`).join('/')

/** Windows takes a path of any length in this form. */
const long = (p) => (process.platform === 'win32' ? path.toNamespacedPath(path.resolve(p)) : p)
function write(dir, files) {
  for (const [rel, body] of Object.entries(files)) {
    const at = long(path.join(dir, rel))
    fs.mkdirSync(path.dirname(at), { recursive: true })
    fs.writeFileSync(at, body)
  }
}

/** Two builds of a small game with every odd file there is. */
function small() {
  const big = noise('big', 40 * MB)
  const patched = Buffer.concat([big.subarray(0, 11 * MB), noise('patch', 300_000), big.subarray(11 * MB + 100_000)])
  const exe = noise('exe', 3 * MB)
  const moved = noise('moved', 12 * MB)
  const v1 = {
    'Game.exe': exe,
    'data/big.pak': big,
    'data/moved.pak': moved,
    'data/old.pak': noise('old', 2 * MB),
    'data/same.pak': noise('same', 5 * MB),
    'only here/gone.bin': noise('gone', 70_000),
    'Ünïcode ñame/日本語 ファイル.txt': `こんにちは ${RUN}`,
    'Дані гри/файл №1.dat': noise('cyr', 900_000),
    'emoji 🎮 (final) [v1] & co.bin': noise('emoji', 90_000),
    'empty.txt': '',
    'data/filled later.bin': '',
    'data/emptied later.bin': noise('emptied', 40_000),
    'Readme.TXT': `read me, one ${RUN}`,
    [`${DEEP}/bottom.bin`]: noise('deep', 300_000),
    'becomes a folder': noise('bf', 20_000),
    'becomes a file/inside.bin': noise('bi', 20_000),
    'text/lines.json': JSON.stringify(Array.from({ length: 20_000 }, (_, i) => ({ id: i, name: `line ${i} ${RUN}` }))),
  }
  const v2 = {
    ...v1,
    'Game.exe': Buffer.concat([exe.subarray(0, 2 * MB), noise('exe2', 4096), exe.subarray(2 * MB + 4096)]),
    'data/big.pak': patched,
    'content/new place/moved.pak': moved,
    'data/new.pak': noise('new', 3 * MB),
    'Дані гри/файл №1.dat': noise('cyr2', 900_000),
    'data/filled later.bin': noise('filled', 60_000),
    'data/emptied later.bin': '',
    'data/new empty.bin': '',
    'README.txt': `read me, two ${RUN}`,
    'becomes a folder/now.bin': noise('bf2', 20_000),
    'becomes a file': noise('bi2', 20_000),
  }
  for (const gone of ['data/moved.pak', 'data/old.pak', 'only here/gone.bin', 'Readme.TXT', 'becomes a folder', 'becomes a file/inside.bin']) delete v2[gone]
  return { v1, v2 }
}

/** What the player has of their own in the game's folder. */
const MINE = { 'my save.dat': 'slot 1', 'only here/player.sav': 'slot 2', 'Ünïcode ñame/my notes.txt': 'notes', 'Saves/日本/säve.sav': 'slot 3' }

function hashOf(file) {
  const h = createHash('sha256')
  const fd = fs.openSync(file, 'r')
  const buf = Buffer.allocUnsafe(4 * MB)
  try {
    for (let n; (n = fs.readSync(fd, buf, 0, buf.length, null)) > 0; ) h.update(buf.subarray(0, n))
  } finally {
    fs.closeSync(fd)
  }
  return h.digest('hex')
}
/** Every file under `root`: its relative path and hash. */
function tree(root) {
  const out = new Map()
  const walk = (dir, rel) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const r = rel ? `${rel}/${e.name}` : e.name
      const at = path.join(dir, e.name)
      if (e.isDirectory()) walk(at, r)
      // The app's own notes about the game and its lock, not the game.
      else if (!/^\.kryoto-(game\.json|release\.json|repair\/lock)(\.tmp)?$/.test(r)) out.set(r, hashOf(at))
    }
  }
  if (fs.existsSync(long(root))) walk(long(root), '')
  return out
}
/** Windows finds a file whatever the case of its name, and keeps the case it had: the same file there. */
const named = (rel) => (process.platform === 'win32' ? rel.toLowerCase() : rel)
const known = new Map()
const source = (dir) => known.get(dir) ?? (known.set(dir, tree(dir)), known.get(dir))

/** The folder holds exactly these builds' files (later ones win) and the player's own. */
function same(dir, builds, mine = {}) {
  const want = new Map()
  for (const b of builds) {
    const { dir: from, take = () => true } = typeof b === 'string' ? { dir: b } : b
    for (const [rel, hash] of source(from)) if (take(rel)) want.set(named(rel), hash)
  }
  for (const [rel, body] of Object.entries(mine)) want.set(named(rel), createHash('sha256').update(body).digest('hex'))
  const have = new Map([...tree(dir)].map(([rel, hash]) => [named(rel), hash]))
  const wrong = []
  for (const [rel, hash] of want) if (have.get(rel) !== hash) wrong.push(`${have.has(rel) ? 'differs' : 'missing'}: ${rel}`)
  for (const rel of have.keys()) if (!want.has(rel)) wrong.push(`extra: ${rel}`)
  if (wrong.length) throw new Error(`${wrong.length} files are not as published:\n    ${wrong.slice(0, 12).join('\n    ')}`)
  return want.size
}
function check(yes, why) {
  if (!yes) throw new Error(why)
}

/* ── The databases, accounts and servers ───────────────────── */

const DATABASES = ['accounts', 'games', 'community', 'requests', 'messaging', 'downloads']
/** This run's databases; `games2` is the second site's (the `carry` case). */
const database = (db) => `kryo_kdntest_${RUN}_${db}`
function psql(name, text) {
  const r = spawnSync('psql', ['-w', '-X', '-q', '-t', '-A', '-v', 'ON_ERROR_STOP=1', `${PG}/${name}`], { input: text, encoding: 'utf8', maxBuffer: 256 * MB })
  if (r.status !== 0) throw new Error(r.stderr)
  return r.stdout.trim()
}
const sql = (db, text) => psql(database(db), text)
function createDatabases() {
  for (const db of [...DATABASES, 'games2']) psql('postgres', `CREATE DATABASE ${database(db)};`)
  for (const games of ['games', 'games2']) {
    const r = spawnSync(process.execPath, [path.join(opt.site, 'scripts/db-migrate.mjs'), '--all'], { cwd: opt.site, env: siteEnv({ games }), encoding: 'utf8', maxBuffer: 64 * MB })
    if (r.status !== 0) throw new Error(`the migrations: ${(r.stdout + r.stderr).slice(-3000)}`)
  }
  // The account Forge's test program signs in with, as scripts/dev-local-db.mjs makes it.
  sql('accounts', `INSERT INTO users (username, display_name, password_hash, email, staff_role, created_at) VALUES ('perktest', 'Perk Test', '${hashed('perktest-local-only')}', 'perktest@localhost', 'owner', now() - interval '9 days');`)
  sql('accounts', "UPDATE feature_flags SET enabled = true, percent = 100 WHERE key = 'kdn'; UPDATE site_settings SET direct_downloads = 'everyone' WHERE id;")
}
function dropDatabases() {
  for (const db of [...DATABASES, 'games2']) psql('postgres', `DROP DATABASE IF EXISTS ${database(db)} WITH (FORCE);`)
}
function hashed(text) {
  const salt = randomBytes(32)
  return `scrypt:${salt.toString('hex')}:${scryptSync(text, salt, 64, { N: 16384, r: 8, p: 1 }).toString('hex')}`
}

let accounts = 0
const password = randomBytes(18).toString('hex')
/** A new account of some days, so it proves no work; kryo.to counts downloads per account and sign-ins per address. */
async function account() {
  const name = `kdnfull${RUN}${++accounts}`
  sql('accounts', `INSERT INTO users (username, display_name, password_hash, email, created_at) VALUES ('${name}', 'KDN test', '${hashed(password)}', '${name}@localhost', now() - interval '9 days');`)
  const login = await fetch(`${SITE}/api/auth/login`, { method: 'POST', headers: { 'content-type': 'application/json', origin: SITE, 'x-client-ip': `203.0.113.${accounts}` }, body: JSON.stringify({ username: name, identifier: name, password }) })
  const token = /kryo_session=([^;]+)/.exec(login.headers.getSetCookie().join('\n'))?.[1]
  if (!token) throw new Error(`sign-in: ${login.status} ${await login.text()}`)
  return token
}

const freePort = () =>
  new Promise((done) => {
    // On every address: another server may hold only the IPv6 half of a port.
    const s = net.createServer().listen(0, () => {
      const { port } = s.address()
      s.close(() => done(port))
    })
  })
let SITE = ''
/** The second site: its own games database, signing seed and wrap key, the same store. */
let SITE2 = ''
const SEED2 = randomBytes(32)
const WRAP2 = randomBytes(32)
let STORE = ''
const children = []
async function serve(name, args, options, ready) {
  const log = path.join(WORK, `${name}.log`)
  const out = fs.openSync(log, 'w')
  const child = spawn(process.execPath, args, { ...options, stdio: ['ignore', out, out] })
  children.push(child)
  for (let i = 0; i < 120; i++) {
    if (child.exitCode !== null) break
    if (await fetch(ready).then((r) => r.ok, () => false)) return child
    await sleep(500)
  }
  throw new Error(`${name} did not start:\n${fs.readFileSync(log, 'utf8').slice(-2000)}`)
}
const store = async (what, body) => {
  const r = await fetch(`${STORE}/_test/${what}`, { method: 'POST', body })
  if (!r.ok) throw new Error(`${what}: ${r.status}`)
}
const stats = async () => (await fetch(`${STORE}/_test/stats`)).json()

/** Publish these builds with Forge's code; what each one sent. Not blocking: a client may be installing meanwhile. */
async function publish(jobs, site = SITE) {
  const child = spawn(FORGE, ['--exact', 'a_list_of_builds_goes_to_kdn', '--nocapture'], {
    env: { ...process.env, KRYO_E2E_BASE: site, KDN_E2E_JOBS: JSON.stringify(jobs) },
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  let said = ''
  for (const s of [child.stdout, child.stderr]) s.setEncoding('utf8').on('data', (d) => (said += d))
  const code = await new Promise((r) => child.once('close', r))
  const sent = [...said.matchAll(/KDN_E2E_JOB=(\{.*\})/g)].map((m) => JSON.parse(m[1]))
  if (code !== 0 || sent.length !== jobs.length) throw new Error(`Forge: ${said.slice(-3000)}`)
  return sent
}
/** One archive release onto KDN on the second site, with `forge /kdn-move`'s code. */
async function move(release, trust) {
  const work = path.join(WORK, `move-${release}`)
  fs.mkdirSync(work, { recursive: true })
  const child = spawn(opt.move, ['--nocapture'], { env: { ...process.env, KDN_TEST_TRUST: trust, KDN_MOVE_TEST: JSON.stringify({ base: SITE2, release, work, seven: opt.seven }) }, stdio: ['ignore', 'pipe', 'pipe'] })
  let said = ''
  for (const s of [child.stdout, child.stderr]) s.setEncoding('utf8').on('data', (d) => (said += d))
  const code = await new Promise((r) => child.once('close', r))
  if (code !== 0) throw new Error(`forge /kdn-move: ${said.slice(-3000)}`)
}
/** The public key of a signing seed, as hex. */
const publicOf = (seed) => createPublicKey(createPrivateKey({ key: Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), seed]), format: 'der', type: 'pkcs8' })).export({ format: 'der', type: 'spki' }).subarray(-32).toString('hex')
const listing = async (slug, token) => (await fetch(`${SITE}/api/games/${slug}/downloads`, { headers: token ? { authorization: `Bearer ${token}` } : {} })).json()

/* ── The app ───────────────────────────────────────────────── */

const apps = []
class App {
  constructor(name, token, library, site = SITE) {
    this.name = name
    this.site = site
    this.token = token
    this.id = `to.kryo.kdntest.${RUN}.${name}`
    this.library = library ?? path.join(WORK, 'apps', name, 'Library')
    this.backups = path.join(WORK, 'apps', name, 'Backups')
    this.trust = ''
    fs.mkdirSync(this.library, { recursive: true })
    fs.mkdirSync(this.backups, { recursive: true })
    apps.push(this)
  }
  static async new(name, library, site) {
    const app = new App(name, await account(), library, site)
    await app.start()
    return app
  }
  async start() {
    const setup = { site: this.site, token: this.token, id: this.id, library: this.library, backups: this.backups }
    this.child = spawn(DESKTOP, ['--ignored', '--exact', 'kdn::full::the_app_does_what_it_is_told', '--nocapture'], { env: { ...process.env, KDN_FULL: JSON.stringify(setup), KDN_FULL_TRUST: this.trust }, stdio: ['pipe', 'pipe', 'pipe'] })
    this.closed = new Promise((r) => this.child.once('close', r))
    this.child.stdin.on('error', () => {})
    this.said = ''
    this.child.stderr.on('data', (d) => (this.said = (this.said + d).slice(-20_000)))
    this.waiting = []
    readline.createInterface({ input: this.child.stdout }).on('line', (l) => {
      if (l.startsWith('@@ ')) this.waiting.shift()?.(JSON.parse(l.slice(3)))
    })
    const ready = await this.next()
    this.data = ready.data
  }
  next() {
    return new Promise((done, failed) => {
      this.waiting.push(done)
      this.closed.then((code) => failed(new Error(`the app ended (${code}): ${this.said.slice(-1500)}`)))
    })
  }
  async ask(step) {
    const answer = this.next()
    this.child.stdin.write(`${JSON.stringify(step)}\n`)
    const a = await answer
    if ('error' in a) throw new Error(`${step.do}: ${a.error}`)
    return a.ok
  }
  async kill() {
    this.child.kill('SIGKILL')
    await this.closed
  }
  async quit() {
    this.child.stdin.end()
    await this.closed
  }
  async row(id) {
    return (await this.ask({ do: 'rows' })).find((r) => r.id === id)
  }
  /** Wait for the row until `when` says so. */
  async until(id, when, what, seconds = 300) {
    const end = Date.now() + seconds * 1000
    for (let row; ; await sleep(40)) {
      row = await this.row(id)
      if (row && when(row)) return row
      if (row && ['failed', 'canceled'].includes(row.status)) throw new Error(`${what}: ${row.status}: ${row.error}`)
      if (Date.now() > end) throw new Error(`${what}: still ${row?.status} after ${seconds} s (${row?.received} of ${row?.total}, ${row?.notice ?? row?.error ?? ''})`)
    }
  }
  installed(id, seconds = 900) {
    return this.until(id, (r) => r.status === 'installed', 'install', seconds)
  }
  /** Wait for it to fail, and say why. */
  async fails(id, seconds = 900) {
    const row = await this.until(id, (r) => ['failed', 'installed'].includes(r.status), 'failure', seconds)
    check(row.status === 'failed', 'it installed, and should have failed')
    return row.error
  }
  async part(id, share) {
    return this.until(id, (r) => r.status === 'downloading' && r.total && r.received >= r.total * share, `${share * 100}%`)
  }
  async paused(id) {
    await this.ask({ do: 'pause', id })
    return this.until(id, (r) => r.status === 'paused', 'pause', 60)
  }
  /** Retry or Resume, as soon as the row takes it: a paused one may still be writing its last pieces. */
  async resume(id) {
    for (let tries = 0; ; tries++) {
      try {
        return await this.ask({ do: 'resume', id })
      } catch (e) {
        if (tries > 50 || !/Wait for the download to stop/.test(e.message)) throw e
        await sleep(200)
      }
    }
  }
  install(slug, more = {}) {
    return this.ask({ do: 'install', slug, title: slug, ...more })
  }
  async game(slug) {
    return (await this.ask({ do: 'library' })).find((g) => g.slug === slug)
  }
  log() {
    const dir = path.join(this.data ?? '', 'logs')
    return this.data && fs.existsSync(dir) ? fs.readdirSync(dir).map((f) => fs.readFileSync(path.join(dir, f), 'utf8')).join('\n') : ''
  }
  /** What its download engine says came over the line, one number per round. */
  line() {
    return [...this.log().matchAll(/kdn: (\d+) bytes in ([\d.]+) s/g)].map((m) => `${mb(Number(m[1]))} in ${m[2]} s`).join(', ')
  }
  folder(slug) {
    return path.join(this.library, slug)
  }
  /** Nothing half done is left beside the games. */
  clean() {
    const left = fs.readdirSync(this.library).filter((n) => /\.installing$/.test(n))
    check(!left.length, `left behind: ${left.join(', ')}`)
  }
}

/* ── The cases ─────────────────────────────────────────────── */

const cases = []
const test = (name, what, run, more = {}) => cases.push({ name, what, run, ...more })
/** What came while `job` ran, in pack bytes. */
async function came(job) {
  const before = await stats()
  await job()
  const after = await stats()
  return after.packBytes - before.packBytes
}
const g = {}
/** A PC with the small game's first build and the player's own files. */
async function withV1(name) {
  const app = await App.new(name)
  await app.installed(await app.install(g.small, { release: '1.0' }))
  write(app.folder(g.small), MINE)
  return app
}

test('first', 'first install: odd names, empty files, deep folders', async () => {
  const app = await App.new('first')
  const bytes = await came(async () => app.installed(await app.install(g.small, { release: '1.0' })))
  const files = same(app.folder(g.small), [g.v1])
  app.clean()
  check(bytes <= g.sent1 * 1.02, `${bytes} bytes came of ${g.sent1}`)
  check((await app.game(g.small)).kdnManifest === g.m1, 'the library does not know the build')
  await app.quit()
  return { files, bytes, needed: g.sent1 }
})

/** What the store took while `job` ran: files, and the bytes of all but manifests. */
async function stored(job) {
  const names = async () => new Map((await (await fetch(`${STORE}/_test/files`)).json()).map((f) => [f.id, f]))
  const before = await names()
  const out = await job()
  const fresh = [...(await names()).values()].filter((f) => !before.has(f.id))
  return { out, manifests: fresh.filter((f) => /^manifests/.test(f.name)).length, others: fresh.filter((f) => !/^manifests/.test(f.name)).map((f) => f.name) }
}
/** kryo.to's scripts/kdn-carry.mjs on one of the databases: what it says, or why it refused. */
function carry(db, ...args) {
  const r = spawnSync(process.execPath, [path.join(opt.site, 'scripts/kdn-carry.mjs'), ...args], { cwd: WORK, env: { ...process.env, GAMES_DATABASE_URL: `${PG}/${database(db)}` }, encoding: 'utf8' })
  return { ok: r.status === 0, said: (r.stdout + r.stderr).trim() }
}
const carried = (db, ...args) => {
  const { ok, said } = carry(db, ...args)
  check(ok, `kdn-carry ${args[0]}: ${said}`)
  return said
}
const rows = (db) => sql(db, "SELECT (SELECT count(*) FROM kdn_packs) || ' ' || (SELECT count(*) FROM kdn_chunks) || ' ' || (SELECT count(*) FROM kdn_store_objects WHERE key LIKE 'packs/%') || ' ' || (SELECT count(*) FROM kdn_uploads);")

test('carry', 'the store carried to a second site with other keys (kdn-carry.mjs), its releases moved there by Forge, installed', async () => {
  const file = path.join(WORK, 'store.kdn.gz')
  const notes = [carried('games', 'export', file).split('\n')[1]]
  // What must not go in.
  const bytes = fs.readFileSync(file)
  const lines = gunzipSync(bytes).toString().split('\n')
  for (const [what, body] of [
    ['cut off', bytes.subarray(0, bytes.length - 40)],
    ['a line less', gzipSync([lines[0], ...lines.slice(2)].join('\n'))],
    ['another file id', gzipSync(lines.join('\n').replace(/"file":"[^"]/, '"file":"X'))],
  ]) {
    fs.writeFileSync(`${file}.bad`, body)
    const { ok, said } = carry('games2', 'import', `${file}.bad`, '--write')
    check(!ok && /checksum|cut off/.test(said), `a file ${what} was taken: ${said}`)
  }
  const noTables = carry('accounts', 'import', file, '--write')
  check(!noTables.ok && /0137_kdn.sql, 0142_kdn_repair.sql, 0143_kdn_store_objects.sql/.test(noTables.said), `a database without KDN's tables: ${noTables.said}`)
  check(!/"(gameKey|wrapped|slug|manifest)"/.test(lines.join('\n')), 'the file says more than the store')

  check(rows('games2') === '0 0 0 0', 'the second site is not empty')
  const dry = carried('games2', 'import', file)
  check(rows('games2') === '0 0 0 0', 'the dry run wrote something')
  const wrote = carried('games2', 'import', file, '--write')
  const what = (said, word) => said.split('\n').find((l) => l.startsWith(word)).slice(word.length)
  check(what(dry, 'would add') === what(wrote, 'added'), `the dry run said ${dry}, then ${wrote}`)
  const all = rows('games2')
  check(/added: 0 packs, 0 chunks, 0 stored files; 0 packs wait/.test(carried('games2', 'import', file, '--write')) && rows('games2') === all, 'a second import changed something')
  notes.push(what(wrote, 'added: '))
  // The sweeper leaves it alone today and half a year from the export, less a day.
  const age = (days) => sql('games2', `UPDATE kdn_uploads SET created_at = created_at - interval '${days} days';`)
  check((await sweep('games2')).deleted === 0, 'the sweeper deleted what was just carried over')
  age(179)
  check((await sweep('games2')).deleted === 0 && rows('games2') === all, 'the sweeper took it before its time')
  age(-179)

  // The releases as they are there: archives in B2, moved by `forge /kdn-move`.
  sql('games2', `INSERT INTO games (slug, title, version) VALUES ('${g.small}', '${g.small}', '1.0');`)
  const release = async (version, dir) => {
    const archive = path.join(WORK, `${version}.7z`)
    const packed = spawnSync(opt.seven, ['a', '-mx0', '-bd', archive, '.'], { cwd: dir, encoding: 'utf8' })
    check(packed.status === 0, `7-Zip: ${packed.stdout}${packed.stderr}`)
    const key = `games/${g.small}/${version}.7z`
    await store(`archive?key=${encodeURIComponent(key)}`, fs.readFileSync(archive))
    const links = JSON.stringify([{ host: 'Kryoto', key, url: '', sha256: hashOf(archive) }])
    return sql('games2', `INSERT INTO game_versions (slug, version, kind, links) VALUES ('${g.small}', '${version}', 'full', '${links}') RETURNING id;`)
  }
  const nothing = async (name, job) => {
    const { out, manifests, others } = await stored(job)
    check(!others.length, `${name} was uploaded again: ${others.join(', ')}`)
    check(manifests === 1, `${name}: ${manifests} manifests stored`)
    return out
  }
  const trust = publicOf(SEED2)
  // The game that only borrows from the other's packs is published first.
  await nothing('the other game', () => publish([{ slug: g.shared, version: '1.0', dir: g.sharedDir }], SITE2))
  const first = await release('1.0', g.v1)
  await nothing('1.0', () => move(first, trust))
  const app = await App.new('carry', null, SITE2)
  const refused = await app.fails(await app.install(g.small, { release: '1.0' }))
  await app.quit()
  app.trust = trust
  await app.start()
  const dir = app.folder(g.small)
  const came1 = await came(async () => app.installed(await app.install(g.small, { release: '1.0' })))
  same(dir, [g.v1])
  write(dir, MINE)
  const second = await release('1.1', g.v2)
  await nothing('1.1', () => move(second, trust))
  sql('games2', `UPDATE games SET version = '1.1' WHERE slug = '${g.small}';`)
  await app.installed(await app.install(g.shared))
  same(app.folder(g.shared), [g.sharedDir])
  // The listing is cached for a moment.
  await app.installed(await app.install(g.small, { release: '1.1' }))
  same(dir, [g.v2], MINE)
  check((await app.ask({ do: 'verify', slug: g.small })).damaged === 0, 'Verify finds damage')
  await app.quit()

  // A later round has only what is new, and leaves what is in use as it is.
  const more = path.join(WORK, 'games', 'later')
  write(more, { 'Game.exe': noise('later', 3 * MB) })
  await publish([{ slug: `${PREFIX}-later`, version: '1.0', dir: more }])
  const used = sql('games2', 'SELECT string_agg(name || refs, chr(44) ORDER BY name) FROM kdn_packs WHERE refs > 0;')
  carried('games', 'export', `${file}.2`, '--after', file)
  const later = carried('games2', 'import', `${file}.2`, '--write')
  check(/added: 1 packs/.test(later), `the later round: ${later}`)
  check(/added: 0 packs, 0 chunks, 0 stored files; 0 packs wait/.test(carried('games2', 'import', file, '--write')), 'the first file adds something to a site that uses it')
  check(used === sql('games2', "SELECT string_agg(name || refs, chr(44) ORDER BY name) FROM kdn_packs WHERE refs > 0;"), 'a pack in use was changed')
  check((await sweep('games2')).deleted === 0, 'the sweeper took something')
  notes.push(`0 bytes uploaded for 3 builds, 2 of them moved by Forge; an app without the new key: ${refused}`)
  return { bytes: came1, needed: g.sent1, note: notes.join(' | ') }
}, { move: true })

test('update', 'an update, Undo, and the update again', async () => {
  const app = await withV1('update')
  const dir = app.folder(g.small)
  const bytes = await came(async () => app.installed(await app.install(g.small)))
  const files = same(dir, [g.v2], MINE)
  app.clean()
  check(bytes <= g.sent2 * 1.35, `${bytes} bytes came, ${g.sent2} were new`)
  await app.ask({ do: 'undo', slug: g.small })
  same(dir, [g.v1], MINE)
  check((await app.game(g.small)).kdnManifest === g.m1, 'after Undo the library is not on the old build')
  await app.installed(await app.install(g.small))
  same(dir, [g.v2], MINE)
  await app.quit()
  return { files, bytes, needed: g.sent2 }
})

test('pause', 'paused at 40% and resumed, and after a restart', async () => {
  const app = await App.new('pause')
  const bytes = await came(async () => {
    await store('rate?mbit=120')
    const id = await app.install(g.small, { release: '1.0' })
    await app.part(id, 0.4)
    await app.paused(id)
    check(!fs.existsSync(app.folder(g.small)), 'the game is there before it is whole')
    await app.resume(id)
    // `total` is what is left to fetch once it carries on.
    await app.part(id, 0.4)
    await app.paused(id)
    await app.quit()
    await app.start()
    check((await app.row(id)).status === 'paused', 'after a restart it is not paused')
    await store('rate?mbit=0')
    await app.resume(id)
    await app.installed(id)
  })
  same(app.folder(g.small), [g.v1])
  app.clean()
  await app.quit()
  return { bytes, needed: g.sent1 }
})

test('kill', 'killed halfway through the first install, started again', async () => {
  const app = await App.new('kill')
  const bytes = await came(async () => {
    // Slow enough that the engine has saved its place (every 10 s) before the kill.
    await store(`rate?mbit=${((g.sent1 * 8) / 1e6 / 24).toFixed(1)}`)
    const id = await app.install(g.small, { release: '1.0' })
    await app.part(id, 0.6)
    await app.kill()
    await store('rate?mbit=0')
    await app.start()
    check((await app.row(id)).status === 'paused', 'after a crash the row is not paused')
    await app.resume(id)
    await app.installed(id)
  })
  same(app.folder(g.small), [g.v1])
  app.clean()
  const line = app.line()
  await app.quit()
  check(bytes < g.sent1 * 1.6, `${bytes} bytes came of ${g.sent1}: a crash threw away too much (${line})`)
  return { bytes, needed: g.sent1, note: `after the crash: ${line}` }
})

test('kill-update', 'killed while an update downloads and while it goes in', async () => {
  const app = await withV1('kill-update')
  const dir = app.folder(g.small)
  await store('rate?mbit=20')
  let id = await app.install(g.small)
  await app.part(id, 0.5)
  await app.kill()
  same(dir, [g.v1], MINE)
  await store('rate?mbit=0')
  await app.start()
  await app.resume(id)
  // As it goes into place: some files are the new build's, some the old one's.
  let mixed = 0
  for (let round = 0; round < 6; round++) {
    await app.until(id, (r) => ['extracting', 'installed'].includes(r.status), 'going in')
    await sleep(round * 4)
    await app.kill()
    await app.start()
    await sleep(700)
    const now = await app.row(id)
    if ((await app.game(g.small)).kdnManifest === g.m2) {
      same(dir, [g.v2], MINE)
      await app.ask({ do: 'undo', slug: g.small })
    } else mixed++
    same(dir, [g.v1], MINE)
    if (now.status === 'installed') id = await app.install(g.small)
    else await app.resume(id)
  }
  await app.installed(id)
  same(dir, [g.v2], MINE)
  app.clean()
  await app.quit()
  return { note: `${mixed} of 6 kills came before the update was in; the old build was whole each time` }
})

test('kill-swap', 'killed in the middle of 4,000 changed files going into the game', async () => {
  const slug = `${PREFIX}-swap`
  const [a, b] = [path.join(WORK, 'games', 'k1'), path.join(WORK, 'games', 'k2')]
  for (const [dir, seed] of [[a, 'one'], [b, 'two']]) {
    write(dir, { 'Game.exe': noise(`swap ${seed}`, MB) })
    for (let i = 0; i < 4000; i++) write(dir, { [`data/${i % 40}/${i}.bin`]: noise(`swap ${seed} ${i}`, 4096) })
  }
  const [, second] = await publish([{ slug, version: '1.0', dir: a }, { slug, version: '1.1', dir: b }])
  const app = await App.new('kill-swap')
  const dir = app.folder(slug)
  await app.installed(await app.install(slug, { release: '1.0' }))
  same(dir, [a])
  write(dir, MINE)
  const id = await app.install(slug)
  const mixes = []
  for (const wait of [0, 50, 150, 300, 500]) {
    // The first file of the new build is in the game: its time is the staged one's.
    const all = [...source(a).keys()].filter((rel) => rel.startsWith('data/0/')).map((rel) => long(path.join(dir, rel)))
    const before = all.map((at) => fs.statSync(at).mtimeMs)
    const going = () => all.some((at, i) => fs.statSync(at, { throwIfNoEntry: false })?.mtimeMs !== before[i])
    for (const end = Date.now() + 60_000; !going() && Date.now() < end; ) await sleep(1)
    await sleep(wait)
    await app.kill()
    const left = tree(dir)
    const [old, now] = [a, b].map((build) => [...source(build)].filter(([rel, hash]) => left.get(rel) === hash).length)
    if (old && now) mixes.push(`${now} new and ${old} old`)
    await app.start()
    if ((await app.game(slug)).kdnManifest === second.manifest) break
    // The app puts thousands of files back as it starts.
    for (const end = Date.now() + 60_000; ; await sleep(1000)) {
      try {
        same(dir, [a], MINE)
        break
      } catch (e) {
        if (Date.now() > end) throw e
      }
    }
    await app.resume(id)
  }
  await app.installed(id)
  same(dir, [b], MINE)
  await app.ask({ do: 'undo', slug })
  same(dir, [a], MINE)
  app.clean()
  await app.quit()
  check(mixes.length > 0, 'no kill came in the middle')
  return { note: `killed with ${mixes.join('; ')} files in the game: the old build was whole again at the next start each time` }
})

const trouble = (name, what, fault, during) =>
  test(name, what, async () => {
    const app = await withV1(name)
    await fault()
    const bytes = await came(async () => {
      const id = await app.install(g.small)
      await during?.(app, id)
      await app.installed(id)
    })
    const { statuses, api } = await stats()
    await store('reset')
    same(app.folder(g.small), [g.v2], MINE)
    app.clean()
    await app.quit()
    return { bytes, needed: g.sent2, note: `storage answered ${JSON.stringify(statuses)}${name === 'api-429' ? `, Mocha's API was asked ${JSON.stringify(api)}` : ''}` }
  })
trouble('net-429', 'an update answered 429 (with Retry-After) four times', () => store('fail?count=4&status=429&retryAfter=1'))
trouble('net-5xx', 'an update answered 503 four times', () => store('fail?count=4&status=503'))
trouble('net-cut', 'an update whose downloads stop halfway, eight times', () => store('cut?count=8'))
trouble('net-wrong', 'an update with a wrong byte in two downloads', () => store('corrupt?count=2'))
trouble('net-list', 'the file list of an update answered 503 twice and cut off once', async () => {
  await store('of?name=manifests')
  await store('fail?count=2&status=503')
  await store('cut?count=1')
})
trouble('net-slow', 'an update on a slow, laggy line', async () => {
  await store('rate?mbit=12')
  await store('delay?ms=400')
})
trouble('net-gone', 'the network is gone for 15 s in an update', () => store('rate?mbit=20'), async (app, id) => {
  await app.part(id, 0.3)
  await store('offline?on=1')
  await sleep(15_000)
  await store('offline?on=0')
  await store('rate?mbit=0')
})
trouble('net-expired', 'every link runs out in the middle of an update', () => store('rate?mbit=20'), async (app, id) => {
  await app.part(id, 0.4)
  await store('clock?ahead=100000')
  await store('rate?mbit=0')
})
trouble('api-429', "Mocha's API answers 429 twice", () => store('failapi?count=2&status=429'))

/** Two minutes as on 24 December 2026: Mocha's API answers 520, then the Worker 500 "internal". */
async function outage() {
  await store('failapi?count=1000000&status=520')
  const asked = async () => Object.values((await stats()).api).reduce((a, b) => a + b, 0)
  const before = await asked()
  for (const end = Date.now() + 60_000; (await asked()) === before && Date.now() < end; ) await sleep(100)
  await sleep(60_000)
  await store('failworker?count=1000000')
  await store('failapi?count=0')
  await sleep(60_000)
  await store('failworker?count=0')
}
test('outage-publish', 'the store gives errors for two minutes while Forge uploads', async () => {
  const slug = `${PREFIX}-outage`
  const dir = path.join(WORK, 'games', 'o1')
  write(dir, { 'Game.exe': noise('outage', 90 * MB), 'data/small.bin': noise('outage small', 1000) })
  const over = outage()
  const [sent] = await publish([{ slug, version: '1.0', dir }]).finally(() => over)
  // Its last step too: one pack is three calls, so the fourth is the manifest's.
  await store('failapi?every=4&status=520')
  write(dir, { 'data/later.bin': noise('outage later', MB) })
  await publish([{ slug, version: '1.1', dir }]).finally(() => store('failapi?count=0'))
  const app = await App.new('outage-publish')
  await app.installed(await app.install(slug))
  same(app.folder(slug), [dir])
  await app.quit()
  return { note: `published in ${sent.seconds.toFixed(0)} s` }
})
test('outage-update', 'the store gives errors for two minutes as an update starts', async () => {
  const app = await withV1('outage-update')
  const over = outage()
  const id = await app.install(g.small)
  await app.installed(id).finally(() => over)
  same(app.folder(g.small), [g.v2], MINE)
  app.clean()
  await app.quit()
})

test('net-dead', 'the storage never answers again: the update fails, the game stays', async () => {
  const app = await withV1('net-dead')
  await store('offline?on=1')
  const id = await app.install(g.small)
  const why = await app.fails(id, 1200)
  same(app.folder(g.small), [g.v1], MINE)
  await store('reset')
  await app.resume(id)
  await app.installed(id)
  same(app.folder(g.small), [g.v2], MINE)
  app.clean()
  await app.quit()
  return { note: why }
})

test('store-damaged', 'a pack is damaged in the store, then whole again', async () => {
  const app = await withV1('store-damaged')
  const pack = sql('games', `SELECT pack FROM kdn_manifest_packs WHERE manifest_id = '${g.m2}' EXCEPT SELECT pack FROM kdn_manifest_packs WHERE manifest_id = '${g.m1}' LIMIT 1;`)
  await store(`damage?name=packs~${pack}&at=5000`)
  const id = await app.install(g.small)
  const why = await app.fails(id)
  same(app.folder(g.small), [g.v1], MINE)
  await sleep(1000)
  const reported = sql('games', `SELECT count(*) FROM kdn_reports WHERE slug = '${g.small}';`)
  await store(`damage?name=packs~${pack}&at=5000`)
  check(reported !== '0', 'kryo.to was not told')
  await app.resume(id)
  await app.installed(id)
  same(app.folder(g.small), [g.v2], MINE)
  sql('games', `DELETE FROM kdn_reports WHERE slug = '${g.small}';`)
  await app.quit()
  return { note: why }
})

test('signature', 'a manifest changed, signed by someone else, or an old one in its place', async () => {
  const app = await withV1('signature')
  const dir = app.folder(g.small)
  const name = `manifests~${g.m2}.kdnm`
  const read = async (n) => Buffer.from(await (await fetch(`${STORE}/_test/file?name=${n}`)).arrayBuffer())
  const real = await read(name)
  const changed = Buffer.from(real)
  changed[changed.length - 100] ^= 1
  // The same payload under a key of our own: a signature that is right, by the wrong hand.
  const pkcs8 = Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), randomBytes(32)])
  const priv = createPrivateKey({ key: pkcs8, format: 'der', type: 'pkcs8' })
  const pub = createPublicKey(priv).export({ format: 'der', type: 'spki' }).subarray(-32)
  const forge = (keyId) => {
    const head = Buffer.concat([real.subarray(0, 5), keyId])
    return Buffer.concat([head, sign(null, Buffer.concat([head, real.subarray(77)]), priv), real.subarray(77)])
  }
  const said = []
  try {
    for (const [what, bytes] of [
      ['changed', changed],
      ['another key', forge(createHash('sha256').update(pub).digest().subarray(0, 8))],
      ["another key under Kryoto's id", forge(real.subarray(5, 13))],
      ['the old manifest', await read(`manifests~${g.m1}.kdnm`)],
      ['cut off', real.subarray(0, real.length >> 1)],
    ]) {
      await store(`replace?name=${name}`, bytes)
      const id = await app.install(g.small)
      said.push(`${what}: ${await app.fails(id)}`)
      same(dir, [g.v1], MINE)
    }
  } finally {
    await store(`replace?name=${name}`, real)
  }
  await app.installed(await app.install(g.small))
  same(dir, [g.v2], MINE)
  await app.quit()
  return { note: said.join(' | ') }
})

test('verify', 'Verify: whole, damaged five ways, repaired from KDN', async () => {
  const app = await withV1('verify')
  const dir = app.folder(g.small)
  const clean = await app.ask({ do: 'verify', slug: g.small })
  check(clean.stage === 'done' && clean.damaged === 0, `a whole game: ${JSON.stringify(clean)}`)
  const fd = fs.openSync(path.join(dir, 'data/big.pak'), 'r+')
  fs.writeSync(fd, Buffer.alloc(1000, 7), 0, 1000, 20 * MB)
  fs.closeSync(fd)
  fs.truncateSync(path.join(dir, 'data/same.pak'), MB)
  fs.appendFileSync(path.join(dir, 'Game.exe'), 'virus')
  fs.rmSync(path.join(dir, 'empty.txt'))
  fs.rmSync(path.join(dir, 'Ünïcode ñame/日本語 ファイル.txt'))
  let fixed
  const bytes = await came(async () => (fixed = await app.ask({ do: 'verify', slug: g.small })))
  same(dir, [g.v1], MINE)
  check(fixed.damaged === 5, `5 files were damaged, ${fixed.damaged} said`)
  check(bytes < 14 * MB, `${bytes} bytes for the repair`)
  check((await app.ask({ do: 'verify', slug: g.small })).damaged === 0, 'still damaged after the repair')
  await app.quit()
  return { bytes, note: '5 files damaged; a repair fetches whole pieces of up to 4 MB' }
})

/** Holds a file open: others may read it (`Read`, as a running game's own program) or not even that (`None`). */
async function hold(file, others) {
  const script = `$f=[IO.File]::Open('${file.replace(/'/g, "''")}','Open','Read','${others}'); 'held'; [Console]::In.ReadLine() | Out-Null; $f.Close()`
  const child = spawn('powershell', ['-NoProfile', '-EncodedCommand', Buffer.from(script, 'utf16le').toString('base64')], { stdio: ['pipe', 'pipe', 'ignore'] })
  const closed = new Promise((r) => child.once('close', r))
  const held = await Promise.race([new Promise((r) => child.stdout.once('data', () => r(true))), closed.then(() => false)])
  check(held, `could not hold ${file}`)
  return async () => {
    child.stdin.end('\n')
    await closed
  }
}

test('in-use', 'a file is in use as the update goes in, and in Verify', async () => {
  const app = await withV1('in-use')
  const dir = app.folder(g.small)
  const said = []
  // Ones the update changes, and one it drops.
  for (const [rel, others] of [['Дані гри/файл №1.dat', 'None'], ['Game.exe', 'Read'], ['data/old.pak', 'Read'], ['Дані гри/файл №1.dat', 'Read']]) {
    const free = await hold(path.join(dir, rel), others)
    let id
    let row
    try {
      id = await app.install(g.small)
      row = await app.until(id, (r) => ['failed', 'installed'].includes(r.status), 'the end')
    } finally {
      await free()
    }
    said.push(`${rel}: ${row.status} ${row.error ?? ''}`)
    if (row.status === 'failed') {
      same(dir, [g.v1], MINE)
      check((await app.game(g.small)).kdnManifest === g.m1, 'the library says the new build is in')
      await app.resume(id)
      await app.installed(id)
    }
    const kept = tree(dir).has(rel) && !source(g.v2).has(rel)
    if (kept) {
      said.push(`${rel} stayed: it was in use when it was to go`)
      fs.rmSync(path.join(dir, rel))
    }
    same(dir, [g.v2], MINE)
    app.clean()
    await app.ask({ do: 'undo', slug: g.small })
    same(dir, [g.v1], MINE)
  }
  const free = await hold(path.join(dir, 'data/same.pak'), 'None')
  const verified = await app.ask({ do: 'verify', slug: g.small }).then((v) => JSON.stringify(v), (e) => e.message)
  await free()
  said.push(`Verify: ${verified}`)
  same(dir, [g.v1], MINE)
  await app.quit()
  return { note: said.join(' | ') }
}, { windows: true })

test('read-only', 'files marked read-only are updated, undone and repaired', async () => {
  const app = await withV1('read-only')
  const dir = app.folder(g.small)
  const lock = () => ['data/big.pak', 'data/old.pak', 'Game.exe'].forEach((r) => fs.existsSync(path.join(dir, r)) && fs.chmodSync(path.join(dir, r), 0o444))
  lock()
  await app.installed(await app.install(g.small))
  same(dir, [g.v2], MINE)
  lock()
  await app.ask({ do: 'undo', slug: g.small })
  same(dir, [g.v1], MINE)
  fs.chmodSync(path.join(dir, 'Game.exe'), 0o666)
  fs.appendFileSync(path.join(dir, 'Game.exe'), 'x')
  fs.chmodSync(path.join(dir, 'Game.exe'), 0o444)
  await app.ask({ do: 'verify', slug: g.small })
  same(dir, [g.v1], MINE)
  await app.quit()
})

const disks = new Set()
/** A small disk of its own, as a folder: diskpart makes and mounts it (an administrator's shell). */
function disk(name, sizeMb) {
  const file = path.join(WORK, `${name}.vhdx`)
  const at = path.join(WORK, `${name}-disk`)
  fs.mkdirSync(at, { recursive: true })
  const part = (lines) => {
    const script = path.join(WORK, `${name}.diskpart`)
    fs.writeFileSync(script, lines.join('\r\n'))
    const r = spawnSync('diskpart', ['/s', script], { encoding: 'utf8' })
    if (r.status !== 0) throw new Error(`diskpart: ${r.stdout}${r.stderr}`)
  }
  const gone = () => {
    disks.delete(gone)
    part([`select vdisk file="${file}"`, 'detach vdisk'])
    fs.rmSync(file, { force: true })
  }
  part([`create vdisk file="${file}" maximum=${sizeMb} type=expandable`])
  part([`select vdisk file="${file}"`, 'attach vdisk'])
  disks.add(gone)
  part([`select vdisk file="${file}"`, 'create partition primary', 'format fs=ntfs quick', `assign mount="${at}"`])
  return { at, gone }
}

test('disk-full', 'no room at the start, and a disk that fills up on the way', async () => {
  const said = []
  const tiny = disk('tiny', 60)
  let app = await App.new('disk-tiny', path.join(tiny.at, 'Library'))
  said.push(await app.fails(await app.install(g.small, { release: '1.0' })))
  check(!fs.existsSync(app.folder(g.small)), 'a game folder without a game')
  await app.quit()
  tiny.gone()

  const full = disk('full', 260)
  app = await App.new('disk-full', path.join(full.at, 'Library'))
  const dir = app.folder(g.small)
  await app.installed(await app.install(g.small, { release: '1.0' }))
  write(dir, MINE)
  // The room the update has, taken away while it downloads.
  await store('rate?mbit=8')
  const id = await app.install(g.small)
  await app.part(id, 0.2)
  const filler = path.join(full.at, 'filler.bin')
  const fd = fs.openSync(filler, 'w')
  for (let size = MB; size >= 512; ) {
    try {
      fs.writeSync(fd, Buffer.alloc(size, 1))
    } catch {
      size >>= 1
    }
  }
  fs.closeSync(fd)
  await store('rate?mbit=0')
  const row = await app.until(id, (r) => ['failed', 'installed'].includes(r.status), 'the end')
  said.push(`${row.status}: ${row.error ?? ''}`)
  if (row.status === 'failed') {
    same(dir, [g.v1], MINE)
    fs.rmSync(filler)
    await app.resume(id)
    await app.installed(id)
  }
  same(dir, [g.v2], MINE)
  await app.quit()
  full.gone()
  return { note: said.join(' | ') }
}, { windows: true })

const without = (...folders) => (rel) => !folders.some((f) => rel.startsWith(`${f}/`))

test('parts', 'DLC and languages as parts: ticked, changed, updated', async () => {
  const app = await App.new('parts')
  const dir = app.folder(g.parts)
  await app.installed(await app.install(g.parts, { release: '1.0', parts: ['dlc:1001'] }))
  same(dir, [{ dir: g.p1, take: without('german', 'polski') }])
  write(dir, MINE)
  // German on, the DLC off: only German comes.
  const bytes = await came(async () => app.installed(await app.ask({ do: 'parts', slug: g.parts, parts: ['lang:german'] })))
  const german = without('dlc one', 'polski')
  same(dir, [{ dir: g.p1, take: german }], MINE)
  check(bytes < 3.3 * MB, `${bytes} bytes for a part of 3 MB`)
  await app.installed(await app.install(g.parts))
  same(dir, [{ dir: g.p2, take: german }], MINE)
  await app.ask({ do: 'undo', slug: g.parts })
  same(dir, [{ dir: g.p1, take: german }], MINE)
  const ok = await app.ask({ do: 'verify', slug: g.parts })
  check(ok.damaged === 0, `Verify after Undo: ${JSON.stringify(ok)}`)
  await app.quit()
  return { bytes, needed: 3 * MB }
})

test('addon', 'an add-on over the game: updated under it, repaired, taken out', async () => {
  const app = await App.new('addon')
  const dir = app.folder(g.parts)
  const base = without('dlc one', 'german', 'polski')
  await app.installed(await app.install(g.parts, { release: '1.0', parts: [] }))
  write(dir, MINE)
  const ids = (await listing(g.parts, app.token)).addons.map((a) => String(a.id))
  const [row] = await app.ask({ do: 'addons', slug: g.parts, ids })
  await app.installed(row)
  same(dir, [{ dir: g.p1, take: base }, g.addon], MINE)
  check((await app.ask({ do: 'verify', slug: g.parts })).damaged === 0, 'the add-on reads as damage')
  // The game's update goes in under it.
  await app.installed(await app.install(g.parts))
  same(dir, [{ dir: g.p2, take: base }, g.addon], MINE)
  await app.ask({ do: 'undo', slug: g.parts })
  same(dir, [{ dir: g.p1, take: base }, g.addon], MINE)
  await app.installed(await app.install(g.parts))
  same(dir, [{ dir: g.p2, take: base }, g.addon], MINE)
  // One file of each damaged.
  for (const rel of ['api.dll', 'data/a.pak']) fs.appendFileSync(path.join(dir, rel), 'x')
  const fixed = await app.ask({ do: 'verify', slug: g.parts })
  check(fixed.damaged === 2, `2 were damaged, ${fixed.damaged} said`)
  same(dir, [{ dir: g.p2, take: base }, g.addon], MINE)
  const [addon] = (await app.game(g.parts)).addons
  await app.ask({ do: 'addonUndo', slug: g.parts, file: addon.file })
  same(dir, [{ dir: g.p2, take: base }], MINE)
  await app.quit()
})

test('two', 'two installs in one app, and the same game on two PCs at once', async () => {
  const [a, b] = [await App.new('two-a'), await App.new('two-b')]
  await store('rate?mbit=400')
  const [x, y, z] = [await a.install(g.small, { release: '1.0' }), await a.install(g.parts, { release: '1.0', parts: [] }), await b.install(g.small)]
  await Promise.all([a.installed(x), b.installed(z)])
  await a.installed(y)
  same(a.folder(g.small), [g.v1])
  same(a.folder(g.parts), [{ dir: g.p1, take: without('dlc one', 'german', 'polski') }])
  same(b.folder(g.small), [g.v2])
  a.clean()
  b.clean()
  await a.quit()
  await b.quit()
})

test('cancel', 'an update cancelled on the way leaves the game alone', async () => {
  const app = await withV1('cancel')
  await store('rate?mbit=20')
  const id = await app.install(g.small)
  await app.part(id, 0.3)
  await app.ask({ do: 'cancel', id })
  await sleep(2500)
  same(app.folder(g.small), [g.v1], MINE)
  app.clean()
  await store('rate?mbit=0')
  await app.installed(await app.install(g.small))
  same(app.folder(g.small), [g.v2], MINE)
  await app.quit()
})

test('archive', 'a game installed from an archive becomes a KDN one', async () => {
  const app = await withV1('archive')
  const dir = app.folder(g.small)
  await app.quit()
  // As the archive engine leaves it: the same entry with nothing of KDN in it.
  const file = path.join(app.data, 'library.json')
  const saved = JSON.parse(fs.readFileSync(file, 'utf8'))
  const games = Array.isArray(saved) ? saved : saved.games
  for (const one of games) for (const k of Object.keys(one)) if (/^kdn/.test(k)) delete one[k]
  games[0].buildSha = 'a'.repeat(64)
  fs.writeFileSync(file, JSON.stringify(saved))
  // Without that list a folder the new build has a file for is not known to be the game's, so it is not taken away.
  fs.rmSync(path.join(dir, 'becomes a file'), { recursive: true })
  await app.start()
  const bytes = await came(async () => app.installed(await app.install(g.small)))
  // An archive has no list of what it put there, so what the new build dropped may stay, as with an archive's update.
  const have = tree(dir)
  const extra = [...source(g.v1).keys()].filter((r) => !source(g.v2).has(r) && have.has(r))
  same(dir, [{ dir: g.v1, take: (r) => extra.includes(r) }, g.v2], MINE)
  check((await app.game(g.small)).kdnManifest === g.m2, 'it is not a KDN game')
  check((await app.ask({ do: 'verify', slug: g.small })).damaged === 0, 'Verify finds damage')
  await app.ask({ do: 'undo', slug: g.small })
  same(dir, [{ dir: g.v1, take: (r) => r !== 'becomes a file/inside.bin' }], MINE)
  await app.quit()
  return { bytes, needed: g.sent2, note: extra.length ? `left from the archive: ${extra.join(', ')}` : '' }
})

test('replaced', 'a new build is published while the old one installs', async () => {
  const slug = `${PREFIX}-replaced`
  const [a, b] = [path.join(WORK, 'games', 'r1'), path.join(WORK, 'games', 'r2')]
  write(a, { 'Game.exe': noise('ra', 60 * MB), 'data/a.pak': noise('rb', 60 * MB) })
  write(b, { 'Game.exe': noise('ra', 60 * MB), 'data/a.pak': noise('rc', 60 * MB) })
  await publish([{ slug, version: '1.0', dir: a }])
  const app = await App.new('replaced')
  await store('rate?mbit=60')
  const id = await app.install(slug)
  await app.part(id, 0.2)
  await publish([{ slug, version: '1.1', dir: b }])
  // The links it holds run out as well, so it has to ask kryo.to again.
  await store('clock?ahead=100000')
  await store('rate?mbit=0')
  await app.installed(id)
  const { kdnManifest, version } = await app.game(slug)
  const old = kdnManifest !== (await listing(slug, app.token)).releases.find((r) => r.primary).kdn.manifestId
  same(app.folder(slug), [old ? a : b])
  app.clean()
  await app.quit()
  return { note: `it ended on ${old ? 'the old' : 'the new'} build, shown as ${version}` }
})

test('sweeper', 'old packs are swept while a client still installs the old build', async () => {
  const slug = `${PREFIX}-swept`
  const [a, b] = [path.join(WORK, 'games', 's1'), path.join(WORK, 'games', 's2')]
  write(a, { 'Game.exe': noise('sa', 50 * MB), 'data/a.pak': noise('sb', 100 * MB) })
  write(b, { 'Game.exe': noise('sa', 50 * MB), 'data/a.pak': noise('sc', 100 * MB) })
  const [first] = await publish([{ slug, version: '1.0', dir: a }])
  const app = await App.new('swept')
  await store('rate?mbit=30')
  const id = await app.install(slug)
  await app.part(id, 0.1)
  // The release is taken away and published anew: the first build is nobody's now.
  sql('games', `UPDATE kdn_manifests SET version_id = NULL, created_at = now() WHERE id = '${first.manifest}';`)
  const [second] = await publish([{ slug, version: '1.1', dir: b }])
  const soon = await sweep()
  check(soon.deleted === 0, 'the sweeper took a build that was replaced a moment ago')
  // Thirty-one days later, with the install still going.
  sql('games', `UPDATE kdn_manifests SET created_at = now() - interval '31 days' WHERE id = '${first.manifest}';`)
  const later = await sweep()
  check(later.deleted > 0, 'the sweeper took nothing')
  await store('rate?mbit=0')
  const row = await app.until(id, (r) => ['failed', 'installed'].includes(r.status), 'the end')
  let note = `the first sweep took ${soon.deleted}, a month later ${later.deleted}; then the install ${row.status}: ${row.error ?? ''}`
  if (row.status === 'failed') {
    await app.resume(id)
    await app.installed(id)
    note += ' | Retry installed the new build'
  }
  same(app.folder(slug), [(await app.game(slug)).kdnManifest === second.manifest ? b : a])
  app.clean()
  await app.quit()
  return { note }
})

/** One round of kryo.to's own sweeper, on this run's database. */
async function sweep(games = 'games') {
  const file = path.join(opt.site, 'scripts', `.kdn-sweep-${RUN}.mts`)
  fs.writeFileSync(file, "const { sweepKdn } = await import('../lib/kdn/sweeper')\nconsole.log('SWEPT ' + JSON.stringify(await sweepKdn()))\nprocess.exit(0)\n")
  try {
    const r = spawnSync(process.execPath, [path.join(opt.site, 'node_modules/tsx/dist/cli.mjs'), '--conditions=react-server', file], { cwd: opt.site, env: siteEnv({ games }), encoding: 'utf8', timeout: 300_000 })
    const said = /SWEPT (\{.*\})/.exec(r.stdout)
    if (!said) throw new Error(`the sweeper: ${r.stdout}${r.stderr}`)
    return JSON.parse(said[1])
  } finally {
    fs.rmSync(file, { force: true })
  }
}

test('many', 'a game of 3 GB in 12,000 files: install, kill, update, Undo, Verify', async () => {
  const slug = `${PREFIX}-many`
  const [a, b] = [path.join(WORK, 'games', 'm1'), path.join(WORK, 'games', 'm2')]
  write(a, { 'Game.exe': noise('many one', 5 * MB) })
  write(b, { 'Game.exe': noise('many two', 5 * MB) })
  for (let i = 0; i < 12_000; i++) {
    const rel = `content/${i % 97}/${i % 13}/file ${i}.bin`
    const size = 20_000 + ((i * 7919) % 480_000)
    const body = noise(`many${i}`, size)
    write(a, { [rel]: body })
    // One in fifty changes, one in two hundred goes, one in two hundred moves.
    if (i % 200 === 7) continue
    if (i % 200 === 9) write(b, { [`moved/${i}.bin`]: body })
    else write(b, { [rel]: i % 50 === 3 ? noise(`many2${i}`, size) : body })
  }
  return bigGame(slug, a, b)
}, { big: true })

test('huge', 'a game of two files of 1.5 GB: install, kill, update, Undo, Verify', async () => {
  const slug = `${PREFIX}-huge`
  const [a, b] = [path.join(WORK, 'games', 'h1'), path.join(WORK, 'games', 'h2')]
  for (const n of [1, 2]) {
    const body = noise(`huge${n}`, 1536 * MB)
    write(a, { [`pak${n}.dat`]: body })
    // Bytes put in near the front, so everything behind them has moved.
    if (n === 1) write(b, { 'pak1.dat': Buffer.concat([body.subarray(0, 100 * MB), noise('put in', 1_234_567), body.subarray(100 * MB)]) })
    else write(b, { 'pak2.dat': Buffer.concat([body.subarray(0, 700 * MB), noise('changed', 5 * MB), body.subarray(705 * MB)]) })
  }
  return bigGame(slug, a, b)
}, { big: true })

async function bigGame(slug, a, b) {
  const [first, second] = await publish([{ slug, version: '1.0', dir: a }, { slug, version: '1.1', dir: b }])
  const app = await App.new(slug.split('-').at(-1))
  const dir = app.folder(slug)
  const timed = async (job) => {
    const started = Date.now()
    const out = await job()
    return [out, (Date.now() - started) / 1000]
  }
  const [bytes, install] = await timed(() =>
    came(async () => {
      await store('rate?mbit=1200')
      const id = await app.install(slug, { release: '1.0' })
      await app.part(id, 0.5)
      await app.kill()
      await store('rate?mbit=0')
      await app.start()
      await app.resume(id)
      await app.installed(id)
    }),
  )
  const files = same(dir, [a])
  write(dir, MINE)
  const [more, update] = await timed(() => came(async () => app.installed(await app.install(slug))))
  same(dir, [b], MINE)
  // And again, killed as the files go into place: a mix of both builds is never what is left.
  await app.ask({ do: 'undo', slug })
  let inside = 0
  let id = await app.install(slug)
  const arrived = [...source(b).keys()].filter((rel) => !source(a).has(rel)).map((rel) => long(path.join(dir, rel)))
  for (const wait of [0, 40, 200]) {
    // The first file only the new build has is there: the files are going in now.
    for (const end = Date.now() + 120_000; arrived.length && !arrived.some((at) => fs.existsSync(at)) && Date.now() < end; ) await sleep(2)
    await sleep(wait)
    await app.kill()
    const left = tree(dir)
    const [old, now] = [a, b].map((build) => [...source(build)].filter(([rel, hash]) => left.get(rel) === hash).length)
    if (old < source(a).size && now < source(b).size) inside++
    await app.start()
    await sleep(1500)
    if ((await app.game(slug)).kdnManifest === second.manifest) {
      same(dir, [b], MINE)
      break
    }
    same(dir, [a], MINE)
    await app.resume(id)
  }
  await app.installed(id)
  same(dir, [b], MINE)
  const [, undo] = await timed(() => app.ask({ do: 'undo', slug }))
  same(dir, [a], MINE)
  const [found, verify] = await timed(() => app.ask({ do: 'verify', slug }))
  check(found.damaged === 0, 'Verify finds damage')
  app.clean()
  await app.quit()
  fs.rmSync(long(path.join(WORK, 'apps', app.name)), { recursive: true, force: true })
  return {
    files,
    bytes: more,
    needed: second.sent,
    note: `${inside} kills left a mix of both builds, put right at the next start; first install ${mb(bytes)} of ${mb(first.sent)} with a kill in the middle, ${install.toFixed(0)} s; update ${update.toFixed(1)} s, Undo ${undo.toFixed(1)} s, Verify ${verify.toFixed(1)} s; Forge sent ${mb(first.sent)} in ${first.seconds.toFixed(0)} s and ${mb(second.sent)} in ${second.seconds.toFixed(0)} s`,
  }
}

/* ── The run ───────────────────────────────────────────────── */

if (opt.list) {
  for (const c of cases) console.log(`${c.name.padEnd(14)} ${c.what}${c.big ? ' (--big)' : ''}`)
  process.exit(0)
}
const only = opt.only?.split(',')
const skip = opt.skip?.split(',') ?? []
const chosen = cases.filter((c) => {
  if (skip.includes(c.name) || (only && !only.includes(c.name))) return false
  if (c.big && !opt.big && !only) return false
  if (c.move && !(opt.move && opt.seven)) return say(`not run: ${c.name} (needs --move and --seven)`)
  if (c.windows && process.platform !== 'win32') return say(`not run: ${c.name} (Windows only)`)
  return true
})
const [DESKTOP, FORGE, WORK] = [path.resolve(need('desktop')), path.resolve(need('forge')), path.resolve(need('work'))]
for (const n of ['site', 'dl']) opt[n] = path.resolve(need(n))
if (opt.move) opt.move = path.resolve(opt.move)
if (fs.existsSync(WORK) && fs.readdirSync(WORK).length) throw new Error(`${WORK} is not empty`)
fs.mkdirSync(WORK, { recursive: true })

const NO_WAY_OUT = path.join(WORK, 'tried-to-leave.txt')
function siteEnv({ games = 'games', ...more } = {}) {
  const env = {
    ...process.env,
    NODE_ENV: 'production',
    DATABASE_SSL: 'disable',
    PG_POOL_MAX: '4',
    REDIS_URL: '',
    JOBS_DISABLED: '1',
    KRYO_SCHEDULER: 'off',
    KDN_STORE: 'mocha',
    KDN_DEV_KEYS: '1',
    DL_BASE_URL: STORE,
    DL_UPLOAD_API_KEY: 'local-fake',
    LINK_SIGNING_SECRET: 'local-only-not-production',
    TWO_FACTOR_KEY: Buffer.alloc(32, 7).toString('base64'),
    KDN_NO_WAY_OUT: NO_WAY_OUT,
    NODE_OPTIONS: `--require "${path.join(HERE, 'kdn-no-way-out.cjs').replaceAll('\\', '/')}"`,
  }
  for (const db of DATABASES) env[`${db.toUpperCase()}_DATABASE_URL`] = `${PG}/${database(db === 'games' ? games : db)}`
  return { ...env, ...more }
}
if (fs.existsSync(path.join(opt.site, '.env.local'))) throw new Error('that kryo.to checkout has an .env.local, which may be production: use a worktree without one')

const results = []
let bad = 0
try {
  const [dlPort, sitePort, sitePort2] = [await freePort(), await freePort(), await freePort()]
  STORE = `http://127.0.0.1:${dlPort}`
  SITE = `http://127.0.0.1:${sitePort}`
  SITE2 = `http://127.0.0.1:${sitePort2}`
  createDatabases()
  await serve('dl', [path.join(opt.dl, 'scripts/kdn-local.mjs'), '--port', String(dlPort)], { cwd: opt.dl }, `${STORE}/health`)
  const next = (port) => [path.join(opt.site, 'node_modules/next/dist/bin/next'), 'start', '-p', String(port), '-H', '127.0.0.1']
  await serve('site', next(sitePort), { cwd: opt.site, env: siteEnv() }, `${SITE}/api/site`)
  const other = { games: 'games2', KDN_SIGNING_SEED: SEED2.toString('hex'), KDN_KEY_WRAP: WRAP2.toString('hex') }
  if (chosen.some((c) => c.name.startsWith('carry'))) await serve('site2', next(sitePort2), { cwd: opt.site, env: siteEnv(other) }, `${SITE2}/api/site`)

  const games = path.join(WORK, 'games')
  const { v1, v2 } = small()
  Object.assign(g, { small: `${PREFIX}-small`, parts: `${PREFIX}-parts`, shared: `${PREFIX}-shared`, sharedDir: path.join(games, 'shared') })
  for (const n of ['v1', 'v2', 'p1', 'p2', 'addon']) g[n] = path.join(games, n)
  write(g.v1, v1)
  write(g.v2, v2)
  // Another game with one file of the first: it reads that one from the first game's packs.
  write(g.sharedDir, { 'Other.exe': noise('other', 2 * MB), 'engine.pak': v1['data/big.pak'] })
  const p1 = { 'Game.exe': noise('p exe', 3 * MB), 'api.dll': noise('p api', 300_000), 'data/a.pak': noise('p a', 4 * MB), 'dlc one/ost ♪.pak': noise('p dlc', 2 * MB), 'german/voice.pak': noise('p de', 3 * MB), 'polski/głos.pak': noise('p pl', MB) }
  write(g.p1, p1)
  write(g.p2, { ...p1, 'api.dll': noise('p api 2', 310_000), 'data/a.pak': noise('p a 2', 4 * MB), 'data/new.pak': noise('p new', 100_000), 'german/voice.pak': noise('p de 2', 3 * MB) })
  write(g.addon, { 'api.dll': noise('add api', 200_000), 'online/fix ü.dll': noise('add fix', 100_000), 'data/new.pak': noise('add new', 50_000) })
  const parts = [
    { id: 'dlc:1001', name: 'Soundtrack', default: true, folder: 'dlc one' },
    { id: 'lang:german', name: 'German', default: false, folder: 'german' },
    { id: 'lang:polish', name: 'Polski', default: false, folder: 'polski' },
  ]
  const sent = await publish([
    { slug: g.small, version: '1.0', dir: g.v1 },
    { slug: g.small, version: '1.1', dir: g.v2 },
    { slug: g.parts, version: '1.0', dir: g.p1, parts },
    { slug: g.parts, version: '1.1', dir: g.p2, parts },
    { slug: g.parts, version: 'a1', dir: g.addon, addon: 'Online' },
    { slug: g.shared, version: '1.0', dir: g.sharedDir },
  ])
  for (const s of sent) say(`Forge: ${s.slug} ${s.version}: ${s.files} files, ${mb(s.bytes)}, ${mb(s.sent)} sent in ${s.packs} packs, ${s.seconds.toFixed(1)} s`)
  Object.assign(g, { m1: sent[0].manifest, m2: sent[1].manifest, sent1: sent[0].sent, sent2: sent[1].sent })

  for (const c of chosen) {
    const started = Date.now()
    const before = apps.length
    await store('reset')
    let r
    try {
      r = { ok: true, ...(await c.run()) }
    } catch (e) {
      bad++
      r = { ok: false, note: e.message }
      for (const app of apps.slice(before)) {
        const lines = app.log().split('\n').filter((l) => /error|warn/i.test(l))
        r.note += `\n    ${app.name}'s log: ${lines.slice(-6).join('\n      ')}`
        await app.kill().catch(() => {})
      }
      for (const gone of [...disks]) gone()
    }
    r.seconds = (Date.now() - started) / 1000
    results.push({ ...c, ...r })
    const size = r.bytes === undefined ? '' : `, ${mb(r.bytes)} came${r.needed ? ` for ${mb(r.needed)} that were new` : ''}`
    say(`${r.ok ? 'ok    ' : 'FAILED'} ${c.name}: ${c.what}${size}, ${r.seconds.toFixed(0)} s${r.note ? `\n          ${r.note}` : ''}`)
  }
  const { refused } = await stats()
  const left = fs.existsSync(NO_WAY_OUT) ? [...new Set(fs.readFileSync(NO_WAY_OUT, 'utf8').trim().split('\n'))] : []
  say(`tried to leave this machine: dl.kryo.to ${refused.length ? refused.join(', ') : 'nothing'}; kryo.to ${left.length ? left.join(', ') : 'nothing'}`)
} catch (e) {
  bad++
  say(`stopped: ${e.message}`)
} finally {
  for (const app of apps) if (app.child && app.child.exitCode === null && app.child.signalCode === null) await app.kill().catch(() => {})
  for (const gone of [...disks]) gone()
  for (const c of children) {
    const ended = new Promise((r) => (c.exitCode !== null || c.signalCode !== null ? r() : c.once('close', r)))
    c.kill()
    await ended
  }
  dropDatabases()
  for (const app of apps) if (app.data && path.basename(app.data).startsWith('to.kryo.kdntest.')) fs.rmSync(app.data, { recursive: true, force: true })
  if (!bad) fs.rmSync(long(WORK), { recursive: true, force: true })
}
say(`${results.filter((r) => r.ok).length} of ${chosen.length} passed${bad ? `; what was left is in ${WORK}` : ''}`)
process.exit(bad ? 1 : 0)
