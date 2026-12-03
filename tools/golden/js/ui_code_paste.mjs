// Records "insert code" of `static/js/app.js`: the code fence, the insertion into the answer box,
// the clipboard read with its 1.5 s fallback, and the paste dialog.
//
//     node tools/golden/js/ui_code_paste.mjs
//
// Writes contract/vectors/ui_code_paste.json(.gz). The Rust replay is
// crates/aiia-ui-core/tests/vectors_ui_code_paste.rs.
//
// `app.js` is a classic script of the page. It runs here whole, in a `vm` context with a small
// fake browser, the way `tests/test_late_clipboard_fills_the_paste_dialog_r956.py` runs it. Its
// top-level functions are properties of the context, so the recorder calls the real
// `insertCodeFromClipboard`, `openCodePasteModal` and the others.
//
// Sections:
//
// * `fence`: `buildMarkdownCodeFence(text, lang)` over texts with every kind of line end and run of
//   backticks.
// * `insert`: `insertCodeBlockIntoFeedbackTextarea(text)` on an answer box with a text and a caret.
//   The calls that reach the box are recorded in order (select, focus, input event).
// * `hint`: `getClipboardFailureHint(error)` over every kind of error, in a secure and a plain
//   context.
// * `scenarios`: lists of steps against the real functions with a fake page. The page is a tree
//   (so that the dialog can make the rest of the page inert), a focus, a clipboard whose answer the
//   scenario gives by hand, and timers that the scenario fires by hand. Each step is recorded with
//   what reached the page, in order, and with the state read back after it.
//
// The fake `showStatus` writes a line to the trace in place of the toast, which belongs to another
// part of the page. The fake `t` answers `t:<key>`. The fake `DOMSecurity.trapTabFocus` writes a
// line with the key it was given: the real one is ported with the dialog helpers of the page
// layer, and the browser rows check that Tab stays inside the dialog.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { enc, PAGE_JS, rng, writeVectors } from "./_ui.mjs";

const FILE = path.join(PAGE_JS, "app.js");
const source = fs.readFileSync(FILE, "utf8");

// ---- the fake page -------------------------------------------------------------------------

const baseEnv = {
  secure: true,
  clipboard: "ok", // ok | none | no_read | throws
  platform: "mac", // mac | windows | linux
  layout: "nested", // nested | flat | outside | no_container
  has_hint: true,
  no_panel: false,
  no_dialog_textarea: false,
  no_answer: false,
  active: "insert-code-btn", // an element id, "body", or null
  answer: { value: "", caret: 0 },
};

const PLATFORMS = {
  mac: { platform: "MacIntel", userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)" },
  windows: { platform: "Win32", userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)" },
  linux: { platform: "Linux x86_64", userAgent: "Mozilla/5.0 (X11; Linux x86_64)" },
};

function makeWorld(env) {
  const trace = [];
  const note = (line) => trace.push(line);
  const registry = new Map();
  const world = { activeElement: null, timers: [], nextTimer: 1, docListeners: [], pending: null };

  class El {
    constructor(id, tag = "div") {
      this.id = id;
      this.tagName = tag.toUpperCase();
      this.parentElement = null;
      this.children = [];
      this.classes = new Set();
      this.attrs = new Map();
      this.dataset = {};
      this.textContent = "";
      this._value = "";
      this.selectionStart = 0;
      this.selectionEnd = 0;
      this._inert = false;
      this.detached = false;
      registry.set(id, this);
    }
    get classList() {
      const el = this;
      return {
        add(...names) {
          for (const name of names) {
            note(`${el.id}.class add ${name}`);
            el.classes.add(name);
          }
        },
        remove(...names) {
          for (const name of names) {
            note(`${el.id}.class remove ${name}`);
            el.classes.delete(name);
          }
        },
        contains(name) { return el.classes.has(name); },
      };
    }
    get value() { return this._value; }
    set value(next) {
      this._value = String(next);
      if (this.id !== "feedback-text") note(`${this.id}.value=${JSON.stringify(this._value)}`);
    }
    setAttribute(name, value) { note(`${this.id}.attr ${name}=${value}`); this.attrs.set(name, String(value)); }
    removeAttribute(name) { note(`${this.id}.attr-remove ${name}`); this.attrs.delete(name); }
    getAttribute(name) { return this.attrs.has(name) ? this.attrs.get(name) : null; }
    get inert() { return this._inert; }
    set inert(on) { note(`${this.id}.inert=${Boolean(on)}`); this._inert = Boolean(on); }
    append(child) { child.parentElement = this; this.children.push(child); return child; }
    contains(other) {
      for (let node = other; node; node = node.parentElement) if (node === this) return true;
      return false;
    }
    inDocument() {
      for (let node = this; node; node = node.parentElement) if (node.detached) return false;
      return true;
    }
    focus(options) {
      note(`focus ${this.id}${options && options.preventScroll ? " preventScroll" : ""}`);
      if (this.inDocument()) world.activeElement = this;
    }
    setSelectionRange(start, end) {
      note(`${this.id}.select ${start},${end}`);
      this.selectionStart = start;
      this.selectionEnd = end;
    }
    dispatchEvent(event) {
      note(`${this.id}.dispatch ${event.type} bubbles=${event.bubbles}`);
      return true;
    }
    addEventListener() {}
    removeEventListener() {}
  }

  const body = new El("body", "body");
  const answer = new El("feedback-text", "textarea");
  answer._value = env.answer.value;
  answer.selectionStart = env.answer.caret;
  answer.selectionEnd = env.answer.caret;
  const insertBtn = new El("insert-code-btn", "button");
  const panel = new El("code-paste-panel");
  panel.classes.add("hidden");
  const dialog = new El("code-paste-textarea", "textarea");
  const hint = new El("code-paste-hint");
  hint.textContent = "default hint";
  const cancel = new El("code-paste-cancel-btn", "button");
  const insert = new El("code-paste-insert-btn", "button");
  panel.append(hint);
  panel.append(dialog);
  panel.append(cancel);
  panel.append(insert);
  if (!env.has_hint) {
    panel.children.splice(0, 1);
    registry.delete("code-paste-hint");
  }
  if (env.no_dialog_textarea) {
    panel.children.splice(panel.children.indexOf(dialog), 1);
    registry.delete("code-paste-textarea");
  }
  const header = new El("header");
  const footer = new El("footer");
  const main = new El("main");
  const content = new El("content");
  const dialogs = new El("dialogs");
  const settings = new El("settings-panel");
  const bar = new El("bar");
  const container = new El("container");
  container.classes.add("container");
  if (!env.no_answer) content.append(answer);
  content.append(insertBtn);
  switch (env.layout) {
    case "nested":
      container.append(header);
      container.append(main);
      main.append(content);
      main.append(dialogs);
      dialogs.append(settings);
      dialogs.append(panel);
      main.append(bar);
      container.append(footer);
      body.append(container);
      break;
    case "flat":
      container.append(header);
      container.append(content);
      container.append(panel);
      container.append(footer);
      body.append(container);
      break;
    case "outside":
      container.append(header);
      container.append(content);
      container.append(footer);
      body.append(container);
      body.append(panel);
      break;
    case "no_container":
      body.append(content);
      body.append(panel);
      break;
    default:
      throw new Error(`unknown layout ${env.layout}`);
  }
  if (env.no_panel) registry.delete("code-paste-panel");
  if (env.no_answer) registry.delete("feedback-text");
  world.activeElement = env.active === null ? null : registry.get(env.active) ?? null;

  const document = {
    readyState: "loading",
    body,
    get activeElement() { return world.activeElement; },
    getElementById(id) {
      const el = registry.get(id);
      return el && el.inDocument() ? el : null;
    },
    querySelector(selector) { return selector === ".container" && env.layout !== "no_container" ? container : null; },
    querySelectorAll() { return []; },
    contains(el) { return Boolean(el) && el.inDocument(); },
    addEventListener(type, fn) {
      if (type === "keydown") {
        note("doc.listen keydown");
        world.docListeners.push(fn);
      }
    },
    removeEventListener(type, fn) {
      if (type === "keydown") {
        note("doc.unlisten keydown");
        world.docListeners = world.docListeners.filter((other) => other !== fn);
      }
    },
  };

  const readText = () => {
    note("clipboard.read");
    if (env.clipboard === "throws") {
      const error = new Error("denied");
      error.name = "NotAllowedError";
      throw error;
    }
    return new Promise((resolve, reject) => {
      world.pending = { resolve, reject };
    });
  };
  const navigator = { maxTouchPoints: 0, ...PLATFORMS[env.platform] };
  if (env.clipboard === "ok" || env.clipboard === "throws") navigator.clipboard = { readText };
  if (env.clipboard === "no_read") navigator.clipboard = {};

  const sandbox = {
    JSON, Object, Promise, String, URL, Event, Math, Date, Number, Array, Error, Map, Set,
    console: {
      debug() {}, info() {}, log() {}, warn() {},
      error(...args) {
        note(`console.error ${args.map((a) => (typeof a === "string" ? a : (a && a.name) || String(a))).join(" ")}`);
      },
    },
    document,
    location: { href: "http://127.0.0.1:8080/" },
    isSecureContext: env.secure,
    navigator,
    addEventListener() {}, removeEventListener() {},
    fetch: () => Promise.resolve({ ok: true, json: async () => ({}) }),
    setTimeout(fn, ms) {
      const id = world.nextTimer++;
      world.timers.push({ id, fn, ms });
      note(`timer.start ${ms}`);
      return id;
    },
    clearTimeout(id) {
      const at = world.timers.findIndex((timer) => timer.id === id);
      if (at >= 0) {
        note(`timer.clear ${world.timers[at].ms}`);
        world.timers.splice(at, 1);
      }
    },
    selectedImages: [],
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  sandbox.AIIA_I18N = { t: (key) => `t:${key}` };
  sandbox.DOMSecurity = {
    trapTabFocus(_panel, event) { note(`trap ${event.key}`); },
  };
  return { sandbox, trace, note, world, registry, answer, panel, dialog, hint, container, insertBtn, body, El };
}

function loadApp(world) {
  vm.createContext(world.sandbox);
  vm.runInContext(source, world.sandbox, { filename: FILE });
  // The toast is another part of the page. The recording keeps what it was asked to show.
  world.sandbox.showStatus = (message, type) => world.note(`status ${type} ${message}`);
  // Whatever the file did while it loaded is not a step.
  world.trace.length = 0;
  world.world.timers.length = 0;
  world.world.docListeners.length = 0;
  return world.sandbox;
}

const describeEl = (el) => (el ? el.id : null);

function snapshotState(world) {
  const { registry, panel, dialog, hint, answer, world: inner } = world;
  const inert = [];
  for (const el of registry.values()) if (el._inert) inert.push(el.id);
  inert.sort();
  return {
    panel: [...panel.classes].sort(),
    dialog: dialog._value,
    hint_key: hint.attrs.has("data-i18n") ? hint.attrs.get("data-i18n") : null,
    hint_text: hint.textContent,
    inert,
    active: describeEl(inner.activeElement),
    answer: { value: answer._value, caret: answer.selectionStart },
    keydown: inner.docListeners.length,
    timers: inner.timers.map((timer) => timer.ms),
  };
}

// ---- the steps -----------------------------------------------------------------------------

async function settle() {
  for (let i = 0; i < 30; i += 1) await Promise.resolve();
}

function makeError(spec) {
  if (spec === null || spec === undefined) return undefined;
  if (spec.name === "Error") return new Error(spec.message);
  const error = new Error(spec.message ?? "");
  error.name = spec.name;
  return error;
}

async function runScenario(scenario) {
  const world = makeWorld(scenario.env);
  const sandbox = loadApp(world);
  const out = [];
  const record = (op, extra = {}) => {
    const lines = world.trace.splice(0, world.trace.length);
    out.push({ op, trace: lines, state: snapshotState(world), ...extra });
  };
  record("load");
  for (const step of scenario.steps) {
    switch (step.op) {
      case "insert": {
        sandbox.insertCodeFromClipboard();
        await settle();
        record("insert");
        break;
      }
      // A step that waits for something that is not there (a read that nobody started, a timer
      // that does not run) does nothing, and the record says so.
      case "resolve": {
        if (!world.world.pending) {
          record("resolve", { skipped: true });
          break;
        }
        world.world.pending.resolve(step.text);
        world.world.pending = null;
        await settle();
        record("resolve");
        break;
      }
      case "reject": {
        if (!world.world.pending) {
          record("reject", { skipped: true });
          break;
        }
        world.world.pending.reject(makeError(step));
        world.world.pending = null;
        await settle();
        record("reject");
        break;
      }
      case "fire": {
        const at = world.world.timers.findIndex((timer) => timer.ms === step.ms);
        if (at < 0) {
          record("fire", { skipped: true });
          break;
        }
        const [timer] = world.world.timers.splice(at, 1);
        timer.fn();
        await settle();
        record("fire");
        break;
      }
      case "open": {
        sandbox.openCodePasteModal(makeError(step.error));
        record("open");
        break;
      }
      case "close": {
        sandbox.closeCodePasteModal();
        record("close");
        break;
      }
      case "key": {
        const event = {
          type: "keydown",
          key: step.key,
          keyCode: step.keyCode ?? 0,
          isComposing: Boolean(step.isComposing),
          metaKey: Boolean(step.metaKey),
          ctrlKey: Boolean(step.ctrlKey),
          shiftKey: Boolean(step.shiftKey),
          repeat: Boolean(step.repeat),
          defaultPrevented: false,
          preventDefault() { this.defaultPrevented = true; },
        };
        for (const fn of [...world.world.docListeners]) fn(event);
        await settle();
        record("key", { prevented: event.defaultPrevented });
        break;
      }
      case "insert_click": {
        const returned = sandbox.handleCodePasteInsertClick();
        record("insert_click", { returned });
        break;
      }
      case "backdrop": {
        const target = step.on_panel ? world.panel : world.dialog;
        sandbox.handleCodePasteBackdropClick({ target });
        record("backdrop");
        break;
      }
      case "type": {
        world.dialog._value = step.text;
        record("type");
        break;
      }
      case "answer": {
        world.answer._value = step.value;
        world.answer.selectionStart = step.caret;
        world.answer.selectionEnd = step.caret;
        record("answer");
        break;
      }
      case "active": {
        const el = step.id === null ? null : world.registry.get(step.id);
        world.world.activeElement = el ?? null;
        record("active");
        break;
      }
      case "detach": {
        const el = world.registry.get(step.id);
        if (!el) {
          record("detach", { skipped: true });
          break;
        }
        el.detached = true;
        record("detach");
        break;
      }
      case "settle": {
        await settle();
        record("settle");
        break;
      }
      default:
        throw new Error(`unknown step ${step.op}`);
    }
  }
  return out;
}

// ---- pure rules ----------------------------------------------------------------------------

async function plainApp(envPatch = {}) {
  const world = makeWorld({ ...baseEnv, ...envPatch });
  return { world, sandbox: loadApp(world) };
}

const FENCE_TEXTS = [
  "", " ", "   \n\t ", "\n", "\r\n", "x", "x\n", "x\n\n", "\nx", "line one\nline two", "line one\r\nline two\r\n",
  "a\rb\rc", "a\r\n\r\nb", "a\n\rb", "\r\r\n\n",
  "`", "``", "```", "````", "`````", "a`b", "a``b", "a```b", "a````b```c", "```js\ncode\n```", "```js\ncode\n```\n",
  "`a` and ``b`` and ```c```", "x`", "`x", "``` ", " ```", "\n```\n", "``````````", "`` ` ``",
  "const a = `tpl ${b}`;", "echo `date`", "中文注释\n代码", "emoji 😀 line\n", "tab\tindented\n\tmore", "  lead and trail  ",
  "\u00a0", "\u00a0x\u00a0", "\ufeff", "\ufeffx", "\u2028x\u2029", "\u200bx", "\u3000", "\u180e", "\u0085",
  "trailing newline kept\n", "no trailing newline",
];
const FENCE_LANGS = [undefined, "", "js", "python", "c++", "text with space", "中文", null];

const fence = [];
{
  const { sandbox } = await plainApp();
  for (const text of FENCE_TEXTS) {
    for (const lang of FENCE_LANGS) {
      const output = lang === undefined ? sandbox.buildMarkdownCodeFence(text) : sandbox.buildMarkdownCodeFence(text, lang);
      fence.push({ input: { text: enc(text), lang: enc(lang) }, output: enc(output) });
    }
  }
}

const INSERT_CASES = [];
{
  const values = [
    "", "abc", "abc\n", "abc\ndef", "before after", "line\n", "\n", "\nx", "x\n\ny", "a\r\nb", "中文😀尾", "😀", "😀\n😀", "tail ",
  ];
  const codes = [
    "x = 1", "x = 1\n", "x\r\ny", "   \n ", "", "a```b", "``` js\nx\n```", "中文\n", "\n\n", "😀 code",
  ];
  // A caret between the two halves of a pair is not one that a browser gives.
  const splitsPair = (value, c) => c > 0 && c < value.length && /[\ud800-\udbff]/.test(value[c - 1]) && /[\udc00-\udfff]/.test(value[c]);
  for (const value of values) {
    const carets = [...new Set([0, 1, Math.floor(value.length / 2), value.length - 1, value.length].filter((c) => c >= 0 && c <= value.length && !splitsPair(value, c)))];
    for (const caret of carets) {
      for (const code of codes) INSERT_CASES.push({ value, caret, code });
    }
  }
}
const insert = [];
for (const spec of INSERT_CASES) {
  const { world, sandbox } = await plainApp({ answer: { value: spec.value, caret: spec.caret } });
  const returned = sandbox.insertCodeBlockIntoFeedbackTextarea(spec.code);
  insert.push({
    input: { value: enc(spec.value), caret: spec.caret, code: enc(spec.code) },
    returned: enc(returned),
    value: enc(world.answer._value),
    selection: [world.answer.selectionStart, world.answer.selectionEnd],
    trace: world.trace.splice(0, world.trace.length),
  });
}
{
  // No box at all.
  const { world, sandbox } = await plainApp({ no_answer: true });
  const returned = sandbox.insertCodeBlockIntoFeedbackTextarea("x = 1");
  insert.push({
    input: { value: null, caret: 0, code: "x = 1" },
    returned: enc(returned),
    value: null,
    selection: null,
    trace: world.trace.splice(0, world.trace.length),
  });
}

const HINT_ERRORS = [
  undefined, null, { name: "NotAllowedError" }, { name: "NotFoundError" }, { name: "NotAllowedError", message: "x" },
  { name: "Error", message: "ClipboardReadTimeout" }, { name: "Error", message: "ClipboardEmpty" }, { name: "Error", message: "other" },
  { name: "Error" }, { name: "TypeError", message: "ClipboardReadTimeout" }, { name: "SecurityError" }, { name: "AbortError" },
  { name: "" }, {}, { message: "ClipboardReadTimeout" }, { name: "notallowederror" }, { name: "NotAllowedError ", message: "" },
];
const hint = [];
for (const secure of [true, false]) {
  const { sandbox } = await plainApp({ secure });
  for (const spec of HINT_ERRORS) {
    const error = spec === undefined || spec === null ? spec : Object.assign(Object.create(null), spec);
    hint.push({ input: { secure, error: enc(spec) }, output: enc(sandbox.getClipboardFailureHint(error)) });
  }
}

// ---- scenarios -----------------------------------------------------------------------------

const withEnv = (patch, steps) => ({ env: { ...baseEnv, ...patch }, steps });
const key = (name, extra = {}) => ({ op: "key", key: name, ...extra });
const RESOLVE_TEXT = "print(1)\n";

const scenarios = [
  // A read that finishes in time.
  withEnv({}, [{ op: "insert" }, { op: "resolve", text: RESOLVE_TEXT }]),
  withEnv({ answer: { value: "before after", caret: 7 } }, [{ op: "insert" }, { op: "resolve", text: "x = 1" }]),
  withEnv({}, [{ op: "insert" }, { op: "resolve", text: "  \n\t" }]),
  withEnv({}, [{ op: "insert" }, { op: "resolve", text: "" }]),
  withEnv({ no_answer: true }, [{ op: "insert" }, { op: "resolve", text: "x = 1" }]),
  // A read that comes late: the dialog is open already.
  withEnv({}, [{ op: "insert" }, { op: "fire", ms: 1500 }, { op: "resolve", text: RESOLVE_TEXT }]),
  withEnv({}, [{ op: "insert" }, { op: "fire", ms: 1500 }, { op: "type", text: "typed by hand" }, { op: "resolve", text: RESOLVE_TEXT }]),
  withEnv({}, [{ op: "insert" }, { op: "fire", ms: 1500 }, { op: "close" }, { op: "resolve", text: RESOLVE_TEXT }]),
  withEnv({}, [{ op: "insert" }, { op: "fire", ms: 1500 }, { op: "resolve", text: "  \n" }]),
  withEnv({}, [{ op: "insert" }, { op: "fire", ms: 1500 }, { op: "resolve", text: "" }]),
  withEnv({}, [{ op: "insert" }, { op: "fire", ms: 1500 }, { op: "reject", name: "NotAllowedError", message: "x" }]),
  withEnv({}, [{ op: "insert" }, { op: "fire", ms: 1500 }, { op: "fire", ms: 0 }, { op: "resolve", text: RESOLVE_TEXT }, { op: "insert_click" }]),
  // A read that fails.
  withEnv({}, [{ op: "insert" }, { op: "reject", name: "NotAllowedError", message: "denied" }]),
  withEnv({}, [{ op: "insert" }, { op: "reject", name: "NotFoundError", message: "empty" }]),
  withEnv({}, [{ op: "insert" }, { op: "reject", name: "Error", message: "ClipboardEmpty" }]),
  withEnv({}, [{ op: "insert" }, { op: "reject", name: "SecurityError", message: "x" }]),
  withEnv({ secure: false }, [{ op: "insert" }, { op: "reject", name: "NotAllowedError", message: "x" }]),
  withEnv({ secure: false }, [{ op: "insert" }, { op: "fire", ms: 1500 }]),
  withEnv({}, [{ op: "insert" }, { op: "fire", ms: 1500 }]),
  // The clipboard cannot be read at all.
  withEnv({ clipboard: "none" }, [{ op: "insert" }]),
  withEnv({ clipboard: "no_read" }, [{ op: "insert" }]),
  withEnv({ clipboard: "throws" }, [{ op: "insert" }]),
  withEnv({ clipboard: "none", secure: false }, [{ op: "insert" }]),
  // Two reads at once.
  withEnv({}, [{ op: "insert" }, { op: "insert" }, { op: "resolve", text: RESOLVE_TEXT }, { op: "fire", ms: 1500 }]),
  withEnv({}, [{ op: "insert" }, { op: "insert" }, { op: "fire", ms: 1500 }, { op: "fire", ms: 1500 }, { op: "resolve", text: RESOLVE_TEXT }]),
  // The dialog.
  withEnv({}, [{ op: "open" }, { op: "fire", ms: 0 }, { op: "type", text: "x = 1" }, { op: "insert_click" }]),
  withEnv({ answer: { value: "keep", caret: 4 } }, [{ op: "open" }, { op: "type", text: "x = 1" }, { op: "insert_click" }]),
  withEnv({}, [{ op: "open" }, { op: "insert_click" }, { op: "type", text: "  \n " }, { op: "insert_click" }]),
  withEnv({}, [{ op: "open", error: { name: "NotAllowedError" } }, { op: "close" }]),
  withEnv({}, [{ op: "open", error: { name: "Error", message: "ClipboardReadTimeout" } }, { op: "close" }]),
  withEnv({}, [{ op: "open" }, { op: "open", error: { name: "NotFoundError" } }, { op: "close" }]),
  withEnv({ active: "insert-code-btn" }, [{ op: "open" }, { op: "active", id: "code-paste-textarea" }, { op: "open" }, { op: "close" }]),
  withEnv({}, [{ op: "open" }, { op: "type", text: "draft" }, { op: "open" }]),
  withEnv({}, [{ op: "close" }]),
  withEnv({}, [{ op: "close" }, { op: "close" }]),
  withEnv({}, [{ op: "open" }, { op: "close" }, { op: "fire", ms: 0 }]),
  withEnv({}, [{ op: "open" }, { op: "fire", ms: 0 }, { op: "close" }]),
  withEnv({ active: null }, [{ op: "open" }, { op: "close" }]),
  withEnv({ active: "body" }, [{ op: "open" }, { op: "close" }]),
  withEnv({}, [{ op: "open" }, { op: "detach", id: "insert-code-btn" }, { op: "close" }]),
  withEnv({}, [{ op: "open" }, { op: "active", id: "feedback-text" }, { op: "close" }]),
  withEnv({}, [{ op: "open" }, { op: "detach", id: "code-paste-panel" }, { op: "close" }]),
  withEnv({}, [{ op: "open" }, { op: "detach", id: "code-paste-panel" }, { op: "fire", ms: 0 }]),
  withEnv({ no_answer: true, active: null }, [{ op: "open" }, { op: "close" }]),
  withEnv({ has_hint: false }, [{ op: "open", error: { name: "NotAllowedError" } }, { op: "close" }]),
  withEnv({ no_panel: true }, [{ op: "open" }, { op: "insert" }]),
  withEnv({ no_dialog_textarea: true }, [{ op: "open" }]),
  withEnv({ no_panel: true }, [{ op: "close" }]),
  // The rest of the page goes inert behind the dialog, whatever the tree.
  withEnv({ layout: "flat" }, [{ op: "open" }, { op: "close" }]),
  withEnv({ layout: "outside" }, [{ op: "open" }, { op: "close" }]),
  withEnv({ layout: "no_container" }, [{ op: "open" }, { op: "close" }]),
  withEnv({ layout: "nested" }, [{ op: "open" }, { op: "open" }, { op: "close" }]),
  // The keys of the dialog.
  withEnv({}, [{ op: "open" }, key("Escape")]),
  withEnv({}, [{ op: "open" }, key("Escape", { isComposing: true })]),
  withEnv({}, [{ op: "open" }, key("Escape", { keyCode: 229 })]),
  withEnv({}, [{ op: "open" }, key("Process", { keyCode: 229 }), key("Tab", { isComposing: true })]),
  withEnv({}, [{ op: "open" }, { op: "type", text: "x = 1" }, key("Enter", { metaKey: true })]),
  withEnv({}, [{ op: "open" }, { op: "type", text: "x = 1" }, key("Enter", { ctrlKey: true })]),
  withEnv({}, [{ op: "open" }, { op: "type", text: "x = 1" }, key("Enter")]),
  withEnv({ platform: "windows" }, [{ op: "open" }, { op: "type", text: "x = 1" }, key("Enter", { ctrlKey: true })]),
  withEnv({ platform: "windows" }, [{ op: "open" }, { op: "type", text: "x = 1" }, key("Enter", { metaKey: true })]),
  withEnv({ platform: "linux" }, [{ op: "open" }, { op: "type", text: "x = 1" }, key("Enter", { ctrlKey: true })]),
  withEnv({}, [{ op: "open" }, { op: "type", text: "x = 1" }, key("Enter", { metaKey: true, repeat: true })]),
  withEnv({}, [{ op: "open" }, key("Enter", { metaKey: true })]),
  withEnv({}, [{ op: "open" }, { op: "type", text: "x = 1" }, key("Enter", { metaKey: true, isComposing: true })]),
  withEnv({}, [{ op: "open" }, key("Tab"), key("Tab", { shiftKey: true }), key("a"), key("ArrowDown")]),
  withEnv({}, [key("Escape")]),
  withEnv({}, [{ op: "open" }, { op: "close" }, key("Escape")]),
  withEnv({}, [{ op: "open" }, key("Escape"), { op: "open" }, key("Escape")]),
  // The backdrop.
  withEnv({}, [{ op: "open" }, { op: "backdrop", on_panel: false }]),
  withEnv({}, [{ op: "open" }, { op: "backdrop", on_panel: true }]),
  withEnv({}, [{ op: "backdrop", on_panel: true }]),
  // An answer that ends, or does not end, with a line break.
  withEnv({ answer: { value: "line\n", caret: 5 } }, [{ op: "open" }, { op: "type", text: "a = 1" }, { op: "insert_click" }]),
  withEnv({ answer: { value: "line", caret: 4 } }, [{ op: "open" }, { op: "type", text: "a = 1" }, { op: "insert_click" }]),
  withEnv({ answer: { value: "\nrest", caret: 0 } }, [{ op: "open" }, { op: "type", text: "a = 1" }, { op: "insert_click" }]),
  withEnv({ answer: { value: "head\nrest", caret: 5 } }, [{ op: "open" }, { op: "type", text: "a``b" }, { op: "insert_click" }]),
  withEnv({ answer: { value: "😀 x", caret: 3 } }, [{ op: "open" }, { op: "type", text: "a = 1" }, { op: "insert_click" }]),
];

// Random scenarios, to meet orders of events that nobody wrote down.
const r = rng(0x70a5);
const KEY_NAMES = ["Escape", "Enter", "Tab", "a", "Process", "ArrowDown"];
function randomStep() {
  const roll = r.next();
  if (roll < 0.14) return { op: "insert" };
  if (roll < 0.24) return { op: "resolve", text: r.pick([RESOLVE_TEXT, "", "  ", "x = 1", "a```b\n", "😀"]) };
  if (roll < 0.30) return { op: "reject", name: r.pick(["NotAllowedError", "NotFoundError", "Error", "SecurityError"]), message: r.pick(["ClipboardEmpty", "ClipboardReadTimeout", "other"]) };
  if (roll < 0.40) return { op: "fire", ms: r.pick([1500, 0]) };
  if (roll < 0.47) return { op: "open", error: r.pick([null, { name: "NotAllowedError" }, { name: "Error", message: "ClipboardEmpty" }]) };
  if (roll < 0.54) return { op: "close" };
  if (roll < 0.70) {
    return {
      op: "key", key: r.pick(KEY_NAMES), keyCode: r.pick([0, 0, 229]), isComposing: r.chance(0.1),
      metaKey: r.chance(0.4), ctrlKey: r.chance(0.4), repeat: r.chance(0.2),
    };
  }
  if (roll < 0.76) return { op: "insert_click" };
  if (roll < 0.80) return { op: "backdrop", on_panel: r.chance(0.5) };
  if (roll < 0.88) return { op: "type", text: r.pick(["", "  ", "x = 1", "code `a`", "```", "多行\n代码"]) };
  if (roll < 0.92) return { op: "active", id: r.pick(["insert-code-btn", "feedback-text", "code-paste-textarea", "body", null]) };
  if (roll < 0.95) return { op: "answer", value: r.pick(["", "abc", "abc\n", "x\ny"]), caret: 0 };
  if (roll < 0.97) return { op: "detach", id: r.pick(["insert-code-btn", "feedback-text"]) };
  return { op: "settle" };
}
for (let index = 0; index < 150; index += 1) {
  const answerValue = r.pick(["", "abc", "abc\n", "line one\nline two", "😀"]);
  const env = {
    ...baseEnv,
    secure: r.chance(0.8),
    clipboard: r.pick(["ok", "ok", "ok", "ok", "none", "no_read", "throws"]),
    platform: r.pick(["mac", "windows", "linux"]),
    layout: r.pick(["nested", "nested", "flat", "outside", "no_container"]),
    has_hint: r.chance(0.9),
    no_panel: r.chance(0.04),
    no_dialog_textarea: r.chance(0.04),
    no_answer: r.chance(0.05),
    active: r.pick(["insert-code-btn", "feedback-text", "body", null]),
    answer: { value: answerValue, caret: r.int(0, answerValue.length) },
  };
  // A caret inside a pair of UTF-16 units is not one that a browser gives.
  if (env.answer.value === "😀" && env.answer.caret === 1) env.answer.caret = 2;
  const length = r.int(4, 16);
  const steps = [];
  for (let n = 0; n < length; n += 1) steps.push(randomStep());
  scenarios.push({ env, steps });
}

const recorded = [];
for (const scenario of scenarios) {
  recorded.push({ env: scenario.env, steps: scenario.steps, snapshots: await runScenario(scenario) });
}

writeVectors("ui_code_paste", {
  source: "src/ai_intervention_agent/static/js/app.js",
  recorded_by: "tools/golden/js/ui_code_paste.mjs",
  node: process.version,
  fence,
  insert,
  hint,
  scenarios: recorded,
});
