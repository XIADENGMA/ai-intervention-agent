// Records the submit mode from `feedback_submit_mode.js`.
//
//     LC_ALL=en_US.UTF-8 node tools/golden/js/ui_submit_mode.mjs
//
// Writes contract/vectors/ui_submit_mode.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_submit_mode.rs.
//
// Sections:
//
// * `constants`: what the file exports.
// * `read`: `getMode` over stored texts, which the page gets from `localStorage`.
// * `enter`: `_shouldSubmitOnEnter` over a grid of key events.
// * `scripts`: lists of operations against the real file, with a fake clock, a fake storage that can
//   fail, a fake answer box, a fake submit button and a fake select. Each operation records what it
//   returns and the storage after it.

import { enc, loadPageScripts, requireEnUs, rng, trickyStrings, unique, writeVectors } from "./_ui.mjs";

requireEnUs();

const KEY = "aiia.submitMode.v1";
const r = rng(0x5b3d0e);
const NOW = 1_700_000_000_000;

const data = { recorded_by: "tools/golden/js/ui_submit_mode.mjs", node: process.version };

// The page, with a document that holds the answer box, the select and the submit button.
function makeEnv(start = NOW) {
  const effects = [];
  const state = { submit: "enabled", clock: start };
  const items = new Map();
  const faults = { set: false, get: false, remove: false, mode_set: false };
  const storage = {
    getItem(key) {
      if (faults.get) throw new Error("get");
      return items.has(key) ? items.get(key) : null;
    },
    setItem(key, value) {
      if (faults.set || (faults.mode_set && key === KEY)) throw new Error("quota");
      items.set(key, String(value));
    },
    removeItem(key) {
      if (faults.remove) throw new Error("remove");
      items.delete(key);
    },
  };
  const textarea = {
    handlers: {},
    addEventListener(type, handler, capture) {
      this.handlers[type] = { handler, capture };
    },
    removeEventListener() {},
  };
  const select = {
    value: "",
    handlers: {},
    addEventListener(type, handler) {
      this.handlers[type] = handler;
    },
    removeEventListener() {},
  };
  const document = {
    readyState: "loading",
    addEventListener() {},
    getElementById(id) {
      if (id === "feedback-text") return textarea;
      if (id === "feedback-submit-mode-select") return select;
      if (id === "submit-btn") {
        if (state.submit === "missing") return null;
        return {
          disabled: state.submit === "disabled",
          click() {
            effects.push("click:submit-btn");
          },
        };
      }
      return null;
    },
  };
  const ctx = loadPageScripts(["feedback_submit_mode.js"], {
    document,
    localStorage: storage,
    Date: { now: () => state.clock },
  });
  const dump = () => Object.fromEntries([...items.entries()].sort(([a], [b]) => (a < b ? -1 : 1)));
  return { ctx, api: ctx.window.AIIA_FEEDBACK_SUBMIT_MODE, effects, state, items, faults, storage, textarea, select, dump };
}

// --- constants
{
  const { api } = makeEnv();
  data.constants = {
    STORAGE_KEY: api.STORAGE_KEY,
    SCHEMA_VERSION: api.SCHEMA_VERSION,
    DEFAULT_MODE: api.DEFAULT_MODE,
    VALID_MODES: api.VALID_MODES,
    TARGET_ID: api.TARGET_ID,
    SUBMIT_BTN_ID: api.SUBMIT_BTN_ID,
  };
}

// --- read: getMode over stored texts
const env = (modes) => `{"schema_version":1,"mode":${JSON.stringify(modes)},"saved_at":1}`;
const STORED = [
  null, "", " ", "{}", "[]", "null", "0", "1", '"enter"', "true", "false", "not json", "{", "}", "[1]", '["enter"]',
  env("enter"), env("ctrl_enter"), env("Enter"), env(" enter"), env("enter "), env("ENTER"), env("ctrl+enter"),
  env("enter\n"), env(""), env("\u0000"), env("ent\u0065r"),
  '{"schema_version":1,"mode":"enter"}',
  '{"schema_version":1,"mode":"ctrl_enter"}',
  '{"mode":"enter"}',
  '{"schema_version":2,"mode":"enter"}',
  '{"schema_version":0,"mode":"enter"}',
  '{"schema_version":-1,"mode":"enter"}',
  '{"schema_version":"1","mode":"enter"}',
  '{"schema_version":1.0,"mode":"enter"}',
  '{"schema_version":1e0,"mode":"enter"}',
  '{"schema_version":10e-1,"mode":"enter"}',
  '{"schema_version":1.0000000000000001,"mode":"enter"}',
  '{"schema_version":true,"mode":"enter"}',
  '{"schema_version":null,"mode":"enter"}',
  '{"schema_version":[1],"mode":"enter"}',
  '{"schema_version":{"a":1},"mode":"enter"}',
  '{"schema_version":1,"mode":["enter"]}',
  '{"schema_version":1,"mode":null}',
  '{"schema_version":1,"mode":5}',
  '{"schema_version":1,"mode":true}',
  '{"schema_version":1,"mode":{"enter":1}}',
  '{"schema_version":1,"mode":"enter","mode":"ctrl_enter"}',
  '{"schema_version":1,"mode":"ctrl_enter","mode":"enter"}',
  '{"schema_version":1,"schema_version":2,"mode":"enter"}',
  '{"schema_version":2,"schema_version":1,"mode":"enter"}',
  '{"schema_version":1,"mode":"enter","extra":"\\ud800"}',
  '{"schema_version":1,"mode":"\\ud800"}',
  '{"schema_version":1,"mode":"ent\\u0065r"}',
  '\ufeff{"schema_version":1,"mode":"enter"}',
  ' {"schema_version":1,"mode":"enter"} ',
  '\n\t\r{"schema_version":1,"mode":"enter"}\n',
  '\u00a0{"schema_version":1,"mode":"enter"}',
  '\u2028{"schema_version":1,"mode":"enter"}',
  '{"schema_version":1,"mode":"enter"}x',
  '{"schema_version":1,"mode":"enter"} {}',
  '[{"schema_version":1,"mode":"enter"}]',
  '{"schema_version":1,"mode":"enter",}',
  "{'schema_version':1,'mode':'enter'}",
  '{"__proto__":{"mode":"enter"},"schema_version":1}',
  '{"schema_version":1,"__proto__":{"mode":"enter"}}',
  '{"schema_version":1,"mode":"enter","__proto__":null}',
  '{"schema_version":1,"mode":"enter","nested":{"a":[1,2,{"b":null}]}}',
  '{"schema_version":1,"mode":"enter","saved_at":1.5e300}',
];
for (const text of trickyStrings(41, 30, 16)) {
  STORED.push(JSON.stringify({ schema_version: 1, mode: text }));
  STORED.push(JSON.stringify({ schema_version: 1, mode: "enter", x: text }));
  STORED.push(text);
}
data.read = unique(STORED).map((raw) => {
  const e = makeEnv();
  if (raw !== null) e.items.set(KEY, raw);
  return { raw, ret: e.api.getMode() };
});

// A storage that throws on read gives the default.
data.read_fault = (() => {
  const e = makeEnv();
  e.items.set(KEY, env("enter"));
  e.faults.get = true;
  return { ret: e.api.getMode() };
})();

// --- enter: _shouldSubmitOnEnter over a grid
const KEY_NAMES = ["Enter", "enter", "ENTER", "Return", "NumpadEnter", " ", "a", "Process", "Unidentified", "Tab", "Escape", ""];
const KEY_CODES = [13, 229, 0, 228, 230, undefined];
const COMPOSING = [false, true, undefined];

function eventOf(spec) {
  const event = { type: "keydown", key: spec.key, shiftKey: spec.shift, altKey: spec.alt, ctrlKey: spec.ctrl, metaKey: spec.meta };
  if (spec.composing !== undefined) event.isComposing = spec.composing;
  if (spec.keyCode !== undefined) event.keyCode = spec.keyCode;
  if (spec.repeat !== undefined) event.repeat = spec.repeat;
  return event;
}

{
  const specs = [];
  for (let mask = 0; mask < 16; mask += 1) {
    for (const composing of COMPOSING) {
      for (const keyCode of KEY_CODES) {
        specs.push({ key: "Enter", shift: !!(mask & 1), alt: !!(mask & 2), ctrl: !!(mask & 4), meta: !!(mask & 8), composing, keyCode });
      }
    }
  }
  for (const key of KEY_NAMES) {
    specs.push({ key, shift: false, alt: false, ctrl: false, meta: false, composing: false, keyCode: 13 });
    specs.push({ key, shift: false, alt: false, ctrl: false, meta: false, composing: undefined, keyCode: undefined });
  }
  for (let i = 0; i < 120; i += 1) {
    specs.push({
      key: r.pick(KEY_NAMES),
      shift: r.chance(0.2),
      alt: r.chance(0.2),
      ctrl: r.chance(0.2),
      meta: r.chance(0.2),
      composing: r.pick(COMPOSING),
      keyCode: r.pick(KEY_CODES),
    });
  }
  const { api } = makeEnv();
  data.enter = specs.map((spec) => ({ spec: enc(spec), ret: api._shouldSubmitOnEnter(eventOf(spec)) }));
}

// --- scripts
const MODE_NAMES = ["enter", "ctrl_enter", "Enter", " enter", "enter ", "", "x", "ctrl+enter", "ENTER", "enter\n", "ctrl_enter\u0000", "ｅnter", ...trickyStrings(43, 8, 8)];

function randomOp() {
  const roll = r.next();
  if (roll < 0.2) return { op: "set", mode: r.chance(0.6) ? r.pick(["enter", "ctrl_enter"]) : r.pick(MODE_NAMES), advance: r.int(0, 5000) };
  if (roll < 0.3) return { op: "get", advance: r.int(0, 100) };
  if (roll < 0.36) return { op: "raw", value: r.pick(STORED), advance: r.int(0, 100) };
  if (roll < 0.41) {
    // Faults mostly turn off again, so that the other operations see a storage that works.
    const on = r.chance(0.5);
    return {
      op: "faults",
      faults: { set: on && r.chance(0.4), get: on && r.chance(0.4), remove: on && r.chance(0.4), mode_set: on && r.chance(0.4) },
      advance: 0,
    };
  }
  if (roll < 0.45) return { op: "probe", advance: 0 };
  if (roll < 0.5) return { op: "setup_select", advance: 0 };
  if (roll < 0.57) return { op: "select_change", value: r.chance(0.6) ? r.pick(["enter", "ctrl_enter"]) : r.pick(MODE_NAMES), advance: r.int(0, 100) };
  if (roll < 0.63) return { op: "button", submit: r.pick(["enabled", "disabled", "missing"]), advance: 0 };
  // a key down in the answer box
  const plain = r.chance(0.6);
  const spec = plain
    ? { key: "Enter", shift: false, alt: false, ctrl: false, meta: false, composing: r.chance(0.8) ? false : r.pick(COMPOSING), keyCode: r.chance(0.8) ? 13 : r.pick(KEY_CODES), repeat: r.chance(0.2) ? true : r.pick([false, undefined]) }
    : { key: r.pick(KEY_NAMES), shift: r.chance(0.3), alt: r.chance(0.3), ctrl: r.chance(0.3), meta: r.chance(0.3), composing: r.pick(COMPOSING), keyCode: r.pick(KEY_CODES), repeat: r.pick([false, true, undefined]) };
  return { op: "key", spec, advance: r.int(0, 50) };
}

function randomScript(index) {
  const ops = [];
  if (r.chance(0.7)) ops.push({ op: "set", mode: "enter", advance: 0 });
  if (r.chance(0.9)) ops.push({ op: "setup_keydown", advance: 0 });
  if (r.chance(0.4)) ops.push({ op: "setup_select", advance: 0 });
  const length = r.int(8, 28);
  for (let i = 0; i < length; i += 1) ops.push(randomOp());
  return { name: `random-${index}`, start: NOW + r.int(0, 1_000_000), ops };
}

function runScript(script) {
  const e = makeEnv(script.start);
  const out = [];
  for (const op of script.ops) {
    e.state.clock += op.advance ?? 0;
    const rec = { ...op, now: e.state.clock };
    e.effects.length = 0;
    switch (op.op) {
      case "faults":
        Object.assign(e.faults, op.faults);
        break;
      case "raw":
        if (op.value === null) e.items.delete(KEY);
        else e.items.set(KEY, op.value);
        break;
      case "set":
        rec.ret = e.api.setMode(op.mode);
        break;
      case "get":
        rec.ret = e.api.getMode();
        break;
      case "probe":
        rec.ret = e.api._isStorageAvailable();
        break;
      case "button":
        e.state.submit = op.submit;
        break;
      case "setup_keydown": {
        const handle = e.api.setupKeydownInterceptor(e.textarea);
        rec.ret = handle !== null;
        rec.capture = e.textarea.handlers.keydown ? e.textarea.handlers.keydown.capture : null;
        break;
      }
      case "setup_select": {
        e.select.value = "";
        const select = e.api.setupSelectListener();
        rec.ret = select !== null;
        rec.select_value = e.select.value;
        break;
      }
      case "select_change": {
        const bound = e.select.handlers.change;
        rec.ret = bound ? "called" : "no-handler";
        if (bound) bound({ currentTarget: { value: op.value } });
        break;
      }
      case "key": {
        const bound = e.textarea.handlers.keydown;
        rec.ret = bound ? "called" : "no-handler";
        if (bound) {
          const event = eventOf(op.spec);
          event.defaultPrevented = false;
          event.preventDefault = function () {
            this.defaultPrevented = true;
          };
          bound.handler(event);
          rec.prevented = event.defaultPrevented;
          rec.effects = [...e.effects];
        }
        break;
      }
      default:
        throw new Error(`unknown op ${op.op}`);
    }
    rec.storage = e.dump();
    out.push(enc(rec));
  }
  return { name: script.name, start: script.start, ops: out };
}

{
  const scripts = [];
  // One readable script that shows the whole life of the setting.
  scripts.push({
    name: "readable",
    start: NOW,
    ops: [
      { op: "get", advance: 0 },
      { op: "setup_keydown", advance: 0 },
      { op: "setup_select", advance: 0 },
      { op: "key", spec: { key: "Enter", shift: false, alt: false, ctrl: false, meta: false, composing: false, keyCode: 13, repeat: false }, advance: 10 },
      { op: "set", mode: "enter", advance: 1000 },
      { op: "key", spec: { key: "Enter", shift: false, alt: false, ctrl: false, meta: false, composing: false, keyCode: 13, repeat: false }, advance: 10 },
      { op: "key", spec: { key: "Enter", shift: false, alt: false, ctrl: false, meta: false, composing: false, keyCode: 13, repeat: true }, advance: 10 },
      { op: "key", spec: { key: "Enter", shift: false, alt: false, ctrl: false, meta: false, composing: true, keyCode: 229, repeat: false }, advance: 10 },
      { op: "key", spec: { key: "Enter", shift: true, alt: false, ctrl: false, meta: false, composing: false, keyCode: 13, repeat: false }, advance: 10 },
      { op: "button", submit: "disabled", advance: 0 },
      { op: "key", spec: { key: "Enter", shift: false, alt: false, ctrl: false, meta: false, composing: false, keyCode: 13, repeat: false }, advance: 10 },
      { op: "button", submit: "missing", advance: 0 },
      { op: "key", spec: { key: "Enter", shift: false, alt: false, ctrl: false, meta: false, composing: false, keyCode: 13, repeat: false }, advance: 10 },
      { op: "select_change", value: "ctrl_enter", advance: 10 },
      { op: "select_change", value: "nope", advance: 10 },
      { op: "setup_select", advance: 0 },
    ],
  });
  // The time is written with the number rules of JSON.stringify, whatever its size.
  for (const start of [0, 1e21, 1700000000000.5, 0.1 + 0.2, 5e-7, 123456789012345680000, 9007199254740993, -5]) {
    scripts.push({
      name: `clock-${start}`,
      start,
      ops: [
        { op: "set", mode: "enter", advance: 0 },
        { op: "set", mode: "ctrl_enter", advance: 0.5 },
        { op: "set", mode: "enter", advance: 1e15 },
      ],
    });
  }
  for (let i = 0; i < 140; i += 1) scripts.push(randomScript(i));
  data.scripts = scripts.map(runScript);
}

writeVectors("ui_submit_mode", data);
