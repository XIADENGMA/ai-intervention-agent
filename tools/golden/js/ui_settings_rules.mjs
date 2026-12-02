// Records the rules of the settings of the page: how a Bark option is read, how the settings are
// loaded and merged, what is stored and what is sent, and the rules of the reply settings.
//
//     node tools/golden/js/ui_settings_rules.mjs
//
// Writes contract/vectors/ui_settings_rules.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_settings_rules.rs.
//
// The recorder runs the real `settings-manager.js` in a Node `vm` context against a small fake page:
// a `fetch` that answers from a script, a `localStorage` that can fail, a `t` that writes down the
// key and the arguments, a `showStatus` that keeps what it is told, a `notificationManager` that
// keeps what it is given, and a tree of fake elements for the two prompt lists.
//
// Sections:
//
// * `options`, `constants`, `defaults`: the table of Bark options, the limits and the defaults.
// * `readers`: every Bark reader on every kind of value.
// * `urls`: `_barkUrlOrDefault` and `_barkUrlTemplateOrDefault`.
// * `options_from`: `_barkOptionsFrom` with both spellings, `_barkOptionsForTest` with the settings.
// * `load`: `loadSettings` with every kind of answer from the server and of copy in the browser.
// * `apply`, `body`, `sync`: `applySettings`, the body of the save and its outcome.
// * `reset`: `resetSettings`, with and without a confirmation.
// * `test_bark`: `testBarkNotification`.
// * `events`: the `change` handler of the page, which decides what is stored for each box.
// * `prompt_readers`, `prompt_limits`, `countdown`: the readers of the reply settings and the
//   countdown rule. `countdown_box`, `mode_box`: what those two boxes show once they are left.
// * `feedback_load`, `feedback_save`, `feedback_reset`: the reply settings against the server.
// * `lists`: scripts over the two lists of rows (add, type, move, remove).

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { enc, PAGE_JS, rng, TRICKY_CHARS, unique, writeVectors } from "./_ui.mjs";

const SETTINGS = path.join(PAGE_JS, "settings-manager.js");
const source = fs.readFileSync(SETTINGS, "utf8");
const KEY = "ai-intervention-agent-settings";

// The `t` of the recorder: `key{name=value,...}` with the names in order.
const say = (key, params) =>
  key +
  (params !== null && typeof params === "object"
    ? `{${Object.keys(params)
        .sort()
        .map((name) => `${name}=${String(params[name])}`)
        .join(",")}}`
    : "");

class Element {
  constructor(tag, world) {
    this.tag = tag;
    this.world = world;
    this.children = [];
    this.parentNode = null;
    this.attrs = new Map();
    this.listeners = new Map();
    this.className = "";
    this.textContent = "";
    this.stored = "";
    this.writes = 0;
    this.hidden = false;
    this.disabled = false;
    this.checked = false;
  }

  // A write is counted. The page rewrites a box only when its text differs, so that a caret
  // does not jump, and the count is how a recording shows that.
  get value() {
    return this.stored;
  }

  set value(next) {
    this.stored = next;
    this.writes += 1;
  }

  get firstChild() {
    return this.children.length > 0 ? this.children[0] : null;
  }

  get nextSibling() {
    if (this.parentNode === null) return null;
    const siblings = this.parentNode.children;
    const at = siblings.indexOf(this);
    return at >= 0 && at + 1 < siblings.length ? siblings[at + 1] : null;
  }

  setAttribute(name, value) {
    this.attrs.set(name, String(value));
  }

  getAttribute(name) {
    return this.attrs.has(name) ? this.attrs.get(name) : null;
  }

  removeAttribute(name) {
    this.attrs.delete(name);
  }

  appendChild(child) {
    if (child.parentNode !== null) child.parentNode.removeChild(child);
    child.parentNode = this;
    this.children.push(child);
    return child;
  }

  removeChild(child) {
    const at = this.children.indexOf(child);
    if (at < 0) throw new Error("not a child");
    this.children.splice(at, 1);
    child.parentNode = null;
    return child;
  }

  insertBefore(child, reference) {
    if (child.parentNode !== null) child.parentNode.removeChild(child);
    child.parentNode = this;
    if (reference === null) this.children.push(child);
    else this.children.splice(this.children.indexOf(reference), 0, child);
    return child;
  }

  addEventListener(type, listener) {
    if (!this.listeners.has(type)) this.listeners.set(type, []);
    this.listeners.get(type).push(listener);
  }

  fire(type) {
    for (const listener of this.listeners.get(type) ?? []) listener({ target: this });
  }

  focus() {
    this.world.focused.push(this);
  }
}

function makeWorld() {
  const world = {
    storage: new Map(),
    getThrows: false,
    plan: [],
    fetches: [],
    statuses: [],
    updates: [],
    saved: [],
    focused: [],
    confirmed: [],
    confirm: true,
    elements: new Map(),
    documentHandlers: new Map(),
  };
  const sandbox = {
    console: { debug() {}, log() {}, warn() {}, error() {} },
    t: say,
    showStatus: (message, level) => world.statuses.push([enc(message), level]),
    notificationManager: {
      updateConfig: (config) => world.updates.push(enc(config)),
      clearCustomSound() {},
    },
    localStorage: {
      getItem(key) {
        if (world.getThrows) throw new Error("storage denied");
        return world.storage.has(key) ? world.storage.get(key) : null;
      },
      setItem(key, value) {
        world.saved.push(String(value));
        world.storage.set(key, String(value));
      },
    },
    // An answer comes from the plan. With no plan the server says yes, so that a box that is saved
    // as a side effect does not add a message that the case is not about.
    fetch: async (url, init) => {
      const entry = world.plan.length > 0 ? world.plan.shift() : { kind: "ok", body: { status: "success" } };
      world.fetches.push({ url, method: init && init.method ? init.method : "GET", body: init && init.body !== undefined ? init.body : null });
      if (entry.kind === "throws") throw new Error(entry.message ?? "network down");
      return {
        ok: entry.kind !== "not_ok",
        status: entry.kind === "not_ok" ? 500 : 200,
        json: async () => {
          if (entry.kind === "bad_json") throw new SyntaxError("bad json");
          return entry.body === undefined ? undefined : JSON.parse(JSON.stringify(entry.body));
        },
      };
    },
    setTimeout: () => 1,
    clearTimeout() {},
    module: { exports: {} },
    document: {
      hidden: false,
      getElementById: (id) => world.elements.get(id) ?? null,
      querySelector: () => null,
      createElement: (tag) => new Element(tag, world),
      createElementNS: (_namespace, tag) => new Element(tag, world),
      addEventListener: (type, listener) => {
        if (!world.documentHandlers.has(type)) world.documentHandlers.set(type, []);
        world.documentHandlers.get(type).push(listener);
      },
    },
    addEventListener() {},
    confirm: (message) => {
      world.confirmed.push(message);
      return world.confirm;
    },
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  const context = vm.createContext(sandbox);
  vm.runInContext(source, context, { filename: SETTINGS });
  return { world, sandbox, exports: sandbox.module.exports };
}

const { world, sandbox, exports: page } = makeWorld();
const r = rng(0x5e7a11);
const data = { recorded_by: "tools/golden/js/ui_settings_rules.mjs", node: process.version };
const flush = () => new Promise((resolve) => setImmediate(resolve));

function reset() {
  world.storage.clear();
  world.getThrows = false;
  world.plan.length = 0;
  world.fetches.length = 0;
  world.statuses.length = 0;
  world.updates.length = 0;
  world.saved.length = 0;
  world.focused.length = 0;
  world.confirmed.length = 0;
  world.confirm = true;
  world.elements.clear();
  world.documentHandlers.clear();
}

const manager = () => new page.SettingsManager();

// --- the table, the limits, the defaults

data.options = page.BARK_OPTIONS.map((option) => ({
  key: option.key,
  server: option.server,
  id: option.id,
  flag: option.flag,
  send_on_test: option.sendOnTest,
  invalid: typeof option.invalid === "function" ? option.invalid() : null,
}));
data.constants = {
  levels: page.BARK_LEVELS,
  archive_modes: page.BARK_ARCHIVE_MODES,
  volume_min: page.BARK_VOLUME_MIN,
  volume_max: page.BARK_VOLUME_MAX,
  volume_default: page.BARK_VOLUME_DEFAULT,
  ttl_max: page.BARK_TTL_MAX,
  line_max: page.BARK_LINE_MAX,
  image_max: page.BARK_IMAGE_MAX,
  resubmit_modes: page.RESUBMIT_MODES,
  followups_max: page.RESUBMIT_FOLLOWUPS_MAX,
  presets_max: page.SUFFIX_PRESETS_MAX,
  text_max: page.PROMPT_TEXT_MAX,
  phase_max: page.PRESET_PHASE_MAX,
  label_max: page.PRESET_LABEL_MAX,
  lists: Object.fromEntries(
    Object.entries(page.PROMPT_LISTS).map(([name, spec]) => [name, { key: spec.key, max: spec.max, first: spec.first, ids: spec.ids }]),
  ),
  storage_key: manager().storageKey,
};
data.defaults = enc(manager().defaultSettings);

// --- the values that the readers see

const SPACE_CHARS = ["\t", "\n", "\u000b", "\u000c", "\r", "\u001c", "\u001d", "\u001e", "\u001f", " ", "\u0085", "\u00a0", "\u1680", "\u2000", "\u2005", "\u200a", "\u2028", "\u2029", "\u202f", "\u205f", "\u3000"];
const OTHER_CHARS = ["\ufeff", "\u180e", "\u200b", "\u2060", "\u0000", "\u0001", "\u0008", "\u000e", "\u001b", "\u007f", "\u0080", "\u0084", "\u0086", "\u009f", "\u00ad", "\u200e", "\u2028x", "\u00e9", "😀"];
const AROUND = [...SPACE_CHARS, ...OTHER_CHARS];

const hand = [
  "", " ", "  ", "default", "Default", "DEFAULT", "active", "ACTIVE", "timeSensitive", "timesensitive", "TIMESENSITIVE", "passive", "Passive", "critical", "Critical", "CRITICAL",
  " critical ", "\tcritical\n", "crit", "criticals", "critical critical", "ｃritical", "cr\u0131tical", "\u0130nactive", "x",
  "always", "Always", "never", "NEVER", "true", "TRUE", "True", "yes", "YES", "Y", "y", "on", "ON", "On", "1", "0", "false", "FALSE", "no", "No", "N", "n", "off", "Off", "maybe", "2", "-1", " off ", "tRuE ", "enabled", "disabled", "t", "f",
  "5", "10", "11", "-1", "+5", "5.", "5.0", ".5", "-.5", "+.5e1", "1e1", "1E1", "1e+1", "1e-1", "1e", "e1", ".", "-", "+", "0x10", "0b1", "1_0", "１２", "١٢", "5 5", "5,5", "Infinity", "-Infinity", "NaN", "00012", "10.9999", "10.0000001",
  "-0", "+0", "0.0", "99999999999999999999", "1e400", "-1e400", "31536000", "31536001", "31536000.9", "1e10", "0.9", "-0.9", "9007199254740993", " 7 ", "\t7\n", "\u00a07\u00a0", "7\u0000", "\ufeff7", "7\ufeff", "1.5e", "1.5e+", "1.5e+2", "1.5E-2", "-.5e-3", "+-5", "5-", "++5", "0.1e1", "0e0", "0e5", "5e0",
  "alarm", "alarm.caf", "Alarm.CAF", "a", "A", "a-b_c.d", "a".repeat(64), "a".repeat(65), "_a", ".a", "-a", "a b", "a/b", "é", "a\n", "a\u0000", "ａ", "1".repeat(64), "a.".repeat(32), "z".repeat(63) + "é", "0a", "9",
  "http://a", "https://a.b/c.png", "HTTP://X", "Https://x", "httpſ://a.b/c", "httpS://a", "https://ſ", "ftp://x", "http:/x", "http//x", "http://", "https://", "https://a b", "https://a\tb", "https://a\u3000b", "https://a\ufeffb", "https://a\u00a0b", "https://a\u200bb",
  `https://${"x".repeat(2040)}`, `https://${"x".repeat(2041)}`, `https://${"😀".repeat(2040)}`, `https://${"😀".repeat(2041)}`, " https://a.b ", "\u00a0https://a.b\u00a0", "https://a.b/\u0000", "https://a.b?q=1#f", "http://[::1]:8080/x", "https:///x", "https://a.b/ü", "ＨＴＴＰ://x", "https://\u0085x",
  "a  b", "a\tb\nc", "a\u0085b", "a\u2028b", "\u0001a\u007fb", "a\u0000b", "a\u0080b\u009fc", "a".repeat(99), "a".repeat(100), "a".repeat(101), `${"a".repeat(99)} b`, `${"a".repeat(98)}  b`, `${"a".repeat(99)}\u3000b`, `${"a".repeat(100)}  `,
  "😀".repeat(100), "😀".repeat(101), `${"a".repeat(99)}😀`, `${"a".repeat(100)}😀`, `${"a".repeat(98)} 😀😀`, "e\u0301".repeat(60), "中文 测试  文本", "x\u00ady", "x\u200by",
  // A control character before the cut does not count towards the 100.
  `${"a".repeat(99)}\u0007bcd`, `${"a".repeat(98)}\u0007\u0007bcd`, `${"a".repeat(95)}\u0001\u0002\u0003\u0004\u0005 xyz`, `${"a".repeat(100)}\u0007b`, `\u0007${"a".repeat(100)}b`,
];
const wrapped = [];
for (const core of ["critical", "always", "5", "alarm.caf", "https://a.b/c", "a b", "x", "7"]) {
  for (const c of AROUND) wrapped.push(`${c}${core}`, `${core}${c}`, `${c}${core}${c}`);
}
for (const c of AROUND) wrapped.push(`a${c}b`, `a${c}${c}b`, `a${c} b`, c, `${c}${c}`, `https://a${c}b`);
const randomText = (rand, max) => {
  const length = rand.int(0, max);
  let out = "";
  for (let i = 0; i < length; i += 1) out += rand.pick(rand.chance(0.5) ? TRICKY_CHARS : [..."abcdefghij0123456789 ._-:/"]);
  return out;
};
const randoms = Array.from({ length: 160 }, () => randomText(r, 30));
const NUMBERS = [0, -0, 1, -1, 5, 10, 11, 100, 0.5, -0.5, 1.5, 9.99, 10.5, 1e21, 1e-7, 123456789012, 31536000, 31536001, 31535999.9, 2 ** 53, -(2 ** 53), NaN, Infinity, -Infinity, 1e308, 5e-324, 7, 3, 4.9999999, -4.9999999];
const OTHERS = [true, false, null, undefined, [], [1], ["a"], [[]], ["critical"], {}, { a: 1 }];
const VALUES = unique([...hand, ...wrapped, ...randoms, ...NUMBERS, ...OTHERS], (v) => (typeof v === "number" ? `n${Object.is(v, -0) ? "-0" : v}` : JSON.stringify(v) ?? "undefined"));

// --- every Bark reader on every value

data.readers = VALUES.map((value) => {
  const outs = {};
  for (const option of page.BARK_OPTIONS) outs[option.key] = enc(option.read(value));
  return { input: enc(value), outs };
});

// --- every code point, through every kind of reader
//
// The white space and the control set of the readers are not those of JavaScript, and a list of
// odd characters shows only the ones that someone thought of. So every code point of the basic
// plane, and every 61st one above it, goes into a short text at a chosen place of each kind of
// reader. A probe is a reader, the text before the character and the text after it. The answers
// of all the probes for one code point are a class, with the character written as `{c}` in the
// answers. The code points are kept as runs of one class, in the order of the sample.
const PROBES = [
  // The line reader: white space folds, a control character goes.
  ["barkGroup", "a", "b"], ["barkGroup", "", "a"], ["barkGroup", "a", ""], ["barkGroup", "a ", "b"], ["barkGroup", "a", " b"], ["barkGroup", "a ", " b"],
  // The choice, the archive word and the flag strip the edges and fold the case.
  ["barkLevel", "", "critical"], ["barkLevel", "critical", ""], ["barkLevel", " ", "critical"], ["barkLevel", "critical", " "], ["barkLevel", "cr", "tical"],
  ["barkIsArchive", "", "always"], ["barkIsArchive", "always", ""], ["barkIsArchive", "alw", "ys"], ["barkIsArchive", "", "yes"],
  ["barkCall", "", "yes"], ["barkCall", "yes", ""], ["barkCall", "tru", ""], ["barkCall", "", "1"],
  // The numbers: the edges, and one place inside.
  ["barkVolume", "", "7"], ["barkVolume", "7", ""], ["barkVolume", "7", "7"], ["barkVolume", "", "e1"],
  ["barkTtl", "", "60"], ["barkTtl", "60", ""], ["barkTtl", "6", "0"],
  // The sound: the edges, the first place and the inside.
  ["barkSound", "", "a"], ["barkSound", "a", ""], ["barkSound", "a", "b"],
  // The address: the edges, the inside, the end, and each place of the scheme.
  ["barkImage", "", "https://a.b"], ["barkImage", "https://a.b", ""], ["barkImage", "https://a", "b"], ["barkImage", "https://a.b/", ""],
  ["barkImage", "", "ttps://a.b"], ["barkImage", "h", "tps://a.b"], ["barkImage", "ht", "ps://a.b"], ["barkImage", "htt", "s://a.b"], ["barkImage", "http", "://a.b"], ["barkImage", "https", "://a.b"],
];
const CODE_POINT_STEP = 61;
{
  const options = new Map(page.BARK_OPTIONS.map((option) => [option.key, option]));
  const classes = [];
  const known = new Map();
  const runs = [];
  for (let code = 0; code <= 0x10ffff; code += code < 0x10000 ? 1 : CODE_POINT_STEP) {
    if (code >= 0xd800 && code <= 0xdfff) continue;
    const c = String.fromCodePoint(code);
    const answers = PROBES.map(([key, before, after]) => {
      const out = options.get(key).read(`${before}${c}${after}`);
      return enc(typeof out === "string" ? out.split(c).join("{c}") : out);
    });
    const signature = JSON.stringify(answers);
    if (!known.has(signature)) {
      known.set(signature, classes.length);
      classes.push(answers);
    }
    const index = known.get(signature);
    const last = runs[runs.length - 1];
    if (last !== undefined && last[2] === index) last[1] = code;
    else runs.push([code, code, index]);
  }
  data.code_points = { step: CODE_POINT_STEP, probes: PROBES, classes, runs };
}

// --- the Push URL and the link template

const URL_VALUES = unique(
  [
    "", " ", "  ", "\t", "https://example.com/push", " https://example.com/push ", "\u00a0https://x\u00a0", "\ufeffhttps://x", "https://x\ufeff", "\u0085https://x", "https://x\u0085", "\u2028", "\u3000x\u3000", "\u200b", "\u180e",
    "{base_url}/?task_id={task_id}", " {base_url}/x ", "x", 0, 1, NaN, true, false, null, undefined, [], ["x"], {}, "0", "false",
    ...Array.from({ length: 30 }, () => randomText(r, 14)),
  ],
  (v) => (typeof v === "number" ? `n${v}` : JSON.stringify(v) ?? "undefined"),
);
data.urls = URL_VALUES.map((value) => {
  const m = manager();
  return { input: enc(value), url: enc(m._barkUrlOrDefault(value)), template: enc(m._barkUrlTemplateOrDefault(value)) };
});

// --- _barkOptionsFrom and _barkOptionsForTest

const SOURCE_VALUES = unique(
  [...hand.filter((_, i) => i % 5 === 0), ...NUMBERS.filter((n) => Number.isFinite(n) && !Object.is(n, -0)), true, false, null, [], ["a"], {}],
  (v) => JSON.stringify(v),
);
data.options_from = [];
{
  const sources = [null, undefined, 0, "", "x", "bark_level", 5, true, false, [], [1], {}];
  for (const source of sources) for (const name of ["key", "server"]) data.options_from.push({ name, source: enc(source), out: enc(manager()._barkOptionsFrom(source, name)) });
  for (let i = 0; i < 260; i += 1) {
    const source = {};
    for (const option of page.BARK_OPTIONS) {
      if (r.chance(0.6)) source[option.key] = r.pick(SOURCE_VALUES);
      if (r.chance(0.6)) source[option.server] = r.pick(SOURCE_VALUES);
    }
    for (const name of ["key", "server"]) data.options_from.push({ name, source: enc(source), out: enc(manager()._barkOptionsFrom(source, name)) });
  }
}

// --- loadSettings

// A server answer for `fetch`: `ok` (with a body), `not_ok`, `throws` or `bad_json`.
const okBody = (config) => ({ kind: "ok", body: { status: "success", config } });
const FLAGS = ["enabled", "web_enabled", "auto_request_permission", "sound_enabled", "sound_mute", "mobile_optimized", "mobile_vibrate", "bark_enabled"];
const PAGE_FLAGS = ["enabled", "webEnabled", "autoRequestPermission", "soundEnabled", "soundMute", "mobileOptimized", "mobileVibrate", "barkEnabled"];
const STRING_FIELDS = [["bark_device_key", "barkDeviceKey"], ["bark_icon", "barkIcon"], ["bark_action", "barkAction"]];
const TEXTS = ["", "k", "device key 1", "  padded  ", "https://icon/x.png", "none", "url", "中文", "😀"];
const VOLUMES = [0, 1, 33, 50, 80, 100, 0.5, -5, 1000, 150, 79.5];
const URLISH = ["", " ", "https://own.example/push", "  https://own.example/push  ", "x", "\u00a0", 5, true, null, ["u"], {}, "{base_url}/x?t={task_id}", " {base_url}/y "];

function randomConfig(rand, spelling) {
  const names = spelling === "server" ? FLAGS : PAGE_FLAGS;
  const config = {};
  for (const name of names) {
    const roll = rand.next();
    if (roll < 0.55) config[name] = rand.chance(0.5);
    else if (roll < 0.65 && spelling === "server") config[name] = null;
  }
  const volume = spelling === "server" ? "sound_volume" : "soundVolume";
  const vroll = rand.next();
  if (vroll < 0.6) config[volume] = rand.pick(VOLUMES);
  else if (vroll < 0.7 && spelling === "server") config[volume] = null;
  for (const [server, pageName] of STRING_FIELDS) {
    const name = spelling === "server" ? server : pageName;
    const sroll = rand.next();
    if (sroll < 0.6) config[name] = rand.pick(TEXTS);
    else if (sroll < 0.7 && spelling === "server") config[name] = null;
  }
  if (rand.chance(0.6)) config[spelling === "server" ? "bark_url" : "barkUrl"] = rand.pick(URLISH);
  if (rand.chance(0.6)) config[spelling === "server" ? "bark_url_template" : "barkUrlTemplate"] = rand.pick(URLISH);
  for (const option of page.BARK_OPTIONS) {
    if (rand.chance(0.55)) config[spelling === "server" ? option.server : option.key] = rand.pick(SOURCE_VALUES);
  }
  return config;
}

async function loadWith({ server, stored, getThrows = false }) {
  reset();
  if (server !== undefined) world.plan.push(server);
  if (stored !== undefined) world.storage.set(KEY, stored);
  world.getThrows = getThrows;
  const m = manager();
  const settings = await m.loadSettings();
  return { settings, fetches: world.fetches.length };
}

const KNOWN = Object.keys(manager().defaultSettings);
data.known_keys = KNOWN;

const SERVERS = [
  { kind: "not_ok" }, { kind: "throws" }, { kind: "bad_json" },
  { kind: "ok", body: { status: "error", message: "no" } }, { kind: "ok", body: { status: "success" } }, { kind: "ok", body: { status: "success", config: null } },
  { kind: "ok", body: null }, { kind: "ok", body: [] }, { kind: "ok", body: "success" }, { kind: "ok", body: { status: "SUCCESS", config: {} } },
  okBody({}), okBody(false), okBody(0), okBody(""), okBody("x"), okBody([]), okBody([1, 2]), okBody(5), okBody(true),
  okBody({ enabled: false, web_enabled: false, sound_volume: 0, bark_enabled: true, bark_device_key: "abc", bark_action: "url" }),
  okBody({ bark_url: "   ", bark_url_template: "\t" }),
  okBody({ bark_url: "  https://own/push ", bark_url_template: " {base_url}/z " }),
  okBody({ enabled: null, web_enabled: null, sound_volume: null, bark_url: null, bark_device_key: null, bark_icon: null, bark_action: null, bark_url_template: null }),
  okBody({ sound_volume: 0 }), okBody({ sound_mute: true, sound_enabled: false }),
  okBody({ bark_level: "CRITICAL", bark_volume: "11", bark_sound: "bad sound", bark_call: "yes", bark_group: "  g  r ", bark_is_archive: true, bark_ttl: "1e3", bark_subtitle: "s\u0000", bark_image: "ftp://x", bark_markdown: 1, bark_retract: "on" }),
  okBody({ bark_level: "nonsense", bark_volume: "abc", bark_is_archive: "maybe", bark_ttl: -5, bark_image: "https://ok/x.png", bark_sound: "ok.caf" }),
  okBody({ barkLevel: "critical", barkVolume: 9 }),
];
const randomServers = Array.from({ length: 140 }, () => okBody(randomConfig(r, "server")));
const STORED = [
  undefined, "", " ", "{", "undefined", "null", "true", "5", '"text"', "[]", "[1,2]", "{}", "{'a':1}", '{"enabled":false}', '{"__proto__":{"enabled":false}}', '{"enabled":false,"legacy":{"x":1},"zzz":5}',
  '{"barkUrl":"   ","barkUrlTemplate":""}', '{"barkUrl":null,"barkUrlTemplate":7}', '{"soundVolume":0}', '{"soundVolume":55,"soundMute":true}',
  '{"barkLevel":"Critical","barkVolume":"12","barkSound":"x y","barkCall":"true","barkGroup":" a  b ","barkIsArchive":"No","barkTtl":"9.9","barkSubtitle":"","barkImage":"http://i/x","barkMarkdown":0,"barkRetract":"1"}',
  '{"bark_level":"critical"}',
];
const randomStored = Array.from({ length: 140 }, () => JSON.stringify(randomConfig(r, "page")));
data.load = [];
for (const server of [...SERVERS, ...randomServers]) {
  const stored = r.chance(0.3) ? r.pick(randomStored) : undefined;
  const result = await loadWith({ server, stored });
  data.load.push({ server: enc(server), stored: enc(stored), get_throws: false, settings: enc(result.settings), fetches: result.fetches });
}
for (const stored of [...STORED, ...randomStored]) {
  const server = r.pick([{ kind: "not_ok" }, { kind: "throws" }, { kind: "ok", body: { status: "error" } }]);
  const result = await loadWith({ server, stored });
  data.load.push({ server: enc(server), stored: enc(stored), get_throws: false, settings: enc(result.settings), fetches: result.fetches });
}
for (const stored of [undefined, '{"enabled":false}']) {
  const result = await loadWith({ server: { kind: "throws" }, stored, getThrows: true });
  data.load.push({ server: enc({ kind: "throws" }), stored: enc(stored), get_throws: true, settings: enc(result.settings), fetches: result.fetches });
}

// A settings object as the page holds it: the stored text of a case, read the way the page reads it.
async function settingsFrom(stored) {
  const { settings } = await loadWith({ server: { kind: "not_ok" }, stored });
  return settings;
}

const SETTINGS_TEXTS = unique([...STORED.filter((s) => s !== undefined), ...randomStored.slice(0, 80)], (s) => s);
const SETTINGS_CASES = [];
for (const stored of SETTINGS_TEXTS) SETTINGS_CASES.push({ stored, settings: await settingsFrom(stored) });
for (const extra of [
  { barkEnabled: true, barkDeviceKey: "k", barkUrl: "", barkUrlTemplate: "" },
  { barkEnabled: true, barkDeviceKey: "", barkUrl: "https://own/push" },
  { barkEnabled: false, barkDeviceKey: "k" },
  { barkEnabled: true, barkDeviceKey: "k", barkLevel: "critical", barkVolume: 9, barkSound: "alarm.caf", barkCall: true, barkGroup: "g", barkIsArchive: "always", barkTtl: 60, barkSubtitle: "sub", barkImage: "https://i/x.png", barkMarkdown: true, barkRetract: true },
  { barkEnabled: true, barkDeviceKey: "k", barkLevel: "passive", barkRetract: true, barkMarkdown: false },
  { soundVolume: 0 }, { soundVolume: 100 }, { soundVolume: 33 }, { soundVolume: 0.5 }, { soundVolume: -5 }, { soundVolume: 1000 },
  { enabled: false, webEnabled: false, autoRequestPermission: false, soundEnabled: false, soundMute: true, mobileOptimized: false, mobileVibrate: false },
]) {
  const stored = JSON.stringify(extra);
  SETTINGS_CASES.push({ stored, settings: await settingsFrom(stored) });
}

// --- applySettings

data.apply = [];
for (const entry of SETTINGS_CASES) {
  reset();
  world.storage.set(KEY, entry.stored);
  const m = manager();
  m.settings = await m.loadSettings();
  world.updates.length = 0;
  m.applySettings({ syncBackend: false });
  data.apply.push({ stored: enc(entry.stored), config: world.updates[0] });
}

// --- the body of a save, and what the page says about the outcome

const POST_PLANS = [
  { kind: "ok", body: { status: "success" } },
  { kind: "ok", body: { status: "success", persisted: true } },
  { kind: "ok", body: { status: "success", persisted: false } },
  { kind: "ok", body: { status: "success", persisted: null } },
  { kind: "ok", body: { status: "success", persisted: 0 } },
  { kind: "ok", body: { status: "error", message: "refused" } },
  { kind: "ok", body: { status: "error" } },
  { kind: "ok", body: {} },
  { kind: "not_ok", body: { status: "success" } },
  { kind: "not_ok", body: { status: "error", message: "bad" } },
  { kind: "throws" },
  { kind: "bad_json" },
  { kind: "ok", body: null },
];
data.body = [];
data.sync = [];
for (const entry of SETTINGS_CASES) {
  reset();
  world.storage.set(KEY, entry.stored);
  const m = manager();
  m.settings = await m.loadSettings();
  world.fetches.length = 0;
  await m._postNotificationConfigToBackend({ ...m.settings });
  data.body.push({ stored: enc(entry.stored), body: world.fetches[0].body === null ? null : enc(JSON.parse(world.fetches[0].body)), text: world.fetches[0].body });
}
// A box that was cleared or padded leaves its raw text in the settings. The save and the test push
// put the default back for a blank URL, so the text of the settings alone is not the whole rule.
const RAW_EDITS = [
  { barkUrl: "" }, { barkUrl: "   " }, { barkUrl: " https://own/push " }, { barkUrl: "\ufeff" }, { barkUrl: "\u00a0x" }, { barkUrl: "\u001c" },
  { barkUrlTemplate: "" }, { barkUrlTemplate: " \t " }, { barkUrlTemplate: " {base_url}/q " }, { barkUrlTemplate: "\u001f" },
  { barkUrl: "", barkUrlTemplate: "" },
  { barkDeviceKey: " key ", barkIcon: " i ", barkAction: "url" },
];
const RAW_STORED = [
  JSON.stringify({ barkEnabled: true, barkDeviceKey: "k" }),
  JSON.stringify({ barkEnabled: true, barkDeviceKey: "k", barkLevel: "critical", barkVolume: 9, barkRetract: true, barkSound: "s.caf", barkCall: true }),
];
data.body_raw = [];
for (const edit of RAW_EDITS) {
  for (const stored of RAW_STORED) {
    reset();
    world.storage.set(KEY, stored);
    const m = manager();
    m.settings = { ...(await m.loadSettings()), ...edit };
    world.fetches.length = 0;
    await m._postNotificationConfigToBackend({ ...m.settings });
    data.body_raw.push({ stored: enc(stored), edit: enc(edit), body: enc(JSON.parse(world.fetches[0].body)), text: world.fetches[0].body });
  }
}
for (const plan of POST_PLANS) {
  reset();
  const m = manager();
  m.settings = { ...m.defaultSettings };
  world.plan.push(plan);
  const outcome = await m._postNotificationConfigToBackend({ ...m.settings });
  const first = { plan: enc(plan), outcome: enc(outcome) };
  reset();
  const n = manager();
  n.settings = { ...n.defaultSettings };
  world.plan.push(plan);
  await n.syncConfigToBackend();
  data.sync.push({ ...first, statuses: enc(world.statuses) });
}

// --- resetSettings

data.reset = [];
for (const entry of SETTINGS_CASES.slice(0, 60)) {
  for (const confirm of [true, false]) {
    reset();
    world.storage.set(KEY, entry.stored);
    const m = manager();
    m.settings = await m.loadSettings();
    world.saved.length = 0;
    world.updates.length = 0;
    world.fetches.length = 0;
    world.confirm = confirm;
    m.resetSettings();
    await flush();
    data.reset.push({
      stored: enc(entry.stored),
      confirm,
      settings: enc(m.settings),
      saved: world.saved.map((text) => JSON.parse(text)).map(enc),
      updates: [...world.updates],
      posted: world.fetches.map((f) => (f.body === null ? null : enc(JSON.parse(f.body)))),
    });
  }
}
{
  reset();
  const m = manager();
  m.settings = undefined;
  m.resetSettings();
  await flush();
  data.reset.push({ stored: enc(undefined), confirm: true, settings: enc(m.settings), saved: world.saved.map((text) => enc(JSON.parse(text))), updates: [...world.updates], posted: world.fetches.map((f) => (f.body === null ? null : enc(JSON.parse(f.body)))) });
}

// --- testBarkNotification

const TEST_PLANS = [
  { kind: "ok", body: { status: "success", message: "Bark sent" } },
  { kind: "ok", body: { status: "success" } },
  { kind: "ok", body: { status: "success", message: 5 } },
  { kind: "ok", body: { status: "error", message: "device key rejected" } },
  { kind: "ok", body: { status: "error" } },
  { kind: "ok", body: { status: "error", message: "" } },
  { kind: "ok", body: {} },
  { kind: "not_ok", body: { message: "server error" } },
  { kind: "not_ok", body: { status: "success", message: "odd" } },
  { kind: "throws", message: "net down" },
  { kind: "throws", message: "" },
  { kind: "bad_json" },
  { kind: "ok", body: null },
];
data.test_bark = [];
for (const entry of SETTINGS_CASES) {
  const plans = entry.settings.barkEnabled && entry.settings.barkDeviceKey ? TEST_PLANS : [TEST_PLANS[0]];
  for (const plan of plans) {
    reset();
    world.storage.set(KEY, entry.stored);
    const m = manager();
    m.settings = await m.loadSettings();
    world.fetches.length = 0;
    world.statuses.length = 0;
    world.plan.push(plan);
    await m.testBarkNotification();
    data.test_bark.push({
      stored: enc(entry.stored),
      plan: enc(plan),
      statuses: enc(world.statuses),
      posted: world.fetches.map((f) => (f.body === null ? null : enc(JSON.parse(f.body)))),
      for_test: enc(m._barkOptionsForTest()),
    });
  }
}

data.test_bark_raw = [];
for (const edit of RAW_EDITS) {
  for (const stored of RAW_STORED) {
    reset();
    world.storage.set(KEY, stored);
    const m = manager();
    m.settings = { ...(await m.loadSettings()), ...edit };
    world.fetches.length = 0;
    world.statuses.length = 0;
    world.plan.push(TEST_PLANS[0]);
    await m.testBarkNotification();
    data.test_bark_raw.push({
      stored: enc(stored),
      edit: enc(edit),
      statuses: enc(world.statuses),
      posted: world.fetches.map((f) => (f.body === null ? null : enc(JSON.parse(f.body)))),
    });
  }
}

// --- the change handler

const CHECK_IDS = ["notification-enabled", "web-notification-enabled", "auto-request-permission", "sound-notification-enabled", "sound-mute", "mobile-vibrate", "bark-notification-enabled"];
const TEXT_IDS = ["bark-url", "bark-device-key", "bark-icon", "bark-action", "bark-url-template"];
const VOLUME_TEXTS = ["0", "50", "80", "100", "7.5", "abc", "", " 12", "12px", "0x1F", "-5", "1e2", "٣", "99999999999999999999999", "+7", "007", "1_000", "NaN", "\t9", "0.9", "-0", "1e21", "123456789012345678901"];
const BOX_TEXTS = ["", "  ", "x", "Critical", "critical ", "9", "11", "-1", "abc", "alarm.caf", "bad sound", "https://i/x.png", "ftp://i", " a  b ", "Always", "maybe", "on", "9.9", "1e3", "a\u0000b", "😀".repeat(101)];
const NEAR_IDS = [
  "settings-panel", "unknown-box", "", "Notification-Enabled", "NOTIFICATION-ENABLED", "notification-enabled ", "Sound-Volume", "sound-volume ", "bark", "bark-",
  "bark-lev", "bark-vol", "bark-s", "bark-c", "bark-g", "bark-t", "bark-i", "bark-m", "bark-r", "BARK-LEVEL", "bark-level ", "bark-levels", "bark_level", "barkLevel",
  "bark-ttl2", "Bark-Url", "bark-url ", "BARK-CALL", "bark-call ", "BARK-VOLUME", "bark-volume ", "Bark-Image", "bark-image ", "BARK-SOUND",
];
const NEAR_VALUES = ["x", "critical", "7", "alarm.caf", "https://a.b/c", "60", "always", "t"];
data.events = [];
{
  reset();
  const m = manager();
  m.settings = { ...m.defaultSettings };
  m.initEventListeners();
  const handlers = world.documentHandlers.get("change") ?? [];
  if (handlers.length !== 1) throw new Error(`expected one change handler, found ${handlers.length}`);
  // A box of the page: the page reads its value and writes it only when the text differs.
  const box = (id, checked, value) => {
    const target = { id, checked, stored: value, writes: 0 };
    Object.defineProperty(target, "value", {
      get: () => target.stored,
      set: (next) => {
        target.stored = next;
        target.writes += 1;
      },
    });
    return target;
  };
  const dispatch = async (target, settings) => {
    world.statuses.length = 0;
    world.updates.length = 0;
    m.settings = settings;
    const before = JSON.parse(JSON.stringify(m.settings));
    handlers[0]({ target });
    await flush();
    return { before: enc(before), after: enc(m.settings), target_value: typeof target.value === "string" ? target.value : null, writes: target.writes, statuses: enc(world.statuses), updates: world.updates.length };
  };
  const bases = [{ ...m.defaultSettings }, { ...m.defaultSettings, barkLevel: "critical", barkVolume: 8, barkSound: "s.caf", barkGroup: "g", barkCall: true, barkImage: "https://i/x", barkRetract: true, barkEnabled: true }];
  for (const base of bases) {
    for (const id of CHECK_IDS) for (const checked of [true, false]) data.events.push({ id, checked, value: "", ...(await dispatch(box(id, checked, ""), { ...base })) });
    for (const value of VOLUME_TEXTS) data.events.push({ id: "sound-volume", checked: false, value, ...(await dispatch(box("sound-volume", false, value), { ...base })) });
    for (const id of TEXT_IDS) for (const value of ["", "  ", "x", " https://own/push ", "url", "{base_url}/q", "\u00a0"]) data.events.push({ id, checked: false, value, ...(await dispatch(box(id, false, value), { ...base })) });
    for (const option of page.BARK_OPTIONS) {
      if (option.flag) for (const checked of [true, false]) data.events.push({ id: option.id, checked, value: "", ...(await dispatch(box(option.id, checked, ""), { ...base })) });
      else for (const value of BOX_TEXTS) data.events.push({ id: option.id, checked: false, value, ...(await dispatch(box(option.id, false, value), { ...base })) });
    }
    // A box that is not one of the page changes nothing, even when its id is a prefix, a longer id,
    // or the same id in another case. Each text is one that a real neighbour would take, so a
    // lookup that is too loose shows as a change.
    for (const id of NEAR_IDS) for (const value of NEAR_VALUES) data.events.push({ id, checked: true, value, ...(await dispatch(box(id, true, value), { ...base })) });
  }
}

// --- the readers of the reply settings, and the countdown

const PROMPT_VALUES = unique(
  [
    undefined, null, "", " ", "escalate", "Rotate", " ROTATE ", "rotate\n", "rotated", "xrotate", "rotat", "escalated", "rot", "e", "\u00a0rotate", "\ufeffrotate", "rotate\u0085", "other", "escalate rotate", 0, 1, true, false, [], ["rotate"], {}, { mode: "rotate" },
    "one", "  two  ", "\n", "\nthree\n", "x".repeat(40),
    ["a", "b"], ["a", "", " ", "\n\t", "b"], ["a", 1, null, undefined, true, ["x"], { x: 1 }, "c"], [" lead", "trail ", "\nline"], Array.from({ length: 25 }, (_, i) => `s${i}`), Array.from({ length: 20 }, (_, i) => `t${i}`), Array.from({ length: 21 }, (_, i) => `u${i}`),
    Array.from({ length: 30 }, (_, i) => (i % 2 ? "" : `v${i}`)),
    { phase: "p", label: "l", suffix: "s" }, { phase: "  p  ", label: " l ", suffix: "  s  " }, { phase: "", label: "", suffix: "" }, { phase: " ", label: " ", suffix: " " }, { phase: " ", label: "", suffix: "" }, { suffix: "only" }, { phase: "x" }, { label: "y" },
    { phase: 1, label: null, suffix: 5 }, { phase: "p".repeat(32), label: "l".repeat(16), suffix: "s" }, { phase: "p".repeat(33), label: "l".repeat(17), suffix: "s" }, { phase: "😀".repeat(32), label: "😀".repeat(16) }, { phase: "😀".repeat(33), label: "😀".repeat(17) },
    [{ phase: "a" }, null, "x", 5, [], { label: "b" }, {}, { suffix: "c" }], Array.from({ length: 25 }, (_, i) => ({ phase: `p${i}`, label: `l${i}`, suffix: `s${i}` })), Array.from({ length: 21 }, (_, i) => ({ suffix: `q${i}` })),
    Array.from({ length: 30 }, (_, i) => (i % 3 ? { phase: "", label: "", suffix: "" } : { suffix: `r${i}` })), [{ phase: "\u00a0p\u00a0", label: "\ufeffl", suffix: "\u00a0" }],
    [{ phase: "\u0085", label: "\u2028", suffix: "" }], [{ phase: "\u001c\u001dp", label: "q\u001f", suffix: "" }],
    // The white space goes before the text is cut, and what the cut leaves is not trimmed again.
    { phase: `  ${"x".repeat(40)}`, label: `  ${"y".repeat(20)}` }, { phase: `${"x".repeat(31)}  y`, label: `${"z".repeat(15)} w` }, { phase: `\u00a0${"q".repeat(40)}`, label: `\u3000${"r".repeat(17)}` },
    { phase: `${" ".repeat(40)}x`, label: `${" ".repeat(20)}y` }, { phase: `${"x".repeat(32)}  `, label: `${"y".repeat(16)}  ` }, { phase: `${"😀".repeat(31)} 😀`, label: `${"😀".repeat(15)} 😀` },
  ],
  (v) => JSON.stringify(v) ?? "undefined",
);
data.prompt_readers = PROMPT_VALUES.map((value) => ({
  input: enc(value),
  mode: enc(page._promptMode(value)),
  followups: enc(page._promptFollowups(value)),
  presets: enc(page._promptPresets(value)),
  phase: enc(sandbox._promptCondition(value, page.PRESET_PHASE_MAX)),
  label: enc(sandbox._promptCondition(value, page.PRESET_LABEL_MAX)),
  cut: typeof value === "string" ? [enc(sandbox._promptCut(value, 5)), enc(sandbox._promptCut(value, 100000))] : null,
}));

// The limit of 100000 characters, tried with texts that are written down as a unit, a count and a
// tail, and answered as a digest (the number of code points, then the first and the last three), so
// that the file does not hold texts of 100 KB.
const digest = (text) => {
  const points = Array.from(text);
  return [points.length, points.slice(0, 3).join(""), points.slice(-3).join("")];
};
data.prompt_limits = [];
for (const [unit, tail] of [["a", "😀"], ["😀", "b"], ["a", ""]]) {
  for (const count of [99998, 99999, 100000, 100001]) {
    const full = unit.repeat(count) + tail;
    const followups = page._promptFollowups(["short", full]);
    const presets = page._promptPresets([{ phase: full, label: full, suffix: full }]);
    data.prompt_limits.push({
      unit, count, tail,
      cut_5: digest(sandbox._promptCut(full, 5)),
      cut_max: digest(sandbox._promptCut(full, 100000)),
      followups: followups.map(digest),
      preset: presets.map((preset) => [digest(preset.phase), digest(preset.label), digest(preset.suffix)]),
    });
  }
}

const COUNTDOWNS = unique(
  [
    undefined, null, "", " ", "\t", "0", "-1", "-0", "1", "9", "9.4", "9.5", "10", "10.4", "10.5", "11", "240", "3599.5", "3600", "3600.4", "3600.5", "3601", "99999", "1e3", "1e5", "1E2", "0x10", "0b11", "0o7", " 60 ", "\n60\n", "\u00a060", "\ufeff60", "60\u0085",
    "abc", "12abc", "1,5", "1_0", "Infinity", "-Infinity", "NaN", ".5", "5.", "+5", "+-5", "1e-3", "0.4", "0.5", "0.0001", "٣",
    0, -0, 1, 9, 9.5, 10, 10.5, 60, 3600, 3600.5, 99999, -1, 0.4, 0.5, 1.5, 2.5, NaN, Infinity, -Infinity, 1e21, 5e-324, true, false, [], [5], ["60"], [1, 2], {}, { a: 1 }, [[]], [null], [undefined],
  ],
  (v) => (typeof v === "number" ? `n${Object.is(v, -0) ? "-0" : v}` : JSON.stringify(v) ?? "undefined"),
);
data.countdown = COUNTDOWNS.map((raw) => ({ raw: enc(raw), out: enc(manager()._normalizeFeedbackCountdown(raw)) }));

// --- the countdown box and the mode box: what they show once they are left, and what they save

data.countdown_box = [];
data.mode_box = [];
{
  reset();
  const countdown = new Element("input", world);
  const mode = new Element("select", world);
  world.elements.set("feedback-countdown", countdown);
  world.elements.set("feedback-resubmit-mode", mode);
  const m = manager();
  m.settings = { ...m.defaultSettings };
  const queued = [];
  m._queueFeedbackConfigSaveFromUi = (updates) => queued.push(enc(updates));
  m.initEventListeners();
  const COUNTDOWN_BOX_TEXTS = [
    "", " ", "0", "-1", "5", "9", "9.5", "10", "10.4", "10.5", "60", " 60 ", "60s", "abc", "1e3", "1e5", "3599.5", "3600", "3601", "99999", "0x20", "-0", "+30", ".5", "٣", "\u00a090\u00a0", "Infinity", "NaN", "00240", "240", "240.0",
  ];
  const CONFIGS = [undefined, {}, { frontend_countdown: 0 }, { frontend_countdown: 30 }, { frontend_countdown: 240 }, { frontend_countdown: 3600 }, { frontend_countdown: 0.5 }, { frontend_countdown: null }, { frontend_countdown: 1e21 }, { frontend_countdown: 1e-7 }, { frontend_countdown: 123456.789 }, { frontend_countdown: -5 }];
  for (const config of CONFIGS) {
    for (const text of COUNTDOWN_BOX_TEXTS) {
      m.feedbackConfig = config === undefined ? undefined : JSON.parse(JSON.stringify(config));
      countdown.value = text;
      countdown.writes = 0;
      queued.length = 0;
      countdown.fire("change");
      data.countdown_box.push({ config: enc(config), text, value: countdown.value, writes: countdown.writes, queued: [...queued] });
    }
  }
  for (const text of ["", "escalate", "rotate", "Rotate", " ROTATE ", "ESCALATE", "other", "\u00a0rotate", "rotate\n", "\ufeffrotate", "rotate\u0085", "escalate rotate", "weird", "rotated", "xrotate", "rot"]) {
    mode.value = text;
    mode.writes = 0;
    queued.length = 0;
    mode.fire("change");
    data.mode_box.push({ text, value: mode.value, writes: mode.writes, queued: [...queued] });
  }
}

// --- the reply settings against the server

const FEEDBACK_PLANS = [
  { kind: "not_ok", body: { status: "success", config: { frontend_countdown: 7, resubmit_prompt: "ignored" } } },
  { kind: "not_ok" }, { kind: "throws" }, { kind: "bad_json" }, { kind: "ok", body: { status: "error" } }, { kind: "ok", body: { status: "success" } }, { kind: "ok", body: { status: "success", config: null } },
  { kind: "ok", body: { status: "success", config: {} } }, { kind: "ok", body: null }, { kind: "ok", body: { status: "success", config: 5 } },
  { kind: "ok", body: { status: "success", config: { frontend_countdown: 0, resubmit_prompt: "", prompt_suffix: "" } } },
  { kind: "ok", body: { status: "success", config: { frontend_countdown: 600, resubmit_prompt: "go on", prompt_suffix: "thanks", resubmit_followups: ["a", " ", "b"], resubmit_mode: " Rotate ", prompt_suffix_presets: [{ phase: " x ", label: "l", suffix: "s" }, {}] } } },
  { kind: "ok", body: { status: "success", config: { frontend_countdown: null, resubmit_prompt: null, prompt_suffix: null, resubmit_followups: null, resubmit_mode: null, prompt_suffix_presets: null } } },
  { kind: "ok", body: { status: "success", config: { resubmit_followups: "one sentence", resubmit_mode: "weird", prompt_suffix_presets: { phase: "p", suffix: "x" } } } },
];
for (let i = 0; i < 40; i += 1) {
  const config = {};
  if (r.chance(0.7)) config.frontend_countdown = r.pick([0, 10, 240, 3600, 5, 99999, null]);
  if (r.chance(0.7)) config.resubmit_prompt = r.pick(["", "go on", "  ", "x\ny", null]);
  if (r.chance(0.7)) config.prompt_suffix = r.pick(["", "thanks", "\n", null]);
  if (r.chance(0.7)) config.resubmit_followups = r.pick(PROMPT_VALUES);
  if (r.chance(0.7)) config.resubmit_mode = r.pick(PROMPT_VALUES);
  if (r.chance(0.7)) config.prompt_suffix_presets = r.pick(PROMPT_VALUES);
  FEEDBACK_PLANS.push({ kind: "ok", body: { status: "success", config } });
}
data.feedback_load = [];
for (const plan of FEEDBACK_PLANS) {
  reset();
  world.plan.push(plan);
  const m = manager();
  const out = await m.loadFeedbackConfig();
  data.feedback_load.push({ plan: enc(plan), out: enc(out), fetches: world.fetches.map((f) => f.url) });
}

const SAVE_UPDATES = [
  { frontend_countdown: 60 }, { frontend_countdown: 0 }, { resubmit_prompt: "again" }, { prompt_suffix: "" }, { resubmit_mode: "rotate" },
  { resubmit_followups: ["a", "b"] }, { resubmit_followups: [] }, { prompt_suffix_presets: [{ phase: "p", label: "l", suffix: "s" }] }, { prompt_suffix_presets: [] },
  { frontend_countdown: 30, resubmit_prompt: "x", prompt_suffix: "y", resubmit_followups: ["z"], resubmit_mode: "escalate", prompt_suffix_presets: [] }, {}, undefined,
  // A name that the page does not know is kept by the old object and sent as it is. It must not
  // change any of the six that the typed object holds.
  { unknown_key: "x" }, { resubmit_prompt: "p", other: 1 }, { frontend_countdown: 45, extra: ["a"] },
];
const SAVE_PLANS = [
  { kind: "ok", body: { status: "success" } }, { kind: "ok", body: { status: "success", persisted: false } }, { kind: "ok", body: { status: "success", persisted: true } },
  { kind: "ok", body: { status: "error", message: "refused" } }, { kind: "ok", body: { status: "error" } }, { kind: "ok", body: { status: "error", message: "" } }, { kind: "not_ok", body: { message: "boom" } }, { kind: "not_ok", body: {} },
  { kind: "not_ok", body: { status: "success" } }, { kind: "not_ok", body: { status: "success", persisted: true } },
  { kind: "throws" }, { kind: "bad_json" }, { kind: "ok", body: null },
];
data.feedback_save = [];
for (const updates of SAVE_UPDATES) {
  for (const plan of SAVE_PLANS) {
    for (const start of [{ frontend_countdown: 240, resubmit_prompt: "", prompt_suffix: "", resubmit_followups: [], resubmit_mode: "escalate", prompt_suffix_presets: [] }, undefined]) {
      reset();
      world.plan.push(plan);
      const m = manager();
      m.feedbackConfig = start === undefined ? undefined : JSON.parse(JSON.stringify(start));
      await m.saveFeedbackConfig(updates);
      data.feedback_save.push({ start: enc(start), updates: enc(updates), plan: enc(plan), config: enc(m.feedbackConfig), statuses: enc(world.statuses), posted: world.fetches.map((f) => (f.body === null ? null : f.body)) });
    }
  }
}

const RESET_PLANS = [
  { kind: "ok", body: { status: "success", defaults: { frontend_countdown: 240, resubmit_prompt: "r", prompt_suffix: "s", resubmit_followups: [], resubmit_mode: "escalate", prompt_suffix_presets: [] } } },
  { kind: "ok", body: { status: "success", persisted: false, defaults: { frontend_countdown: 100 } } },
  { kind: "ok", body: { status: "success", defaults: {} } },
  { kind: "ok", body: { status: "success", defaults: null } },
  { kind: "ok", body: { status: "success" } },
  { kind: "ok", body: { status: "success", defaults: "x" } },
  { kind: "ok", body: { status: "success", defaults: [] } },
  { kind: "ok", body: { status: "error", message: "denied" } }, { kind: "ok", body: { status: "error" } }, { kind: "ok", body: { status: "error", message: "" } },
  { kind: "not_ok", body: { message: "boom" } }, { kind: "not_ok", body: {} }, { kind: "throws" }, { kind: "bad_json" },
  { kind: "not_ok", body: { status: "success", defaults: { frontend_countdown: 9 } } }, { kind: "not_ok", body: { status: "success", defaults: null } },
];
data.feedback_reset = [];
for (const plan of RESET_PLANS) {
  for (const confirm of [true, false]) {
    reset();
    world.confirm = confirm;
    world.plan.push(plan);
    if (plan.kind === "ok" && (plan.body.defaults === undefined || plan.body.defaults === null || typeof plan.body.defaults !== "object") && plan.body.status === "success") {
      world.plan.push({ kind: "ok", body: { status: "success", config: { frontend_countdown: 111, resubmit_prompt: "reloaded" } } });
    }
    const m = manager();
    m.feedbackConfig = { frontend_countdown: 5, resubmit_prompt: "mine", prompt_suffix: "mine", resubmit_followups: ["m"], resubmit_mode: "rotate", prompt_suffix_presets: [] };
    await m.resetFeedbackConfig();
    data.feedback_reset.push({ plan: enc(plan), confirm, config: enc(m.feedbackConfig), statuses: enc(world.statuses), urls: world.fetches.map((f) => f.url) });
  }
}

// --- the lists of rows

function boxOf(row, field) {
  const boxes = row.children[1];
  if (field === "text") return boxes.children[0];
  const conditions = boxes.children[0];
  if (field === "phase") return conditions.children[0].children[1];
  if (field === "label") return conditions.children[1].children[1];
  return boxes.children[1].children[1];
}

const buttonOf = (row, action) => row.children[0].children[1].children[["up", "down", "remove"].indexOf(action)];

function describeFocus(list, add, element) {
  if (element === add) return { kind: "add" };
  let row = element;
  while (row !== null && row.parentNode !== list) row = row.parentNode;
  if (row === null) return { kind: "other" };
  const index = list.children.indexOf(row);
  const action = element.getAttribute("data-action");
  if (action !== null) return { kind: "button", row: index, action };
  const same = [];
  const walk = (node) => {
    for (const child of node.children) {
      if (child.tag === element.tag) same.push(child);
      walk(child);
    }
  };
  walk(row);
  return { kind: "box", row: index, order: same.indexOf(element) };
}

function viewOf(spec, list) {
  // The labels of the buttons carry the same number as the title; `row_texts` records them for every
  // number, and here each row gives its title and whether its two move buttons are disabled.
  const rows = list.children.map((row) => {
    const buttons = row.children[0].children[1].children;
    return [row.children[0].children[0].textContent, buttons[0].getAttribute("aria-disabled"), buttons[1].getAttribute("aria-disabled")];
  });
  const element = (id) => world.elements.get(id);
  return {
    rows,
    count: element(spec.ids.count).textContent,
    empty_hidden: element(spec.ids.empty).hidden,
    add_disabled: element(spec.ids.add).disabled,
    badge: element(spec.ids.badge).textContent,
    badge_hidden: element(spec.ids.badge).hidden,
  };
}

function runList(kind, ops) {
  reset();
  const spec = page.PROMPT_LISTS[kind];
  for (const [name, id] of Object.entries(spec.ids)) world.elements.set(id, new Element(name === "list" ? "ul" : "span", world));
  const list = world.elements.get(spec.ids.list);
  const add = world.elements.get(spec.ids.add);
  const m = manager();
  m.feedbackConfig = {};
  const saved = [];
  m._queueFeedbackConfigSaveFromUi = (updates) => saved.push(enc(updates));
  // The add buttons are wired by the page when it starts; the rows wire their own boxes and buttons.
  m._initPromptSwitching();
  const steps = [];
  for (const op of ops) {
    world.focused.length = 0;
    saved.length = 0;
    let skipped = false;
    let rewrote = null;
    if (op.op === "fill") m._fillPromptList(kind, spec.read(op.values));
    else if (op.op === "add") add.fire("click");
    else if (op.row >= list.children.length) skipped = true;
    else if (op.op === "type") {
      const box = boxOf(list.children[op.row], op.field);
      box.value = op.text;
      box.fire("input");
    } else if (op.op === "leave") {
      const box = boxOf(list.children[op.row], op.field);
      box.value = op.text;
      box.writes = 0;
      box.fire("change");
      rewrote = box.writes > 0;
    } else if (op.op === "act") buttonOf(list.children[op.row], op.action).fire("click");
    if (skipped) continue;
    steps.push({
      op: enc(op),
      rewrote,
      values: enc(m._promptRowValues(kind)),
      saved: [...saved],
      focus: world.focused.map((element) => describeFocus(list, add, element)),
      view: viewOf(spec, list),
    });
  }
  return steps;
}

const FOLLOWUP_FILLS = [[], ["one"], ["one", "two", "three"], Array.from({ length: 19 }, (_, i) => `s${i}`), Array.from({ length: 20 }, (_, i) => `s${i}`), ["a", " ", "b"], "single"];
const PRESET_FILLS = [[], [{ phase: "p", label: "l", suffix: "s" }], [{ phase: "a", label: "b", suffix: "c" }, { suffix: "d" }, { phase: "e" }], Array.from({ length: 19 }, (_, i) => ({ suffix: `s${i}` })), Array.from({ length: 20 }, (_, i) => ({ suffix: `s${i}` })), { phase: "x", suffix: "y" }];
const TYPED = ["", " ", "hello", "  padded  ", "😀".repeat(40), "a\nb", "x".repeat(40)];
function randomOps(rand, kind, count) {
  const fills = kind === "followups" ? FOLLOWUP_FILLS : PRESET_FILLS;
  const fields = kind === "followups" ? ["text"] : ["phase", "label", "suffix"];
  const ops = [{ op: "fill", values: rand.pick(fills.slice(0, 4)) }];
  for (let i = 0; i < count; i += 1) {
    const roll = rand.next();
    const row = rand.int(0, 21);
    if (roll < 0.2) ops.push({ op: "add" });
    else if (roll < 0.45) ops.push({ op: "type", row, field: rand.pick(fields), text: rand.pick(TYPED) });
    else if (roll < 0.55 && kind === "presets") ops.push({ op: "leave", row, field: rand.pick(["phase", "label"]), text: rand.pick(TYPED) });
    else ops.push({ op: "act", row, action: rand.pick(["up", "down", "remove"]) });
  }
  return ops;
}
data.row_texts = [];
for (const kind of ["followups", "presets"]) {
  for (let number = 1; number <= 23; number += 1) data.row_texts.push({ kind, number, texts: manager()._promptRowTexts(kind, number) });
}
data.lists = [];
for (const kind of ["followups", "presets"]) {
  const fills = kind === "followups" ? FOLLOWUP_FILLS : PRESET_FILLS;
  for (const values of fills) {
    const base = [{ op: "fill", values }];
    const scripts = [
      base,
      [...base, { op: "add" }, { op: "add" }],
      [...base, { op: "act", row: 0, action: "up" }, { op: "act", row: 0, action: "down" }, { op: "act", row: 1, action: "up" }],
      [...base, { op: "act", row: 0, action: "remove" }, { op: "act", row: 0, action: "remove" }, { op: "act", row: 0, action: "remove" }],
      [...base, { op: "act", row: 1, action: "remove" }, { op: "act", row: 2, action: "down" }, { op: "act", row: 1, action: "up" }],
    ];
    for (const ops of scripts) data.lists.push({ kind, steps: runList(kind, ops) });
  }
  for (let i = 0; i < 40; i += 1) data.lists.push({ kind, steps: runList(kind, randomOps(r, kind, r.int(3, 16))) });
  // A phase box or a tab box that is left: the text that the server keeps, and a rewrite only when it differs.
  if (kind === "presets") {
    const LEAVES = [{ op: "fill", values: PRESET_FILLS[2] }];
    for (const [field, texts] of [["phase", ["x", " x ", "y".repeat(32), "y".repeat(33), "\u00a0", "  ", "", "a b", "\ufeffz", "\u001cz\u001c", "😀".repeat(32), "😀".repeat(33)]], ["label", ["x", " x ", "y".repeat(16), "y".repeat(17), "\u00a0", "", "😀".repeat(16), "😀".repeat(17)]]]) {
      for (const text of texts) LEAVES.push({ op: "leave", row: 0, field, text });
    }
    data.lists.push({ kind, steps: runList(kind, LEAVES) });
  }
  // A list at its limit: the add button does nothing.
  data.lists.push({ kind, steps: runList(kind, [{ op: "fill", values: (kind === "followups" ? FOLLOWUP_FILLS[4] : PRESET_FILLS[4]) }, { op: "add" }, { op: "act", row: 19, action: "down" }, { op: "act", row: 0, action: "up" }, { op: "act", row: 19, action: "remove" }, { op: "add" }]) });
}

const text = JSON.stringify(data);
if (process.env.AIIA_SIZES) {
  for (const [name, value] of Object.entries(data)) console.error(name.padEnd(16), String(JSON.stringify(value).length).padStart(9), Array.isArray(value) ? value.length : "");
}
if (text.includes("is not defined")) throw new Error("the page threw a ReferenceError");

writeVectors("ui_settings_rules", data);
