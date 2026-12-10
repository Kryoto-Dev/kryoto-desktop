import { fileURLToPath, URL } from 'node:url'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

import pkg from './package.json' with { type: 'json' }

export default defineConfig({
  plugins: [react(), tailwindcss()],
  define: { __APP_VERSION__: JSON.stringify(pkg.version) },
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  clearScreen: false,
  server: {
    port: 1421,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**', '**/target/**'] },
  },
  build: {
    target: ['chrome105', 'safari15'],
    sourcemap: false,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.endsWith('/src/ui/pixel-icons.tsx') || id.endsWith('\\src\\ui\\pixel-icons.tsx')) return 'pixel-icons'
        },
      },
    },
  },
})
