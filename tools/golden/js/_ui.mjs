// Helpers that the recorders of the composer slice share. `_util.mjs` stays as the lead wrote it.
//
// JSON cannot carry everything that a JavaScript value can. `enc` rewrites the rest into small
// tagged objects, and `tests/common/mod.rs` in `aiia-ui-core` reads them back:
//
//   {"$utf16": [55357, 56832]}   a string with a lone surrogate, as UTF-16 code units
//   {"$num": "NaN"}              NaN, "Infinity", "-Infinity" and "-0"
//   {"$undefined": true}         undefined
//
// A Rust `String` cannot hold a lone surrogate, so the Rust side reads a `$utf16` value with
// `String::from_utf16_lossy`. The browser boundary does the same, and the recorders say where
// that changes a result.

export { REPO, PAGE_JS, VECTOR_DIR, TRICKY_CHARS, rng, trickyStrings, writeVectors, memoryStorage, loadPageScripts } from "./_util.mjs";

export function enc(value) {
  if (value === undefined) return { $undefined: true };
  if (value === null || typeof value === "boolean") return value;
  if (typeof value === "number") {
    if (Number.isNaN(value)) return { $num: "NaN" };
    if (value === Infinity) return { $num: "Infinity" };
    if (value === -Infinity) return { $num: "-Infinity" };
    if (Object.is(value, -0)) return { $num: "-0" };
    return value;
  }
  if (typeof value === "string") {
    if (value.isWellFormed()) return value;
    const units = [];
    for (let i = 0; i < value.length; i += 1) units.push(value.charCodeAt(i));
    return { $utf16: units };
  }
  if (Array.isArray(value)) return value.map(enc);
  if (typeof value === "object") {
    const out = {};
    for (const key of Object.keys(value)) {
      if (!key.isWellFormed()) throw new Error("a key with a lone surrogate cannot be recorded");
      Object.defineProperty(out, key, {
        value: enc(value[key]),
        enumerable: true,
        writable: true,
        configurable: true,
      });
    }
    return out;
  }
  throw new Error(`cannot record a ${typeof value}`);
}

// Run `fn` and give back what it returns, or the message of what it throws.
export function attempt(fn) {
  try {
    return { ok: enc(fn()) };
  } catch (error) {
    return { threw: String(error && error.message ? error.message : error) };
  }
}

// The engine's default locale decides what `Intl.NumberFormat()` and a plural rule for an unknown
// tag give. The vectors are recorded for en-US, so a recorder stops when it runs elsewhere.
export function requireEnUs() {
  const locale = new Intl.DateTimeFormat().resolvedOptions().locale;
  if (locale !== "en-US") {
    throw new Error(
      `the default locale is ${locale}. Record the vectors with LC_ALL=en_US.UTF-8 so that they match the committed files.`,
    );
  }
}

// Each element of `groups` is an array of the choices for one position. Returns every
// combination, in order. Use it for small structured grids.
export function product(groups) {
  let rows = [[]];
  for (const group of groups) {
    const next = [];
    for (const row of rows) for (const item of group) next.push([...row, item]);
    rows = next;
  }
  return rows;
}

// Remove duplicate cases, keeping the first, by the JSON text of the input.
export function unique(cases, keyOf = (c) => JSON.stringify(c)) {
  const seen = new Set();
  const out = [];
  for (const item of cases) {
    const key = keyOf(item);
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(item);
  }
  return out;
}
