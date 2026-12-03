// A small fake page for the recorders of the submit slice (S4).
//
// It loads the real `app.js` and `multi_task.js` into one Node `vm` context, the way the page loads
// them, with a fake document that knows only the elements and selectors that the submit button, the
// answer of a countdown and the "service stopped" card touch. A selector that it does not know
// throws, so that a recorder never records a guess.

import { loadPageScripts } from "./_util.mjs";

const noop = () => {};

function tokens(className) {
  return String(className).split(/\s+/).filter(Boolean);
}

export class El {
  constructor(id, tag = "div", log = null) {
    this.id = id;
    this.tag = tag;
    this.style = {};
    this.dataset = {};
    this.children = [];
    this.parent = null;
    this.attributes = new Map();
    this._className = "";
    this._text = "";
    this._html = "";
    this.value = "";
    this.disabled = false;
    this.checked = false;
    this.title = "";
    this.log = log;
    const element = this;
    this.classList = {
      contains: (name) => tokens(element._className).includes(name),
      add: (...names) => {
        for (const name of names) if (!tokens(element._className).includes(name)) element._className = `${element._className} ${name}`.trim();
      },
      remove: (...names) => {
        element._className = tokens(element._className)
          .filter((name) => !names.includes(name))
          .join(" ");
      },
      toggle: noop,
    };
  }

  get className() {
    return this._className;
  }

  set className(value) {
    this._className = String(value);
  }

  get textContent() {
    return this._text;
  }

  set textContent(value) {
    // The DOM turns `null` and `undefined` into the empty string and everything else into text.
    this._text = value === null || value === undefined ? "" : String(value);
    this._html = "";
    this.children = [];
  }

  get innerHTML() {
    return this._html;
  }

  set innerHTML(value) {
    this._html = String(value);
    this._text = "";
    this.children = [];
    if (this.log) this.log(this, "innerHTML", this._html);
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
    if (name === "class") this._className = String(value);
  }

  getAttribute(name) {
    if (name === "class") return this._className;
    return this.attributes.has(name) ? this.attributes.get(name) : null;
  }

  removeAttribute(name) {
    this.attributes.delete(name);
  }

  appendChild(child) {
    child.parent = this;
    this.children.push(child);
    return child;
  }

  addEventListener() {}

  removeEventListener() {}

  remove() {
    if (this.parent) this.parent.children = this.parent.children.filter((child) => child !== this);
  }

  descendants() {
    const found = [];
    const walk = (node) => {
      for (const child of node.children) {
        found.push(child);
        walk(child);
      }
    };
    walk(this);
    return found;
  }

  matches(selector) {
    switch (selector) {
      case 'input[type="checkbox"]':
        return this.tag === "input";
      case 'input[type="checkbox"]:checked':
        return this.tag === "input" && this.checked === true;
      case "circle":
        return this.tag === "circle";
      case ".countdown-number":
        return tokens(this._className).includes("countdown-number");
      case ".no-content-progress":
      case ".no-content-title":
      case ".no-content-description":
        return tokens(this._className).includes(selector.slice(1));
      default:
        throw new Error(`the fake page does not know the selector ${selector}`);
    }
  }

  querySelectorAll(selector) {
    return this.descendants().filter((node) => node.matches(selector));
  }

  querySelector(selector) {
    return this.querySelectorAll(selector)[0] ?? null;
  }
}

// The page: a document with a registry of elements by id, and the two scripts loaded into it.
export function makePage({ language = "en", verbose = false } = {}) {
  const registry = new Map();
  const make = (id, tag = "div") => {
    const element = new El(id, tag);
    if (id) registry.set(id, element);
    return element;
  };
  const document = {
    readyState: "loading",
    hidden: false,
    visibilityState: "visible",
    getElementById: (id) => registry.get(id) ?? null,
    querySelector(selector) {
      const inCard = selector.match(/^#no-content-container (\.[a-z-]+)$/);
      if (inCard) {
        const container = registry.get("no-content-container");
        return container ? container.querySelector(inCard[1]) : null;
      }
      if (selector === '[aria-modal="true"]:not([hidden]):not(.hidden)') return null;
      throw new Error(`the fake document does not know the selector ${selector}`);
    },
    querySelectorAll: () => [],
    createElement: (tag) => new El("", tag),
    addEventListener: noop,
    removeEventListener: noop,
    contains: () => true,
    body: new El("body", "body"),
    documentElement: new El("html", "html"),
    head: new El("head", "head"),
  };
  const silent = { log: noop, info: noop, warn: noop, error: noop, debug: noop };
  const context = loadPageScripts(["app.js", "multi_task.js"], {
    console: verbose ? console : silent,
    document,
    navigator: { language, userAgent: "node", platform: "Linux" },
    location: { search: "", href: "http://localhost/", origin: "http://localhost", pathname: "/", reload: noop },
    URL,
    URLSearchParams,
    Headers,
    FormData,
    File,
    Blob,
    CustomEvent: class {},
    Event: class {},
    addEventListener: noop,
    removeEventListener: noop,
    matchMedia: () => ({ matches: false, addEventListener: noop, addListener: noop }),
    requestAnimationFrame: (callback) => setTimeout(callback, 16),
    setTimeout: () => 1,
    clearTimeout: noop,
    setInterval: () => 1,
    clearInterval: noop,
    AbortController,
    performance,
    fetch: () => Promise.reject(new Error("this recorder does not read the network")),
    selectedImages: [],
  });
  return { context, document, registry, make };
}

// The text that `t` returns in a recorder: the key with a mark, so that a text that came from a
// key and a text that came from the server cannot be mistaken for each other.
export const KEY_MARK = "T:";

export function installTranslation(context) {
  context.window.AIIA_I18N = {
    t: (key, params) => `${KEY_MARK}${key}${params ? JSON.stringify(params) : ""}`,
    translateDOM: noop,
  };
}
