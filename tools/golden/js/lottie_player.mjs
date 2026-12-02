// Records what the page does with its sprout, for `crates/aiia-ui-lottie/tests/vectors_player.rs`.
//
// The recorder runs the real `static/js/app.js` and the real `static/js/lottie.min.js` in one Node
// `vm` context with the fake browser of `_lottie_env.mjs`. A case is a list of events that reach
// the page: a visibility change, a blur, a theme change, a frame, the answer of the fetch. After
// each event the recorder writes down what a user or a test can see:
//
//   - how many animations were made, whether the live one is paused, its frame;
//   - the canvas calls since the last step, as a count and a SHA-256;
//   - what is in the container: canvases, the inline SVG fallback;
//   - the `aiia-ambient-paused` class, the resize observers, the 50 ms theme timer;
//   - whether a frame request is out, and how many fetches were made.
//
// The Rust `Player` gets the same events through a fake host and must report the same state.
//
// Steps:
//   {"op": "init"}                    `initHourglassAnimation()`
//   {"op": "data"}                    the fetch answers with the animation
//   {"op": "data", "fail": "reject" | "http500" | "badjson"}   the fetch fails
//   {"op": "hidden", "value": true}   `document.hidden` changes and `visibilitychange` fires
//   {"op": "set_hidden", "value": b}  `document.hidden` changes and nothing fires
//   {"op": "blur"} {"op": "focus"} {"op": "pointerdown"} {"op": "keydown"}
//   {"op": "pageshow", "persisted": b} {"op": "pagehide"}
//   {"op": "theme", "value": "light"}   `data-theme` changes and `theme-changed` fires
//   {"op": "theme_timer"}             the 50 ms timer elapses
//   {"op": "size", "w": 120, "h": 120}   the container gets a size and nothing fires
//   {"op": "observe"}                 the resize observers fire
//   {"op": "sync"}                    `_syncHourglassPlayback()`, as `showNoContentPage()` calls it
//   {"op": "frames", "times": [..]}   the browser runs its frame callbacks at these times
//   {"op": "retire"} {"op": "reactivate"}
//   {"op": "remove_container"} {"op": "add_container"}
//
// Timers of zero delay (lottie-web's `DOMLoaded`) and promises run after every step, as they would
// before the next event of a real page.
//
// Run from the repository root:  node tools/golden/js/lottie_player.mjs

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, writeVectors } from "./_util.mjs";
import { LOTTIE_DIR, MockElement, digest, loadLottie } from "./_lottie_env.mjs";

const NAME = "ui_lottie_player";
const APP_JS = path.join(PAGE_JS, "app.js");
const AMBIENT = "aiia-ambient-paused";

class PageElement extends MockElement {
  constructor(tag, env) {
    super(tag, env);
    this.box = { width: 0, height: 0 };
    this.html = "";
    this.classes = new Set();
    this.id = "";
    this.isBody = false;
    this.classList = {
      add: (name) => this.classes.add(name),
      remove: (name) => this.classes.delete(name),
      contains: (name) => this.classes.has(name),
    };
  }

  get offsetWidth() {
    return this.box.width;
  }

  get offsetHeight() {
    return this.box.height;
  }

  get textContent() {
    return this._text;
  }

  set textContent(value) {
    this._text = String(value);
    this.html = "";
    this.children.forEach((child) => {
      child.parentNode = null;
    });
    this.children = [];
  }

  get innerHTML() {
    return this.html;
  }

  set innerHTML(value) {
    this.html = String(value);
    this._text = "";
    this.children.forEach((child) => {
      child.parentNode = null;
    });
    this.children = [];
  }

  get isConnected() {
    let node = this;
    while (node.parentNode) node = node.parentNode;
    return node.isBody === true;
  }

  contains(other) {
    for (let node = other; node; node = node.parentNode) if (node === this) return true;
    return false;
  }
}

/** A page with app.js and lottie-web in it. */
function makePage({ theme, dpr, observer }) {
  const { lottie, env, context } = loadLottie({ dpr });
  const win = env.window;
  const doc = env.document;
  const body = new PageElement("body", env);
  body.isBody = true;
  doc.body = body;
  doc.head = new PageElement("head", env);
  doc.documentElement = new PageElement("html", env);
  doc.hidden = false;
  doc.readyState = "loading";
  doc.querySelector = () => null;
  doc.querySelectorAll = () => [];
  doc.getElementById = (id) => {
    const find = (node) => {
      if (node.id === id) return node;
      for (const child of node.children) {
        const found = find(child);
        if (found) return found;
      }
      return null;
    };
    return find(body);
  };
  const canvases = [];
  const makeElement = doc.createElement;
  doc.createElement = (tag) => {
    const element = makeElement(tag);
    if (String(tag).toLowerCase() === "canvas") canvases.push(element);
    return element;
  };

  const documentListeners = {};
  const windowListeners = {};
  const listen = (bucket) => (type, handler) => (bucket[type] ??= []).push(handler);
  doc.addEventListener = listen(documentListeners);
  win.addEventListener = listen(windowListeners);
  win.location = { href: "http://127.0.0.1:8080/", replace() {} };
  Object.assign(win, { URL, AbortController, AbortSignal });
  win.console = { debug() {}, error() {}, info() {}, log() {}, warn() {} };

  const observers = [];
  if (observer) {
    win.ResizeObserver = function ResizeObserver(callback) {
      this.callback = callback;
      this.disconnected = false;
      this.observe = () => {};
      this.disconnect = () => {
        this.disconnected = true;
      };
      observers.push(this);
    };
  }

  const fetches = { urls: [], pending: [] };
  win.fetch = (url) => {
    fetches.urls.push(String(url));
    return new Promise((resolve, reject) => fetches.pending.push({ resolve, reject }));
  };

  if (theme) doc.documentElement.setAttribute("data-theme", theme);
  vm.runInContext(fs.readFileSync(APP_JS, "utf8"), context, { filename: APP_JS });

  const container = new PageElement("div", env);
  container.id = "hourglass-lottie";
  container.box = { width: 120, height: 120 };
  body.appendChild(container);

  return { lottie, env, context, doc, win, body, container, canvases, documentListeners, windowListeners, observers, fetches };
}

const flushPromises = () => new Promise((resolve) => setImmediate(resolve));

/** Run promises and the timers of zero delay until none is left. */
async function settle(page) {
  for (let round = 0; round < 50; round += 1) {
    await flushPromises();
    const due = page.env.timers.filter((timer) => timer[2] === 0);
    if (due.length === 0) return;
    page.env.timers = page.env.timers.filter((timer) => timer[2] !== 0);
    for (const [, callback] of due) callback();
  }
  throw new Error("timers of zero delay keep making new ones");
}

const fire = (bucket, type, event = {}) => (bucket[type] ?? []).forEach((handler) => handler(event));
const run = (page, source) => vm.runInContext(source, page.context);

async function perform(page, step, text) {
  const { doc, env, fetches } = page;
  switch (step.op) {
    case "init":
      run(page, "initHourglassAnimation()");
      break;
    case "data": {
      const pending = fetches.pending.shift();
      if (!pending) throw new Error("no fetch is waiting");
      const answer = (body) => ({ ok: true, status: 200, text: async () => body });
      if (step.fail === "reject") pending.reject(new Error("offline"));
      else if (step.fail === "http500") pending.resolve({ ok: false, status: 500, text: async () => "oops" });
      else if (step.fail === "badjson") pending.resolve(answer("{not json"));
      else pending.resolve(answer(text));
      break;
    }
    case "hidden":
      doc.hidden = step.value;
      fire(page.documentListeners, "visibilitychange");
      break;
    case "set_hidden":
      doc.hidden = step.value;
      break;
    case "blur":
    case "focus":
    case "pointerdown":
    case "keydown":
    case "pagehide":
      fire(page.windowListeners, step.op);
      break;
    case "pageshow":
      fire(page.windowListeners, "pageshow", { persisted: step.persisted });
      break;
    case "theme":
      doc.documentElement.setAttribute("data-theme", step.value);
      fire(page.windowListeners, "theme-changed", { detail: {} });
      break;
    case "theme_timer": {
      const timers = env.timers.filter((timer) => timer[2] === 50);
      if (timers.length === 0) throw new Error("no theme timer is waiting");
      const last = timers[timers.length - 1];
      env.timers = env.timers.filter((timer) => timer !== last);
      last[1]();
      break;
    }
    case "size":
      page.container.box = { width: step.w, height: step.h };
      break;
    case "observe":
      page.observers.filter((observer) => !observer.disconnected).forEach((observer) => observer.callback([]));
      break;
    case "sync":
      run(page, "_syncHourglassPlayback()");
      break;
    case "frames":
      for (const time of step.times) if (!doc.hidden) env.runFrame(time);
      break;
    case "retire":
      run(page, "retireHourglassAnimation()");
      break;
    case "reactivate":
      run(
        page,
        `(function () {
          const icon = document.getElementById("hourglass-lottie");
          if (icon) icon.textContent = "";
          _hourglassLifecycleRetired = false;
          initHourglassAnimation();
        })()`,
      );
      break;
    case "remove_container":
      page.body.removeChild(page.container);
      break;
    case "add_container":
      page.body.appendChild(page.container);
      break;
    default:
      throw new Error(`unknown step ${JSON.stringify(step)}`);
  }
}

/** What can be seen after a step. */
function observe(page, drained) {
  const { env, doc, canvases, container, observers, fetches } = page;
  const animation = run(page, "hourglassAnimation");
  const canvas = animation && animation.container ? animation.container : null;
  let calls = [];
  if (canvas) {
    const seen = drained.get(canvas) ?? 0;
    calls = canvas.log.slice(seen);
    drained.set(canvas, canvas.log.length);
  }
  for (const other of canvases) {
    if (other !== canvas && other.log.length !== (drained.get(other) ?? 0)) {
      throw new Error("a canvas that is not the live one was drawn on");
    }
  }
  const html = container.html === "" ? "" : container.html;
  return {
    made: canvases.length,
    paused: animation ? animation.isPaused : null,
    frame: animation ? animation.currentFrame : null,
    calls: [calls.length, digest(calls)],
    canvases: container.children.length,
    html: html === "" ? "" : "svg",
    ambient: doc.documentElement.classes.has(AMBIENT),
    observers: [observers.length, observers.filter((observer) => !observer.disconnected).length],
    theme_timer: env.timers.some((timer) => timer[2] === 50),
    frame_request: env.frames.length > 0,
    fetches: fetches.urls.length,
  };
}

async function record(item) {
  const text = fs.readFileSync(path.join(LOTTIE_DIR, item.file), "utf8");
  const page = makePage({ theme: item.theme, dpr: item.dpr ?? 1, observer: item.observer !== false });
  page.container.box = { width: item.size[0], height: item.size[1] };
  const drained = new Map();
  const out = [];
  let svg = null;
  for (const step of item.steps) {
    await perform(page, step, text);
    await settle(page);
    out.push(observe(page, drained));
    if (page.container.html !== "") svg = page.container.html;
  }
  return { out, svg, urls: page.fetches.urls };
}

// ---- the cases ----

/** Frame times at about 60 Hz from `start`, `count` of them. */
const ticks = (start, count, every = 1000 / 60) => Array.from({ length: count }, (_, i) => start + i * every);
const frames = (times) => ({ op: "frames", times });
const op = (name, extra = {}) => ({ op: name, ...extra });
const start = [op("init"), op("data")];

const SPROUT = "sprout.json";
const cases = [];
function add(name, steps, options = {}) {
  cases.push({ name, file: SPROUT, theme: "light", size: [120, 120], dpr: 1, observer: true, ...options, steps });
}

add("light theme builds the animation and plays", [...start, frames(ticks(1000, 8)), frames([1200, 1300, 1800])]);
add("dark theme inverts the colors", [...start, frames(ticks(1000, 4))], { theme: "dark" });
add("a page without a theme attribute is dark", [...start, frames(ticks(1000, 4))], { theme: null });
add("dpr 2 and a wide container", [...start, frames(ticks(500, 6)), op("size", { w: 200, h: 80 }), op("observe"), frames(ticks(700, 4))], {
  dpr: 2,
  size: [64, 64],
});
add("the loop wraps", [...start, frames([1000, 1016, 3000, 6990, 7000, 7020, 13000, 20000, 20016])]);

add("hide pauses and show resumes the same animation", [
  ...start,
  frames(ticks(1000, 5)),
  op("hidden", { value: true }),
  frames(ticks(1100, 3)),
  op("hidden", { value: false }),
  frames(ticks(60_000, 6)),
]);
add("a long hide does not make the loop jump twice", [
  ...start,
  frames(ticks(1000, 5)),
  op("hidden", { value: true }),
  op("hidden", { value: false }),
  frames([1200, 1216, 1233]),
]);
add("many rapid hide and show cycles never rebuild or refetch", [
  ...start,
  ...Array.from({ length: 6 }, () => [op("hidden", { value: true }), op("hidden", { value: false })]).flat(),
  frames(ticks(1000, 4)),
]);
add("a creation in flight is dropped when the page hides", [
  op("init"),
  op("set_hidden", { value: true }),
  op("data"),
  op("hidden", { value: false }),
  frames(ticks(1000, 3)),
]);
add("overlapping inits make one animation and one fetch", [op("init"), op("init"), op("data"), op("init"), frames(ticks(1000, 3))]);
add("a page that starts hidden makes nothing until it is shown", [
  op("set_hidden", { value: true }),
  op("init"),
  op("hidden", { value: true }),
  op("hidden", { value: false }),
  op("data"),
  frames(ticks(1000, 3)),
]);

add("an animation made in a box of no size waits for one", [
  ...start,
  frames(ticks(1000, 3)),
  op("size", { w: 120, h: 120 }),
  op("sync"),
  frames(ticks(1100, 3)),
  op("size", { w: 0, h: 0 }),
  op("sync"),
  frames(ticks(1200, 3)),
], { size: [0, 0] });
add("a box with only one side gets no resize", [...start, op("sync"), frames(ticks(1000, 3))], { size: [120, 0] });
add("the resize observer drives resize, play and pause", [
  ...start,
  op("size", { w: 90, h: 90 }),
  op("observe"),
  frames(ticks(1000, 4)),
  op("size", { w: 0, h: 0 }),
  op("observe"),
  frames(ticks(1100, 3)),
  op("size", { w: 150, h: 60 }),
  op("observe"),
  frames(ticks(1200, 4)),
  op("pagehide"),
  op("observe"),
]);
add("a rebuild replaces the observer", [...start, op("theme", { value: "light" }), op("theme_timer")], { theme: "dark" });
add("a browser without a resize observer still works", [...start, op("size", { w: 80, h: 80 }), op("observe"), frames(ticks(1000, 3))], {
  observer: false,
});

add("a theme switch rebuilds once, keeps the frame and plays on", [
  ...start,
  frames(ticks(1000, 30)),
  op("theme", { value: "light" }),
  op("theme", { value: "light" }),
  op("theme_timer"),
  frames(ticks(1600, 6)),
], { theme: "dark" });
add("a theme event for the same palette does nothing", [...start, frames(ticks(1000, 3)), op("theme", { value: "light" }), op("theme_timer"), frames(ticks(1100, 3))]);
add("a theme switch while hidden is applied when the page returns", [
  ...start,
  frames(ticks(1000, 10)),
  op("hidden", { value: true }),
  op("theme", { value: "light" }),
  op("theme_timer"),
  op("hidden", { value: false }),
  frames(ticks(2000, 5)),
], { theme: "dark" });
add("a switch before the first creation uses the final theme", [
  op("init"),
  op("theme", { value: "light" }),
  op("theme_timer"),
  op("data"),
  frames(ticks(1000, 3)),
], { theme: "dark" });
add("a theme switch while paused keeps the paused frame", [
  ...start,
  frames(ticks(1000, 20)),
  op("blur"),
  op("theme", { value: "dark" }),
  op("theme_timer"),
  frames(ticks(1400, 3)),
  op("focus"),
  frames(ticks(1500, 5)),
], { theme: "light" });

add("blur pauses and a click, a key, a focus or a show resumes", [
  ...start,
  frames(ticks(1000, 5)),
  op("blur"),
  frames(ticks(1100, 3)),
  op("pointerdown"),
  frames(ticks(1200, 4)),
  op("blur"),
  op("keydown"),
  frames(ticks(1300, 4)),
  op("blur"),
  op("focus"),
  frames(ticks(1400, 4)),
  op("blur"),
  op("hidden", { value: true }),
  op("hidden", { value: false }),
  frames(ticks(1500, 4)),
]);
add("a hidden page stays paused when the window gets focus", [
  ...start,
  frames(ticks(1000, 3)),
  op("set_hidden", { value: true }),
  op("focus"),
  op("blur"),
  op("focus"),
  op("pointerdown"),
  frames(ticks(1100, 3)),
]);
add("pagehide disposes and a restored page starts again", [
  ...start,
  frames(ticks(1000, 4)),
  op("pagehide"),
  frames(ticks(1100, 3)),
  op("pageshow", { persisted: false }),
  op("pageshow", { persisted: true }),
  frames(ticks(1200, 4)),
]);
add("a restored page that is hidden does nothing", [
  ...start,
  op("pagehide"),
  op("set_hidden", { value: true }),
  op("pageshow", { persisted: true }),
  op("set_hidden", { value: false }),
  op("pageshow", { persisted: true }),
  frames(ticks(1000, 3)),
]);

add("a fetch that fails shows the fallback and the next init asks again", [
  op("init"),
  op("data", { fail: "reject" }),
  op("init"),
  op("data"),
  frames(ticks(1000, 3)),
]);
add("a bad status shows the fallback", [op("init"), op("data", { fail: "http500" }), frames(ticks(1000, 3))]);
add("text that is not JSON shows the fallback and is not kept", [op("init"), op("data", { fail: "badjson" }), op("init"), op("data")]);
add("a fallback is dropped when the page hid before the answer", [
  op("init"),
  op("set_hidden", { value: true }),
  op("data", { fail: "reject" }),
  op("set_hidden", { value: false }),
  op("init"),
  op("data"),
]);

add("retire stops for good and reactivate starts again", [
  ...start,
  frames(ticks(1000, 4)),
  op("retire"),
  op("init"),
  op("hidden", { value: true }),
  op("hidden", { value: false }),
  frames(ticks(1100, 3)),
  op("reactivate"),
  frames(ticks(1200, 4)),
]);
add("a container that leaves the page ends the creation", [
  op("init"),
  op("remove_container"),
  op("data"),
  op("add_container"),
  op("init"),
  frames(ticks(1000, 3)),
]);
add("an animation whose container leaves the page is not touched until it returns", [
  ...start,
  frames(ticks(1000, 3)),
  op("remove_container"),
  op("sync"),
  op("hidden", { value: true }),
  op("hidden", { value: false }),
  op("add_container"),
  op("init"),
  frames(ticks(1100, 3)),
]);

add("an answer after pagehide is dropped and a restored page uses it", [
  op("init"),
  op("pagehide"),
  op("data"),
  frames(ticks(1000, 2)),
  op("pageshow", { persisted: true }),
  frames(ticks(1100, 3)),
]);
add("an answer after retire is dropped and reactivate uses it", [
  op("init"),
  op("retire"),
  op("data"),
  frames(ticks(1000, 2)),
  op("reactivate"),
  frames(ticks(1100, 3)),
]);

const results = [];
let fallback = null;
for (const item of cases) {
  const { out, svg, urls } = await record(item);
  if (svg) fallback ??= svg;
  if (svg && svg !== fallback) throw new Error(`${item.name}: the fallback markup changed between cases`);
  for (const url of urls) if (url !== "/static/lottie/sprout.json") throw new Error(`${item.name}: fetched ${url}`);
  results.push({ ...item, out });
}
if (!fallback) throw new Error("no case reached the fallback");

writeVectors(NAME, {
  note: "State of the page's sprout after each event, from app.js and lottie-web 5.12. `cases[].out[i]` is the state after `steps[i]`. `calls` is [count, sha256] of the canvas calls since the last step.",
  fallback_svg: fallback,
  cases: results,
});
