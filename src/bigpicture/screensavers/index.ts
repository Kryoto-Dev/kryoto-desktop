import type { VariantSpec } from './engine.ts'
import { CLOCK_SAVER } from './clock.ts'
import { FIELD_SAVER } from './field.ts'
import { MARK_SAVER } from './mark.ts'
import { makeShuffle } from './shuffle.ts'
import { SNAKE_SAVER } from './snake.ts'

/**
 * Big Picture's screensavers, in the order Settings shows them. Mark is the
 * default. Their names and a line on each are in the messages
 * (`bigpicture.screensaver.name.<id>`, `.hint.<id>`).
 */
const ONES = [MARK_SAVER, CLOCK_SAVER, FIELD_SAVER, SNAKE_SAVER] as const
export const SAVERS: readonly VariantSpec[] = [...ONES, makeShuffle(ONES)]

export type SaverId = 'mark' | 'clock' | 'field' | 'snake' | 'shuffle'
export const SAVER_IDS = SAVERS.map((s) => s.id) as SaverId[]
export const DEFAULT_SAVER: SaverId = 'mark'

export function saverSpec(id: string): VariantSpec {
  return SAVERS.find((s) => s.id === id) ?? SAVERS[0]!
}
