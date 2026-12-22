import { beforeEach, expect, it, vi } from 'vitest'

const saved = vi.hoisted(() => ({ writes: 0, now: { seenNotices: ['a'], pet: true } as Record<string, unknown> }))
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: async (cmd: string, args?: { settings: Record<string, unknown> }) => {
    if (cmd === 'settings_save') {
      saved.writes++
      saved.now = args!.settings
    }
    // A new object each time, as the native side answers.
    return { ...saved.now }
  },
}))

const { settingsApi } = await import('@/lib/settings')
beforeEach(() => {
  saved.writes = 0
})

it('writes nothing when the change gives the same settings back', async () => {
  await settingsApi.change((now) => (now.seenNotices.includes('a') ? now : { ...now, seenNotices: [...now.seenNotices, 'a'] }))
  expect(saved.writes).toBe(0)
})

it('writes a real change once, on top of what is saved', async () => {
  await Promise.all([settingsApi.change((now) => ({ ...now, pet: false })), settingsApi.change((now) => ({ ...now, seenNotices: [...now.seenNotices, 'b'] }))])
  expect(saved.writes).toBe(2)
  expect(saved.now).toMatchObject({ pet: false, seenNotices: ['a', 'b'] })
})
