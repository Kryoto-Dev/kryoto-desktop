import { useEffect, useRef } from 'react'
import { heldLabel, isModifier, keyFromEvent, modifierAloneError } from '@/lib/screenshots'

type Handlers = {
  /** A key Kryoto can listen for, as Settings writes keys (`Ctrl+Shift+D`). */
  onKey: (key: string) => void
  /** Why the key pressed cannot be one; listening goes on. */
  onError: (why: string) => void
  /** Ctrl, Alt or Shift held so far (`Ctrl+Alt+`), or '' once a key came. */
  onHeld: (held: string) => void
  /** Esc: keep the key as it was. */
  onStop: () => void
}

/**
 * Listening for a new key (the screenshot key, Do not disturb's): the next key
 * pressed anywhere in the window. A refused key says why and keeps listening;
 * Esc stops. Ctrl, Alt or Shift let go with no key says how to use it
 * (Preview report #13: pressing them seemed to do nothing). Print Screen comes
 * only as a key-up in a web view. The rules are `keyFromEvent`'s, the same as
 * the native side's `parse_key`.
 */
export function useKeyListen(listening: boolean, handlers: Handlers) {
  const h = useRef(handlers)
  h.current = handlers
  useEffect(() => {
    if (!listening) return
    let modifierOnly = false
    const take = (e: KeyboardEvent) => {
      const got = keyFromEvent(e)
      if (!got) return
      h.current.onHeld('')
      if ('error' in got) {
        h.current.onError(got.error)
        return
      }
      h.current.onKey(got.key)
    }
    const down = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()
      if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey) {
        h.current.onHeld('')
        h.current.onStop()
        return
      }
      if (isModifier(e.code)) {
        modifierOnly = true
        h.current.onError('')
        h.current.onHeld(heldLabel(e))
        return
      }
      modifierOnly = false
      if (e.code === 'PrintScreen') return
      take(e)
    }
    const up = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopPropagation()
      if (e.code === 'PrintScreen') {
        modifierOnly = false
        take(e)
        return
      }
      if (!isModifier(e.code)) return
      h.current.onHeld(heldLabel(e))
      if (modifierOnly && !e.ctrlKey && !e.altKey && !e.shiftKey) {
        modifierOnly = false
        h.current.onError(modifierAloneError(e.code))
      }
    }
    window.addEventListener('keydown', down, true)
    window.addEventListener('keyup', up, true)
    return () => {
      window.removeEventListener('keydown', down, true)
      window.removeEventListener('keyup', up, true)
    }
  }, [listening])
}
