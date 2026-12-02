// Records `static/js/theme.js` (the `ThemeManager`) against a fake browser.
//
// Each scenario loads the real script into a fresh vm, then runs a list of steps: `init`, a click
// on a toggle button, `toggle`, `set_theme`, a change of the system preference, a `storage` event
// from another tab, an `aiia:langchange` event, and silent changes of the world (the system
// preference, the stored value) that only the next `init` can see. After every step the recorder
// writes what the page did since the step before (a trace of the calls that reach the page, in
// order) and the state of the page (`<html data-theme>`, the `theme-color` meta, the buttons).
// The Rust replay is `crates/aiia-ui/tests/vectors_ui_theme.rs`.
//
// Two things in the JavaScript are not recorded, and the Rust page leaves them out on purpose:
// the `console` messages (except the warning of a failed save, which has a trace line), and the
// old `MediaQueryList.addListener` branch, because the page needs `addEventListener` on a media
// query list anyway (its loader uses top-level `await`, so Safari 15 or newer).
//
// Output: contract/vectors/ui_theme.json.
//
//     node tools/golden/js/ui_theme.mjs

import vm from "node:vm";
import { loadPageScripts, rng, writeVectors } from "./_util.mjs";

const STORAGE_KEY = "theme-preference";

function makeEnvironment(env) {
  const trace = [];
  const note = (line) => trace.push(line);

  const stored = new Map(Object.entries(env.storage ?? {}));
  const htmlAttributes = new Map();
  const windowListeners = new Map();
  const media = { matches: Boolean(env.light), listeners: [] };
  const meta = { present: env.meta === "present", content: env.meta === "present" ? "#D97757" : null };
  const table = { current: env.i18n === null ? null : { ...env.i18n } };

  const addWindowListener = (type, handler) => {
    note(`listen window ${type}`);
    if (!windowListeners.has(type)) windowListeners.set(type, []);
    windowListeners.get(type).push(handler);
  };

  const makeButton = (index, spec) => {
    const attributes = new Map();
    const classes = new Set();
    const clicks = [];
    if (spec.bound) attributes.set("data-theme-bound", "true");
    return {
      clicks,
      attributes,
      classes,
      classList: {
        toggle(name, force) {
          const on = force === undefined ? !classes.has(name) : Boolean(force);
          note(`btn${index}.class ${name}=${on}`);
          if (on) classes.add(name);
          else classes.delete(name);
          return on;
        },
      },
      setAttribute(name, value) {
        note(`btn${index}.attr ${name}=${value}`);
        attributes.set(name, String(value));
      },
      getAttribute: (name) => (attributes.has(name) ? attributes.get(name) : null),
      hasAttribute: (name) => attributes.has(name),
      addEventListener(type, handler) {
        note(`btn${index}.listen ${type}`);
        if (type === "click") clicks.push(handler);
      },
    };
  };
  const buttons = env.buttons.map((spec, index) => makeButton(index, spec));

  const metaElement = {
    set name(_value) {},
    set content(value) {
      note(`meta.content=${value}`);
      meta.content = String(value);
    },
  };

  const document = {
    documentElement: {
      setAttribute(name, value) {
        note(`html.attr ${name}=${value}`);
        htmlAttributes.set(name, String(value));
      },
      removeAttribute(name) {
        note(`html.remove ${name}`);
        htmlAttributes.delete(name);
      },
    },
    head: {
      appendChild(element) {
        if (element !== metaElement) throw new Error("the page appended something else to head");
        note("meta.create");
        meta.present = true;
        meta.content = "";
      },
    },
    querySelector(selector) {
      if (selector !== 'meta[name="theme-color"]') throw new Error(`the fake page does not know ${selector}`);
      return meta.present ? metaElement : null;
    },
    querySelectorAll(selector) {
      if (selector !== ".theme-toggle-btn") throw new Error(`the fake page does not know ${selector}`);
      return buttons;
    },
    createElement(tag) {
      if (tag !== "meta") throw new Error(`the fake page does not make ${tag}`);
      return metaElement;
    },
    addEventListener() {},
  };

  const storage = {
    getItem(key) {
      if (env.storage_fail === "get" || env.storage_fail === "both") throw new Error("storage blocked");
      return stored.has(key) ? stored.get(key) : null;
    },
    setItem(key, value) {
      if (env.storage_fail === "set" || env.storage_fail === "both") throw new Error("storage blocked");
      note(`storage.set ${key}=${value}`);
      stored.set(key, String(value));
    },
  };

  const globals = {
    document,
    localStorage: storage,
    console: {
      debug() {},
      info() {},
      log() {},
      error() {},
      warn(message) {
        // Only the failed save has a line. The Rust store hides a failed read from its caller.
        if (String(message).startsWith("Cannot save")) note("warn save");
      },
    },
    CustomEvent: class {
      constructor(type, init) {
        this.type = type;
        this.detail = init ? init.detail : null;
      }
    },
    addEventListener: addWindowListener,
    removeEventListener() {},
    dispatchEvent(event) {
      note(`event ${event.type} ${JSON.stringify(event.detail)}`);
      for (const handler of windowListeners.get(event.type) ?? []) handler(event);
      return true;
    },
  };
  if (env.match_media === "modern") {
    globals.matchMedia = () => ({
      get matches() {
        return media.matches;
      },
      addEventListener(type, handler) {
        note(`listen media ${type}`);
        media.listeners.push(handler);
      },
    });
  }
  if (table.current !== null) {
    globals.AIIA_I18N = {
      t: (key) => (Object.hasOwn(table.current, key) ? table.current[key] : key),
    };
  }

  const context = loadPageScripts(["theme.js"], globals);
  const manager = vm.runInContext("ThemeManager", context);
  return { context, manager, trace, stored, htmlAttributes, windowListeners, media, meta, table, buttons };
}

function snapshot(world) {
  const { manager, trace, htmlAttributes, meta, buttons } = world;
  const lines = trace.splice(0, trace.length);
  return {
    trace: lines,
    theme: manager.getTheme(),
    effective: manager.getEffectiveTheme() ?? null,
    html: { "data-theme": htmlAttributes.has("data-theme") ? htmlAttributes.get("data-theme") : null },
    meta: meta.present ? meta.content : null,
    buttons: buttons.map((button) => ({
      classes: [...button.classes].sort(),
      aria_label: button.attributes.has("aria-label") ? button.attributes.get("aria-label") : null,
      title: button.attributes.has("title") ? button.attributes.get("title") : null,
      bound: button.attributes.has("data-theme-bound"),
    })),
  };
}

function applyStep(world, step) {
  const { manager, media, windowListeners, stored, buttons } = world;
  switch (step.op) {
    case "init":
      if (step.options) manager.init(step.options);
      else manager.init();
      break;
    case "toggle":
      manager.toggle();
      break;
    case "set_theme":
      manager.setTheme(step.theme);
      break;
    case "click":
      for (const handler of buttons[step.button].clicks) handler({ type: "click" });
      break;
    case "system":
      media.matches = step.matches;
      for (const handler of media.listeners) handler({ matches: step.matches });
      break;
    case "storage_event":
      // Another tab wrote the value, so this tab's storage has it too.
      if (step.key === STORAGE_KEY && step.new_value !== null) stored.set(STORAGE_KEY, step.new_value);
      for (const handler of windowListeners.get("storage") ?? []) {
        handler({ key: step.key, newValue: step.new_value });
      }
      break;
    case "langchange":
      if (world.table.current !== null) world.table.current = { ...step.table };
      for (const handler of windowListeners.get("aiia:langchange") ?? []) {
        handler({ type: "aiia:langchange", detail: { lang: step.lang } });
      }
      break;
    case "set_light":
      media.matches = step.matches;
      break;
    case "external_write":
      stored.set(STORAGE_KEY, step.value);
      break;
    default:
      throw new Error(`unknown step ${step.op}`);
  }
}

function runScenario(scenario) {
  const world = makeEnvironment(scenario.env);
  return scenario.steps.map((step) => {
    applyStep(world, step);
    return snapshot(world);
  });
}

// ---- scenarios ----------------------------------------------------------------------------

const r = rng(20261203);

const STORED = [null, null, "dark", "light", "auto", "", "foo", "Dark", " light", "system"];
const EVENT_VALUES = [null, "dark", "light", "auto", "", "foo", "system", "Light"];
const KEYS = [STORAGE_KEY, STORAGE_KEY, STORAGE_KEY, "other-key", "theme-preference ", ""];
const THEME_WORDS = ["dark", "light", "auto"];
const TABLES = [
  null,
  {},
  { "theme.auto": "Theme: Auto", "theme.light": "Theme: Light", "theme.dark": "Theme: Dark" },
  { "theme.auto": "主题：自动", "theme.light": "主题：浅色", "theme.dark": "主题：深色" },
  { "theme.dark": "" },
  { "theme.auto": "", "theme.light": "L", "theme.dark": "D" },
  { "theme.auto": "A" },
];
const STORAGE_FAILS = ["none", "none", "none", "none", "none", "none", "get", "set", "both"];
const BUTTON_SETS = [
  [],
  [{ bound: false }],
  [{ bound: false }],
  [{ bound: false }, { bound: true }],
  [{ bound: false }, { bound: false }, { bound: false }],
  [{ bound: true }],
];

function randomEnv() {
  const stored = r.pick(STORED);
  return {
    match_media: r.chance(0.93) ? "modern" : "none",
    light: r.chance(0.5),
    storage: stored === null ? {} : { [STORAGE_KEY]: stored },
    storage_fail: r.pick(STORAGE_FAILS),
    buttons: r.pick(BUTTON_SETS).map((button) => ({ ...button })),
    meta: r.chance(0.8) ? "present" : "absent",
    i18n: r.pick(TABLES),
  };
}

function randomStep(env) {
  const roll = r.next();
  if (roll < 0.1) return { op: "init" };
  if (roll < 0.22) return { op: "toggle" };
  if (roll < 0.3) return { op: "set_theme", theme: r.pick(THEME_WORDS) };
  if (roll < 0.4) {
    const count = env.buttons.length;
    return count === 0 ? { op: "toggle" } : { op: "click", button: r.int(0, count - 1) };
  }
  if (roll < 0.52) return { op: "system", matches: r.chance(0.5) };
  if (roll < 0.68) return { op: "storage_event", key: r.pick(KEYS), new_value: r.pick(EVENT_VALUES) };
  if (roll < 0.8) return { op: "langchange", lang: r.pick(["en", "zh-CN"]), table: r.pick(TABLES.filter(Boolean)) };
  if (roll < 0.88) return { op: "set_light", matches: r.chance(0.5) };
  return { op: "external_write", value: r.pick(STORED.filter((value) => value !== null)) };
}

const scenarios = [];
for (let index = 0; index < 220; index += 1) {
  const env = randomEnv();
  const steps = [{ op: "init" }];
  const length = r.int(3, 14);
  for (let n = 0; n < length; n += 1) steps.push(randomStep(env));
  scenarios.push({ env, steps });
}

// Plain cases that name each rule once, so that a failure points at a short scenario.
const base = {
  match_media: "modern",
  light: false,
  storage: {},
  storage_fail: "none",
  buttons: [{ bound: false }],
  meta: "present",
  i18n: TABLES[2],
};
const withEnv = (patch, steps) => ({ env: { ...base, ...patch }, steps });
const init = { op: "init" };
scenarios.push(
  // The page opens with nothing stored: auto, and the system decides.
  withEnv({}, [init]),
  withEnv({ light: true }, [init]),
  withEnv({ match_media: "none", light: true }, [init, { op: "toggle" }]),
  // A stored value is trusted without a check. These are the quirks to keep.
  withEnv({ storage: { [STORAGE_KEY]: "foo" } }, [init, { op: "click", button: 0 }, init]),
  withEnv({ storage: { [STORAGE_KEY]: "Dark" } }, [init, { op: "system", matches: true }, { op: "toggle" }]),
  withEnv({ storage: { [STORAGE_KEY]: "" }, light: true }, [init]),
  withEnv({ storage: { [STORAGE_KEY]: "light" }, light: false }, [init, { op: "system", matches: true }]),
  // The options of init: the default theme when nothing is stored.
  withEnv({}, [{ op: "init", options: { defaultTheme: "dark" } }, { op: "toggle" }]),
  withEnv({}, [{ op: "init", options: { defaultTheme: "light" } }]),
  withEnv({}, [{ op: "init", options: { defaultTheme: "foo" } }, { op: "toggle" }]),
  withEnv({ storage: { [STORAGE_KEY]: "dark" } }, [{ op: "init", options: { defaultTheme: "light" } }]),
  // The system changes while the setting is auto, and while it is not.
  withEnv({}, [init, { op: "system", matches: true }, { op: "system", matches: false }, { op: "system", matches: true }]),
  withEnv({ storage: { [STORAGE_KEY]: "dark" } }, [init, { op: "system", matches: true }, { op: "toggle" }, { op: "system", matches: false }]),
  // A toggle from auto goes against the system; two toggles come back.
  withEnv({ light: true }, [init, { op: "toggle" }, { op: "toggle" }, { op: "toggle" }]),
  withEnv({ light: false }, [init, { op: "toggle" }, { op: "toggle" }]),
  // Repeated init installs each listener once and binds each button once.
  withEnv({ buttons: [{ bound: false }, { bound: false }] }, [init, init, init, { op: "click", button: 1 }]),
  withEnv({ buttons: [{ bound: true }] }, [init, { op: "click", button: 0 }]),
  // The storage event of another tab.
  withEnv({}, [init, { op: "storage_event", key: "other-key", new_value: "dark" }]),
  withEnv({}, [init, { op: "storage_event", key: STORAGE_KEY, new_value: "bogus" }]),
  withEnv({}, [init, { op: "storage_event", key: STORAGE_KEY, new_value: null }]),
  withEnv({}, [init, { op: "storage_event", key: STORAGE_KEY, new_value: "" }]),
  withEnv({}, [init, { op: "storage_event", key: STORAGE_KEY, new_value: "auto" }]),
  withEnv({}, [init, { op: "storage_event", key: STORAGE_KEY, new_value: "light" }, { op: "storage_event", key: STORAGE_KEY, new_value: "light" }]),
  withEnv({}, [init, { op: "storage_event", key: STORAGE_KEY, new_value: "dark" }, { op: "storage_event", key: STORAGE_KEY, new_value: "auto" }]),
  // The label comes back after a language switch, and an empty text falls back to the auto text.
  withEnv({}, [init, { op: "set_theme", theme: "dark" }, { op: "langchange", lang: "zh-CN", table: TABLES[3] }]),
  withEnv({ i18n: TABLES[4] }, [init, { op: "set_theme", theme: "dark" }]),
  withEnv({ i18n: TABLES[5] }, [init, { op: "set_theme", theme: "auto" }, { op: "set_theme", theme: "dark" }]),
  withEnv({ i18n: null }, [init, { op: "set_theme", theme: "light" }]),
  // The theme-color meta: found, or made and appended to head.
  withEnv({ meta: "absent" }, [init, { op: "toggle" }]),
  withEnv({ meta: "present" }, [init, { op: "toggle" }]),
  // A browser that blocks storage: no save, a warning, and the theme still applies.
  withEnv({ storage_fail: "both", storage: {} }, [init, { op: "toggle" }, { op: "toggle" }]),
  withEnv({ storage_fail: "set" }, [init, { op: "set_theme", theme: "light" }]),
  // No buttons on the page.
  withEnv({ buttons: [] }, [init, { op: "toggle" }, { op: "langchange", lang: "en", table: TABLES[2] }]),
  // The world changes without an event, and the next init sees it.
  withEnv({}, [init, { op: "set_light", matches: true }, { op: "toggle" }, init]),
  withEnv({}, [init, { op: "external_write", value: "light" }, init]),
);

const recorded = scenarios.map((scenario) => ({
  env: scenario.env,
  steps: scenario.steps,
  snapshots: runScenario(scenario),
}));

writeVectors("ui_theme", {
  source: "src/ai_intervention_agent/static/js/theme.js",
  storage_key: STORAGE_KEY,
  scenarios: recorded,
});
