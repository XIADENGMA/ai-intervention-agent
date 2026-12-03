#!/usr/bin/env node
// Red-team checks of the VS Code extension runtime, packages/vscode/i18n.js.
// The page no longer has a JS runtime: its i18n is Rust (crates/aiia-ui-core/src/i18n),
// tested by cargo test. This script loads the extension file into a sandbox and checks
// its output against fixed expectations. It exits 1 when a case fails.

import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import path from 'node:path'
import vm from 'node:vm'

const HERE = path.dirname(fileURLToPath(import.meta.url))
const ROOT = path.resolve(HERE, '..')

const VSC = path.join(ROOT, 'packages', 'vscode', 'i18n.js')
const FAKE_NOW = 1_704_164_645_000

const QUIET = process.argv.includes('--quiet')

function log(mark, label, detail = '') {
  if (QUIET && mark === 'PASS') return
  console.log(`[${mark}] ${label}${detail ? '  ' + detail : ''}`)
}

function loadI18n(i18nPath, lang = 'en', locale = {}, extraGlobals = {}) {
  const src = readFileSync(i18nPath, 'utf8')
  class FakeDate extends Date {
    constructor(...a) {
      if (a.length === 0) super(FAKE_NOW)
      else super(...a)
    }
    static now() {
      return FAKE_NOW
    }
  }
  const sandbox = {
    Date: FakeDate,
    Intl,
    JSON,
    Math,
    Map,
    Array,
    Number,
    String,
    Boolean,
    Error,
    Object,
    URLSearchParams,
    setTimeout,
    clearTimeout,
    console,
    ...extraGlobals,
  }
  sandbox.globalThis = sandbox
  sandbox.window = sandbox
  sandbox.document = undefined
  sandbox.navigator = { language: lang }
  sandbox.require = () => ({})
  vm.createContext(sandbox)
  vm.runInContext(src, sandbox)
  const api = sandbox.AIIA_I18N
  const dbg = sandbox.AIIA_I18N__test
  api.registerLocale(lang, locale)
  api.setLang(lang)
  return { api, dbg, sandbox }
}

const failures = []

function check(label, actual, expected) {
  const ok = JSON.stringify(actual) === JSON.stringify(expected)
  log(
    ok ? 'PASS' : 'FAIL',
    label,
    `-> ${JSON.stringify(actual)} (expected ${JSON.stringify(expected)})`,
  )
  if (!ok) failures.push({ label, actual, expected })
}

function checkOne(label, out, expected) {
  const ok = out.vsc === expected
  log(
    ok ? 'PASS' : 'FAIL',
    label,
    `vsc=${JSON.stringify(out.vsc)} expect=${JSON.stringify(expected)}`,
  )
  if (!ok) failures.push({ label, vsc: out.vsc, expected })
}

function runVsc(lang, locale, key, params) {
  const v = loadI18n(VSC, lang, locale).api
  return { vsc: v.t(key, params) }
}

console.log('\n=== E1-E4 formatRelativeFromNow ===')
{
  const cases = [
    ['E1 44s future', 44_000, 'in 44 seconds'],
    ['E1 45s promote', 45_000, 'in 1 minute'],
    ['E1 2699s (45 min cap)', 2_699_000, 'in 45 minutes'],
    ['E1 2700s promote hour', 2_700_000, 'in 1 hour'],
    ['E1 79200s promote day', 79_200_000, 'in 1 day'],
    ['E1 2246400s promote month', 2_246_400_000, 'in 1 month'],
    ['E1 28512000s promote year', 28_512_000_000, 'in 1 year'],
    ['E2 -45s promote', -45_000, '1 minute ago'],
    ['E2 -2700s promote', -2_700_000, '1 hour ago'],
    ['E3 MAX_SAFE delta', Number.MAX_SAFE_INTEGER, null],
    ['E4 Infinity delta handled', Infinity, null],
  ]
  const vscApi = loadI18n(VSC, 'en').api
  for (const [label, delta, expected] of cases) {
    const target = delta === Infinity ? Number.POSITIVE_INFINITY : FAKE_NOW + delta
    const v = vscApi.formatRelativeFromNow(target)
    if (expected === null) {
      const ok = typeof v === 'string' && v.length > 0
      log(ok ? 'PASS' : 'FAIL', label, `vsc=${JSON.stringify(v)}`)
      if (!ok) failures.push({ label, v })
    } else {
      checkOne(label, { vsc: v }, expected)
    }
  }
}

console.log('\n=== E5 apostrophe (DOUBLE_OPTIONAL) rules ===')
{
  const table = [
    ["E5a double-apos escape", { msg: "it''s fine" }, {}, "it's fine"],
    ['E5b quoted braces', { msg: "render '{literal}'" }, { x: 1 }, 'render {literal}'],
    [
      'E5c quoted hash in plural',
      { msg: "{n, plural, one {# item (tag '#')} other {# items (tag '#')}}" },
      { n: 1 },
      '1 item (tag #)',
    ],
    ['E5d lone apos literal', { msg: "I don't know" }, {}, "I don't know"],
    ["E5e mixed quoted+double", { msg: "I said '{''Wow!''}'" }, {}, "I said {'Wow!'}"],
    ['E5f empty quoted span', { msg: "before '{}'after" }, {}, 'before {}after'],
    ['E5g unclosed quote eats rest', { msg: "before '{abc" }, {}, 'before {abc'],
  ]
  for (const [label, locale, params, expected] of table) {
    checkOne(label, runVsc('en', locale, 'msg', params), expected)
  }
}

console.log('\n=== E6 nested ICU (3-level # scoping) ===')
{
  const locale = {
    msg:
      '{items, plural, ' +
      'one {{status, select, ' +
      'new {just added} ' +
      'done {finished} ' +
      'other {{count, plural, one {1 step} other {# steps}}}' +
      '}} ' +
      'other {# items}}',
  }
  checkOne(
    'E6a items=1 status=new',
    runVsc('en', locale, 'msg', { items: 1, status: 'new' }),
    'just added',
  )
  checkOne(
    'E6b items=1 status=other count=3',
    runVsc('en', locale, 'msg', { items: 1, status: 'other', count: 3 }),
    '3 steps',
  )
  checkOne('E6c items=5', runVsc('en', locale, 'msg', { items: 5 }), '5 items')
}

console.log('\n=== E7 LRU hard cap + partition ===')
{
  const { api, dbg } = loadI18n(VSC, 'en')
  dbg.clearIntlCaches()
  for (let i = 0; i < 100; i++) api.formatNumber(i, { maximumFractionDigits: i })
  check(
    'E7a NumberFormat bucket saturates at 50',
    dbg.getIntlCacheSize('NumberFormat'),
    50,
  )
  api.formatDate(new Date(0), { dateStyle: 'short' })
  check('E7b DateTimeFormat untouched by NF churn', dbg.getIntlCacheSize('DateTimeFormat'), 1)
}

console.log('\n=== E8 LRU eviction order ===')
{
  const { api, dbg } = loadI18n(VSC, 'en')
  dbg.clearIntlCaches()
  for (let i = 0; i < 50; i++) api.formatNumber(0, { maximumFractionDigits: i })
  api.formatNumber(0, { maximumFractionDigits: 0 })
  api.formatNumber(0, { maximumFractionDigits: 999 })
  const keys = dbg.peekIntlCacheKeys('NumberFormat')
  const hasOpt0 = keys.some((k) => k.endsWith('{"maximumFractionDigits":0}'))
  const hasOpt1 = keys.some((k) => k.endsWith('{"maximumFractionDigits":1}'))
  check('E8a touched entry survives', hasOpt0, true)
  check('E8b oldest non-touched evicted', hasOpt1, false)
  check('E8c bucket size stays at cap', keys.length, 50)
}

console.log('\n=== E9 missing-key observability ===')
{
  for (const [tag, libPath] of [['VSC', VSC]]) {
    const warnLog = []
    const captureConsole = {
      ...console,
      warn: (...args) => warnLog.push(args.map(String).join(' ')),
    }
    const { api } = loadI18n(libPath, 'en', { ok: 'hello' }, { console: captureConsole })
    api.setMissingKeyHandler(() => {
      throw new Error('boom-' + tag)
    })
    const ret = api.t('no.such.key')
    check(`E9 ${tag} returns raw key`, ret, 'no.such.key')
    check(
      `E9 ${tag} console.warn has [i18n] missing-key handler`,
      warnLog.some((l) => l.includes('missing-key handler') && l.includes('boom-' + tag)),
      true,
    )
  }
}

console.log('\n=== E10 prototype pollution ===')
{
  for (const [key, params, label] of [
    ['greet', {}, 'E10a mustache __proto__ preserved'],
    ['greet_ctor', {}, 'E10b mustache constructor preserved'],
    ['greet_toString', {}, 'E10c mustache toString preserved'],
  ]) {
    const out = runVsc(
      'en',
      {
        greet: 'hi {{__proto__}}',
        greet_ctor: 'hi {{constructor}}',
        greet_toString: 'hi {{toString}}',
      },
      key,
      params,
    )
    const expected = {
      greet: 'hi {{__proto__}}',
      greet_ctor: 'hi {{constructor}}',
      greet_toString: 'hi {{toString}}',
    }[key]
    checkOne(label, out, expected)
  }

  const vsc = loadI18n(VSC, 'en', { ui: { btn: { save: 'Save' } } }).api
  check(
    'E10d resolve proto-chain lookup returns raw key',
    vsc.t('ui.__proto__.toString'),
    'ui.__proto__.toString',
  )
}

console.log('\n=== E11 Intl cache stable-sorted key ===')
{
  const { api, dbg } = loadI18n(VSC, 'en')
  dbg.clearIntlCaches()
  api.formatNumber(1, { style: 'currency', currency: 'USD', maximumFractionDigits: 2 })
  api.formatNumber(2, { maximumFractionDigits: 2, style: 'currency', currency: 'USD' })
  api.formatNumber(3, { currency: 'USD', maximumFractionDigits: 2, style: 'currency' })
  check(
    'E11a three permutations collapse to one bucket entry',
    dbg.getIntlCacheSize('NumberFormat'),
    1,
  )
}

console.log('\n=== R5 apostrophe + plural mix ===')
{
  const locale = {
    msg:
      "You have {count, plural, one {# task (don''t forget!)} other {# tasks: '{#total}' = #}}",
  }
  checkOne(
    'R5a count=1 apostrophe in one',
    runVsc('en', locale, 'msg', { count: 1 }),
    "You have 1 task (don't forget!)",
  )
  checkOne(
    'R5b count=5 quoted #total literal + trailing # expands',
    runVsc('en', locale, 'msg', { count: 5 }),
    'You have 5 tasks: {#total} = 5',
  )
}

console.log('\n=== R6 PluralRules LRU ===')
{
  const { api, dbg } = loadI18n(VSC, 'en')
  dbg.clearIntlCaches()
  const tags = []
  for (let i = 0; i < 30; i++) tags.push('en-' + i.toString(36).toUpperCase())
  for (const tag of tags) {
    api.setLang(tag)
    api.registerLocale(tag, { m: '{c, plural, one {# item} other {# items}}' })
    api.t('m', { c: 1 })
  }
  const size = dbg.getPluralRulesCacheSize()
  check('R6 PluralRules cache bounded ≤ 16', size <= 16 && size > 0, true)
}

console.log('\n=== E12 selectordinal ===')
{

  const ordinalLocale = {
    msg:
      '{n, selectordinal, ' +
      'one {#st} two {#nd} few {#rd} other {#th}' +
      '}',
  }
  const cases = [
    [1, '1st'],
    [2, '2nd'],
    [3, '3rd'],
    [4, '4th'],
    [11, '11th'],
    [12, '12th'],
    [13, '13th'],
    [21, '21st'],
    [22, '22nd'],
    [23, '23rd'],
    [101, '101st'],
    [111, '111th'],
    [121, '121st'],
  ]
  for (const [n, expected] of cases) {
    checkOne(`E12a en n=${n}`, runVsc('en', ordinalLocale, 'msg', { n }), expected)
  }

  for (const n of [1, 2, 3, 21, 101]) {
    checkOne(`E12b zh-CN n=${n}`, runVsc('zh-CN', ordinalLocale, 'msg', { n }), `${n}th`)
  }

  const exactLocale = {
    msg: '{n, selectordinal, =0 {first-ever} one {#st} other {#th}}',
  }
  checkOne('E12c exact =0 beats other', runVsc('en', exactLocale, 'msg', { n: 0 }), 'first-ever')
  checkOne('E12d exact =0 non-match falls through', runVsc('en', exactLocale, 'msg', { n: 1 }), '1st')

  const cardinalLocale = { msg: '{n, plural, one {# item} other {# items}}' }
  const { api: api12, dbg: dbg12 } = loadI18n(VSC, 'en', ordinalLocale)
  dbg12.clearIntlCaches()
  api12.t('msg', { n: 1 })
  api12.registerLocale('en', cardinalLocale)
  api12.t('msg', { n: 1 })
  check('E12e cardinal PluralRules cache populated', dbg12.getPluralRulesCacheSize() >= 1, true)
  check('E12f ordinal PluralRules cache populated', dbg12.getPluralRulesOrdinalCacheSize() >= 1, true)
}

console.log('\n=== E13 cycle-safe cache key ===')
{
  const { api, dbg } = loadI18n(VSC, 'en')
  dbg.clearIntlCaches()

  const a = { style: 'decimal', context: null }
  a.context = a
  const out13a = api.formatNumber(1, a)
  check('E13a cycle: formatNumber returns a formatted string', out13a, '1')
  check('E13b cycle: NumberFormat bucket has exactly one entry', dbg.getIntlCacheSize('NumberFormat'), 1)

  const b = { style: 'decimal', note: 'extra' }
  b.note = b
  api.formatNumber(1, b)
  check(
    'E13c cycle: distinct shapes → distinct cache entries',
    dbg.getIntlCacheSize('NumberFormat') >= 2,
    true,
  )

  dbg.clearIntlCaches()
  api.formatNumber(1, { minimumIntegerDigits: 2, bigMarker: 1n })
  api.formatNumber(1, { minimumIntegerDigits: 2, bigMarker: 2n })
  check(
    'E13d BigInt in options produces distinct cache entries',
    dbg.getIntlCacheSize('NumberFormat'),
    2,
  )

  dbg.clearIntlCaches()
  const fixed = new Date('2025-01-01T00:00:00.000Z')
  api.formatNumber(1, { style: 'decimal', anchoredAt: fixed })
  api.formatNumber(1, { style: 'decimal', anchoredAt: new Date(fixed.getTime()) })
  check(
    'E13e Date toJSON canonicalisation collapses to one cache entry',
    dbg.getIntlCacheSize('NumberFormat'),
    1,
  )
}

console.log('\n=== E14 non-string resolve warn-once ===')
{
  for (const [tag, libPath] of [['VSC', VSC]]) {
    const warnLog = []
    const captureConsole = {
      ...console,
      warn: (...args) => warnLog.push(args.map(String).join(' ')),
    }
    const { api, dbg } = loadI18n(
      libPath,
      'en',
      { aiia: { foo: { bar: 'deep' } } },
      { console: captureConsole },
    )
    dbg.resetNonStringHits()

    api.t('aiia.foo')
    api.t('aiia.foo')
    api.t('aiia.foo')
    check(
      `E14 ${tag} warn-once: exactly 1 warn per (lang,key)`,
      warnLog.filter((l) => l.toLowerCase().includes('non-string')).length,
      1,
    )
    check(
      `E14 ${tag} warn contains key + hint`,
      warnLog[0].includes('aiia.foo') && warnLog[0].toLowerCase().includes('deeper key'),
      true,
    )

    const hits = dbg.getNonStringHits()
    check(
      `E14 ${tag} hits roundtrip through getNonStringHits`,
      hits.length === 1 && hits[0].key === 'aiia.foo' && hits[0].type === 'object',
      true,
    )

    dbg.resetNonStringHits()
    api.setStrict(true)
    let thrown = null
    try {
      api.t('aiia.foo')
    } catch (e) {
      thrown = e
    }
    api.setStrict(false)
    check(
      `E14 ${tag} strict mode throws non-string error`,
      thrown != null && /non-string resolve/i.test(thrown.message) && /aiia\.foo/.test(thrown.message),
      true,
    )
  }
}

console.log('\n=== E16 wrapBidi FSI/PDI ===')
{
  const FSI = '\u2068'
  const PDI = '\u2069'
  for (const [tag, libPath] of [['VSC', VSC]]) {
    const { api } = loadI18n(libPath, 'en', {})
    check(`E16 ${tag} wraps plain string`, api.wrapBidi('Ada'), FSI + 'Ada' + PDI)
    check(`E16 ${tag} null → empty`, api.wrapBidi(null), '')
    check(`E16 ${tag} undefined → empty`, api.wrapBidi(undefined), '')
    check(`E16 ${tag} missing arg → empty`, api.wrapBidi(), '')
    check(`E16 ${tag} empty string → empty`, api.wrapBidi(''), '')
    check(`E16 ${tag} coerces number`, api.wrapBidi(42), FSI + '42' + PDI)
    check(`E16 ${tag} idempotent on wrapped input`, api.wrapBidi(FSI + 'x' + PDI), FSI + 'x' + PDI)
    check(
      `E16 ${tag} RTL segment gets its own isolate`,
      api.wrapBidi('עברית'),
      FSI + 'עברית' + PDI,
    )
  }
}

console.log('\n=== E17 ICU AST compile cache ===')
{
  for (const [tag, libPath] of [['VSC', VSC]]) {
    const { api, dbg } = loadI18n(libPath, 'en', {
      msg: '{n, plural, one {# item} other {# items}}',
      hello: 'Hello {{name}}',
      literal: 'no placeholders at all',
    })

    check(
      `E17 ${tag} debug hooks present`,
      typeof dbg.getIcuCompileCacheSize === 'function' &&
        typeof dbg.peekIcuCompileKeys === 'function',
      true,
    )

    dbg.clearIntlCaches()
    for (let i = 0; i < 8; i++) api.t('msg', { n: i })
    check(`E17 ${tag} hot-hit pins at 1`, dbg.getIcuCompileCacheSize(), 1)

    dbg.clearIntlCaches()
    for (let i = 0; i < 8; i++) api.t('literal')
    check(`E17 ${tag} fast-path literal not cached`, dbg.getIcuCompileCacheSize(), 0)

    dbg.clearIntlCaches()
    api.t('hello', { name: 'Ada' })
    check(`E17 ${tag} mustache template counted as trivial entry`, dbg.getIcuCompileCacheSize(), 1)

    dbg.clearIntlCaches()
    check(`E17 ${tag} clear empties ICU bucket`, dbg.getIcuCompileCacheSize(), 0)
  }

  {
    const bundle = {}
    for (let i = 0; i < 400; i++) {
      bundle['k' + i] = 'row ' + i + ' — {n, plural, one {# a-' + i + '} other {# b-' + i + '}}'
    }
    const vsc = loadI18n(VSC, 'en', bundle)
    for (let j = 0; j < 400; j++) vsc.api.t('k' + j, { n: 1 })
    const sizeVsc = vsc.dbg.getIcuCompileCacheSize()
    log(
      sizeVsc <= 256 && sizeVsc >= 200 ? 'PASS' : 'FAIL',
      'E17 VSC LRU cap 256 enforced',
      `size=${sizeVsc}`,
    )
    if (sizeVsc > 256 || sizeVsc < 200) {
      failures.push({ label: 'E17 VSC LRU cap', actual: sizeVsc, expected: '<=256, >=200' })
    }
  }
}

console.log('\n=== E18 smoke fuzz ===')
{

  const mines = [

    [
      "{n, plural, =0 {It''s none} one {# thing here} other {# ''{items}'' left}}",
      { n: 0 },
      "It's none",
    ],
    [
      "{n, plural, =0 {It''s none} one {# thing here} other {# ''{items}'' left}}",
      { n: 3 },
      "3 '{items}' left",
    ],

    [
      '{items, plural, one {{status, select, ok {one ok} other {one {count, plural, one {1 step} other {# steps}}}}} other {# items}}',
      { items: 1, status: 'other', count: 5 },
      'one 5 steps',
    ],

    ['{n, selectordinal, =1 {first!} one {#st} two {#nd} few {#rd} other {#th}}', { n: 1 }, 'first!'],
    ['{n, selectordinal, =1 {first!} one {#st} two {#nd} few {#rd} other {#th}}', { n: 2 }, '2nd'],

    ['Hello {{name}}!', { name: 'Ada' }, 'Hello Ada!'],

    ['just a literal', {}, 'just a literal'],
  ]
  for (const [tpl, params, expected] of mines) {
    const vscApi = loadI18n(VSC, 'en', { k: tpl }).api
    const v = vscApi.t('k', params)
    const valueOk = v === expected
    log(
      valueOk ? 'PASS' : 'FAIL',
      `E18 ${tpl.slice(0, 38).replace(/\n/g, ' ')}…`,
      `vsc=${JSON.stringify(v)} expect=${JSON.stringify(expected)}`,
    )
    if (!valueOk) {
      failures.push({ label: 'E18 fuzz mine', tpl, params, vsc: v, expected })
    }
  }
}

console.log('\n=== BP output sanity ===')
{
  const locale = {
    greet: 'Hello, {{name}}!',
    apos: "Don''t forget: render '{literal}'",
    nested:
      '{items, plural, one {{status, select, other {{count, plural, one {1 step} other {# steps}}}}} other {# items}}',
  }
  for (const [key, params, label, expected] of [
    ['greet', { name: 'Ada' }, 'BP greet', 'Hello, Ada!'],
    ['apos', {}, 'BP apos', "Don't forget: render {literal}"],
    ['nested', { items: 1, status: 'other', count: 4 }, 'BP nested one', '4 steps'],
    ['nested', { items: 7 }, 'BP nested other', '7 items'],
  ]) {
    checkOne(label, runVsc('en', locale, key, params), expected)
  }
}

console.log(
  `\n=== SUMMARY ===\n${failures.length === 0 ? 'ALL RED-TEAM CASES PASS' : failures.length + ' failures'}`,
)
if (failures.length) {
  console.log(JSON.stringify(failures, null, 2))
  process.exit(1)
}
