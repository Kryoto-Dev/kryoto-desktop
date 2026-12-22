/**
 * Changes made one after another, each on top of what the one before saved.
 * A change that gives the same object back writes nothing.
 */
export function oneAtATime<T>(get: () => Promise<T>, save: (next: T) => Promise<T>): (patch: (now: T) => T) => Promise<T> {
  let last: Promise<unknown> = Promise.resolve()
  return (patch) => {
    const done = last.then(async () => {
      const now = await get()
      const next = patch(now)
      return next === now ? now : save(next)
    })
    last = done.catch(() => undefined)
    return done
  }
}
