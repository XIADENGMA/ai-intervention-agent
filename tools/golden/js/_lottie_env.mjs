// A fake browser for lottie-web (static/js/lottie.min.js), shared by the recorders that need it.
//
// The page does not run in Node, so this module gives lottie-web just enough of a browser: a
// document that makes elements, a canvas whose 2D context writes every call and every property
// assignment to a log, a frame loop that a test steps by hand, and timers that run on demand. The
// recorders read the log and write it to `contract/vectors/`. Rust replays the same animation and
// compares its own call log with this one.
//
// Log entries are arrays. A method call is `["moveTo", 1, 2]`. A property assignment is
// `["set", "fillStyle", "rgb(1,2,3)"]`. A size change of the canvas is `["set", "canvas.width", 400]`.

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, REPO } from "./_util.mjs";

export const LOTTIE_JS = path.join(PAGE_JS, "lottie.min.js");
export const LOTTIE_DIR = path.join(REPO, "src", "ai_intervention_agent", "static", "lottie");

// Context methods that the canvas renderer of lottie-web can call. All of them log their
// arguments. `drawImage` and the gradient calls are here so that an unsupported file fails in the
// renderer's own code and not in the stub.
const METHODS = [
  "save",
  "restore",
  "setTransform",
  "transform",
  "resetTransform",
  "beginPath",
  "closePath",
  "moveTo",
  "lineTo",
  "bezierCurveTo",
  "quadraticCurveTo",
  "rect",
  "arc",
  "clip",
  "fill",
  "stroke",
  "clearRect",
  "fillRect",
  "setLineDash",
  "drawImage",
];

const PROPERTIES = [
  "fillStyle",
  "strokeStyle",
  "globalAlpha",
  "globalCompositeOperation",
  "lineWidth",
  "lineCap",
  "lineJoin",
  "miterLimit",
  "lineDashOffset",
  "filter",
];

class MockContext {
  constructor(canvas, log) {
    this.canvas = canvas;
    this.log = log;
    this._values = { globalAlpha: 1, fillStyle: "#000000", globalCompositeOperation: "source-over" };
  }
}

for (const name of METHODS) {
  MockContext.prototype[name] = function (...args) {
    this.log.push([name, ...args]);
  };
}
for (const name of PROPERTIES) {
  Object.defineProperty(MockContext.prototype, name, {
    get() {
      return this._values[name];
    },
    set(value) {
      this._values[name] = value;
      this.log.push(["set", name, value]);
    },
  });
}
MockContext.prototype.createLinearGradient = function () {
  throw new Error("createLinearGradient: the mock canvas has no gradients");
};
MockContext.prototype.createRadialGradient = MockContext.prototype.createLinearGradient;
MockContext.prototype.getTransform = function () {
  throw new Error("getTransform: the mock canvas does not track a transform");
};

export class MockElement {
  constructor(tag, env) {
    this.tagName = String(tag).toUpperCase();
    this.env = env;
    this.style = {};
    this.children = [];
    this.attributes = new Map();
    this.parentNode = null;
    this._text = "";
    this.log = [];
    this._context = null;
    this._width = 300;
    this._height = 150;
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }

  getAttribute(name) {
    return this.attributes.has(name) ? this.attributes.get(name) : null;
  }

  appendChild(child) {
    child.parentNode = this;
    this.children.push(child);
    return child;
  }

  removeChild(child) {
    this.children = this.children.filter((item) => item !== child);
    child.parentNode = null;
    return child;
  }

  insertBefore(child) {
    return this.appendChild(child);
  }

  addEventListener() {}

  removeEventListener() {}

  set innerText(value) {
    this._text = String(value);
    if (this._text === "") this.children = [];
  }

  get innerText() {
    return this._text;
  }

  get offsetWidth() {
    return this.env.size.width;
  }

  get offsetHeight() {
    return this.env.size.height;
  }

  // The canvas size. A real canvas clears and resets its context when either value is set.
  get width() {
    return this._width;
  }

  set width(value) {
    this._width = value;
    this.log.push(["set", "canvas.width", value]);
  }

  get height() {
    return this._height;
  }

  set height(value) {
    this._height = value;
    this.log.push(["set", "canvas.height", value]);
  }

  getContext(kind) {
    if (kind !== "2d") return null;
    if (!this._context) this._context = new MockContext(this, this.log);
    return this._context;
  }
}

/**
 * A SHA-256 over a list of log entries. A number goes in as the 8 bytes of its double, so that no
 * rule for printing numbers is involved, and a minus zero counts as zero because JSON has no
 * minus zero. A string goes in as its JSON text. The Rust tests build the same bytes.
 */
export function digest(calls) {
  const hash = crypto.createHash("sha256");
  const bits = Buffer.alloc(8);
  for (const entry of calls) {
    for (const part of entry) {
      if (typeof part === "number" && Number.isFinite(part)) {
        bits.writeDoubleBE(part === 0 ? 0 : part);
        hash.update("n");
        hash.update(bits);
      } else {
        hash.update("s");
        hash.update(`${JSON.stringify(typeof part === "number" ? null : part)}\n`);
      }
    }
    hash.update(";");
  }
  return hash.digest("hex");
}

/**
 * Load lottie-web into a fresh context with a fake browser.
 *
 * `size` is the size of the container in CSS pixels (`offsetWidth`, `offsetHeight`) and `dpr` is
 * `window.devicePixelRatio`. Both can change later through the returned `env`.
 */
export function loadLottie({ width = 400, height = 400, dpr = 1 } = {}) {
  const env = {
    size: { width, height },
    frames: [], // pending requestAnimationFrame callbacks: [id, callback]
    nextFrameId: 1,
    timers: [], // pending setTimeout callbacks: [id, callback, delay]
    nextTimerId: 1,
    frameRequests: 0,
    now: 0,
  };
  const document = {
    readyState: "complete",
    body: new MockElement("body", env),
    createElement: (tag) => new MockElement(tag, env),
    createElementNS: (_ns, tag) => new MockElement(tag, env),
    getElementsByTagName: () => [],
    getElementsByClassName: () => [],
    addEventListener() {},
    removeEventListener() {},
  };
  const sandbox = {
    console,
    document,
    navigator: { userAgent: "node", platform: "node" },
    location: { href: "http://localhost/", origin: "http://localhost", pathname: "/" },
    devicePixelRatio: dpr,
    Blob: undefined,
    Worker: undefined,
    XMLHttpRequest: function XMLHttpRequest() {
      throw new Error("the mock browser has no network");
    },
    requestAnimationFrame(callback) {
      const id = env.nextFrameId++;
      env.frames.push([id, callback]);
      env.frameRequests += 1;
      return id;
    },
    cancelAnimationFrame(id) {
      env.frames = env.frames.filter((item) => item[0] !== id);
    },
    setTimeout(callback, delay = 0) {
      const id = env.nextTimerId++;
      env.timers.push([id, callback, delay]);
      return id;
    },
    clearTimeout(id) {
      env.timers = env.timers.filter((item) => item[0] !== id);
    },
    setInterval: () => 0,
    clearInterval() {},
    addEventListener() {},
    removeEventListener() {},
  };
  sandbox.window = sandbox;
  sandbox.self = sandbox;
  sandbox.globalThis = sandbox;
  const context = vm.createContext(sandbox);
  vm.runInContext(fs.readFileSync(LOTTIE_JS, "utf8"), context, { filename: LOTTIE_JS });
  const lottie = sandbox.lottie ?? vm.runInContext("typeof lottie === 'undefined' ? undefined : lottie", context);
  if (!lottie) throw new Error("lottie.min.js did not define `lottie`");

  /** Run the frame callbacks that are pending now, with the time `now` in ms. */
  env.runFrame = (now) => {
    env.now = now;
    const due = env.frames;
    env.frames = [];
    for (const [, callback] of due) callback(now);
  };
  /** Run the timers that are pending now. */
  env.runTimers = () => {
    const due = env.timers;
    env.timers = [];
    for (const [, callback] of due) callback();
  };
  env.setDpr = (value) => {
    sandbox.devicePixelRatio = value;
  };
  env.document = document;
  env.window = sandbox;
  return { lottie, env, context };
}

/**
 * Create a container and load an animation into it. Returns the item, the container and the log
 * of the canvas that lottie-web made. The load itself is in the log.
 */
export function mount(lottie, env, animationData, options = {}) {
  const container = new MockElement("div", env);
  const item = lottie.loadAnimation({
    container,
    renderer: "canvas",
    loop: true,
    autoplay: false,
    animationData,
    rendererSettings: { preserveAspectRatio: "xMidYMid meet" },
    ...options,
  });
  const canvas = container.children[0];
  return { item, container, canvas, log: canvas ? canvas.log : [] };
}
