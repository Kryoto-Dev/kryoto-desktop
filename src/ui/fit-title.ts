/**
 * How a game's name is set where it has no picture (ui/Picture.tsx
 * `TitleCard`): the largest of a few sizes at which the whole name fits the
 * box, broken only between words; when no size fits (a 24px list icon), its
 * initials, as large as the box allows. Pure, so it is tested without a page.
 */

/** Largest first. Below 10px Kryoto's pixel type stops being readable. */
/** Under this many px either way the box is an icon beside the name: initials read, words do not. */
export const TITLE_MIN_BOX = 40
export const TITLE_STEPS = [28, 22, 18, 15, 13, 11, 10] as const
export const TITLE_LINE = 1.15

export type TitleFit = { kind: 'words'; size: number; lines: string[] } | { kind: 'initials'; size: number; text: string }

/** `measure(text, size)`: the drawn width of `text` at `size` px. */
export function fitTitle(title: string, width: number, height: number, measure: (text: string, size: number) => number): TitleFit {
  const words = title.trim().split(/\s+/).filter(Boolean)
  if (width >= TITLE_MIN_BOX && height >= TITLE_MIN_BOX && words.length) {
    for (const size of TITLE_STEPS) {
      const most = Math.floor(height / (size * TITLE_LINE))
      if (most < 1) continue
      if (words.some((w) => measure(w, size) > width)) continue
      const lines: string[] = []
      for (const w of words) {
        const last = lines.length ? lines[lines.length - 1] : null
        if (last !== null && measure(`${last} ${w}`, size) <= width) lines[lines.length - 1] = `${last} ${w}`
        else lines.push(w)
      }
      if (lines.length <= most) return { kind: 'words', size, lines }
    }
  }
  const text = initials(title)
  // As large as the box allows, never under 8px.
  const byHeight = height * 0.5
  const byWidth = text ? width / Math.max(1, measure(text, 1)) * 0.85 : byHeight
  return { kind: 'initials', size: Math.max(8, Math.floor(Math.min(byHeight, byWidth, 40))), text }
}

/** Up to three letters: the first of each word that has one ("Cookie Clicker" -> "CC"). */
export function initials(title: string): string {
  const firsts = title
    .split(/\s+/)
    .map((w) => w.match(/[\p{L}\p{N}]/u)?.[0] ?? '')
    .filter(Boolean)
  return (firsts.length ? firsts : [title.trim().charAt(0)]).slice(0, 3).join('').toUpperCase()
}
