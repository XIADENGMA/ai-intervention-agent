// Records `showStatus`, `hideInlineStatus` and the toast of `static/js/app.js`.
//
// Each scenario starts from a fresh load of the script, so no state carries over. It then runs a
// list of steps against a fake page and a fake clock and writes a snapshot of the page after
// every step. The Rust replay is `crates/aiia-ui/tests/vectors_ui_status.rs`.
//
// Output: contract/vectors/ui_status.json.
//
//     node tools/golden/js/ui_status.mjs

import { loadPageScripts, rng, trickyStrings, writeVectors } from "./_util.mjs";

const noop = () => {};

class FakeClock {
  constructor() {
    this.now = 0;
    this.nextId = 1;
    this.timers = new Map();
    this.setTimeout = (callback, ms = 0) => {
      const id = this.nextId++;
      this.timers.set(id, { id, at: this.now + Math.max(0, Number(ms) || 0), callback });
      return id;
    };
    this.clearTimeout = (id) => {
      this.timers.delete(id);
    };
  }

  advance(ms) {
    const target = this.now + ms;
    for (;;) {
      const due = [...this.timers.values()]
        .filter((timer) => timer.at <= target)
        .sort((a, b) => a.at - b.at || a.id - b.id)[0];
      if (!due) break;
      this.now = Math.max(this.now, due.at);
      this.timers.delete(due.id);
      due.callback();
    }
    this.now = target;
  }
}

function makeEnvironment() {
  const clock = new FakeClock();
  const registry = new Map();
  // The elements of the shell start with an empty `display`. An element that the script creates
  // starts with no style at all, so the toast shows only the properties that the script writes.
  const makeElement = (id, style = { display: "" }) => {
    const element = {
      id,
      style,
      className: "",
      textContent: "",
      attributes: {},
      hiddenClass: false,
      setAttribute(name, value) {
        this.attributes[name] = String(value);
      },
      appendChild(child) {
        registry.set(child.id, child);
        return child;
      },
      remove() {
        registry.delete(this.id);
      },
      classList: { contains: (name) => name === "hidden" && element.hiddenClass },
    };
    return element;
  };
  for (const id of ["no-content-container", "status-message", "no-content-status-message", "settings-panel", "code-paste-panel"]) {
    registry.set(id, makeElement(id));
  }
  registry.get("settings-panel").hiddenClass = true;
  registry.get("code-paste-panel").hiddenClass = true;
  const document = {
    readyState: "loading",
    getElementById: (id) => registry.get(id) ?? null,
    querySelector: () => null,
    querySelectorAll: () => [],
    createElement: () => makeElement("", {}),
    addEventListener: noop,
    removeEventListener: noop,
    body: makeElement("body"),
    documentElement: makeElement("html"),
    head: makeElement("head"),
    hidden: false,
    visibilityState: "visible",
  };
  const context = loadPageScripts(["app.js"], {
    document,
    navigator: { language: "en", userAgent: "node" },
    location: { search: "", href: "http://localhost/", origin: "http://localhost", pathname: "/" },
    URL,
    URLSearchParams,
    Headers,
    CustomEvent: class {},
    Event: class {},
    addEventListener: noop,
    removeEventListener: noop,
    matchMedia: () => ({ matches: false, addEventListener: noop, addListener: noop }),
    requestAnimationFrame: (callback) => clock.setTimeout(callback, 16),
    setTimeout: clock.setTimeout,
    clearTimeout: clock.clearTimeout,
    AbortController,
    performance,
    fetch: () => Promise.reject(new Error("no network")),
  });
  return { context, clock, registry };
}

function inlineSnapshot(element) {
  return { text: element.textContent, class: element.className, display: element.style.display };
}

function snapshot(registry) {
  const toast = registry.get("_aiia-toast");
  return {
    task: inlineSnapshot(registry.get("status-message")),
    no_content: inlineSnapshot(registry.get("no-content-status-message")),
    toast: toast
      ? { text: toast.textContent, opacity: toast.style.opacity, transform: toast.style.transform }
      : null,
  };
}

function applyStep(env, step) {
  const { context, clock, registry } = env;
  switch (step.op) {
    case "page":
      registry.get("no-content-container").style.display = step.display;
      registry.get("settings-panel").hiddenClass = !step.settings_open;
      registry.get("code-paste-panel").hiddenClass = !step.paste_open;
      break;
    case "show":
      context.showStatus(step.message, step.kind);
      break;
    case "hide_inline":
      context.hideInlineStatus();
      break;
    case "advance":
      clock.advance(step.ms);
      break;
    default:
      throw new Error(`unknown step ${step.op}`);
  }
}

function run(steps) {
  const env = makeEnvironment();
  const snapshots = steps.map((step) => {
    applyStep(env, step);
    return snapshot(env.registry);
  });
  return { env, snapshots };
}

// ---- scenarios ----------------------------------------------------------------------------

const KINDS = ["success", "warning", "error", "info"];
const DISPLAYS = ["flex", "none", "", "block"];
const ADVANCES = [0, 1, 15, 16, 17, 100, 1799, 1800, 1801, 2999, 3000, 3001, 4999, 5000, 5001, 5999, 6000, 6001, 9999, 10000, 10001, 20000];
const FIXED_MESSAGES = ["Saved", "Could not load", "", "A", "line one\nline two", "<b>not html</b>", "中文消息", "  padded  "];

const r = rng(20260302);
const messages = [...FIXED_MESSAGES, ...trickyStrings(4242, 24, 14)];

const scenarios = [];
for (let index = 0; index < 160; index += 1) {
  const steps = [];
  const length = r.int(6, 26);
  for (let n = 0; n < length; n += 1) {
    const roll = r.next();
    if (roll < 0.22) {
      steps.push({ op: "page", display: r.pick(DISPLAYS), settings_open: r.chance(0.25), paste_open: r.chance(0.15) });
    } else if (roll < 0.62) {
      steps.push({ op: "show", message: r.pick(messages), kind: r.pick(KINDS) });
    } else if (roll < 0.7) {
      steps.push({ op: "hide_inline" });
    } else {
      steps.push({ op: "advance", ms: r.pick(ADVANCES) });
    }
  }
  steps.push({ op: "advance", ms: 20000 });
  scenarios.push(steps);
}
// Plain cases that name each rule once, so a failure points at a short scenario.
const page = (display, settings = false, paste = false) => ({ op: "page", display, settings_open: settings, paste_open: paste });
const show = (message, kind) => ({ op: "show", message, kind });
const advance = (ms) => ({ op: "advance", ms });
const hide = { op: "hide_inline" };
for (const kind of KINDS) {
  scenarios.push([page("flex"), show(`waiting ${kind}`, kind), advance(2999), advance(1), advance(2000), advance(5000)]);
  scenarios.push([page("none"), show(`task ${kind}`, kind), advance(16), advance(1784), advance(10000)]);
  scenarios.push([page("none", true), show(`dialog ${kind}`, kind), advance(16), advance(6000)]);
  scenarios.push([page("flex", false, true), show(`both ${kind}`, kind), advance(16), advance(6000)]);
}
scenarios.push([page("flex"), show("first", "success"), advance(2000), show("second", "success"), advance(2999), advance(1)]);
scenarios.push([page("none"), show("toast one", "success"), advance(1000), show("toast two", "warning"), advance(799), advance(1)]);
scenarios.push([page("none"), show("short", "success"), advance(10), page("none", true), show("long", "error"), advance(1800), advance(4200)]);
scenarios.push([page("none"), show("bad", "error"), hide, advance(10000)]);
scenarios.push([page("flex"), show("bad", "error"), advance(5000), hide, advance(5000)]);

const recorded = scenarios.map((steps) => ({ steps, snapshots: run(steps).snapshots }));

// The style of the toast pill, read off the element that the script builds.
const probe = makeEnvironment();
probe.context.showStatus("probe", "success");
const toast = probe.registry.get("_aiia-toast");
const toastStyle = Object.entries(toast.style);

writeVectors("ui_status", {
  source: "static/js/app.js showStatus, hideInlineStatus, _showToast",
  toast_id: toast.id,
  toast_attributes: toast.attributes,
  toast_style: toastStyle,
  scenarios: recorded,
});
