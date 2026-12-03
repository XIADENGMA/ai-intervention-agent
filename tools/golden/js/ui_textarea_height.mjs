// Records the height memory of the message box in
// `static/js/feedback_textarea_height.js`.
//
//     node tools/golden/js/ui_textarea_height.mjs
//
// Writes contract/vectors/ui_textarea_height.json(.gz). The Rust replay is
// crates/aiia-ui-core/tests/vectors_ui_textarea_height.rs.
//
// Sections:
//
// * `constants`: the numbers and names of the file, read from its public object.
// * `clamp`: the rule behind both reading and writing, over numbers of every kind.
// * `read`, `persist`: `readPersistedHeight` and `persistHeight` against stored texts of every
//   shape and against values of every type, each with a failing store.
// * `scenarios`: lists of steps against the real file with a model of the page: a box with an
//   inline height and a rendered height, a store, a clock and the timers of the debounce. The
//   observer is fired by hand, as in `tests/test_textarea_height_is_saved_only_after_a_drag_r1036.py`,
//   which this model follows. A step is recorded with what reached the page (the writes to the
//   style attribute and to the store, in order) and the state read back after it.
//
// What the recording leaves out: the `ResizeObserver` object itself and the `addEventListener`
// calls. The Rust page owns them as guards. The scenarios record their count, so that a binding
// which leaks one is seen, and which of the two ways (observer or `mouseup` and `touchend`) the
// file chose.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { enc, PAGE_JS, rng, writeVectors } from "./_ui.mjs";

const FILE = path.join(PAGE_JS, "feedback_textarea_height.js");
const source = fs.readFileSync(FILE, "utf8");
const KEY = "aiia.feedbackTextareaHeight.v1";
const num = (value) => String(value);

// ---- the model of the page -----------------------------------------------------------------

function makePage(env) {
  const trace = [];
  const note = (line) => trace.push(line);
  const storage = new Map();
  if (env.stored !== null) storage.set(KEY, env.stored);
  const world = {
    now: 1796184000000,
    inline: env.inline,
    offset: env.offset,
    throwsOnGet: env.throws_get,
    throwsOnSet: env.throws_set,
  };
  const timers = new Map();
  let nextTimer = 1;
  const observers = [];
  const listeners = new Map();
  const addListener = (type, fn) => {
    if (!listeners.has(type)) listeners.set(type, []);
    listeners.get(type).push(fn);
  };
  const removeListener = (type, fn) => {
    listeners.set(type, (listeners.get(type) || []).filter((other) => other !== fn));
  };

  class FakeResizeObserver {
    constructor(callback) {
      this.callback = callback;
      this.disconnected = false;
      this.watching = 0;
      observers.push(this);
    }
    observe() { this.watching += 1; }
    disconnect() { this.disconnected = true; }
  }

  const box = {
    id: "feedback-text",
    get offsetHeight() { return world.offset; },
    style: {
      get height() { return world.inline; },
      set height(value) {
        note(`style.height=${value}`);
        world.inline = String(value);
      },
    },
    addEventListener: addListener,
    removeEventListener: removeListener,
  };

  const document = {
    readyState: "complete",
    addEventListener() {},
    getElementById: (id) => (id === "feedback-text" && !env.no_box ? box : null),
  };
  const localStorage = {
    getItem(key) {
      if (world.throwsOnGet) throw new Error("denied");
      return storage.has(key) ? storage.get(key) : null;
    },
    setItem(key, value) {
      if (world.throwsOnSet) throw new Error("quota");
      note(`storage.set ${key}=${value}`);
      storage.set(key, String(value));
    },
  };
  const sandbox = {
    Date: { now: () => world.now },
    JSON, Math, Number, Object, String,
    console: { debug() {}, warn() {}, error() {}, log() {} },
    document,
    localStorage,
    setTimeout(fn, ms) {
      const id = nextTimer++;
      timers.set(id, { fn, ms });
      note(`timer.start ${ms}`);
      return id;
    },
    clearTimeout(id) {
      if (timers.delete(id)) note("timer.clear");
    },
  };
  if (env.observer) sandbox.ResizeObserver = FakeResizeObserver;
  sandbox.window = sandbox;
  return { sandbox, trace, world, storage, timers, observers, listeners, box };
}

function loadApi(page) {
  vm.createContext(page.sandbox);
  vm.runInContext(source, page.sandbox, { filename: FILE });
  return page.sandbox.window.AIIA_FEEDBACK_TEXTAREA_HEIGHT;
}

function snapshotState(page) {
  const raw = page.storage.get(KEY);
  let saved = null;
  try {
    saved = raw === undefined ? null : JSON.parse(raw).height_px;
  } catch (_error) {
    saved = "unparseable";
  }
  return {
    inline: page.world.inline,
    offset: num(page.world.offset),
    saved,
    stored_raw: raw === undefined ? null : raw,
    timers: [...page.timers.values()].map((timer) => timer.ms),
    observers: page.observers.filter((observer) => !observer.disconnected).length,
    listeners: {
      mouseup: (page.listeners.get("mouseup") || []).length,
      touchend: (page.listeners.get("touchend") || []).length,
    },
  };
}

// ---- the steps -----------------------------------------------------------------------------

function runScenario(scenario) {
  const page = makePage(scenario.env);
  const api = loadApi(page);
  const out = [];
  const record = (op, extra = {}) => {
    const lines = page.trace.splice(0, page.trace.length);
    out.push({ op, trace: lines, state: snapshotState(page), ...extra });
  };
  // The file starts itself when it loads: that is the first snapshot.
  record("load");
  const resized = () => {
    for (const observer of page.observers) {
      if (!observer.disconnected) observer.callback([], observer);
    }
  };
  const fire = (type) => {
    for (const fn of [...(page.listeners.get(type) || [])]) fn({ type });
  };
  for (const step of scenario.steps) {
    switch (step.op) {
      case "init": {
        const binding = api.init();
        record("init", { bound: binding !== null, mode: binding === null ? null : binding.mode });
        break;
      }
      case "apply": {
        const applied = api.applyPersistedHeight(page.box);
        record("apply", { applied });
        break;
      }
      case "resized": {
        resized();
        record("resized");
        break;
      }
      case "mouseup":
      case "touchend": {
        fire(step.op);
        record(step.op);
        break;
      }
      case "settle": {
        // Let the debounce run out: every timer that is waiting runs, in the order it was made.
        for (const [id, timer] of Array.from(page.timers)) {
          page.timers.delete(id);
          timer.fn();
        }
        record("settle");
        break;
      }
      case "drag": {
        // What the native grip does: the dragged height goes into the style attribute of the box.
        page.world.inline = `${step.px}px`;
        page.world.offset = step.px;
        resized();
        record("drag");
        break;
      }
      case "relayout": {
        // What the page does by itself: the box changes size, its style attribute does not.
        page.world.offset = step.px;
        resized();
        record("relayout");
        break;
      }
      case "offset": {
        page.world.offset = step.px;
        record("offset");
        break;
      }
      case "inline": {
        page.world.inline = step.text;
        record("inline");
        break;
      }
      case "storage": {
        if (step.value === null) page.storage.delete(KEY);
        else page.storage.set(KEY, step.value);
        record("storage");
        break;
      }
      case "clock": {
        page.world.now = step.now;
        record("clock");
        break;
      }
      case "fail": {
        if (step.get !== undefined) page.world.throwsOnGet = step.get;
        if (step.set !== undefined) page.world.throwsOnSet = step.set;
        record("fail");
        break;
      }
      default:
        throw new Error(`unknown step ${step.op}`);
    }
  }
  return out;
}

// ---- pure rules ----------------------------------------------------------------------------

const baseEnv = {
  stored: null, inline: "", offset: 180, throws_get: false, throws_set: false, observer: true, no_box: false,
};
const withEnv = (patch, steps) => ({ env: { ...baseEnv, ...patch }, steps });
const record = (height) => JSON.stringify({ schema_version: 1, height_px: height, saved_at: 1 });

const rules = loadApi(makePage({ ...baseEnv }));

const NUMBERS = [
  0, 1, -1, 50, 99, 99.9, 100, 100.4, 100.5, 101, 180, 312.5, 599.99, 799.9, 800, 800.1, 801, 1000, 1e9,
  1e21, -0, 1e-7, Number.MAX_SAFE_INTEGER, Number.MIN_SAFE_INTEGER, NaN, Infinity, -Infinity,
];
const ODD_VALUES = ["300", "", null, undefined, {}, [], [300], true, false];

const RAW_STORED = [
  null, "", "{not json", "null", "[]", '"300"', "300", "true", "{}",
  record(300), record(312.5), record(99), record(100), record(800), record(801), record(50), record(5000), record(0), record(-30),
  JSON.stringify({ schema_version: 1, height_px: "300" }),
  JSON.stringify({ schema_version: 1, height_px: null }),
  JSON.stringify({ schema_version: 1 }),
  JSON.stringify({ schema_version: 2, height_px: 300 }),
  JSON.stringify({ schema_version: "1", height_px: 300 }),
  JSON.stringify({ schema_version: 1.0, height_px: 300 }),
  JSON.stringify({ height_px: 300 }),
  JSON.stringify([{ schema_version: 1, height_px: 300 }]),
  '{"schema_version":1,"height_px":1e999}',
  '{"schema_version":1,"height_px":3e2}',
  '  {"schema_version":1,"height_px":300}  ',
];

function withStorage(initial, work) {
  const page = makePage({ ...baseEnv, stored: initial.raw ?? null, throws_get: Boolean(initial.throws_get), throws_set: Boolean(initial.throws_set) });
  const api = loadApi(page);
  page.trace.length = 0;
  return work(api, page);
}

// `_clamp` is private. A stored height shows it: the number comes back through the reader. Only a
// finite number can be stored, and `JSON.stringify` turns the others into `null`.
const clamp = NUMBERS.filter((value) => Number.isFinite(value)).map((value) => ({
  input: enc(value),
  output: enc(withStorage({ raw: record(value) }, (api) => api.readPersistedHeight())),
}));

const read = RAW_STORED.map((raw) => ({
  raw,
  read: enc(withStorage({ raw }, (api) => api.readPersistedHeight())),
  read_failing: enc(withStorage({ raw, throws_get: true }, (api) => api.readPersistedHeight())),
}));

const persist = [...NUMBERS, ...ODD_VALUES].map((value) => withStorage({}, (api, page) => {
  const returned = api.persistHeight(value);
  return {
    input: enc(value),
    returned,
    trace: page.trace.splice(0, page.trace.length),
    failing: withStorage({ throws_set: true }, (failing) => failing.persistHeight(value)),
  };
}));

// ---- scenarios -----------------------------------------------------------------------------

const scenarios = [
  // The tests of the old page: what the page does by itself is not a choice of the person.
  withEnv({}, [{ op: "resized" }, { op: "settle" }, { op: "relayout", px: 250 }, { op: "settle" }, { op: "relayout", px: 320 }, { op: "settle" }]),
  withEnv({ stored: record(600), inline: "", offset: 180 }, [
    { op: "offset", px: 600 }, { op: "resized" }, { op: "settle" }, { op: "relayout", px: 250 }, { op: "settle" },
  ]),
  withEnv({}, [{ op: "resized" }, { op: "settle" }, { op: "drag", px: 312 }, { op: "settle" }, { op: "relayout", px: 400 }, { op: "settle" }, { op: "relayout", px: 180 }, { op: "settle" }]),
  withEnv({}, [
    { op: "resized" }, { op: "settle" }, { op: "storage", value: record(500) }, { op: "apply" },
    { op: "offset", px: 500 }, { op: "resized" }, { op: "settle" },
  ]),
  // The debounce: many events, one save.
  withEnv({}, [{ op: "drag", px: 300 }, { op: "drag", px: 310 }, { op: "drag", px: 320 }, { op: "settle" }]),
  withEnv({}, [{ op: "drag", px: 300 }, { op: "drag", px: 310 }, { op: "settle" }, { op: "drag", px: 330 }, { op: "settle" }]),
  withEnv({}, [{ op: "drag", px: 300 }, { op: "init" }, { op: "settle" }]),
  // Only a height between the limits is saved. The inline height is accounted for all the same.
  withEnv({}, [{ op: "drag", px: 50 }, { op: "settle" }, { op: "drag", px: 900 }, { op: "settle" }, { op: "drag", px: 99 }, { op: "settle" }, { op: "drag", px: 801 }, { op: "settle" }]),
  withEnv({}, [{ op: "drag", px: 100 }, { op: "settle" }, { op: "drag", px: 800 }, { op: "settle" }]),
  withEnv({}, [{ op: "drag", px: 50 }, { op: "settle" }, { op: "drag", px: 50 }, { op: "settle" }, { op: "offset", px: 400 }, { op: "resized" }, { op: "settle" }]),
  // Inline heights that are not pixels, and a reset of the inline height.
  withEnv({}, [{ op: "inline", text: "40vh" }, { op: "offset", px: 350 }, { op: "resized" }, { op: "settle" }]),
  withEnv({ inline: "300px", offset: 300 }, [{ op: "resized" }, { op: "settle" }, { op: "inline", text: "" }, { op: "offset", px: 180 }, { op: "resized" }, { op: "settle" }]),
  withEnv({ inline: "300px", offset: 300 }, [{ op: "inline", text: "300px" }, { op: "resized" }, { op: "settle" }, { op: "inline", text: "300.0px" }, { op: "resized" }, { op: "settle" }]),
  withEnv({}, [{ op: "inline", text: "312.5px" }, { op: "offset", px: 312.5 }, { op: "resized" }, { op: "settle" }]),
  // Stored heights at the start.
  withEnv({ stored: record(312.5) }, [{ op: "resized" }, { op: "settle" }]),
  withEnv({ stored: record(50) }, []),
  withEnv({ stored: record(5000) }, []),
  withEnv({ stored: "{not json" }, [{ op: "drag", px: 250 }, { op: "settle" }]),
  withEnv({ stored: record(250), throws_get: true }, [{ op: "apply" }]),
  withEnv({ stored: record(250) }, [{ op: "apply" }, { op: "apply" }, { op: "init" }, { op: "init" }]),
  withEnv({ stored: record(250), no_box: true }, [{ op: "init" }]),
  // The store fails.
  withEnv({ throws_set: true }, [{ op: "drag", px: 300 }, { op: "settle" }, { op: "drag", px: 300 }, { op: "settle" }, { op: "fail", set: false }, { op: "drag", px: 340 }, { op: "settle" }]),
  withEnv({ throws_get: true, throws_set: true }, [{ op: "init" }, { op: "drag", px: 300 }, { op: "settle" }]),
  // No observer: the box is watched through `mouseup` and `touchend`.
  withEnv({ observer: false }, [{ op: "mouseup" }, { op: "settle" }, { op: "drag", px: 300 }, { op: "mouseup" }, { op: "touchend" }, { op: "settle" }]),
  withEnv({ observer: false, stored: record(420) }, [{ op: "init" }, { op: "mouseup" }, { op: "settle" }, { op: "inline", text: "500px" }, { op: "offset", px: 500 }, { op: "touchend" }, { op: "settle" }]),
  withEnv({ observer: false }, [{ op: "init" }, { op: "init" }, { op: "mouseup" }]),
  // The time stamp is the page's clock.
  withEnv({}, [{ op: "clock", now: 1796184123456 }, { op: "drag", px: 300 }, { op: "settle" }, { op: "clock", now: 1796184999999 }, { op: "drag", px: 320 }, { op: "settle" }]),
  withEnv({}, [{ op: "storage", value: record(210) }, { op: "apply" }, { op: "storage", value: null }, { op: "apply" }]),
];

// Random scenarios, to meet orders of events that nobody wrote down.
const r = rng(0x7a11);
function randomStep() {
  const roll = r.next();
  if (roll < 0.28) return { op: "drag", px: r.pick([40, 99, 100, 101, 180, 250, 312, 600, 800, 801, 950]) };
  if (roll < 0.42) return { op: "relayout", px: r.pick([120, 180, 250, 400, 700]) };
  if (roll < 0.62) return { op: "settle" };
  if (roll < 0.70) return { op: "resized" };
  if (roll < 0.76) return { op: "mouseup" };
  if (roll < 0.80) return { op: "touchend" };
  if (roll < 0.84) return { op: "apply" };
  if (roll < 0.87) return { op: "init" };
  if (roll < 0.90) return { op: "inline", text: r.pick(["", "300px", "40vh", "250.5px"]) };
  if (roll < 0.93) return { op: "storage", value: r.pick([null, record(r.int(60, 900)), "{bad"]) };
  if (roll < 0.96) return { op: "fail", set: r.chance(0.5), get: r.chance(0.3) };
  return { op: "offset", px: r.pick([90, 200, 500, 850]) };
}
for (let index = 0; index < 120; index += 1) {
  const env = {
    ...baseEnv,
    stored: r.pick([null, null, record(r.int(60, 900)), "{bad"]),
    inline: r.pick(["", "", "280px"]),
    offset: r.pick([180, 280, 600]),
    observer: r.chance(0.8),
    throws_get: r.chance(0.05),
    throws_set: r.chance(0.07),
  };
  const length = r.int(4, 14);
  const steps = [];
  for (let n = 0; n < length; n += 1) steps.push(randomStep());
  scenarios.push({ env, steps });
}

const recorded = scenarios.map((scenario) => ({
  env: scenario.env,
  steps: scenario.steps,
  snapshots: runScenario(scenario),
}));

writeVectors("ui_textarea_height", {
  source: "src/ai_intervention_agent/static/js/feedback_textarea_height.js",
  recorded_by: "tools/golden/js/ui_textarea_height.mjs",
  node: process.version,
  constants: {
    storage_key: rules.STORAGE_KEY,
    schema_version: rules.SCHEMA_VERSION,
    min_height_px: rules.MIN_HEIGHT_PX,
    max_height_px: rules.MAX_HEIGHT_PX,
    debounce_ms: rules.DEBOUNCE_MS,
    target_id: rules.TARGET_ID,
  },
  clamp,
  read,
  persist,
  scenarios: recorded,
});
