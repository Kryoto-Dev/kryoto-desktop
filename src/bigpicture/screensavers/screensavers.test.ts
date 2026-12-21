// `pnpm test`: node's own runner, which reads TypeScript as it is.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { capDelay, capReady, dot, FULL, glyph, HALF, INK_ALPHA, isGlyph, levelOf, LOW, PEAK, pitchFor, restSpots, ROW_PITCH, type Scene, seeded, stageRows, STILL_MS, TRACE, type VariantSpec, wholeBacking } from './engine.ts'
import { daysAgo, friendsOnline, INFO_IDS, newSince, playedAmount, quietTitle, shiftAt, stageFor } from './info.ts'
import { MARK_CELLS, MARK_COLS, MARK_DOTS, MARK_ROWS } from './mark-data.ts'
import { cellInk } from './matrix-ink.ts'
import { clockDigits, COLON, NUMERAL_H, NUMERAL_W, NUMERALS } from './numerals.ts'
import { makeShuffle, SHUFFLE_MS, shuffleOrder } from './shuffle.ts'
import { lastPlayedGame, lastPlayedTitle, saverText, saverTitles } from './titles.ts'

test('every numeral is five dots across and seven down, and no two are alike', () => {
  const digits = '0123456789'
  for (const d of digits) {
    const rows = NUMERALS[d]!
    assert.equal(rows.length, NUMERAL_H, d)
    for (const row of rows) assert.match(row, /^[#.]{5}$/, d)
    assert.equal(rows[0]!.length, NUMERAL_W)
    // A dot in the top and bottom rows: a row of numerals reads as one line of type.
    assert.ok(rows[0]!.includes('#') && rows[NUMERAL_H - 1]!.includes('#'), `${d} reaches top and bottom`)
  }
  const shapes = new Set(Array.from(digits, (d) => NUMERALS[d]!.join('')))
  assert.equal(shapes.size, 10)
  assert.equal(COLON.length, NUMERAL_H)
  assert.equal(COLON.filter((c) => c === '#').length, 2)
})

test('the clock reads the time in 24 hours, and in 12 without jumping sideways', () => {
  const at = (h: number, m: number) => new Date(2026, 10, 23, h, m)
  assert.deepEqual(clockDigits(at(9, 41), false), { digits: '0941', pm: false })
  assert.deepEqual(clockDigits(at(21, 5), false), { digits: '2105', pm: true })
  assert.deepEqual(clockDigits(at(9, 41), true), { digits: ' 941', pm: false })
  assert.deepEqual(clockDigits(at(0, 0), true), { digits: '1200', pm: false })
  assert.deepEqual(clockDigits(at(12, 30), true), { digits: '1230', pm: true })
  assert.deepEqual(clockDigits(at(23, 59), true), { digits: '1159', pm: true })
})

test("the mark's dots are the Discord recipe's: every 2 x 4 block agrees with the character it was cut from", () => {
  assert.equal(MARK_COLS, 40)
  assert.equal(MARK_ROWS, 24)
  for (const row of MARK_DOTS) assert.match(row, /^[#+.]{40}$/)
  assert.equal(MARK_CELLS.length, 6)
  for (const row of MARK_CELLS) assert.match(row, /^[#+.]{20}$/)
  for (let r = 0; r < 6; r++) {
    for (let c = 0; c < 20; c++) {
      let full = 0
      for (let y = 0; y < 4; y++) for (let x = 0; x < 2; x++) if (MARK_DOTS[r * 4 + y]![c * 2 + x] === '#') full++
      assert.equal(full >= 4, MARK_CELLS[r]![c] === '#', `character ${c},${r}`)
    }
  }
})

test("the wall's matrices move as ui/Matrix.tsx does: the orbit's head and two-step tail", () => {
  // Cell 0 leads the ring: full at the start, half a step later, then low, then a trace.
  assert.equal(cellInk('busy', 0, 0), FULL)
  assert.equal(cellInk('busy', 0, 110), HALF)
  assert.equal(cellInk('busy', 0, 220), LOW)
  assert.equal(cellInk('busy', 0, 330), TRACE)
  // The middle is not on the ring: it keeps its still ink, a trace.
  assert.equal(cellInk('busy', 4, 500), TRACE)
  // Sync has two heads, opposite.
  assert.equal(cellInk('sync', 0, 0), FULL)
  assert.equal(cellInk('sync', 8, 440), FULL)
})

test('cells pack a dot or a glyph, an ink and the accent', () => {
  assert.equal(levelOf(dot(HALF)), HALF)
  assert.equal(isGlyph(dot(FULL)), false)
  assert.equal(isGlyph(glyph('K', LOW)), true)
  assert.equal(levelOf(glyph('K', LOW, true)), LOW)
  assert.notEqual(glyph('K', FULL, true), glyph('K', FULL))
  assert.equal(glyph(' ', FULL), dot(TRACE), 'a space shows the grid')
  assert.equal(glyph('K', 0), 0)
})

test('frames come no more often than the cap', () => {
  // Asked a display frame early, then held until the cap allows.
  assert.equal(capDelay(1000, 1000, 20), 50 - 16)
  assert.equal(capDelay(1000, 1100, 20), 0)
  assert.equal(capReady(1000, 1030, 20), false)
  assert.equal(capReady(1000, 1049.5, 20), true)
  // Simulated: a 60 Hz display, frames drawn only when the cap is ready.
  let last = -Infinity
  let drawn = 0
  for (let now = 0; now < 10_000; now += 1000 / 60) {
    if (capReady(last, now, 20)) {
      last = now
      drawn++
    }
  }
  assert.ok(drawn <= 201, `${drawn} frames in 10 s`)
  assert.ok(drawn >= 150, `${drawn} frames in 10 s`)
})

test('cells are the same share of any 16:9 screen, in whole pixels', () => {
  assert.equal(pitchFor(1920, 1080), 24)
  assert.equal(pitchFor(3840, 2160), 48)
  assert.equal(pitchFor(2560, 1080), 24, 'an ultrawide screen goes by its height')
  assert.equal(pitchFor(1920, 1080, 1.45), 35)
  assert.ok(Number.isInteger(pitchFor(1366, 768)))
})

test('shuffle plays every one before any comes back, never the same twice in a row', () => {
  const ids = ['mark', 'clock', 'field', 'snake']
  for (let seed = 1; seed < 40; seed++) {
    const order = shuffleOrder(ids, 6, seeded(seed))
    assert.equal(order.length, 24)
    for (let round = 0; round < 6; round++) assert.deepEqual(order.slice(round * 4, round * 4 + 4).sort(), [...ids].sort())
    for (let i = 1; i < order.length; i++) assert.notEqual(order[i], order[i - 1], `seed ${seed} at ${i}`)
  }
})

test('with motion reduced, Shuffle still moves on, and keeps the one showing up to date', () => {
  const drawn: string[] = []
  const child = (id: string, stillFor?: (now: Date) => number): VariantSpec => ({ id, name: id, stillFor, make: () => ({ frame: () => void drawn.push(id) }) })
  const shuffle = makeShuffle([child('still'), child('clock', () => 1_000)])
  const grid = { cols: 2, rows: 2, cells: new Uint32Array(4), view: { c0: 0, r0: 0, c1: 2, r1: 2 }, rowPitch: ROW_PITCH }
  const told: string[] = []
  const scene: Scene = { grid, titles: () => [], lastPlayed: () => null, reduced: true, thumb: false, info: false, rand: seeded(7), underlay: () => {}, showing: (id) => void told.push(id), setScale: () => grid }
  const runner = shuffle.make(scene)
  const now = new Date(2026, 10, 23, 9, 41)
  runner.frame(0)
  const first = drawn.at(-1)!
  // The clock's own minute, not the general few minutes.
  assert.equal(runner.stillFor?.(now), first === 'clock' ? 1_000 : STILL_MS)
  runner.frame(SHUFFLE_MS - 10)
  assert.equal(drawn.at(-1), first)
  assert.equal(runner.stillFor?.(now), 10, 'no later than the end of its turn')
  runner.frame(SHUFFLE_MS)
  assert.notEqual(drawn.at(-1), first, 'the other one, once the turn is over')
  assert.deepEqual(told, [first, drawn.at(-1)], 'says which one shows, so the time is not shown twice under Clock')

  // A Settings thumbnail does not cut to another every few seconds either.
  const thumb = shuffle.make({ ...scene, thumb: true, rand: seeded(7) })
  thumb.frame(0)
  const shown = drawn.at(-1)!
  thumb.frame(60_000)
  assert.equal(drawn.at(-1), shown)
  assert.equal(thumb.stillFor?.(now), shown === 'clock' ? 1_000 : STILL_MS)
})

test('titles leave out hidden games, and adult ones unless the reader shows them', () => {
  const games = [
    { title: 'Celeste', lastPlayed: 100 },
    { title: 'Secret Game', hidden: true, lastPlayed: 500 },
    { title: 'Adult Game', nsfw: true, lastPlayed: 400 },
    { title: 'Hades', lastPlayed: 300 },
    { title: 'Terraria', lastPlayed: null },
  ]
  assert.deepEqual(saverTitles(games, { show: false, hide: false }), ['Hades', 'Celeste', 'Terraria'])
  assert.deepEqual(saverTitles(games, { show: true, hide: true }), ['Hades', 'Celeste', 'Terraria'], 'hiding adult games wins over showing their art')
  assert.deepEqual(saverTitles(games, { show: true, hide: false }), ['Adult Game', 'Hades', 'Celeste', 'Terraria'])
  assert.equal(lastPlayedTitle(games, { show: false, hide: false }), 'Hades', 'never the hidden one played after it')
  assert.equal(lastPlayedTitle([{ title: 'Never played', lastPlayed: null }], { show: false, hide: false }), null)
})

test('titles are set in capitals, plain ASCII, and cut to fit', () => {
  assert.equal(saverText('Pokémon™ Legends: Arceus', 40), 'POKEMON LEGENDS: ARCEUS')
  assert.equal(saverText('Baldur’s Gate 3', 40), "BALDUR'S GATE 3")
  assert.equal(saverText('The Elder Scrolls V: Skyrim Special Edition', 16), 'THE ELDER SCR...')
  assert.ok(saverText('A very long game title indeed', 10).length <= 10)
})

test('a picture rests in the middle, or one cell off it, in whole cells', () => {
  const view = { c0: 0, r0: 0, c1: 80, r1: 51 }
  const spots = restSpots(view, 46, 30)
  assert.equal(spots.length, 5)
  assert.deepEqual(spots[0], { c0: 17, r0: 10 }, 'the middle first')
  for (const s of spots) {
    assert.ok(Number.isInteger(s.c0) && Number.isInteger(s.r0))
    assert.ok(Math.abs(s.c0 - 17) <= 1 && Math.abs(s.r0 - 10) <= 1, `a cell from the middle at most: ${s.c0}, ${s.r0}`)
  }
  assert.equal(new Set(spots.map((s) => `${s.c0},${s.r0}`)).size, 5, 'five different places')
  // A picture as big as the screen simply sits in the middle.
  for (const s of restSpots(view, 80, 51)) assert.deepEqual(s, { c0: 0, r0: 0 })
  // In a stage, the middle is the stage's.
  const stage = { c0: 0, r0: 10, c1: 80, r1: 41 }
  assert.deepEqual(restSpots(stage, 46, 21)[0], { c0: 17, r0: 15 })
})

test("the stage is the rows between the information's bands, the same height above and below", () => {
  // 1080 pixels of 18-pixel rows, starting 0 down.
  assert.deepEqual(stageRows(1080, 0, 18, 60, null), { r0: 0, r1: 60 })
  const { r0, r1 } = stageRows(1080, 0, 18, 60, { top: 0.2, bottom: 0.2 })
  assert.deepEqual({ r0, r1 }, { r0: 12, r1: 48 })
  assert.equal(r0, 60 - r1, 'as many rows kept above as below')
  // Bands that leave nothing still give the picture somewhere to be.
  assert.deepEqual(stageRows(100, 0, 18, 5, { top: 0.5, bottom: 0.5 }), { r0: 0, r1: 5 })
  assert.deepEqual(stageFor(new Set()), null, 'nothing picked: the picture has the whole screen')
  assert.deepEqual(stageFor(new Set(INFO_IDS)), { top: 0.2, bottom: 0.2 })
})

test('the information steps a few pixels once a minute, round nine places, never far', () => {
  const places = Array.from({ length: 9 }, (_, n) => shiftAt(n, 1080))
  assert.equal(new Set(places.map((p) => `${p.x},${p.y}`)).size, 9)
  for (const p of places) assert.ok(Math.abs(p.x) <= 7 && Math.abs(p.y) <= 7, `${p.x},${p.y}`)
  assert.deepEqual(shiftAt(9, 1080), shiftAt(0, 1080), 'and round again')
  assert.ok(Math.abs(shiftAt(1, 2160).x) > Math.abs(shiftAt(1, 1080).x), 'a little further on a bigger screen')
})

test('friends online: playing first, then favourites, and an adult game named only when the reader allows', () => {
  const friends = [
    { id: '1', name: 'Zed', online: true },
    { id: '2', name: 'Bo', online: true, favourite: true },
    { id: '3', name: 'Cy', online: true, playing: { title: 'Hades II' } },
    { id: '4', name: 'Dee', online: true, playing: { title: 'Grown-up Game', nsfw: true } },
    { id: '5', name: 'Eve', online: false },
  ]
  const safe = friendsOnline(friends, { show: false, hide: false })
  assert.deepEqual(
    safe.map((f) => [f.name, f.game, f.masked]),
    [
      ['Cy', 'Hades II', false],
      ['Dee', null, true],
      ['Bo', null, false],
      ['Zed', null, false],
    ],
  )
  assert.equal(friendsOnline(friends, { show: true, hide: false }).find((f) => f.id === '4')?.game, 'Grown-up Game')
  assert.equal(friendsOnline(friends, { show: true, hide: true }).find((f) => f.id === '4')?.game, null, "the account's Hide wins")
})

test('new in the store: added after the last look, by when it went live, never adult', () => {
  const since = Date.parse('2026-12-20T12:00:00Z')
  const games = [
    { slug: 'a', title: 'After', published_at: '2026-12-20T13:00:00Z', created_at: '2026-12-01T00:00:00Z' },
    { slug: 'b', title: 'Before', published_at: '2026-12-20T11:00:00Z' },
    { slug: 'c', title: 'Adult', published_at: '2026-12-20T14:00:00Z', nsfw: true },
    { slug: 'd', title: 'Created only', created_at: '2026-12-20T15:00:00Z' },
  ]
  assert.deepEqual(newSince(games, since).map((g) => g.slug), ['a', 'd'])
})

test('titles on the screensaver keep their words, not their emoji', () => {
  assert.equal(quietTitle('Road 96 🛣️'), 'Road 96')
  assert.equal(quietTitle('👨‍👩‍👧 Family Night'), 'Family Night')
  assert.equal(quietTitle('🎮'), '🎮', 'a title that is only emoji stays as it is')
})

test('the game played last and how long, said plainly', () => {
  const games = [
    { title: 'Old', lastPlayed: 100, playtimeSeconds: 10 },
    { title: 'Hidden', lastPlayed: 300, hidden: true, playtimeSeconds: 10 },
    { title: 'Adult', lastPlayed: 400, nsfw: true, playtimeSeconds: 10 },
    { title: 'New', lastPlayed: 200, playtimeSeconds: 10 },
  ]
  assert.equal(lastPlayedGame(games, { show: false, hide: false })?.title, 'New')
  assert.equal(lastPlayedGame(games, { show: true, hide: false })?.title, 'Adult')
  assert.equal(playedAmount(30), null)
  assert.deepEqual(playedAmount(90 * 60), { unit: 'minutes', count: 90 })
  assert.deepEqual(playedAmount(12.44 * 3600), { unit: 'hours', count: 12.4 })
  const noon = new Date(2026, 11, 20, 12).getTime()
  assert.equal(daysAgo(new Date(2026, 11, 20, 0, 5).getTime(), noon), 0)
  assert.equal(daysAgo(new Date(2026, 11, 19, 23, 55).getTime(), noon), 1, 'yesterday by the calendar, not by 24 hours')
})

test('full ink stays below the foreground itself; only the passing light reaches it', () => {
  assert.ok(INK_ALPHA[FULL] < 1)
  assert.equal(INK_ALPHA[PEAK], 1)
  assert.ok(INK_ALPHA[TRACE] < INK_ALPHA[LOW] && INK_ALPHA[LOW] < INK_ALPHA[HALF] && INK_ALPHA[HALF] < INK_ALPHA[FULL])
})

test('the canvas is a whole number of device pixels the browser can lay out exactly, at any screen scale', () => {
  assert.equal(wholeBacking(1920, 1), 1920)
  assert.equal(wholeBacking(1536, 1.25), 1920)
  assert.equal(wholeBacking(1920, 2), 3840)
  for (const dpr of [1, 1.25, 1.5, 1.75, 2, 2.25]) {
    for (const css of [719, 864, 1080, 1277, 1366]) {
      const b = wholeBacking(css, dpr)
      assert.ok(b <= css * dpr + 1e-6 && b > css * dpr - 8, `${css}@${dpr}: ${b}`)
      const units = (b / dpr) * 64
      assert.ok(Math.abs(units - Math.round(units)) < 1e-6, `${css}@${dpr}: ${b} is not exact`)
    }
  }
})
