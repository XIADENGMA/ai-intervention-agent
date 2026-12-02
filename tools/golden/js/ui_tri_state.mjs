// Records the tri-state panel of the old page: `tri-state-panel.js` (`TriStatePanelController`) and
// `tri-state-panel-bootstrap.js` (the mount, with the debug overrides of the address).
//
// Two kinds of scenario. A `controller` scenario builds the controller over a fake panel root with
// a list of options, then runs steps: setters, getters, a move or a reset of the content machine,
// a click on an action, and `dispose`. A `mount` scenario runs the real bootstrap over a fake
// document, with an address and a root that may carry data attributes already.
//
// The fake root traces every write that reaches it, in order: `dataset.state=ready`,
// `attr role=status`, `listen click`, and so on. After every step the recorder writes the result,
// the trace since the step before, and what the root shows. The Rust replay is
// `crates/aiia-ui/tests/vectors_ui_tri_state.rs`.
//
// Left out on purpose, because the Rust page cannot be in these states:
//   - a root that is not an element, and a mount without a root (the page binds the root at boot
//     and shows the error screen without it);
//   - a missing `AIIAState` or `AIIA_TRI_STATE_PANEL` (both are in the build);
//   - `translateDOM` of the panel (the page translates all of itself once the language loads);
//   - an `onAction` that throws (a Rust handler cannot throw);
//   - the window globals `AIIA_CONTENT_SM` and `AIIA_TRI_STATE_PANEL_CONTROLLER`.
// The parameters of the address are decoded by Node's `URLSearchParams`, the same algorithm as the
// browser's, and written into the recording, so the Rust side starts from the decoded values.
//
// Output: contract/vectors/ui_tri_state.json.
//
//     node tools/golden/js/ui_tri_state.mjs

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, loadPageScripts, rng, writeVectors } from "./_util.mjs";

const ROOT_SELECTOR = "#aiia-tri-state-panel";

function makeRoot(note, initial) {
  const attributes = new Map();
  const clicks = [];
  const target = { ...initial };
  const dataset = new Proxy(target, {
    set(object, key, value) {
      note(`dataset.${String(key)}=${value}`);
      object[key] = value;
      return true;
    },
  });
  const root = {
    nodeType: 1,
    dataset,
    attributes,
    addEventListener(type, handler) {
      note(`listen ${type}`);
      if (type === "click") clicks.push(handler);
    },
    removeEventListener(type, handler) {
      note(`unlisten ${type}`);
      const index = clicks.indexOf(handler);
      if (type === "click" && index >= 0) clicks.splice(index, 1);
    },
    setAttribute(name, value) {
      note(`attr ${name}=${value}`);
      attributes.set(name, String(value));
    },
    getAttribute: (name) => (attributes.has(name) ? attributes.get(name) : null),
    contains: () => true,
    click(action) {
      const sourceElement = { getAttribute: () => action };
      const event = {
        target: { closest: () => (action === null ? null : sourceElement) },
      };
      for (const handler of [...clicks]) handler(event);
    },
    view() {
      return {
        state: target.state ?? null,
        error_mode: target.errorMode ?? null,
        empty_mode: target.emptyMode ?? null,
        role: attributes.get("role") ?? null,
        aria_live: attributes.get("aria-live") ?? null,
        aria_busy: attributes.get("aria-busy") ?? null,
      };
    },
  };
  return root;
}

function recordingConsole(note) {
  const line = (level) => (...args) => note(`console.${level} ${args.map(String).join(" ")}`);
  return { debug: line("debug"), info: line("info"), warn: line("warn"), error: line("error"), log: line("log") };
}

// `tri-state-panel.js` is an ES module, and a vm runs classic scripts. Take the `export` off the
// declarations and read the names back from the global object.
function loadPanelModule(context) {
  const file = path.join(PAGE_JS, "tri-state-panel.js");
  const source = fs.readFileSync(file, "utf8").replace(/^export (class|const|function) /gm, "$1 ");
  vm.runInContext(
    `${source}\n;globalThis.__TRI_STATE_PANEL = { TriStatePanelController, VERSION, VALID_STATES_FROZEN, ERROR_MODES_FROZEN, EMPTY_MODES_FROZEN };`,
    context,
    { filename: file },
  );
  return context.__TRI_STATE_PANEL;
}

function message(error) {
  return `${error.name}: ${error.message}`;
}

function runController(spec) {
  let trace = [];
  const note = (line) => trace.push(line);
  const take = () => {
    const lines = trace;
    trace = [];
    return lines;
  };
  const root = makeRoot(note, spec.root);
  const context = loadPageScripts(["state.js"], { console: recordingConsole(note) });
  const pkg = loadPanelModule(context);
  const api = vm.runInContext("AIIAState", context);
  const machine = spec.machine === null ? null : api.createMachine("content", spec.machine);

  const options = { rootEl: root, ...spec.options };
  if (machine) options.stateMachine = machine;
  if (spec.on_action) options.onAction = (action) => note(`action ${action}`);
  const controller = new pkg.TriStatePanelController(options);
  const snapshots = [{ result: "created", trace: take(), root: root.view() }];

  for (const step of spec.steps) {
    let result = "ok";
    try {
      switch (step.op) {
        case "set_state":
          result = controller.setState(step.value);
          break;
        case "set_error_mode":
          result = controller.setErrorMode(step.value);
          break;
        case "set_empty_mode":
          result = controller.setEmptyMode(step.value);
          break;
        case "get_state":
          result = controller.getState();
          break;
        case "get_error_mode":
          result = controller.getErrorMode();
          break;
        case "get_empty_mode":
          result = controller.getEmptyMode();
          break;
        case "transition":
          machine.transition(step.target);
          break;
        case "reset":
          machine.reset(step.to);
          break;
        case "click":
          root.click(step.action);
          break;
        case "dispose":
          controller.dispose();
          break;
        default:
          throw new Error(`unknown step ${step.op}`);
      }
    } catch (error) {
      result = message(error);
    }
    snapshots.push({ result, trace: take(), root: root.view() });
  }
  return {
    exports: {
      version: pkg.VERSION,
      states: [...pkg.VALID_STATES_FROZEN],
      error_modes: [...pkg.ERROR_MODES_FROZEN],
      empty_modes: [...pkg.EMPTY_MODES_FROZEN],
    },
    snapshots,
  };
}

function runMount(spec) {
  let trace = [];
  const note = (line) => trace.push(line);
  const root = makeRoot(note, spec.root_before);
  const document = {
    readyState: "complete",
    querySelector: (selector) => (selector === ROOT_SELECTOR ? root : null),
    addEventListener() {},
    removeEventListener() {},
    dispatchEvent() {},
  };
  const context = loadPageScripts(["state.js"], {
    console: recordingConsole(note),
    document,
    location: { search: spec.search },
    URLSearchParams,
  });
  context.AIIA_TRI_STATE_PANEL = loadPanelModule(context);
  trace = [];
  const file = path.join(PAGE_JS, "tri-state-panel-bootstrap.js");
  vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
  const machine = context.AIIA_CONTENT_SM;
  return { trace, root: root.view(), machine_status: machine ? machine.status : null };
}

const r = rng(20261205);
const STATES = ["skeleton", "loading", "empty", "error", "ready"];
const ERROR_MODES = ["network", "server_500", "timeout", "unknown"];
const EMPTY_MODES = ["default", "filtered"];
const JUNK = ["", " ", "READY", "Ready", "error ", "__proto__", "constructor", "toString", "length", "includes", "0", "中文", "😀", "network ", "Filtered"];
const NOT_TEXT = [5, 0, null, true, false, [], {}];

const pick = (valid) => (r.chance(0.6) ? r.pick(valid) : r.chance(0.7) ? r.pick(JUNK) : r.pick([...STATES, ...ERROR_MODES, ...EMPTY_MODES]));

function randomOptions() {
  const options = {};
  if (r.chance(0.5)) options.initialState = r.chance(0.12) ? r.pick(NOT_TEXT) : pick(STATES);
  if (r.chance(0.4)) options.initialErrorMode = r.chance(0.1) ? r.pick(NOT_TEXT) : pick(ERROR_MODES);
  if (r.chance(0.4)) options.initialEmptyMode = r.chance(0.1) ? r.pick(NOT_TEXT) : pick(EMPTY_MODES);
  return options;
}

function randomRoot() {
  const root = {};
  if (r.chance(0.3)) root.state = pick(STATES);
  if (r.chance(0.2)) root.errorMode = pick(ERROR_MODES);
  if (r.chance(0.2)) root.emptyMode = pick(EMPTY_MODES);
  return root;
}

// After `dispose` the recording keeps to what the Rust page can still do: a controller that is
// dropped has no setters and getters, while the machine and the clicks go on.
function randomSteps(hasMachine) {
  const steps = [];
  const count = r.int(4, 22);
  let disposed = false;
  for (let i = 0; i < count; i += 1) {
    const roll = r.next();
    if (disposed) {
      if (roll < 0.4 && hasMachine) steps.push({ op: "transition", target: pick(STATES) });
      else if (roll < 0.6 && hasMachine) steps.push({ op: "reset", to: pick(STATES) });
      else steps.push({ op: "click", action: r.pick(["retry", "open_log", "", null]) });
      continue;
    }
    if (roll < 0.2) steps.push({ op: "set_state", value: pick(STATES) });
    else if (roll < 0.3) steps.push({ op: "set_error_mode", value: pick(ERROR_MODES) });
    else if (roll < 0.4) steps.push({ op: "set_empty_mode", value: pick(EMPTY_MODES) });
    else if (roll < 0.5) steps.push({ op: r.pick(["get_state", "get_error_mode", "get_empty_mode"]) });
    else if (roll < 0.68 && hasMachine) steps.push({ op: "transition", target: pick(STATES) });
    else if (roll < 0.76 && hasMachine) steps.push({ op: "reset", to: pick(STATES) });
    else if (roll < 0.9) steps.push({ op: "click", action: r.pick(["retry", "open_log", "copy_diagnostics", "", null, "unknown"]) });
    else {
      steps.push({ op: "dispose" });
      disposed = true;
    }
  }
  return steps;
}

const controllers = [];

// Written out: the checks that a table of valid words and a default hide.
for (const value of [...STATES, ...JUNK]) {
  controllers.push({ machine: null, root: {}, options: {}, on_action: true, steps: [{ op: "set_state", value }, { op: "get_state" }] });
}
for (const value of [...ERROR_MODES, ...JUNK]) {
  controllers.push({ machine: null, root: {}, options: {}, on_action: false, steps: [{ op: "set_error_mode", value }, { op: "get_error_mode" }] });
}
for (const value of [...EMPTY_MODES, ...JUNK]) {
  controllers.push({ machine: null, root: {}, options: {}, on_action: false, steps: [{ op: "set_empty_mode", value }, { op: "get_empty_mode" }] });
}
// The constructor: an empty first state, a root that has a state already, and a machine.
for (const initialState of [undefined, "", "error", "bogus", 5, null]) {
  for (const root of [{}, { state: "empty" }, { state: "" }]) {
    for (const machine of [null, "ready", "error"]) {
      const options = initialState === undefined ? {} : { initialState };
      const moves = machine === null ? [] : [{ op: "transition", target: "loading" }];
      const after = machine === null ? [] : [{ op: "transition", target: "ready" }];
      controllers.push({ machine, root, options, on_action: true, steps: [{ op: "get_state" }, ...moves, { op: "get_state" }, { op: "dispose" }, ...after, { op: "click", action: "retry" }] });
    }
  }
}
controllers.push({
  machine: "ready",
  root: {},
  options: { initialErrorMode: "network", initialEmptyMode: "filtered", initialState: "empty" },
  on_action: true,
  steps: [
    { op: "transition", target: "error" },
    { op: "reset", to: "loading" },
    { op: "get_state" },
    { op: "transition", target: "ready" },
    { op: "click", action: "open_log" },
    { op: "click", action: "" },
    { op: "click", action: null },
    { op: "dispose" },
    { op: "click", action: "copy_diagnostics" },
    { op: "transition", target: "loading" },
  ],
});
// Random.
for (let i = 0; i < 220; i += 1) {
  const machine = r.chance(0.5) ? r.pick(STATES) : null;
  controllers.push({ machine, root: randomRoot(), options: randomOptions(), on_action: r.chance(0.7), steps: randomSteps(machine !== null) });
}

const searches = [""];
for (const state of [undefined, ...STATES, "bogus", "", "READY", "error%20", "%65rror", "err+or"]) {
  for (const error of [undefined, ...ERROR_MODES, "bogus", ""]) {
    for (const empty of [undefined, ...EMPTY_MODES, "bogus"]) {
      if (!(state === undefined && error === undefined && empty === undefined) && r.chance(0.35)) {
        const parts = [];
        if (state !== undefined) parts.push(`aiia_tri_state=${state}`);
        if (error !== undefined) parts.push(`aiia_tri_state_error=${error}`);
        if (empty !== undefined) parts.push(`aiia_tri_state_empty=${empty}`);
        searches.push(`?${parts.join("&")}`);
      }
    }
  }
}
searches.push(
  "?aiia_tri_state=error&aiia_tri_state=empty",
  "?lang=zh-CN&aiia_tri_state=loading&aiia_tri_state_error=timeout",
  "?aiia_tri_state_error=network",
  "?aiia_tri_state_empty=filtered",
  "aiia_tri_state=skeleton",
  "?aiia_tri_state=%E4%B8%AD",
  "?aiia_tri_state==error",
  "?&&aiia_tri_state=ready&",
  "?AIIA_TRI_STATE=error",
);

const mounts = [];
for (const search of searches) {
  for (const root of [{}, { state: "error", errorMode: "network" }]) {
    mounts.push({ search, root_before: root });
  }
}

const params = (search) => {
  const query = new URLSearchParams(search);
  return {
    state: query.get("aiia_tri_state"),
    error: query.get("aiia_tri_state_error"),
    empty: query.get("aiia_tri_state_empty"),
  };
};

let exportsSeen = null;
const recordedControllers = controllers.map((spec) => {
  const out = runController(spec);
  exportsSeen = exportsSeen ?? out.exports;
  return { ...spec, snapshots: out.snapshots };
});
const recordedMounts = mounts.map((spec) => ({ ...spec, params: params(spec.search), ...runMount(spec) }));

writeVectors("ui_tri_state", {
  source: [
    "src/ai_intervention_agent/static/js/tri-state-panel.js",
    "src/ai_intervention_agent/static/js/tri-state-panel-bootstrap.js",
  ],
  exports: exportsSeen,
  controllers: recordedControllers,
  mounts: recordedMounts,
});
