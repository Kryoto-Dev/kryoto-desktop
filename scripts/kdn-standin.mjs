// A local stand-in for KDN's storage (Mocha) and for the bit of kryo.to that
// hands Desktop a release's manifest, so KDN installs are testable end to end
// with nothing leaving this PC. Same idea as Forge's scripts/fake-filehost.mjs:
// files on disk, ranged GETs, /stats, and hooks that break things on purpose.
//
//   ROOT=D:\kryo-run\kdn-store PORT=4710 node scripts/kdn-standin.mjs
//
// ROOT is a kryoto-depot FolderStore (chunks/, packs/, manifests/), filled by
//   cargo run --example publish -- <game folder> <ROOT> <slug> [version]
// which also writes ROOT/releases/<slug>.json (what the listing returns).
//
// Desktop (debug builds) uses it with KRYOTO_DEV_DOWNLOAD_HOST=127.0.0.1:4710,
// and kryo.to with KDN_STORE=standin (lib/kdn/store.ts):
//   GET /api/games/<slug>/downloads   the listing, with `format: "depot"` and `kdn.manifestId`
//   POST /api/games/<slug>/kdn        access to it, as kryo.to answers a signed-in app:
//                                     the manifest's address, the game key, the store, a token
//   POST /api/games/<slug>/kdn/objects  links to its objects, {release, manifestId, grant, keys} -> {urls, expiresAt}
//   GET /kdn/<key>                    a stored object, Range honoured (206); HEAD for its size
//   PUT /kdn/<key>                    store a chunk, pack or manifest (what Forge's upload
//                                     addresses and kryo.to's manifest write point at)
//   DELETE /kdn/<key>                 delete one (kryo.to's sweeper)
//   GET /stats                        requests and bytes per key kind
//   POST /fail-next?n=3               the next n object GETs answer 503
//   POST /cut-next?n=1                the next n object GETs stop halfway
//   POST /corrupt-next?n=1            the next n object GETs have one byte flipped
//   POST /delay?ms=200                every object GET waits this long first
//   POST /rate?mbit=100               all answers together no faster than this (0: no limit)
//   GET /files/<name>                 an archive from ROOT/archives, for the benchmark
//   POST /reset                       stats and hooks back to nothing (the rate stays)
//
// LINKS=1 answers as Mocha does: no store and no token, and an object only by a
// link of its own that has not ended (LINK_SECONDS, 6 hours unless said).
//
// MEMORY=1 serves from memory: every object and archive is read once at the
// start, so a benchmark's downloads do not read from the disk they write to.
import http from 'node:http'
import fs from 'node:fs'
import path from 'node:path'

const PORT = Number(process.env.PORT || 4710)
const ROOT = path.resolve(process.env.ROOT || 'kdn-store')
fs.mkdirSync(ROOT, { recursive: true })

const LINKS = process.env.LINKS === '1'
const LINK_SECONDS = Number(process.env.LINK_SECONDS || 6 * 3600)
/** An object's own address, good until it ends. */
const linkTo = (base, key) => `${base}/kdn/${key}?until=${Date.now() + LINK_SECONDS * 1000}`

const fresh = () => ({ asks: 0, ended: 0, requests: 0, bytes: 0, sent: 0, byKind: {}, failed: 0, cut: 0, corrupted: 0, ranges: [] })
let stats = fresh()

const memory = new Map()
if (process.env.MEMORY === '1') {
  for (const dir of ['chunks', 'packs', 'manifests', 'archives']) {
    const from = path.join(ROOT, dir)
    if (!fs.existsSync(from)) continue
    for (const e of fs.readdirSync(from, { recursive: true, withFileTypes: true })) {
      if (!e.isFile()) continue
      const file = path.join(e.parentPath, e.name)
      // Read in pieces: readFileSync stops at 2 GB.
      const size = fs.statSync(file).size
      const body = Buffer.allocUnsafe(size)
      const fd = fs.openSync(file, 'r')
      for (let at = 0; at < size; ) at += fs.readSync(fd, body, at, Math.min(1 << 26, size - at), at)
      fs.closeSync(fd)
      memory.set(file, body)
    }
  }
}

const SLICE = 64 * 1024
// The line all connections share: each slice takes the next free moment on it,
// so they get equal turns. Up to 20 ms is caught up on, no more: a stretch in
// which nobody could take more is lost, as it is on a real line.
let bytesPerMs = Number(process.env.MBIT || 0) * 125
let free = 0
async function turnOnTheLine(bytes) {
  if (!bytesPerMs) return
  const now = performance.now()
  const start = Math.max(free, now - 20)
  free = start + bytes / bytesPerMs
  if (free - now > 1) await new Promise((r) => setTimeout(r, free - now))
}

async function send(res, file, start, end) {
  const kept = memory.get(file)
  const fd = kept ? null : fs.openSync(file, 'r')
  try {
    for (let at = start; at <= end && !res.destroyed; at += SLICE) {
      const len = Math.min(SLICE, end - at + 1)
      let body
      if (kept) body = kept.subarray(at, at + len)
      else fs.readSync(fd, (body = Buffer.alloc(len)), 0, len, at)
      await turnOnTheLine(len)
      stats.sent += len
      if (!res.write(body)) await new Promise((r) => { const go = () => { res.off('drain', go); res.off('close', go); r() }; res.once('drain', go); res.once('close', go) })
    }
  } finally {
    if (fd !== null) fs.closeSync(fd)
  }
  res.end()
}

const hooks = { fail: 0, cut: 0, corrupt: 0, delay: 0 }

function json(res, code, body) {
  res.writeHead(code, { 'content-type': 'application/json' })
  res.end(JSON.stringify(body))
}

/** A store key, kept inside ROOT whatever the request says. */
function fileFor(key) {
  if (!/^(chunks\/[0-9a-f]{2}\/[0-9a-f]{64}|packs\/[0-9a-f]{64}|manifests\/[0-9a-f]{64}\.kdnm)$/.test(key)) return null
  return path.join(ROOT, ...key.split('/'))
}

function released(slug) {
  const file = path.join(ROOT, 'releases', `${slug.replace(/[^a-z0-9-]/gi, '')}.json`)
  return fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : null
}

/** What kryo.to's public listing says about a KDN release: only its manifest's id (nothing secret). */
function listing(slug) {
  const rel = released(slug)
  if (!rel) return null
  const release = {
    id: String(rel.release),
    version: rel.version,
    primary: true,
    format: 'depot',
    download_size: rel.downloadSize,
    // The build's id, as an archive's checksum is: how an install knows it is out of date.
    hashes: [{ sha256: rel.manifestId, kdn: true }],
    links: [],
    kdn: { manifestId: rel.manifestId, installSize: rel.installSize, downloadSize: rel.downloadSize, parts: rel.parts ?? [] },
  }
  return { title: rel.title ?? slug, version: rel.version, releases: [release], hashes: release.hashes, links: [] }
}

/** What kryo.to's POST /api/games/<slug>/kdn gives a signed-in app. */
function access(slug, base) {
  const rel = released(slug)
  if (!rel) return null
  return {
    release: String(rel.release),
    manifestId: rel.manifestId,
    manifest: linkTo(base, `manifests/${rel.manifestId}.kdnm`),
    objects: `/api/games/${slug}/kdn/objects`,
    batch: 200,
    store: LINKS ? null : `${base}/kdn/`,
    gameKey: rel.gameKey,
    // kryo.to sends a short-lived token the store checks. The stand-in takes any.
    token: LINKS ? null : 'standin',
    // Must come back with every ask for links.
    grant: `grant-${rel.manifestId}`,
    expiresAt: new Date(Date.now() + 6 * 3600_000).toISOString(),
  }
}

/** A whole request body. */
function bodyOf(req) {
  return new Promise((resolve, reject) => {
    const parts = []
    req.on('data', (c) => parts.push(c))
    req.on('end', () => resolve(Buffer.concat(parts)))
    req.on('error', reject)
  })
}

http
  .createServer(async (req, res) => {
    const url = new URL(req.url, `http://127.0.0.1:${PORT}`)
    const base = `http://${req.headers.host}`
    if (req.method === 'GET' && url.pathname === '/stats') return json(res, 200, stats)
    if (req.method === 'POST' && url.pathname === '/reset') {
      stats = fresh()
      Object.assign(hooks, { fail: 0, cut: 0, corrupt: 0, delay: 0 })
      return json(res, 200, { ok: true })
    }
    for (const [route, hook] of [['/fail-next', 'fail'], ['/cut-next', 'cut'], ['/corrupt-next', 'corrupt']]) {
      if (req.method === 'POST' && url.pathname === route) {
        hooks[hook] = Number(url.searchParams.get('n') || 1)
        return json(res, 200, hooks)
      }
    }
    if (req.method === 'POST' && url.pathname === '/delay') {
      hooks.delay = Number(url.searchParams.get('ms') || 0)
      return json(res, 200, hooks)
    }
    if (req.method === 'POST' && url.pathname === '/rate') {
      bytesPerMs = Number(url.searchParams.get('mbit') || 0) * 125
      free = 0
      return json(res, 200, { mbit: bytesPerMs / 125 })
    }
    const game = /^\/api\/games\/([^/]+)\/downloads$/.exec(url.pathname)
    if (req.method === 'GET' && game) {
      const body = listing(decodeURIComponent(game[1]))
      return body ? json(res, 200, body) : json(res, 404, { error: 'not_found' })
    }
    const kdnAccess = /^\/api\/games\/([^/]+)\/kdn$/.exec(url.pathname)
    if (req.method === 'POST' && kdnAccess) {
      const body = access(decodeURIComponent(kdnAccess[1]), base)
      return body ? json(res, 200, body) : json(res, 409, { error: 'not_kdn' })
    }
    const objects = /^\/api\/games\/([^/]+)\/kdn\/objects$/.exec(url.pathname)
    if (req.method === 'POST' && objects) {
      const { release, manifestId, grant, keys } = JSON.parse(String(await bodyOf(req)) || '{}')
      const rel = released(decodeURIComponent(objects[1]))
      if (!rel || String(rel.release) !== String(release)) return json(res, 409, { error: 'not_kdn' })
      if (rel.manifestId !== manifestId) return json(res, 409, { error: 'manifest_changed' })
      if (grant !== `grant-${rel.manifestId}`) return json(res, 403, { error: 'no_grant' })
      if (!Array.isArray(keys) || !keys.length || keys.length > 200) return json(res, 400, { error: 'bad_keys' })
      const strange = keys.filter((k) => !fileFor(k))
      if (strange.length) return json(res, 400, { error: 'not_in_release', keys: strange })
      stats.asks++
      return json(res, 200, { urls: Object.fromEntries(keys.map((k) => [k, linkTo(base, k)])), expiresAt: new Date(Date.now() + LINK_SECONDS * 1000).toISOString() })
    }
    if ((req.method === 'PUT' || req.method === 'DELETE') && url.pathname.startsWith('/kdn/')) {
      const key = url.pathname.slice('/kdn/'.length)
      const file = fileFor(key)
      if (!file) return json(res, 400, { error: 'bad_key', key })
      if (req.method === 'DELETE') {
        fs.rmSync(file, { force: true })
        memory.delete(file)
        return json(res, 200, { ok: true })
      }
      const body = await bodyOf(req)
      if (hooks.fail > 0) {
        hooks.fail--
        stats.failed++
        return json(res, 503, { error: 'busy' })
      }
      // Whole or not at all, as the real store: a half-written object never has its name.
      fs.mkdirSync(path.dirname(file), { recursive: true })
      const tmp = `${file}.${process.pid}.${Math.random().toString(36).slice(2)}.tmp`
      fs.writeFileSync(tmp, body)
      fs.renameSync(tmp, file)
      stats.puts = (stats.puts ?? 0) + 1
      stats.putBytes = (stats.putBytes ?? 0) + body.length
      return json(res, 200, { ok: true, key, bytes: body.length })
    }
    const archive = /^\/files\/([\w.-]+)$/.exec(url.pathname)
    if ((req.method === 'GET' || req.method === 'HEAD') && (archive || url.pathname.startsWith('/kdn/'))) {
      const key = archive ? `archives/${archive[1]}` : url.pathname.slice('/kdn/'.length)
      const file = archive ? path.join(ROOT, 'archives', archive[1]) : fileFor(key)
      if (LINKS && !archive && req.method === 'GET' && (!(Number(url.searchParams.get('until')) > Date.now()) || req.headers.authorization)) {
        stats.ended++
        return json(res, 403, { error: 'AccessDenied' })
      }
      if (!file || !fs.existsSync(file)) return json(res, 404, { error: 'not_found', key })
      if (hooks.delay) await new Promise((r) => setTimeout(r, hooks.delay))
      if (hooks.fail > 0) {
        hooks.fail--
        stats.failed++
        return json(res, 503, { error: 'busy' })
      }
      const size = fs.statSync(file).size
      let [start, end, code] = [0, size - 1, 200]
      const m = /bytes=(\d+)-(\d*)/.exec(req.headers.range ?? '')
      if (m) {
        start = Number(m[1])
        if (m[2]) end = Math.min(Number(m[2]), size - 1)
        if (start > end) {
          res.writeHead(416, { 'content-range': `bytes */${size}` })
          return res.end()
        }
        code = 206
      }
      const headers = { 'content-type': 'application/octet-stream', 'accept-ranges': 'bytes', 'content-length': end - start + 1 }
      if (code === 206) headers['content-range'] = `bytes ${start}-${end}/${size}`
      res.writeHead(code, headers)
      if (req.method === 'HEAD') return res.end()
      const kind = key.split('/')[0]
      stats.requests++
      stats.byKind[kind] = (stats.byKind[kind] ?? 0) + 1
      stats.bytes += end - start + 1
      if (stats.ranges.length < 5000) stats.ranges.push([key.slice(0, 20), start, end])
      if (!hooks.corrupt && !hooks.cut) return send(res, file, start, end)
      const fd = fs.openSync(file, 'r')
      const body = Buffer.alloc(end - start + 1)
      fs.readSync(fd, body, 0, body.length, start)
      fs.closeSync(fd)
      if (hooks.corrupt > 0) {
        hooks.corrupt--
        stats.corrupted++
        body[Math.floor(body.length / 2)] ^= 0xff
      }
      if (hooks.cut > 0) {
        hooks.cut--
        stats.cut++
        res.write(body.subarray(0, Math.floor(body.length / 2)))
        return res.destroy()
      }
      return res.end(body)
    }
    json(res, 404, { error: 'not found' })
  })
  .listen(PORT, '127.0.0.1', () => console.log(`KDN stand-in on ${PORT}, store in ${ROOT}`))
