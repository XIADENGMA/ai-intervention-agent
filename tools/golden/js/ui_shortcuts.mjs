// Records the shortcut registry of `keyboard-shortcuts.js` and the page keys of `app.js`.
//
//     LC_ALL=en_US.UTF-8 node tools/golden/js/ui_shortcuts.mjs
//
// Writes contract/vectors/ui_shortcuts.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_shortcuts.rs.
//
// `keyboard-shortcuts.js` keeps its helpers inside an IIFE. The recorder runs the real file text
// with one line added that lists the helpers next to `init`, so that `parseShortcut`,
// `getShortcutId`, `normalizeKeyForId` and `shouldIgnore` are recorded directly. Nothing else of
// the file changes. `app.js` is loaded whole, with a stub browser, and its action functions are
// replaced by stubs that note the call, so that `handleGlobalKeydown` shows what it would do.
//
// Sections:
//
// * `constants`: the selectors and the class that the file asks the document about.
// * `parse`, `normalize_key`, `register_ids`: shortcut texts and key names.
// * `event_ids`, `ignore`, `tab_index`: key events, targets and tab lists.
// * `defaults`: what `init` registers, for each platform string.
// * `scripts`: register, unregister, list and key operations against the real registry.
// * `platform`, `mobile`, `hints`, `editable`: the helpers of `app.js` around the keys.
// * `global_keys`: `handleGlobalKeydown` over a grid and random events.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { enc, loadPageScripts, PAGE_JS, requireEnUs, rng, trickyStrings, unique, writeVectors } from "./_ui.mjs";

requireEnUs();

const r = rng(0x5c0de1);
const data = { recorded_by: "tools/golden/js/ui_shortcuts.mjs", node: process.version };

const silent = {
  debug() {},
  log() {},
  info() {},
  warn() {},
  error() {},
};

// --- the registry file

const REGISTRY_FILE = path.join(PAGE_JS, "keyboard-shortcuts.js");
const INIT_MARKER = "\n  return {\n\n    init: function () {";
const registrySource = fs.readFileSync(REGISTRY_FILE, "utf8");
if (!registrySource.includes(INIT_MARKER)) throw new Error("keyboard-shortcuts.js changed: the helper list has no place to go");
const patchedSource = registrySource.replace(
  INIT_MARKER,
  "\n  return {\n    __helpers: { parseShortcut, normalizeKeyForId, buildShortcutId, getShortcutId, shouldIgnore, getActiveTaskTabIndex },\n\n    init: function () {",
);

function targetOf(spec) {
  if (spec === null) return null;
  const target = {};
  if ("tag" in spec && spec.tag !== undefined) target.tagName = spec.tag;
  if (spec.editable !== undefined) target.isContentEditable = spec.editable;
  return target;
}

function eventOf(spec, effects) {
  const event = { key: spec.key, code: spec.code, ctrlKey: spec.ctrl, altKey: spec.alt, shiftKey: spec.shift, metaKey: spec.meta, repeat: spec.repeat };
  if ("target" in spec) event.target = targetOf(spec.target);
  event.defaultPrevented = false;
  event.stopped = false;
  event.preventDefault = function () {
    this.defaultPrevented = true;
  };
  event.stopPropagation = function () {
    this.stopped = true;
  };
  if (effects) event.effects = effects;
  return event;
}

// The page for the registry: a document with the elements that the default shortcuts touch.
function makeRegistryEnv(platform) {
  const effects = [];
  const warns = [];
  const errors = [];
  const selectors = new Set();
  const classes = new Set();
  const state = { modal: false, tabs: [], submit: "enabled", settings: true, imageModal: "missing", closeFn: true, theme: true, help: true };
  let keydown = null;
  const doc = {
    readyState: "loading",
    addEventListener(type, handler) {
      if (type === "keydown") keydown = handler;
    },
    removeEventListener(type, handler) {
      if (type === "keydown" && keydown === handler) keydown = null;
    },
    querySelector(selector) {
      selectors.add(selector);
      return state.modal ? {} : null;
    },
    querySelectorAll(selector) {
      selectors.add(selector);
      return state.tabs.map((active, index) => ({
        classList: {
          contains(name) {
            classes.add(name);
            return name === "active" && active;
          },
        },
        click() {
          effects.push(`click:tab:${index}`);
        },
      }));
    },
    getElementById(id) {
      if (id === "submit-btn") {
        if (state.submit === "missing") return null;
        return {
          disabled: state.submit === "disabled",
          click() {
            effects.push("click:submit");
          },
        };
      }
      if (id === "settings-btn") {
        return state.settings
          ? {
              click() {
                effects.push("click:settings");
              },
            }
          : null;
      }
      if (id === "image-modal") {
        if (state.imageModal === "missing") return null;
        return {
          classList: {
            contains: (name) => name === "show" && state.imageModal === "shown",
            remove(name) {
              effects.push(`remove-class:${name}`);
            },
          },
        };
      }
      return null;
    },
  };
  const navigator = { platform };
  const globals = { document: doc, navigator, console: { ...silent, warn: (m) => warns.push(String(m)), error: (m) => errors.push(String(m)) } };
  const context = loadPageScripts([], globals);
  Object.defineProperty(context, "ThemeManager", {
    configurable: true,
    get: () => (state.theme ? { toggle: () => effects.push("toggle-theme") } : undefined),
  });
  Object.defineProperty(context, "closeImageModal", {
    configurable: true,
    get: () => (state.closeFn ? () => effects.push("close-image-modal") : undefined),
  });
  context.AIIA_KEYBOARD_SHORTCUT_HELP = {
    showOverlay() {
      if (!state.help) throw new Error("no overlay");
      effects.push("show-help");
    },
  };
  vm.runInContext(patchedSource, context, { filename: REGISTRY_FILE });
  const api = vm.runInContext("KeyboardShortcuts", context);
  return {
    api,
    helpers: api.__helpers,
    effects,
    warns,
    errors,
    selectors,
    classes,
    state,
    press(spec) {
      if (!keydown) throw new Error("the registry is not initialised");
      const event = eventOf(spec);
      effects.length = 0;
      keydown(event);
      return { prevented: event.defaultPrevented, stopped: event.stopped, effects: [...effects] };
    },
    get listening() {
      return keydown !== null;
    },
  };
}

// --- text pools

const MOD_WORDS = ["ctrl", "Ctrl", "CTRL", "alt", "Alt", "option", "Option", "shift", "SHIFT", "meta", "Meta", "cmd", "Cmd", "command", "COMMAND"];
const KEY_WORDS = [
  "esc", "escape", "Escape", "ESC", "enter", "Enter", "return", "space", "Space", "spacebar", "up", "down", "left", "right", "Up", "delete", "del", "backspace",
  "tab", "Tab", "home", "end", "pageup", "pagedown", "PageUp", "a", "A", "t", "T", "1", "/", ",", "]", "[", "?", ".", "-", "=", "ß", "İ", "ſ", "ı", "K", "Σ", "中", "😀",
  "f1", "F12", "arrowup", "ArrowUp", "constructor", "__proto__", "Constructor", "__PROTO__", "toString", "valueOf", "hasOwnProperty", "length", "key", "ctrlKey", "",
];
const PADS = ["", " ", "  ", "\t", "\u00a0", "\u2028", "\ufeff", "\u0085", "\u001c", "\u200b"];

function shortcutText() {
  const parts = [];
  const count = r.int(0, 4);
  for (let i = 0; i < count; i += 1) parts.push(r.chance(0.55) ? r.pick(MOD_WORDS) : r.pick(KEY_WORDS));
  if (r.chance(0.8)) parts.push(r.pick(KEY_WORDS));
  const text = parts.map((part) => r.pick(PADS) + part + r.pick(PADS)).join("+");
  const roll = r.next();
  if (roll < 0.06) return text + "+";
  if (roll < 0.1) return "+" + text;
  if (roll < 0.13) return text.replace("+", "++");
  return text;
}

const SHORTCUT_TEXTS = unique([
  "", " ", "+", "++", "+++", "ctrl+", "+a", "a++b", "ctrl++", "ctrl+ +", "ctrl + shift + space", " CTRL + Shift + SPACE ", "Ctrl+Enter", "ctrl+enter", "meta+enter", "cmd+enter",
  "command+enter", "option+c", "alt+c", "ctrl+alt+]", "escape", "esc", "t", "T", "]", "[", "ctrl+/", "meta+,", "ctrl+,", "shift+/", "?", "ctrl+shift+n", "ctrl+x+enter",
  "constructor", "__proto__", "constructor+a", "a+constructor", "ctrl+__proto__", "__proto__+ctrl", "ctrl+Constructor", "ctrl+toString", "ctrl+valueOf", "space", "spacebar",
  "ctrl+ space", "ctrl+\u00a0space", "ctrl+\u2028", "\u001cctrl+a", "ctrl+\u0085a", "İ", "ctrl+İ", "ctrl+ı", "ctrl+ſ", "Σ", "ctrl+Σ", "plus", "ctrl+plus", "ctrl+shift+alt+meta+x",
  "meta+alt+shift+ctrl+x", "ctrl+ctrl+a", "ctrl+a+b+c", "a+b", "up", "ctrl+down", "pageup", "ctrl+PageDown", "del", "delete", "ctrl+backspace", "ctrl+tab", "home", "end", "f1",
  ...Array.from({ length: 700 }, shortcutText),
  ...trickyStrings(11, 80, 10),
  ...trickyStrings(12, 60, 6).map((text) => `ctrl+${text}`),
]);

// --- parse, normalize, register ids

{
  const env = makeRegistryEnv("Linux");
  const { helpers } = env;
  data.parse = SHORTCUT_TEXTS.map((text) => {
    const parsed = helpers.parseShortcut(text);
    const has = (name) => parsed.modifiers.has(name);
    return enc({
      text,
      ctrl: has("ctrlKey"),
      alt: has("altKey"),
      shift: has("shiftKey"),
      meta: has("metaKey"),
      key: parsed.key,
      id: helpers.buildShortcutId(parsed.modifiers, parsed.key),
    });
  });

  // `register` and `getAll` are the public way to the same ids.
  data.register_ids = SHORTCUT_TEXTS.slice(0, 400).map((text) => {
    const e = makeRegistryEnv("Linux");
    e.api.destroy();
    e.api.register(text, () => {});
    return enc({ text, ids: [...e.api.getAll().keys()] });
  });

  const keys = unique([...KEY_WORDS, ...KEY_WORDS.map((k) => k.toUpperCase()), " ", "  ", "Enter", "Dead", "Unidentified", "Process", "AltGraph", "Meta", "Control", "ctrl", "alt", "shift", "meta", ...trickyStrings(13, 150, 5)]);
  data.normalize_key = keys.map((key) => enc({ key, id: helpers.normalizeKeyForId(key) }));
}

// --- events, targets, tabs

const EVENT_KEYS = [
  "Enter", "enter", "Escape", "t", "T", "]", "[", "}", "{", "/", "?", ",", "a", "A", " ", "Tab", "ArrowUp", "Delete", "Backspace", "c", "C", "ç", "N", "n", "v", "V", "u", "U",
  "constructor", "__proto__", "toString", "Dead", "Unidentified", "", undefined, "İ", "ı", "ſ", "Σ", "中", "😀", "esc", "space", "SPACE", "Return",
];
const TARGETS = [
  null,
  { tag: "TEXTAREA", editable: false },
  { tag: "textarea", editable: false },
  { tag: "TextArea", editable: false },
  { tag: "INPUT", editable: false },
  { tag: "input", editable: false },
  { tag: "ınput", editable: false },
  { tag: "ſelect", editable: false },
  { tag: "SELECT", editable: false },
  { tag: "select", editable: undefined },
  { tag: "DIV", editable: false },
  { tag: "DIV", editable: true },
  { tag: "div", editable: true },
  { tag: "BUTTON", editable: false },
  { tag: "A", editable: undefined },
  { tag: "", editable: false },
  { tag: "", editable: true },
  { tag: undefined, editable: false },
  { tag: undefined, editable: true },
  { tag: 5, editable: false },
  { tag: 5, editable: true },
  { tag: null, editable: false },
  { tag: ["INPUT"], editable: false },
  { tag: "INPUT ", editable: false },
  { tag: " TEXTAREA", editable: false },
  { tag: "TEXTAREA\u0000", editable: false },
  {},
];

function randomEvent(extra = {}) {
  return {
    key: r.pick(EVENT_KEYS),
    code: r.pick(["", "KeyC", "KeyV", "KeyN", "Enter", "Escape", undefined]),
    ctrl: r.chance(0.3),
    alt: r.chance(0.3),
    shift: r.chance(0.3),
    meta: r.chance(0.3),
    repeat: r.pick([false, false, true, undefined]),
    ...extra,
  };
}

{
  const env = makeRegistryEnv("Linux");
  const { helpers } = env;
  const idOf = (spec) => helpers.getShortcutId(eventOf(spec));
  const grid = [];
  for (const key of EVENT_KEYS) {
    for (let mask = 0; mask < 16; mask += 1) {
      grid.push({ key, code: "", ctrl: !!(mask & 1), alt: !!(mask & 2), shift: !!(mask & 4), meta: !!(mask & 8), repeat: false });
    }
  }
  for (let i = 0; i < 400; i += 1) grid.push({ ...randomEvent(), key: r.chance(0.5) ? r.pick(EVENT_KEYS) : trickyStrings(r.int(1, 9999), 1, 4)[0] });
  data.event_ids = grid.map((spec) => enc({ event: spec, id: idOf(spec) }));

  const ignoreCases = [];
  const ALLOW = [false, true, undefined];
  for (const target of TARGETS) {
    for (const allow of ALLOW) ignoreCases.push({ target, allow });
  }
  data.ignore = ignoreCases.map(({ target, allow }) => {
    const options = allow === undefined ? {} : { allowInInputs: allow };
    const event = eventOf({ key: "x", ctrl: false, alt: false, shift: false, meta: false, target });
    return enc({ target, allow, ret: helpers.shouldIgnore(event, options) });
  });
  // An event with no `target` field at all.
  data.ignore_no_target = enc({ ret: helpers.shouldIgnore(eventOf({ key: "x", ctrl: false, alt: false, shift: false, meta: false }), { allowInInputs: false }) });

  const tabLists = [[], [false], [true], [false, false], [true, false], [false, true], [false, false, true], [true, true], [false, true, true], [false, false, false, false, true, false]];
  for (let i = 0; i < 40; i += 1) tabLists.push(Array.from({ length: r.int(0, 8) }, () => r.chance(0.3)));
  data.tab_index = tabLists.map((tabs) => {
    const elements = tabs.map((active) => ({ classList: { contains: (name) => name === "active" && active } }));
    return { tabs, ret: helpers.getActiveTaskTabIndex(elements) };
  });
}

// --- the registry after init, for each platform string

const PLATFORMS = ["MacIntel", "MacPPC", "Mac", "iPhone", "iPad", "Win32", "Linux x86_64", "Linux", "Darwin", "mac", "macintel", "MACINTEL", "", "Android", "Macintosh", "x Mac y", "FreeBSD", "Windows"];
data.platforms = PLATFORMS;

function bootRegistry(platform) {
  const env = makeRegistryEnv(platform);
  env.api.init();
  return env;
}

data.defaults = PLATFORMS.map((platform) => {
  const env = bootRegistry(platform);
  return enc({
    platform,
    entries: [...env.api.getAll().entries()].map(([id, entry]) => ({ id, options: entry.options })),
    listening: env.listening,
    selectors: [...env.selectors].sort(),
  });
});

data.constants = (() => {
  // Ask the real file which selectors and class it uses, by driving the callbacks that need them.
  const env = bootRegistry("Linux");
  env.state.modal = false;
  env.state.tabs = [true, false];
  env.press({ key: "]", code: "", ctrl: false, alt: false, shift: false, meta: false, repeat: false, target: null });
  env.press({ key: "Enter", code: "", ctrl: true, alt: false, shift: false, meta: false, repeat: false, target: null });
  return enc({ selectors: [...env.selectors].sort(), classes: [...env.classes].sort() });
})();

// --- scripts against the registry

function randomState() {
  return {
    modal: r.chance(0.2),
    tabs: Array.from({ length: r.pick([0, 1, 2, 3, 3, 5]) }, () => r.chance(0.3)),
    submit: r.pick(["enabled", "enabled", "disabled", "missing"]),
    settings: r.chance(0.8),
    imageModal: r.pick(["missing", "hidden", "shown", "shown"]),
    closeFn: r.chance(0.7),
    theme: r.chance(0.8),
    help: r.chance(0.8),
  };
}

const DEFAULT_KEYS = [
  { key: "Escape" }, { key: "Enter", ctrl: true }, { key: "Enter", meta: true }, { key: "/", ctrl: true }, { key: "/", meta: true }, { key: ",", ctrl: true }, { key: ",", meta: true },
  { key: "t" }, { key: "T" }, { key: "t", shift: true }, { key: "]" }, { key: "[" }, { key: "]", alt: true }, { key: "[", alt: true }, { key: "]", ctrl: true, alt: true }, { key: "[", ctrl: true, alt: true },
  { key: "]", shift: true }, { key: "}" }, { key: "Enter" }, { key: "Enter", ctrl: true, meta: true }, { key: "Enter", ctrl: true, shift: true },
];

function randomKeyOp() {
  const base = r.chance(0.65) ? r.pick(DEFAULT_KEYS) : {};
  const spec = {
    key: r.pick(EVENT_KEYS),
    code: "",
    ctrl: r.chance(0.2),
    alt: r.chance(0.2),
    shift: r.chance(0.2),
    meta: r.chance(0.2),
    repeat: r.pick([false, false, false, true]),
    ...base,
  };
  const full = { code: "", ctrl: false, alt: false, shift: false, meta: false, repeat: spec.repeat, ...spec };
  full.target = r.pick(TARGETS);
  return { op: "key", spec: full };
}

function randomCustomOp(index) {
  const text = r.chance(0.5) ? r.pick(SHORTCUT_TEXTS) : r.pick(["ctrl+enter", "meta+enter", "t", "]", "x", "ctrl+x", "alt+]", "escape", "ctrl+/", "meta+,", "Ctrl + Shift + K", "k", "ctrl+k"]);
  const options = {};
  for (const name of ["preventDefault", "stopPropagation", "allowInInputs", "allowRepeat"]) if (r.chance(0.4)) options[name] = r.chance(0.5);
  return { op: "register", text, custom: index, options };
}

function runRegistryScript(script) {
  const env = bootRegistry(script.platform);
  const out = [];
  for (const op of script.ops) {
    const rec = { ...op };
    switch (op.op) {
      case "state":
        Object.assign(env.state, op.state);
        break;
      case "register": {
        env.warns.length = 0;
        env.api.register(
          op.text,
          (event) => {
            env.effects.push(`custom:${op.custom}${event && event.repeat ? ":repeat" : ""}`);
          },
          op.options,
        );
        rec.replaced = env.warns.length > 0;
        break;
      }
      case "unregister":
        env.api.unregister(op.text);
        break;
      case "key":
        Object.assign(rec, env.press(op.spec));
        break;
      case "all":
        break;
      default:
        throw new Error(`unknown op ${op.op}`);
    }
    rec.ids = [...env.api.getAll().keys()];
    out.push(enc(rec));
  }
  return { name: script.name, platform: script.platform, ops: out };
}

{
  const scripts = [];
  scripts.push({
    name: "readable",
    platform: "MacIntel",
    ops: [
      { op: "state", state: { modal: false, tabs: [true, false, false], submit: "enabled", settings: true, imageModal: "shown", closeFn: true, theme: true, help: true } },
      { op: "key", spec: { key: "Enter", code: "", ctrl: false, alt: false, shift: false, meta: true, repeat: false, target: { tag: "TEXTAREA", editable: false } } },
      { op: "key", spec: { key: "Enter", code: "", ctrl: true, alt: false, shift: false, meta: false, repeat: false, target: null } },
      { op: "key", spec: { key: "t", code: "", ctrl: false, alt: false, shift: false, meta: false, repeat: false, target: { tag: "TEXTAREA", editable: false } } },
      { op: "key", spec: { key: "t", code: "", ctrl: false, alt: false, shift: false, meta: false, repeat: false, target: null } },
      { op: "key", spec: { key: "]", code: "", ctrl: false, alt: false, shift: false, meta: false, repeat: false, target: null } },
      { op: "key", spec: { key: "]", code: "", ctrl: false, alt: false, shift: false, meta: false, repeat: true, target: null } },
      { op: "register", text: "ctrl+k", custom: 1, options: {} },
      { op: "register", text: "Ctrl + K", custom: 2, options: { allowRepeat: true, stopPropagation: true } },
      { op: "key", spec: { key: "k", code: "", ctrl: true, alt: false, shift: false, meta: false, repeat: true, target: null } },
      { op: "unregister", text: "CTRL+k" },
      { op: "key", spec: { key: "k", code: "", ctrl: true, alt: false, shift: false, meta: false, repeat: false, target: null } },
      { op: "all" },
    ],
  });
  for (let i = 0; i < 260; i += 1) {
    const ops = [{ op: "state", state: randomState() }];
    const length = r.int(6, 24);
    let custom = 0;
    for (let j = 0; j < length; j += 1) {
      const roll = r.next();
      if (roll < 0.14) ops.push(randomCustomOp((custom += 1)));
      else if (roll < 0.2) ops.push({ op: "unregister", text: r.chance(0.5) ? r.pick(SHORTCUT_TEXTS) : r.pick(["ctrl+enter", "meta+enter", "t", "]", "x", "escape", "alt+]", "ctrl+x"]) });
      else if (roll < 0.28) ops.push({ op: "state", state: randomState() });
      else if (roll < 0.31) ops.push({ op: "all" });
      else ops.push(randomKeyOp());
    }
    scripts.push({ name: `random-${i}`, platform: r.pick(PLATFORMS), ops });
  }
  data.scripts = scripts.map(runRegistryScript);
}

// --- the helpers of app.js

// One page for all the calls: the platform strings and the state change between them.
function makeAppEnv() {
  const effects = [];
  const texts = {};
  const state = { modal: false, upload: "present" };
  const navigator = { platform: "", userAgent: "" };
  const doc = {
    readyState: "loading",
    addEventListener() {},
    removeEventListener() {},
    querySelector() {
      return state.modal ? {} : null;
    },
    querySelectorAll: () => [],
    getElementById(id) {
      if (id === "upload-image-btn") {
        if (state.upload === "missing") return null;
        if (state.upload === "no-click") return {};
        return {
          click() {
            effects.push("click:upload");
          },
        };
      }
      if (id.startsWith("shortcut-")) {
        return {
          set textContent(value) {
            texts[id] = value;
          },
        };
      }
      return null;
    },
  };
  const context = loadPageScripts(["app.js"], {
    document: doc,
    navigator,
    selectedImages: [],
    location: { href: "http://127.0.0.1:1/" },
    console: silent,
    addEventListener() {},
    removeEventListener() {},
  });
  context.submitFeedback = () => effects.push("submit");
  context.insertCodeFromClipboard = () => effects.push("insert-code");
  context.clearAllImages = () => effects.push("clear-images");
  context.testNotification = () => effects.push("test-notification");
  return {
    context,
    effects,
    texts,
    state,
    navigator,
    setNavigator(platform, userAgent, touch) {
      navigator.platform = platform;
      navigator.userAgent = userAgent;
      if (touch === undefined) delete navigator.maxTouchPoints;
      else navigator.maxTouchPoints = touch;
    },
  };
}

const app = makeAppEnv();

{
  const agents = unique([
    "", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "Mozilla/5.0 (X11; Linux x86_64)", "Mozilla/5.0 (X11; Ubuntu; Linux x86_64)",
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)", "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X)", "Mozilla/5.0 (Linux; Android 14)", "Opera Mini/7.0", "OPERA MINI", "opera  mini",
    "BlackBerry9700", "blackberry", "IEMobile/10.0", "iemobile", "webOS/1.0", "WEBOS", "Webos", "iPod touch", "IPOD", "ANDROID", "android", "AnDrOiD", "andro\u0131d", "\u0131phone", "iPhone",
    "iPhone\u212a", "Opera Mini", "Operamini", "Window", "Darwin", "darwin", "WINDOWS", "WinNT", "mAc", "MAC", "linuxish", "LINUX", "L\u0131nux", "Linux", "Mac", "mac os", "MacIntel",
    ...trickyStrings(21, 50, 14),
    ...["android", "webos", "iphone", "ipad", "ipod", "blackberry", "iemobile", "opera mini", "mac", "win", "linux"].flatMap((word) => [
      `x ${word} y`, `x ${word.toUpperCase()} y`, `${word[0].toUpperCase()}${word.slice(1)}`, `x${word.replace("i", "\u0131")}y`, `x${word.replace("s", "\u017f")}y`, `x${word.replace("k", "\u212a")}y`,
    ]),
  ]);
  const platforms = unique(["", "MacIntel", "Win32", "Linux x86_64", "Linux armv8l", "iPhone", "iPad", "MacPPC", "Mac68K", "Darwin", "darwin", "Windows", "WinCE", "FreeBSD", "Android", "mac", "macintel", "MACINTEL", "MacIntel ", "x MacIntel y", "Maci\u0307ntel", ...trickyStrings(22, 12, 10)]);
  data.platform = [];
  for (const agent of agents.slice(0, 90)) {
    for (const platform of platforms.slice(0, 16)) {
      app.setNavigator(platform, agent, 0);
      data.platform.push(enc({ platform, user_agent: agent, ret: app.context.detectPlatform() }));
    }
  }
  // `navigator.maxTouchPoints` is an unsigned integer, or missing in an old browser.
  const touches = [undefined, 0, 1, 2, 3, 5];
  data.mobile = [];
  for (const agent of agents) {
    for (const platform of ["MacIntel", "MacIntel2", "Win32", ""]) {
      for (const touch of touches) {
        app.setNavigator(platform, agent, touch);
        data.mobile.push(enc({ user_agent: agent, touch: touch === undefined ? null : touch, platform, ret: !!app.context.isMobileDevice() }));
      }
    }
  }
  data.hints = ["mac", "windows", "linux", "", "Mac", "darwin", "x"].map((platform) => {
    for (const key of Object.keys(app.texts)) delete app.texts[key];
    app.context.updateShortcutDisplay(platform);
    return enc({ platform, texts: { ...app.texts } });
  });
  data.editable = TARGETS.map((target) => enc({ target, ret: app.context.isEditableTarget(targetOf(target)) }));
}

// --- handleGlobalKeydown

{
  const PAGE_PLATFORMS = [
    { platform: "MacIntel", agent: "Mozilla/5.0 (Macintosh)" },
    { platform: "Win32", agent: "Mozilla/5.0 (Windows NT 10.0)" },
    { platform: "Linux x86_64", agent: "Mozilla/5.0 (X11; Linux)" },
    { platform: "Darwin", agent: "" },
  ];
  const keys = ["Enter", "enter", "c", "C", "\u00e7", "v", "V", "u", "U", "Delete", "N", "n", "a", "Escape", "", undefined];
  const cases = [];
  const run = (page, spec, images, modal, upload) => {
    app.setNavigator(page.platform, page.agent, 0);
    app.state.modal = modal;
    app.state.upload = upload;
    app.context.selectedImages = Array.from({ length: images }, () => ({}));
    const event = eventOf(spec);
    app.effects.length = 0;
    app.context.handleGlobalKeydown(event);
    cases.push({ page, spec, images, modal, upload, prevented: event.defaultPrevented, effects: [...app.effects] });
  };
  for (const page of PAGE_PLATFORMS) {
    for (const key of keys) {
      for (const code of ["", "KeyC"]) {
        for (let mask = 0; mask < 16; mask += 1) {
          for (const repeat of [false, true]) {
            const spec = { key, code, ctrl: !!(mask & 1), alt: !!(mask & 2), shift: !!(mask & 4), meta: !!(mask & 8), repeat, target: null };
            run(page, spec, 2, false, "present");
          }
        }
      }
    }
  }
  const codes = ["", "KeyC", "KeyV", "KeyU", "KeyN", undefined];
  for (let i = 0; i < 2500; i += 1) {
    const spec = {
      key: r.pick(keys),
      code: r.pick(codes),
      ctrl: r.chance(0.35),
      alt: r.chance(0.35),
      shift: r.chance(0.3),
      meta: r.chance(0.35),
      repeat: r.pick([false, false, true, undefined]),
      target: r.pick(TARGETS),
    };
    run(r.pick(PAGE_PLATFORMS), spec, r.pick([0, 0, 1, 3]), r.chance(0.25), r.pick(["present", "present", "missing", "no-click"]));
  }
  data.global_keys = cases.map((c) => enc(c));
}

writeVectors("ui_shortcuts", data);
