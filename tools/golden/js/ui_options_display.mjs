// Records the boxes of the predefined options in `static/js/multi_task.js`: `updateOptionsDisplay`,
// `rememberTaskOptionSet`, `showRememberedOptionsOfActiveTask` and `updateFeedbackPlaceholder`.
//
//     node tools/golden/js/ui_options_display.mjs
//
// Writes contract/vectors/ui_options_display.json(.gz). The Rust replay is
// crates/aiia-ui-core/tests/vectors_ui_options_display.rs.
//
// The real `multi_task.js` runs in a `vm` context with a small fake page: the options container
// and its separator, the answer box, and a translator. The container keeps its children, its
// classes and its `dataset` the way a browser does, and every write to the page is a line of the
// trace, in order. A scenario is a list of steps that call the real functions or change what they
// read: the open tasks, the active task, the saved ticks of a task, the checkboxes on screen.
//
// Sections:
//
// * `scenarios`: named and seeded lists of steps. Each step is recorded with the writes that it
//   made and with the state read back (container, separator, placeholder, remembered sets).
// * `remember`: `rememberTaskOptionSet` over every kind of id and task list.

import path from "node:path";
import { loadPageScripts, PAGE_JS, rng, writeVectors } from "./_ui.mjs";

const FILE = path.join(PAGE_JS, "multi_task.js");

// ---- the fake page -------------------------------------------------------------------------

function makeWorld(env) {
  const trace = [];
  const note = (line) => trace.push(line);

  class El {
    constructor(tag, id = "") {
      this.tagName = tag.toUpperCase();
      this.id = id;
      this._classes = [];
      this.children = [];
      this.attrs = new Map();
      this.value = "";
      this.checked = false;
      this.type = "";
      this.htmlFor = "";
      this.textContent = "";
      const owner = this;
      this.dataset = new Proxy(
        {},
        {
          set(target, key, value) {
            if (owner.traced) note(`${owner.id}.dataset ${String(key)}=${JSON.stringify(value)}`);
            target[key] = value;
            return true;
          },
        },
      );
      this.traced = false;
    }
    get className() { return this._classes.join(" "); }
    set className(text) { this._classes = String(text).split(/\s+/).filter(Boolean); }
    get childNodes() { return this.children; }
    get classList() {
      const el = this;
      return {
        add(name) {
          if (el.traced) note(`${el.id}.class add ${name}`);
          if (!el._classes.includes(name)) el._classes.push(name);
        },
        remove(name) {
          if (el.traced) note(`${el.id}.class remove ${name}`);
          el._classes = el._classes.filter((other) => other !== name);
        },
        contains(name) { return el._classes.includes(name); },
      };
    }
    appendChild(child) {
      if (this.traced) note(`${this.id}.append ${child.id || child.tagName.toLowerCase()}`);
      this.children.push(child);
      return child;
    }
    set innerHTML(text) {
      if (text !== "") throw new Error("the page only clears the container");
      if (this.traced) note(`${this.id}.clear`);
      this.children = [];
    }
    get innerHTML() { return ""; }
    querySelectorAll(selector) {
      if (selector !== 'input[type="checkbox"]') throw new Error(`unexpected selector ${selector}`);
      const found = [];
      const walk = (node) => {
        for (const child of node.children) {
          if (child.tagName === "INPUT" && child.type === "checkbox") found.push(child);
          walk(child);
        }
      };
      walk(this);
      return found;
    }
    setAttribute(name, value) {
      if (this.traced) note(`${this.id}.attr ${name}=${value}`);
      this.attrs.set(name, String(value));
    }
    removeAttribute(name) {
      if (this.traced) note(`${this.id}.attr-remove ${name}`);
      this.attrs.delete(name);
    }
    getAttribute(name) { return this.attrs.has(name) ? this.attrs.get(name) : null; }
  }

  const registry = new Map();
  const add = (id, tag, classes, traced) => {
    const el = new El(tag, id);
    el._classes = [...classes];
    el.traced = traced;
    registry.set(id, el);
    return el;
  };
  const container = env.container ? add("options-container", "div", ["options-container", "hidden"], true) : null;
  const separator = env.separator ? add("separator", "div", ["separator", "hidden"], true) : null;
  const answer = env.answer ? add("feedback-text", "textarea", [], true) : null;
  if (answer) {
    answer.attrs.set("placeholder", "start");
    answer.attrs.set("data-i18n-placeholder", "page.feedbackPlaceholder");
  }

  const document = {
    hidden: false,
    addEventListener() {},
    getElementById: (id) => registry.get(id) ?? null,
    createElement: (tag) => new El(tag),
    querySelector: () => null,
    querySelectorAll: () => [],
    contains: () => true,
    body: { contains: () => true },
    documentElement: { setAttribute() {}, getAttribute: () => null },
  };
  const globals = {
    document,
    navigator: {},
    location: { search: "", reload() {} },
    URLSearchParams,
    CustomEvent: class { constructor(type, init = {}) { this.type = type; this.detail = init.detail; } },
    dispatchEvent: () => true,
    addEventListener() {},
    console: { log() {}, info() {}, warn() {}, error() {}, debug() {} },
    selectedImages: [],
    fetch: () => new Promise(() => {}),
    fetchWithTimeout: () => new Promise(() => {}),
  };
  const ctx = loadPageScripts([FILE], globals);
  ctx.window.AIIA_I18N = { t: (key) => `t:${key}` };
  trace.length = 0;
  return { ctx, trace, container, separator, answer, El };
}

const I18N_MODES = {
  ok: (ctx) => { ctx.window.AIIA_I18N = { t: (key) => `t:${key}` }; },
  none: (ctx) => { delete ctx.window.AIIA_I18N; },
  no_t: (ctx) => { ctx.window.AIIA_I18N = {}; },
  empty: (ctx) => { ctx.window.AIIA_I18N = { t: () => "" }; },
  number: (ctx) => { ctx.window.AIIA_I18N = { t: () => 5 }; },
};

function snapshot(world) {
  const { ctx, container, separator, answer } = world;
  const dataset = {};
  if (container) for (const key of Object.keys(container.dataset)) dataset[key] = container.dataset[key];
  return {
    container: container
      ? {
          classes: [...container._classes],
          dataset,
          items: container.children.map((div) => ({
            class: div.className,
            children: div.children.map((child) =>
              child.tagName === "INPUT"
                ? {
                    tag: "input",
                    type: child.type,
                    id: child.id,
                    value: child.value,
                    checked: child.checked,
                    recommended: child.dataset.recommended ?? null,
                  }
                : { tag: child.tagName.toLowerCase(), for: child.htmlFor, text: child.textContent },
            ),
          })),
        }
      : null,
    separator: separator ? [...separator._classes] : null,
    placeholder: answer
      ? { placeholder: answer.getAttribute("placeholder"), i18n: answer.getAttribute("data-i18n-placeholder") }
      : null,
    option_sets: JSON.parse(JSON.stringify(ctx.taskOptionSets)),
  };
}

function runScenario(scenario) {
  const world = makeWorld(scenario.env);
  const { ctx, container } = world;
  const out = [];
  const record = (op, extra = {}) => {
    const lines = world.trace.splice(0, world.trace.length);
    out.push({ op, trace: lines, state: snapshot(world), ...extra });
  };
  record("load");
  for (const step of scenario.steps) {
    switch (step.op) {
      case "tasks":
        ctx.currentTasks.splice(0, ctx.currentTasks.length, ...step.list.map((task) => ({ ...task })));
        record("tasks");
        break;
      case "active":
        ctx.activeTaskId = step.id;
        record("active");
        break;
      case "states":
        if (step.value === null) delete ctx.taskOptionsStates[step.id];
        else ctx.taskOptionsStates[step.id] = JSON.parse(JSON.stringify(step.value));
        record("states");
        break;
      case "remember":
        ctx.rememberTaskOptionSet(step.id, step.options, step.defaults);
        record("remember");
        break;
      case "show_remembered":
        ctx.showRememberedOptionsOfActiveTask();
        record("show_remembered");
        break;
      case "show":
        ctx.updateOptionsDisplay(step.options, step.defaults);
        record("show");
        break;
      case "toggle": {
        const boxes = container ? container.querySelectorAll('input[type="checkbox"]') : [];
        if (step.index >= boxes.length) {
          record("toggle", { skipped: true });
          break;
        }
        boxes[step.index].checked = step.checked;
        record("toggle");
        break;
      }
      case "dataset":
        if (container) {
          if (step.value === null) delete container.dataset[step.key];
          else Reflect.set(container.dataset, step.key, step.value);
        }
        world.trace.length = 0;
        record("dataset");
        break;
      case "forget_children":
        if (container) container.children = [];
        record("forget_children");
        break;
      case "placeholder":
        ctx.updateFeedbackPlaceholder(step.value);
        record("placeholder");
        break;
      case "i18n":
        I18N_MODES[step.mode](ctx);
        record("i18n");
        break;
      default:
        throw new Error(`unknown step ${step.op}`);
    }
  }
  return out;
}

// ---- scenarios -----------------------------------------------------------------------------

const baseEnv = { container: true, separator: true, answer: true };
const withEnv = (patch, steps) => ({ env: { ...baseEnv, ...patch }, steps });
const open = (...ids) => ({ op: "tasks", list: ids.map((id) => ({ task_id: id, status: "active" })) });
const show = (options, defaults) => ({ op: "show", options, defaults });
const active = (id) => ({ op: "active", id });
const toggle = (index, checked) => ({ op: "toggle", index, checked });

const A = ["Yes", "No"];
const B = ["Alpha", "Beta", "Gamma"];

const scenarios = [
  // The first draw: the recommended boxes are ticked.
  withEnv({}, [active("t1"), show(A, [true, false])]),
  withEnv({}, [active("t1"), show(A, [false, false])]),
  withEnv({}, [active("t1"), show(A, [true, true])]),
  withEnv({}, [active("t1"), show(A, undefined)]),
  withEnv({}, [active("t1"), show(A, [])]),
  withEnv({}, [active("t1"), show(B, [false, true])]),
  withEnv({}, [active("t1"), show(B, [true, true, true, true, true])]),
  withEnv({}, [active("t1"), show(["<b>bold</b>", "a & b", "\"q\"", "", "😀 emoji", "中文"], [true])]),
  withEnv({}, [active("t1"), show(undefined, undefined)]),
  withEnv({}, [active("t1"), show([], [true])]),
  withEnv({}, [active(null), show(A, [true, false])]),
  // The same options again leave the boxes alone, and a tick of the reader stays.
  withEnv({}, [active("t1"), show(A, [true, false]), show(A, [true, false])]),
  withEnv({}, [active("t1"), show(A, [true, false]), toggle(1, true), show(A, [true, false])]),
  withEnv({}, [active("t1"), show(A, [true, false]), toggle(0, false), show(A, [true, false])]),
  withEnv({}, [active("t1"), show([], []), show([], [])]),
  withEnv({}, [active("t1"), show(A, [true, false]), show([], []), show([], [])]),
  // Other options for the task that is on screen: the reader's ticks are kept by place.
  withEnv({}, [active("t1"), show(A, [true, false]), toggle(0, false), toggle(1, true), show(B, [true, true, true])]),
  withEnv({}, [active("t1"), show(B, [true, true, true]), toggle(2, false), show(A, [false, false])]),
  withEnv({}, [active("t1"), show(A, [true, false]), show(B, [false, false, true])]),
  withEnv({}, [active("t1"), show(A, [true, false]), show([], []), show(A, [true, false])]),
  withEnv({}, [active("t1"), show(A, [true, false]), toggle(0, false), show([], []), show(A, [true, false])]),
  // Another task: its own defaults, or its saved ticks.
  withEnv({}, [active("t1"), show(A, [true, false]), toggle(0, false), active("t2"), show(A, [true, false])]),
  withEnv({}, [active("t1"), show(A, [true, false]), active("t2"), show(A, [true, false])]),
  withEnv({}, [active("t2"), { op: "states", id: "t2", value: [false, true] }, show(A, [true, false])]),
  withEnv({}, [active("t2"), { op: "states", id: "t2", value: { "option-0": false, "option-1": true } }, show(A, [true, false])]),
  withEnv({}, [active("t2"), { op: "states", id: "t2", value: { "option-1": true } }, show(B, [true, true, true])]),
  withEnv({}, [active("t2"), { op: "states", id: "t2", value: [] }, show(A, [true, true])]),
  withEnv({}, [active("t2"), { op: "states", id: "t2", value: {} }, show(A, [true, true])]),
  withEnv({}, [active("t2"), { op: "states", id: "t2", value: [true] }, show(B, [false, false, false])]),
  withEnv({}, [active("t2"), { op: "states", id: "t2", value: [true, true, true, true] }, show(A, [false, false])]),
  withEnv({}, [active("t2"), { op: "states", id: "t3", value: [true, true] }, show(A, [false, false])]),
  withEnv({}, [active("t2"), show(A, [true, false]), { op: "states", id: "t2", value: [false, false] }, show(A, [true, false])]),
  withEnv({}, [active("t2"), show(A, [true, false]), { op: "states", id: "t2", value: [false, false] }, show(B, [true, true, true])]),
  withEnv({}, [active("t2"), { op: "states", id: "t2", value: [true, true] }, show(A, [false, false]), { op: "states", id: "t2", value: null }, show(A, [true, false])]),
  // The state of the container itself: a mark without boxes, boxes without a mark.
  withEnv({}, [active("t1"), show(A, [true, false]), { op: "forget_children" }, show(A, [true, false])]),
  withEnv({}, [active("t1"), show([], []), { op: "forget_children" }, show([], [])]),
  withEnv({}, [active("t1"), show(A, [true, false]), { op: "dataset", key: "renderedSignature", value: null }, show(A, [true, false])]),
  withEnv({}, [active("t1"), show(A, [true, false]), { op: "dataset", key: "renderedTaskId", value: null }, toggle(0, false), show(B, [true, true, true])]),
  withEnv({}, [active("t1"), show(A, [true, false]), { op: "dataset", key: "renderedTaskId", value: "t9" }, toggle(0, false), show(A, [true, true])]),
  withEnv({}, [active("t1"), { op: "dataset", key: "renderedSignature", value: "t1\u0000[\"Yes\",\"No\"]\u0000[true,false]" }, show(A, [true, false])]),
  withEnv({}, [active("t1"), show(A, [true, false]), toggle(5, true)]),
  // No container, no separator.
  withEnv({ container: false }, [active("t1"), show(A, [true, false]), { op: "show_remembered" }]),
  withEnv({ separator: false }, [active("t1"), show(A, [true, false]), show([], [])]),
  withEnv({ container: false, separator: false }, [active("t1"), show(A, [true, false])]),
  // Remember the options of a task, and show them when it becomes the active one.
  withEnv({}, [open("t1", "t2"), { op: "remember", id: "t2", options: A, defaults: [true, false] }, active("t2"), { op: "show_remembered" }]),
  withEnv({}, [open("t1", "t2"), { op: "remember", id: "t2", options: A, defaults: [true, false] }, active("t2"), { op: "show_remembered" }, { op: "show_remembered" }]),
  withEnv({}, [open("t1", "t2"), { op: "remember", id: "t2", options: A, defaults: [true, false] }, active("t2"), { op: "show_remembered" }, toggle(1, true), { op: "show_remembered" }]),
  withEnv({}, [open("t1", "t2"), { op: "remember", id: "t2", options: A, defaults: [true, false] }, active("t1"), show(B, [false, false, false]), active("t2"), { op: "show_remembered" }]),
  withEnv({}, [open("t1", "t2"), active("t2"), { op: "show_remembered" }]),
  withEnv({}, [open("t1", "t2"), active("t1"), show(A, [true, false]), active("t2"), { op: "show_remembered" }]),
  withEnv({}, [open("t1", "t2"), { op: "remember", id: "t2", options: [], defaults: [] }, active("t1"), show(A, [true, false]), active("t2"), { op: "show_remembered" }]),
  withEnv({}, [open("t1"), active(null), { op: "show_remembered" }]),
  withEnv({}, [open("t1", "t2"), { op: "remember", id: "t2", options: A, defaults: [true, false] }, active("t2"), { op: "states", id: "t2", value: [false, true] }, { op: "show_remembered" }]),
  withEnv({}, [open("t1", "t2"), { op: "remember", id: "t2", options: A, defaults: [true, false] }, { op: "remember", id: "t2", options: B, defaults: [false, false, true] }, active("t2"), { op: "show_remembered" }]),
  // Remember: only for a task that is open in the list.
  withEnv({}, [{ op: "tasks", list: [{ task_id: "t1", status: "completed" }] }, { op: "remember", id: "t1", options: A, defaults: [true, false] }]),
  withEnv({}, [{ op: "tasks", list: [{ task_id: "t1", status: "pending" }] }, { op: "remember", id: "t1", options: A, defaults: [true, false] }]),
  withEnv({}, [{ op: "tasks", list: [{ task_id: "t1", status: "weird" }] }, { op: "remember", id: "t1", options: A, defaults: [true, false] }]),
  withEnv({}, [open("t1"), { op: "remember", id: "t9", options: A, defaults: [true, false] }]),
  withEnv({}, [open("t1"), { op: "remember", id: "", options: A, defaults: [true, false] }]),
  withEnv({}, [open("t1"), { op: "remember", id: null, options: A, defaults: [true, false] }]),
  withEnv({}, [open("t1"), { op: "remember", id: undefined, options: A, defaults: [true, false] }]),
  withEnv({}, [open("7"), { op: "remember", id: 7, options: A, defaults: [true, false] }]),
  withEnv({}, [open("t1"), { op: "remember", id: "t1", options: undefined, defaults: undefined }]),
  withEnv({}, [open("t1"), { op: "remember", id: "t1", options: A, defaults: undefined }]),
  withEnv({}, [open("t1"), { op: "remember", id: "t1", options: A, defaults: [true, false] }, { op: "tasks", list: [] }, { op: "remember", id: "t1", options: B, defaults: [] }]),
  // The placeholder.
  withEnv({}, [{ op: "placeholder", value: "Say it" }]),
  withEnv({}, [{ op: "placeholder", value: "  Say it  " }]),
  withEnv({}, [{ op: "placeholder", value: "" }]),
  withEnv({}, [{ op: "placeholder", value: "   \n\t" }]),
  withEnv({}, [{ op: "placeholder", value: null }]),
  withEnv({}, [{ op: "placeholder", value: undefined }]),
  withEnv({}, [{ op: "placeholder", value: 5 }]),
  withEnv({}, [{ op: "placeholder", value: "Say it" }, { op: "placeholder", value: null }]),
  withEnv({}, [{ op: "placeholder", value: "Say it" }, { op: "placeholder", value: "" }, { op: "placeholder", value: "again" }]),
  withEnv({}, [{ op: "i18n", mode: "none" }, { op: "placeholder", value: null }]),
  withEnv({}, [{ op: "i18n", mode: "no_t" }, { op: "placeholder", value: null }]),
  withEnv({}, [{ op: "i18n", mode: "empty" }, { op: "placeholder", value: null }]),
  withEnv({}, [{ op: "i18n", mode: "number" }, { op: "placeholder", value: null }]),
  withEnv({}, [{ op: "i18n", mode: "none" }, { op: "placeholder", value: "Say it" }]),
  withEnv({}, [{ op: "placeholder", value: "Say it" }, { op: "i18n", mode: "none" }, { op: "placeholder", value: "" }]),
  withEnv({ answer: false }, [{ op: "placeholder", value: "Say it" }, { op: "placeholder", value: null }]),
];

// Random scenarios, to meet orders of events that nobody wrote down.
const r = rng(0x0b710);
const OPTION_POOL = ["Yes", "No", "Maybe", "A", "B", "<i>x</i>", "a & b", "", "中文", "😀", "dup", "dup", "a\nb", " pad "];
const IDS = ["t1", "t2", "t3", "t1", "t2"];
function randomOptions() {
  if (r.chance(0.12)) return r.pick([[], undefined, null]);
  const length = r.int(1, 5);
  const list = [];
  for (let n = 0; n < length; n += 1) list.push(r.pick(OPTION_POOL));
  return list;
}
function randomDefaults(options) {
  if (r.chance(0.1)) return r.pick([undefined, null, []]);
  const length = r.chance(0.7) ? (options || []).length : r.int(0, 6);
  const list = [];
  for (let n = 0; n < length; n += 1) list.push(r.chance(0.5));
  return list;
}
function randomStates() {
  const roll = r.next();
  if (roll < 0.15) return null;
  if (roll < 0.30) return [];
  if (roll < 0.40) return {};
  if (roll < 0.70) return Array.from({ length: r.int(1, 5) }, () => r.chance(0.5));
  const states = {};
  for (let n = 0; n < r.int(1, 4); n += 1) states[`option-${r.int(0, 4)}`] = r.chance(0.5);
  return states;
}
function randomStep() {
  const roll = r.next();
  if (roll < 0.30) {
    const options = randomOptions();
    return show(options, randomDefaults(options));
  }
  if (roll < 0.40) return toggle(r.int(0, 5), r.chance(0.5));
  if (roll < 0.52) return active(r.pick([...IDS, null]));
  if (roll < 0.60) return { op: "states", id: r.pick(IDS), value: randomStates() };
  if (roll < 0.70) {
    const options = randomOptions();
    return { op: "remember", id: r.pick([...IDS, "", null]), options, defaults: randomDefaults(options) };
  }
  if (roll < 0.82) return { op: "show_remembered" };
  if (roll < 0.88) {
    return { op: "tasks", list: r.pick([["t1", "t2"], ["t1"], ["t2", "t3"], []]).map((id) => ({ task_id: id, status: r.pick(["active", "pending", "completed"]) })) };
  }
  if (roll < 0.92) return { op: "forget_children" };
  if (roll < 0.95) return { op: "dataset", key: r.pick(["renderedSignature", "renderedTaskId"]), value: r.pick([null, "t1", "x"]) };
  if (roll < 0.98) return { op: "placeholder", value: r.pick(["Say it", "", null, "  "]) };
  return { op: "i18n", mode: r.pick(Object.keys(I18N_MODES)) };
}
for (let index = 0; index < 220; index += 1) {
  const env = { container: r.chance(0.96), separator: r.chance(0.95), answer: r.chance(0.95) };
  const length = r.int(4, 16);
  const steps = [{ op: "tasks", list: ["t1", "t2", "t3"].map((id) => ({ task_id: id, status: "active" })) }];
  for (let n = 0; n < length; n += 1) steps.push(randomStep());
  scenarios.push({ env, steps });
}

const recorded = scenarios.map((scenario) => ({ env: scenario.env, steps: scenario.steps, snapshots: runScenario(scenario) }));

writeVectors("ui_options_display", {
  source: "src/ai_intervention_agent/static/js/multi_task.js",
  recorded_by: "tools/golden/js/ui_options_display.mjs",
  node: process.version,
  scenarios: recorded,
});
