// Records the translation lookup of `i18n.js`.
//
//     LC_ALL=en_US.UTF-8 node tools/golden/js/ui_i18n.mjs
//
// Writes contract/vectors/ui_i18n.json(.gz). Replayed by crates/aiia-ui-core/tests/vectors_ui_i18n.rs.
//
// The recorder runs the real file in a Node `vm` context against a small fake page. The file keeps
// its helpers inside an IIFE, so the recorder adds one line that lists them next to the public
// calls. Nothing else changes.
//
// `Intl` is the one thing that Rust cannot run. The page asks `Intl.PluralRules` and
// `Intl.NumberFormat` only. The recorder gives the page a guarded copy of both, which fails when
// it is asked about a number that the table (`intl`) does not hold, so every answer that the
// vectors depend on is in the table, and the Rust replay answers from the same table.
//
// Sections:
//
// * `intl`: the plural category (cardinal and ordinal) and the formatted text of many numbers.
// * `normalize_lang`, `lang_to_dir`, `detect`: which language the page speaks.
// * `escape`, `unescape`, `blocks`, `options`, `hash`, `mustache`, `select`, `render_blocks`:
//   the helpers of the message format, one by one.
// * `messages`: a template through `t(key, params)`, which is what the page calls.
// * `real`: every key of the locale files, with no arguments and with arguments.
// * `scripts`: lists of operations (register, set the language, `t`, `init`, loads, answers of the
//   server, `translateDOM`) with the state of the page after each.
// * `dom`: `translateDOM` over a fake page.
// * `relative`, `relative_time`, `list`, `bidi`: the formats that need no `Intl`.
// * `uri`: `encodeURIComponent`, which builds the address of a locale file.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { attempt, enc, PAGE_JS, requireEnUs, rng, TRICKY_CHARS, unique, writeVectors } from "./_ui.mjs";

requireEnUs();

const FILE = path.join(PAGE_JS, "i18n.js");
const source = fs.readFileSync(FILE, "utf8");
const HELPER_MARKER = "    DEFAULT_LANG: DEFAULT_LANG\n  }";
if (!source.includes(HELPER_MARKER)) throw new Error("i18n.js changed: the helper list has no place to go");
const patched = source.replace(
  HELPER_MARKER,
  `    DEFAULT_LANG: DEFAULT_LANG,
    __helpers: {
      langToDir: langToDir,
      escapeApostrophes: _icuEscapeApostrophes,
      unescapePua: _icuUnescapePua,
      findBlock: _findIcuBlock,
      parseOptions: _parseIcuOptions,
      replaceHash: _replaceHashAtDepth0,
      interpolate: _interpolateMustache,
      selectPlural: _selectPluralOption,
      selectSelect: _selectSelectOption,
      renderIcu: _renderIcu
    }
  }`,
);

const LOCALE_DIR = path.join(PAGE_JS, "..", "locales");
const readLocale = (name) => JSON.parse(fs.readFileSync(path.join(LOCALE_DIR, name), "utf8"));
const REAL = {
  en: readLocale("en.json"),
  "zh-CN": readLocale("zh-CN.json"),
  "zh-TW": readLocale("zh-TW.json"),
  pseudo: readLocale("_pseudo/pseudo.json"),
};
const LANGS = ["en", "zh-CN", "zh-TW", "pseudo"];

const r = rng(0x1a8e11);
const data = { recorded_by: "tools/golden/js/ui_i18n.mjs", node: process.version };

// --- the numbers that the page may ask `Intl` about

const NUMBERS = [
  0, -0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30,
  31, 32, 33, 42, 99, 100, 101, 102, 103, 111, 112, 113, 121, 1000, 1001, 1011, 10000, 100000, 1000000, 1500000,
  1000000000, 2147483647, 9007199254740991, 1e21, 0.1, 0.5, 1.5, 2.5, 0.01, 1.1, 2.2, 10.5, 123.456, 1e-7, 1.0000001,
  -1, -2, -5, -11, -21, -1.5, -0.5, -1000, -123.456,
];
const numKey = (n) => (Object.is(n, -0) ? "-0" : String(n));
const NUMBER_SET = new Set(NUMBERS.map(numKey));
const guard = (n) => {
  if (!NUMBER_SET.has(numKey(n))) throw new Error(`the table has no number ${numKey(n)}`);
};
function makeIntl(rtfCalls) {
  class PluralRules {
    constructor(lang, options) {
      this.real = new Intl.PluralRules(lang, options);
    }
    select(n) {
      guard(n);
      return this.real.select(n);
    }
  }
  class NumberFormat {
    constructor(lang, options) {
      this.real = new Intl.NumberFormat(lang, options);
    }
    format(n) {
      guard(n);
      return this.real.format(n);
    }
  }
  const classes = { PluralRules, NumberFormat };
  // The page hands a number and a unit to `Intl.RelativeTimeFormat`, and that is all the recorder needs
  // from it: the sign of a zero is part of what the page hands over, and the text hides it.
  if (rtfCalls) {
    classes.RelativeTimeFormat = class RelativeTimeFormat {
      format(n, unit) {
        rtfCalls.push([n, unit]);
        return `${numKey(n)}|${unit}`;
      }
    };
  }
  return classes;
}

data.intl = { numbers: NUMBERS.map(enc), plural: {}, number: {} };
for (const lang of LANGS) {
  const cardinal = new Intl.PluralRules(lang);
  const ordinal = new Intl.PluralRules(lang, { type: "ordinal" });
  const numbers = new Intl.NumberFormat(lang);
  data.intl.plural[lang] = {
    cardinal: NUMBERS.map((n) => cardinal.select(n)),
    ordinal: NUMBERS.map((n) => ordinal.select(n)),
  };
  data.intl.number[lang] = NUMBERS.map((n) => numbers.format(n));
}

// --- a fake page around the real file

class FakeDate extends Date {
  static now() {
    return 1_700_000_000_000;
  }
}

function makeElement(selector, index, attrs, log) {
  const element = {
    getAttribute: (name) => (Object.prototype.hasOwnProperty.call(attrs, name) ? attrs[name] : null),
    setAttribute: (name, value) => log.push([selector, index, `attr:${name}`, value]),
  };
  for (const prop of ["textContent", "innerHTML", "title", "placeholder", "alt", "value"]) {
    Object.defineProperty(element, prop, {
      set: (value) => log.push([selector, index, `prop:${prop}`, value]),
      get: () => undefined,
    });
  }
  return element;
}

// `spec` maps a selector to a list of attribute maps.
function makeRoot(spec, queries, log) {
  return {
    querySelectorAll: (selector) => {
      queries.push(selector);
      return (spec[selector] ?? []).map((attrs, index) => makeElement(selector, index, attrs, log));
    },
  };
}

function makeWorld(config = {}) {
  const warns = [];
  const fetchLog = [];
  const waiting = [];
  const settled = [];
  const domQueries = [];
  const domLog = [];
  const handlerCalls = [];
  const store = new Map(Object.entries(config.stored ?? {}));
  const docEl = { lang: "", dir: "" };
  const document = {
    documentElement: docEl,
    ...makeRoot(config.dom ?? {}, domQueries, domLog),
  };
  const sandbox = {
    console: {
      warn: (...args) => warns.push(args.map((arg) => String(arg)).join(" ")),
      debug() {},
      log() {},
      error() {},
    },
    Intl: config.no_intl ? undefined : makeIntl(config.rtf_calls),
    URLSearchParams,
    Date: FakeDate,
    document,
    navigator: config.navigator === undefined ? undefined : { language: config.navigator },
    localStorage: {
      getItem: (key) => {
        if (config.get_throws) throw new Error("denied");
        return store.has(key) ? store.get(key) : null;
      },
      setItem: (key, value) => {
        if (config.set_throws) throw new Error("quota");
        store.set(key, String(value));
      },
    },
    fetch: (url, init) => {
      fetchLog.push({ url, init });
      return new Promise((resolve, reject) => waiting.push({ resolve, reject }));
    },
    setTimeout,
    clearTimeout,
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  sandbox.location = { search: config.search ?? "", href: "http://localhost/", origin: "http://localhost" };
  if (config.page_lang !== undefined) sandbox.__AIIA_I18N_LANG = config.page_lang;
  if (config.versions !== undefined) sandbox.AIIA_LOCALE_VERSIONS = config.versions;
  const context = vm.createContext(sandbox);
  vm.runInContext(patched, context, { filename: FILE });
  const api = sandbox.AIIA_I18N;
  return {
    api,
    helpers: api.__helpers,
    test: sandbox.AIIA_I18N__test,
    sandbox,
    warns,
    fetchLog,
    waiting,
    settled,
    domQueries,
    domLog,
    handlerCalls,
    store,
    docEl,
    nextId: 1,
  };
}

async function flush() {
  for (let i = 0; i < 12; i += 1) await Promise.resolve();
  await new Promise((resolve) => setImmediate(resolve));
}

const entries = (object) => Object.entries(object).map(([key, value]) => [key, value]);

function snapshot(world) {
  return {
    lang: world.api.getLang(),
    langs: world.api.getAvailableLangs(),
    stats: entries(world.api.getMissingKeyStats()),
    hits: world.test.getNonStringHits().map((hit) => [hit.lang, hit.key, hit.type]),
    warns: [...world.warns],
    handler_calls: world.handlerCalls.map((call) => [...call]),
    fetches: world.fetchLog.map((entry) => entry.url),
    waiting: world.waiting.length,
    doc: [world.docEl.lang, world.docEl.dir],
    saved: world.store.has("aiia-page-language") ? world.store.get("aiia-page-language") : null,
    dom: world.domLog.map((entry) => [...entry]),
    dom_queries: world.domQueries.length,
    settled: [...world.settled].sort((a, b) => a.id - b.id),
  };
}

function answer(entry) {
  if (entry.kind === "ok") return { ok: true, status: 200, json: async () => entry.payload };
  if (entry.kind === "badjson") return { ok: true, status: 200, json: async () => { throw new Error("bad json"); } };
  return { ok: false, status: entry.status ?? 500, json: async () => ({}) };
}

function perform(world, op) {
  const { api } = world;
  switch (op.op) {
    case "register":
      api.registerLocale(op.lang, op.data);
      return {};
    case "set_lang":
      api.setLang(op.lang);
      return {};
    case "t": {
      const got = attempt(() => (op.params === undefined ? api.t(op.key) : api.t(op.key, op.params)));
      return got.ok === undefined ? { threw: got.threw } : { ret: got.ok };
    }
    case "strict":
      api.setStrict(op.on);
      return {};
    case "handler":
      if (op.mode === "none") {
        api.setMissingKeyHandler(null);
      } else {
        api.setMissingKeyHandler((key, lang) => {
          world.handlerCalls.push([key, lang]);
          if (op.mode === "throw") throw "boom";
        });
      }
      return {};
    case "reset_stats":
      api.resetMissingKeyStats();
      return {};
    case "reset_hits":
      world.test.resetNonStringHits();
      return {};
    case "versions":
      world.sandbox.AIIA_LOCALE_VERSIONS = op.map;
      return {};
    // A call that returns a promise gets an id. The state records its value when the promise
    // settles, or the message when it rejects (strict mode makes `init` reject).
    case "init": {
      const id = world.nextId++;
      const options = { ...op.opts };
      if (op.opts.locales) options.locales = Object.fromEntries(op.opts.locales);
      settle(world, id, api.init(options), () => null);
      return { id };
    }
    case "load": {
      const id = world.nextId++;
      settle(world, id, api.loadLocale(op.lang, op.url), (value) => value);
      return { id };
    }
    case "ensure_default": {
      const id = world.nextId++;
      settle(world, id, api.ensureDefaultLocale(), (value) => value);
      return { id };
    }
    case "settle": {
      const slot = world.waiting.shift();
      if (!slot) return { skipped: true };
      if (op.result.kind === "reject") slot.reject(new Error("net"));
      else slot.resolve(answer(op.result));
      return {};
    }
    case "translate_dom": {
      const got = attempt(() => api.translateDOM());
      return got.threw === undefined ? {} : { threw: got.threw };
    }
    default:
      throw new Error(`unknown op ${op.op}`);
  }
}

function settle(world, id, promise, valueOf) {
  promise.then(
    (value) => world.settled.push({ id, value: valueOf(value) }),
    (error) => world.settled.push({ id, value: { rejected: String(error && error.message ? error.message : error) } }),
  );
}

async function runScript(name, config, ops) {
  const world = makeWorld(config);
  const steps = [];
  for (const op of ops) {
    const result = perform(world, op);
    await flush();
    steps.push({ op: enc(op), ...enc(result), after: enc(snapshot(world)) });
  }
  return { name, config: enc(config), steps };
}

// --- generators

const flat = (node, prefix = "") =>
  Object.entries(node).flatMap(([key, value]) =>
    value !== null && typeof value === "object" ? flat(value, `${prefix}${key}.`) : [`${prefix}${key}`],
  );
const points = (text) => Array.from(text);
const cut = (text, count) => points(text).slice(0, count).join("");

const LITERALS = [
  "", "a", "Hello ", " ", "x y", "é", "😀", "中文", ".", ":", "'", "''", "'{'", "'}'", "'#'", "'|'", "don't", "it''s",
  "{{name}}", "{{count}}", "{{ name }}", "{{x}", "{{", "}}", "{", "}", "#", "# ", "|", ",", "=", "\uE001", "\uE003",
  "\uE005", "{{__proto__}}", "{{constructor}}", "{{prototype}}", "{{missing}}", "{{a.b}}", "{{é}}", "{{_1}}", "{{n}}", "{{x}}",
  "{{1}}", "{{a1}}", "{{}}", "{{ }}", "{{_}}",
];
const ARGS = ["count", "count", "n", "name", "type", "x", "constructor", "toString", "__proto__", "prototype", "missing", "", " count ", "a.b", "é"];
const KINDS = ["plural", "plural", "plural", "selectordinal", "select", "select", "Plural", "pluralx", " plural", "select ordinal", "selectordinal", ""];
const OPTION_NAMES = [
  "zero", "one", "two", "few", "many", "other", "other", "other", "=0", "=1", "=2", "=1.5", "=-1", "=NaN", "=5",
  "=-0", "=1e+21", "=1e-7", "=Infinity", "=-Infinity", "=0.1",
  "foo", "bar", "true", "false", "undefined", "null", "1", "2", "__proto__", "constructor", "toString", "ONE", "One",
];
const SPACES = ["", "", "", " ", "  ", "\n", "\t", "\u00a0", "\u3000"];

function genTemplate(rand, depth) {
  let out = "";
  const parts = rand.int(1, 4);
  for (let i = 0; i < parts; i += 1) {
    out += rand.next() < 0.45 || depth <= 0 ? rand.pick(LITERALS) : genBlock(rand, depth);
  }
  return out;
}

function genBlock(rand, depth) {
  const sp = () => rand.pick(SPACES);
  let text = `{${sp()}${rand.pick(ARGS)}${sp()},${sp()}${rand.pick(KINDS)}${sp()},${sp()}`;
  const count = rand.int(0, 4);
  for (let i = 0; i < count; i += 1) {
    text += `${rand.pick(OPTION_NAMES)}${sp()}{${genTemplate(rand, depth - 1)}}${sp()}`;
  }
  text += "}";
  if (rand.chance(0.08)) text = cut(text, rand.int(0, points(text).length));
  if (rand.chance(0.04)) text += "}";
  return text;
}

const HAND_TEMPLATES = [
  "{count, plural, one {# item} other {# items}}",
  "{count, plural, =0 {none} one {# one} other {# many}}",
  "{count, plural, zero {zero} one {one} two {two} few {few} many {many} other {other}}",
  "{n, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}",
  "{type, select, a {A} b {B} other {O}}",
  "{type, select, a {A} b {B}}",
  "{type, select, undefined {U} null {N} true {T} other {O}}",
  "{count, plural, one {{count} item: {{name}}} other {# items}}",
  "{count, plural, other {# {x, select, a {# in} other {# out}}}}",
  "{count, plural,\n  one {# line}\n  other {# lines}\n}",
  "{count,plural,one{#}other{# s}}",
  "Received {count, plural, one {# new question} other {# new questions}}",
  "{{name}} and {{count}} and {{missing}}",
  "{{{name}}}",
  "{{name}",
  "It''s {name}",
  "'{name}'",
  "'{{name}}'",
  "a '{' b",
  "a '{ b",
  "''{count, plural, one {x} other {y}}''",
  "can't {count, plural, other {won't #}}",
  "{count, plural, other {'#' stays # goes}}",
  "{ , plural, other {x}}",
  "{count, plural}",
  "{count, plural, one}",
  "{count, plural, one {a} other}",
  "{count, plural, one {a} {b} other {c}}",
  "{a} {b, plural, other {x}} {c}",
  "{{ {count, plural, one {x} other {y}} }}",
  "{count, plural, one {x} other {y}} {{",
  "{count, plural, one {x} other {y}} {{z}} {count, plural, one {x} other {y}}",
  "}{count, plural, one {x} other {y}}",
  "{__proto__, select, other {O}}",
  "{constructor, plural, one {one} other {#}}",
  "{toString, select, other {ts}}",
  "{toString, select, undefined {U} other {O}}",
  "{constructor, select, undefined {U} other {O}}",
  "{prototype, select, undefined {U} other {O}}",
  "{hasOwnProperty, plural, one {a} other {#}}",
  "{{prototype}} and {{constructor}} and {{__proto__}}",
  "{count, plural, __proto__ {bad} other {ok}}",
  "{count, plural, one {a} one {b} other {c}}",
  "{count, plural, =1.5 {half} other {#}}",
  "{count, plural, =-1 {neg} other {#}}",
  "\uE001 \uE002 \uE003 \uE004 \uE005",
  "'{' \uE001 '}'",
];

const NAMES = ["count", "n", "name", "type", "x", "constructor", "prototype", "toString", "missing", "a", "é", "_1", "a1", "1", "_"];
const VALUES = [
  0, 1, 2, 3, 5, 11, 21, 22, 101, 1.5, -1, -0, 1e21, 1e-7, 123.456, -123.456, 0.1, 1000, 1000000, "2", "1", "abc", "", " 7 ", "0x10", "1e3", "-0", "1.5", null, undefined,
  NaN, Infinity, -Infinity, true, false, [], [5], [1, 2], [null], {}, "one", "other", "a", "b", "undefined", "null",
  "true", "[object Object]", "z\u00e9", "😀",
];

function genParams(rand) {
  if (rand.chance(0.06)) return rand.pick([null, undefined, "text", 5, true]);
  const params = {};
  const count = rand.int(0, 5);
  for (let i = 0; i < count; i += 1) params[rand.pick(NAMES)] = rand.pick(VALUES);
  if (rand.chance(0.5)) params.count = rand.pick(VALUES);
  return params;
}

const isObjectParams = (value) => value !== null && typeof value === "object";

// Parameters that own the names an object inherits (`JSON.parse` makes `__proto__` an own name), an
// empty name, and names with a digit or an underscore.
const OWN_SPECIAL = JSON.parse(
  '{"__proto__":"P","constructor":"C","prototype":"R","name":"N","count":2,"n":3,"x":"X","type":"a","":"E","_1":"U","a1":"A","1":"ONE","_":"US"}',
);
const EXTRA_TEMPLATES = [
  "{{__proto__}}|{{constructor}}|{{prototype}}|{{name}}|{{}}|{{_1}}|{{a1}}|{{1}}|{{_}}",
  "{__proto__, select, P {matched} other {O}}",
  "{constructor, select, C {c} other {O}}",
  "{type, select, a {A} other {O}} {count, plural, =2 {two} other {#}}",
];
// Every kind of value in every place that a value can go. The fillers inside the options are there
// to tell a block that fills them from one that does not.
const GRID_TEMPLATES = [
  "{{name}}|{{count}}|{{x}}|{{n}}",
  "{count, plural, =0 {none} one {# one} other {# many}}",
  "{n, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}",
  "{type, select, a {A} b {B} undefined {U} null {N} true {T} other {O}}",
  "{count, plural, one {{{name}} one} other {{{name}} #}}",
];
const GRID_PARAMS = VALUES.map((value) => ({ name: value, count: value, x: value, n: value, type: value }));
// Exact options that name a number the way `String(number)` does. Rust prints a number its own way.
const EXACT_SOURCE =
  "=0 {z} =-0 {negz} =1 {o} =1.5 {h} =-1 {m} =1e+21 {big} =1e-7 {tiny} =0.1 {tenth} =123.456 {x} =-123.456 {nx} =1000 {k} =Infinity {inf} =-Infinity {ninf} =NaN {nan} other {#}";
const EXACT_TEMPLATE = `{count, plural, ${EXACT_SOURCE}}`;
const EXACT_COUNTS = [0, -0, 1, 1.5, -1, 1e21, 1e-7, 0.1, 123.456, -123.456, 1000, NaN, Infinity, -Infinity];

// --- language names

const base = makeWorld();

{
  const hand = [
    "", "en", "EN", "En-US", "en_US", "english", "e", "zh", "ZH", "zh-CN", "zh_CN", "zh-cn", "zh-Hans", "zh-Hans-CN", "zh-tw",
    "zh-TW", "ZH-tw", "zh-hk", "zh-HK", "zh-mo", "zh-MO", "zh-hant", "zh-Hant", "zh-hant-tw", "zh-Hant-HK", "zh-hant-", "zh-hantx",
    "zh-hant_tw", "zhx", "zh-", "zh-t", "pseudo", "PSEUDO", "Pseudo", "xx", "XX", "xx-ac", "XX-AC", "xx-bidi", "xx-", "ps", "x",
    "fr", "de-DE", "ja", "ko-KR", "ar", "he", "  en  ", "\u00a0zh-tw\u2003", "\ufeffzh", "\u2028pseudo\u2029", "\tzh-hk\n",
    "İ", "İn", "ZH\u0130", "Ｚh", "ｅn", "en\u0000", "zh-TW ", " zh-Hant-TW", "ZH-HANT-TW",
  ];
  const random = trickyStringsFor(0x7a1, 150, 8);
  const mixes = [];
  for (let i = 0; i < 250; i += 1) {
    mixes.push(r.pick(["en", "zh", "zh-tw", "zh-hant-", "pseudo", "xx", "xx-ac", "e", "z", ""]) + r.pick(["", "-", "-x", "_", " ", "\u00a0", "-HK", "-Hant", "tw", "-TW"]) + r.pick(["", " ", "\t", "x"]));
  }
  data.normalize_lang = unique([...hand, ...random, ...mixes]).map((raw) => ({ raw: enc(raw), lang: base.api.normalizeLang(raw) }));
}

function trickyStringsFor(seed, count, maxLen) {
  const rand = rng(seed);
  const out = [];
  for (let i = 0; i < count; i += 1) {
    let text = "";
    const length = rand.int(0, maxLen);
    for (let j = 0; j < length; j += 1) text += rand.pick(TRICKY_CHARS);
    out.push(text);
  }
  return out;
}

{
  const codes = ["ar", "fa", "he", "iw", "ps", "ur", "yi", "ug", "ckb", "ku", "dv", "sd"];
  const forms = [(c) => c, (c) => c.toUpperCase(), (c) => `${c}-x`, (c) => `${c}-`, (c) => `${c}x`, (c) => ` ${c}`, (c) => `${c} `, (c) => `${c}_x`, (c) => `${c[0].toUpperCase()}${c.slice(1)}-IR`];
  const langs = codes.flatMap((code) => forms.map((form) => form(code)));
  langs.push("", "en", "zh-CN", "zh-TW", "pseudo", "a", "ckbx", "ck", "kuz", "\u017fd", "\u0131w", "\u212au", "SD", "sD-Arab", "A\u0045", "fa\n");
  data.lang_to_dir = unique(langs).map((lang) => ({ lang: enc(lang), dir: base.helpers.langToDir(lang) }));
}

// --- detectLang

{
  const searches = ["", "?lang=zh-TW", "?lang=", "?lang", "?x=1&lang=en", "?lang=pseudo", "?LANG=zh", "?lang=zh-hk&lang=en", "?lang=%E4%B8%AD", "?lang=+zh", "?other=1", "?lang=xx-ac", "lang=fr"];
  const saveds = [null, "", "zh-TW", "en", " pseudo ", "fr", "ZH-HK"];
  const pages = [undefined, "", "zh-CN", "xx", "en-GB", 5, 0, "pseudo"];
  const navs = [undefined, "", "en-US", "zh-CN", "zh-Hant-HK", "fr", "pseudo"];
  const cases = [];
  for (let i = 0; i < 420; i += 1) {
    const search = r.pick(searches);
    const saved = r.pick(saveds);
    const page = r.pick(pages);
    const navigator = r.pick(navs);
    const getThrows = r.chance(0.12);
    const world = makeWorld({ search, stored: saved === null ? {} : { aiia_i18n_lang: saved }, page_lang: page, navigator, get_throws: getThrows });
    const query = new URLSearchParams(search).get("lang");
    cases.push({
      query,
      saved: getThrows || saved === null ? null : saved,
      page: page ? String(page) : null,
      navigator: navigator === undefined ? null : navigator,
      lang: world.api.detectLang(),
    });
  }
  data.detect = unique(cases);
}

// --- the helpers of the message format

{
  const ALPHABET = ["'", "'", "{", "}", "|", "#", "a", " ", ",", "é", "😀", "\uE001", "\uE002", "\uE003", "\uE004", "\uE005", "''", "'{", "'}", "'#"];
  const word = (rand, max) => {
    let text = "";
    for (let i = 0, n = rand.int(0, max); i < n; i += 1) text += rand.pick(ALPHABET);
    return text;
  };
  const hand = ["", "'", "''", "'''", "''''", "'{'", "'{", "'{}", "'{'{'", "a'b", "don't", "it''s", "'#'", "'|'", "'}'", "'{a'", "x'{a''b'y", "'{a''", "'{''", "'{'''", "'{ '' }'", "'a'", "'{#|}'", "'{#|}", "\uE001\uE005"];
  const inputs = unique([...hand, ...Array.from({ length: 1400 }, () => word(r, 12))]);
  data.escape = inputs.map((text) => ({ in: text, out: base.helpers.escapeApostrophes(text) }));
  const pua = ["", "a", "\uE001", "\uE002\uE003\uE004\uE005", "x\uE005y", "\uE000\uE006", "{}|#'", ...Array.from({ length: 200 }, () => word(r, 10))];
  data.unescape = unique(pua).map((text) => ({ in: text, out: base.helpers.unescapePua(text) }));
}

// A random template stays short: the vector file is small and a short template is easier to read when a
// replay fails.
function shortTemplate(rand) {
  for (let tries = 0; tries < 30; tries += 1) {
    const text = genTemplate(rand, 2);
    if (text.length <= 110) return text;
  }
  return genTemplate(rand, 1).slice(0, 0);
}
const TEMPLATES = unique(Array.from({ length: 2400 }, () => shortTemplate(r))).filter((text) => text !== "");
const OPTION_SOURCES = unique([
  "", " ", "other {x}", "one {a} other {b}", "one{a}other{b}", "  one   {a}   other\n{b}  ", "=0 {z} one {o} other {m}", "a {x", "a {x {y}", "a {x {y}}", "a b {x}", "{x}",
  "a {x} b", "a {x} b {", "a {x} {y}", "a{x}b{y}", "__proto__ {p} other {o}", "constructor {c}", "one {a} one {b}", "one {a {nested} b} other {c}", "é {x} 😀 {y}", "a\u00a0{x}", "a\u3000{x}\u2028b {y}",
  ...Array.from({ length: 480 }, () => {
    let text = r.pick(SPACES);
    for (let i = 0, n = r.int(0, 4); i < n; i += 1) text += `${r.pick(OPTION_NAMES)}${r.pick(SPACES)}{${genTemplate(r, 1)}}${r.pick(SPACES)}`;
    if (r.chance(0.1)) text += r.pick(["x", "{", "}", " {", "a {b"]);
    return text;
  }),
]);

{
  // Offsets are UTF-16 units. The Rust side counts bytes and converts. `from` lies between whole code points.
  const cases = [];
  for (const template of TEMPLATES.slice(0, 800)) {
    const marks = [0];
    let at = 0;
    for (const ch of template) {
      at += ch.length;
      marks.push(at);
    }
    const from = r.chance(0.8) ? 0 : r.pick(marks);
    cases.push({ in: template, from, out: enc(base.helpers.findBlock(template, from)) });
  }
  data.blocks = cases;
  data.options = OPTION_SOURCES.map((src) => ({ in: src, out: enc(base.helpers.parseOptions(src)) }));
}

{
  const samples = ["", "#", "a#b", "{#}", "# {#} #", "{{#}}#", "}#{", "}}#", "#}#{#", "{a#}#{b#}", "é#😀", "{", "}", "##", "{#", "#}"];
  const out = [];
  for (const text of unique([...samples, ...TEMPLATES.slice(0, 160)])) {
    for (const replacement of ["N", "1,234", "$&"]) out.push({ in: text, replacement, out: base.helpers.replaceHash(text, replacement) });
  }
  data.hash = out;
}

{
  const cases = [];
  for (const template of unique([...HAND_TEMPLATES, ...TEMPLATES.slice(0, 450)])) {
    const params = genParams(r);
    cases.push({ template, params: enc(params), out: base.helpers.interpolate(template, params) });
  }
  for (const template of unique([...HAND_TEMPLATES, ...EXTRA_TEMPLATES])) {
    cases.push({ template, params: enc(OWN_SPECIAL), out: base.helpers.interpolate(template, OWN_SPECIAL) });
  }
  for (const params of GRID_PARAMS) {
    cases.push({ template: GRID_TEMPLATES[0], params: enc(params), out: base.helpers.interpolate(GRID_TEMPLATES[0], params) });
  }
  data.mustache = cases;
}

{
  const out = [];
  const countsPool = NUMBERS;
  for (const src of OPTION_SOURCES.slice(0, 330)) {
    const options = base.helpers.parseOptions(src);
    for (let i = 0; i < 2; i += 1) {
      const lang = r.pick(LANGS);
      const ordinal = r.chance(0.4);
      const count = r.pick(countsPool);
      out.push({ kind: "plural", src, lang, ordinal, count: enc(count), out: base.helpers.selectPlural(options, count, lang, ordinal) });
    }
    for (let i = 0; i < 1; i += 1) {
      const value = r.pick(VALUES);
      out.push({ kind: "select", src, value: enc(value), out: base.helpers.selectSelect(options, value) });
    }
  }
  const exact = base.helpers.parseOptions(EXACT_SOURCE);
  for (const lang of ["en", "zh-CN"]) {
    for (const ordinal of [false, true]) {
      for (const count of EXACT_COUNTS) {
        out.push({ kind: "plural", src: EXACT_SOURCE, lang, ordinal, count: enc(count), out: base.helpers.selectPlural(exact, count, lang, ordinal) });
      }
    }
  }
  data.select = out;
}

{
  const cases = [];
  for (const template of unique([...HAND_TEMPLATES, ...TEMPLATES.slice(0, 400)])) {
    const params = genParams(r);
    const lang = r.pick(LANGS);
    const got = attempt(() => base.helpers.renderIcu(template, params, lang));
    if (got.threw) throw new Error(`renderIcu threw for ${JSON.stringify(template)}: ${got.threw}`);
    cases.push({ template, params: enc(params), lang, out: got.ok });
  }
  const render = (template, params, lang) => {
    const got = attempt(() => base.helpers.renderIcu(template, params, lang));
    if (got.threw) throw new Error(`renderIcu threw for ${JSON.stringify(template)}: ${got.threw}`);
    return { template, params: enc(params), lang, out: got.ok };
  };
  for (const template of unique([...HAND_TEMPLATES, ...EXTRA_TEMPLATES])) {
    for (const lang of ["en", "zh-CN"]) cases.push(render(template, OWN_SPECIAL, lang));
  }
  for (const template of GRID_TEMPLATES) {
    for (const [index, params] of GRID_PARAMS.entries()) cases.push(render(template, params, LANGS[index % LANGS.length]));
  }
  for (const count of EXACT_COUNTS) cases.push(render(EXACT_TEMPLATE, { count }, "en"));
  data.render_blocks = cases;
}

// A page without `Intl` falls back to its own rules: `one` for 1, `other` for the rest, and the number as text.
{
  const offline = makeWorld({ no_intl: true });
  const counts = [...NUMBERS, NaN, Infinity, -Infinity];
  const selects = [];
  for (const src of OPTION_SOURCES.slice(0, 140)) {
    const options = offline.helpers.parseOptions(src);
    for (let i = 0; i < 3; i += 1) {
      const lang = r.pick(LANGS);
      const ordinal = r.chance(0.4);
      const count = r.pick(counts);
      selects.push({ src, lang, ordinal, count: enc(count), out: offline.helpers.selectPlural(options, count, lang, ordinal) });
    }
  }
  const exact = offline.helpers.parseOptions(EXACT_SOURCE);
  for (const count of EXACT_COUNTS) {
    selects.push({ src: EXACT_SOURCE, lang: "en", ordinal: false, count: enc(count), out: offline.helpers.selectPlural(exact, count, "en", false) });
  }
  data.nointl_select = selects;
  const renders = [];
  for (const template of unique([...HAND_TEMPLATES, ...TEMPLATES.slice(0, 140)])) {
    const params = genParams(r);
    const lang = r.pick(LANGS);
    renders.push({ template, params: enc(params), lang, out: offline.helpers.renderIcu(template, params, lang) });
  }
  for (const template of GRID_TEMPLATES) {
    for (const [index, params] of GRID_PARAMS.entries()) {
      const lang = LANGS[index % LANGS.length];
      renders.push({ template, params: enc(params), lang, out: offline.helpers.renderIcu(template, params, lang) });
    }
  }
  for (const count of EXACT_COUNTS) {
    renders.push({ template: EXACT_TEMPLATE, params: enc({ count }), lang: "en", out: offline.helpers.renderIcu(EXACT_TEMPLATE, { count }, "en") });
  }
  data.nointl_render = renders;
}

// --- t(key, params) with a template as the locale text

{
  const cases = [];
  for (const template of unique([...HAND_TEMPLATES, ...TEMPLATES.slice(0, 800)])) {
    for (let i = 0; i < (HAND_TEMPLATES.includes(template) ? 3 : 1); i += 1) {
      const params = genParams(r);
      const lang = r.pick(LANGS);
      const world = base;
      world.api.registerLocale(lang, { m: template });
      world.api.setLang(lang);
      const got = attempt(() => world.api.t("m", params));
      if (got.threw) throw new Error(`t threw for ${JSON.stringify(template)}: ${got.threw}`);
      const plain = world.api.t("m");
      if (plain !== template) throw new Error("t without arguments must return the template");
      cases.push({ template, params: enc(params), lang, out: got.ok });
    }
  }
  const message = (template, params, lang) => {
    base.api.registerLocale(lang, { m: template });
    base.api.setLang(lang);
    const got = attempt(() => base.api.t("m", params));
    if (got.threw) throw new Error(`t threw for ${JSON.stringify(template)}: ${got.threw}`);
    return { template, params: enc(params), lang, out: got.ok };
  };
  for (const template of EXTRA_TEMPLATES) cases.push(message(template, OWN_SPECIAL, "en"));
  for (const template of GRID_TEMPLATES) {
    for (const [index, params] of GRID_PARAMS.entries()) cases.push(message(template, params, LANGS[index % LANGS.length]));
  }
  for (const count of EXACT_COUNTS) cases.push(message(EXACT_TEMPLATE, { count }, "en"));
  data.messages = cases;
}

// --- the locale files

{
  const world = makeWorld();
  for (const lang of LANGS) world.api.registerLocale(lang, REAL[lang]);
  const extra = ["", "a", "page", "page.noContent", "page.noContent.title.deeper", "status.nope", "_meta", "_meta.source", "__proto__", "constructor", "page.__proto__", "page.constructor", "status..maxImages", ".status", "status."];
  const keys = unique([...flat(REAL.en), ...flat(REAL["zh-CN"]), ...flat(REAL["zh-TW"]), ...flat(REAL.pseudo), ...extra]);
  const STD = {
    name: "N", size: 1536, number: 3, count: 2, max: 10, reason: "R", width: 640, height: 480, done: 1, total: 4,
    successful: 3, reasons: "x; y", filename: "a.png", type: "image/png", actual: "11.50", limit: "10", ext: ".exe",
    origin: "https://x", message: "M", mod: "Ctrl", seconds: 30,
  };
  const out = { locales: REAL, keys, std: STD, cases: [] };
  for (const lang of LANGS) {
    world.api.setLang(lang);
    out.cases.push({
      lang,
      variant: "plain",
      outs: keys.map((key) => world.api.t(key)),
    });
    out.cases.push({
      lang,
      variant: "std",
      outs: keys.map((key) => world.api.t(key, STD)),
    });
  }
  for (const lang of ["zh-CN", "zh-TW"]) {
    const alone = makeWorld();
    alone.api.registerLocale(lang, REAL[lang]);
    alone.api.setLang(lang);
    out.cases.push({ lang, variant: "alone", outs: keys.map((key) => alone.api.t(key)) });
  }
  // The keys that hold a plural block, with every kind of count.
  const holdsBlock = (lang, key) => {
    const text = lookup(REAL[lang], key);
    return typeof text === "string" && /\{[^{}]*,\s*(plural|select|selectordinal)/.test(text);
  };
  const icu = keys.filter((key) => LANGS.some((lang) => holdsBlock(lang, key)));
  const COUNTS = [0, 1, 2, 3, 5, 11, 21, 22, 101, 1.5, -1, "2", "abc", null, undefined, NaN, Infinity, true, [], {}];
  out.counts = { keys: icu, values: COUNTS.map(enc), cases: [] };
  for (const lang of LANGS) {
    world.api.setLang(lang);
    for (const value of COUNTS) {
      const params = { count: value, seconds: value, number: value };
      out.counts.cases.push({ lang, outs: icu.map((key) => world.api.t(key, params)) });
    }
  }
  data.real = out;
}

function lookup(node, key) {
  let current = node;
  for (const part of key.split(".")) {
    if (current === null || typeof current !== "object" || !Object.prototype.hasOwnProperty.call(current, part)) return undefined;
    current = current[part];
  }
  return current;
}

// --- translateDOM over a fake root

{
  const cases = [];
  const spec = (parts) => parts;
  const catalog = {
    en: { a: { title: "Title", html: "<b>Bold</b>", text: "Text", ph: "Placeholder", alt: "Alt", aria: "Aria", value: "Value" }, key: "Key", same: "same" },
    "zh-CN": { a: { title: "Zh title" }, key: "Zh key" },
  };
  const make = (lang, dom) => {
    const world = makeWorld();
    for (const [name, locale] of Object.entries(catalog)) world.api.registerLocale(name, locale);
    world.api.setLang(lang);
    const root = makeRoot(dom, world.domQueries, world.domLog);
    world.api.translateDOM(root);
    return { queries: [...world.domQueries], ops: world.domLog.map((entry) => [...entry]), stats: entries(world.api.getMissingKeyStats()) };
  };
  const doms = [
    {},
    { "[data-i18n]": [{ "data-i18n": "a.text" }, { "data-i18n": "" }, {}, { "data-i18n": "a.nope" }, { "data-i18n": "same" }, { "data-i18n": "a" }] },
    {
      "[data-i18n-html]": [{ "data-i18n-html": "a.html" }, { "data-i18n-html": "a.nope" }],
      "[data-i18n-title]": [{ "data-i18n-title": "a.title" }],
      "[data-i18n-placeholder]": [{ "data-i18n-placeholder": "a.ph" }],
      "[data-i18n-alt]": [{ "data-i18n-alt": "a.alt" }],
      "[data-i18n-aria-label]": [{ "data-i18n-aria-label": "a.aria" }],
      "[data-i18n-value]": [{ "data-i18n-value": "a.value" }],
    },
    {
      "[data-i18n]": [{ "data-i18n": "key" }],
      "[data-i18n-title]": [{ "data-i18n-title": "a.title" }, { "data-i18n-title": "missing" }, { "data-i18n-title": "missing" }],
      "[data-i18n-aria-label]": [{ "data-i18n-aria-label": "" }, { "data-i18n-aria-label": "a.aria" }],
    },
  ];
  for (const lang of ["en", "zh-CN", "pseudo"]) for (const dom of doms) cases.push({ lang, dom, ...make(lang, dom) });
  data.dom_catalog = catalog;
  data.dom = cases;
}

// --- the formats that need no Intl

{
  const world = makeWorld();
  const NOW = 1_700_000_000_000;
  const edges = [0, 1, 499, 500, 501, 1000, 1499, 1500, 29499, 29500, 44499, 44500, 44999, 45000, 45001, 89999, 90000, 150000, 2699999, 2700000, 2700001, 3600000, 5400000, 79199999, 79200000, 79200001, 86400000, 129600000, 2246399999, 2246400000, 2246400001, 28511999999, 28512000000, 28512000001, 31536000000, 47304000000, 1e15];
  const diffs = unique([...edges, ...edges.map((d) => -d), ...Array.from({ length: 160 }, () => r.int(-400, 400) * r.pick([1, 10, 100, 1000, 60000, 3600000, 86400000, 2592000000]))]);
  const relative = diffs.map((diff) => ({ diff, out: world.api.formatRelativeFromNow(NOW + diff) }));
  for (const bad of ["garbage", undefined, null, NaN, {}]) {
    relative.push({ diff: enc(NaN), input: enc(bad === undefined ? "undefined" : String(bad)), out: world.api.formatRelativeFromNow(bad) });
  }
  for (const bad of [Infinity, -Infinity]) {
    relative.push({ diff: enc(bad), input: enc(bad), out: world.api.formatRelativeFromNow(bad) });
  }
  data.relative = relative;
  const units = ["second", "minute", "hour", "day", "week", "month", "year", "", "x", "days"];
  const values = [0, 1, -1, 2, -2, 0.5, 1.5, -0, 1e21, NaN, Infinity, -Infinity, "5", "1", " 1 ", "abc", null, undefined, true, [], [1], {}, "0x10"];
  {
    const calls = [];
    const rtf = makeWorld({ rtf_calls: calls });
    const handed = (run) => {
      calls.length = 0;
      const out = run();
      return { calls: calls.map(([n, unit]) => [enc(n), unit]), out };
    };
    data.relative_rtf = diffs.map((diff) => ({ diff, ...handed(() => rtf.api.formatRelativeFromNow(NOW + diff)) }));
    for (const bad of ["garbage", undefined, null, NaN, {}, Infinity, -Infinity]) {
      data.relative_rtf.push({ diff: enc(NaN), input: enc(bad === undefined ? "undefined" : bad), ...handed(() => rtf.api.formatRelativeFromNow(bad)) });
    }
    data.relative_time_rtf = [];
    for (const unit of units) {
      for (const value of values) data.relative_time_rtf.push({ value: enc(value), unit, ...handed(() => rtf.api.formatRelativeTime(value, unit)) });
    }
  }
  data.relative_time = [];
  for (const unit of units) for (const value of values) data.relative_time.push({ value: enc(value), unit, out: world.api.formatRelativeTime(value, unit) });
  const items = ["a", "b", "c", "d", "", "é", 5, null, undefined, true, 1.5, "x y"];
  data.list = [];
  for (const lang of LANGS) {
    world.api.setLang(lang);
    for (let i = 0; i < 80; i += 1) {
      const length = r.int(0, 5);
      const values2 = Array.from({ length }, () => r.pick(items));
      data.list.push({ lang, values: enc(values2), out: world.api.formatList(values2) });
    }
    data.list.push({ lang, values: [], out: world.api.formatList([]) });
  }
  const FSI = "\u2068";
  const PDI = "\u2069";
  const bidi = [undefined, null, "", "a", `${FSI}a${PDI}`, FSI, PDI, `${FSI}${PDI}`, `${PDI}${FSI}`, `${FSI}a`, `a${PDI}`, 0, 5, false, true, NaN, "0", [], [1, 2], {}, "😀", `${FSI}😀${PDI}`, `${FSI}x${PDI}${PDI}`, " "];
  data.bidi = bidi.map((value) => ({ value: enc(value), out: world.api.wrapBidi(value) }));
}

// --- encodeURIComponent

{
  const inputs = [];
  for (let code = 0x20; code < 0x7f; code += 1) inputs.push(String.fromCharCode(code));
  inputs.push("", "1.2.3", "a b", "a+b", "ä", "é", "中文", "😀", "a=b&c=d", "~!*'()", "\u0000", "\u007f", "\u0080", "\u07ff", "\u0800", "\uffff", "\u{10000}", "\u{10ffff}", ...trickyStringsFor(0x3c1, 120, 8));
  data.uri = unique(inputs).map((text) => ({ in: text, out: encodeURIComponent(text) }));
}

// --- scripts

{
  const D1 = { a: { b: "B1", c: "C {{x}}" }, b: "plain 'q' {n, plural, one {# item} other {# items}}", list: ["l0", "l1"], n: { x: "NX" } };
  const D2 = { a: { b: "B2" }, b: { deeper: "x" }, 10: "ten", 2: "two", s: "S" };
  const D3 = { a: "A", b: null, c: 5, d: true, list: { 0: "obj0" }, e: {} };
  const P = (params) => params;
  const hand = [];
  const T = (key, params) => ({ op: "t", key, ...(params === undefined ? {} : { params }) });

  hand.push(["a path through nested text", {}, [
    { op: "register", lang: "en", data: D1 }, T("a.b"), T("a.c"), T("a.c", {}), T("a.c", { x: 3 }), T("a"), T("a.nope"), T("a.b.c"), T(""), T("a..b"), T("list.0"), T("list.1"), T("list.2"), T("list.length"), T("list.length.x"), T("list.01"), T("list"), T("n.x"),
    T("__proto__"), T("a.__proto__"), T("constructor"), T("a.constructor"), T("a.prototype"), T("toString"), T("hasOwnProperty"),
  ]]);
  const D4 = JSON.parse('{"constructor":"own-c","prototype":"own-p","__proto__":"own-proto","a":{"constructor":"nested","prototype":{"x":"y"},"b":"B"},"x":"X","list":["l0"]}');
  hand.push(["names that could reach a prototype", {}, [
    { op: "register", lang: "en", data: D4 }, T("constructor"), T("prototype"), T("__proto__"), T("a.constructor"), T("a.prototype"), T("a.prototype.x"), T("a.b"), T("x"), T("list.constructor"), T("list.__proto__"), T("a.__proto__"),
  ]]);
  hand.push(["the fallback from a language to English", {}, [
    { op: "register", lang: "en", data: D1 }, { op: "register", lang: "zh-CN", data: D2 }, { op: "set_lang", lang: "zh-CN" },
    T("a.b"), T("a.c"), T("a.c", { x: 1 }), T("b.deeper"), T("b"), T("10"), T("2"), T("s"), T("c"), T("a"), T("nope"), T("nope"),
  ]]);
  hand.push(["text that is not a string, in the language and in English", {}, [
    { op: "register", lang: "en", data: D3 }, { op: "register", lang: "zh-TW", data: { a: { b: "B" }, c: { x: "X" }, e: "E" } }, { op: "set_lang", lang: "zh-TW" },
    T("a"), T("a"), T("c"), T("c"), T("b"), T("d"), T("e"), T("list"), T("list.0"), T("a.b"), T("e.x"), { op: "reset_hits" }, T("c"),
  ]]);
  hand.push(["a language that has no locale reads English", {}, [
    { op: "register", lang: "en", data: D1 }, { op: "set_lang", lang: "zh-CN" }, T("a.b"), T("nope"), { op: "set_lang", lang: "pseudo" }, T("a.b"), { op: "set_lang", lang: "fr" }, T("a.b"),
  ]]);
  hand.push(["no locale at all", {}, [T("a.b"), T("a.b"), { op: "set_lang", lang: "zh-CN" }, T("a.b")]]);
  hand.push(["counters of missing keys, with the order of a JavaScript object", {}, [
    { op: "register", lang: "en", data: D1 }, T("zz"), T("10"), T("2"), T("a.zz"), T("2"), T("zz"), T("1e3"), T("4294967295"), T("4294967294"), T("0"), T("01"), { op: "reset_stats" }, T("x"), T("1"),
  ]]);
  hand.push(["strict mode and the handler of missing keys", {}, [
    { op: "register", lang: "en", data: D3 }, { op: "handler", mode: "quiet" }, T("nope"), { op: "strict", on: true }, T("nope"), T("a"), T("a"), T("c"), T("c"), T("a.nope"),
    { op: "handler", mode: "throw" }, T("nope2"), { op: "strict", on: false }, T("nope3"), T("c"), { op: "handler", mode: "none" }, T("nope4"), { op: "strict", on: true }, T("nope5"), { op: "reset_hits" }, T("c"),
  ]]);
  hand.push(["registering locales", {}, [
    { op: "register", lang: "", data: D1 }, { op: "register", lang: "en", data: null }, { op: "register", lang: "en", data: "text" }, { op: "register", lang: "en", data: 5 }, { op: "register", lang: "en", data: [] },
    { op: "register", lang: "ZH-hk", data: D2 }, { op: "register", lang: "xx", data: D1 }, { op: "register", lang: "fr", data: { q: "fr" } }, { op: "register", lang: "en-GB", data: { q: "gb" } }, { op: "register", lang: "zh-TW", data: { q: "tw" } },
    { op: "set_lang", lang: "zh-TW" }, T("q"), T("s"), { op: "set_lang", lang: "  pseudo " }, T("a.b"), { op: "set_lang", lang: "" }, T("q"),
  ]]);
  hand.push(["quotes and arguments", {}, [
    { op: "register", lang: "en", data: { q: "It''s {name} and '{' ok '}' and {{name}} ''{n, plural, other {x}}''", r: "\uE001\uE005 ' {{name}}", t: "don't {n, plural, one {# one} other {# many}}" } },
    T("q"), T("q", {}), T("q", { name: "N", n: 3 }), T("q", null), T("q", "text"), T("r"), T("r", {}), T("r", { name: "N" }), T("t"), T("t", { n: 1 }), T("t", { n: "abc" }), T("t", { n: 1e21 }), T("t", { n: 1.5 }),
  ]]);
  hand.push(["the language that the page writes down", {}, [
    { op: "set_lang", lang: "zh-hk" }, { op: "set_lang", lang: "en" }, { op: "set_lang", lang: "pseudo" }, { op: "set_lang", lang: "ar" },
  ]]);
  hand.push(["the language that the page writes down, when storage fails", { set_throws: true }, [{ op: "set_lang", lang: "zh-TW" }, { op: "set_lang", lang: "en" }]]);

  hand.push(["init with locales and a language", { dom: { "[data-i18n]": [{ "data-i18n": "a.b" }], "[data-i18n-title]": [{ "data-i18n-title": "a.c" }] } }, [
    { op: "init", opts: { locales: [["en", D1], ["zh-CN", D2]], lang: "zh-CN" } }, T("a.b"), T("s"),
    { op: "init", opts: { locales: [["en", D2]], lang: "en", translateDOM: false } }, T("a.b"), { op: "translate_dom" },
  ]]);
  const ENV = { search: "?lang=zh-TW", stored: { aiia_i18n_lang: "pseudo" }, page_lang: "zh-CN", navigator: "en-US" };
  for (const [name, config] of [
    ["init takes the language of the address first", ENV],
    ["init takes the saved language second", { ...ENV, search: "" }],
    ["init takes the language of the server third", { ...ENV, search: "", stored: {} }],
    ["init takes the language of the browser last", { ...ENV, search: "", stored: {}, page_lang: undefined }],
    ["init takes English when nothing is given", { search: "", stored: {} }],
    ["init skips a source that fails", { ...ENV, search: "", get_throws: true }],
    ["init skips empty sources", { search: "?lang=", stored: { aiia_i18n_lang: "" }, page_lang: "", navigator: "zh-Hant-TW" }],
  ]) {
    hand.push([name, config, [{ op: "init", opts: { locales: [["en", D1], ["zh-CN", D2], ["zh-TW", { a: { b: "TW" } }], ["pseudo", { a: { b: "PS" } }]] } }, T("a.b")]]);
  }

  const BASE = "/static/locales";
  hand.push(["init loads the file of its language and then the default one", {}, [
    { op: "init", opts: { lang: "zh-CN", localeBaseUrl: BASE } }, T("a.b"),
    { op: "settle", result: { kind: "ok", payload: { a: { b: "ZH" } } } }, T("a.b"), T("a.c"),
    { op: "settle", result: { kind: "ok", payload: { a: { b: "EN", c: "EC" } } } }, T("a.c"),
  ]]);
  hand.push(["init in English loads one file only", {}, [
    { op: "init", opts: { lang: "en", localeBaseUrl: BASE } }, { op: "settle", result: { kind: "ok", payload: D1 } }, T("a.b"),
  ]]);
  hand.push(["init does not load what it has", {}, [
    { op: "init", opts: { locales: [["zh-CN", D2]], lang: "zh-CN", localeBaseUrl: BASE } }, { op: "settle", result: { kind: "ok", payload: D1 } },
  ]]);
  hand.push(["a load that fails", {}, [
    { op: "init", opts: { lang: "zh-CN", localeBaseUrl: BASE } }, { op: "settle", result: { kind: "http", status: 404 } }, T("a.b"),
    { op: "settle", result: { kind: "reject" } }, T("a.b"), { op: "ensure_default" }, { op: "load", lang: "en" }, { op: "settle", result: { kind: "badjson" } },
  ]]);
  hand.push(["a body that is not a locale still counts as loaded", {}, [
    { op: "init", opts: { lang: "en", localeBaseUrl: BASE } }, { op: "settle", result: { kind: "ok", payload: null } }, T("a.b"),
    { op: "load", lang: "zh-CN" }, { op: "settle", result: { kind: "ok", payload: "text" } }, { op: "load", lang: "zh-TW" }, { op: "settle", result: { kind: "ok", payload: [] } }, { op: "load", lang: "pseudo" }, { op: "settle", result: { kind: "ok", payload: 5 } },
  ]]);
  hand.push(["the address of a locale file", { versions: { en: "1.9.2", "zh-CN": "a b&c", pseudo: "", "zh-TW": 7 } }, [
    { op: "init", opts: { lang: "pseudo", localeBaseUrl: BASE } }, { op: "settle", result: { kind: "ok", payload: {} } },
    { op: "load", lang: "en" }, { op: "load", lang: "zh-CN" }, { op: "load", lang: "ZH-hk" }, { op: "load", lang: "xx" },
    { op: "load", lang: "en", url: "/x.json?a=1" }, { op: "load", lang: "en", url: "" }, { op: "versions", map: null }, { op: "load", lang: "zh-CN" },
    { op: "versions", map: { en: "é~!*'()" } }, { op: "load", lang: "zh-TW" },
  ]]);
  hand.push(["a base address that ends with a slash or holds a query", {}, [
    { op: "init", opts: { lang: "zh-CN", localeBaseUrl: "http://h/p/" } }, { op: "init", opts: { lang: "en", localeBaseUrl: "/p?x=1" }, }, { op: "load", lang: "zh-TW" },
  ]]);
  hand.push(["loads of one language join", {}, [
    { op: "init", opts: { lang: "zh-CN", localeBaseUrl: BASE } }, { op: "load", lang: "zh-CN" }, { op: "load", lang: "zh-cn" }, { op: "load", lang: "zh-TW" }, { op: "init", opts: { lang: "zh-CN" } },
    { op: "settle", result: { kind: "ok", payload: { a: "ZH" } } }, { op: "settle", result: { kind: "ok", payload: { a: "EN" } } }, { op: "settle", result: { kind: "http", status: 500 } }, { op: "settle", result: { kind: "ok", payload: {} } },
  ]]);
  hand.push(["loads without an address", {}, [
    { op: "load", lang: "zh-CN" }, { op: "load", lang: "zh-CN", url: "/x.json" }, { op: "settle", result: { kind: "ok", payload: { a: "A" } } }, { op: "ensure_default" }, { op: "init", opts: { lang: "zh-CN" } }, T("a"),
  ]]);
  hand.push(["a missing key asks for the default locale once", { dom: { "[data-i18n]": [{ "data-i18n": "a.b" }] } }, [
    { op: "init", opts: { locales: [["zh-CN", { x: "X" }]], lang: "zh-CN", localeBaseUrl: BASE } }, T("a.b"), T("a.b"), T("x"),
    { op: "settle", result: { kind: "ok", payload: { a: { b: "EN B" } } } }, T("a.b"), T("a.b"),
  ]]);
  hand.push(["the default locale is not asked again after a failure", {}, [
    { op: "register", lang: "zh-CN", data: { x: "X" } }, { op: "set_lang", lang: "zh-CN" }, { op: "init", opts: { lang: "zh-CN", localeBaseUrl: BASE } }, T("nope"),
    { op: "settle", result: { kind: "reject" } }, T("nope"), { op: "ensure_default" }, T("nope"), { op: "load", lang: "en" }, { op: "settle", result: { kind: "ok", payload: { nope: "now" } } }, T("nope"), { op: "ensure_default" },
  ]]);
  hand.push(["ensureDefaultLocale in every state", {}, [
    { op: "ensure_default" }, { op: "init", opts: { lang: "pseudo", localeBaseUrl: BASE } }, { op: "ensure_default" }, { op: "ensure_default" }, { op: "settle", result: { kind: "ok", payload: { a: "P" } } },
    { op: "settle", result: { kind: "ok", payload: { a: "EN" } } }, { op: "ensure_default" },
  ]]);
  hand.push(["the default locale arrives while init waits for English", { dom: { "[data-i18n]": [{ "data-i18n": "a" }] } }, [
    { op: "register", lang: "zh-CN", data: { x: "X" } }, { op: "set_lang", lang: "zh-CN" }, { op: "init", opts: { lang: "en", localeBaseUrl: BASE } }, T("nope"), { op: "settle", result: { kind: "ok", payload: { a: "EN" } } }, T("a"),
  ]]);
  hand.push(["init with a language that is loaded already, and translateDOM", { dom: { "[data-i18n]": [{ "data-i18n": "a.b" }, { "data-i18n": "zz" }], "[data-i18n-aria-label]": [{ "data-i18n-aria-label": "a.c" }] } }, [
    { op: "register", lang: "en", data: D1 }, { op: "init", opts: { lang: "en" } }, T("zz"), { op: "init", opts: { lang: "en", translateDOM: true } },
  ]]);

  hand.push(["a non-string hit counts for each language and key", {}, [
    { op: "register", lang: "en", data: D3 }, { op: "register", lang: "zh-TW", data: { c: { x: "X" }, a: { b: "B" } } },
    { op: "strict", on: true }, { op: "set_lang", lang: "zh-TW" }, T("c"), T("c"), { op: "set_lang", lang: "en" }, T("c"), T("c"), { op: "set_lang", lang: "zh-TW" }, T("a"), T("a"),
  ]]);
  hand.push(["an empty address is no address", {}, [
    { op: "load", lang: "en", url: "" }, { op: "load", lang: "zh-CN", url: "" }, { op: "load", lang: "zh-CN", url: "/u.json" }, { op: "settle", result: { kind: "ok", payload: { a: "A" } } },
  ]]);
  hand.push(["an empty address with a base address is the address of the file", {}, [
    { op: "init", opts: { lang: "en", localeBaseUrl: BASE } }, { op: "settle", result: { kind: "ok", payload: D1 } }, { op: "load", lang: "zh-CN", url: "" },
  ]]);
  hand.push(["init with an empty language takes the detected one", { search: "?lang=zh-TW", stored: {}, navigator: "en-US" }, [
    { op: "init", opts: { locales: [["en", D1], ["zh-TW", { a: { b: "TW" } }]], lang: "" } }, T("a.b"),
  ]]);
  hand.push(["a second load of English does not translate the page again", { dom: { "[data-i18n]": [{ "data-i18n": "nope" }, { "data-i18n": "a.b" }] } }, [
    { op: "register", lang: "zh-CN", data: { x: "X" } }, { op: "init", opts: { lang: "zh-CN", localeBaseUrl: BASE } }, T("a.b"),
    { op: "settle", result: { kind: "ok", payload: D1 } }, { op: "load", lang: "en" }, { op: "settle", result: { kind: "ok", payload: D1 } },
  ]]);

  data.scripts = [];
  for (const [name, config, ops] of hand) data.scripts.push(await runScript(name, config, ops));

  // random scripts
  const DATASETS = [D1, D2, D3, [], {}, null, "text", { a: { b: "RB" } }];
  const KEYS = ["a", "a.b", "a.c", "b", "b.deeper", "list.0", "list", "n.x", "10", "2", "s", "c", "e", "nope", "__proto__", ""];
  const LANG_NAMES = ["en", "zh-CN", "zh-TW", "pseudo", "fr", "ZH-hk", "xx"];
  const configs = [
    {},
    { dom: { "[data-i18n]": [{ "data-i18n": "a.b" }, { "data-i18n": "nope" }], "[data-i18n-title]": [{ "data-i18n-title": "a.c" }] } },
    { search: "?lang=zh-TW", navigator: "en-US" },
    { stored: { aiia_i18n_lang: "pseudo" }, page_lang: "zh-CN" },
    { versions: { en: "1", "zh-CN": "2 3" } },
    { set_throws: true },
  ];
  const randomOp = (rand, world) => {
    const roll = rand.next();
    if (roll < 0.3) return T(rand.pick(KEYS), rand.chance(0.3) ? rand.pick([{}, { x: "X" }, { n: 2 }, null]) : undefined);
    if (roll < 0.4) return { op: "register", lang: rand.pick(LANG_NAMES), data: rand.pick(DATASETS) };
    if (roll < 0.5) return { op: "set_lang", lang: rand.pick(LANG_NAMES) };
    if (roll < 0.57) return { op: "strict", on: rand.chance(0.5) };
    if (roll < 0.62) return { op: "handler", mode: rand.pick(["none", "quiet", "throw"]) };
    if (roll < 0.65) return { op: rand.pick(["reset_stats", "reset_hits"]) };
    if (roll < 0.72) {
      const opts = {};
      if (rand.chance(0.6)) opts.lang = rand.pick(LANG_NAMES);
      if (rand.chance(0.7)) opts.localeBaseUrl = rand.pick(["/static/locales", "/l?x=1", ""]);
      if (rand.chance(0.3)) opts.locales = [[rand.pick(LANG_NAMES), rand.pick(DATASETS)]];
      if (rand.chance(0.3)) opts.translateDOM = false;
      return { op: "init", opts };
    }
    if (roll < 0.78) return { op: "load", lang: rand.pick(LANG_NAMES), ...(rand.chance(0.2) ? { url: "/u.json" } : {}) };
    if (roll < 0.82) return { op: "ensure_default" };
    if (roll < 0.93) {
      const kind = rand.pick(["ok", "ok", "ok", "http", "reject", "badjson"]);
      return { op: "settle", result: kind === "ok" ? { kind, payload: rand.pick(DATASETS) } : { kind, status: 503 } };
    }
    if (roll < 0.97) return { op: "translate_dom" };
    return { op: "versions", map: rand.pick([null, { en: "1" }, { "zh-CN": "x y" }, { en: "" }]) };
  };
  for (let i = 0; i < 84; i += 1) {
    const rand = rng(0x1f00 + i * 7919);
    const config = { ...configs[i % configs.length] };
    const world = makeWorld(config);
    const ops = [];
    const steps = [];
    for (let step = 0; step < 12; step += 1) {
      const op = randomOp(rand, world);
      ops.push(op);
      const result = perform(world, op);
      await flush();
      steps.push({ op: enc(op), ...enc(result), after: enc(snapshot(world)) });
    }
    data.scripts.push({ name: `random ${i}`, config: enc(config), steps });
  }
}

const text = JSON.stringify(data);
if (text.includes("the table has no number")) throw new Error("a page call used a number that the table does not hold");
if (process.env.AIIA_SIZES) {
  for (const [name, value] of Object.entries(data)) console.error(name.padEnd(16), String(JSON.stringify(value).length).padStart(9), Array.isArray(value) ? value.length : "");
}

writeVectors("ui_i18n", data);
