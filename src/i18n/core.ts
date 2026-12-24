// Kryoto's language layer: one small module copied into every app.
//
//   kryo.to       lib/i18n/core.ts        (the source: edit it here)
//   Desktop       src/i18n/core.ts        (copied by `pnpm sync:i18n` in kryo.to)
//
// It imports nothing, so each app keeps it beside its own catalogs. It does three
// things: reads a message ("{count, plural, one {# game} other {# games}}"), fills
// it in for one language, and falls back to English for anything missing or
// broken, so a missing translation never shows a key and never breaks a page.
//
// The message format is a small part of ICU MessageFormat, on purpose:
//
//   {name}                                  a value; numbers are written the language's way
//   {count, plural, =0 {...} one {...} other {...}}
//                                           # inside a branch is the number
//   <b>words</b>, <link>words</link>        a marked piece the app draws (bold, a link)
//
// Nothing else. A translator who types a brace by mistake gets English back for
// that one line (and `pnpm check:messages` names it), never a broken page.

/** One language's messages, flat: "nav.more": "More". */
export type Catalog = Record<string, string>

/** Values a message can use. */
export type Vars = Record<string, string | number | null | undefined>

/** A message drawn into pieces: plain text, or a marked piece (`<link>...</link>`). */
export type Part = string | { tag: string; children: Part[] }

type Node =
  | { kind: 'text'; text: string }
  | { kind: 'var'; name: string }
  | { kind: 'hash' }
  | { kind: 'plural'; name: string; branches: Record<string, Node[]> }
  | { kind: 'tag'; name: string; children: Node[] }

/** The made-up language that stretches every string by about 30% and adds accents, for checking layouts. */
export const PSEUDO_LANGUAGE = 'en-XA'

const parsed = new Map<string, Node[] | null>()

/** Read a message, or null when it is not well formed. Cached. */
export function parseMessage(message: string): Node[] | null {
  const hit = parsed.get(message)
  if (hit !== undefined) return hit
  let result: Node[] | null
  try {
    const reader = { s: message, i: 0 }
    result = readNodes(reader, null, false)
    if (reader.i < message.length) result = null
  } catch {
    result = null
  }
  if (parsed.size > 5000) parsed.clear()
  parsed.set(message, result)
  return result
}

type Reader = { s: string; i: number }

function fail(): never {
  throw new Error('bad message')
}

/** Read until `}` (inside a plural branch) or `</tag>` (inside a tag), or the end. */
function readNodes(r: Reader, closeTag: string | null, inBranch: boolean): Node[] {
  const out: Node[] = []
  let text = ''
  const flush = () => {
    if (text) out.push({ kind: 'text', text })
    text = ''
  }
  while (r.i < r.s.length) {
    const c = r.s[r.i]!
    if (c === '}') {
      if (!inBranch) fail()
      flush()
      return out
    }
    if (c === '{') {
      flush()
      out.push(readArgument(r))
      continue
    }
    if (c === '#' && inBranch) {
      flush()
      out.push({ kind: 'hash' })
      r.i++
      continue
    }
    if (c === '<') {
      const close = /^<\/([a-z][a-z0-9]*)>/i.exec(r.s.slice(r.i))
      if (close) {
        if (close[1] !== closeTag) fail()
        flush()
        r.i += close[0].length
        return out
      }
      const open = /^<([a-z][a-z0-9]*)>/i.exec(r.s.slice(r.i))
      if (open) {
        flush()
        r.i += open[0].length
        const name = open[1]!
        const children = readNodes(r, name, false)
        out.push({ kind: 'tag', name, children })
        continue
      }
    }
    text += c
    r.i++
  }
  if (closeTag || inBranch) fail()
  flush()
  return out
}

function readArgument(r: Reader): Node {
  r.i++ // {
  const end = r.s.indexOf('}', r.i)
  const head = /^\s*([a-zA-Z_][\w]*)\s*(?:,\s*(plural)\s*,)?/.exec(r.s.slice(r.i))
  if (!head) fail()
  const name = head[1]!
  if (!head[2]) {
    // A plain value: {name}
    r.i += head[0].length
    while (r.s[r.i] === ' ') r.i++
    if (r.s[r.i] !== '}' || end < 0) fail()
    r.i++
    return { kind: 'var', name }
  }
  r.i += head[0].length
  const branches: Record<string, Node[]> = {}
  for (;;) {
    while (/\s/.test(r.s[r.i] ?? '')) r.i++
    if (r.s[r.i] === '}') {
      r.i++
      break
    }
    const key = /^(=\d+|zero|one|two|few|many|other)\s*\{/.exec(r.s.slice(r.i))
    if (!key) fail()
    r.i += key[0].length
    branches[key[1]!] = readNodes(r, null, true)
    if (r.s[r.i] !== '}') fail()
    r.i++
  }
  if (!branches.other) fail()
  return { kind: 'plural', name, branches }
}

const pluralRules = new Map<string, Intl.PluralRules>()
const numberFormats = new Map<string, Intl.NumberFormat>()

/** The locale `Intl` should use: the pseudo language writes numbers like English. */
export function intlLocale(language: string): string {
  return language === PSEUDO_LANGUAGE ? 'en' : language
}

function plural(language: string, n: number): string {
  const locale = intlLocale(language)
  let rules = pluralRules.get(locale)
  if (!rules) {
    try {
      rules = new Intl.PluralRules(locale)
    } catch {
      rules = new Intl.PluralRules('en')
    }
    pluralRules.set(locale, rules)
  }
  return rules.select(n)
}

/** A number written the language's way: 1,234 in English, 1234 or 1.234 in Spanish. */
export function formatNumber(language: string, n: number): string {
  const locale = intlLocale(language)
  let format = numberFormats.get(locale)
  if (!format) {
    try {
      // Italian and Hungarian: newer language data writes 1500, older 1.500, so the
      // server and the browser disagreed on the same page. Always the point (or space).
      format = /^(it|hu)(-|$)/.test(locale) ? new Intl.NumberFormat(locale, { useGrouping: true }) : new Intl.NumberFormat(locale)
    } catch {
      format = new Intl.NumberFormat('en')
    }
    numberFormats.set(locale, format)
  }
  return format.format(n)
}

/** Languages read from right to left (this file imports nothing; languages.ts has the same list). */
const RIGHT_TO_LEFT = /^(ar|he|fa|ur|ps|yi|dv|sd|ug|ckb)(-|$)/
/** What makes a value read from left to right: Latin with its accents, Greek, Cyrillic, and money ("$120" was drawn "120$"). */
const LEFT_TO_RIGHT = /[A-Za-z\u00c0-\u024f\u0370-\u052f$\u00a3\u20ac]/

/**
 * A size, a name or a game's title in an Arabic or Hebrew sentence stands apart
 * from the words around it (Unicode's isolate marks, which nobody sees). Without
 * them "{free} free of {total}" was drawn with the numbers torn from their GB,
 * and a sentence that began with a Latin title ran the wrong way.
 */
function valueText(language: string, value: Vars[string]): string {
  if (value === null || value === undefined) return ''
  if (typeof value === 'number') return formatNumber(language, value)
  return RIGHT_TO_LEFT.test(language) && LEFT_TO_RIGHT.test(value) ? `\u2068${value}\u2069` : value
}

/** The K// in an Arabic or Hebrew sentence keeps its slashes behind it: before a word of theirs it was drawn "//K". */
const ownText = (language: string, text: string) => (RIGHT_TO_LEFT.test(language) ? text.replaceAll('K//', 'K//\u200e') : text)

function render(nodes: Node[], language: string, vars: Vars, count: number | null): Part[] {
  const out: Part[] = []
  const push = (part: Part) => {
    const last = out[out.length - 1]
    if (typeof part === 'string' && typeof last === 'string') out[out.length - 1] = last + part
    else if (part !== '') out.push(part)
  }
  for (const node of nodes) {
    if (node.kind === 'text') push(ownText(language, node.text))
    else if (node.kind === 'var') push(valueText(language, vars[node.name]))
    else if (node.kind === 'hash') push(count === null ? '#' : formatNumber(language, count))
    else if (node.kind === 'tag') out.push({ tag: node.name, children: render(node.children, language, vars, count) })
    else {
      const raw = vars[node.name]
      const n = typeof raw === 'number' ? raw : Number(raw)
      const value = Number.isFinite(n) ? n : 0
      const branch = node.branches[`=${value}`] ?? node.branches[plural(language, value)] ?? node.branches.other ?? []
      for (const part of render(branch, language, vars, value)) push(part)
    }
  }
  return out
}

/** The parts as plain text: a marked piece keeps its words. */
export function partsText(parts: Part[]): string {
  let out = ''
  for (const part of parts) out += typeof part === 'string' ? part : partsText(part.children)
  return out
}

/** Every value name a message uses, with `plural` for plural ones. */
export function messageVars(nodes: Node[], into: Map<string, 'value' | 'plural'> = new Map()): Map<string, 'value' | 'plural'> {
  for (const node of nodes) {
    if (node.kind === 'var') {
      if (!into.has(node.name)) into.set(node.name, 'value')
    } else if (node.kind === 'plural') {
      into.set(node.name, 'plural')
      for (const branch of Object.values(node.branches)) messageVars(branch, into)
    } else if (node.kind === 'tag') messageVars(node.children, into)
  }
  return into
}

/** Every marked piece a message uses, in order of first appearance. */
export function messageTags(nodes: Node[], into: string[] = []): string[] {
  for (const node of nodes) {
    if (node.kind === 'tag') {
      if (!into.includes(node.name)) into.push(node.name)
      messageTags(node.children, into)
    } else if (node.kind === 'plural') for (const branch of Object.values(node.branches)) messageTags(branch, into)
  }
  return into
}

function pluralForms(nodes: Node[], into: string[][] = []): string[][] {
  for (const node of nodes) {
    if (node.kind === 'plural') {
      into.push(Object.keys(node.branches))
      for (const branch of Object.values(node.branches)) pluralForms(branch, into)
    } else if (node.kind === 'tag') pluralForms(node.children, into)
  }
  return into
}

const neededForms = new Map<string, string[]>()

/**
 * The plural forms a language needs for whole numbers people see ("one", "other";
 * Russian adds "few" and "many"). Spanish's "many" is only for exact millions
 * ("1 millón de"), so it is not asked for: "other" covers it well enough.
 */
export function pluralCategories(language: string): string[] {
  const hit = neededForms.get(language)
  if (hit) return hit
  const forms = new Set<string>(['other'])
  for (let n = 0; n <= 1000; n++) forms.add(plural(language, n))
  const out = [...forms]
  neededForms.set(language, out)
  return out
}

/**
 * Why a translation cannot be used in place of its English, or an empty list.
 * The same rules decide at runtime (a translation that fails falls back to
 * English), in `pnpm check:messages` and on the translator page before saving.
 */
export function translationProblems(english: string, translated: string, language: string): string[] {
  const source = parseMessage(english)
  const target = parseMessage(translated)
  if (!target) return ['The braces { } or tags < > do not match up.']
  if (!source) return []
  const problems: string[] = []
  const want = messageVars(source)
  const have = messageVars(target)
  for (const [name, kind] of want) {
    if (!have.has(name)) problems.push(`{${name}} is missing.`)
    else if (kind === 'plural' && have.get(name) !== 'plural') problems.push(`{${name}} should be a plural, like the English.`)
  }
  for (const name of have.keys()) if (!want.has(name)) problems.push(`{${name}} is not in the English: keep the names in braces as they are.`)
  const wantTags = messageTags(source)
  const haveTags = messageTags(target)
  for (const tag of wantTags) if (!haveTags.includes(tag)) problems.push(`<${tag}>...</${tag}> is missing.`)
  for (const tag of haveTags) if (!wantTags.includes(tag)) problems.push(`<${tag}> is not in the English.`)
  const needed = pluralCategories(language)
  for (const forms of pluralForms(target)) {
    for (const form of needed) {
      if (form !== 'other' && !forms.includes(form) && !(form === 'one' && forms.includes('=1'))) {
        problems.push(`A plural needs a "${form}" form in this language.`)
      }
    }
  }
  return [...new Set(problems)]
}

const ACCENTS: Record<string, string> = {
  a: 'á', b: 'ƀ', c: 'ç', d: 'ð', e: 'é', f: 'ƒ', g: 'ĝ', h: 'ĥ', i: 'í', j: 'ĵ', k: 'ķ', l: 'ļ', m: 'ɱ',
  n: 'ñ', o: 'ó', p: 'þ', q: 'ǫ', r: 'ŕ', s: 'š', t: 'ţ', u: 'ú', v: 'ṽ', w: 'ŵ', x: 'ẋ', y: 'ý', z: 'ž',
  A: 'Á', B: 'Ɓ', C: 'Ç', D: 'Ð', E: 'É', F: 'Ƒ', G: 'Ĝ', H: 'Ĥ', I: 'Í', J: 'Ĵ', K: 'Ķ', L: 'Ļ', M: 'Ṁ',
  N: 'Ñ', O: 'Ó', P: 'Þ', Q: 'Ǫ', R: 'Ŕ', S: 'Š', T: 'Ţ', U: 'Ú', V: 'Ṽ', W: 'Ŵ', X: 'Ẋ', Y: 'Ý', Z: 'Ž',
}

function accent(text: string): string {
  let out = ''
  for (const c of text) out += ACCENTS[c] ?? c
  return out
}

function letterCount(nodes: Node[]): number {
  let n = 0
  for (const node of nodes) {
    if (node.kind === 'text') n += node.text.replace(/\s/g, '').length
    else if (node.kind === 'tag') n += letterCount(node.children)
    else if (node.kind === 'plural') n += letterCount(node.branches.other ?? [])
  }
  return n
}

/** Accents on every letter, and the message about 30% longer at its end. */
function pseudoMessage(nodes: Node[]): Node[] {
  const pad = Math.ceil(letterCount(nodes) * 0.3)
  const out = pseudoNodes(nodes)
  return pad > 0 ? [...out, { kind: 'text', text: '·'.repeat(pad) }] : out
}

function pseudoNodes(nodes: Node[]): Node[] {
  return nodes.map((node): Node => {
    if (node.kind === 'text') return { kind: 'text', text: accent(node.text) }
    if (node.kind === 'tag') return { ...node, children: pseudoNodes(node.children) }
    if (node.kind === 'plural') {
      const branches: Record<string, Node[]> = {}
      for (const [key, branch] of Object.entries(node.branches)) branches[key] = pseudoNodes(branch)
      return { ...node, branches }
    }
    return node
  })
}

export type Translator = {
  /** The language the messages are in. */
  language: string
  /** The message as plain text, filled in. Marked pieces keep their words. */
  t: (key: string, vars?: Vars) => string
  /** The message as parts, so an app can draw `<link>` as a link. */
  parts: (key: string, vars?: Vars) => Part[]
  /** Whether this language has its own words for the key (not the English fallback). */
  translated: (key: string) => boolean
  /** Whether the key exists at all (in English). For labels kept as data, which fall back to their own text. */
  has: (key: string) => boolean
}

/**
 * A translator for one language. `messages` is that language's catalog (null for
 * English), `english` the source catalog every key falls back to. A key missing
 * from both comes back as the key itself, which `pnpm check:messages` prevents.
 */
export function createTranslator(language: string, messages: Catalog | null, english: Catalog): Translator {
  const pseudo = language === PSEUDO_LANGUAGE
  const pick = (key: string): { nodes: Node[]; own: boolean } | null => {
    const source = english[key]
    const own = messages?.[key]
    if (own !== undefined && own !== '' && source !== undefined && !pseudo) {
      const nodes = parseMessage(own)
      // A translation whose values or marks do not match the English is not
      // used: English is better than a sentence with a hole in it.
      if (nodes && translationProblems(source, own, language).length === 0) return { nodes, own: true }
    }
    if (source === undefined) return null
    const nodes = parseMessage(source)
    if (!nodes) return { nodes: [{ kind: 'text', text: source }], own: false }
    return { nodes: pseudo ? pseudoMessage(nodes) : nodes, own: pseudo }
  }
  const parts = (key: string, vars: Vars = {}): Part[] => {
    const found = pick(key)
    if (!found) return [key]
    return render(found.nodes, language, vars, null)
  }
  return {
    language,
    parts,
    t: (key, vars) => partsText(parts(key, vars)),
    translated: (key) => pick(key)?.own === true,
    has: (key) => english[key] !== undefined,
  }
}

/**
 * How much of the English a language has, from 0 to 1: keys with a usable
 * translation over keys in the English. What decides whether staff may open a
 * language to players (see `OPEN_AT` in languages.ts).
 */
export function completeness(english: Catalog, messages: Catalog | null, language: string): number {
  const keys = Object.keys(english)
  if (!keys.length) return 1
  if (language === 'en' || language === PSEUDO_LANGUAGE) return 1
  if (!messages) return 0
  let done = 0
  for (const key of keys) {
    const own = messages[key]
    if (own && translationProblems(english[key]!, own, language).length === 0) done++
  }
  return done / keys.length
}

/** Two catalogs as one: `over` wins key by key (the translator page's saved words over the files). */
export function mergeCatalogs(base: Catalog | null, over: Catalog | null): Catalog {
  const out: Catalog = { ...(base ?? {}) }
  if (over) for (const [key, text] of Object.entries(over)) if (text) out[key] = text
  return out
}
