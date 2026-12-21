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
// Desktop (debug builds) uses it with KRYOTO_DEV_DOWNLOAD_HOST=127.0.0.1:4710:
//   GET /api/games/<slug>/downloads   the listing, with `format: "depot"` and `kdn`
//   GET /kdn/<key>                    a stored object, Range honoured (206)
//   GET /stats                        requests and bytes per key kind
//   POST /fail-next?n=3               the next n object GETs answer 503
//   POST /cut-next?n=1                the next n object GETs stop halfway
//   POST /corrupt-next?n=1            the next n object GETs have one byte flipped
//   POST /delay?ms=200                every object GET waits this long first
//   POST /reset                       stats and hooks back to nothing
import http from 'node:http'
import fs from 'node:fs'
import path from 'node:path'

const PORT = Number(process.env.PORT || 4710)
const ROOT = path.resolve(process.env.ROOT || 'kdn-store')
fs.mkdirSync(ROOT, { recursive: true })

const fresh = () => ({ requests: 0, bytes: 0, byKind: {}, failed: 0, cut: 0, corrupted: 0, ranges: [] })
let stats = fresh()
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

function listing(slug, base) {
  const file = path.join(ROOT, 'releases', `${slug.replace(/[^a-z0-9-]/gi, '')}.json`)
  if (!fs.existsSync(file)) return null
  const rel = JSON.parse(fs.readFileSync(file, 'utf8'))
  const release = {
    id: rel.release,
    version: rel.version,
    primary: true,
    format: 'depot',
    size: rel.downloadSize,
    installSize: rel.installSize,
    // The build's id, as an archive's checksum is: how an install knows it is out of date.
    hashes: [{ sha256: rel.manifestId }],
    kdn: {
      manifestId: rel.manifestId,
      manifest: `${base}/kdn/manifests/${rel.manifestId}.kdnm`,
      store: `${base}/kdn/`,
      gameKey: rel.gameKey,
      // What kryo.to will send: a short-lived token the store checks. The stand-in takes any.
      token: 'standin',
    },
  }
  return { title: rel.title ?? slug, version: rel.version, releases: [release], hashes: release.hashes, links: [] }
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
    const game = /^\/api\/games\/([^/]+)\/downloads$/.exec(url.pathname)
    if (req.method === 'GET' && game) {
      const body = listing(decodeURIComponent(game[1]), base)
      return body ? json(res, 200, body) : json(res, 404, { error: 'not_found' })
    }
    if ((req.method === 'GET' || req.method === 'HEAD') && url.pathname.startsWith('/kdn/')) {
      const key = url.pathname.slice('/kdn/'.length)
      const file = fileFor(key)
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
