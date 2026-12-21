/** What one request carries: the route takes 200 notes (kryo.to lib/desktop-notes.ts), Desktop's door 512 KB (lib.rs `friend_body_max`). */
export const PER_REQUEST = 200
export const CHARS_PER_REQUEST = 100_000

/** `list` in portions a request can carry; a note is never cut. */
export function portions<T extends { text: string }>(list: T[], count = PER_REQUEST, chars = CHARS_PER_REQUEST): T[][] {
  const out: T[][] = []
  let sum = 0
  for (const n of list) {
    const last = out[out.length - 1]
    if (last && last.length < count && sum + n.text.length <= chars) {
      last.push(n)
      sum += n.text.length
    } else {
      out.push([n])
      sum = n.text.length
    }
  }
  return out
}
