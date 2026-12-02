// Records the runtime of `static/js/i18n.js` and the language half of
// `SettingsManager._handleLanguageSelectChange` (`settings-manager.js`).
//
// A scenario is a page (nodes with `data-i18n*` attributes, hints for the language, locale
// versions), a table of answers for `fetch`, and a list of steps. The recorder runs the real
// scripts in a vm with a fake `fetch` that can hold an answer until a `release` step, and takes a
// snapshot of everything visible after each step: the language, the tables, `<html>`, the
// offline key, every node, the URLs requested so far, the announcements, the saved preferences,
// and the outcome of each step that gives one.
//
// Two families:
//   - `tables`: no network. Tables, `setLang`, `t` for many keys, `translateDOM` over nodes.
//     Only the last snapshot is kept.
//   - `flows`: `init`, `loadLocale`, `ensureDefaultLocale`, `t`, `registerLocale`, and the
//     language switch, with answers that succeed, fail, are not JSON, or wait.
//
// Output: contract/vectors/ui_i18n_runtime.json (or .json.gz). The Rust replay is
// `crates/aiia-ui/tests/vectors_ui_i18n_runtime.rs`.
//
//     node tools/golden/js/ui_i18n_runtime.mjs

import vm from "node:vm";
import { loadPageScripts, memoryStorage, rng, writeVectors } from "./_util.mjs";

const INITIAL_TEXT = "\u00b7";
const INITIAL_HTML = "\u00b7h";
const NOOP = () => {};

// ---- the fake page -------------------------------------------------------------------------

class FakeElement {
  constructor(attrs) {
    this.attrs = new Map(Object.entries(attrs));
    this.written = { text: INITIAL_TEXT, html: INITIAL_HTML, props: {}, attrs: {} };
  }

  getAttribute(name) {
    return this.attrs.has(name) ? this.attrs.get(name) : null;
  }

  set textContent(value) {
    this.written.text = value;
  }

  set innerHTML(value) {
    this.written.html = value;
  }

  set title(value) {
    this.written.props.title = value;
  }

  set placeholder(value) {
    this.written.props.placeholder = value;
  }

  set alt(value) {
    this.written.props.alt = value;
  }

  set value(value) {
    this.written.props.value = value;
  }

  setAttribute(name, value) {
    this.written.attrs[name] = value;
  }

  state() {
    // The order in which two properties of one node are written is not something a page can
    // see, so the names are sorted and the replay sorts them too.
    const sorted = (object) =>
      Object.fromEntries(Object.entries(object).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
    return {
      text: this.written.text,
      html: this.written.html,
      props: sorted(this.written.props),
      attrs: sorted(this.written.attrs),
    };
  }
}

class FakeCustomEvent {
  constructor(type, init) {
    this.type = type;
    this.detail = init && init.detail;
  }
}

function permissiveElement() {
  return {
    style: {},
    classList: { add: NOOP, remove: NOOP, contains: () => false, toggle: NOOP },
    addEventListener: NOOP,
    setAttribute: NOOP,
    getAttribute: () => null,
    querySelector: () => null,
    querySelectorAll: () => [],
    appendChild: NOOP,
    removeChild: NOOP,
  };
}

const settle = () => new Promise((resolve) => setImmediate(resolve));

function makeWorld(spec) {
  const elements = (spec.nodes || []).map((attrs) => new FakeElement(attrs));
  const requests = [];
  const announced = [];
  const saved = [];
  const outcomes = {};
  const waiting = new Map();
  const open = new Set();
  const rules = new Map(Object.entries(spec.routes || {}));

  const fetch = (url) => {
    const target = String(url);
    requests.push(target);
    const rule = rules.get(target);
    const answer = () => {
      if (!rule || rule.fail) return Promise.reject(new TypeError("network error"));
      return Promise.resolve({
        ok: rule.status >= 200 && rule.status < 300,
        status: rule.status,
        json: async () => JSON.parse(rule.body),
      });
    };
    if (rule && rule.hold && !open.has(target)) {
      return new Promise((resolve, reject) => {
        const list = waiting.get(target) || [];
        list.push(() => answer().then(resolve, reject));
        waiting.set(target, list);
      });
    }
    return answer();
  };
  const release = (url) => {
    open.add(url);
    for (const run of waiting.get(url) || []) run();
    waiting.delete(url);
  };

  const hints = spec.hints || {};
  const storage = memoryStorage();
  if (hints.stored != null) storage.setItem("aiia_i18n_lang", hints.stored);
  const documentElement = { lang: "", dir: "", setAttribute: NOOP };
  const document = {
    readyState: "loading",
    documentElement,
    body: permissiveElement(),
    addEventListener: NOOP,
    getElementById: () => null,
    querySelector: () => null,
    createElement: permissiveElement,
    querySelectorAll(selector) {
      const name = selector.slice(1, -1);
      return elements.filter((element) => element.attrs.has(name));
    },
  };
  const globals = {
    // The old script warns on the console when a key names a table node. The Rust page does not
    // (see `docs/rust-rewrite/api/ui-ui-foundation.md`), so the warnings are not recorded.
    console: { ...console, warn: NOOP, debug: NOOP },
    document,
    navigator: { language: hints.navigator == null ? undefined : hints.navigator },
    location: {
      search: hints.query == null ? "" : `?lang=${encodeURIComponent(hints.query)}`,
      href: "http://localhost/",
      origin: "http://localhost",
    },
    localStorage: storage,
    fetch,
    URL,
    URLSearchParams,
    Headers,
    CustomEvent: FakeCustomEvent,
    addEventListener: NOOP,
    removeEventListener: NOOP,
    matchMedia: () => ({ matches: false, addEventListener: NOOP }),
    dispatchEvent(event) {
      announced.push(event.detail.lang);
      return true;
    },
  };
  if (spec.versions) globals.AIIA_LOCALE_VERSIONS = spec.versions;
  if (hints.global != null) globals.__AIIA_I18N_LANG = hints.global;

  const uses_switch = spec.steps.some((step) => step.op === "switch");
  const context = loadPageScripts(
    uses_switch ? ["i18n.js", "settings-manager.js"] : ["i18n.js"],
    globals,
  );
  const api = context.AIIA_I18N;
  if (!api) throw new Error("i18n.js did not define AIIA_I18N");

  let manager = null;
  if (uses_switch) {
    const SettingsManager = vm.runInContext("SettingsManager", context);
    manager = Object.create(SettingsManager.prototype);
    manager._languageChangeEpoch = 0;
    manager._queueLanguagePreferenceSave = (value) => void saved.push(value);
  }

  const run = (step, index) => {
    switch (step.op) {
      case "register":
        api.registerLocale(step.lang, step.data);
        break;
      case "init": {
        const options = { translateDOM: step.translate };
        if ("lang" in step) options.lang = step.lang;
        if ("base" in step) options.localeBaseUrl = step.base;
        api.init(options).then(
          () => {
            outcomes[index] = "done";
          },
          () => {
            outcomes[index] = "rejected";
          },
        );
        break;
      }
      case "set_lang":
        api.setLang(step.lang);
        break;
      case "load":
        api.loadLocale(step.lang).then(
          (ok) => {
            outcomes[index] = ok;
          },
          () => {
            outcomes[index] = "rejected";
          },
        );
        break;
      case "ensure":
        api.ensureDefaultLocale().then(
          (ok) => {
            outcomes[index] = ok;
          },
          () => {
            outcomes[index] = "rejected";
          },
        );
        break;
      case "t":
        outcomes[index] = api.t(step.key);
        break;
      case "translate":
        api.translateDOM();
        break;
      case "switch":
        manager._handleLanguageSelectChange(step.value);
        break;
      case "release":
        release(step.url);
        break;
      default:
        throw new Error(`unknown op ${step.op}`);
    }
  };

  const snapshot = () => ({
    lang: api.getLang(),
    langs: [...api.getAvailableLangs()],
    html: { lang: documentElement.lang, dir: documentElement.dir },
    stored: storage.getItem("aiia-page-language"),
    nodes: elements.map((element) => element.state()),
    requests: [...requests],
    announced: [...announced],
    saved: [...saved],
    outcomes: { ...outcomes },
  });
  return { run, snapshot };
}

async function record(spec) {
  const world = makeWorld(spec);
  const trace = [];
  for (let index = 0; index < spec.steps.length; index += 1) {
    world.run(spec.steps[index], index);
    await settle();
    trace.push(world.snapshot());
  }
  return spec.record === "last" ? [trace[trace.length - 1]] : trace;
}

// ---- family one: tables, keys and nodes ----------------------------------------------------

// Tables are JSON text, so that `__proto__` and `constructor` are own keys as a file has them.
const POOL = [
  `{"hello":"Hello","nested":{"a":"A","b":{"c":"C"}},"list":["zero","one",{"deep":"D"}],"num":5,"nul":null,"empty":"","obj":{"x":"y"},"same":"same","a.b":"literal","":"emptykey","constructor":"ctor","__proto__":"proto","prototype":"p","toString":"ts","flag":true}`,
  `{"hello":"\u4f60\u597d","nested":{"a":"\u7532"},"only_zh":"\u4ec5\u4e2d\u6587","same":"same","empty":"","num":"7","list":"not a list now"}`,
  `["zero",{"k":"v"},null,"three"]`,
  `{}`,
  `{"hello":"Hi {{name}}","count":"{n, plural, one {# item} other {# items}}","apos":"it''s","deep":{"er":{"est":"deepest"}}}`,
  `{"hello":"Bonjour","only_fr":"seulement","nested":"flat now"}`,
];
const JUNK = [null, "text", 5, true, false, ""];
const REG_LANGS = ["en", "en", "zh-CN", "zh-cn", "zh-TW", "ZH-HK", "pseudo", "fr", "", "xx", " en "];
const SET_LANGS = ["en", "zh-CN", "zh-TW", "pseudo", "fr", "", "ZH-hant", "xx-ac"];
const DATA_ATTRS = [
  "data-i18n",
  "data-i18n-html",
  "data-i18n-title",
  "data-i18n-placeholder",
  "data-i18n-alt",
  "data-i18n-aria-label",
  "data-i18n-value",
];

function flatKeys(node, prefix, out) {
  if (node === null || typeof node !== "object") return;
  for (const name of Object.keys(node)) {
    const path = prefix === "" ? name : `${prefix}.${name}`;
    out.push(path);
    flatKeys(node[name], path, out);
  }
}

const EXTRA_KEYS = [
  "", ".", "..", "a..b", "nested.", ".nested", "nested..a", "HELLO", "hello ", " hello",
  "hello.x", "hello.0", "list.0", "list.01", "list.1", "list.2", "list.3", "list.-1",
  "list.length", "list.1.k", "list.2.deep", "num.x", "obj.x.y", "toString", "valueOf",
  "hasOwnProperty", "__proto__", "constructor", "prototype", "a.__proto__.x", "nested.constructor",
  "nested.b.c.d", "nested.b", "nul", "nul.x", "missing", "only_en", "only_zh", "a.b",
];

function genTables(r) {
  const registrations = [];
  const count = r.int(1, 3);
  for (let i = 0; i < count; i += 1) {
    const data = r.chance(0.12) ? r.pick(JUNK) : JSON.parse(r.pick(POOL));
    registrations.push({ lang: r.pick(REG_LANGS), data });
  }
  const keys = [];
  for (const registration of registrations) flatKeys(registration.data, "", keys);
  const pool = [...new Set([...keys, ...EXTRA_KEYS])];
  const nodes = [];
  for (let i = 0; i < r.int(3, 7); i += 1) {
    const attrs = {};
    for (const name of DATA_ATTRS) {
      if (r.chance(0.3)) attrs[name] = r.pick(pool);
    }
    if (Object.keys(attrs).length === 0) attrs["data-i18n"] = r.pick(pool);
    nodes.push(attrs);
  }
  const steps = registrations.map((registration) => ({ op: "register", ...registration }));
  steps.push({ op: "set_lang", lang: r.pick(SET_LANGS) });
  steps.push({ op: "translate" });
  for (let i = 0; i < 14; i += 1) steps.push({ op: "t", key: r.pick(pool) });
  return { nodes, steps, record: "last" };
}

// ---- family two: flows ---------------------------------------------------------------------

const BASES = ["/static/locales", "/static/locales", "/static/locales", "/l/", "http://cdn.test/x?y=1"];
const VERSION_SETS = [
  null,
  {},
  { "zh-CN": "v1", "zh-TW": "v2" },
  { "zh-CN": "a b&c", "zh-TW": "", pseudo: "p?1", en: "e1" },
  { "zh-CN": "\u4e2d#\u6587", "zh-TW": "v 2" },
];
const FILE_LANGS = ["en", "zh-CN", "zh-TW", "pseudo"];
const BODIES = {
  en: `{"hello":"Hello","same":"same","only_en":"English only","nested":{"a":"A"}}`,
  "zh-CN": `{"hello":"\u4f60\u597d","same":"same","nested":{"a":"\u7532"}}`,
  "zh-TW": `{"hello":"\u4f60\u597d\u55ce","nested":{"a":"\u4e59"}}`,
  pseudo: `{"hello":"[Ħéĺĺö]","same":"[same]"}`,
};
const OUTCOMES = [
  "ok", "ok", "ok", "ok", "404", "invalid", "null", "array", "fail", "hold", "hold",
  "404 with a table", "500 with a table",
];
const INIT_LANGS = [undefined, "", "en", "zh-CN", "zh-TW", "pseudo", "ZH-hk", "fr", "zh-cn"];
const SWITCH_VALUES = ["auto", "en", "zh-CN", "zh-TW", "pseudo", "zh-hk", "fr", "", "auto"];
const T_KEYS = ["hello", "same", "only_en", "nested.a", "missing", "hello"];
const LOAD_LANGS = ["en", "zh-CN", "zh-TW", "pseudo", "ZH-cn", "fr", "", "zh-HK"];
const REGISTER_DATA = [
  { hello: "Inline", same: "same" },
  { hello: "\u5185\u8054", only_inline: "yes" },
  null,
  ["array"],
];

function localeUrl(base, lang, versions) {
  const path = lang === "pseudo" ? "/_pseudo/pseudo.json" : `/${lang}.json`;
  const version = versions && versions[lang];
  const url = base + path;
  if (!version) return url;
  return `${url}${url.includes("?") ? "&" : "?"}v=${encodeURIComponent(version)}`;
}

function genFlow(r) {
  const base = r.pick(BASES);
  const versions = r.pick(VERSION_SETS);
  const routes = {};
  const held = [];
  for (const lang of FILE_LANGS) {
    const url = localeUrl(base, lang, versions);
    const outcome = r.pick(OUTCOMES);
    if (outcome === "ok" || outcome === "hold") routes[url] = { status: 200, body: BODIES[lang] };
    if (outcome === "404") routes[url] = { status: 404, body: "no" };
    // A bad status is a failed load even when the body is a table that would have worked.
    if (outcome === "404 with a table") routes[url] = { status: 404, body: BODIES[lang] };
    if (outcome === "500 with a table") routes[url] = { status: 500, body: BODIES[lang] };
    if (outcome === "invalid") routes[url] = { status: 200, body: "{oops" };
    if (outcome === "null") routes[url] = { status: 200, body: "null" };
    if (outcome === "array") routes[url] = { status: 200, body: `["a","b"]` };
    if (outcome === "fail") routes[url] = { fail: true };
    if (outcome === "hold") {
      routes[url].hold = true;
      held.push(url);
    }
  }
  const hints = {
    query: r.pick([null, null, "zh-TW", "en", "pseudo"]),
    stored: r.pick([null, null, "zh-CN"]),
    global: r.pick([null, null, "zh-TW"]),
    navigator: r.pick([null, "zh-CN", "en-US", "fr", "zh-HK"]),
  };
  const nodes = [
    { "data-i18n": r.pick(["hello", "same", "only_en", "nested.a"]) },
    { "data-i18n-html": "hello", "data-i18n": "nested.a" },
    { "data-i18n-title": "hello", "data-i18n-aria-label": "same", "data-i18n-value": "only_en" },
  ];
  const steps = [];
  if (r.chance(0.8)) {
    const init = { op: "init", translate: r.chance(0.8) };
    const lang = r.pick(INIT_LANGS);
    if (lang !== undefined) init.lang = lang;
    // An empty base is the same as none: the script tests the option for truth.
    if (r.chance(0.9)) init.base = r.pick([base, base, base, base, ""]);
    steps.push(init);
  }
  const length = r.int(2, 9);
  for (let i = 0; i < length; i += 1) {
    const kind = r.pick([
      "t", "t", "t", "switch", "switch", "switch", "load", "ensure", "translate", "set_lang",
      "register", "release", "release", "init",
    ]);
    if (kind === "t") steps.push({ op: "t", key: r.pick(T_KEYS) });
    else if (kind === "switch") steps.push({ op: "switch", value: r.pick(SWITCH_VALUES) });
    else if (kind === "load") steps.push({ op: "load", lang: r.pick(LOAD_LANGS) });
    else if (kind === "ensure") steps.push({ op: "ensure" });
    else if (kind === "translate") steps.push({ op: "translate" });
    else if (kind === "set_lang") steps.push({ op: "set_lang", lang: r.pick(SET_LANGS) });
    else if (kind === "register") {
      steps.push({ op: "register", lang: r.pick(REG_LANGS), data: r.pick(REGISTER_DATA) });
    } else if (kind === "release" && held.length > 0) {
      steps.push({ op: "release", url: r.pick(held) });
    } else if (kind === "init") {
      const init = { op: "init", translate: true, base };
      const lang = r.pick(INIT_LANGS);
      if (lang !== undefined) init.lang = lang;
      steps.push(init);
    }
  }
  for (const url of held) steps.push({ op: "release", url });
  steps.push({ op: "t", key: "hello" });
  steps.push({ op: "translate" });
  return { versions, hints, nodes, routes, steps, record: "all" };
}

// A few flows written by hand, each for one rule that a random run might not reach.
function fixedFlows() {
  const base = "/static/locales";
  const versions = { "zh-CN": "v1", "zh-TW": "v2" };
  const en = `${base}/en.json`;
  const cn = `${base}/zh-CN.json?v=v1`;
  const tw = `${base}/zh-TW.json?v=v2`;
  const answers = (extra = {}) => ({
    [en]: { status: 200, body: BODIES.en },
    [cn]: { status: 200, body: BODIES["zh-CN"] },
    [tw]: { status: 200, body: BODIES["zh-TW"] },
    ...extra,
  });
  const nodes = [
    { "data-i18n": "hello" },
    { "data-i18n-title": "hello", "data-i18n-value": "only_en" },
  ];
  const flow = (name, routes, steps, hints = {}) => ({
    name,
    versions,
    hints,
    nodes,
    routes,
    steps,
    record: "all",
  });
  const hold = (url) => ({ ...answers()[url], hold: true });
  return [
    flow("two loads of one language share one request, a third asks again", {
      ...answers(),
      [cn]: hold(cn),
    }, [
      { op: "init", lang: "en", base, translate: true },
      { op: "load", lang: "zh-CN" },
      { op: "load", lang: "ZH-cn" },
      { op: "release", url: cn },
      { op: "load", lang: "zh-CN" },
    ]),
    flow("a failed English load is never tried again", {
      ...answers(),
      [en]: { status: 500, body: "no" },
    }, [
      { op: "init", lang: "zh-CN", base, translate: true },
      { op: "t", key: "only_en" },
      { op: "ensure" },
      { op: "t", key: "only_en" },
      { op: "load", lang: "en" },
      { op: "ensure" },
    ]),
    flow("a missing key on an English page fetches nothing", answers(), [
      { op: "init", lang: "en", base, translate: true },
      { op: "t", key: "missing" },
      { op: "t", key: "hello" },
    ]),
    flow("a missing key on another language fetches English once", {
      ...answers(),
      [en]: hold(en),
    }, [
      { op: "init", lang: "zh-CN", base, translate: true },
      { op: "t", key: "only_en" },
      { op: "t", key: "only_en" },
      { op: "release", url: en },
      { op: "t", key: "only_en" },
    ]),
    flow("the second switch wins when the first file is slow", {
      ...answers(),
      [cn]: hold(cn),
    }, [
      { op: "init", lang: "en", base, translate: true },
      { op: "switch", value: "zh-CN" },
      { op: "switch", value: "zh-TW" },
      { op: "release", url: cn },
    ]),
    flow("a switch that waits for English is overtaken by the next one", {
      ...answers(),
      [en]: hold(en),
    }, [
      { op: "init", lang: "en", base, translate: true },
      { op: "register", lang: "zh-CN", data: { hello: "x" } },
      { op: "switch", value: "zh-CN" },
      { op: "switch", value: "zh-CN" },
      { op: "release", url: en },
    ]),
    flow("a bad status is a failed load even when the body is a table", {
      ...answers(),
      [en]: { status: 404, body: BODIES.en },
      [cn]: { status: 500, body: BODIES["zh-CN"] },
    }, [
      { op: "init", lang: "zh-CN", base, translate: true },
      { op: "t", key: "hello" },
      { op: "load", lang: "en" },
      { op: "load", lang: "zh-CN" },
      { op: "switch", value: "zh-CN" },
    ]),
    flow("an empty base url is no base url", answers(), [
      { op: "init", lang: "zh-CN", base: "", translate: true },
      { op: "t", key: "only_en" },
      { op: "load", lang: "zh-CN" },
      { op: "ensure" },
      { op: "init", lang: "zh-TW", base, translate: true },
      { op: "init", lang: "en", base: "", translate: true },
      { op: "load", lang: "zh-CN" },
    ]),
    flow("auto switch reads the language of the address", answers(), [
      { op: "init", lang: "en", base, translate: true },
      { op: "switch", value: "auto" },
    ], { query: "zh-TW", navigator: "zh-CN" }),
    flow("a switch with failing files still applies what the page has", {
      ...answers(),
      [cn]: { fail: true },
      [en]: { status: 404, body: "no" },
    }, [
      { op: "register", lang: "en", data: { hello: "Hello" } },
      { op: "init", lang: "en", base, translate: true },
      { op: "switch", value: "zh-CN" },
      { op: "t", key: "hello" },
    ]),
    flow("a table registered by the server spares the request", answers(), [
      { op: "register", lang: "zh-CN", data: { hello: "inline" } },
      { op: "init", lang: "zh-CN", base, translate: true },
      { op: "t", key: "hello" },
    ]),
    flow("init without a base url fetches nothing and still sets the language", answers(), [
      { op: "init", lang: "zh-TW", translate: true },
      { op: "t", key: "hello" },
      { op: "load", lang: "zh-TW" },
      { op: "ensure" },
    ]),
  ];
}

// ---- record --------------------------------------------------------------------------------

async function recordAll(specs) {
  const out = [];
  for (const spec of specs) {
    out.push({ ...spec, trace: await record(spec) });
  }
  return out;
}

const r = rng(20260302);
const tableSpecs = [];
for (let i = 0; i < 260; i += 1) tableSpecs.push({ name: `tables ${i}`, ...genTables(r) });
const flowSpecs = [...fixedFlows()];
for (let i = 0; i < 260; i += 1) flowSpecs.push({ name: `flow ${i}`, ...genFlow(r) });

const tables = await recordAll(tableSpecs);
const flows = await recordAll(flowSpecs);

writeVectors("ui_i18n_runtime", {
  source: "static/js/i18n.js runtime; settings-manager.js _handleLanguageSelectChange",
  initial_text: INITIAL_TEXT,
  initial_html: INITIAL_HTML,
  tables,
  flows,
});
