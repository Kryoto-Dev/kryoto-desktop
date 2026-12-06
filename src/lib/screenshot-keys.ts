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

/**
 * Keys games are played with, which need Ctrl or Alt like a letter does
 * (src-tauri screenshots `PLAYED`). Punctuation is left out: its Windows code
 * moves with the keyboard layout.
 */
const PLAYED: Record<string, string> = {
  Space: 'Space',
  Tab: 'Tab',
  Enter: 'Enter',
  NumpadEnter: 'Enter',
  Backspace: 'Backspace',
  ArrowLeft: 'Left',
  ArrowUp: 'Up',
  ArrowRight: 'Right',
  ArrowDown: 'Down',
  NumpadMultiply: 'NumMultiply',
  NumpadAdd: 'NumAdd',
  NumpadSubtract: 'NumSubtract',
  NumpadDecimal: 'NumDecimal',
  NumpadDivide: 'NumDivide',
  ...Object.fromEntries(Array.from({ length: 10 }, (_, i) => [`Numpad${i}`, `Num${i}`])),
}

const MODIFIERS = ['ControlLeft', 'ControlRight', 'AltLeft', 'AltRight', 'ShiftLeft', 'ShiftRight']

/** As a person reads it: `Print Screen`, `Ctrl+Shift+S`, `Ctrl+Num 5`. */
export function keyLabel(key: string): string {
  return key
    .replace('PrintScreen', 'Print Screen')
    .replace('ScrollLock', 'Scroll Lock')
    .replace('PageUp', 'Page Up')
    .replace('PageDown', 'Page Down')
    .replace(/Num(\d)$/, 'Num $1')
    .replace(/Num(Multiply|Add|Subtract|Decimal|Divide)$/, 'Num $1')
}

type KeyLike = Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'> & { key?: string }

/** The modifiers held, as the start of a key's name: `Ctrl+Alt+`. Empty when none. */
export function heldLabel(e: Pick<KeyboardEvent, 'ctrlKey' | 'altKey' | 'shiftKey'>): string {
  return [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift'].filter(Boolean).map((m) => `${m}+`).join('')
}

/** Why a modifier let go on its own is not a key. */
export function modifierAloneError(code: string): string {
  const name = code.startsWith('Control') ? 'Ctrl' : code.startsWith('Alt') ? 'Alt' : 'Shift'
  return `${name} alone cannot be the screenshot key: hold it and press another key, such as ${name === 'Shift' ? 'Shift+F12' : `${name}+S`}.`
}

export function isModifier(code: string): boolean {
  return MODIFIERS.includes(code)
}

/**
 * A key pressed in Settings as the screenshot key, or why it cannot be one.
 * `null` while only Ctrl, Alt or Shift is down. The same rules as
 * src-tauri screenshots `parse_key`, which has the last word. Pure, for the tests.
 */
export function keyFromEvent(e: KeyLike): { key: string } | { error: string } | null {
  const code = e.code
  if (isModifier(code)) return null
  if (e.metaKey || code === 'MetaLeft' || code === 'MetaRight' || code === 'OSLeft' || code === 'OSRight') return { error: 'Windows keeps the Windows key for itself. Pick another key.' }
  const ctrlOrAlt = e.ctrlKey || e.altKey
  let key: string | null = null
  const f = /^F(\d{1,2})$/.exec(code)
  if (f && Number(f[1]) >= 1 && Number(f[1]) <= 24) key = code
  else if (NAMED[code]) key = NAMED[code]!
  else if (PLAYED[code]) {
    if (!ctrlOrAlt) return { error: `${keyLabel(PLAYED[code]!)} alone is what games are played with. Add Ctrl or Alt, or pick F12.` }
    key = PLAYED[code]!
  } else {
    const position = /^Key([A-Z])$/.exec(code) ?? /^Digit(\d)$/.exec(code)
    if (position) {
      if (!ctrlOrAlt) return { error: 'A letter or digit alone is what games are played with. Add Ctrl or Alt, or pick F12.' }
      // The letter the keyboard's layout puts there (AZERTY's A is KeyQ), which is what Windows reports in a game.
      const typed = e.key && /^[a-z]$/i.test(e.key) && /^Key/.test(code) ? e.key.toUpperCase() : null
      key = typed ?? position[1]!
    }
  }
  if (!key) return { error: 'That key cannot be the screenshot key. Pick a function key such as F12, Print Screen, or a letter with Ctrl or Alt.' }
  if (e.altKey && key === 'F4') return { error: 'Alt+F4 closes the game. Pick another key.' }
  if (e.ctrlKey && e.altKey && key === 'Delete') return { error: 'Windows keeps Ctrl+Alt+Delete for itself. Pick another key.' }
  if (e.altKey && key === 'Tab') return { error: 'Windows keeps Alt+Tab for itself. Pick another key.' }
  if (e.altKey && !e.ctrlKey && !e.shiftKey && key === 'Enter') return { error: 'Alt+Enter switches many games between full screen and a window. Pick another key.' }
  if (e.ctrlKey && e.shiftKey && !e.altKey && key === 'Tab') return { error: 'Ctrl+Shift+Tab opens the companion panel. Pick another key.' }
  return { key: `${heldLabel(e)}${key}` }
}
