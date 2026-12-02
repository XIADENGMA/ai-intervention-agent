// Records the options dock of `static/js/feedback_options_dock.js`: the resizable tray under the
// message that holds the option boxes.
//
//     LC_ALL=en_US.UTF-8 node tools/golden/js/ui_options_dock.mjs
//
// Writes contract/vectors/ui_options_dock.json(.gz). The Rust replay is
// crates/aiia-ui-core/tests/vectors_ui_options_dock.rs.
//
// Sections:
//
// * `constants`: the numbers and names of the file, read from its public object.
// * `clamp`, `normalize`, `key`: the three pure rules, over numbers of every kind, and over
//   values that are no numbers (the page checks `typeof x === "number"`).
// * `stored`: `readPersistedHeight`, `readPersistedPinned`, `persistHeight` and `persistPinned`
//   against texts of every shape in storage.
// * `scenarios`: lists of steps against the real file. A fake page models the layout of the list
//   (as tall as its options up to a cap, a cap that follows the `--aiia-options-height`
//   variable, a tray that is stuck to the bottom of the window or sits in its natural place) and
//   every step records what the page did (the calls that reach it, in order) and its state.
//
// The fake page is the layout model of `tests/test_web_ui_options_dock_r819.py` and
// `tests/test_options_unpin_r901.py`, joined into one. A real layout engine is not recorded here.
// The browser rows of `tools/browser/s5_composer.mjs` run the same actions in Chromium and WebKit.
//
// What the recording leaves out: the `addEventListener` calls and the observer objects. They
// carry no state of the dock, and the Rust page owns them as guards, whose count the browser test
// reads.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { enc, PAGE_JS, rng, writeVectors } from "./_ui.mjs";

const FILE = path.join(PAGE_JS, "feedback_options_dock.js");
const source = fs.readFileSync(FILE, "utf8");

const NATURAL_TOP = 1500;
const HEIGHT_VAR = "--aiia-options-height";
const RESERVE_VAR = "--aiia-options-reserve";

const num = (value) => String(value);

const POINTER_TYPES = {
  down: "pointerdown",
  move: "pointermove",
  up: "pointerup",
  cancel: "pointercancel",
  lostcapture: "lostpointercapture",
};

// ---- the fake page -------------------------------------------------------------------------

function makePage(env) {
  const trace = [];
  const note = (line) => trace.push(line);
  const storage = new Map();
  if (env.stored !== null) storage.set("aiia.feedbackOptionsHeight.v1", env.stored);
  if (env.pin_stored !== null) storage.set("aiia.feedbackOptionsPinned.v1", env.pin_stored);
  const rootProps = new Map();
  const world = {
    now: 1796184000000,
    content: env.content,
    hidden: env.hidden,
    innerHeight: env.inner_height,
    scrollY: env.scroll_y,
    throwsOnGet: env.throws_get,
    throwsOnSet: env.throws_set,
  };
  const listeners = new Map();
  const addListener = (owner, type, fn) => {
    const key = `${owner}:${type}`;
    if (!listeners.has(key)) listeners.set(key, []);
    listeners.get(key).push(fn);
  };
  const removeListener = (owner, type, fn) => {
    const key = `${owner}:${type}`;
    listeners.set(key, (listeners.get(key) || []).filter((other) => other !== fn));
  };
  const listenerCount = (owner, type) => (listeners.get(`${owner}:${type}`) || []).length;
  const fire = (owner, type, event) => {
    const e = { type, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, ...event };
    for (const fn of [...(listeners.get(`${owner}:${type}`) || [])]) fn(e);
    return e;
  };

  const classes = (owner) => {
    const set = new Set();
    return {
      set,
      api: {
        add(name) { note(`${owner}.class add ${name}`); set.add(name); },
        remove(name) { note(`${owner}.class remove ${name}`); set.delete(name); },
        contains(name) { return set.has(name); },
        toggle(name, force) {
          const on = force === undefined ? !set.has(name) : Boolean(force);
          note(`${owner}.class toggle ${name}=${on}`);
          if (on) set.add(name); else set.delete(name);
          return on;
        },
      },
    };
  };
  const attributes = (owner) => {
    const map = new Map();
    return {
      map,
      set(name, value) { note(`${owner}.attr ${name}=${value}`); map.set(name, String(value)); },
      get(name) { return map.has(name) ? map.get(name) : null; },
    };
  };

  const dockClasses = classes("dock");
  const handleClasses = classes("handle");
  const handleAttrs = attributes("handle");
  const pinAttrs = attributes("pin");
  const isUnpinned = () => dockClasses.set.has("is-unpinned");

  // A pinned list is capped by the variable (40vh when it is not set) and by 70vh. An unpinned
  // list is as tall as its options.
  const cap = () => {
    const raw = rootProps.get(HEIGHT_VAR);
    const px = raw === undefined ? 0.4 * world.innerHeight : parseFloat(raw);
    return Math.min(px, 0.7 * world.innerHeight);
  };
  const renderedHeight = () => {
    if (world.hidden) return 0;
    return isUnpinned() ? world.content + 2 : Math.min(world.content + 2, cap());
  };
  let captured = null;

  const list = {
    id: "options-container",
    get offsetHeight() { return Math.round(renderedHeight()); },
    get clientHeight() { return world.hidden ? 0 : Math.round(renderedHeight()) - 2; },
    get scrollHeight() { return world.hidden ? 0 : world.content; },
    getBoundingClientRect() {
      const height = renderedHeight();
      const top = env.mode === "stuck" ? world.innerHeight - height : NATURAL_TOP - world.scrollY;
      return { top, height, bottom: top + height };
    },
  };
  const handle = {
    id: "options-resize-handle",
    addEventListener: (type, fn) => addListener("handle", type, fn),
    removeEventListener: (type, fn) => removeListener("handle", type, fn),
    setAttribute: (name, value) => handleAttrs.set(name, value),
    getAttribute: (name) => handleAttrs.get(name),
    classList: handleClasses.api,
    setPointerCapture(id) {
      note(`handle.capture ${id}`);
      if (env.capture_throws) throw new Error("capture refused");
      captured = id;
    },
    releasePointerCapture(id) {
      note(`handle.release ${id}`);
      if (captured !== id) throw new Error("not captured");
      captured = null;
    },
  };
  const dock = { id: "options-dock", classList: dockClasses.api };
  const pin = {
    id: "options-pin-btn",
    addEventListener: (type, fn) => addListener("pin", type, fn),
    removeEventListener: (type, fn) => removeListener("pin", type, fn),
    setAttribute: (name, value) => pinAttrs.set(name, value),
    getAttribute: (name) => pinAttrs.get(name),
  };
  const root = {
    style: {
      setProperty(name, value) { note(`root.set ${name}=${value}`); rootProps.set(name, value); },
      removeProperty(name) { note(`root.remove ${name}`); rootProps.delete(name); },
      getPropertyValue(name) { return rootProps.has(name) ? rootProps.get(name) : ""; },
    },
  };
  const present = { "options-container": list, "options-resize-handle": handle };
  if (env.has_dock) present["options-dock"] = dock;
  if (env.has_pin) present["options-pin-btn"] = pin;
  const document = {
    readyState: "complete",
    documentElement: root,
    getElementById: (id) => present[id] || null,
    addEventListener() {},
  };
  const observers = [];
  class FakeResizeObserver {
    constructor(callback) { this.callback = callback; this.disconnected = false; observers.push(this); }
    observe() {}
    disconnect() { this.disconnected = true; }
  }
  const win = {
    get innerHeight() { return world.innerHeight; },
    get scrollY() { return world.scrollY; },
    addEventListener: (type, fn) => addListener("window", type, fn),
    removeEventListener: (type, fn) => removeListener("window", type, fn),
    scrollBy(x, y) {
      note(`window.scrollBy ${x},${y}`);
      world.scrollY += y;
    },
  };
  if (env.no_scroll_by) delete win.scrollBy;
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
    removeItem(key) {
      if (world.throwsOnSet) throw new Error("denied");
      note(`storage.remove ${key}`);
      storage.delete(key);
    },
  };
  const sandbox = { window: win, document, localStorage, Date: { now: () => world.now }, console };
  if (env.observer) sandbox.ResizeObserver = FakeResizeObserver;
  return {
    sandbox, trace, world, rootProps, storage, handleAttrs, pinAttrs, handleClasses, dockClasses,
    list, fire, listenerCount, observers, win, present, handle, pin,
    captured: () => captured,
  };
}

function loadDock(page) {
  vm.createContext(page.sandbox);
  vm.runInContext(source, page.sandbox, { filename: FILE });
  return page.win.AIIA_FEEDBACK_OPTIONS_DOCK;
}

function snapshotState(page) {
  const { rootProps, storage, handleAttrs, pinAttrs, handleClasses, dockClasses, list, win } = page;
  const heightRaw = storage.get("aiia.feedbackOptionsHeight.v1");
  let stored = null;
  try {
    stored = heightRaw === undefined ? null : JSON.parse(heightRaw).height_px;
  } catch (_error) {
    stored = "unparseable";
  }
  const pinRaw = storage.get("aiia.feedbackOptionsPinned.v1");
  const rect = list.getBoundingClientRect();
  return {
    var: rootProps.has(HEIGHT_VAR) ? rootProps.get(HEIGHT_VAR) : null,
    reserve: rootProps.has(RESERVE_VAR) ? rootProps.get(RESERVE_VAR) : null,
    height: num(Math.round(rect.height)),
    top: num(rect.top),
    scroll_y: num(win.scrollY),
    min: handleAttrs.get("aria-valuemin"),
    now: handleAttrs.get("aria-valuenow"),
    max: handleAttrs.get("aria-valuemax"),
    pressed: pinAttrs.get("aria-pressed"),
    unpinned: dockClasses.set.has("is-unpinned"),
    dragging: handleClasses.set.has("is-dragging"),
    captured: page.captured(),
    stored,
    stored_raw: heightRaw === undefined ? null : heightRaw,
    pin_raw: pinRaw === undefined ? null : pinRaw,
  };
}

// ---- the steps -----------------------------------------------------------------------------

function runScenario(scenario) {
  const page = makePage(scenario.env);
  const api = loadDock(page);
  let binding = null;
  const out = [];
  const record = (op, extra = {}) => {
    const lines = page.trace.splice(0, page.trace.length);
    out.push({ op, trace: lines, state: snapshotState(page), ...extra });
  };
  // The file starts the dock when it loads: that is the first snapshot.
  record("load");
  const press = (key, shift) => page.fire("handle", "keydown", { key, shiftKey: shift });
  for (const step of scenario.steps) {
    switch (step.op) {
      case "init": {
        binding = api.init();
        record("init", { bound: binding !== null, pin_bound: binding !== null && binding.pinButton !== null });
        break;
      }
      case "destroy": {
        // The binding of the load is internal to the file, so a scenario makes its own first.
        if (!binding) throw new Error("a destroy step needs an init step before it");
        binding.destroy();
        binding = null;
        record("destroy");
        break;
      }
      case "key": {
        const e = press(step.key, step.shift);
        record("key", { prevented: e.defaultPrevented });
        break;
      }
      case "pointer": {
        const event = { pointerId: step.id, clientY: step.y };
        if (step.button !== undefined) event.button = step.button;
        const type = POINTER_TYPES[step.type];
        if (!type) throw new Error(`unknown pointer step ${step.type}`);
        const e = page.fire("handle", type, event);
        record("pointer", { prevented: e.defaultPrevented });
        break;
      }
      case "dblclick": {
        const e = page.fire("handle", "dblclick", {});
        record("dblclick", { prevented: e.defaultPrevented });
        break;
      }
      case "focus": {
        page.fire("handle", "focus", {});
        record("focus");
        break;
      }
      case "pin": {
        page.fire("pin", "click", {});
        record("pin");
        break;
      }
      case "window": {
        if (step.inner_height !== undefined) page.world.innerHeight = step.inner_height;
        page.fire("window", "resize", { type: "resize" });
        record("window");
        break;
      }
      case "layout": {
        // The content of the list changed: the observer reports it.
        if (step.content !== undefined) page.world.content = step.content;
        if (step.hidden !== undefined) page.world.hidden = step.hidden;
        for (const observer of page.observers) if (!observer.disconnected) observer.callback([]);
        record("layout");
        break;
      }
      case "scroll": {
        page.world.scrollY = step.y;
        record("scroll");
        break;
      }
      case "storage": {
        // Somebody else changed the stored values behind the page's back.
        if (step.height !== undefined) {
          if (step.height === null) page.storage.delete("aiia.feedbackOptionsHeight.v1");
          else page.storage.set("aiia.feedbackOptionsHeight.v1", step.height);
        }
        if (step.pinned !== undefined) {
          if (step.pinned === null) page.storage.delete("aiia.feedbackOptionsPinned.v1");
          else page.storage.set("aiia.feedbackOptionsPinned.v1", step.pinned);
        }
        record("storage");
        break;
      }
      case "clock": {
        page.world.now = step.now;
        record("clock");
        break;
      }
      default:
        throw new Error(`unknown step ${step.op}`);
    }
  }
  return out;
}

// ---- pure rules ----------------------------------------------------------------------------

const api = loadDock(makePage({
  stored: null, pin_stored: null, content: 1000, hidden: false, inner_height: 800, scroll_y: 0,
  throws_get: false, throws_set: false, mode: "stuck", has_dock: true, has_pin: true, observer: true,
}));

const NUMBERS = [
  0, 1, -1, -5, 50, 95, 95.4, 95.5, 96, 96.4, 96.5, 97, 100, 150.5, 200, 200.6, 320, 560, 1000, 3999.5,
  4000, 4000.4, 4001, 1e9, 1e21, Number.MAX_SAFE_INTEGER, Number.MIN_SAFE_INTEGER, 0.5, -0.5, -0, 1e-7,
  NaN, Infinity, -Infinity,
];
const ODD_VALUES = ["200", "", "abc", null, undefined, {}, [], [200], true, false];
const LIMITS = [undefined, null, NaN, 0, -3, 50, 96, 96.6, 150, 152, 350, 560, 4000, Infinity, "300"];

function rangeCases() {
  const out = [];
  for (const value of [...NUMBERS, ...ODD_VALUES]) {
    for (const min of [undefined, 96, 0, 120.4, NaN, "50"]) {
      for (const max of LIMITS) out.push([value, min, max]);
    }
  }
  return out;
}

const clamp = rangeCases().map(([value, min, max]) => ({
  input: { value: enc(value), min: enc(min), max: enc(max) },
  output: enc(api.clampHeight(value, min, max)),
}));

const normalize = [...NUMBERS, ...ODD_VALUES].map((value) => ({
  input: enc(value),
  output: enc(api.normalizeStoredHeight(value)),
}));

const KEYS = ["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", "Enter", "a", "Tab", " ", "ArrowLeft", "Escape", "arrowup", ""];
const CURRENTS = [NaN, Infinity, 96, 200, 320, 560, 50, 0, -10, 4000, 95.5, "x", null, undefined];
const MINS = [96, undefined, NaN, 0, 120];
const MAXS = [400, undefined, 50, 560, 96, 152];
const key = [];
for (const name of KEYS) {
  for (const shift of [false, true]) {
    for (const current of CURRENTS) {
      for (const min of MINS) {
        for (const max of MAXS) {
          key.push({
            input: { key: name, shift, current: enc(current), min: enc(min), max: enc(max) },
            output: enc(api.resolveKey(name, shift, current, min, max)),
          });
        }
      }
    }
  }
}

// ---- storage -------------------------------------------------------------------------------

const HEIGHT_KEY = "aiia.feedbackOptionsHeight.v1";
const PIN_KEY = "aiia.feedbackOptionsPinned.v1";
const RAW_HEIGHTS = [
  null, "", "{not json", "null", "[]", '"200"', "200", "true", "{}",
  JSON.stringify({ schema_version: 1, height_px: 200, saved_at: 1 }),
  JSON.stringify({ schema_version: 1, height_px: 200.4 }),
  JSON.stringify({ schema_version: 1, height_px: 200.5 }),
  JSON.stringify({ schema_version: 1, height_px: 95 }),
  JSON.stringify({ schema_version: 1, height_px: 96 }),
  JSON.stringify({ schema_version: 1, height_px: 4000 }),
  JSON.stringify({ schema_version: 1, height_px: 99999 }),
  JSON.stringify({ schema_version: 1, height_px: "200" }),
  JSON.stringify({ schema_version: 1, height_px: null }),
  JSON.stringify({ schema_version: 1 }),
  JSON.stringify({ schema_version: 2, height_px: 200 }),
  JSON.stringify({ schema_version: "1", height_px: 200 }),
  JSON.stringify({ schema_version: 1.0, height_px: 200 }),
  JSON.stringify({ height_px: 200 }),
  JSON.stringify([{ schema_version: 1, height_px: 200 }]),
  '{"schema_version":1,"height_px":1e999}',
  '{"schema_version":1,"height_px":-5}',
  '{"schema_version":1,"height_px":1e2}',
  '  {"schema_version":1,"height_px":300}  ',
];
const RAW_PINS = [
  null, "", "{not json", "null", "[]", '"false"', "false", "0", "true", "{}",
  '{"pinned":false}',
  '{"schema_version":2,"pinned":false}',
  '{"schema_version":"1","pinned":false}',
  '{"schema_version":1,"pinned":"false"}',
  '{"schema_version":1,"pinned":0}',
  '{"schema_version":1,"pinned":null}',
  '{"schema_version":1}',
  '{"schema_version":1,"pinned":true}',
  '{"schema_version":1,"pinned":false}',
  '{"schema_version":1.0,"pinned":false,"saved_at":5}',
  '[{"schema_version":1,"pinned":false}]',
];

function withStorage(initial, work) {
  const page = makePage({
    stored: initial.height ?? null, pin_stored: initial.pin ?? null, content: 1000, hidden: false,
    inner_height: 800, scroll_y: 0, throws_get: Boolean(initial.throws_get), throws_set: Boolean(initial.throws_set),
    mode: "stuck", has_dock: true, has_pin: true, observer: true,
  });
  const dock = loadDock(page);
  page.trace.length = 0;
  return work(dock, page);
}

const stored = {
  heights: RAW_HEIGHTS.map((raw) => ({
    raw,
    read: enc(withStorage({ height: raw }, (dock) => dock.readPersistedHeight())),
    read_failing: enc(withStorage({ height: raw, throws_get: true }, (dock) => dock.readPersistedHeight())),
  })),
  pins: RAW_PINS.map((raw) => ({
    raw,
    read: enc(withStorage({ pin: raw }, (dock) => dock.readPersistedPinned())),
    read_failing: enc(withStorage({ pin: raw, throws_get: true }, (dock) => dock.readPersistedPinned())),
  })),
  persist_height: [...NUMBERS, ...ODD_VALUES].map((value) => withStorage({}, (dock, page) => {
    const result = dock.persistHeight(value);
    return {
      input: enc(value),
      returned: result,
      trace: page.trace.splice(0, page.trace.length),
      failing: withStorage({ throws_set: true }, (failing) => failing.persistHeight(value)),
    };
  })),
  persist_pinned: [true, false, undefined, null, 0, "", "false", NaN, {}].map((value) => withStorage({}, (dock, page) => {
    const result = dock.persistPinned(value);
    return {
      input: enc(value),
      returned: result,
      trace: page.trace.splice(0, page.trace.length),
      failing: withStorage({ throws_set: true }, (failing) => failing.persistPinned(value)),
    };
  })),
  persist_height_null: withStorage({ height: JSON.stringify({ schema_version: 1, height_px: 200 }) }, (dock, page) => ({
    returned: dock.persistHeight(null),
    trace: page.trace.splice(0, page.trace.length),
    failing: withStorage({ throws_set: true }, (failing) => failing.persistHeight(null)),
  })),
};

// ---- scenarios -----------------------------------------------------------------------------

const baseEnv = {
  stored: null, pin_stored: null, content: 1000, hidden: false, inner_height: 800, scroll_y: 500,
  throws_get: false, throws_set: false, mode: "stuck", has_dock: true, has_pin: true, observer: true,
  no_scroll_by: false, capture_throws: false,
};
const withEnv = (patch, steps) => ({ env: { ...baseEnv, ...patch }, steps });
const key1 = (name, shift = false) => ({ op: "key", key: name, shift });
const ptr = (type, id, y, button) => (button === undefined ? { op: "pointer", type, id, y } : { op: "pointer", type, id, y, button });
const heightJson = (px) => JSON.stringify({ schema_version: 1, height_px: px, saved_at: 1 });
const pinJson = JSON.stringify({ schema_version: 1, pinned: false, saved_at: 1 });

const scenarios = [
  // The keys of the grip, from the tests of the old page.
  withEnv({}, [key1("ArrowUp"), key1("ArrowDown", true), key1("Home"), key1("End"), key1("Enter"), key1("a")]),
  withEnv({}, [key1("PageUp"), key1("PageDown"), key1("ArrowDown"), key1("ArrowDown"), key1("Tab"), key1(" ")]),
  withEnv({ content: 60 }, [key1("ArrowUp"), key1("End")]),
  withEnv({ content: 50, stored: heightJson(300) }, ["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End"].map((name) => key1(name))),
  withEnv({}, [key1("End"), key1("ArrowUp"), key1("Home"), key1("ArrowDown")]),
  withEnv({}, [key1("ArrowUp", true), { op: "dblclick" }]),
  withEnv({ throws_get: true, throws_set: true }, [key1("ArrowUp"), { op: "dblclick" }]),
  // The stored height at the start.
  withEnv({ stored: heightJson(200) }, [{ op: "focus" }]),
  withEnv({ stored: heightJson(99999) }, []),
  withEnv({ stored: "{not json" }, []),
  withEnv({ stored: heightJson(50) }, []),
  // Drags.
  withEnv({}, [ptr("down", 1, 700, 0), ptr("move", 1, 600), ptr("up", 1, 600)]),
  withEnv({ mode: "natural", scroll_y: 900 }, [
    ptr("down", 1, 700, 0), ptr("move", 1, 600), ptr("move", 1, 660), ptr("up", 1, 660),
  ]),
  withEnv({ mode: "natural", inner_height: 812, scroll_y: 900 }, [ptr("down", 1, 700, 0), ptr("move", 1, 600)]),
  withEnv({ mode: "natural", no_scroll_by: true }, [ptr("down", 1, 700, 0), ptr("move", 1, 600), ptr("up", 1, 600)]),
  withEnv({}, [ptr("down", 1, 700, 0), ptr("move", 1, -3000), ptr("move", 1, 9000), ptr("up", 1, 9000)]),
  withEnv({ content: 150 }, [ptr("down", 1, 700, 0), ptr("move", 1, 100), ptr("up", 1, 100)]),
  withEnv({ content: 60 }, [ptr("down", 1, 400, 0), ptr("move", 1, 100), ptr("up", 1, 100), ptr("down", 2, 400, 0), ptr("up", 2, 400)]),
  withEnv({ stored: heightJson(200) }, [ptr("down", 1, 400, 0), ptr("up", 1, 400)]),
  withEnv({}, [
    ptr("down", 1, 400, 2), ptr("down", 1, 400, 0), ptr("move", 99, 300), ptr("up", 99, 300), ptr("cancel", 1, 400),
    ptr("down", 2, 400, 0), ptr("lostcapture", 2, 400),
  ]),
  withEnv({}, [ptr("down", 1, 400), ptr("move", 1, 300), ptr("cancel", 1, 300)]),
  withEnv({ capture_throws: true }, [ptr("down", 1, 400, 0), ptr("move", 1, 300), ptr("up", 1, 300)]),
  withEnv({}, [ptr("down", 1, 400, 0), ptr("down", 2, 500, 0), ptr("move", 1, 300), ptr("move", 2, 300), ptr("up", 1, 300), ptr("up", 2, 300)]),
  withEnv({}, [{ op: "init" }, ptr("down", 1, 400, 0), { op: "destroy" }, ptr("move", 1, 300), ptr("up", 1, 300)]),
  withEnv({ stored: heightJson(250) }, [ptr("down", 1, 400, 0), ptr("move", 1, 380), ptr("move", 1, 400), ptr("up", 1, 400)]),
  // The range follows the window and the list.
  withEnv({}, [{ op: "focus" }, { op: "window", inner_height: 500 }, { op: "focus" }]),
  withEnv({}, [
    { op: "window", inner_height: 500 }, { op: "layout", content: 150 }, { op: "layout", hidden: true },
    { op: "layout", hidden: false, content: 1000 },
  ]),
  withEnv({ observer: false }, [{ op: "focus" }, key1("ArrowUp"), { op: "layout", content: 150 }]),
  withEnv({ hidden: true }, [{ op: "focus" }, { op: "pin" }, { op: "pin" }]),
  withEnv({ inner_height: 0 }, [{ op: "focus" }, key1("End")]),
  // Pinning.
  withEnv({}, [{ op: "pin" }, { op: "pin" }, { op: "pin" }]),
  withEnv({ pin_stored: pinJson }, [{ op: "window", inner_height: 700 }, { op: "layout", content: 300 }]),
  withEnv({ stored: heightJson(220) }, [{ op: "pin" }, { op: "window", inner_height: 700 }, { op: "pin" }]),
  withEnv({}, [{ op: "pin" }, { op: "layout", content: 150 }, { op: "layout", content: 2000 }, { op: "pin" }]),
  withEnv({ throws_get: true, throws_set: true }, [{ op: "pin" }, { op: "pin" }]),
  withEnv({ pin_stored: pinJson, stored: heightJson(300) }, [key1("ArrowUp"), { op: "pin" }, key1("ArrowUp"), ptr("down", 1, 700, 0), ptr("move", 1, 600), ptr("up", 1, 600)]),
  withEnv({ has_dock: false }, [{ op: "init" }, { op: "pin" }]),
  withEnv({ has_pin: false, pin_stored: pinJson }, [{ op: "init" }, { op: "pin" }]),
  withEnv({ has_dock: false, has_pin: false, pin_stored: pinJson }, [{ op: "init" }]),
  // The binding is made again, and taken down.
  withEnv({}, [key1("ArrowUp"), { op: "init" }, { op: "init" }, key1("ArrowUp")]),
  withEnv({}, [{ op: "pin" }, { op: "init" }, { op: "pin" }]),
  withEnv({}, [{ op: "init" }, { op: "destroy" }, key1("ArrowUp"), { op: "pin" }, { op: "dblclick" }]),
  withEnv({ pin_stored: pinJson }, [{ op: "init" }, { op: "pin" }, { op: "destroy" }, { op: "pin" }, { op: "init" }, { op: "pin" }]),
  withEnv({}, [{ op: "storage", height: heightJson(210), pinned: pinJson }, { op: "init" }, { op: "focus" }]),
  // The time stamp is the page's clock.
  withEnv({}, [{ op: "clock", now: 1796184123456 }, key1("ArrowUp"), { op: "clock", now: 1796184999999 }, { op: "pin" }]),
];

// Random scenarios, to meet orders of events that nobody wrote down.
const r = rng(0x0d0c);
const STEP_KEYS = ["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", "Enter", "a", "Tab"];
function randomStep(env) {
  const roll = r.next();
  if (roll < 0.2) return key1(r.pick(STEP_KEYS), r.chance(0.4));
  if (roll < 0.34) return ptr("down", r.int(1, 3), r.int(-50, 900), r.pick([0, 0, 0, 1, 2, undefined]));
  if (roll < 0.52) return ptr("move", r.int(1, 3), r.int(-3000, 3000));
  if (roll < 0.62) return ptr(r.pick(["up", "cancel", "lostcapture"]), r.int(1, 3), r.int(0, 900));
  if (roll < 0.67) return { op: "dblclick" };
  if (roll < 0.72) return { op: "focus" };
  if (roll < 0.8) return { op: "pin" };
  if (roll < 0.86) return { op: "window", inner_height: r.pick([320, 500, 700, 800, 812, 1200]) };
  if (roll < 0.93) return { op: "layout", content: r.pick([0, 40, 60, 150, 300, 1000, 5000]), hidden: r.chance(0.15) };
  if (roll < 0.96) return { op: "scroll", y: r.int(0, 3000) };
  if (roll < 0.98) return { op: "init" };
  return env.mode === "natural" ? { op: "scroll", y: r.int(0, 2000) } : { op: "focus" };
}
for (let index = 0; index < 160; index += 1) {
  const env = {
    ...baseEnv,
    stored: r.pick([null, null, heightJson(r.int(40, 900)), "{bad", heightJson(5000)]),
    pin_stored: r.pick([null, null, null, pinJson]),
    content: r.pick([0, 50, 150, 400, 1000, 2500]),
    hidden: r.chance(0.08),
    inner_height: r.pick([320, 500, 700, 800, 812, 1080]),
    scroll_y: r.int(0, 2500),
    mode: r.pick(["stuck", "natural"]),
    observer: r.chance(0.9),
    no_scroll_by: r.chance(0.1),
    throws_get: r.chance(0.07),
    throws_set: r.chance(0.07),
    capture_throws: r.chance(0.1),
    has_dock: r.chance(0.93),
    has_pin: r.chance(0.93),
  };
  const length = r.int(4, 16);
  const steps = [];
  for (let n = 0; n < length; n += 1) steps.push(randomStep(env));
  scenarios.push({ env, steps });
}

const recorded = scenarios.map((scenario) => ({
  env: scenario.env,
  steps: scenario.steps,
  snapshots: runScenario(scenario),
}));

writeVectors("ui_options_dock", {
  source: "src/ai_intervention_agent/static/js/feedback_options_dock.js",
  recorded_by: "tools/golden/js/ui_options_dock.mjs",
  node: process.version,
  constants: {
    storage_key: api.STORAGE_KEY,
    pin_storage_key: api.PIN_STORAGE_KEY,
    schema_version: api.SCHEMA_VERSION,
    min_height_px: api.MIN_HEIGHT_PX,
    max_stored_height_px: api.MAX_STORED_HEIGHT_PX,
    height_var: api.HEIGHT_VAR,
    reserve_var: api.RESERVE_VAR,
  },
  clamp,
  normalize,
  key,
  stored,
  scenarios: recorded,
});
