export type Grid = { W: number; H: number; b: Uint8Array }
/** The size of a scene in cells, and the icon's (`S`) and the word's (`s`) cells to the unit. */
export type Stage = { W: number; H: number; S: number; s: number }
export type LogoPaths = { ink: string; side: string; red: string }
export const KRYO: {
  FRAMES: number
  FPS: number
  GL: Record<string, string[]>
  buf(W: number, H: number): Grid
  render(frame: number, o: Partial<Stage> & { still?: boolean }): Grid
}
export const WORD_SIZE: [number, number]
export const ICON_SIZE: [number, number]
export function stamp(B: Grid, rows: string[], x: number, y: number, u?: number, v?: number): Grid
export function word(u?: number, pad?: number): Grid
export function icon(u?: number, pad?: number): Grid
export function restWord(o: Stage): Grid
export function restIcon(o: Stage): Grid
export const POKE: number
export const POKE_FRAMES: number
export function poke(frame: number, o: Stage): Grid
export function frame(frame: number, o: Stage): Grid
export function coin(o?: { d?: number; box?: number; width?: number; turn?: number; face?: 'kryo' | 'kip' }): Grid
export const COIN_TURN: [number, number][]
export const HEARTS_FRAMES: number
export function hearts(frame: number, o: Stage): Grid
export function toPaths(B: Grid): LogoPaths
export function toText(B: Grid): string
