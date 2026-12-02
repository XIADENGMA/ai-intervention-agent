// Records the byte counter of the answer box from `feedback_char_counter.js`.
//
//     LC_ALL=en_US.UTF-8 node tools/golden/js/ui_bytes.mjs
//
// Writes contract/vectors/ui_bytes.json(.gz). Replayed by crates/aiia-ui-core/tests/vectors_ui_bytes.rs.
//
// The counter calls `Intl.NumberFormat` and `window.AIIA_I18N.t`. Both are browser services, so the
// recorder swaps them per case and writes down the mode. `number_table` holds what the real
// `Intl.NumberFormat().format` gave for every count that a case asked for. The Rust test serves the
// same text from the table.

import { enc, loadPageScripts, requireEnUs, rng, TRICKY_CHARS, trickyStrings, unique, writeVectors } from "./_ui.mjs";

requireEnUs();

const r = rng(0xb17e5);
const numberTable = {};

const document = { readyState: "complete", getElementById: () => null, addEventListener() {} };
const context = loadPageScripts(["feedback_char_counter.js"], { document });
const api = context.window.AIIA_FEEDBACK_CHAR_COUNTER;
if (!api) throw new Error("the counter did not load");

// Intl modes. `normal` records into the table. The others make the page fall back to String(n).
function setIntl(mode) {
  if (mode === "normal") {
    context.Intl = {
      NumberFormat: class {
        constructor() {
          this.inner = new Intl.NumberFormat();
        }
        format(n) {
          const out = this.inner.format(n);
          numberTable[String(n)] = out;
          return out;
        }
      },
    };
  } else if (mode === "absent") {
    context.Intl = undefined;
  } else if (mode === "ctor_throws") {
    context.Intl = {
      NumberFormat: class {
        constructor() {
          throw new Error("no number format");
        }
      },
    };
  } else if (mode === "format_throws") {
    context.Intl = {
      NumberFormat: class {
        format() {
          throw new Error("no format");
        }
      },
    };
  } else {
    throw new Error(mode);
  }
}

// Translator modes. `template` fills {{size}} like the real translator would.
function setTranslator(mode) {
  const t = {
    none: undefined,
    not_function: { t: 1 },
    template: { t: (key, params) => `[${params.size}]` },
    empty: { t: () => "" },
    key: { t: (key) => key },
    non_string: { t: () => 5 },
    throws: {
      t: () => {
        throw new Error("boom");
      },
    },
  }[mode];
  if (mode !== "none" && t === undefined) throw new Error(mode);
  context.window.AIIA_I18N = t;
}

const INTL_MODES = ["normal", "absent", "ctor_throws", "format_throws"];
const TRANSLATOR_MODES = ["none", "not_function", "template", "empty", "key", "non_string", "throws"];

// A text is a JS string. Lone surrogates are allowed.
function wireTexts() {
  const texts = [
    "", "a", "\n", "\r", "\r\n", "\n\r", "\r\r\n", "\r\n\r\n", "\n\n", "\r\r", "a\r\nb\rc\nd", "\r\n\r", "x\r", "\ry",
    "\u0000", "\u007f", "\u0080", "\u07ff", "\u0800", "\uffff", "\ufffd", "\ufeff", "\u00e9", "e\u0301", "中", "日本語", "한", "😀",
    "👨‍👩‍👧", "\u{10000}", "\u{10ffff}", "\ud800", "\udbff", "\udc00", "\udfff", "\ud83d", "\ude00", "\ud83d\ude00", "\ude00\ud83d",
    "\ud83d\ud83d\ude00", "\ud83d\ude00\ude00", "a\ud83d", "\ud83da", "\ud83d\r\n", "\r\n\ud83d", "\ud800\udbff", "\udc00\udc00",
    "\u2028", "\u2029", "\u0085", "\u00a0", "\u3000",
  ];
  for (let n = 0; n <= 6; n += 1) texts.push("\r\n".repeat(n), "\n".repeat(n), "\r".repeat(n), "a".repeat(n));
  for (const text of trickyStrings(41, 120, 16)) texts.push(text);
  const pieces = ["a", "Z", " ", "\n", "\r", "\r\n", "é", "ß", "中", "😀", "\ud800", "\udc00", "\ud83d", "\ude00", "\ud83d\ude00", "\u0800", "\uffff", "\t"];
  for (let i = 0; i < 260; i += 1) {
    let text = "";
    const n = r.int(0, 14);
    for (let j = 0; j < n; j += 1) text += r.pick(pieces);
    texts.push(text);
  }
  for (let i = 0; i < 40; i += 1) {
    let text = "";
    const n = r.int(0, 10);
    for (let j = 0; j < n; j += 1) text += r.pick([...TRICKY_CHARS, "\ud800", "\udc00", "\ud83d", "\r\n", "\r"]);
    texts.push(text);
  }
  return unique(texts);
}

const data = { recorded_by: "tools/golden/js/ui_bytes.mjs", node: process.version };

// wire_bytes
data.wire_bytes = wireTexts().map((text) => ({ text: enc(text), bytes: api._wireBytes(text) }));

// read_limit: the attribute value as getAttribute gives it. null means not written.
const rawLimits = [
  null, "", " ", "0", "00", "1", "01", "007", "10", "100", "1000", "1048576", "2097152", " 100 ", "\n100\t", "\u00a0 42 \u00a0", "\ufeff42",
  "\u200b42", "+5", "-5", "-0", "1.5", "1.0", "1e3", "0x10", "٣", "１２", "9007199254740991", "9007199254740992", "9007199254740993",
  "99999999999999999999", "1".repeat(400), "12 3", "12a", "a12", "0 0", "00000000000000000000000000000000000000000000000000000000001",
  "007\n", "\n\n7", "4294967296", "2147483647",
];
data.read_limit = rawLimits.map((raw) => {
  const counter = { getAttribute: (name) => (name === "data-max-bytes" ? raw : null) };
  return { raw, limit: api._readLimit(counter) };
});
// An element without getAttribute, or no element, has no limit. The Rust API takes the attribute,
// so these two are listed for the report and not replayed.
data.read_limit_no_element = [api._readLimit(null), api._readLimit({})];

// thresholds: the class and the label size for bytes against a limit.
{
  const limits = [null, 1, 2, 5, 10, 99, 100, 1000, 1048576, 2097152, 1e12, 9007199254740991];
  const cases = [];
  for (const limit of limits) {
    const base = limit === null ? 100 : limit;
    const probes = new Set([0, 1, 2, 3, 5, 79, 80, 81, 100, 1000, 2097152]);
    for (const p of [0.5, 0.79, 0.8, 0.81, 1, 1.01, 2]) {
      const x = Math.floor(base * p);
      for (const d of [-1, 0, 1]) if (x + d >= 0) probes.add(x + d);
    }
    const ceil = Math.ceil(base * 0.8);
    for (const d of [-1, 0, 1]) probes.add(Math.max(0, ceil + d));
    for (const bytes of [...probes].sort((a, b) => a - b)) cases.push({ bytes, limit });
  }
  setIntl("normal");
  data.threshold = cases.map(({ bytes, limit }) => {
    const node = { classes: new Set(["warn", "danger"]) };
    node.classList = {
      remove: (...names) => names.forEach((n) => node.classes.delete(n)),
      add: (name) => node.classes.add(name),
    };
    api._applyThresholdClass(node, bytes, limit);
    return { bytes, limit, classes: [...node.classes].sort() };
  });
}

// label: the text on the counter for a number of bytes, with every Intl and translator mode.
{
  const pairs = [
    [1, null], [999, null], [1000, null], [1234567, null], [12, 100], [79, 100], [80, 100], [100, 100], [101, 100], [1500, 2000],
    [2097152, 2097152], [2097153, 2097152], [1048576, 2097152], [1700000, 2097152], [5, 5], [1, 1], [0, 7], [9007199254740991, 9007199254740991],
  ];
  const cases = [];
  for (const [bytes, limit] of pairs) {
    for (const intl of INTL_MODES) for (const translator of TRANSLATOR_MODES) cases.push({ bytes, limit, intl, translator });
  }
  data.label = cases.map(({ bytes, limit, intl, translator }) => {
    setIntl(intl);
    setTranslator(translator);
    return { bytes, limit, intl, translator, label: api._resolveLabel(bytes, limit) };
  });
  // format_count by itself, for counts of every size.
  const counts = [0, 1, 9, 10, 99, 100, 999, 1000, 1001, 9999, 10000, 123456, 1234567, 2097152, 1e9, 1e12, 9007199254740991, 1e21];
  data.format_count = [];
  for (const intl of INTL_MODES) {
    setIntl(intl);
    for (const count of counts) data.format_count.push({ count, intl, text: api._formatCount(count) });
  }
}

// update: the whole counter, from a text and the limit attribute.
{
  const values = [
    "", "   ", "\n\r\n\t", "a", " a ", "hello", "hello world", "x".repeat(79), "x".repeat(80), "x".repeat(100), "x".repeat(101),
    "a\nb", "a\r\nb", "a\rb", "\ufeffa\ufeff", "\u00a0\u3000x", "中文".repeat(20), "😀".repeat(10), "\ud800", "a\ud800", " \ud800 ", "\u0085a\u0085",
    "\u001ca\u001c", "é".repeat(50), "line1\nline2\nline3\n", "\n\nx\n\n",
    ...trickyStrings(51, 40, 20),
  ];
  const attrs = [null, "", "100", "2097152", "10", "abc", "0", " 50 ", "1", "5"];
  const cases = [];
  for (const value of values) {
    for (const attr of [null, "100", "10", "2097152", "abc"]) cases.push({ value, attr, intl: "normal", translator: "template", classes: [] });
  }
  for (let i = 0; i < 160; i += 1) {
    cases.push({
      value: r.pick(values),
      attr: r.pick(attrs),
      intl: r.pick(INTL_MODES),
      translator: r.pick(TRANSLATOR_MODES),
      classes: r.pick([[], ["warn"], ["danger"], ["warn", "danger"]]),
    });
  }
  cases.push({ value: null, attr: "10", intl: "normal", translator: "template", classes: [] });
  cases.push({ value: undefined, attr: "10", intl: "normal", translator: "template", classes: ["warn"] });
  data.update = cases.map(({ value, attr, intl, translator, classes }) => {
    setIntl(intl);
    setTranslator(translator);
    const counter = {
      hidden: "unset",
      textContent: "unset",
      getAttribute: (name) => (name === "data-max-bytes" ? attr : null),
    };
    const set = new Set(classes);
    counter.classList = {
      remove: (...names) => names.forEach((n) => set.delete(n)),
      add: (name) => set.add(name),
    };
    const bytes = api.updateCounter({ value }, counter);
    return {
      value: enc(value),
      attr,
      intl,
      translator,
      classes,
      bytes,
      hidden: counter.hidden,
      text: enc(counter.textContent),
      after: [...set].sort(),
    };
  });
  // No textarea or no counter: nothing happens and the result is 0.
  data.update_missing = [api.updateCounter(null, {}), api.updateCounter({ value: "x" }, null)];
}

data.number_table = Object.fromEntries(Object.entries(numberTable).sort(([a], [b]) => (a < b ? -1 : 1)));
// The table must hold every count that the Rust test asks for. It does, because the Rust side asks
// only for counts that the recorder formatted. Keep a check that the table is not empty.
if (Object.keys(data.number_table).length < 20) throw new Error("number table is too small");

writeVectors("ui_bytes", data);
