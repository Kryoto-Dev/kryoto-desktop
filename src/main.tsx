import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { installErrorLogging } from './lib/log'
import { installWindowDrag } from './lib/window-drag'
import { installTextSizeKeys } from './lib/text-size'
import { APPLIED_LOOK, LOOK_STORAGE, stampAppliedLook, stampStoredLook } from './lib/settings'
import { PixelIconMotion } from './ui/pixel-icons-motion'
import { watchImageStates } from './lib/image-states'
import './styles.css'
import './styles/shelf.css'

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
// Design and Shelf's options before the first frame, as the last start showed
// them (lib/settings.ts stampLook), in every window: the tray, the pet and Big
// Picture never draw the Classic look for a moment. Windows that are not told
// the look (the tray) follow the main window's copy as it changes.
stampStoredLook()
watchImageStates()
// The theme and corners too: the tray's panel and the mini player's bar stayed dark in a light Kryoto.
const themed = label === 'tray' || label === 'player'
if (themed) stampAppliedLook()
if (label !== 'main' && label !== 'popup') {
  window.addEventListener('storage', (e) => {
    if (e.key && (Object.values(LOOK_STORAGE) as string[]).includes(e.key)) stampStoredLook()
    if (themed && e.key === APPLIED_LOOK) stampAppliedLook()
  })
}
// WebKitGTK (Linux) draws some effects on the CPU that WebView2 draws on the GPU;
// styles.css trims those under `data-os='linux'`.
if (/Linux/i.test(navigator.userAgent) && !/Android/i.test(navigator.userAgent)) document.documentElement.dataset.os = 'linux'
installErrorLogging(label)
installWindowDrag()
// Keep custom app menus; never expose the browser's Back/Forward/Reload menu.
document.addEventListener('contextmenu', (e) => e.preventDefault())
// Ctrl + / Ctrl - / Ctrl 0 and Ctrl+wheel, wherever the keyboard is (the pet draws no words).
if (label !== 'pet' && label !== 'notices') installTextSizeKeys()

const root = createRoot(document.getElementById('root')!)

// PixelIconMotion in each window carries the classic icons and the pixel bars'
// styles: without it a notice over a game had no time bar in the Classic design.
async function mount() {
  if (label === 'popup') {
    const { PopupApp } = await import('./popup/PopupApp')
    root.render(
      <StrictMode>
        <PixelIconMotion />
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
  } else if (label === 'player') {
    // The mini player's bar (sites.rs): YouTube or Twitch over games.
    const { PlayerApp } = await import('./player/PlayerApp')
    root.render(
      <StrictMode>
        <PixelIconMotion />
        <PlayerApp />
      </StrictMode>,
    )
  } else if (label === 'notices') {
    const [{ NoticesApp }, { I18nProvider }] = await Promise.all([import('./notices/NoticesApp'), import('./i18n')])
    root.render(
      <StrictMode>
        <PixelIconMotion />
        <I18nProvider>
          <NoticesApp />
        </I18nProvider>
      </StrictMode>,
    )
  } else if (label === 'tray') {
    const { TrayApp } = await import('./tray/TrayApp')
    root.render(
      <StrictMode>
        <PixelIconMotion />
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
