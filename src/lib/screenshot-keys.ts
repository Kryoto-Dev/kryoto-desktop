/**
 * The screenshot key (src-tauri screenshots `parse_key`), read from a key
 * pressed in Settings. No imports, so `node --test` runs it as it is.
 */

/** Keys that work alone: nobody plays with them (src-tauri screenshots `NAMED`). */
const NAMED: Record<string, string> = {
  PrintScreen: 'PrintScreen',
  Pause: 'Pause',
  ScrollLock: 'ScrollLock',
  Insert: 'Insert',
  Delete: 'Delete',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
}

/** As a person reads it: `Print Screen`, `Ctrl+Shift+S`. */
export function keyLabel(key: string): string {
  return key.replace('PrintScreen', 'Print Screen').replace('ScrollLock', 'Scroll Lock').replace('PageUp', 'Page Up').replace('PageDown', 'Page Down')
}

type KeyLike = Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>

/**
 * A key pressed in Settings as the screenshot key, or why it cannot be one.
 * `null` while only Ctrl, Alt or Shift is down. The same rules as
 * src-tauri screenshots `parse_key`, which has the last word. Pure, for the tests.
 */
export function keyFromEvent(e: KeyLike): { key: string } | { error: string } | null {
  const code = e.code
  if (['ControlLeft', 'ControlRight', 'AltLeft', 'AltRight', 'ShiftLeft', 'ShiftRight'].includes(code)) return null
  if (e.metaKey || code === 'MetaLeft' || code === 'MetaRight' || code === 'OSLeft' || code === 'OSRight') return { error: 'Windows keeps the Windows key for itself. Pick another key.' }
  let key: string | null = null
  const f = /^F(\d{1,2})$/.exec(code)
  if (f && Number(f[1]) >= 1 && Number(f[1]) <= 24) key = code
  else if (NAMED[code]) key = NAMED[code]!
  else {
    const letter = /^Key([A-Z])$/.exec(code) ?? /^Digit(\d)$/.exec(code)
    if (letter) {
      if (!e.ctrlKey && !e.altKey) return { error: 'A letter or digit alone is what games are played with. Add Ctrl or Alt, or pick F12.' }
      key = letter[1]!
    }
  }
  if (!key) return { error: 'That key cannot be the screenshot key. Pick a function key such as F12, Print Screen, or a letter with Ctrl or Alt.' }
  if (e.altKey && key === 'F4') return { error: 'Alt+F4 closes the game. Pick another key.' }
  if (e.ctrlKey && e.altKey && key === 'Delete') return { error: 'Windows keeps Ctrl+Alt+Delete for itself. Pick another key.' }
  return { key: [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', key].filter(Boolean).join('+') }
}
