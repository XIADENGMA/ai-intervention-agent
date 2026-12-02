// Records the draft store from `feedback_drafts.js`.
//
//     LC_ALL=en_US.UTF-8 node tools/golden/js/ui_drafts.mjs
//
// Writes contract/vectors/ui_drafts.json(.gz). Replayed by crates/aiia-ui-core/tests/vectors_ui_drafts.rs.
//
// Two kinds of vectors:
//
// * `normalize` and `apply` call `_normalizeDraft` and `_applyTtlAndLru` on objects that came out of
//   `JSON.parse`, which is how the page gets them. `apply` fixes the clock.
// * `scripts` run a list of operations against the real file, with a fake clock, a fake storage that
//   can fail, a fake textarea and fake timers. Each operation records its result, the storage and
//   the memory cache after it. A script is replayed by the Rust `DraftStore`.
//
// The page puts the whole store in one local storage key. A storage dump is the object of all keys.

import { enc, loadPageScripts, requireEnUs, rng, trickyStrings, unique, writeVectors } from "./_ui.mjs";

requireEnUs();

const KEY = "aiia.feedbackDrafts.v1";
const r = rng(0xd4af75);
const DAY = 86_400_000;
const NOW = 1_700_000_000_000;

const data = { recorded_by: "tools/golden/js/ui_drafts.mjs", node: process.version };

// --- the constants the file exports.
{
  const ctx = loadPageScripts(["feedback_drafts.js"], { document: fakeDocument().document });
  const api = ctx.window.AIIA_FEEDBACK_DRAFTS;
  data.constants = {
    STORAGE_KEY: api.STORAGE_KEY,
    SCHEMA_VERSION: api.SCHEMA_VERSION,
    TARGET_ID: api.TARGET_ID,
    TTL_MS: api.TTL_MS,
    MAX_DRAFTS: api.MAX_DRAFTS,
    INPUT_DEBOUNCE_MS: api.INPUT_DEBOUNCE_MS,
    SYNC_INTERVAL_MS: api.SYNC_INTERVAL_MS,
  };
}

function fakeDocument(state = {}) {
  const handlers = {};
  const windowHandlers = {};
  const textarea = {
    value: "",
    handlers: {},
    addEventListener(type, handler) {
      this.handlers[type] = handler;
    },
    removeEventListener() {},
  };
  const document = {
    readyState: "loading",
    hidden: false,
    addEventListener(type, handler) {
      handlers[type] = handler;
    },
    getElementById() {
      return state.noTextarea ? null : textarea;
    },
  };
  return { document, handlers, windowHandlers, textarea };
}

// --- shapes of a draft entry and of an envelope.
const TEXTS = [
  "hello", "a", "  padded  ", "line1\nline2", "😀", "中文", "\u2028", "\ud800", "x".repeat(300), "0", "null", "{}", "\\", '"quoted"',
  "\u0000\u001f", ...trickyStrings(5, 12, 10),
];
const POOL_IDS = ["a", "b", "c", "task-1", "task-2", "1", "2", "10", "0", "01", "abc", "__proto__", "constructor", "toString", "text", "saved_at", " ", "é中"];

function entryShapes(now) {
  const fresh = now - r.int(0, 6 * DAY);
  return [
    { text: r.pick(TEXTS), saved_at: fresh },
    { text: r.pick(TEXTS), saved_at: fresh },
    { text: r.pick(TEXTS), saved_at: fresh },
    { text: r.pick(TEXTS), saved_at: now - 7 * DAY },
    { text: r.pick(TEXTS), saved_at: now - 7 * DAY - 1 },
    { text: r.pick(TEXTS), saved_at: now - 7 * DAY + 1 },
    { text: r.pick(TEXTS), saved_at: now - 30 * DAY },
    { text: r.pick(TEXTS), saved_at: now + DAY },
    { text: r.pick(TEXTS), saved_at: now },
    { text: r.pick(TEXTS), saved_at: now - 1000.5 },
    { text: "", saved_at: fresh },
    { text: r.pick(TEXTS) },
    { text: r.pick(TEXTS), saved_at: null },
    { text: r.pick(TEXTS), saved_at: "1700000000000" },
    { text: r.pick(TEXTS), saved_at: true },
    { text: r.pick(TEXTS), saved_at: [fresh] },
    { text: r.pick(TEXTS), saved_at: {} },
    { text: r.pick(TEXTS), saved_at: -1 },
    { text: r.pick(TEXTS), saved_at: 1e300 },
    { text: r.pick(TEXTS), saved_at: 0 },
    { text: 5, saved_at: fresh },
    { text: null, saved_at: fresh },
    { text: ["a"], saved_at: fresh },
    { text: { a: 1 }, saved_at: fresh },
    { text: true, saved_at: fresh },
    { saved_at: fresh },
    {},
    [],
    ["a"],
    null,
    5,
    "text",
    true,
    { text: r.pick(TEXTS), saved_at: fresh, extra: 1 },
  ];
}

function randomDrafts(now, count, pool = POOL_IDS) {
  const out = {};
  for (let i = 0; i < count; i += 1) {
    const id = r.chance(0.2) ? `task-${r.int(0, 80)}` : r.chance(0.2) ? String(r.int(0, 80)) : r.pick(pool);
    // JSON.parse keeps "__proto__" as an own key, so build the text with the key in place.
    Object.defineProperty(out, id, { value: r.pick(entryShapes(now)), enumerable: true, writable: true, configurable: true });
  }
  return out;
}

// --- normalize
{
  const texts = [];
  for (let i = 0; i < 4; i += 1) for (const shape of entryShapes(NOW)) texts.push(JSON.stringify(shape));
  texts.push('{"text":"a","saved_at":1e308}', '{"text":"a","saved_at":-0}', '{"text":"a","saved_at":1.5e3}', '{"text":"\\ud800","saved_at":1}', '{"text":"a","saved_at":1,"text":"b"}');
  data.normalize = unique(texts).map((raw) => {
    const ctx = loadPageScripts(["feedback_drafts.js"], { document: fakeDocument().document });
    return { raw, ret: enc(ctx.window.AIIA_FEEDBACK_DRAFTS._normalizeDraft(JSON.parse(raw))) };
  });
}

// --- apply: TTL, order and the cap of 50.
{
  const cases = [];
  const mk = (drafts, now = NOW) => {
    const raw = JSON.stringify(drafts);
    cases.push({ raw, now });
  };
  mk({});
  mk({ a: { text: "x", saved_at: NOW } });
  mk({ a: { text: "x", saved_at: NOW - 7 * DAY }, b: { text: "y", saved_at: NOW - 7 * DAY - 1 } });
  mk({ b: { text: "x", saved_at: NOW }, a: { text: "y", saved_at: NOW } });
  mk({ 10: { text: "x", saved_at: NOW }, 2: { text: "y", saved_at: NOW }, a: { text: "z", saved_at: NOW }, 1: { text: "w", saved_at: NOW } });
  mk({ a: { text: "x", saved_at: NOW - 5 }, b: { text: "y", saved_at: NOW - 3 }, c: { text: "z", saved_at: NOW - 3 }, 7: { text: "w", saved_at: NOW - 9 } });
  cases.push({ raw: '{"__proto__":{"text":"x","saved_at":1700000000000},"a":{"text":"y","saved_at":1700000000000}}', now: NOW });
  cases.push({ raw: '[{"text":"x","saved_at":1700000000000},{"text":"y","saved_at":1700000000000}]', now: NOW });
  // More than 50 fresh drafts, with ties, so that the cap and the order of ties show.
  for (const tie of [false, true]) {
    const big = {};
    for (let i = 0; i < 70; i += 1) big[i % 2 ? `task-${i}` : String(i * 3)] = { text: `t${i}`, saved_at: tie ? NOW - (i % 4) : NOW - i * 1000 };
    mk(big);
  }
  {
    // The text lists the named keys first and the numeric keys last. JavaScript visits the numeric
    // keys first, so with equal times they take the first places when the list is cut.
    const named = Array.from({ length: 40 }, (_, i) => `"task-${i}":{"text":"t","saved_at":${NOW - 5}}`);
    const numeric = Array.from({ length: 30 }, (_, i) => `"${(29 - i) * 7}":{"text":"n","saved_at":${NOW - 5}}`);
    cases.push({ raw: `{${[...named, ...numeric].join(",")}}`, now: NOW });
  }
  const bigWithProto = '{' + Array.from({ length: 55 }, (_, i) => `"k${i}":{"text":"t","saved_at":${NOW - i}}`).join(",") + ',"__proto__":{"text":"p","saved_at":' + NOW + '}}';
  cases.push({ raw: bigWithProto, now: NOW });
  for (let i = 0; i < 70; i += 1) {
    const count = r.pick([0, 1, 2, 3, 5, 8, 20, 60, 90]);
    const drafts = randomDrafts(NOW + r.int(0, 3) * DAY, count);
    cases.push({ raw: JSON.stringify(drafts), now: NOW + r.int(0, 3) * DAY });
  }
  data.apply = cases.map(({ raw, now }) => {
    const ctx = loadPageScripts(["feedback_drafts.js"], { document: fakeDocument().document, Date: { now: () => now } });
    return { raw, now, ret: enc(ctx.window.AIIA_FEEDBACK_DRAFTS._applyTtlAndLru(JSON.parse(raw))) };
  });
}

// --- scripts
function randomEnvelopeText(now) {
  const kind = r.int(0, 11);
  const drafts = randomDrafts(now, r.pick([0, 1, 2, 3, 5, 12, 60]));
  switch (kind) {
    case 0:
      return null;
    case 1:
      return "";
    case 2:
      return "not json";
    case 3:
      return JSON.stringify({ schema_version: 2, drafts, saved_at: now });
    case 4:
      return JSON.stringify({ schema_version: "1", drafts, saved_at: now });
    case 5:
      return JSON.stringify({ drafts });
    case 6:
      return JSON.stringify({ schema_version: 1, drafts: r.pick([null, 5, "x", true, [], [{ text: "a", saved_at: now }]]) });
    case 7:
      return JSON.stringify([1, 2]);
    case 8:
      return r.pick(["null", "5", '"x"', "true"]);
    default:
      return JSON.stringify({ schema_version: r.pick([1, 1, 1, 1.0]), drafts, saved_at: now - r.int(0, 1000) });
  }
}

function randomMemory(known, ids) {
  const out = {};
  const n = r.pick([0, 0, 1, 2, 3, 5, 9, 60]);
  for (let i = 0; i < n; i += 1) {
    const id = r.chance(0.15) ? `task-${r.int(0, 70)}` : r.pick(ids);
    // Reuse the text that a script saved for this id, so that the unchanged-text rule shows.
    const text = known.has(id) && r.chance(0.5) ? known.get(id) : r.pick(TEXTS);
    const value = r.pick([text, text, text, r.pick(TEXTS), "", 5, null, true, { a: 1 }, ["a"]]);
    Object.defineProperty(out, id, { value, enumerable: true, writable: true, configurable: true });
  }
  return out;
}

function runScript(script) {
  const ui = fakeDocument({ noTextarea: script.noTextarea });
  const storageMap = new Map(Object.entries(script.storage_init));
  const faults = { set: false, get: false, remove: false, drafts_set: false };
  const storage = {
    getItem(key) {
      if (faults.get) throw new Error("get");
      return storageMap.has(key) ? storageMap.get(key) : null;
    },
    setItem(key, value) {
      if (faults.set || (faults.drafts_set && key === KEY)) throw new Error("quota");
      storageMap.set(key, String(value));
    },
    removeItem(key) {
      if (faults.remove) throw new Error("remove");
      storageMap.delete(key);
    },
  };
  let clock = script.start;
  let nextTimer = 1;
  const timers = { timeouts: new Map(), intervals: new Map() };
  const trace = { set_timeout: [], clear_timeout: 0, set_interval: [], clear_interval: 0 };
  const fakes = {
    setTimeout(fn, ms) {
      const id = nextTimer++;
      timers.timeouts.set(id, { fn, ms });
      trace.set_timeout.push(ms);
      return id;
    },
    clearTimeout(id) {
      trace.clear_timeout += 1;
      timers.timeouts.delete(id);
    },
    setInterval(fn, ms) {
      const id = nextTimer++;
      timers.intervals.set(id, { fn, ms });
      trace.set_interval.push(ms);
      return id;
    },
    clearInterval(id) {
      trace.clear_interval += 1;
      timers.intervals.delete(id);
    },
  };
  const ctx = loadPageScripts(["feedback_drafts.js"], {
    document: ui.document,
    localStorage: storage,
    Date: { now: () => clock },
    addEventListener(type, handler) {
      ui.windowHandlers[type] = handler;
    },
    ...fakes,
  });
  const api = ctx.window.AIIA_FEEDBACK_DRAFTS;
  const dump = () => Object.fromEntries([...storageMap.entries()].sort(([a], [b]) => (a < b ? -1 : 1)));
  const setMemory = (memory, raw) => {
    if (raw !== undefined) {
      ctx.window.taskTextareaContents = JSON.parse(raw);
      return;
    }
    ctx.window.taskTextareaContents = memory === undefined ? undefined : JSON.parse(JSON.stringify(memory, null, 0));
  };
  const memoryNow = () => (ctx.window.taskTextareaContents === undefined ? undefined : ctx.window.taskTextareaContents);
  const out = [];
  for (const op of script.ops) {
    clock += op.advance ?? 0;
    const rec = { ...op, now: clock };
    const before = { ...trace, set_timeout: [...trace.set_timeout], set_interval: [...trace.set_interval] };
    const traceDiff = () => ({
      set_timeout: trace.set_timeout.slice(before.set_timeout.length),
      clear_timeout: trace.clear_timeout - before.clear_timeout,
      set_interval: trace.set_interval.slice(before.set_interval.length),
      clear_interval: trace.clear_interval - before.clear_interval,
    });
    switch (op.op) {
      case "faults":
        Object.assign(faults, op.faults);
        break;
      case "save":
        rec.ret = api.saveDraft(op.id, op.text);
        break;
      case "get":
        rec.ret = api.getDraft(op.id);
        break;
      case "clear":
        rec.ret = api.clearDraft(op.id);
        break;
      case "clear_all":
        rec.ret = api.clearAllDrafts();
        break;
      case "load":
        rec.ret = api.loadAllDrafts();
        break;
      case "hydrate":
        setMemory(op.memory);
        rec.ret = api.hydrateMemoryCache();
        rec.memory_after = memoryNow();
        break;
      case "reconcile":
        setMemory(op.memory, op.memory_raw);
        rec.ret = api.reconcileMemoryToStorage();
        break;
      case "flush":
        setMemory(op.memory);
        ctx.window.activeTaskId = op.active;
        ui.textarea.value = op.textarea;
        rec.ret = api.flushActiveTextareaDraft();
        rec.memory_after = memoryNow();
        rec.trace = traceDiff();
        break;
      case "init": {
        setMemory(op.memory);
        ctx.window.activeTaskId = op.active;
        ui.textarea.value = op.textarea;
        ui.document.hidden = op.hidden;
        const result = api.init();
        rec.ret = result === null ? null : { has_input: result.input !== null, has_interval: result.intervalId !== null };
        rec.memory_after = memoryNow();
        rec.trace = traceDiff();
        break;
      }
      case "visibility": {
        setMemory(op.memory);
        ctx.window.activeTaskId = op.active;
        ui.textarea.value = op.textarea;
        ui.document.hidden = op.hidden;
        const handler = ui.handlers.visibilitychange;
        rec.ret = handler ? "called" : "no_handler";
        if (handler) handler();
        rec.memory_after = memoryNow();
        rec.trace = traceDiff();
        break;
      }
      case "pagehide": {
        setMemory(op.memory);
        ctx.window.activeTaskId = op.active;
        ui.textarea.value = op.textarea;
        const handler = ui.windowHandlers.pagehide;
        rec.ret = handler ? "called" : "no_handler";
        if (handler) handler();
        rec.memory_after = memoryNow();
        rec.trace = traceDiff();
        break;
      }
      case "input": {
        // Input events on the textarea. Then the last timer of the debounce fires, or not.
        ctx.window.activeTaskId = op.active;
        ui.textarea.value = op.textarea;
        const handler = ui.textarea.handlers.input;
        rec.ret = handler ? "handled" : "no_handler";
        if (handler) {
          for (let i = 0; i < op.times; i += 1) handler();
          rec.pending_timers = [...timers.timeouts.values()].map((t) => t.ms);
          if (op.fire) {
            for (const [id, t] of [...timers.timeouts.entries()]) {
              timers.timeouts.delete(id);
              t.fn();
            }
          }
        }
        rec.trace = traceDiff();
        break;
      }
      default:
        throw new Error(op.op);
    }
    rec.storage = dump();
    out.push(enc(rec));
  }
  return { ...script, ops: undefined, result: out };
}

function randomScript(index) {
  const start = NOW + r.int(0, 3) * DAY;
  const storage_init = {};
  const seed = r.chance(0.5) ? randomEnvelopeText(start) : null;
  if (seed !== null) storage_init[KEY] = seed;
  if (r.chance(0.05)) storage_init.other = "kept";
  const ops = [];
  const ids = [r.pick(POOL_IDS), r.pick(POOL_IDS), r.pick(POOL_IDS), `task-${r.int(0, 8)}`];
  const known = new Map();
  const pickId = () => (r.chance(0.04) ? "" : r.pick(ids));
  const pickText = () => r.pick([...TEXTS, "", "same"]);
  const active = () => r.pick([...ids, ...ids, null, "", 5, undefined]);
  const advance = () => r.pick([0, 0, 1, 1000, 60_000, 3_600_000, DAY, 3 * DAY, 8 * DAY]);
  const length = r.int(4, 18);
  if (r.chance(0.65)) {
    ops.push({ op: "init", advance: 0, memory: randomMemory(known, ids), active: active(), textarea: r.pick(TEXTS), hidden: r.chance(0.3) });
  }
  for (let i = 0; i < length; i += 1) {
    const kind = r.pick(["save", "save", "save", "save", "save", "get", "get", "get", "clear", "load", "load", "hydrate", "reconcile", "reconcile", "flush", "clear_all", "faults", "init", "visibility", "pagehide", "input", "input", "input"]);
    const base = { op: kind, advance: advance() };
    switch (kind) {
      case "save": {
        const text = pickText();
        const id = pickId();
        if (text) known.set(id, text);
        ops.push({ ...base, id, text });
        break;
      }
      case "get":
      case "clear":
        ops.push({ ...base, id: pickId() });
        break;
      case "faults":
        ops.push({
          ...base,
          faults: r.pick([
            { set: true, get: false, remove: false, drafts_set: false },
            { set: false, get: true, remove: false, drafts_set: false },
            { set: false, get: false, remove: true, drafts_set: false },
            { set: false, get: false, remove: false, drafts_set: true },
            { set: false, get: false, remove: false, drafts_set: false },
            { set: false, get: false, remove: false, drafts_set: false },
            { set: false, get: false, remove: false, drafts_set: false },
          ]),
        });
        break;
      case "hydrate":
      case "reconcile":
        ops.push({ ...base, memory: randomMemory(known, ids) });
        break;
      case "flush":
      case "visibility":
      case "pagehide":
      case "init":
        ops.push({ ...base, memory: randomMemory(known, ids), active: active(), textarea: r.pick([...TEXTS, ""]), hidden: r.chance(0.4) });
        break;
      case "input":
        ops.push({ ...base, active: active(), textarea: r.pick([...TEXTS, ""]), times: r.pick([1, 1, 2, 3]), fire: r.chance(0.6) });
        break;
      default:
        ops.push(base);
    }
  }
  return { name: `script-${index}`, start, storage_init, noTextarea: r.chance(0.08), ops };
}

const scripts = [];
// A handful of readable scripts first.
scripts.push({
  name: "save-get-clear",
  start: NOW,
  storage_init: {},
  noTextarea: false,
  ops: [
    { op: "save", id: "a", text: "hello", advance: 0 },
    { op: "get", id: "a", advance: 10 },
    { op: "save", id: "b", text: "two", advance: 10 },
    { op: "load", advance: 0 },
    { op: "save", id: "a", text: "", advance: 5 },
    { op: "get", id: "a", advance: 0 },
    { op: "clear", id: "b", advance: 0 },
    { op: "load", advance: 0 },
    { op: "save", id: "__proto__", text: "x", advance: 0 },
    { op: "load", advance: 0 },
    { op: "get", id: "__proto__", advance: 0 },
    { op: "save", id: "a", text: "late", advance: 8 * DAY },
    { op: "get", id: "a", advance: 8 * DAY },
    { op: "clear_all", advance: 0 },
  ],
});
{
  // A stored own __proto__ key takes the new draft and then holds one of the 50 places.
  const fresh = Array.from({ length: 50 }, (_, i) => `"k${i}":{"text":"t${i}","saved_at":${NOW - 1000 * (i + 1)}}`);
  const old = `"__proto__":{"text":"old","saved_at":${NOW - 10 * DAY}}`;
  scripts.push({
    name: "proto-slot",
    start: NOW,
    storage_init: { [KEY]: `{"schema_version":1,"drafts":{${[old, ...fresh].join(",")}},"saved_at":${NOW}}` },
    noTextarea: false,
    ops: [
      { op: "load", advance: 0 },
      { op: "save", id: "__proto__", text: "new", advance: 10 },
      { op: "load", advance: 0 },
      { op: "save", id: "__proto__", text: "", advance: 10 },
      { op: "load", advance: 0 },
    ],
  });
  // The memory text lists the named keys first. JavaScript visits the numeric keys first.
  const memNamed = Array.from({ length: 40 }, (_, i) => `"task-${i}":"text ${i}"`);
  const memNumeric = Array.from({ length: 30 }, (_, i) => `"${(29 - i) * 3}":"num ${i}"`);
  scripts.push({
    name: "reconcile-order",
    start: NOW,
    storage_init: {},
    noTextarea: false,
    ops: [
      { op: "reconcile", memory_raw: `{${[...memNamed, ...memNumeric].join(",")}}`, advance: 0 },
      { op: "load", advance: 0 },
    ],
  });
}
for (let i = 0; i < 260; i += 1) scripts.push(randomScript(i));

data.scripts = scripts.map((script) => {
  const recorded = runScript(script);
  return {
    name: script.name,
    start: script.start,
    storage_init: script.storage_init,
    no_textarea: script.noTextarea,
    ops: recorded.result,
  };
});

writeVectors("ui_drafts", data);
