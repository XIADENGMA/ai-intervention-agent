// Records the JavaScript rules that `aiia-ui-core::jscompat` copies: white space, `toLowerCase`,
// `toUpperCase`, `String(number)`, `toFixed`, `Math.round`, `Number(string)`, `parseInt(string)`, the
// coercions of other values, the order of object keys and `JSON.parse`.
//
//     LC_ALL=en_US.UTF-8 node tools/golden/js/ui_jscompat.mjs
//
// Writes contract/vectors/ui_jscompat.json.gz. Replayed by crates/aiia-ui-core/tests/vectors_ui_jscompat.rs.

import { enc, rng, trickyStrings, TRICKY_CHARS, writeVectors, unique } from "./_ui.mjs";

const r = rng(0x6a73);
const data = { recorded_by: "tools/golden/js/ui_jscompat.mjs", node: process.version };

// 1. White space. `\s` and `trim` must agree, and the set is stored as ranges.
{
  const ranges = [];
  let start = -1;
  for (let cp = 0; cp <= 0x110000; cp += 1) {
    let space = false;
    if (cp < 0x110000 && !(cp >= 0xd800 && cp <= 0xdfff)) {
      const ch = String.fromCodePoint(cp);
      space = /\s/.test(ch);
      if (space !== (ch.trim() === "")) throw new Error(`trim and \\s differ at U+${cp.toString(16)}`);
      if (space !== (ch.trimStart() === "") || space !== (ch.trimEnd() === "")) throw new Error("trimStart or trimEnd differs");
    }
    if (space && start < 0) start = cp;
    if (!space && start >= 0) {
      ranges.push([start, cp - 1]);
      start = -1;
    }
  }
  data.spaces = ranges;
  // A lone surrogate is not white space.
  if (/\s/.test("\ud800") || /\s/.test("\udc00")) throw new Error("lone surrogate is a space");
}

// 2. toLowerCase over every code point, as the pairs where the result differs, and over strings.
{
  const pairs = [];
  for (let cp = 0; cp < 0x110000; cp += 1) {
    if (cp >= 0xd800 && cp <= 0xdfff) continue;
    const ch = String.fromCodePoint(cp);
    const lower = ch.toLowerCase();
    if (lower !== ch) pairs.push([cp, lower]);
  }
  data.lower_pairs = pairs;
  const samples = [
    "", "ABC", "Σ", "ΑΣ", "ΑΣ ΑΣ", "Σ Α", "ΑΣΑ", "ΑΣ.", "A.Σ", "İ", "İstanbul", "ẞ", "ǅ", "ÀÉÎÕÜ", "ZH-TW", "EN-us",
    "\u212a", "xx-AC", "PSEUDO", "ΑΣ\u0301", "ΑΣ\u200d", "Σ\u0301Α", "'Σ'", "ΑΣ'",
    ...trickyStrings(11, 120, 12),
  ];
  data.lower_strings = samples.map((s) => ({ s: enc(s), lower: enc(s.toLowerCase()) }));
}

// 2b. toUpperCase, the same way. The page uses it on tag names and on a language code.
{
  const pairs = [];
  for (let cp = 0; cp < 0x110000; cp += 1) {
    if (cp >= 0xd800 && cp <= 0xdfff) continue;
    const ch = String.fromCodePoint(cp);
    const upper = ch.toUpperCase();
    if (upper !== ch) pairs.push([cp, upper]);
  }
  data.upper_pairs = pairs;
  const samples = [
    "", "abc", "input", "textarea", "select", "ınput", "ſelect", "straße", "ŉ", "ǰ", "ΐ", "ﬃ", "ǆ", "ǅ", "ß", "ÿ",
    "zh-cn", "en", "pseudo", "i̇", "ΑΣ", "σ", "ς", "\u0345", "\u1f80", "\u1fb3", "xx-ac", "Ǳ",
    ...trickyStrings(12, 120, 12),
  ];
  data.upper_strings = samples.map((s) => ({ s: enc(s), upper: enc(s.toUpperCase()) }));
}

// 3. String(number).
{
  const doubles = [];
  const f64 = new Float64Array(1);
  const u32 = new Uint32Array(f64.buffer);
  const randomDouble = () => {
    for (;;) {
      u32[0] = Math.floor(r.next() * 4294967296);
      u32[1] = Math.floor(r.next() * 4294967296);
      if (Number.isFinite(f64[0])) return f64[0];
    }
  };
  const fixed = [
    0, -0, 1, -1, 0.5, 1.5, 100, 1000, 123456789, 1e5, 1e6, 1e15, 1e20, 1e21, 1.5e21, 1e22, 123456789012345680000,
    123456789012345680001, 1e300, 1.7976931348623157e308, 5e-324, 2.2250738585072014e-308, 2.220446049250313e-16, 1e-6,
    1.5e-6, 1e-7, 1.5e-7, 123e-9, 0.000001234, 0.1, 0.2, 0.30000000000000004, 1 / 3, 2 / 3, 10 / 3, 4.35, 0.07, 1.005,
    9007199254740991, 9007199254740992, 9007199254740993, 4294967295, 4294967296, 2147483647, -2147483648, 1700000000000,
    1700000000000.5, 1.7e12, NaN, Infinity, -Infinity, 12345.6789, 1e100, 1e-100, 4.9e-324, 2 ** 53, 2 ** 64, 2 ** 70, 2 ** -20,
    0.1 + 0.7, 3 * 1.1, 1e21 - 1e5, 999999999999999900000, 1e21 + 1e6,
  ];
  for (const n of fixed) doubles.push(n);
  for (let e = -30; e <= 30; e += 1) {
    doubles.push(10 ** e, 10 ** e * 1.5, 10 ** e * 9.999999, -(10 ** e) * 3.3);
  }
  for (let i = 0; i < 600; i += 1) doubles.push(randomDouble());
  for (let i = 0; i < 300; i += 1) doubles.push(Math.round(r.next() * 1e6) / 10 ** r.int(0, 8));
  for (let i = 0; i < 100; i += 1) doubles.push(r.int(-1000000, 1000000));
  data.number_to_string = unique(doubles, (n) => (Object.is(n, -0) ? "-0" : String(n))).map((n) => ({
    n: enc(n),
    s: String(n),
  }));
}

// 4. toFixed.
{
  const xs = [
    0, -0, 0.5, 1.5, 2.5, 3.5, -0.5, -1.5, -2.5, 0.125, 0.375, 10.125, 10.135, 1.005, 1.255, 8.345, 0.045, 0.0005, 0.05,
    0.25, 0.75, 1 / 3, 2 / 3, 99.995, 99.99, 100, 1023.5, 1024, 1048576, 10485760, 5242880.5, 3.14159, 2.675, 1.45, 8.575,
    123456.789, 0.000001, 1e-10, -0.001, -0.005, -0.0049, 1e20, 123456789012345680000, 1e21, 1.5e21, -1e21, 1e22, NaN,
    Infinity, -Infinity, 4503599627370496.5, 9007199254740991, 0.1 + 0.2, 5e-324, 1.7976931348623157e308, 2 ** -21,
  ];
  for (let i = 0; i < 200; i += 1) xs.push(Math.round(r.next() * 1e7) / 10 ** r.int(0, 6));
  for (let i = 0; i < 60; i += 1) xs.push((r.int(0, 4000) + 0.5) / 2 ** r.int(0, 5));
  for (let i = 0; i < 60; i += 1) xs.push(r.int(0, 50) * 1048576 + r.int(0, 1048575));
  const cases = [];
  for (const x of xs) for (const d of [0, 1, 2]) cases.push({ x, d });
  for (let i = 0; i < 80; i += 1) cases.push({ x: xs[r.int(0, xs.length - 1)], d: r.int(3, 20) });
  data.to_fixed = cases.map(({ x, d }) => ({ x: enc(x), d, s: x.toFixed(d) }));
}

// 5. Math.round.
{
  const xs = [
    0, -0, 0.5, -0.5, 1.5, -1.5, 2.5, -2.5, 0.49999999999999994, -0.49999999999999994, 0.5000000000000001, 4503599627370495.5,
    4503599627370496, 9007199254740991, -9007199254740991, 1e21, -1e21, 1e-300, -1e-300, 2.4999999999999996, NaN, Infinity,
    -Infinity, 0.1, 0.9, -0.1, -0.9, 1234.4999, 1234.5, 99.5, -99.5,
  ];
  for (let i = 0; i < 200; i += 1) xs.push(Math.round((r.next() - 0.5) * 2e6) / 2 ** r.int(0, 4));
  data.math_round = xs.map((x) => ({ x: enc(x), r: enc(Math.round(x)) }));
}

// 6. Number(string).
{
  const texts = [
    "", " ", "\t\n", "0", "-0", "+0", "1", "-1", "+1", "007", "1.5", "-1.5", ".5", "5.", ".", "-", "+", "1e3", "1E3", "1e+3",
    "1e-3", "1e", "e3", ".e3", "1.e3", "1.5e3", "1e3.5", "0x1f", "0X1F", "0x", "0xg", "-0x1f", "+0x1f", "0o17", "0O17", "0o8",
    "0b101", "0B101", "0b2", "0b", "1_000", "1 000", " 12 ", "\u00a012\u00a0", "\ufeff12\ufeff", "\u200b12", "12\u2028", "12\u0085",
    "\u001c12", "Infinity", "+Infinity", "-Infinity", "infinity", "INFINITY", "Inf", "NaN", "nan", "null", "undefined", "true",
    "false", "1,5", "1.5.5", "--1", "+-1", "0.0000001", "1e21", "1e400", "-1e400", "1e-400", "123456789012345678901234567890",
    "9007199254740993", "0x20000000000001", "0xffffffffffffffffffffffffffffffffff", "0b" + "1".repeat(70), "٣", "１２",
    "12px", "px12", "1e1e1", "0.1e1", "00.5", "0e0", "-0e0", "1.7976931348623157e308", "1.7976931348623159e308", "5e-324",
    "2e-324", "4.9406564584124654e-324", "   -  1", "1\u0000", "\u00001",
  ];
  for (let i = 0; i < 200; i += 1) {
    const sign = r.pick(["", "", "-", "+"]);
    const int = r.pick(["", "0", "12", "007", "123456789012"]);
    const frac = r.pick(["", ".", ".5", ".25", ".000"]);
    const exp = r.pick(["", "", "e2", "E-3", "e+1", "e"]);
    const pad = r.pick(["", " ", "\n", "\u00a0"]);
    texts.push(`${pad}${sign}${int}${frac}${exp}${pad}`);
  }
  for (const s of trickyStrings(21, 60, 6)) texts.push(s);
  data.string_to_number = unique(texts).map((s) => ({ s: enc(s), n: enc(Number(s)) }));
}

// 7. The coercions of other values. Each value is stored as a tagged structure, and the Rust test
// reads it back into a `JsValue`. A plain object stands for any object.
{
  const values = [
    undefined, null, true, false, 0, -0, 1, -1.5, 1e21, 1e-7, NaN, Infinity, -Infinity, 12345678901234567890, "", " ", "0", "abc",
    "12", " 12 ", "0x10", "1e3", "\u0000", [], [[]], [0], [1], [1, 2], [" 7 "], ["x"], [null], [undefined], [null, null],
    [1, [2, [3]]], [{}], [[], []], [true], [NaN], ["", ""], [1e21], [1, null, 3], [undefined, 2], {}, { a: 1 },
  ];
  data.coerce = values.map((value) => ({
    value: enc(value === undefined ? undefined : value),
    string: enc(String(value)),
    number: enc(Number(value)),
    truthy: Boolean(value),
    type: value === null ? "object" : typeof value,
  }));
}

// 8. Key order of an object that got these keys in this order.
{
  const lists = [
    ["b", "a"], ["b", "10", "a", "2"], ["2", "1", "0"], ["01", "1"], ["-1", "1"], ["1.5", "1"], ["4294967294", "4294967295", "a"],
    ["4294967295", "4294967294"], ["9999999999", "5"], [" 1", "1"], ["1e3", "1000"], ["", "0"], ["0", "00", "000"],
    ["constructor", "1"], ["a", "b", "a", "1", "1"],
  ];
  for (let i = 0; i < 150; i += 1) {
    const len = r.int(0, 8);
    const keys = [];
    for (let j = 0; j < len; j += 1) {
      keys.push(
        r.pick([
          String(r.int(0, 30)), String(r.int(0, 4294967300)), "k" + r.int(0, 5), "task-" + r.int(0, 3), String(r.int(0, 3)), "0" + r.int(0, 9),
          "-" + r.int(0, 5), "", " ", r.int(0, 9) + "." + r.int(0, 9),
        ]),
      );
    }
    lists.push(keys);
  }
  data.key_order = lists.map((keys) => {
    const o = {};
    for (const k of keys) o[k] = 1;
    const seen = [];
    for (const k in o) seen.push(k);
    if (JSON.stringify(seen) !== JSON.stringify(Object.keys(o))) throw new Error("for-in and keys differ");
    return { keys: keys.map(enc), order: seen };
  });
}

// 9. JSON.parse, with lone surrogate escapes and the cases that serde_json cannot read.
{
  const good = [
    '{"a":1}', '[]', '"x"', 'null', 'true', '1', '-0', '1.5e3', '{"a":{"b":[1,2,{"c":null}]}}', '{"a":1,"a":2}', '{"b":1,"a":2,"b":3}',
    '{"1":1,"0":2}', '{"__proto__":{"x":1}}', '{"text":"x\\ud800y"}', '{"text":"\\udc00"}', '{"text":"\\ud83d"}',
    '{"text":"\\ud83d\\ude00"}', '{"text":"\\ude00\\ud83d"}', '{"text":"\\ud83d\\ud83d\\ude00"}', '{"text":"a\\\\ud800"}',
    '{"text":"\\\\\\ud800"}', '["\\ud800","\\udfff"]', '{"t":"\\ud800\\u0041"}', '{"t":"\\u0041\\udc00x"}',
    ' {"a" : [ 1 , 2 ] } ', '{"a":"\\n\\t\\"\\\\\\/\\b\\f\\r\\u0000\\u001f\\u2028\\u2029"}', '{"a":"é中😀"}', '123456789012345678901234567890',
    '0.1e-6', '1e308', '-1e-400', '{"n":12345678901234567890}', '[1e21,1e-7]', '{"saved_at":1.7e12}',
    '{"saved_at":1700000000000}', '{"saved_at":1700000000000.0}', '{"saved_at":1.5e0}', '[true,false,null]',
  ];
  const bad = [
    '', ' ', '{', '}', '{"a":}', "{'a':1}", '{"a":1,}', '[1,]', 'undefined', 'NaN', 'Infinity', '01', '1.', '.5', '+1', '"\\x41"',
    '"\\ud800', '"\n"', '{"a":1}{', '[1 2]', '{"a" 1}', 'tru', '"\t"', '\u00a01', '1e', '--1',
  ];
  const out = [];
  for (const text of [...good, ...bad]) {
    let result;
    try {
      result = { ok: enc(JSON.parse(text)) };
    } catch {
      result = { error: true };
    }
    out.push({ text, ...result });
  }
  data.parse_json = out;
}

// 10. String length in UTF-16 code units.
{
  const strings = ["", "a", "é", "中", "😀", "👨‍👩‍👧", "\ud800", "\udc00", "\ud83d", "a\ud83db", "\ud83d\ude00", "\ude00\ud83d", ...trickyStrings(31, 100, 14)];
  const extra = [];
  for (let i = 0; i < 60; i += 1) {
    let text = "";
    const n = r.int(0, 10);
    for (let j = 0; j < n; j += 1) text += r.pick([...TRICKY_CHARS, "\ud800", "\udc00", "\ud83d"]);
    extra.push(text);
  }
  data.utf16_len = [...strings, ...extra].map((s) => ({ s: enc(s), len: s.length }));
}

// 11. parseInt(text) with no radix, which the page reads the volume box with. It comes last so that
// the random stream of the sections above stays as it was.
{
  const texts = [
    "", " ", "0", "-0", "+0", "7", "-7", "+7", "007", "  42", "42  ", "\t\n42", "\u00a042", "\ufeff42", "\u200b42", "\u001c42", "\u008542",
    "\u202842", "\u205f42", "12px", "12.9", "-12.9", "1e3", "1E3", ".5", "-.5", "5.", "0x", "0X", "0x1f", "0X1F", "0x1F", "0xg", "0x1fz",
    "-0x1f", "+0x1f", " 0x1f", "0x 1f", "0x-1", "-0x0", "0x0", "0b101", "0o17", "00x1", "0x0x1", "0xffffffffffffffff", "0x1fffffffffffff",
    "0x20000000000000", "0x20000000000001", "0x20000000000002", "0x20000000000003", "0x3fffffffffffff", "0x1fffffffffffffff",
    "0x" + "f".repeat(20), "0x" + "f".repeat(32), "0x" + "f".repeat(33), "0x" + "f".repeat(40), "0x" + "f".repeat(256), "0x" + "f".repeat(300),
    "0x" + "1" + "0".repeat(30), "0x" + "8" + "0".repeat(15) + "1", "0x" + "1" + "0".repeat(13) + "8", "0x" + "1" + "0".repeat(13) + "88", "-0x" + "f".repeat(20),
    "abc", "px12", "-", "+", "--1", "+-1", "-+1", "1_000", "1,000", "1 000", "٣", "１２", "NaN", "Infinity", "-Infinity", "null", "undefined",
    "99999999999999999999", "123456789012345678901", "9007199254740993", "-9007199254740993", "9007199254740992", "9007199254740995",
    "1".repeat(400), "0".repeat(30) + "5", "5" + "0".repeat(25), "0.0000001", "0.00000001", "1e21", "100000000000000000000000", "4294967296",
    "-2147483649", "007.5", "-007", "1\u0000", "\u00001", "٠", "1\u200b", "3.99", "-3.99", "50%", "80 ", "80px", "1e-7",
  ];
  const pieces = ["", " ", "-", "+", "0", "0x", "0X", "1", "9", "a", "f", "g", ".", "e", "5", "00", "12", "x", "\u00a0", "\n", "٣"];
  for (let i = 0; i < 300; i += 1) {
    let text = "";
    const n = r.int(1, 6);
    for (let j = 0; j < n; j += 1) text += r.pick(pieces);
    texts.push(text);
  }
  for (let i = 0; i < 80; i += 1) {
    const length = r.int(14, 30);
    let digits = "";
    for (let j = 0; j < length; j += 1) digits += "0123456789abcdef"[r.int(0, 15)];
    texts.push(`0x${digits}`, digits.replace(/[a-f]/g, "7"));
  }
  data.parse_int = unique(texts).map((s) => ({ s: enc(s), n: enc(parseInt(s)) }));
}

writeVectors("ui_jscompat", data);
