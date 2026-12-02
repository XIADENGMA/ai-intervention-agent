// A fake browser for `notification-manager.js`, and the player that runs one scenario on it.
//
// The world has a clock that a scenario moves by hand, a document that keeps its listeners, a
// `Notification` that asks a fake person, a service worker, a Web Audio context and an audio
// element that do what the scenario says, and a `localStorage`. Everything that the page does to
// the outside leaves one line in a trace. The Rust test `crates/aiia-ui/tests/vectors_ui_notify.rs`
// builds the same world from doubles, plays the same steps and compares the traces.
//
// The words of a trace line, and the order of the keys in it, are the ones that the Rust doubles
// write. A line gets the time `t` in milliseconds since the scenario began, as its last key.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

import { PAGE_JS } from "./_util.mjs";

export const START = 1_700_000_000_000;

const CHROME_ATOB_MESSAGE =
  "Failed to execute 'atob' on 'Window': The string to be decoded is not correctly encoded.";
const NON_FINITE_MESSAGE = "The provided float value is non-finite.";

// The members of the options of a notification that a browser knows. It ignores any other key,
// such as the `sound` that a caller of `sendNotification` may pass, so the trace leaves them out.
const NOTIFICATION_OPTIONS = [
  "actions",
  "badge",
  "body",
  "data",
  "dir",
  "icon",
  "image",
  "lang",
  "renotify",
  "requireInteraction",
  "silent",
  "tag",
  "timestamp",
  "vibrate",
];
const known = (options) =>
  Object.fromEntries(Object.entries(options ?? {}).filter(([key]) => NOTIFICATION_OPTIONS.includes(key)));

// What a scenario may set, and the value when it does not. A step `world` may change every key
// except `notification`, `audio` and `serviceWorker`, which the page reads once when it loads.
export const DEFAULTS = {
  // "default" | "granted" | "denied", or null for a browser that has no `Notification`.
  notification: "default",
  // `window.isSecureContext`: true, false, or null for a browser that leaves it undefined.
  secure: true,
  // `navigator.userActivation`: null, or `{ active, been }` for `isActive` and `hasBeenActive`.
  activation: null,
  // "no" | "hidden" | "blurred"
  away: "no",
  userAgent: "Mozilla/5.0 (fake)",
  href: "https://example.test/",
  title: "Page title",
  // What the permission prompt does: "granted" | "denied" | "default" | "throws" | "open".
  prompt: "default",
  promptMessage: "prompt failed",
  serviceWorker: true,
  swRegisterError: null,
  swShowError: null,
  // What `getNotifications` does: "shown" | "dropped" | "throws" | "missing".
  swListing: "shown",
  openError: null,
  // "works" | "absent" | "throws"
  vibrate: "works",
  vibrateMessage: "vibrate failed",
  // The state of a new audio context, or null for a browser that has no Web Audio.
  audio: "running",
  audioCreateError: null,
  sampleRate: 48000,
  // "runs" | "stays" | "throws" | "hangs"
  resume: "runs",
  resumeMessage: "resume failed",
  fetchError: null,
  // The answers of `decodeAudioData`, one for each call, the last one repeating: `{ seconds }` or
  // `{ fails }`.
  decode: [{ seconds: 0.5 }],
  bufferError: null,
  startError: null,
  // "plays" | "throws" | "rejects"
  element: "plays",
  elementMessage: "audio failed",
  storage: {},
  storageFull: false,
  storageBlocked: false,
  // The most characters that one value may have, or null for no limit. A quota that a small value
  // fits in and a large one does not.
  storageLimit: null,
  // The translations, by key. A text may hold `{name}` places.
  texts: {},
  // Whether the page has `showNewTaskVisualHint`.
  hint: true,
};

const clone = (value) => JSON.parse(JSON.stringify(value));

const settle = () => new Promise((resolve) => setImmediate(resolve));

class Style {
  constructor(onWrite) {
    return new Proxy(
      { cssText: "" },
      {
        set(target, property, value) {
          target[property] = value;
          onWrite(String(property), value);
          return true;
        },
      },
    );
  }
}

class Element {
  constructor(world, tag) {
    this.world = world;
    this.tagName = String(tag).toUpperCase();
    this.children = [];
    this.parentNode = null;
    this.attributes = new Map();
    this.className = "";
    this.listeners = new Map();
    this._text = "";
    // Only the card that the page puts at the top right is traced.
    this.style = new Style((property, value) => {
      if (this.isCard && ["transform", "transition", "opacity"].includes(property)) {
        world.push({ e: "inpage", op: "style", prop: property, value });
      }
    });
  }

  get isCard() {
    return this.className === "in-page-notification" && this.parentNode !== null;
  }

  get textContent() {
    return this._text;
  }

  set textContent(value) {
    this._text = String(value);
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
    if (this === this.world.document.body && child.className === "in-page-notification") {
      this.world.cardCreated(child);
    }
    return child;
  }

  removeChild(child) {
    const wasCard = child.isCard;
    this.children = this.children.filter((other) => other !== child);
    child.parentNode = null;
    if (wasCard) this.world.push({ e: "inpage", op: "remove" });
    return child;
  }

  querySelector(selector) {
    const name = selector.slice(1);
    for (const child of this.children) {
      if (child.className === name) return child;
      const inner = child.querySelector(selector);
      if (inner) return inner;
    }
    return null;
  }

  addEventListener(type, handler) {
    if (!this.listeners.has(type)) this.listeners.set(type, []);
    this.listeners.get(type).push(handler);
  }
}

export function makeWorld(overrides = {}) {
  const spec = { ...DEFAULTS, ...overrides, storage: { ...(overrides.storage ?? {}) } };
  const events = [];
  const world = { spec, events, now: START };
  world.push = (event) => {
    events.push({ ...event, t: world.now - START });
  };
  const push = world.push;

  // ---- the clock -------------------------------------------------------------------------
  const timers = new Map();
  let nextTimer = 1;
  const addTimer = (callback, ms, period) => {
    const id = nextTimer++;
    timers.set(id, { id, at: world.now + Math.max(0, Number(ms) || 0), callback, period });
    return id;
  };
  const setTimeout = (callback, ms = 0) => addTimer(callback, ms, null);
  const setInterval = (callback, ms = 0) => addTimer(callback, ms, Math.max(1, Number(ms) || 1));
  const clearTimer = (id) => void timers.delete(id);
  const earliest = (limit) => {
    let due = null;
    for (const timer of timers.values()) {
      if (timer.at > limit) continue;
      if (due === null || timer.at < due.at || (timer.at === due.at && timer.id < due.id)) {
        due = timer;
      }
    }
    return due;
  };
  // The time of the next timer, or null when none is set.
  world.nextDue = () => {
    const due = earliest(Number.POSITIVE_INFINITY);
    return due === null ? null : due.at;
  };
  world.fireDue = () => {
    for (;;) {
      const due = earliest(world.now);
      if (due === null) return;
      if (due.period === null) timers.delete(due.id);
      else due.at += due.period;
      due.callback();
    }
  };

  // ---- the document ----------------------------------------------------------------------
  const registered = [];
  let pageTitle = spec.title;
  // The page changes its own title, as another script does: no line in the trace.
  world.setTitle = (value) => {
    pageTitle = String(value);
  };
  const document = {
    body: null,
    get title() {
      return pageTitle;
    },
    set title(value) {
      pageTitle = String(value);
      push({ e: "title", value: pageTitle });
    },
    get hidden() {
      return spec.away === "hidden";
    },
    hasFocus: () => spec.away === "no",
    createElement: (tag) => new Element(world, tag),
    addEventListener(type, handler, options) {
      registered.push({ type, handler, once: Boolean(options && options.once), live: true });
      push({
        e: "listen",
        op: "add",
        type,
        passive: Boolean(options && options.passive),
        once: Boolean(options && options.once),
      });
    },
    removeEventListener(type, handler) {
      const entry = registered.find((item) => item.live && item.type === type && item.handler === handler);
      if (!entry) return;
      entry.live = false;
      push({ e: "listen", op: "remove", type });
    },
  };
  world.document = document;
  document.body = new Element(world, "body");

  world.fire = (type) => {
    for (const entry of registered.filter((item) => item.live && item.type === type)) {
      if (!entry.live) continue;
      if (entry.once) entry.live = false;
      entry.handler({ type });
    }
  };

  // ---- in-page cards ---------------------------------------------------------------------
  world.lastCard = null;
  world.cardCreated = (card) => {
    world.lastCard = card;
    push({
      e: "inpage",
      op: "create",
      title: card.querySelector(".in-page-notification-title").textContent,
      message: card.querySelector(".in-page-notification-message").textContent,
      label: card.querySelector(".in-page-notification-close").getAttribute("aria-label"),
    });
  };
  world.clickClose = () => {
    const card = world.lastCard;
    if (!card) return;
    const button = card.querySelector(".in-page-notification-close");
    for (const handler of button.listeners.get("click") ?? []) handler({ type: "click" });
  };

  // ---- notifications ---------------------------------------------------------------------
  world.permission = spec.notification;
  const waiting = [];
  const opened = [];
  class FakeNotification {
    static get permission() {
      return world.permission;
    }

    static requestPermission() {
      push({ e: "permission", op: "request" });
      if (spec.prompt === "throws") return Promise.reject(new Error(spec.promptMessage));
      if (spec.prompt === "open") return new Promise((resolve) => waiting.push(resolve));
      world.permission = spec.prompt;
      return Promise.resolve(spec.prompt);
    }

    constructor(title, options) {
      if (spec.openError) throw new Error(spec.openError);
      push({ e: "notification", op: "new", title, options: clone(known(options)) });
      this.onclick = null;
      opened.push(this);
    }

    close() {
      push({ e: "notification", op: "close" });
    }
  }
  world.answerPrompt = (value) => {
    world.permission = value;
    for (const resolve of waiting.splice(0)) resolve(value);
  };
  world.clickNotification = () => {
    const last = opened[opened.length - 1];
    if (last && typeof last.onclick === "function") last.onclick();
  };

  // ---- the service worker ----------------------------------------------------------------
  const registration = {
    showNotification(title, options) {
      push({ e: "sw", op: "show", title, options: clone(known(options)) });
      return spec.swShowError ? Promise.reject(new Error(spec.swShowError)) : Promise.resolve();
    },
    get getNotifications() {
      if (spec.swListing === "missing") return undefined;
      return (filter) => {
        push({ e: "sw", op: "query", tag: filter.tag });
        if (spec.swListing === "throws") return Promise.reject(new Error("listing failed"));
        return Promise.resolve(spec.swListing === "shown" ? [{}] : []);
      };
    },
  };
  const serviceWorker = {
    register(url) {
      push({ e: "sw", op: "register", url });
      return spec.swRegisterError ? Promise.reject(new Error(spec.swRegisterError)) : Promise.resolve();
    },
    get ready() {
      push({ e: "sw", op: "ready" });
      return Promise.resolve(registration);
    },
  };

  // ---- the navigator ---------------------------------------------------------------------
  const vibrate = (pattern) => {
    push({ e: "vibrate", pattern: clone(pattern) });
    if (spec.vibrate === "throws") throw new Error(spec.vibrateMessage);
    return true;
  };
  const navigator = new Proxy(
    {},
    {
      has: (_target, name) => {
        if (name === "vibrate") return spec.vibrate !== "absent";
        if (name === "serviceWorker") return spec.serviceWorker;
        return ["userAgent", "userActivation"].includes(name);
      },
      get: (_target, name) => {
        if (name === "userAgent") return spec.userAgent;
        if (name === "vibrate") return spec.vibrate === "absent" ? undefined : vibrate;
        if (name === "serviceWorker") return spec.serviceWorker ? serviceWorker : undefined;
        if (name === "userActivation") {
          return spec.activation
            ? { isActive: spec.activation.active, hasBeenActive: spec.activation.been }
            : undefined;
        }
        return undefined;
      },
    },
  );

  // ---- audio -----------------------------------------------------------------------------
  let bufferCount = 0;
  const makeBuffer = (duration, length = 0) => ({
    label: `buffer#${++bufferCount}`,
    duration,
    channel: new Float32Array(length),
    getChannelData() {
      return this.channel;
    },
  });
  let decodeScript = clone(spec.decode);
  world.setDecode = (script) => {
    decodeScript = clone(script);
  };
  world.audioContext = null;
  class FakeAudioContext {
    constructor() {
      if (spec.audioCreateError) throw new Error(spec.audioCreateError);
      push({ e: "audio", op: "create" });
      this._state = spec.audio;
      this.handlers = [];
      this.destination = {};
      world.audioContext = this;
    }

    get state() {
      return this._state;
    }

    get sampleRate() {
      return spec.sampleRate;
    }

    changeState(state) {
      this._state = state;
      for (const handler of this.handlers.slice()) handler({ type: "statechange" });
    }

    addEventListener(type, handler) {
      if (type !== "statechange") return;
      push({ e: "audio", op: "on_state_change" });
      this.handlers.push(handler);
    }

    resume() {
      push({ e: "audio", op: "resume" });
      switch (spec.resume) {
        case "runs":
          this.changeState("running");
          return Promise.resolve();
        case "stays":
          return Promise.resolve();
        case "throws":
          return Promise.reject(new Error(spec.resumeMessage));
        default:
          return new Promise(() => {});
      }
    }

    decodeAudioData(bytes) {
      push({ e: "audio", op: "decode", bytes: bytes.byteLength });
      const answer = decodeScript.length > 1 ? decodeScript.shift() : decodeScript[0];
      if (answer && "fails" in answer) return Promise.reject(new Error(answer.fails));
      return Promise.resolve(makeBuffer(answer ? answer.seconds : 0));
    }

    createBuffer(_channels, length, rate) {
      if (spec.bufferError) throw new Error(spec.bufferError);
      push({ e: "audio", op: "create_buffer", length, rate });
      return makeBuffer(0.22, length);
    }

    createBufferSource() {
      return {
        buffer: null,
        gainNode: null,
        connect(node) {
          if (node && node.gain) this.gainNode = node;
        },
        addEventListener() {},
        start() {
          if (spec.startError) throw new Error(spec.startError);
          push({ e: "audio", op: "start", buffer: this.buffer.label, gain: this.gainNode.gain.value });
        },
      };
    }

    createGain() {
      let value = 1;
      return {
        gain: {
          get value() {
            return value;
          },
          set value(next) {
            if (!Number.isFinite(next)) throw new TypeError(NON_FINITE_MESSAGE);
            value = next;
          },
        },
        connect() {},
      };
    }
  }
  // The browser changes the state of a context that the page has made. Before that, no one does.
  // A silent change leaves out the `statechange` event, as a browser may.
  world.setAudioState = (state, silent = false) => {
    if (!world.audioContext) return;
    if (silent) world.audioContext._state = state;
    else world.audioContext.changeState(state);
  };

  class FakeAudio {
    constructor(url) {
      if (spec.element === "throws") throw new Error(spec.elementMessage);
      this.url = url;
      this._volume = 1;
    }

    get volume() {
      return this._volume;
    }

    set volume(next) {
      if (!Number.isFinite(next)) throw new TypeError(NON_FINITE_MESSAGE);
      this._volume = next;
    }

    play() {
      push({ e: "audio", op: "element", url: this.url, volume: this.volume });
      push({ e: "audio", op: "play" });
      return spec.element === "rejects" ? Promise.reject(new Error(spec.elementMessage)) : Promise.resolve();
    }
  }

  class FakeFileReader {
    readAsDataURL(file) {
      Promise.resolve().then(() => {
        if (file.readError) {
          this.error = new Error(file.readError);
          if (this.onerror) this.onerror();
        } else {
          this.result = file.dataUri;
          if (this.onload) this.onload();
        }
      });
    }
  }

  // ---- storage ---------------------------------------------------------------------------
  const kept = new Map(Object.entries(spec.storage));
  const blocked = () => {
    if (spec.storageBlocked) throw new Error("storage is blocked");
  };
  const localStorage = {
    getItem(key) {
      blocked();
      return kept.has(key) ? kept.get(key) : null;
    },
    setItem(key, value) {
      blocked();
      if (spec.storageFull) throw new Error("the quota is used up");
      if (spec.storageLimit !== null && String(value).length > spec.storageLimit) {
        throw new Error("the quota is used up");
      }
      kept.set(key, String(value));
      push({ e: "storage", op: "set", key, value: String(value) });
    },
    removeItem(key) {
      blocked();
      kept.delete(key);
      push({ e: "storage", op: "remove", key });
    },
  };

  // ---- the page --------------------------------------------------------------------------
  const interpolate = (text, params) =>
    text.replace(/\{(\w+)\}/g, (whole, name) => (params && name in params ? String(params[name]) : whole));
  const AIIA_I18N = {
    t: (key, params) => (key in spec.texts ? interpolate(spec.texts[key], params) : key),
  };
  class FakeCustomEvent {
    constructor(type, init = {}) {
      this.type = type;
      this.detail = init.detail;
    }
  }

  const sandbox = {
    console: {
      warn: (message) => push({ e: "console", level: "warn", msg: String(message) }),
      error: (message) => push({ e: "console", level: "error", msg: String(message) }),
      debug: () => {},
      log: () => {},
      info: () => {},
    },
    setTimeout,
    clearTimeout: clearTimer,
    setInterval,
    clearInterval: clearTimer,
    Date: class extends Date {
      static now() {
        return world.now;
      }
    },
    document,
    navigator,
    localStorage,
    Blob,
    atob: (text) => {
      try {
        return atob(text);
      } catch {
        throw new Error(CHROME_ATOB_MESSAGE);
      }
    },
    fetch: (url) => {
      push({ e: "fetch", url });
      if (spec.fetchError) return Promise.reject(new Error(spec.fetchError));
      return Promise.resolve({ arrayBuffer: () => Promise.resolve(new ArrayBuffer(4)) });
    },
    FileReader: FakeFileReader,
    CustomEvent: FakeCustomEvent,
    AIIA_I18N,
    showStatus: (message, kind) => push({ e: "status", message, kind }),
    focus: () => push({ e: "focus" }),
    dispatchEvent: (event) => push({ e: "window_event", name: event.type, detail: clone(event.detail) }),
    location: {
      get href() {
        return spec.href;
      },
    },
  };
  if (spec.notification !== null) sandbox.Notification = FakeNotification;
  if (spec.audio !== null) sandbox.AudioContext = FakeAudioContext;
  sandbox.Audio = FakeAudio;
  Object.defineProperty(sandbox, "isSecureContext", {
    get: () => (spec.secure === null ? undefined : spec.secure),
  });
  Object.defineProperty(sandbox, "showNewTaskVisualHint", {
    get: () => (spec.hint ? (count) => push({ e: "hint", count }) : undefined),
  });
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;

  const context = vm.createContext(sandbox);
  for (const file of ["dom-security.js", "notification-manager.js"]) {
    const full = path.join(PAGE_JS, file);
    vm.runInContext(fs.readFileSync(full, "utf8"), context, { filename: full });
  }
  // `testNotification` lives in app.js, which needs the whole page. Its source is cut out of the
  // file and run here, so that the code under test is still the page's own.
  const appSource = fs.readFileSync(path.join(PAGE_JS, "app.js"), "utf8");
  const begin = appSource.indexOf("async function testNotification()");
  const end = appSource.indexOf("\n}\n", begin);
  if (begin < 0 || end < 0) throw new Error("testNotification is not in app.js");
  vm.runInContext(
    `function t(key, params) { return window.AIIA_I18N.t(key, params); }\n${appSource.slice(begin, end + 3)}`,
    context,
  );
  world.context = context;
  world.manager = vm.runInContext("notificationManager", context);
  return world;
}

// JSON cannot carry these numbers, so a scenario writes them as text.
const SPECIAL_NUMBERS = {
  NaN: Number.NaN,
  Infinity: Number.POSITIVE_INFINITY,
  "-Infinity": Number.NEGATIVE_INFINITY,
};
const special = (value) =>
  typeof value === "string" && value in SPECIAL_NUMBERS ? SPECIAL_NUMBERS[value] : value;
const numbers = (config) =>
  Object.fromEntries(Object.entries(config).map(([key, value]) => [key, special(value)]));

// What a step does to the world. `result` lines say what a call answered.
function recordResult(world, op, promise, project = (value) => value) {
  promise.then(
    (value) => world.push({ e: "result", op, value: project(value) }),
    (error) => world.push({ e: "rejected", op, message: String(error && error.message) }),
  );
}

// What a caller reads of the answer to a chosen file. The old page also returned the metadata of a
// sound that failed to decode after it was stored, and the message of the browser for a refused
// write. Nothing reads either, and the Rust port does not carry them.
const stripMeta = (result) => {
  if (result && result.success === false) {
    const { meta: _meta, ...rest } = result;
    if (rest.error === "storage_failed") delete rest.detail;
    return rest;
  }
  if (result && result.success === true) {
    const { name, mime, size } = result.meta;
    return { success: true, meta: { name, mime, size } };
  }
  return result;
};

function applyStep(world, step) {
  const { manager, context } = world;
  switch (step.op) {
    case "init":
      manager.init();
      break;
    case "config":
      manager.updateConfig(numbers(step.config));
      break;
    case "fire":
      world.fire(step.type);
      break;
    case "permission":
      world.permission = step.value;
      break;
    case "audio_state":
      world.setAudioState(step.value, step.silent === true);
      break;
    case "send":
      recordResult(world, "send", manager.sendNotification(step.title, step.message, step.options ?? {}));
      break;
    case "play":
      recordResult(world, "play", manager.playSound(step.name ?? null));
      break;
    case "new_tasks":
      recordResult(
        world,
        "new_tasks",
        manager.dispatchEvent({
          type: "new_tasks",
          count: special(step.count),
          taskIds: step.ids,
          summary: step.summary,
        }),
      );
      break;
    case "dispatch_new_tasks":
      manager.dispatchEvent({
        type: "new_tasks",
        count: special(step.count),
        taskIds: step.ids,
        summary: step.summary,
      });
      break;
    case "dispatch_message":
      manager.dispatchEvent({ title: step.title, message: step.message });
      break;
    case "test":
      vm.runInContext("testNotification()", context);
      break;
    case "request_permission":
      recordResult(world, "request_permission", manager.requestPermission());
      break;
    case "save_sound":
      recordResult(world, "save_sound", manager.saveCustomSoundFromFile({ ...step.file }), stripMeta);
      break;
    case "clear_sound":
      manager.clearCustomSound();
      break;
    case "meta":
      world.push({ e: "result", op: "meta", value: manager.getCustomSoundMeta() });
      break;
    case "status": {
      const status = manager.getStatus();
      world.push({
        e: "result",
        op: "status",
        value: {
          supported: status.supported,
          permission: status.permission,
          serviceWorkerRegistered: status.serviceWorkerRegistered,
          audioContext: status.audioContext,
        },
      });
      break;
    }
    case "click_notification":
      world.clickNotification();
      break;
    case "click_close":
      world.clickClose();
      break;
    case "answer_prompt":
      world.answerPrompt(step.value);
      break;
    case "title":
      world.setTitle(step.value);
      break;
    case "world":
      Object.assign(world.spec, step.set);
      if ("decode" in step.set) world.setDecode(step.set.decode);
      break;
    default:
      throw new Error(`unknown step ${step.op}`);
  }
}

// Play a scenario: the lines that each step left, in the order that they happened. A step that
// starts two flows at once carries `unordered`, and the Rust replay compares its lines sorted.
export async function play(scenario) {
  const world = makeWorld(scenario.spec ?? {});
  const perStep = [];
  for (const step of scenario.steps) {
    const from = world.events.length;
    if (step.op === "advance") {
      // The clock jumps from one timer to the next. The Rust replay moves it one millisecond at a
      // time, and the two agree because every timer is set for a whole millisecond.
      const target = world.now + step.ms;
      for (;;) {
        const next = world.nextDue();
        if (next === null || next > target) break;
        world.now = Math.max(world.now, next);
        world.fireDue();
        await settle();
      }
      world.now = target;
    } else {
      applyStep(world, step);
      await settle();
    }
    perStep.push(world.events.slice(from));
  }
  return perStep;
}
