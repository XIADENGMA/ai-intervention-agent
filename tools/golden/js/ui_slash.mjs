// Records the slash picker of `slash-commands.js`.
//
//     LC_ALL=en_US.UTF-8 node tools/golden/js/ui_slash.mjs
//
// Writes contract/vectors/ui_slash.json(.gz). Replayed by
// crates/aiia-ui-core/tests/vectors_ui_slash.rs.
//
// The recorder runs the real file in a Node `vm` context against a small fake document. The file
// keeps its scoring helpers inside an IIFE, so the recorder adds one line that lists `scoreItem`,
// `isSubsequence` and `boundaryIndex` next to the public functions. Nothing else changes.
//
// Sections:
//
// * `constants`: the numbers and texts of the file, read from its text.
// * `trigger`: `findTrigger` over a caret at every place of many texts.
// * `normalize`: `normalizeItems` over catalogues of every shape, and the cap of 2,000.
// * `score`, `subsequence`, `boundary`, `rank`: the search.
// * `endpoint`, `labels`: the address of the catalogue and the texts that depend on `AIIA_I18N`.
// * `scripts`: lists of operations (typing, keys, pointer, focus, time, answers of the server)
//   against the real file. Each step records the state of the document that a user could see.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { enc, PAGE_JS, requireEnUs, rng, unique, writeVectors } from "./_ui.mjs";

requireEnUs();

const FILE = path.join(PAGE_JS, "slash-commands.js");
const source = fs.readFileSync(FILE, "utf8");
const HELPER_MARKER = "\n  const api = {\n    ATTRIBUTE,";
if (!source.includes(HELPER_MARKER)) throw new Error("slash-commands.js changed: the helper list has no place to go");
const patched = source.replace(
  HELPER_MARKER,
  "\n  const api = {\n    __helpers: { scoreItem, isSubsequence, boundaryIndex },\n    ATTRIBUTE,",
);

const r = rng(0x51a5c0);
const data = { recorded_by: "tools/golden/js/ui_slash.mjs", node: process.version };

// --- a small fake document

const captureFlag = (options) => options === true || !!(options && options.capture);

class FakeEvent {
  constructor(type, init = {}) {
    this.type = type;
    this.bubbles = false;
    this.cancelable = true;
    Object.assign(this, init);
    this.target = null;
    this.currentTarget = null;
    this.defaultPrevented = false;
    this.stopped = false;
    this.immediate = false;
  }
  preventDefault() {
    this.defaultPrevented = true;
  }
  stopPropagation() {
    this.stopped = true;
  }
  stopImmediatePropagation() {
    this.stopped = true;
    this.immediate = true;
  }
}

class FakeNode {
  constructor(tag, env) {
    this.env = env;
    this.nodeType = tag === "#fragment" ? 11 : tag === "#document" ? 9 : 1;
    this.tagName = String(tag).toUpperCase();
    this.children = [];
    this.parentNode = null;
    this.attrs = {};
    this.listeners = [];
    this.style = {};
    this.hidden = false;
    this.className = "";
    this.id = "";
    this.title = "";
    this._text = "";
    this.scrollTop = 0;
    this.offsetTop = 0;
    this.offsetHeight = 20;
    this.clientHeight = 100;
  }
  get isConnected() {
    let node = this;
    while (node.parentNode) node = node.parentNode;
    return node === this.env.document;
  }
  get textContent() {
    return this.children.length ? this.children.map((child) => child.textContent).join("") : this._text;
  }
  set textContent(value) {
    for (const child of this.children) child.parentNode = null;
    this.children = [];
    this._text = String(value);
  }
  setAttribute(name, value) {
    this.attrs[name] = String(value);
  }
  getAttribute(name) {
    return Object.prototype.hasOwnProperty.call(this.attrs, name) ? this.attrs[name] : null;
  }
  hasAttribute(name) {
    return Object.prototype.hasOwnProperty.call(this.attrs, name);
  }
  removeAttribute(name) {
    delete this.attrs[name];
  }
  appendChild(child) {
    if (child.nodeType === 11) {
      for (const inner of [...child.children]) this.appendChild(inner);
      child.children = [];
      return child;
    }
    if (child.parentNode) child.parentNode.removeChild(child);
    child.parentNode = this;
    this.children.push(child);
    return child;
  }
  removeChild(child) {
    const index = this.children.indexOf(child);
    if (index >= 0) this.children.splice(index, 1);
    child.parentNode = null;
    return child;
  }
  contains(node) {
    for (let n = node; n; n = n.parentNode) if (n === this) return true;
    return false;
  }
  closest(selector) {
    const wanted = selector.replace(/^\./, "");
    for (let n = this; n && n.nodeType === 1; n = n.parentNode) {
      if (String(n.className).split(/\s+/).includes(wanted)) return n;
    }
    return null;
  }
  addEventListener(type, fn, options) {
    this.listeners.push({ type, fn, capture: captureFlag(options) });
  }
  removeEventListener(type, fn, options) {
    const capture = captureFlag(options);
    this.listeners = this.listeners.filter((l) => !(l.type === type && l.fn === fn && l.capture === capture));
  }
  // Capture from the root down, the target, then the bubble back up when the event bubbles.
  dispatchEvent(event) {
    event.target = this;
    const path = [];
    for (let n = this; n; n = n.parentNode) path.unshift(n);
    const run = (node, capture, atTarget) => {
      for (const l of [...node.listeners]) {
        if (l.type !== event.type) continue;
        if (!atTarget && l.capture !== capture) continue;
        event.currentTarget = node;
        l.fn.call(node, event);
        if (event.immediate) return true;
      }
      return false;
    };
    for (let i = 0; i < path.length - 1; i += 1) {
      if (run(path[i], true, false) || event.stopped) return !event.defaultPrevented;
    }
    if (run(this, false, true) || event.stopped || !event.bubbles) return !event.defaultPrevented;
    for (let i = path.length - 2; i >= 0; i -= 1) {
      if (run(path[i], false, false) || event.stopped) break;
    }
    return !event.defaultPrevented;
  }
}

class FakeTextarea extends FakeNode {
  constructor(env, slash) {
    super("textarea", env);
    this.value = "";
    this.selectionStart = 0;
    this.selectionEnd = 0;
    this.disabled = false;
    this.readOnly = false;
    this.rect = { left: 100, top: 500, right: 700, bottom: 600, width: 600, height: 100 };
    if (slash) this.attrs["data-aiia-slash-commands"] = "";
  }
  // A browser sends `focusout` to the element that loses the focus.
  focus() {
    const doc = this.env.document;
    const before = doc.activeElement;
    if (before === this) return;
    if (before && before.tagName === "TEXTAREA") before.dispatchEvent(new FakeEvent("focusout", { bubbles: true }));
    doc.activeElement = this;
  }
  blur() {
    const doc = this.env.document;
    if (doc.activeElement !== this) return;
    this.dispatchEvent(new FakeEvent("focusout", { bubbles: true }));
    doc.activeElement = doc.body;
  }
  setSelectionRange(start, end) {
    this.selectionStart = start;
    this.selectionEnd = end;
  }
  setRangeText(text, start, end, mode) {
    const from = start === undefined ? this.selectionStart : start;
    const to = end === undefined ? this.selectionEnd : end;
    this.value = this.value.slice(0, from) + text + this.value.slice(to);
    const caret = from + text.length;
    if (mode === "end") {
      this.selectionStart = caret;
      this.selectionEnd = caret;
    }
  }
  getBoundingClientRect() {
    const rect = this.rect;
    return { ...rect, x: rect.left, y: rect.top };
  }
}

const CATALOG = [
  { name: "alpha-skill", insert: "alpha-skill", description: "First skill about reviewing code", kind: "skill", source: "~/.cursor/skills" },
  { name: "CTF Web", insert: "ctf-web", description: "Web exploitation helper", kind: "skill", source: "~/.codex/skills" },
  { name: "review", insert: "review", description: "Review the staged changes", kind: "command", source: "~/.cursor/commands" },
  { name: "release-notes", insert: "release-notes", description: "Summarise the changelog", kind: "command", source: "" },
  { name: "reverse-engineering", insert: "reverse-engineering", description: "", kind: "skill", source: "~/.cursor/skills" },
  { insert: "plan", description: "Plan the work" },
  { name: "Plan Mode", insert: "plan-mode", description: "Think first", kind: "other", source: "x" },
  { name: "日本語", insert: "nihongo", description: "中文说明", kind: "skill", source: "" },
  { name: "emoji", insert: "😀-fun", description: "", kind: "skill", source: "" },
  { name: "git.commit", insert: "git.commit", description: "Commit", kind: "command", source: "" },
];
const SMALL_CATALOG = [
  { name: "review", insert: "review", description: "Review", kind: "command", source: "" },
  { name: "Rebase", insert: "rebase", description: "", kind: "skill", source: "~" },
  { insert: "new-one" },
];

const I18N_MODES = {
  absent: undefined,
  echo: { t: (key) => key },
  translated: { t: (key) => `T:${key}` },
  empty: { t: () => "" },
  throws: {
    t() {
      throw new Error("no catalogue");
    },
  },
  nonstring: { t: () => 5 },
  no_t: {},
  mixed: { t: (key) => (key === "aiia.slash.listLabel" ? "Liste" : key) },
};

// --- the environment

function makeEnv(config = {}) {
  const env = {
    now: config.start ?? 1_000_000,
    fetchCalls: [],
    // The answer that each call of `fetch` got, in order. The replay reads it, so that the default
    // answers need not be known to it.
    fetchLog: [],
    pending: [],
    timers: [],
    nextTimer: 1,
    plan: (config.fetches ?? []).slice(),
  };
  const document = new FakeNode("#document", env);
  env.document = document;
  const html = new FakeNode("html", env);
  html.clientHeight = 800;
  const body = new FakeNode("body", env);
  document.appendChild(html);
  html.appendChild(body);
  document.documentElement = html;
  document.body = body;
  document.activeElement = body;
  document.visibilityState = "visible";
  document.createElement = (tag) => new FakeNode(tag, env);
  document.createDocumentFragment = () => new FakeNode("#fragment", env);
  const find = (node, id) => {
    if (node.id === id) return node;
    for (const child of node.children) {
      const hit = find(child, id);
      if (hit) return hit;
    }
    return null;
  };
  document.getElementById = (id) => find(document, id);
  // The page tries `execCommand` first and falls back to `setRangeText`. Every mode ends in the
  // same text and caret, which the scripts check.
  document.execCommand = (command, _ui, text) => {
    if (command !== "insertText") return false;
    if (config.exec === "throw") throw new Error("blocked");
    if (config.exec === "noop") return false;
    if (config.exec === "lies") return true;
    const target = document.activeElement;
    if (!target || target.tagName !== "TEXTAREA") return false;
    target.value = target.value.slice(0, target.selectionStart) + text + target.value.slice(target.selectionEnd);
    const caret = target.selectionStart + text.length;
    target.selectionStart = caret;
    target.selectionEnd = caret;
    target.dispatchEvent(new FakeEvent("input", { bubbles: true }));
    return true;
  };

  const win = {
    innerWidth: 1000,
    innerHeight: 800,
    visualViewport: null,
    listeners: [],
    document,
    Event: FakeEvent,
    Date: { now: () => env.now },
    console: { log() {}, info() {}, debug() {}, warn() {}, error() {} },
    addEventListener(type, fn, options) {
      this.listeners.push({ type, fn, capture: captureFlag(options) });
    },
    removeEventListener(type, fn, options) {
      const capture = captureFlag(options);
      this.listeners = this.listeners.filter((l) => !(l.type === type && l.fn === fn && l.capture === capture));
    },
    setTimeout(fn, ms) {
      const id = env.nextTimer++;
      env.timers.push({ id, fn, due: env.now + ms });
      return id;
    },
    clearTimeout(id) {
      env.timers = env.timers.filter((t) => t.id !== id);
    },
    AbortController: class {
      constructor() {
        this.signal = {
          aborted: false,
          listeners: [],
          addEventListener(_type, fn) {
            this.listeners.push(fn);
          },
        };
      }
      abort() {
        this.signal.aborted = true;
        for (const fn of this.signal.listeners) fn();
      }
    },
    fetch(url, init) {
      env.fetchCalls.push({
        url,
        cache: init.cache,
        credentials: init.credentials,
        signal: init.signal !== undefined,
      });
      const entry = env.plan.length > 0 ? env.plan.shift() : { kind: "ok", payload: { skills: CATALOG } };
      env.fetchLog.push(entry);
      return respond(env, entry, init.signal);
    },
  };
  if (config.i18n && I18N_MODES[config.i18n] !== undefined) win.AIIA_I18N = I18N_MODES[config.i18n];
  if (config.server && config.server.element) {
    const meta = new FakeNode("meta", env);
    meta.id = "aiia-config";
    if (config.server.url !== null && config.server.url !== undefined) meta.setAttribute("data-server-url", config.server.url);
    body.appendChild(meta);
  }
  env.win = win;
  env.other = new FakeNode("div", env);
  body.appendChild(env.other);
  env.fields = [];
  const count = config.fields ?? 1;
  for (let i = 0; i < count; i += 1) {
    const field = new FakeTextarea(env, !(config.plain && config.plain.includes(i)));
    body.appendChild(field);
    env.fields.push(field);
  }
  vm.createContext(win);
  win.window = win;
  win.globalThis = win;
  vm.runInContext(patched, win, { filename: FILE });
  env.api = win.AIIASlashCommands;
  env.popup = () => body.children.find((c) => String(c.className).split(/\s+/).includes("aiia-slash-popup")) || null;
  return env;
}

function response(entry) {
  return {
    ok: entry.kind !== "http",
    status: entry.kind === "http" ? entry.status : 200,
    json: () => (entry.kind === "badjson" ? Promise.reject(new Error("json")) : Promise.resolve(entry.payload)),
  };
}

function respond(env, entry, signal) {
  switch (entry.kind) {
    case "throw":
      throw new Error("sync");
    case "reject":
      return Promise.reject(new Error("net"));
    case "hang":
      return new Promise((resolve, reject) => {
        const slot = { resolve, reject, signal };
        env.pending.push(slot);
        if (signal) {
          signal.addEventListener("abort", () => {
            env.pending = env.pending.filter((p) => p !== slot);
            reject(new Error("abort"));
          });
        }
      });
    default:
      return Promise.resolve(response(entry));
  }
}

async function flush() {
  for (let i = 0; i < 8; i += 1) await new Promise((resolve) => setImmediate(resolve));
}

// Move the clock. A timer fires when the clock reaches it, with the clock set to its time.
async function advance(env, ms) {
  const target = env.now + ms;
  for (;;) {
    const due = env.timers.filter((t) => t.due <= target).sort((a, b) => a.due - b.due || a.id - b.id);
    if (due.length === 0) break;
    const timer = due[0];
    env.timers = env.timers.filter((t) => t !== timer);
    env.now = Math.max(env.now, timer.due);
    timer.fn();
    await flush();
  }
  env.now = target;
}

// --- what a user can see after a step

function rowParts(row) {
  const head = row.children[0];
  const parts = { token: head.children[0].textContent, label: null, badge: null, description: null };
  for (const span of head.children.slice(1)) {
    if (span.className === "aiia-slash-label") parts.label = span.textContent;
    if (span.className === "aiia-slash-kind") parts.badge = span.textContent;
  }
  for (const child of row.children.slice(1)) {
    if (child.className === "aiia-slash-desc") parts.description = child.textContent;
  }
  return parts;
}

function snapshot(env, detail) {
  const popup = env.popup();
  const open = env.api.isOpen();
  const rows = popup ? popup.children : [];
  const out = {
    open,
    active: env.api.getActiveIndex(),
    tokens: rows.map((row) => rowParts(row).token),
    selected: rows.findIndex((row) => row.getAttribute("aria-selected") === "true"),
    label: popup ? popup.getAttribute("aria-label") : null,
    fields: env.fields.map((field) => ({
      value: field.value,
      start: field.selectionStart,
      end: field.selectionEnd,
      focused: env.document.activeElement === field,
      aria: {
        controls: field.getAttribute("aria-controls"),
        activedescendant: field.getAttribute("aria-activedescendant"),
        autocomplete: field.getAttribute("aria-autocomplete"),
      },
    })),
    fetches: env.fetchCalls.length,
    pending: env.pending.length,
    now: env.now,
  };
  if (detail) {
    out.rows = rows.map((row) => ({
      id: row.id,
      selected: row.getAttribute("aria-selected"),
      title: row.title,
      ...rowParts(row),
    }));
  }
  return out;
}

// --- one operation

async function perform(env, op) {
  const field = () => env.fields[op.field ?? 0];
  const popup = env.popup();
  const isOpen = env.api.isOpen();
  const rowNode = () => {
    if (!isOpen || op.row >= popup.children.length) return null;
    const row = popup.children[op.row];
    // The pointer may hit the row itself or the first span in it. The page reads the row with
    // `closest`, so both must work.
    return op.inner ? row.children[0] : row;
  };
  switch (op.op) {
    case "type": {
      const target = field();
      target.focus();
      target.value = op.value;
      target.selectionStart = op.start;
      target.selectionEnd = op.end ?? op.start;
      target.dispatchEvent(new FakeEvent("input", { bubbles: true }));
      return {};
    }
    case "select": {
      const target = field();
      target.setSelectionRange(op.start, op.end ?? op.start);
      target.dispatchEvent(new FakeEvent(op.event, { bubbles: true }));
      return {};
    }
    // The text or the selection changes and the page hears nothing, as when a script sets `value`.
    case "silent": {
      const target = field();
      if (op.value !== undefined) target.value = op.value;
      target.selectionStart = op.start;
      target.selectionEnd = op.end ?? op.start;
      return {};
    }
    case "key": {
      const target = op.target === "other" ? env.other : field();
      const event = new FakeEvent("keydown", {
        key: op.key,
        bubbles: true,
        shiftKey: !!op.shift,
        altKey: !!op.alt,
        ctrlKey: !!op.ctrl,
        metaKey: !!op.meta,
        isComposing: !!op.composing,
        keyCode: op.key_code ?? 0,
      });
      target.dispatchEvent(event);
      return { prevented: event.defaultPrevented, stopped: event.immediate };
    }
    case "composition_end":
      field().dispatchEvent(new FakeEvent("compositionend", { bubbles: true }));
      return {};
    case "focus":
      field().focus();
      return {};
    case "blur":
      field().blur();
      return {};
    case "set_flags": {
      const target = field();
      target.disabled = !!op.disabled;
      target.readOnly = !!op.read_only;
      return {};
    }
    case "pointer_down": {
      let target;
      if (op.on === "field") target = field();
      else if (op.on === "body") target = env.document.body;
      else if (op.on === "other") target = env.other;
      else if (op.on === "gap") target = isOpen ? popup : null;
      else target = rowNode();
      if (!target) return { skipped: true };
      target.dispatchEvent(new FakeEvent("pointerdown", { bubbles: true }));
      return {};
    }
    case "pointer_up":
      env.document.body.dispatchEvent(new FakeEvent(op.cancel ? "pointercancel" : "pointerup", { bubbles: true }));
      return {};
    case "hover": {
      const target = rowNode();
      if (!target) return { skipped: true };
      target.dispatchEvent(new FakeEvent("mousemove", { bubbles: true, clientX: op.x, clientY: op.y }));
      return {};
    }
    case "click_row": {
      const target = rowNode();
      if (!target) return { skipped: true };
      target.dispatchEvent(new FakeEvent("click", { bubbles: true }));
      return {};
    }
    // A click on the list between its rows.
    case "click_gap":
      if (!isOpen) return { skipped: true };
      popup.dispatchEvent(new FakeEvent("click", { bubbles: true }));
      return {};
    case "visibility":
      env.document.visibilityState = op.state;
      env.document.dispatchEvent(new FakeEvent("visibilitychange"));
      return {};
    case "time":
      await advance(env, op.ms);
      return {};
    case "settle": {
      const slot = env.pending.shift();
      if (!slot) return { skipped: true };
      if (op.result.kind === "reject") slot.reject(new Error("net"));
      else slot.resolve(response(op.result));
      return {};
    }
    case "open":
      env.api.open(field());
      return {};
    case "reset":
      env.api.reset();
      return {};
    default:
      throw new Error(`unknown op ${op.op}`);
  }
}

async function runScript(name, config, ops) {
  const env = makeEnv(config);
  const steps = [];
  for (const op of ops) {
    const result = await perform(env, op);
    await flush();
    steps.push({ op, ...result, after: snapshot(env, config.detail) });
  }
  return { name, config, fetch_log: env.fetchLog, steps };
}

// A random script chooses each operation after it has seen the last state.
const VALUES = [
  "", "/", "/r", "/re", "/rev", "/review", "/review ", "/review x", "x /re", "x /re y", "hi\n/re", "/re\tmore",
  "/a/b", "/ re", "//", "hello", "/CTF", "/ctf-w", "/Plan", "/pl", "/😀", "/é", "/zzz", "/日本", "/git.", "/.", "/-",
  `/${"a".repeat(64)}`, `/${"a".repeat(65)}`, "/re/", " /re", "/re  ", "\u3000/re",
];
const KEYS = [
  "ArrowDown", "ArrowUp", "Enter", "Tab", "Escape", "ArrowLeft", "a", "Backspace", "Home", "PageDown", " ",
];
const SERVER_ANSWERS = [
  { kind: "ok", payload: { skills: CATALOG } },
  { kind: "ok", payload: { skills: SMALL_CATALOG } },
  { kind: "ok", payload: { skills: [] } },
  { kind: "ok", payload: {} },
  { kind: "ok", payload: null },
  { kind: "ok", payload: [] },
  { kind: "ok", payload: { skills: "x" } },
  { kind: "http", status: 500 },
  { kind: "reject" },
  { kind: "badjson" },
  { kind: "hang" },
  { kind: "throw" },
];
const TIMES = [0, 1000, 5000, 5001, 14999, 15000, 15001, 59999, 60000, 60001, 120000];

// The offsets, in code units, where a caret can sit: between whole code points.
function caretMarks(text) {
  const marks = [0];
  let at = 0;
  for (const ch of text) {
    at += ch.length;
    marks.push(at);
  }
  return marks;
}

function randomOp(rand, env, last) {
  const open = last ? last.open : false;
  const fields = env.fields.length;
  const field = fields > 1 && rand.chance(0.4) ? 1 : 0;
  const roll = rand.next();
  if (roll < 0.28) {
    const value = rand.pick(VALUES);
    const marks = caretMarks(value);
    const start = rand.chance(0.6) ? value.length : rand.pick(marks);
    const end = rand.chance(0.12) ? rand.pick(marks.filter((mark) => mark >= start)) : start;
    return { op: "type", field, value, start, end };
  }
  if (roll < 0.36) {
    const marks = caretMarks(env.fields[field].value);
    const start = rand.pick(marks);
    const end = rand.chance(0.1) ? rand.pick(marks.filter((mark) => mark >= start)) : start;
    return { op: "select", field, start, end, event: rand.chance(0.5) ? "keyup" : "click" };
  }
  if (roll < 0.6) {
    const key = rand.pick(KEYS);
    const op = { op: "key", field, key };
    if (rand.chance(0.12)) op.target = "other";
    if (rand.chance(0.12)) op.shift = true;
    if (rand.chance(0.08)) op.ctrl = true;
    if (rand.chance(0.06)) op.meta = true;
    if (rand.chance(0.05)) op.alt = true;
    if (rand.chance(0.05)) op.composing = true;
    if (rand.chance(0.04)) op.key_code = 229;
    return op;
  }
  if (roll < 0.72 && open) {
    const rows = last.tokens.length;
    const row = rand.int(0, rows - 1);
    const pick = rand.next();
    if (pick < 0.4) return { op: "hover", row, x: rand.int(0, 3), y: rand.int(0, 3), inner: rand.chance(0.3) };
    if (pick < 0.55) return { op: "click_row", row, inner: rand.chance(0.3) };
    if (pick < 0.65) return { op: "click_gap" };
    if (pick < 0.75) return { op: "pointer_down", on: "row", row };
    if (pick < 0.8) return { op: "pointer_down", on: "gap" };
    return { op: "pointer_up", cancel: rand.chance(0.3) };
  }
  if (roll < 0.76) return { op: "pointer_down", on: rand.pick(["field", "body", "other"]), field };
  if (roll < 0.8) return { op: "pointer_up" };
  if (roll < 0.88) return { op: "time", ms: rand.pick(TIMES) };
  if (roll < 0.92) return { op: "settle", result: rand.pick(SERVER_ANSWERS.filter((a) => a.kind !== "hang" && a.kind !== "throw")) };
  if (roll < 0.95) return { op: rand.pick(["focus", "blur"]), field };
  if (roll < 0.965) return { op: "visibility", state: rand.pick(["hidden", "visible"]) };
  if (roll < 0.98) return { op: "open", field };
  if (roll < 0.985) return { op: "reset" };
  if (roll < 0.995) {
    const value = rand.pick(VALUES);
    const marks = caretMarks(value);
    const start = rand.pick(marks);
    return { op: "silent", field, value, start, end: rand.chance(0.3) ? rand.pick(marks.filter((mark) => mark >= start)) : start };
  }
  return { op: "set_flags", field, disabled: rand.chance(0.4), read_only: rand.chance(0.4) };
}

async function runRandom(name, config, rand, steps) {
  const env = makeEnv(config);
  const out = [];
  let last = null;
  for (let i = 0; i < steps; i += 1) {
    const op = randomOp(rand, env, last);
    const result = await perform(env, op);
    await flush();
    last = snapshot(env, config.detail);
    out.push({ op, ...result, after: last });
  }
  return { name, config, fetch_log: env.fetchLog, steps: out };
}

// --- the sections

const helperEnv = makeEnv();
const api = helperEnv.api;
const helpers = api.__helpers;

// constants, read from the text of the file
{
  const constants = {};
  for (const match of source.matchAll(/^ {2}const ([A-Z_]+) = ('[^']*'|\d+)$/gm)) {
    constants[match[1]] = match[2].startsWith("'") ? match[2].slice(1, -1) : Number(match[2]);
  }
  const fallback = /const FALLBACK_TEXT = (\{[^}]*\})/.exec(source);
  if (!fallback) throw new Error("FALLBACK_TEXT moved");
  constants.FALLBACK_TEXT = vm.runInNewContext(`(${fallback[1]})`);
  const env = makeEnv({ fields: 1 });
  env.fields[0].value = "/re";
  env.fields[0].selectionStart = env.fields[0].selectionEnd = 3;
  env.api.open(env.fields[0]);
  await flush();
  const call = env.fetchCalls[0];
  constants.fetch_init = { cache: call.cache, credentials: call.credentials, signal: call.signal };
  constants.attribute = api.ATTRIBUTE;
  data.constants = constants;
}

// trigger
{
  const texts = [
    "", "/", "/a", "/ab", "/ab cd", "ab /cd", "ab/cd", "/a/b", "//", "/ /", " /a", "/a ", "/a\t/b", "a /b/c d",
    "x\n/y", "/\u3000z", "/\u00a0z", "/\u200bz", "/\ufeffz", "\u2028/q", "/é", "/😀", "😀/😀", "/😀😀", "/a😀b",
    "/ab\u0301c", "/日本語", "//a", "/a//", "a/", "/a/", "/-", "/_", "/.", "/:", "/x y /z w",
    `/${"a".repeat(64)}`, `/${"a".repeat(65)}`, `/${"😀".repeat(32)}`, `/${"😀".repeat(33)}`,
    `/${"a".repeat(64)}b`, `x /${"a".repeat(70)}`,
    "/\ud83d", "\ud83d/a", "/a\ude00", "/\ude00\ud83d", "x\ud83d /a",
  ];
  const tricky = [..."/ab \t\n\u00a0\u3000-_.:😀é"];
  for (let i = 0; i < 400; i += 1) {
    const length = r.int(0, 10);
    let text = "";
    for (let j = 0; j < length; j += 1) text += r.pick(tricky);
    texts.push(text);
  }
  const cases = [];
  for (const value of unique(texts)) {
    const length = value.length;
    for (let caret = 0; caret <= length; caret += 1) cases.push({ value, caret });
    cases.push({ value, caret: length + 1 }, { value, caret: length + 7 });
  }
  data.trigger = cases.map(({ value, caret }) => {
    const found = api.findTrigger(value, caret);
    return {
      value: enc(value),
      caret,
      out: found === null ? null : { start: found.start, end: found.end, query: enc(found.query) },
    };
  });
}

// the items of a catalogue
function itemOut(item) {
  return {
    name: enc(item.name),
    insert: enc(item.insert),
    description: enc(item.description),
    kind: item.kind,
    source: enc(item.source),
    search_insert: enc(item.searchInsert),
    search_name: enc(item.searchName),
    search_description: enc(item.searchDescription),
  };
}

// A Rust string cannot hold a lone surrogate, and the browser boundary turns one into U+FFFD. The
// search vectors therefore cut texts at whole code points. A caret inside an emoji is the one way
// that the page itself could make a lone surrogate, and a browser does not put a caret there. The
// `trigger` section keeps every caret, because its offsets do not depend on the difference.
const points = (text) => Array.from(text);
const cut = (text, from, count) => points(text).slice(from, from + count).join("");
const ALPHABET = ["a", "b", "c", "-", "_", ".", ":", "😀", "é", "Σ", "İ", "A", "B", "ß", "x"];
function word(rand, min, max, extra = []) {
  const length = rand.int(min, max);
  let out = "";
  for (let i = 0; i < length; i += 1) out += rand.pick([...ALPHABET, ...extra]);
  return out;
}

// normalize
{
  const entries = [
    ...CATALOG,
    null, true, false, 0, 5, "text", [], [1, 2], {}, { insert: 5 }, { insert: null }, { insert: [] }, { insert: {} },
    { insert: "" }, { insert: "   " }, { insert: " a b " }, { insert: " ab " }, { insert: "a/b" }, { insert: "/ab" },
    { insert: "ab/" }, { insert: "a\tb" }, { insert: "a\nb" }, { insert: "\u00a0ab\u00a0" }, { insert: "\ufeffab" },
    { insert: "a\u200bb" }, { insert: "a\u3000b" }, { insert: "\u3000ab\u3000" }, { insert: "Ab" },
    { insert: "ab", name: "" }, { insert: "ab", name: 5 }, { insert: "ab", name: null }, { insert: "ab", name: " " },
    { insert: "ab", name: "Label" }, { insert: "ab", description: 5 }, { insert: "ab", description: "D" },
    { insert: "ab", kind: "command" }, { insert: "ab", kind: "Command" }, { insert: "ab", kind: "skill" },
    { insert: "ab", kind: 5 }, { insert: "ab", kind: null }, { insert: "ab", source: 5 }, { insert: "ab", source: "S" },
    { insert: "İstanbul", name: "ΑΣ", description: "ΑΣ Σ" }, { insert: "ß", name: "STRASSE" },
    { insert: "ab", extra: 1 }, { Insert: "ab" }, { insert: "ab", __proto__: { insert: "x" } },
  ];
  const raws = [];
  for (const entry of entries) raws.push([entry]);
  raws.push([], entries, [...entries].reverse());
  for (const odd of [null, undefined, true, 0, 3, "", "abc", {}, { length: 2 }, { skills: [] }]) raws.push(odd);
  data.normalize = raws.map((raw) => ({
    raw: enc(raw === undefined ? null : raw),
    out: api.normalizeItems(raw).map(itemOut),
  }));
  // The cap: invalid entries do not count, valid ones stop at 2,000.
  data.normalize_cap = [
    { count: 10, every: 0 },
    { count: 1999, every: 0 },
    { count: 2000, every: 0 },
    { count: 2001, every: 0 },
    { count: 2100, every: 3 },
    { count: 3500, every: 2 },
    { count: 5000, every: 0 },
  ].map(({ count, every }) => {
    const raw = [];
    for (let i = 0; i < count; i += 1) {
      raw.push(every > 0 && i % every === 0 ? { insert: "bad name" } : { insert: `s${i}`, kind: i % 2 ? "command" : "skill" });
    }
    const items = api.normalizeItems(raw);
    return {
      count,
      every,
      kept: items.length,
      first: items.length ? items[0].insert : null,
      last: items.length ? items[items.length - 1].insert : null,
    };
  });
}

// score, subsequence and boundary
{
  const cases = [];
  const words = ["review", "release-notes", "a.b.c", "x:y:z", "foo_bar", "pre-plan", "plan", "😀-ab", "é-é", "ab", "a"];
  for (const insert of words) {
    for (const needle of ["", "r", "re", "rev", "review", "ev", "notes", "b", "ab", "y", "plan", "pla", "lan", "😀", "ab-", "é", "é-", "zz", "e-e", "rn", "pn"]) {
      cases.push({ entry: { insert, name: "", description: "A plan of notes" }, needle });
      cases.push({ entry: { insert: "zzz", name: insert, description: "" }, needle });
      cases.push({ entry: { insert: "zzz", name: "q", description: insert }, needle });
    }
  }
  for (let i = 0; i < 1500; i += 1) {
    const insert = word(r, 1, 8).replace(/\s/g, "");
    const entry = { insert, name: r.chance(0.5) ? "" : word(r, 1, 8), description: r.chance(0.4) ? "" : word(r, 0, 12, [" "]) };
    cases.push({ entry, needle: word(r, 0, 4).toLowerCase() });
    if (r.chance(0.5)) {
      const start = r.int(0, points(insert).length);
      cases.push({ entry, needle: cut(insert, start, r.int(1, 4)).toLowerCase() });
    }
  }
  // The caps of 100: long prefixes, late matches, long names.
  for (const pad of [0, 1, 50, 99, 100, 101, 150, 300]) {
    const long = "x".repeat(pad);
    cases.push({ entry: { insert: `${long}ab` }, needle: "x" });
    cases.push({ entry: { insert: `${long}-ab` }, needle: "ab" });
    cases.push({ entry: { insert: `${long}ab` }, needle: "ab" });
    cases.push({ entry: { insert: `a${long}b` }, needle: "ab" });
    cases.push({ entry: { insert: `😀${long}-ab` }, needle: "ab" });
  }
  data.score = unique(cases).map(({ entry, needle }) => {
    const [item] = api.normalizeItems([entry]);
    return { entry: enc(entry), needle: enc(needle), out: helpers.scoreItem(item, needle) };
  });

  const pairs = [];
  for (let i = 0; i < 1200; i += 1) {
    const haystack = word(r, 0, 10);
    const needle = r.chance(0.6) ? word(r, 0, 4) : points(haystack).filter(() => r.chance(0.5)).join("");
    pairs.push({ needle, haystack });
  }
  // Two different emoji can supply the units of a third: the page compares units.
  pairs.push(
    { needle: "\u{1F600}", haystack: "\u{1F5E0}\u{10E00}" },
    { needle: "\u{1F600}", haystack: "\u{1F601}\u{1F600}" },
    { needle: "\u{1F600}", haystack: "\u{1F601}" },
    { needle: "", haystack: "" },
    { needle: "a", haystack: "" },
  );
  data.subsequence = unique(pairs).map(({ needle, haystack }) => ({
    needle: enc(needle),
    haystack: enc(haystack),
    out: helpers.isSubsequence(needle, haystack),
  }));
  const boundaries = [];
  for (let i = 0; i < 1200; i += 1) {
    const haystack = word(r, 0, 10);
    const start = r.int(0, points(haystack).length);
    const needle = r.chance(0.5) ? cut(haystack, start, r.int(0, 3)) : word(r, 0, 3);
    boundaries.push({ haystack, needle });
  }
  boundaries.push(
    { haystack: "ab-cd", needle: "cd" },
    { haystack: "-cd", needle: "cd" },
    { haystack: "a-", needle: "" },
    { haystack: "😀-cd", needle: "cd" },
    { haystack: "😀😀:cd", needle: "cd" },
    { haystack: "a-b-c", needle: "c" },
  );
  data.boundary = unique(boundaries).map(({ haystack, needle }) => ({
    haystack: enc(haystack),
    needle: enc(needle),
    out: helpers.boundaryIndex(haystack, needle),
  }));
}

// rank
{
  const names = [
    "review", "release-notes", "reverse-engineering", "ctf-web", "alpha_skill", "a.b.c", "x:y:z", "Foo-Bar", "foo", "bar",
    "😀-ab", "é-é", "ΑΣ", "İstanbul", "ab", "a", "zzz", "plan", "plan-mode", "pre-plan", "my.plan.x", "xplanx",
    "git-commit", "commit", "Review", "REVIEW-2", "re-view", "re_view", "re.view", "re:view",
  ];
  const queries = [
    "", "r", "re", "R", "RE", "Rev", "review", "REVIEW", "view", "-", "plan", "pla", "lan", "x", "ab", "😀", "é", "Σ", "σ", "ς", "ας", "ΑΣ",
    "i", "İ", "ß", "ss", "ge", "gc", "cm", "zz", "!", "foo-b", "Foo-Bar", "a.b", "b.c", "x:y", "notes", "a b", "  ",
  ];
  const limits = [undefined, 0, -1, 1, 2, 3, 5, 300, 1000];
  const cases = [];
  for (let i = 0; i < 700; i += 1) {
    const count = r.int(0, 18);
    const raw = [];
    for (let j = 0; j < count; j += 1) {
      const insert = r.chance(0.7) ? r.pick(names) : word(r, 1, 6);
      raw.push({
        insert,
        name: r.chance(0.6) ? "" : r.chance(0.5) ? r.pick(names) : word(r, 1, 6),
        description: r.chance(0.5) ? "" : `${r.pick(names)} ${word(r, 0, 5, [" "])}`,
        kind: r.chance(0.3) ? "command" : "skill",
      });
    }
    const query = r.chance(0.7) ? r.pick(queries) : word(r, 0, 4);
    const limit = r.pick(limits);
    cases.push({ raw, query, limit });
  }
  // The same ranking over the whole catalogue of the tests.
  for (const query of queries) for (const limit of [undefined, 3]) cases.push({ raw: CATALOG, query, limit });
  data.rank = cases.map(({ raw, query, limit }) => {
    const items = api.normalizeItems(raw);
    const ranked = api.rankItems(items, query, limit);
    return {
      raw: enc(raw),
      query: enc(query),
      limit: limit === undefined ? null : limit,
      order: ranked.map((item) => items.indexOf(item)),
    };
  });
}

// endpoint
{
  const servers = [
    { element: false },
    { element: true, url: null },
    { element: true, url: "" },
    { element: true, url: "http://host:8080" },
    { element: true, url: "http://host:8080/" },
    { element: true, url: "http://host:8080///" },
    { element: true, url: "/" },
    { element: true, url: "//" },
    { element: true, url: "/base/path/" },
    { element: true, url: "x/ /" },
    { element: true, url: " /" },
    { element: true, url: "http://例え.jp/" },
  ];
  data.endpoint = [];
  for (const server of servers) {
    const env = makeEnv({ server });
    env.fields[0].value = "/re";
    env.fields[0].selectionStart = env.fields[0].selectionEnd = 3;
    env.api.open(env.fields[0]);
    await flush();
    data.endpoint.push({ server: enc(server), url: enc(env.fetchCalls[0].url) });
  }
}

// labels: the list label and the badge of a command row, for each stub of `AIIA_I18N`
{
  data.labels = [];
  for (const mode of Object.keys(I18N_MODES)) {
    const env = makeEnv({ i18n: mode, detail: true });
    const field = env.fields[0];
    field.focus();
    field.value = "/re";
    field.selectionStart = field.selectionEnd = 3;
    field.dispatchEvent(new FakeEvent("input", { bubbles: true }));
    await flush();
    const popup = env.popup();
    data.labels.push({
      mode,
      list: popup.getAttribute("aria-label"),
      badges: popup.children.map((row) => rowParts(row).badge),
    });
  }
}

// scripts
{
  const T = (value, start = value.length, end = start, field = 0) => ({ op: "type", field, value, start, end });
  const K = (key, extra = {}) => ({ op: "key", field: 0, key, ...extra });
  const hand = [];
  hand.push(["open, filter, accept with Enter", { detail: true }, [
    T("/"), T("/r"), T("/re"), T("/rev"), K("Enter"), T("/review ", 8), T("hi /re there", 6), K("Enter"),
  ]]);
  hand.push(["Tab accepts, arrows wrap", { detail: true }, [
    T("/re"), K("ArrowDown"), K("ArrowDown"), K("ArrowDown"), K("ArrowDown"), K("ArrowUp"), K("ArrowUp"), K("Tab"),
  ]]);
  hand.push(["the end of a word is swallowed with its space or tab only", {}, [
    T("/re more", 3), K("Enter"), T("/re\tmore", 3), K("Enter"), T("/re  more", 3), K("Enter"), T("/re\nmore", 3), K("Enter"),
    T("a /review b", 5), K("Enter"), T("/re", 3), K("Enter"),
  ]]);
  hand.push(["accept in front of the word that already reads the same", {}, [
    T("/review x", 7), K("Enter"), T("/review x", 7, 7), K("Tab"),
  ]]);
  hand.push(["Escape dismisses the same word only", {}, [
    T("/re"), K("Escape"), T("/re"), { op: "select", field: 0, start: 3, event: "keyup" }, T("/rev"), T("/re"), K("Escape"),
    T("x"), T("/re"),
  ]]);
  hand.push(["keys that the list leaves alone", {}, [
    T("/re"), K("ArrowDown", { shift: true }), K("ArrowUp", { alt: true }), K("Enter", { shift: true }), K("Enter", { ctrl: true }),
    T("/re"), K("Enter", { meta: true }), T("/re"), K("Tab", { shift: true }), K("Tab", { ctrl: true }), K("a"),
    K("Enter", { composing: true }), K("Enter", { key_code: 229 }), K("Escape", { shift: true }), T("/re"), K("Enter", { target: "other" }),
  ]]);
  hand.push(["Escape ignores modifiers, other keys pass", {}, [
    T("/re"), K("Escape", { ctrl: true }), T("/re"), K("Escape", { composing: true }), K("Escape", { key_code: 229 }),
    T("/re"), K("Home"), K("Backspace"), K(" "), K("Delete"),
  ]]);
  hand.push(["a failed load backs off for 15 seconds", {
    fetches: [{ kind: "http", status: 500 }, { kind: "reject" }, { kind: "ok", payload: { skills: CATALOG } }],
  }, [
    T("/re"), T("/r"), { op: "time", ms: 14000 }, T("/re"), { op: "time", ms: 999 }, T("/rev"), { op: "time", ms: 2 }, T("/re"),
    { op: "time", ms: 20000 }, T("/r"), T("/rev"),
  ]]);
  hand.push(["the catalogue is fresh for 60 seconds, then it refreshes in the background", {
    detail: true,
    fetches: [{ kind: "ok", payload: { skills: CATALOG } }, { kind: "ok", payload: { skills: SMALL_CATALOG } }],
  }, [
    T("/re"), { op: "time", ms: 59999 }, T("/re"), K("ArrowDown"), { op: "time", ms: 1 }, T("/rev"), T("/r"), T("/re"),
  ]]);
  hand.push(["a refresh that fails keeps the old catalogue", {
    fetches: [{ kind: "ok", payload: { skills: CATALOG } }, { kind: "http", status: 503 }, { kind: "ok", payload: { skills: SMALL_CATALOG } }],
  }, [
    T("/re"), { op: "time", ms: 61000 }, T("/re"), T("/r"), { op: "time", ms: 14000 }, T("/re"), { op: "time", ms: 2000 }, T("/re"),
  ]]);
  hand.push(["an empty answer closes the list and waits", {
    fetches: [{ kind: "ok", payload: { skills: [] } }, { kind: "ok", payload: { skills: CATALOG } }],
  }, [
    T("/re"), T("/r"), { op: "time", ms: 61000 }, T("/re"), T("/rev"),
  ]]);
  hand.push(["a request that hangs is aborted after 5 seconds", {
    fetches: [{ kind: "hang" }, { kind: "ok", payload: { skills: CATALOG } }],
  }, [
    T("/re"), T("/rev"), { op: "time", ms: 4999 }, T("/rev"), { op: "time", ms: 1 }, T("/rev"), { op: "time", ms: 15000 }, T("/rev"),
  ]]);
  hand.push(["a request that hangs is settled by the server", {
    fetches: [{ kind: "hang" }],
  }, [
    T("/re"), T("/rev"), { op: "settle", result: { kind: "ok", payload: { skills: CATALOG } } }, T("/re"),
  ]]);
  hand.push(["focus leaves while the answer is on its way", {
    fetches: [{ kind: "hang" }],
  }, [
    T("/re"), { op: "blur", field: 0 }, { op: "settle", result: { kind: "ok", payload: { skills: CATALOG } } }, T("/re"),
  ]]);
  hand.push(["a refresh finishes after the list moved to the other box", {
    fields: 2,
    fetches: [{ kind: "ok", payload: { skills: CATALOG } }, { kind: "hang" }],
  }, [
    T("/re"), { op: "time", ms: 61000 }, T("/re"), T("/re", 3, 3, 1), { op: "settle", result: { kind: "ok", payload: { skills: SMALL_CATALOG } } },
    T("/re", 3, 3, 1),
  ]]);
  hand.push(["two boxes, one list", { fields: 2 }, [
    T("/re"), T("/pl", 3, 3, 1), { op: "focus", field: 0 }, { op: "open", field: 0 }, { op: "open", field: 1 }, T("x", 1, 1, 1),
  ]]);
  hand.push(["a box that has no attribute, a disabled box, a read only box, a selection", { fields: 2, plain: [1] }, [
    T("/re"), T("/re", 3, 3, 1), { op: "open", field: 1 }, { op: "set_flags", field: 0, disabled: true }, { op: "open", field: 0 },
    { op: "set_flags", field: 0, read_only: true }, { op: "open", field: 0 }, { op: "set_flags", field: 0 }, { op: "open", field: 0 },
    { op: "select", field: 0, start: 0, end: 3, event: "keyup" }, { op: "select", field: 0, start: 3, end: 3, event: "click" },
  ]]);
  hand.push(["pointer: a press inside keeps the list through the blur", { detail: true }, [
    T("/re"), { op: "pointer_down", on: "row", row: 1 }, { op: "blur", field: 0 }, { op: "pointer_up" }, { op: "focus", field: 0 },
    T("/re"), { op: "blur", field: 0 }, T("/re"), { op: "pointer_down", on: "body" }, T("/re"), { op: "pointer_down", on: "field" },
    { op: "pointer_down", on: "other" }, T("/re"), { op: "pointer_down", on: "row", row: 0 }, { op: "pointer_up", cancel: true },
    { op: "pointer_down", on: "row", row: 0 }, { op: "click_row", row: 0 },
  ]]);
  hand.push(["the first hover at the start position of the page does nothing", {}, [
    T("/re"), { op: "hover", row: 1, x: -1, y: -1 }, { op: "hover", row: 1, x: 0, y: 0 }, { op: "hover", row: 2, x: 0, y: 0 },
  ]]);
  hand.push(["hover moves the highlight, the same place does nothing", {}, [
    T("/re"), { op: "hover", row: 1, x: 5, y: 5 }, K("ArrowUp"), { op: "hover", row: 1, x: 5, y: 5 }, { op: "hover", row: 1, x: 6, y: 5 },
    { op: "hover", row: 0, x: 6, y: 5 }, { op: "hover", row: 0, x: 6, y: 6, inner: true }, { op: "hover", row: 7, x: 1, y: 1 },
    { op: "hover", row: 1, x: -1, y: -1 },
  ]]);
  hand.push(["click on a row accepts it", {}, [
    T("/re"), { op: "click_row", row: 1 }, T("go /pl now", 6), { op: "click_row", row: 0, inner: true }, T("/re"),
    { op: "select", field: 0, start: 0, end: 3, event: "click" }, { op: "click_row", row: 0 },
  ]]);
  hand.push(["a click after the text moved on closes without an edit", {}, [
    T("/re"), { op: "type", field: 0, value: "hello", start: 5, end: 5 }, { op: "click_row", row: 0 },
  ]]);
  hand.push(["a key or a click after the text changed without an event", {}, [
    T("/re"), { op: "silent", field: 0, value: "hello", start: 5 }, K("Enter"), T("/re"), { op: "silent", field: 0, value: "hello", start: 5 },
    { op: "click_row", row: 0 }, T("/re"), { op: "silent", field: 0, value: "/re", start: 0, end: 3 }, K("Tab"), T("/re"),
    { op: "silent", field: 0, start: 1, end: 3 }, { op: "click_row", row: 1 }, T("/re"), { op: "silent", field: 0, value: "/rev", start: 4 },
    K("Enter"), T("/re"), { op: "silent", field: 0, value: "x /re", start: 5 }, K("Enter"), T("/re"), { op: "silent", field: 0, value: "", start: 0 }, K("Escape"),
  ]]);
  hand.push(["a press or a click between the rows", {}, [
    T("/re"), { op: "pointer_down", on: "gap" }, { op: "blur", field: 0 }, { op: "click_gap" }, { op: "focus", field: 0 }, T("/re"),
    { op: "pointer_down", on: "gap" }, { op: "pointer_up" }, { op: "blur", field: 0 }, T("/re"), { op: "pointer_down", on: "gap" },
    { op: "click_gap" }, { op: "blur", field: 0 },
  ]]);
  hand.push(["reset forgets a dismissal", {}, [
    T("/re"), K("Escape"), { op: "reset" }, T("/re"), K("Escape"), T("/re"), { op: "time", ms: 100 }, { op: "reset" }, T("/re"),
  ]]);
  hand.push(["the page hides and shows", {}, [
    T("/re"), { op: "visibility", state: "visible" }, { op: "visibility", state: "hidden" }, T("/re"), { op: "visibility", state: "visible" },
  ]]);
  hand.push(["composition end opens the list", {}, [
    { op: "type", field: 0, value: "/re", start: 3, end: 3 }, { op: "key", field: 0, key: "Escape" }, { op: "composition_end", field: 0 },
    T("/rev"), { op: "composition_end", field: 0 },
  ]]);
  hand.push(["reset forgets the catalogue", {}, [
    T("/re"), { op: "reset" }, T("/re"), T("/rev"),
  ]]);
  // `open` does not move the focus. The list can go to a box that the page did not focus, with the same word
  // in it. The page closes the old list first, so the highlight starts again at the top and a press that was
  // held in the old list no longer counts.
  hand.push(["the list moves to a box that was not focused", { fields: 2, detail: true }, [
    T("/re"), { op: "silent", field: 1, value: "/re", start: 3 }, K("ArrowDown"), K("ArrowDown"),
    { op: "pointer_down", on: "row", row: 2 }, { op: "open", field: 1 }, { op: "key", field: 1, key: "ArrowDown" },
    { op: "silent", field: 0, value: "/re", start: 3 }, { op: "open", field: 0 }, { op: "blur", field: 0 },
  ]]);
  // A press in the list is forgotten when the list closes for another reason. The next blur then closes it.
  hand.push(["a close before the pointer is released clears the press", { detail: true }, [
    T("/re"), { op: "pointer_down", on: "row", row: 0 }, { op: "visibility", state: "hidden" },
    T("/re"), { op: "blur", field: 0 }, { op: "focus", field: 0 },
    T("/re"), { op: "pointer_down", on: "row", row: 1 }, K("Escape"), T("/rev"), { op: "blur", field: 0 },
  ]]);
  hand.push(["answers of every shape", {
    fetches: [
      { kind: "ok", payload: {} }, { kind: "ok", payload: null }, { kind: "ok", payload: [] }, { kind: "ok", payload: { skills: "x" } },
      { kind: "badjson" }, { kind: "throw" }, { kind: "ok", payload: { skills: [{ insert: "reg" }, null, { insert: "a b" }] } },
    ],
  }, [
    T("/re"), { op: "time", ms: 16000 }, T("/re"), { op: "time", ms: 16000 }, T("/re"), { op: "time", ms: 16000 }, T("/re"),
    { op: "time", ms: 16000 }, T("/re"), { op: "time", ms: 16000 }, T("/re"), { op: "time", ms: 16000 }, T("/re"),
    { op: "time", ms: 16000 }, T("/re"), T("/reg"),
  ]]);
  hand.push(["a request that cannot start", {
    fetches: [{ kind: "throw" }, { kind: "ok", payload: { skills: CATALOG } }],
  }, [
    T("/re"), { op: "time", ms: 16000 }, T("/re"),
  ]]);
  hand.push(["a catalogue of one that matches nothing", {
    fetches: [{ kind: "ok", payload: { skills: [{ insert: "zzz" }] } }],
  }, [
    T("/re"), T("/z"), T("/re"), K("Enter"),
  ]]);
  hand.push(["the query length limit", {}, [
    T(`/${"a".repeat(64)}`), T(`/${"a".repeat(65)}`), T(`/${"r".repeat(3)}`), T("/re"),
  ]]);
  hand.push(["text with emoji and CJK", { detail: true }, [
    T("你好 😀 /ctf", 9), K("Enter"), T("😀/😀"), T("/😀", 3), K("Tab"), T("/日本"), T("/nih", 4), K("Enter"),
  ]]);
  for (const mode of ["native", "noop", "throw", "lies"]) {
    hand.push([`insertion by execCommand mode ${mode}`, { exec: mode }, [
      T("/re"), K("Enter"), T("a /review b", 5), K("Tab"), T("/re"), { op: "click_row", row: 1 },
    ]]);
  }
  for (const mode of Object.keys(I18N_MODES)) {
    hand.push([`translations ${mode}`, { i18n: mode, detail: true }, [T("/re"), K("ArrowDown")]]);
  }
  data.scripts = [];
  for (const [name, config, ops] of hand) data.scripts.push(await runScript(name, config, ops));

  const randomConfigs = [
    {},
    { fields: 2 },
    { fields: 2, plain: [1] },
    { fetches: [{ kind: "http", status: 500 }, { kind: "ok", payload: { skills: CATALOG } }] },
    { fetches: [{ kind: "hang" }, { kind: "ok", payload: { skills: SMALL_CATALOG } }, { kind: "reject" }] },
    { fetches: [{ kind: "ok", payload: { skills: SMALL_CATALOG } }, { kind: "ok", payload: { skills: CATALOG } }] },
    { fetches: [{ kind: "reject" }, { kind: "hang" }, { kind: "ok", payload: { skills: [] } }] },
    // A clock at 1 is the earliest that the page can use: it takes 0 for "never", and with 0 an empty answer
    // makes the file ask again forever. `Date.now()` is never 0 in a browser.
    { start: 1 },
  ];
  for (let i = 0; i < 120; i += 1) {
    const config = { ...randomConfigs[i % randomConfigs.length] };
    data.scripts.push(await runRandom(`random ${i}`, config, rng(0x7a11 + i * 7919), 18));
  }
}

writeVectors("ui_slash", data);
