// Records `static/js/keyboard_shortcut_help.js`: the overlay that lists the keyboard shortcuts.
//
// The script is loaded into a vm with a fake document. Four things are recorded:
//   - `overlays`: the tree that `showOverlay()` appends to `<body>`, for each platform and each
//     translation table (none, full, partial, and one that gives the key back or an empty text);
//   - `typing`: `_isTypingTarget(element)` for many elements;
//   - `triggers`: `_shouldTriggerHelp(event)` and what the keydown listener of the script does
//     with an event, with the overlay closed and open: whether it calls `preventDefault`, and
//     whether the overlay is open afterwards;
//   - `tabs`: whether `_onTabInOverlay(event)` prevents the default of a key.
//
// What the overlay does around its tree (focus, `inert` on the children of `.container`, the
// capture listener for Tab, closing on a click) is not recorded. The Rust page checks it in a real
// browser (row D-24). The `window.AIIA_KEYBOARD_SHORTCUT_HELP` object is not ported: the page
// opens the overlay through the `ShortcutHelp` seam. A translation function that throws or that
// returns something that is not text has no Rust counterpart, because `Translate::t` gives text.
//
// The Rust replay is `crates/aiia-ui-core/tests/vectors_ui_shortcut_help.rs`.
//
// Output: contract/vectors/ui_shortcut_help.json.
//
//     node tools/golden/js/ui_shortcut_help.mjs

import path from "node:path";
import fs from "node:fs";
import vm from "node:vm";
import { PAGE_JS, loadPageScripts, writeVectors } from "./_util.mjs";

class FakeElement {
  constructor(tag) {
    this.tagName = String(tag).toUpperCase();
    this.children = [];
    this.parentNode = null;
    this.attributes = [];
    this.className = "";
    this.id = "";
    this._text = null;
    this.tabIndexSet = null;
    this.isContentEditable = false;
  }

  set tabIndex(value) {
    this.tabIndexSet = value;
  }

  get textContent() {
    return this._text ?? "";
  }

  set textContent(value) {
    this._text = String(value);
  }

  setAttribute(name, value) {
    const existing = this.attributes.find(([key]) => key === name);
    if (existing) existing[1] = String(value);
    else this.attributes.push([name, String(value)]);
  }

  getAttribute(name) {
    const found = this.attributes.find(([key]) => key === name);
    return found ? found[1] : null;
  }

  removeAttribute(name) {
    this.attributes = this.attributes.filter(([key]) => key !== name);
  }

  appendChild(child) {
    child.parentNode = this;
    this.children.push(child);
    return child;
  }

  removeChild(child) {
    this.children = this.children.filter((other) => other !== child);
    child.parentNode = null;
    return child;
  }

  addEventListener() {}

  focus() {}

  querySelector(selector) {
    if (!selector.startsWith(".")) throw new Error(`the fake does not know ${selector}`);
    const name = selector.slice(1);
    const walk = (node) => {
      for (const child of node.children) {
        if (child.className.split(/\s+/).includes(name)) return child;
        const deeper = walk(child);
        if (deeper) return deeper;
      }
      return null;
    };
    return walk(this);
  }

  tree() {
    return {
      tag: this.tagName.toLowerCase(),
      id: this.id || null,
      class: this.className || null,
      attrs: this.attributes,
      tab_index: this.tabIndexSet,
      text: this._text,
      children: this.children.map((child) => child.tree()),
    };
  }
}

function makeWorld(spec) {
  const body = new FakeElement("body");
  const container = new FakeElement("div");
  container.className = "container";
  const document = {
    readyState: "complete",
    body,
    activeElement: null,
    listeners: [],
    createElement: (tag) => new FakeElement(tag),
    getElementById(id) {
      const walk = (node) => {
        for (const child of node.children) {
          if (child.id === id) return child;
          const deeper = walk(child);
          if (deeper) return deeper;
        }
        return null;
      };
      return walk(body);
    },
    querySelector: (selector) => (selector === ".container" ? container : null),
    contains: () => true,
    addEventListener(type, handler, capture) {
      document.listeners.push({ type, handler, capture });
    },
    removeEventListener() {},
  };
  body.appendChild(container);
  const globals = { document, navigator: { platform: spec.platform } };
  if (spec.table !== null) {
    globals.AIIA_I18N = { t: (key) => (Object.hasOwn(spec.table, key) ? spec.table[key] : key) };
  }
  const context = loadPageScripts([], globals);
  const file = path.join(PAGE_JS, "keyboard_shortcut_help.js");
  vm.runInContext(fs.readFileSync(file, "utf8"), context, { filename: file });
  return { context, document, body, api: context.AIIA_KEYBOARD_SHORTCUT_HELP };
}

const KEYS = [
  "shortcuts.showHelp", "shortcuts.closeModal", "shortcuts.submitCtrlEnter", "shortcuts.submitEnter",
  "shortcuts.newline", "shortcuts.openSettings", "shortcuts.nextTask", "shortcuts.prevTask",
  "shortcuts.toggleTheme", "shortcuts.helpTitle", "shortcuts.helpSubtitle", "shortcuts.helpEscHint",
];

const full = Object.fromEntries(KEYS.map((key) => [key, `[${key.split(".")[1]}] 中文`]));
const tables = [
  null,
  {},
  full,
  { "shortcuts.showHelp": "Hilfe zeigen", "shortcuts.helpTitle": "Tastenkürzel" },
  { ...full, "shortcuts.showHelp": "shortcuts.showHelp" },
  { ...full, "shortcuts.helpTitle": "", "shortcuts.toggleTheme": "" },
  { "shortcuts.helpSubtitle": "Ctrl+/ <b>x</b> & \"quotes\" 😀" },
  { "shortcuts.nextTask": "\u00a0" },
];
const platforms = ["MacIntel", "MacARM", "Win32", "Linux x86_64", "iPhone", "iPad", "", "mac", "Macintosh", "xMacx", "Win32 Mac"];

const overlays = [];
for (const platform of platforms) {
  for (const table of tables) {
    const spec = { platform, table };
    const world = makeWorld(spec);
    world.api.showOverlay();
    const overlay = world.document.getElementById(world.api.OVERLAY_ID);
    overlays.push({ ...spec, tree: overlay ? overlay.tree() : null });
  }
}

const sample = makeWorld({ platform: "Win32", table: null }).api;
const shortcuts = JSON.parse(JSON.stringify(sample.SHORTCUTS));

const elements = [];
for (const tagName of ["input", "textarea", "select", "INPUT", "TextArea", "SELECT", "div", "button", "a", "span", "option", "", undefined, "inputx", "xinput"]) {
  for (const isContentEditable of [false, true]) {
    for (const contenteditable of [null, "true", "", "false", "TRUE", "plaintext-only", "inherit"]) {
      elements.push({ tagName: tagName ?? null, isContentEditable, contenteditable });
    }
  }
}
const toElement = (spec) => {
  if (spec === null) return null;
  const element = new FakeElement(spec.tagName ?? "x");
  element.tagName = spec.tagName === null ? undefined : spec.tagName;
  element.isContentEditable = spec.isContentEditable;
  if (spec.contenteditable !== null) element.setAttribute("contenteditable", spec.contenteditable);
  return element;
};
const typing = [{ element: null, result: sample._isTypingTarget(null) }];
for (const spec of elements) {
  typing.push({ element: spec, result: sample._isTypingTarget(toElement(spec)) });
}

const events = [];
for (const key of ["?", "/", "Escape", "Esc", "Tab", "Enter", "t", "T", "a", "", "??", "Shift", "Unidentified"]) {
  for (const [ctrlKey, metaKey, altKey] of [
    [false, false, false], [true, false, false], [false, true, false], [false, false, true], [true, true, true],
  ]) {
    events.push({ key, ctrlKey, metaKey, altKey });
  }
}
const actives = [
  null,
  { tagName: "input", isContentEditable: false, contenteditable: null },
  { tagName: "div", isContentEditable: true, contenteditable: null },
  { tagName: "div", isContentEditable: false, contenteditable: "" },
  { tagName: "button", isContentEditable: false, contenteditable: null },
];

const triggers = [];
for (const active of actives) {
  for (const event of events) {
    for (const open of [false, true]) {
      const world = makeWorld({ platform: "Win32", table: null });
      world.document.activeElement = toElement(active);
      if (open) world.api.showOverlay();
      const should = world.api._shouldTriggerHelp({ ...event });
      let prevented = false;
      const listener = world.document.listeners.find((item) => item.type === "keydown" && item.capture === true && item.handler.name === "_onKeydown");
      listener.handler({ ...event, preventDefault: () => { prevented = true; } });
      triggers.push({ active, event, open, should_trigger: should, prevented, open_after: world.api.isOverlayOpen() });
    }
  }
}

const tabs = [];
for (const key of ["Tab", "tab", "Enter", "Escape", "", "Shift", "ArrowDown"]) {
  for (const open of [false, true]) {
    const world = makeWorld({ platform: "Win32", table: null });
    if (open) world.api.showOverlay();
    let prevented = false;
    world.api._onTabInOverlay({ key, preventDefault: () => { prevented = true; } });
    tabs.push({ key, open, prevented });
  }
}

writeVectors("ui_shortcut_help", {
  source: "src/ai_intervention_agent/static/js/keyboard_shortcut_help.js",
  overlay_id: sample.OVERLAY_ID,
  trigger_key: sample.TRIGGER_KEY,
  shortcuts,
  overlays,
  typing,
  triggers,
  tabs,
});
