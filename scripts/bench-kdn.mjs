// The same game installed the old way (an archive: download, check, unpack)
// and by KDN, measured with Kryoto Desktop's own engines over the local
// stand-in at set network speeds. Writes one JSON file with every run and
// what it was measured on.
//
//   node scripts/bench-kdn.mjs prepare --game <folder> --root <folder>
//       packs the game once each way: as Forge does (7-Zip, level 1), and as
//       KDN chunks. Needs target/release/examples/publish of crates/kryoto-depot:
//       cargo build --release --example publish --manifest-path crates/kryoto-depot/Cargo.toml
//   node scripts/bench-kdn.mjs run --root <folder> --work <folder on the disk to measure>
//       --exe <the app's release test program> --out <file.json>
//       [--mbit 100,300,1000] [--runs 3] [--latency 20] [--hatchzip <hatchzip.exe>]
//       the program: cargo test --release --lib --no-run --manifest-path src-tauri/Cargo.toml
//
// Run it with nothing else going on (through tools/heavy.mjs). The stand-in
// serves from memory, so downloads do not read from the disk they write to.
import { spawn, spawnSync } from 'node:child_process'
import crypto from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const [mode, ...rest] = process.argv.slice(2)
const opt = {}
for (let i = 0; i < rest.length; i += 2) opt[rest[i].replace(/^--/, '')] = rest[i + 1]
const need = (name) => opt[name] ?? (console.error(`--${name} is missing`), process.exit(2))
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const must = (r, what) => {
  if (r.status !== 0) throw new Error(`${what} failed (${r.status ?? r.error}): ${r.stderr ?? ''}`)
  return r.stdout
}
const powershell = (command) => String(must(spawnSync('powershell', ['-NoProfile', '-Command', command], { encoding: 'utf8' }), 'PowerShell')).trim()

function prepare() {
  const [game, root] = [path.resolve(need('game')), path.resolve(need('root'))]
  fs.mkdirSync(path.join(root, 'archives'), { recursive: true })
  const archive = path.join(root, 'archives', 'game.7z')
  fs.rmSync(archive, { force: true })
  const seven = process.env.SEVEN_ZIP ?? 'C:\\Program Files\\7-Zip\\7z.exe'
  // The arguments Forge packs a release with (kryoto-pipeline archive.rs).
  const args = ['a', '-t7z', '-mx1', '-mmt', '-bso0', '-bsp0', archive, '*']
  let t = performance.now()
  must(spawnSync(seven, args, { cwd: game, encoding: 'utf8' }), '7-Zip')
  const packSeconds = (performance.now() - t) / 1000
  const sha = crypto.createHash('sha256')
  const fd = fs.openSync(archive, 'r')
  const buf = Buffer.alloc(1 << 22)
  for (let n; (n = fs.readSync(fd, buf)) > 0; ) sha.update(buf.subarray(0, n))
  fs.closeSync(fd)
  const publish = opt.publish ?? path.join(process.env.CARGO_TARGET_DIR ?? path.join(here, '../crates/kryoto-depot/target'), 'release/examples/publish.exe')
  t = performance.now()
  const release = JSON.parse(must(spawnSync(publish, [game, root, 'bench', '1'], { encoding: 'utf8', maxBuffer: 1 << 26 }), 'publish'))
  let files = 0
  for (const e of fs.readdirSync(game, { recursive: true, withFileTypes: true })) files += e.isFile() ? 1 : 0
  const about = {
    game: path.basename(game),
    files,
    gameBytes: release.installSize,
    archive: { bytes: fs.statSync(archive).size, sha256: sha.digest('hex'), packedWith: ['7z', ...args.slice(0, 4)].join(' '), seconds: packSeconds },
    kdn: { bytes: release.downloadSize, manifestId: release.manifestId, gameKey: release.gameKey, seconds: (performance.now() - t) / 1000 },
  }
  fs.writeFileSync(path.join(root, 'bench.json'), JSON.stringify(about, null, 2))
  console.log(about)
}

/** Bytes written to the whole drive since it was started, by anyone. */
const driveWrites = (drive) =>
  Number(powershell(`(Get-CimInstance Win32_PerfRawData_PerfDisk_LogicalDisk -Filter "Name='${drive}'").DiskWriteBytesPersec`))

/** Until the drive has written next to nothing for three seconds. */
async function quiet(drive) {
  let last = driveWrites(drive)
  for (let calm = 0, i = 0; calm < 3; i++) {
    if (i > 120) throw new Error(`${drive} does not come to rest: something else is writing to it`)
    await sleep(1000)
    const now = driveWrites(drive)
    calm = now - last < 2e6 ? calm + 1 : 0
    last = now
  }
}

const median = (list) => {
  const s = [...list].sort((a, b) => a - b)
  return s.length % 2 ? s[(s.length - 1) / 2] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2
}

async function run() {
  const [root, work, exe, out] = [path.resolve(need('root')), path.resolve(need('work')), path.resolve(need('exe')), path.resolve(need('out'))]
  const about = JSON.parse(fs.readFileSync(path.join(root, 'bench.json'), 'utf8'))
  const speeds = (opt.mbit ?? '100,300,1000').split(',').map(Number)
  const [runs, latency] = [Number(opt.runs ?? 3), Number(opt.latency ?? 20)]
  const drive = path.parse(work).root.slice(0, 2)
  const arms = ['archive', ...(opt.hatchzip ? ['in-place'] : []), 'kdn']
  const port = Number(opt.port ?? 4711)
  const base = `http://127.0.0.1:${port}`
  const server = spawn(process.execPath, [path.join(here, 'kdn-standin.mjs')], { env: { ...process.env, ROOT: root, PORT: String(port), MEMORY: '1' }, stdio: ['ignore', 'pipe', 'inherit'] })
  const result = {
    measuredAt: new Date().toISOString(),
    what: 'One new install per run, by the engines of Kryoto Desktop (release build), from an empty folder to the game in its folder, over a local stand-in that serves from memory at a set speed.',
    arms: {
      archive: 'download the .7z, check its SHA-256, unpack it with 7-Zip next to the archive',
      'in-place': 'the same, but unpacked by HatchZip, which cuts the archive short as it goes',
      kdn: 'KDN: chunks written into the game\'s files as they arrive',
    },
    notes: [
      'secondsToReady: until the game is in its folder. secondsToAllOnDisk: until Windows has also written all of it to the disk.',
      'bytesWritten: everything the install and its unpacker wrote, counted by Windows for those programs. driveBytesWritten: all writes to the drive in that time, other programs included.',
      'peakBytesInFolder: the most that lay on the drive for this install at any moment, looked at every 250 ms.',
      'Every run ends with all files checked against the release; the check is not in the times.',
    ],
    machine: {
      cpu: os.cpus()[0].model.trim(),
      threads: os.cpus().length,
      memoryGb: Math.round(os.totalmem() / 2 ** 30),
      windows: os.release(),
      drive,
      disk: powershell(`$n=(Get-Partition -DriveLetter ${drive[0]}).DiskNumber; $d=Get-PhysicalDisk | ? DeviceId -eq $n; "$($d.FriendlyName), $($d.MediaType), $($d.BusType)"`),
      defender: powershell('try { (Get-MpComputerStatus).RealTimeProtectionEnabled } catch { "unknown" }'),
    },
    game: about,
    latencyMsPerRequest: latency,
    runs: [],
    summary: [],
  }
  try {
    await new Promise((ok, no) => {
      server.stdout.once('data', ok)
      server.once('exit', () => no(new Error('the stand-in did not start')))
    })
    await fetch(`${base}/delay?ms=${latency}`, { method: 'POST' })
    fs.mkdirSync(work, { recursive: true })
    for (const mbit of speeds) {
      await fetch(`${base}/rate?mbit=${mbit}`, { method: 'POST' })
      for (let n = 0; n < runs; n++) {
        // Another one first each time round.
        const order = arms.map((_, i) => arms[(i + n) % arms.length])
        for (const arm of order) {
          const dir = path.join(work, `run-${process.pid}-${result.runs.length}`)
          fs.mkdirSync(dir)
          const [job, answer] = [path.join(root, 'job.json'), path.join(root, 'answer.json')]
          fs.rmSync(answer, { force: true })
          fs.writeFileSync(job, JSON.stringify({
            arm,
            kdn: { manifest: `${base}/kdn/manifests/${about.kdn.manifestId}.kdnm`, manifestId: about.kdn.manifestId, gameKey: about.kdn.gameKey, store: `${base}/kdn/` },
            archiveUrl: `${base}/files/game.7z`,
            archiveSha256: about.archive.sha256,
            work: dir,
            connections: 16,
            hatchzip: opt.hatchzip ?? null,
            out: answer,
          }))
          await quiet(drive)
          const before = driveWrites(drive)
          const child = spawn(exe, ['--ignored', '--exact', 'kdn::bench::one_install', '--nocapture'], { env: { ...process.env, KDN_BENCH: job }, stdio: ['ignore', 'pipe', 'pipe'] })
          let said = ''
          for (const s of [child.stdout, child.stderr]) s.on('data', (d) => (said = (said + d).slice(-4000)))
          const code = await new Promise((r) => child.once('close', r))
          if (code !== 0 || !fs.existsSync(answer)) throw new Error(`${arm} at ${mbit} Mbit/s failed (${code}):\n${said}`)
          const one = { mbit, run: n + 1, ...JSON.parse(fs.readFileSync(answer, 'utf8')), driveBytesWritten: driveWrites(drive) - before }
          if (!one.optimized) throw new Error('that test program is not a release build')
          result.runs.push(one)
          fs.rmSync(dir, { recursive: true, force: true })
          fs.writeFileSync(out, JSON.stringify(result, null, 2))
          console.log(`${mbit} Mbit/s ${arm.padEnd(8)} ready ${one.secondsToReady.toFixed(1)} s, on disk ${one.secondsToAllOnDisk.toFixed(1)} s, wrote ${(one.bytesWritten / 1e9).toFixed(2)} GB, peak ${(one.peakBytesInFolder / 1e9).toFixed(2)} GB`)
        }
      }
    }
    for (const mbit of speeds) {
      for (const arm of arms) {
        const of = result.runs.filter((r) => r.mbit === mbit && r.arm === arm)
        const m = (key) => median(of.map((r) => r[key]))
        result.summary.push({ mbit, arm, runs: of.length, median: { secondsToReady: m('secondsToReady'), secondsToAllOnDisk: m('secondsToAllOnDisk'), bytesWritten: m('bytesWritten'), peakBytesInFolder: m('peakBytesInFolder') } })
      }
    }
    fs.writeFileSync(out, JSON.stringify(result, null, 2))
  } finally {
    server.kill()
  }
}

if (mode === 'prepare') prepare()
else if (mode === 'run') await run()
else {
  console.error('prepare or run: see the top of this file')
  process.exit(2)
}
