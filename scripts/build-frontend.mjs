// The frontend half of `pnpm build`, run without pnpm.
//
// Avoid the nested-pnpm hang observed during local builds. The GC build
// points Tauri's beforeBuildCommand here, running the same two frontend steps
// (the type check and Vite build) directly with Node.
//
// Output and exit code match `pnpm build`.

import { spawnSync } from 'node:child_process'
import path from 'node:path'
import { root } from './tauri-env.mjs'

const steps = [
  [path.join(root, 'node_modules', 'typescript', 'bin', 'tsc'), ['--noEmit']],
  [path.join(root, 'node_modules', 'vite', 'bin', 'vite.js'), ['build']],
]

for (const [script, args] of steps) {
  const run = spawnSync(process.execPath, [script, ...args], { cwd: root, stdio: 'inherit' })
  if (run.error) {
    console.error(run.error.message)
    process.exit(1)
  }
  if (run.status !== 0) process.exit(run.status ?? 1)
}
