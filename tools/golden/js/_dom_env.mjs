// A small fake DOM for the recorders that call page functions which build elements.
//
// It knows only what `multi_task.js` uses when it builds task tabs, the countdown rings and the
// new-task hint: elements with a class list, attributes, a dataset, children, text, and a few
// selectors. Anything else throws, so that a recorder never records a guess.

function decodeCssString(text) {
  let out = "";
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i];
    if (ch !== "\\") {
      out += ch;
      continue;
    }
    const hex = text.slice(i + 1).match(/^[0-9a-fA-F]{1,6}/);
    if (hex) {
      out += String.fromCodePoint(parseInt(hex[0], 16));
      i += hex[0].length;
      if (/\s/.test(text[i + 1] || "")) i += 1;
    } else {
      out += text[i + 1];
      i += 1;
    }
  }
  return out;
}

export class FakeElement {
  constructor(tag) {
    this.tagName = String(tag).toUpperCase();
    this.children = [];
    this.parentNode = null;
    this.attributes = new Map();
    this.dataset = {};
    this.style = { cssText: "" };
    this.classes = new Set();
    this.title = "";
    this.id = "";
    this.onclick = null;
    this.writes = [];
    this._text = "";
    this._html = "";
    const element = this;
    this.classList = {
      add: (...names) => names.forEach((name) => element.classes.add(name)),
      remove: (...names) => names.forEach((name) => element.classes.delete(name)),
      toggle: (name, force) => {
        const on = force === undefined ? !element.classes.has(name) : Boolean(force);
        if (on) element.classes.add(name);
        else element.classes.delete(name);
        return on;
      },
      contains: (name) => element.classes.has(name),
    };
  }

  get className() {
    return [...this.classes].join(" ");
  }

  set className(value) {
    this.classes = new Set(String(value).split(/\s+/).filter(Boolean));
  }

  get textContent() {
    return this._text;
  }

  set textContent(value) {
    this._text = String(value);
    this.writes.push(["textContent", this._text]);
  }

  get innerHTML() {
    return this._html;
  }

  set innerHTML(value) {
    this._html = String(value);
    this.children.forEach((child) => {
      child.parentNode = null;
    });
    this.children = [];
    this.writes.push(["innerHTML", this._html]);
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
    this.writes.push(["setAttribute", name, String(value)]);
  }

  getAttribute(name) {
    return this.attributes.has(name) ? this.attributes.get(name) : null;
  }

  removeAttribute(name) {
    this.attributes.delete(name);
  }

  appendChild(child) {
    if (child.parentNode) child.parentNode.removeChild(child);
    child.parentNode = this;
    this.children.push(child);
    this.writes.push(["appendChild", child]);
    return child;
  }

  removeChild(child) {
    this.children = this.children.filter((other) => other !== child);
    child.parentNode = null;
    return child;
  }

  remove() {
    if (this.parentNode) this.parentNode.removeChild(this);
  }

  addEventListener() {}

  contains(other) {
    for (let node = other; node; node = node.parentNode) if (node === this) return true;
    return false;
  }

  get childNodes() {
    return this.children;
  }

  matches(selector) {
    if (selector === ".task-tab:not(.task-tab-exit)") return this.classes.has("task-tab") && !this.classes.has("task-tab-exit");
    if (selector === "circle") return this.tagName === "CIRCLE";
    if (selector === ".countdown-number") return this.classes.has("countdown-number");
    const byTask = selector.match(/^\[data-task-id="(.*)"\]$/s);
    if (byTask) return this.dataset.taskId === decodeCssString(byTask[1]);
    throw new Error(`the fake DOM does not know the selector ${selector}`);
  }

  querySelectorAll(selector) {
    const found = [];
    const walk = (node) => {
      for (const child of node.children) {
        if (child.matches(selector)) found.push(child);
        walk(child);
      }
    };
    walk(this);
    return found;
  }

  querySelector(selector) {
    return this.querySelectorAll(selector)[0] || null;
  }
}

// A document whose elements are created by `createElement` and found by id when a recorder
// registers them. `hidden` is the page visibility.
export function makeDocument({ hidden = false } = {}) {
  const byId = new Map();
  const document = {
    hidden,
    body: new FakeElement("body"),
    documentElement: new FakeElement("html"),
    createElement: (tag) => new FakeElement(tag),
    getElementById: (id) => byId.get(id) || null,
    register: (id, element) => {
      element.id = id;
      byId.set(id, element);
      return element;
    },
    unregister: (id) => byId.delete(id),
    contains: (element) => document.body.contains(element) || [...byId.values()].some((root) => root === element || root.contains(element)),
    addEventListener() {},
    querySelector: () => null,
    querySelectorAll: () => [],
  };
  return document;
}
