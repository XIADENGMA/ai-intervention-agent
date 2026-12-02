// Record what the JavaScript engine answers for the conversions that the page rules use:
// `Number(text)`, `Math.round`, `String(number)`, `toString(36)`, `encodeURIComponent`, truthiness,
// `String(value)` of parsed JSON, and string order. The Rust module `js` must give the same
// answers.
//
// A number that JSON cannot carry is written as a string: "NaN", "Infinity", "-Infinity", "-0".
//
//     node tools/golden/js/ui_js.mjs

import { rng, trickyStrings, writeVectors } from "./_util.mjs";

const r = rng(20261202);

// The IEEE bits of a number as 16 hex digits, or "nan". Whole numbers above 2**53 print with other
// digits in other engines, so the replay compares bits and not the printed number.
function bits(x) {
  if (Number.isNaN(x)) return "nan";
  const view = new DataView(new ArrayBuffer(8));
  view.setFloat64(0, x);
  return view.getBigUint64(0).toString(16).padStart(16, "0");
}

function num(x) {
  if (Number.isNaN(x)) return "NaN";
  if (x === Infinity) return "Infinity";
  if (x === -Infinity) return "-Infinity";
  if (Object.is(x, -0)) return "-0";
  return x;
}

// ---- Number(text) ----

const JS_SPACE = ["\t", "\n", "\u000b", "\u000c", "\r", " ", "\u00a0", "\u1680", "\u2000", "\u200a", "\u2028", "\u2029", "\u202f", "\u205f", "\u3000", "\ufeff"];
// Characters that look like white space and are not: the engine keeps them in the text.
const NOT_SPACE = ["\u0085", "\u180e", "\u200b", "\u200c", "\u2060", "\u001c", "\u001f"];
const ARABIC_DIGITS = "\u0660\u0661\u0662\u0663";

function digits(len, alphabet = "0123456789") {
  let out = "";
  for (let i = 0; i < len; i += 1) out += alphabet[r.int(0, alphabet.length - 1)];
  return out;
}

function padded(text) {
  let left = "";
  let right = "";
  for (let i = r.int(0, 2); i > 0; i -= 1) left += r.chance(0.9) ? r.pick(JS_SPACE) : r.pick(NOT_SPACE);
  for (let i = r.int(0, 2); i > 0; i -= 1) right += r.chance(0.9) ? r.pick(JS_SPACE) : r.pick(NOT_SPACE);
  return left + text + right;
}

function numericText() {
  const roll = r.next();
  if (roll < 0.12) {
    const prefix = r.pick(["0x", "0X", "0o", "0O", "0b", "0B"]);
    const alphabet = prefix.toLowerCase() === "0x" ? "0123456789abcdefABCDEFg" : prefix.toLowerCase() === "0o" ? "01234567890" : "012";
    return r.pick(["", "", "-", "+"]) + prefix + digits(r.int(0, 20), alphabet);
  }
  if (roll < 0.17) {
    return r.pick(["Infinity", "-Infinity", "+Infinity", "infinity", "INFINITY", "Infinit", "inf", "NaN", "nan", "Infinity1", "- Infinity", "Infinity "]);
  }
  let text = r.pick(["", "", "", "+", "-", "--", "+-"]);
  const alphabet = r.chance(0.08) ? ARABIC_DIGITS : "0123456789";
  text += digits(r.int(0, 6), alphabet);
  if (r.chance(0.5)) text += r.pick([".", ".", "._", "_."]) + digits(r.int(0, 4), alphabet);
  if (r.chance(0.12) && text.length > 3) {
    const cut = r.int(1, text.length - 1);
    text = `${text.slice(0, cut)}_${text.slice(cut)}`;
  }
  if (r.chance(0.3)) text += r.pick(["e", "E", "e+", "e-", "E+", "e_", "ee"]) + digits(r.int(0, 3), alphabet);
  return text;
}

const numberTexts = [
  "", " ", "0", "00", "007", "-0", "+0", "1", "-1", "12", " 12 ", "1.", ".5", "5.", ".", "-.5", "+.5e1", "1e3", "1E3", "1e+3", "1e-3",
  "1e", "e1", ".e1", "0x", "0x1", "0xg", "0b", "0b11", "0o8", "-0x1", "+0x1", "0X1F", "Infinity", "-Infinity", "+Infinity", "infinity",
  "NaN", "1_000", "1 000", "１２", "1,5", "1e1000", "-1e1000", "1e-1000", "0.1", "0.30000000000000004", "9007199254740993", "123456789012345678901234567890",
  "0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF", "0x1FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF", "5e-324", "2e-324", "1.7976931348623157e308", "1.7976931348623159e308",
  "0b11111111111111111111111111111111111111111111111111111111", "00x1", "0e0", "0.0e-0", "- 1", "1 ", "\u000b1", "1\u0085", "\u180e1",
];
for (let i = 0; i < 1400; i += 1) numberTexts.push(padded(numericText()));
for (const text of trickyStrings(11, 150, 6)) numberTexts.push(text);

const numbers = numberTexts.map((text) => ({ text, value: num(Number(text)), bits: bits(Number(text)) }));

// ---- Math.round and String(number) ----

function doubleFromBits() {
  const view = new DataView(new ArrayBuffer(8));
  view.setUint32(0, Math.floor(r.next() * 4294967296));
  view.setUint32(4, Math.floor(r.next() * 4294967296));
  return view.getFloat64(0);
}

const doubles = [
  0, -0, 1, -1, 0.5, -0.5, 1.5, -1.5, 2.5, -2.5, 3.5, 0.49999999999999994, -0.49999999999999994, 1e21, 1e-7, 1e-6, 0.000001, 123456789012345680000,
  1e20, 5e-324, Number.MAX_VALUE, Number.MIN_VALUE, Number.EPSILON, 2 ** 52, 2 ** 52 + 0.5, 2 ** 53, 2 ** 53 + 2, -(2 ** 53), 0.1 + 0.2, 1 / 3,
  100, 3400, 3399.9999999999995, 1.7, 2000 * 1.7, 30000 * 1.7, 17.5, 4294967295, 4294967296, 1e100, 1.5e-7, 123.456, 0.1, 255, 1e5, 1e15, 1e16,
  9007199254740991, 123456789.12345679, 4.35, 0.285, 1.005, NaN, Infinity, -Infinity,
];
for (let i = 0; i < 700; i += 1) {
  const roll = r.next();
  if (roll < 0.25) doubles.push(doubleFromBits());
  else if (roll < 0.5) doubles.push(r.int(-100000, 100000) / 2);
  else if (roll < 0.7) doubles.push((r.next() - 0.5) * 10 ** r.int(0, 25));
  else if (roll < 0.85) doubles.push(r.int(0, 30000) * 1.7);
  else doubles.push(r.int(-1e9, 1e9) + r.pick([0, 0.5, 0.25, 0.75, 0.1]));
}
const rounding = doubles.map((x) => ({
  x: num(x),
  x_bits: bits(x),
  round: num(Math.round(x)),
  round_bits: bits(Math.round(x)),
  text: String(x),
}));

// ---- toString(36) ----

const times = [0, 1, 35, 36, 1295, 1296, 1_700_000_000_000, 1_700_000_123_456, 2 ** 40, 2 ** 53 - 1, -36, -1];
for (let i = 0; i < 100; i += 1) times.push(r.int(0, 2 ** 40) * r.int(1, 2000));
const base36 = times.map((n) => ({ n, text: n.toString(36) }));

const fractions = [0, 0.5, 0.25, 0.125, 0.75, 0.999999999999, 0.1, 1e-7, 1e-10, 36 ** -3, 36 ** -5, 1 / 3, 2 / 3, 0.000123];
for (let i = 0; i < 400; i += 1) fractions.push(r.next());
for (let i = 0; i < 40; i += 1) fractions.push(r.next() * 10 ** -r.int(1, 12));
const fractionDigits = fractions.map((x) => ({ x, digits: x.toString(36).slice(2, 10) }));

// ---- encodeURIComponent ----

const encodeInputs = [
  "", "12", "1234567890", "a b", "a+b", "a&b=c", "a/b?c#d", "-_.!~*'()", "é", "中文", "😀", "\u0000", "\u007f", "\u2028", "%", "%41", "[]{}|\\^`<>\"", ";,:@$",
  "\ud7ff", "\ue000", "\uffff", "\u{10000}", "\u{10ffff}",
];
for (const text of trickyStrings(23, 250, 10)) encodeInputs.push(text);
const encoded = encodeInputs.map((text) => ({ text, encoded: encodeURIComponent(text) }));

// ---- truthiness and String(value) of parsed JSON ----

function jsonValue(depth) {
  const roll = r.next();
  if (depth > 2 || roll < 0.5) {
    return r.pick([
      null, true, false, 0, 1, -1, 0.5, -0.0, 1e21, 1e-7, 12345678901234567890, "", "0", "x", " ", "null", "false", "é", "😀", 1.5, 100, 2 ** 53, 5e-324,
    ]);
  }
  if (roll < 0.75) return Array.from({ length: r.int(0, 3) }, () => jsonValue(depth + 1));
  const out = {};
  for (let i = r.int(0, 2); i > 0; i -= 1) out[r.pick(["a", "b", "kind", "x"])] = jsonValue(depth + 1);
  return out;
}

const values = [];
for (let i = 0; i < 500; i += 1) values.push(JSON.parse(JSON.stringify(jsonValue(0))));
const conversions = values.map((value) => ({ value, truthy: Boolean(value), text: String(value) }));

// ---- string order ----

const orderInputs = ["", "a", "b", "tab-1", "tab-2", "tab-10", "tab-a", "tab-B", "\ud7ff", "\ue000", "\uffff", "\u{10000}", "\u{1f600}", "\uff5e", "é", "e\u0301", "中", "😀a", "😀"];
for (const text of trickyStrings(37, 40, 4)) orderInputs.push(text);
const order = [];
for (const a of orderInputs) {
  for (const b of orderInputs) {
    if (order.length < 900 || r.chance(0.02)) order.push({ a, b, order: a < b ? -1 : a > b ? 1 : 0 });
  }
}

// ---- trim, Math.max, substring by units ----

const trimInputs = ["", " ", "a", " a ", "\u00a0a\u00a0", "\ufeffa\ufeff", "\u0085a\u0085", "\u180ea\u180e", "\u2028a\u2029", "a b", "\t\n\u000b\u000c\r "];
for (let i = 0; i < 300; i += 1) trimInputs.push(padded(r.pick(["", "x", "a b", "中", "😀", "x\u00a0y"])));
for (const text of trickyStrings(41, 60, 6)) trimInputs.push(text);
const trims = trimInputs.map((text) => ({ text, trimmed: text.trim() }));

const maxPool = [0, -0, 1, -1, 2.5, -2.5, NaN, Infinity, -Infinity, 59, 240, 1e21, 5e-324, 0.1, -0.1];
const maxima = [];
for (const a of maxPool) {
  for (const b of maxPool) maxima.push({ a: num(a), a_bits: bits(a), b: num(b), b_bits: bits(b), max_bits: bits(Math.max(a, b)) });
}
for (let i = 0; i < 200; i += 1) {
  const a = r.chance(0.3) ? 0 : doubleFromBits();
  const b = doubleFromBits();
  maxima.push({ a: num(a), a_bits: bits(a), b: num(b), b_bits: bits(b), max_bits: bits(Math.max(a, b)) });
}

const cutInputs = ["", "abc", "abcdefghijk", "abcdefghijkl", "abcdefghij😀", "abcdefghi😀x", "😀😀😀😀😀😀", "中中中中中中中中中中中中", "a😀b😀c😀d😀e😀f😀g"];
for (const text of trickyStrings(43, 80, 14)) cutInputs.push(text);
const cuts = [];
for (const text of cutInputs) {
  for (const units of [0, 1, 2, 11, 12, 16]) {
    cuts.push({ text, units, length: text.length, cut: text.substring(0, units).toWellFormed() });
  }
}

// ---- the order of the keys of an object ----

const keyPool = ["a", "b", "task-1", "task-2", "0", "1", "2", "10", "9", "01", "1.5", "-1", "4294967294", "4294967295", "4294967296", "9007199254740993", "", "x y", "中", "😀"];
const keyRuns = [];
for (let run = 0; run < 120; run += 1) {
  const object = {};
  const ops = [];
  for (let i = r.int(1, 14); i > 0; i -= 1) {
    const key = r.pick(keyPool);
    if (r.chance(0.25)) {
      delete object[key];
      ops.push(["delete", key]);
    } else {
      object[key] = i;
      ops.push(["set", key]);
    }
  }
  const forIn = [];
  for (const key in object) forIn.push(key);
  keyRuns.push({ ops, keys: Object.keys(object), for_in: forIn });
}

writeVectors("ui_js", {
  numbers,
  rounding,
  base36,
  fraction_digits: fractionDigits,
  encoded,
  conversions,
  order,
  trims,
  maxima,
  cuts,
  key_runs: keyRuns,
});
