// A page for the recorders of the tabs and composer slice: the real `multi_task.js` runs in one
// Node `vm` context with a small fake `document`, a fake clock and timers that wait for the
// recorder to run them.
//
// The fake elements keep what the page wrote to them. They know only what the code under test
// reads, and a missing method throws, so a recorder never records a guess.

import path from "node:path";
import vm from "node:vm";
import { loadPageScripts, memoryStorage, PAGE_JS } from "./_util.mjs";

// An element with the parts of a text box, a bar or a button that the page code touches.
export class Box {
  constructor(id, extra = {}) {
    this.id = id;
    this.value = "";
    this.hidden = false;
    this.textContent = "";
    this.dataset = {};
    this.focused = 0;
    this.selection = null;
    this.events = [];
    this.handlers = new Map();
    Object.assign(this, extra);
  }

  focus() {
    this.focused += 1;
  }

  setSelectionRange(start, end) {
    this.selection = [start, end];
  }

  dispatchEvent(event) {
    this.events.push(event.type + (event.bubbles ? ":bubbles" : ""));
    return true;
  }

  addEventListener(type, handler) {
    this.handlers.set(type, handler);
  }
}

export class Timers {
  constructor() {
    this.list = [];
    this.nextId = 1;
    this.now = 0;
  }

  set(fn, ms) {
    const timer = { id: this.nextId, fn, ms, due: this.now + ms, cleared: false, ran: false };
    this.nextId += 1;
    this.list.push(timer);
    return timer.id;
  }

  // Move the clock on by `ms` and run what falls due, the earliest first and the one made first on
  // a tie. A timer that a running timer makes runs too when it falls due inside the span.
  advance(ms) {
    const target = this.now + ms;
    for (;;) {
      const due = this.pending()
        .filter((timer) => timer.due <= target)
        .sort((a, b) => a.due - b.due || a.id - b.id)[0];
      if (!due) break;
      this.now = Math.max(this.now, due.due);
      due.ran = true;
      due.fn();
    }
    this.now = target;
  }

  clear(id) {
    const timer = this.list.find((item) => item.id === id);
    if (timer) timer.cleared = true;
  }

  // The timers that wait to run, in the order they were made.
  pending() {
    return this.list.filter((timer) => !timer.cleared && !timer.ran);
  }

  // Run every pending timer with this delay, once, in order. Returns how many ran.
  run(ms) {
    let count = 0;
    for (const timer of this.pending()) {
      if (timer.ms !== ms) continue;
      timer.ran = true;
      timer.fn();
      count += 1;
    }
    return count;
  }
}

// `multi_task.js` in a fresh context. `elements` maps an id to what `getElementById` answers.
export function makePage({ elements = {}, location = undefined, files = ["multi_task.js"], extra = {} } = {}) {
  const byId = new Map(Object.entries(elements));
  const document = {
    hidden: false,
    body: {},
    getElementById: (id) => byId.get(id) || null,
    querySelector: () => null,
    querySelectorAll: () => [],
    addEventListener() {},
    createElement: () => {
      throw new Error("this page has no createElement");
    },
  };
  const timers = new Timers();
  const clock = { now: 1_700_000_000_000 };
  const RealDate = Date;
  function FakeDate(...args) {
    return args.length ? new RealDate(...args) : new RealDate(clock.now);
  }
  FakeDate.now = () => clock.now;
  FakeDate.prototype = RealDate.prototype;
  const ctx = loadPageScripts(
    files.map((file) => (path.isAbsolute(file) ? file : path.join(PAGE_JS, file))),
    {
      document,
      Date: FakeDate,
      navigator: {},
      location,
      // The context has no `URL` of its own. Node's follows the same standard as the browsers'.
      URL,
      URLSearchParams,
      setTimeout: (fn, ms) => timers.set(fn, ms),
      clearTimeout: (id) => timers.clear(id),
      setInterval: () => 1,
      clearInterval() {},
      addEventListener() {},
      console: { log() {}, info() {}, warn() {}, error() {}, debug() {} },
      fetch: async () => {
        throw new Error("this recorder reads no network");
      },
      AbortController: class {
        abort() {}
      },
      Event: class {
        constructor(type, init) {
          this.type = type;
          this.bubbles = Boolean(init && init.bubbles);
        }
      },
      sessionStorage: memoryStorage(),
      ...extra,
    },
  );
  ctx.window.AIIA_I18N = { t: (key) => key };
  return { ctx, document, byId, timers, clock };
}

// Read or write a top-level `let` of the page, which is not a property of the context object.
export function peek(ctx, name) {
  return vm.runInContext(name, ctx);
}

export function poke(ctx, name, value) {
  ctx.__poked = value;
  vm.runInContext(`${name} = globalThis.__poked`, ctx);
  delete ctx.__poked;
}
