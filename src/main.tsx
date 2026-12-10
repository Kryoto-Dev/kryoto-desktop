import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { installErrorLogging } from './lib/log'
import { installWindowDrag } from './lib/window-drag'
import { installTextSizeKeys } from './lib/text-size'
import './styles.css'

/** The menu view (menus.rs) loads this same page; its label says which it is. */
function windowLabel(): string {
  try {
    const internals = (window as unknown as { __TAURI_INTERNALS__?: { metadata?: { currentWebview?: { label?: string } } } })
      .__TAURI_INTERNALS__
    return internals?.metadata?.currentWebview?.label ?? 'main'
  } catch {
    return 'main'
  }
}

const label = windowLabel()
document.documentElement.dataset.window = label
// WebKitGTK (Linux) draws some effects on the CPU that WebView2 draws on the GPU;
// styles.css trims those under `data-os='linux'`.
if (/Linux/i.test(navigator.userAgent) && !/Android/i.test(navigator.userAgent)) document.documentElement.dataset.os = 'linux'
installErrorLogging(label)
installWindowDrag()
// Keep custom app menus; never expose the browser's Back/Forward/Reload menu.
document.addEventListener('contextmenu', (e) => e.preventDefault())
// Ctrl + / Ctrl - / Ctrl 0 and Ctrl+wheel, wherever the keyboard is (the pet draws no words).
if (label !== 'pet') installTextSizeKeys()

const root = createRoot(document.getElementById('root')!)

async function mount() {
  if (label === 'popup') {
    const { PopupApp } = await import('./popup/PopupApp')
    root.render(
      <StrictMode>
        <PopupApp />
      </StrictMode>,
    )
  } else if (label === 'pet') {
    const { PetApp } = await import('./pet/PetApp')
    root.render(
      <StrictMode>
        <PetApp />
      </StrictMode>,
    )
  } else if (label === 'tray') {
    const { TrayApp } = await import('./tray/TrayApp')
    root.render(
      <StrictMode>
        <TrayApp />
      </StrictMode>,
    )
  } else {
    const { MainApp } = await import('./MainApp')
    root.render(
      <StrictMode>
        <MainApp />
      </StrictMode>,
    )
  }
}

void mount()
