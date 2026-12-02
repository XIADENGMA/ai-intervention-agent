// Shared helpers for JavaScript vector recorders.
//
// A recorder loads one of the old page scripts into a Node `vm` context with a stubbed browser,
// calls a function on a list of inputs, and writes the inputs with the outputs to
// `contract/vectors/<name>.json` (or `.json.gz` above 256 KB). A Rust test replays the inputs
// through `aiia_contract::vectors::{load, Replay}` and compares. The files have the same layout
// as the ones that the Python recorders write, so the same loader reads both.
//
// Run a recorder from the repository root:
//
//     node tools/golden/js/<name>.mjs
//
// Inputs must survive JSON. Write `NaN`, `Infinity` and huge integers as strings, and say so in
// the recorder.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

export const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
export const VECTOR_DIR = path.join(REPO, "contract", "vectors");
export const PAGE_JS = path.join(REPO, "src", "ai_intervention_agent", "static", "js");

const GZIP_ABOVE_BYTES = 256 * 1024;
const MAX_STORED_BYTES = 400 * 1024;

// mulberry32: a small seeded generator, so that a recorder gives the same file on every run.
export function rng(seed) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  return {
    next,
    int: (lo, hi) => lo + Math.floor(next() * (hi - lo + 1)),
    pick: (items) => items[Math.floor(next() * items.length)],
    chance: (p) => next() < p,
  };
}

// Characters that expose differences between a naive port and the page: white space of every
// kind, line breaks, control characters, combining marks, emoji, CJK, right-to-left text, lone
// surrogates are left out because JSON cannot carry them.
export const TRICKY_CHARS = [
  ..."abcXYZ019 _-.:/?#&=<>\"'\\",
  "\t", "\n", "\r", "\u000b", "\u000c", "\u001c", "\u001f", "\u007f", "\u0085",
  "\u00a0", "\u1680", "\u2000", "\u200a", "\u2028", "\u2029", "\u202f", "\u205f", "\u3000",
  "\u200b", "\u200d", "\ufeff", "\u0301", "\u00e9", "e\u0301", "\u0130", "\u03a3", "\u00df",
  "中", "文", "日本", "한", "\u05d0", "\u0627", "😀", "👨‍👩‍👧", "\u{10ffff}",
];

export function trickyStrings(seed, count, maxLen = 24) {
  const r = rng(seed);
  const out = [];
  for (let i = 0; i < count; i += 1) {
    const length = r.int(0, maxLen);
    let text = "";
    for (let j = 0; j < length; j += 1) text += r.pick(TRICKY_CHARS);
    out.push(text);
  }
  return out;
}

// Write `contract/vectors/<name>.json`, or `.json.gz` when the JSON passes 256 KB. The gzip header
// has no time and a fixed operating system byte, so the same data gives the same bytes.
export function writeVectors(name, data) {
  fs.mkdirSync(VECTOR_DIR, { recursive: true });
  const plain = path.join(VECTOR_DIR, `${name}.json`);
  const packed = path.join(VECTOR_DIR, `${name}.json.gz`);
  const raw = Buffer.from(`${JSON.stringify(data, null, 1)}\n`, "utf8");
  let target;
  if (raw.length > GZIP_ABOVE_BYTES) {
    fs.rmSync(plain, { force: true });
    const zipped = zlib.gzipSync(raw, { level: 9 });
    zipped[4] = zipped[5] = zipped[6] = zipped[7] = 0; // modification time
    zipped[9] = 3; // operating system: Unix
    fs.writeFileSync(packed, zipped);
    target = packed;
  } else {
    fs.rmSync(packed, { force: true });
    fs.writeFileSync(plain, raw);
    target = plain;
  }
  const size = fs.statSync(target).size;
  console.error(
    `${path.relative(REPO, target)}  ${(size / 1024).toFixed(0)} KB stored, ${(raw.length / 1024).toFixed(0)} KB of JSON`,
  );
  if (size > MAX_STORED_BYTES) {
    throw new Error(`${target} is over 400 KB stored. Record fewer cases.`);
  }
  return target;
}

// A tiny in-memory `localStorage`.
export function memoryStorage(initial = {}) {
  const map = new Map(Object.entries(initial));
  return {
    getItem: (key) => (map.has(key) ? map.get(key) : null),
    setItem: (key, value) => void map.set(key, String(value)),
    removeItem: (key) => void map.delete(key),
    clear: () => map.clear(),
    key: (index) => [...map.keys()][index] ?? null,
    get length() {
      return map.size;
    },
  };
}

// Load classic page scripts, in order, into one shared global scope, the way the page does. The
// first argument lists file names under `static/js/`. `globals` adds or replaces names on the
// global object, for example a fake `document`. Returns the context, so that a recorder can call
// `vm.runInContext("someFunction(1, 2)", context)`.
//
// Top-level `const`, `let` and `class` declarations are not properties of the context object, so
// a recorder reads them with `vm.runInContext("name", context)`.
//
// `accessors` are property descriptors that are defined on the global object before the first
// script runs. A recorder uses one to see every write to a page variable.
export function loadPageScripts(files, globals = {}, accessors = {}) {
  const sandbox = {
    console,
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    localStorage: memoryStorage(),
    sessionStorage: memoryStorage(),
    ...globals,
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  Object.defineProperties(sandbox, accessors);
  const context = vm.createContext(sandbox);
  for (const file of files) {
    const full = path.isAbsolute(file) ? file : path.join(PAGE_JS, file);
    vm.runInContext(fs.readFileSync(full, "utf8"), context, { filename: full });
  }
  return context;
}
