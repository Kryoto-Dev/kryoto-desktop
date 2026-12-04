// Opt-in release build through cargo-gc on macOS, Linux and Windows.
// Tauri passes `build` and its Cargo arguments to --runner; cargo-gc accepts
// those directly and invokes Cargo itself, without a PATH shim or recursion.
// Keep the ordinary build's path scrubbing, leak check and bundling unchanged.
//
// pnpm app:build:gc             release build
// pnpm app:build:gc:local       unsigned local installer
// pnpm app:build:gc:mac         macOS app + DMG
// Additional arguments are forwarded to scripts/build.mjs.

import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { root } from './tauri-env.mjs'

export function findCargoGc(env = process.env, platform = process.platform) {
  const windows = platform === 'win32'
  const pathKey = Object.keys(env).find((key) => key.toLowerCase() === 'path')
  for (const dir of (env[pathKey] || '').split(windows ? ';' : ':')) {
    if (!dir) continue
    const candidate = path.resolve(dir.replace(/^"|"$/g, ''), windows ? 'cargo-gc.exe' : 'cargo-gc')
    if (!existsSync(candidate)) continue
    const probe = spawnSync(candidate, ['--version'], { stdio: 'ignore', env })
    if (!probe.error && probe.status === 0) return candidate
  }
  return null
}

export function main(args = process.argv.slice(2)) {
  const cargoGc = findCargoGc()
  if (!cargoGc) {
    console.error('cargo-gc was not found on PATH. Install it with:\n  cargo install --git https://github.com/leostera/cargo-gc --locked\nOr use pnpm app:build for the ordinary Cargo build.')
    return 1
  }

  // A direct Node frontend hook avoids the observed nested-pnpm hang. It runs
  // exactly the same typecheck and Vite build as the package's build script.
  const scratch = path.join(root, '.tmp')
  mkdirSync(scratch, { recursive: true })
  const configDir = mkdtempSync(path.join(scratch, 'gc-build-'))
  const config = path.join(configDir, 'config.json')
  const frontend = path.join(root, 'scripts', 'build-frontend.mjs')
  writeFileSync(config, JSON.stringify({ build: { beforeBuildCommand: `"${process.execPath}" "${frontend}"` } }))
  console.log(`Building through cargo gc (${cargoGc}).`)
  try {
    const build = spawnSync(process.execPath, [path.join(root, 'scripts', 'build.mjs'), ...args, '--config', config], {
      cwd: root,
      env: { ...process.env, KRYOTO_BUILD_RUNNER: cargoGc },
      stdio: 'inherit',
    })
    if (build.error) console.error(build.error.message)
    return build.status ?? 1
  } finally {
    rmSync(configDir, { recursive: true, force: true })
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main()
}
