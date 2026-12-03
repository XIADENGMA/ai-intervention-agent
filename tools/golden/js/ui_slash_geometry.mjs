// Records where the slash list goes and how it scrolls, in `static/js/slash-commands.js`:
// `position()` and `revealRow()`.
//
//     node tools/golden/js/ui_slash_geometry.mjs
//
// Writes contract/vectors/ui_slash_geometry.json(.gz). The Rust replay is
// crates/aiia-ui-core/tests/vectors_ui_slash_geometry.rs.
//
// The picker rules (trigger, search, keys, pointer) are recorded by `ui_slash.mjs`. That recorder
// runs without a visual viewport and leaves the placing of the list out. This one runs the same
// real file in a `vm` context against a small fake page in which the answer box has a rectangle,
// the window has a size, and the visual viewport may be there or not. It opens the list the way a
// reader does (the answer box holds `/re` and the catalogue has twelve skills) and reads back what
// `position()` wrote to the list.
//
// Sections:
//
// * `place`: the answer box rectangle, the size of the window or of the visual viewport, and the
//   height of the document, against what the list does (closes, or the style that it gets).
// * `reveal`: rows of a given height in a list of a given height, a start of the scroll, and a
//   run of Arrow keys, against the scroll position after each key.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, rng, writeVectors } from "./_ui.mjs";

const FILE = path.join(PAGE_JS, "slash-commands.js");
const source = fs.readFileSync(FILE, "utf8");
// Twelve skills that all match `/re`, so that the list has rows to scroll through.
const SKILLS = Array.from({ length: 12 }, (_, index) => `re${String(index).padStart(2, "0")}`);

// ---- the fake page -------------------------------------------------------------------------

class Node {
  constructor(tag) {
    this.nodeType = 1;
    this.tagName = tag.toUpperCase();
    this.children = [];
    this.parentNode = null;
    this.attrs = new Map();
    this.style = {};
    this.className = "";
    this.id = "";
    this.hidden = false;
    this.title = "";
    this._text = "";
    this.scrollTop = 0;
    this.clientHeight = 0;
    this.listeners = [];
  }
  get isConnected() { return this.connected === true; }
  get textContent() { return this._text; }
  set textContent(text) {
    if (text === "") this.children = [];
    this._text = text;
  }
  appendChild(child) {
    if (child.isFragment) {
      for (const inner of child.children) this.appendChild(inner);
      child.children = [];
      return child;
    }
    child.parentNode = this;
    child.connected = this.connected === true;
    this.children.push(child);
    return child;
  }
  removeChild(child) {
    this.children = this.children.filter((other) => other !== child);
    child.parentNode = null;
  }
  setAttribute(name, value) { this.attrs.set(name, String(value)); }
  removeAttribute(name) { this.attrs.delete(name); }
  getAttribute(name) { return this.attrs.has(name) ? this.attrs.get(name) : null; }
  hasAttribute(name) { return this.attrs.has(name); }
  addEventListener(type, fn) { this.listeners.push({ type, fn }); }
  removeEventListener() {}
  contains(other) {
    for (let node = other; node; node = node.parentNode) if (node === this) return true;
    return false;
  }
  closest() { return null; }
  focus() {}
}

function makeWorld(layout) {
  const documentListeners = [];
  const windowListeners = [];
  const viewportListeners = [];
  const body = new Node("body");
  body.connected = true;

  const textarea = new Node("textarea");
  textarea.connected = true;
  textarea.setAttribute("data-aiia-slash-commands", "");
  textarea.value = "/re";
  textarea.selectionStart = 3;
  textarea.selectionEnd = 3;
  textarea.disabled = false;
  textarea.readOnly = false;
  textarea.getBoundingClientRect = () => {
    const { left, top, width, height } = layout.rect;
    return { left, top, width, height, right: left + width, bottom: top + height, x: left, y: top };
  };
  body.appendChild(textarea);

  const document = {
    body,
    activeElement: textarea,
    visibilityState: "visible",
    documentElement: { get clientHeight() { return layout.clientHeight; } },
    createElement: (tag) => {
      const node = new Node(tag);
      // A row of the list reports the place that the layout gives it.
      Object.defineProperty(node, "offsetTop", {
        get() {
          const index = Number(node.getAttribute("data-index"));
          return Number.isInteger(index) ? layout.rowTop(index) : 0;
        },
      });
      Object.defineProperty(node, "offsetHeight", {
        get() {
          return node.getAttribute("data-index") === null ? 0 : layout.rowHeight;
        },
      });
      return node;
    },
    createDocumentFragment: () => {
      const fragment = new Node("fragment");
      fragment.isFragment = true;
      return fragment;
    },
    getElementById: () => null,
    addEventListener: (type, fn, capture) => documentListeners.push({ type, fn, capture }),
    removeEventListener: () => {},
    execCommand: () => false,
  };
  const visualViewport = layout.viewport
    ? {
        get offsetLeft() { return layout.viewport.left; },
        get offsetTop() { return layout.viewport.top; },
        get width() { return layout.viewport.width; },
        get height() { return layout.viewport.height; },
        addEventListener: (type, fn) => viewportListeners.push({ type, fn }),
        removeEventListener: () => {},
      }
    : undefined;
  const sandbox = {
    JSON, Object, Promise, String, Number, Math, Date, Array, Error, Map, Set, Event: class { constructor(type, init = {}) { this.type = type; Object.assign(this, init); } },
    console: { log() {}, info() {}, warn() {}, error() {}, debug() {} },
    document,
    get innerWidth() { return layout.windowSize.width; },
    get innerHeight() { return layout.windowSize.height; },
    visualViewport,
    addEventListener: (type, fn) => windowListeners.push({ type, fn }),
    removeEventListener: () => {},
    fetch: () => Promise.resolve({ ok: true, json: async () => ({ skills: SKILLS.map((insert) => ({ insert, name: insert })) }) }),
    setTimeout, clearTimeout,
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  sandbox.AbortController = class { constructor() { this.signal = {}; } abort() {} };
  vm.createContext(sandbox);
  vm.runInContext(source, sandbox, { filename: FILE });
  return { sandbox, document, textarea, documentListeners, windowListeners, viewportListeners };
}

async function settle() {
  for (let i = 0; i < 30; i += 1) await Promise.resolve();
}

const defaultLayout = () => ({
  rect: { left: 20, top: 400, width: 600, height: 120 },
  windowSize: { width: 800, height: 700 },
  viewport: null,
  clientHeight: 700,
  rowHeight: 30,
  rowTop: (index) => index * 30,
});

async function openList(layout) {
  const world = makeWorld(layout);
  world.sandbox.AIIASlashCommands.open(world.textarea);
  await settle();
  return world;
}

function popupOf(world) {
  return world.document.body.children.find((node) => node.className === "aiia-slash-popup") ?? null;
}

// ---- place ---------------------------------------------------------------------------------

const place = [];

async function recordPlace(spec) {
  const layout = {
    ...defaultLayout(),
    rect: spec.rect,
    windowSize: spec.window,
    viewport: spec.viewport,
    clientHeight: spec.clientHeight,
  };
  const world = await openList(layout);
  const popup = popupOf(world);
  const open = world.sandbox.AIIASlashCommands.isOpen();
  const style = {};
  for (const key of ["left", "width", "maxHeight", "top", "bottom"]) style[key] = popup && key in popup.style ? popup.style[key] : null;
  place.push({
    input: {
      rect: spec.rect,
      window: spec.window,
      viewport: spec.viewport,
      client_height: spec.clientHeight,
    },
    open,
    style: open ? style : null,
  });
}

const rect = (left, top, width, height) => ({ left, top, width, height });
const win = (width, height) => ({ width, height });
const view = (left, top, width, height) => ({ left, top, width, height });

const named = [
  // A plain desktop page, the box low enough that the list opens above it, or high enough below.
  [rect(20, 400, 600, 120), win(800, 700), null, 700],
  [rect(20, 100, 600, 120), win(800, 700), null, 700],
  [rect(20, 300, 600, 120), win(800, 700), null, 700],
  [rect(20, 20, 600, 120), win(800, 1200), null, 1200],
  // A list that does not fit in either direction: the room is never less than the minimum.
  [rect(20, 30, 600, 640), win(800, 700), null, 700],
  [rect(20, 20, 600, 660), win(800, 700), null, 700],
  // Width: narrower than the minimum, wider than the maximum, wider than the window.
  [rect(20, 100, 100, 50), win(800, 700), null, 700],
  [rect(20, 100, 260, 50), win(800, 700), null, 700],
  [rect(20, 100, 561, 50), win(800, 700), null, 700],
  [rect(20, 100, 2000, 50), win(800, 700), null, 700],
  [rect(20, 100, 300, 50), win(200, 700), null, 700],
  [rect(20, 100, 300, 50), win(270, 700), null, 700],
  // The left edge: before the window, beyond the right side.
  [rect(-100, 100, 300, 50), win(800, 700), null, 700],
  [rect(700, 100, 300, 50), win(800, 700), null, 700],
  [rect(-3.5, 100, 300, 50), win(800, 700), null, 700],
  // Out of the view: the list closes.
  [rect(20, -200, 300, 100), win(800, 700), null, 700],
  [rect(20, -100, 300, 100), win(800, 700), null, 700],
  [rect(20, 700, 300, 100), win(800, 700), null, 700],
  [rect(-300, 100, 300, 100), win(800, 700), null, 700],
  [rect(800, 100, 300, 100), win(800, 700), null, 700],
  [rect(-299.5, 100, 300, 100), win(800, 700), null, 700],
  // No size at all: the list closes. A width or a height alone is enough to stay.
  [rect(20, 100, 0, 0), win(800, 700), null, 700],
  [rect(20, 100, 0, 50), win(800, 700), null, 700],
  [rect(20, 100, 300, 0), win(800, 700), null, 700],
  // Rounding: halves and fractions.
  [rect(20.5, 100.5, 300.5, 50.5), win(800, 700), null, 700],
  [rect(20.4, 100.4, 300.4, 50.4), win(800, 700), null, 700],
  [rect(20.5, 400.5, 300.5, 50.5), win(800, 700), null, 700],
  [rect(-0.5, 100, 300, 50), win(800, 700), null, 700],
  [rect(-0.4, 100, 300, 50), win(800, 700), null, 700],
  [rect(20, 100, 300, 50), win(800, 700), null, 699.5],
  [rect(20, 100, 300, 50), win(800, 700), null, 700.5],
  // A visual viewport (a phone with its keyboard up, or a zoomed page).
  [rect(10, 100, 300, 60), win(390, 844), view(0, 0, 390, 844), 844],
  [rect(10, 100, 300, 60), win(390, 844), view(0, 0, 390, 400), 844],
  [rect(10, 100, 300, 60), win(390, 844), view(0, 0, 390, 300), 844],
  [rect(10, 500, 300, 60), win(390, 844), view(0, 0, 390, 400), 844],
  [rect(10, 500, 300, 60), win(390, 844), view(0, 200, 390, 400), 844],
  [rect(10, 100, 300, 60), win(390, 844), view(0, 200, 390, 400), 844],
  [rect(10, 100, 300, 60), win(390, 844), view(50, 0, 200, 400), 844],
  [rect(10, 100, 300, 60), win(390, 844), view(0, 0, 195, 422), 844],
  [rect(10, 100, 300, 60), win(390, 844), view(100.5, 50.5, 195.5, 300.5), 844],
  [rect(250, 100, 300, 60), win(390, 844), view(0, 0, 390, 400), 844],
  [rect(250, 100, 300, 60), win(390, 844), view(100, 0, 200, 400), 844],
  [rect(10, 100, 300, 60), win(390, 844), view(0, 0, 200, 0), 844],
  [rect(10, 100, 300, 60), win(390, 844), view(0, 0, 0, 400), 844],
  [rect(10, 100, 300, 60), win(390, 844), view(0, 0, 100, 400), 844],
  // The viewport of the page and the window disagree: the viewport wins.
  [rect(10, 100, 300, 60), win(1000, 1000), view(0, 0, 390, 400), 400],
  [rect(10, 100, 300, 60), win(1000, 1000), view(0, 0, 390, 400), 1000],
  [rect(10, 100, 300, 60), win(1000, 1000), view(0, 0, 390, 400), 0],
];

for (const [rectSpec, windowSize, viewport, clientHeight] of named) {
  await recordPlace({ rect: rectSpec, window: windowSize, viewport, clientHeight });
}

const r = rng(0x5105);
const fraction = () => r.pick([0, 0, 0, 0.25, 0.5, 0.75, 0.4, 0.6]);
const coord = (lo, hi) => r.int(lo, hi) + fraction();
for (let index = 0; index < 1400; index += 1) {
  const windowSize = r.pick([win(320, 568), win(375, 667), win(390, 844), win(768, 1024), win(1024, 768), win(1440, 900), win(1920, 1080)]);
  let viewport = null;
  if (r.chance(0.55)) {
    const width = Math.max(1, windowSize.width - r.int(0, windowSize.width - 1) * (r.chance(0.3) ? 1 : 0));
    const height = Math.max(1, windowSize.height - r.int(0, windowSize.height - 1) * (r.chance(0.6) ? 1 : 0));
    viewport = view(r.chance(0.3) ? coord(0, 300) : 0, r.chance(0.5) ? coord(0, 300) : 0, width + fraction(), height + fraction());
  }
  const boxSpec = rect(coord(-200, windowSize.width + 100), coord(-300, windowSize.height + 200), r.chance(0.05) ? 0 : coord(1, 1400), r.chance(0.05) ? 0 : coord(1, 900));
  await recordPlace({
    rect: boxSpec,
    window: windowSize,
    viewport,
    clientHeight: r.chance(0.8) ? windowSize.height : coord(0, 2000),
  });
}

// ---- reveal --------------------------------------------------------------------------------

const reveal = [];

async function recordReveal(spec) {
  const layout = {
    ...defaultLayout(),
    rowHeight: spec.row_height,
    rowTop: (index) => spec.first_top + index * (spec.row_height + spec.gap),
  };
  const world = await openList(layout);
  const popup = popupOf(world);
  if (!popup || !world.sandbox.AIIASlashCommands.isOpen()) throw new Error("the list did not open");
  popup.clientHeight = spec.client_height;
  popup.scrollTop = spec.scroll_top;
  const rows = popup.children.length;
  const steps = [];
  for (const key of spec.keys) {
    const event = {
      type: "keydown", key, target: world.textarea, isComposing: false, keyCode: 0,
      shiftKey: false, altKey: false, ctrlKey: false, metaKey: false,
      preventDefault() {}, stopImmediatePropagation() {},
    };
    for (const listener of world.documentListeners.filter((entry) => entry.type === "keydown")) listener.fn(event);
    steps.push({ key, active: world.sandbox.AIIASlashCommands.getActiveIndex(), scroll_top: popup.scrollTop });
  }
  reveal.push({ input: spec, rows, steps });
}

const downs = (n) => Array.from({ length: n }, () => "ArrowDown");
const ups = (n) => Array.from({ length: n }, () => "ArrowUp");
const reveals = [
  { row_height: 30, gap: 0, first_top: 0, client_height: 96, scroll_top: 0, keys: downs(6) },
  { row_height: 30, gap: 0, first_top: 0, client_height: 96, scroll_top: 0, keys: ups(3) },
  { row_height: 30, gap: 0, first_top: 0, client_height: 96, scroll_top: 0, keys: [...downs(2), ...ups(4)] },
  { row_height: 30.5, gap: 0, first_top: 0, client_height: 100.25, scroll_top: 0, keys: [...downs(2), ...ups(3), ...downs(2)] },
  { row_height: 30, gap: 4, first_top: 8, client_height: 96, scroll_top: 0, keys: [...downs(2), ...ups(3)] },
  { row_height: 30, gap: 0, first_top: 0, client_height: 96, scroll_top: 50, keys: [...ups(1), ...downs(1)] },
  { row_height: 30, gap: 0, first_top: 0, client_height: 96, scroll_top: 29.5, keys: [...ups(1), ...downs(1), ...downs(1)] },
  { row_height: 0, gap: 0, first_top: 0, client_height: 96, scroll_top: 0, keys: downs(2) },
  { row_height: 30, gap: 0, first_top: 0, client_height: 0, scroll_top: 0, keys: downs(2) },
  { row_height: 120, gap: 0, first_top: 0, client_height: 96, scroll_top: 0, keys: [...downs(1), ...ups(1)] },
];
for (const spec of reveals) await recordReveal(spec);
for (let index = 0; index < 120; index += 1) {
  const keys = [];
  for (let n = 0; n < r.int(2, 8); n += 1) keys.push(r.pick(["ArrowDown", "ArrowDown", "ArrowUp"]));
  await recordReveal({
    row_height: r.pick([20, 24, 28, 30, 30.5, 32.25, 40]),
    gap: r.pick([0, 0, 2, 4]),
    first_top: r.pick([0, 0, 4, 8]),
    client_height: r.pick([60, 96, 100.5, 150, 200, 320]),
    scroll_top: r.pick([0, 0, 0, 10, 29.5, 50, 100]),
    keys,
  });
}

writeVectors("ui_slash_geometry", {
  source: "src/ai_intervention_agent/static/js/slash-commands.js",
  recorded_by: "tools/golden/js/ui_slash_geometry.mjs",
  node: process.version,
  place,
  reveal,
});
