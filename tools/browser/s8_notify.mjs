#!/usr/bin/env node
// Browser test of slice S8 (notifications, sound, vibration and the iOS home screen hint), in
// Chromium and WebKit.
//
// What it does:
//   1. Starts the Python oracle and the dev proxy of `tools/ui-dev/lib.mjs`. The proxy serves the
//      Rust page at `site.base`. The oracle serves the old page at `oracle.base`.
//   2. Opens a fresh browser context for each scenario. A script that runs before the page
//      replaces what the browser would do with a stub that writes every call to a log:
//      `Notification`, the service worker's `showNotification`, `navigator.vibrate`, Web Audio,
//      `<audio>`, `fetch` of the sounds, and the visibility of the tab. The old page and the Rust
//      page get the same stubs.
//   3. Runs the same steps on both pages and compares the logs, the cards, the title, the stored
//      events and the answers. The rows of `parity-checklist.md` that these steps cover are F-02
//      to F-11 and H-01 to H-05. F-01 and F-12 belong to the settings dialog (S9).
//   4. Writes every check to a report, with the engine, the row and the difference for a failure.
//
// The slices that call the manager (S3, S4, S9) have not landed. The Rust page offers the calls
// they will make as exports (`s8_*`, see `crates/aiia-ui/src/notifications/hooks.rs`). The old
// page gets the same calls through `notificationManager`. The old page also gets an empty task
// list, so that its own scripts raise no notification during a run.
//
// A headless engine does not lock audio, and it reports a page as used from the start. The stub
// therefore owns the state of every audio context. It is `running`, or `suspended` with
// `audioLocked`, and a gesture unlocks it only in a trusted `click`, `keydown` (not Escape) or
// `touchend` handler. With `fresh` the stub also reports a page that nobody has used until the
// first trusted input. The real lock of a browser is not tested here.
//
// The offline rows H-03 and H-04 switch the network of the browser context off and on. A stopped
// server would look the same to the worker and to the offline page.
//
// No headless run can see the banner of the operating system, the `notificationclick` handler of
// the worker (the old script, unchanged), the vibration motor, a speaker or the Bark fields (S9).
// The evidence file lists them with the reason.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//   - `AIIA_BROWSER_WORK` is the work directory. Two runs at the same time need two of them.
//
// Usage:
//   node tools/browser/s8_notify.mjs [--engine chromium|webkit] [--only WORD|WORD] [--out FILE]
// A word is a row (`F-02`) or a part of a scenario name. The sections are `ios` (H-05), `install`
// (H-01, H-02), `offline` (H-03, H-04) and `teardown`.

import { createHash } from "node:crypto";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";

import { allowNoise, captureConsole, explainNoise, fetchReadable, loadPlaywright, noiseText, openPage, skipWithoutOracle, sleep, startRust, startSite, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects. A line that no pattern names is listed at the end and counts as a finding.
allowNoise(/^Notification service worker registration failed: (?:blocked by the test|Cannot read properties of undefined \(reading 'scope'\)|undefined is not an object \(evaluating 'registration\.scope'\)|can't access property "scope", registration is undefined)$/, "a section makes the registration fail or answer with nothing");
allowNoise(/^Play sound failed: createBufferSource refused by the test$/, "a section makes the sound refuse");
allowNoise(/^Service worker notification was silently dropped \(likely an embedded webview host\); falling back to page Notification$/, "a section drops the notification of the service worker on purpose");
allowNoise(/^Failed to load resource: (?:net::ERR_INTERNET_DISCONNECTED|WebKit encountered an internal error) @ \/(?:\?_offline_ping=\d+|api\/config)$/, "the offline section cuts the network, so the pings and the config read of the page fail");
allowNoise(/^Failed to load resource: the server responded with a status of 503 \(Service Unavailable \(offline\)\) @ \/static\/js\/never-loaded\.js$/, "the offline section asks for a file that the worker never cached, and the worker answers 503");
allowNoise(/^Failed to load resource: the server responded with a status of 503 \(Service Unavailable \(offline\)\) @ \/static\/lottie\/overview\.json$/, "the offline section takes the kept animation out of the cache and cuts the network, so the worker answers 503 and the page shows its still picture");

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s8-browser";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const ONLY = option("only", "")
  .split("|")
  .filter(Boolean);
const OUT = option("out", path.join(WORK, "report.json"));

const playwright = loadPlaywright();
const VERSION = wasmManifest().version;

// A context that remembers which routes answered 429 to each of its pages, for `oracleConsoleNoise`.
async function newContext(browser, options) {
  const context = await browser.newContext(options);
  context.on("response", (response) => {
    if (response.status() !== 429) return;
    const frame = response.frame();
    const page = frame && frame.page();
    if (page) (page.limitedPaths ||= []).push(new URL(response.url()).pathname);
  });
  return context;
}

// The oracle limits a route without its own cap to 60 answers a minute. Each page asks for
// feedback prompts three times at start; one fresh Rust page per scenario eventually hits 429 on
// `/api/get-feedback-prompts`. Chromium logs each failed load as a console error. The same pattern
// as `s10_theme.mjs` explains only as many of those lines as the page actually received on that route.
const LIMITED_ROUTE = "/api/get-feedback-prompts";
const OLD_PROMPTS_WARNING = /^Failed to fetch feedback prompts; using in-memory defaults:(?:[\s\S]*HTTP 429| Error$)/;
const onLimitedRoute = (entry) => (noiseText(entry).split(" @ ")[1] || "").split("?")[0] === LIMITED_ROUTE;
const explainedOracleLimit = (logs) => {
  const limited = ((logs.page && logs.page.limitedPaths) || []).filter((path) => path === LIMITED_ROUTE).length;
  let spareStatus = limited;
  let spareWarning = limited;
  const lines = new Set();
  for (const entry of logs.console) {
    if (!["error", "warning"].includes(entry.type)) continue;
    if (spareStatus > 0 && /status of 429/i.test(entry.text) && onLimitedRoute(entry)) {
      spareStatus -= 1;
      lines.add(entry);
    } else if (spareWarning > 0 && OLD_PROMPTS_WARNING.test(entry.text)) {
      spareWarning -= 1;
      lines.add(entry);
    }
  }
  return lines;
};
explainNoise(`the oracle limits ${LIMITED_ROUTE} and both pages ask for it three times at the start`, explainedOracleLimit);

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

// Runs before every script of the page. `config` is the state of the world. A step of a scenario
// changes `window.__world.cfg` later.
function installWorld(config) {
  const world = {
    log: [],
    notifications: [],
    context: null,
    cfg: {
      permission: "default",
      answer: "granted",
      hidden: false,
      focus: true,
      failSource: false,
      failAudio: false,
      swFails: false,
      swDrops: false,
      audioLocked: false,
      fresh: false,
      ...config,
    },
    t0: performance.now(),
    markAt: 0,
    markIndex: 0,
  };
  window.__world = world;
  const note = (kind, data = {}) => {
    world.log.push({ at: Math.round(performance.now() - world.t0), kind, ...data });
  };
  const plain = (value) => (value === undefined ? null : JSON.parse(JSON.stringify(value)));
  const where = (url) => {
    try {
      const parsed = new URL(String(url), location.href);
      return parsed.pathname + parsed.search;
    } catch {
      return String(url);
    }
  };
  const inEvent = () => (window.event ? window.event.type : null);

  // The glue under the URL that the page itself imported, so that the call reaches the module
  // that is running. The page behind the proxy and the Rust server write different `?v=` values.
  performance.setResourceTimingBufferSize(2000);
  window.__glue = () => {
    const entry = performance.getEntriesByType("resource").find((item) => /\/static\/js\/wasm\/app\.js(\?|$)/.test(item.name));
    return import(entry ? entry.name : "/static/js/wasm/app.js");
  };

  window.__mark = () => {
    world.markAt = performance.now() - world.t0;
    world.markIndex = world.log.length;
  };
  window.__take = () => ({
    startup: world.log.slice(0, world.markIndex),
    log: world.log.slice(world.markIndex).map((entry) => ({ ...entry, at: entry.at - Math.round(world.markAt) })),
  });

  let permission = world.cfg.permission;
  class FakeNotification {
    constructor(title, options) {
      note("page-notification", { title, options: plain(options) });
      this.title = title;
      world.notifications.push(this);
    }
    close() {
      note("page-notification-close", { title: this.title });
    }
    static get permission() {
      return permission;
    }
    // No declared parameter, as in the browsers: the old manager takes a `length` above zero for
    // the callback API of Safari 14 and before.
    static requestPermission() {
      note("request-permission", { event: inEvent() });
      return new Promise((resolve) => {
        setTimeout(() => {
          permission = world.cfg.answer;
          resolve(permission);
        }, 0);
      });
    }
  }
  Object.defineProperty(window, "Notification", { value: FakeNotification, configurable: true, writable: true });

  if (navigator.serviceWorker) {
    const container = navigator.serviceWorker;
    const register = container.register.bind(container);
    Object.defineProperty(container, "register", {
      configurable: true,
      writable: true,
      value: (url, options) => {
        note("sw-register", { url: where(url), options: plain(options) });
        if (world.cfg.swFails) return Promise.reject(new Error("blocked by the test"));
        return register(url, options).then((registration) => {
          note("sw-registered", { scope: where(registration.scope) });
          return registration;
        });
      },
    });
  }
  if (window.ServiceWorkerRegistration) {
    const proto = ServiceWorkerRegistration.prototype;
    proto.showNotification = function showNotification(title, options) {
      note("sw-notify", { title, options: plain(options) });
      return Promise.resolve();
    };
    proto.getNotifications = function getNotifications(filter) {
      note("sw-get-notifications", { filter: plain(filter) });
      return Promise.resolve(world.cfg.swDrops ? [] : [{ tag: filter && filter.tag }]);
    };
  }

  Object.defineProperty(navigator, "vibrate", {
    configurable: true,
    writable: true,
    value: (pattern) => {
      note("vibrate", { pattern: plain(pattern) });
      return true;
    },
  });

  window.focus = () => note("window-focus");

  // A fresh page, as a person opens it: no activation until the first trusted input. Escape does
  // not count, as in the browsers.
  const counts = (event) => event && event.isTrusted && !(event.type === "keydown" && event.key === "Escape");
  if (world.cfg.fresh) {
    let been = false;
    let until = 0;
    const activation = {
      get hasBeenActive() {
        return been;
      },
      get isActive() {
        return performance.now() < until;
      },
    };
    Object.defineProperty(navigator, "userActivation", { configurable: true, get: () => activation });
    for (const type of ["mousedown", "pointerdown", "keydown", "touchend"]) {
      window.addEventListener(
        type,
        (event) => {
          if (!counts(event)) return;
          been = true;
          until = performance.now() + 5000;
        },
        true,
      );
    }
  }

  // The listener of the stub itself must not look like one of the page, so it uses the function
  // that the browser gave, before a test patches the prototype.
  const nativeAdd = EventTarget.prototype.addEventListener;
  const NativeContext = window.AudioContext || window.webkitAudioContext;
  if (NativeContext) {
    class LoggedContext extends NativeContext {
      constructor(...rest) {
        super(...rest);
        this.__hold = world.cfg.audioLocked ? "suspended" : null;
        this.__waiters = [];
        this.__noted = this.state;
        world.context = this;
        note("audio-context", { state: this.state });
        nativeAdd.call(this, "statechange", () => {
          if (this.__noted === this.state) return;
          this.__noted = this.state;
          note("audio-state", { state: this.state });
        });
      }
      // The state is the one of the test, not the one of the engine. Chromium starts a context in
      // `running` and WebKit starts it in `suspended`, then flips it at a time of its own. A
      // locked or interrupted context stays in its state until a gesture lets it run.
      get state() {
        return this.__hold || "running";
      }
      hold(state) {
        this.__hold = state;
        this.dispatchEvent(new Event("statechange"));
      }
      // A held context answers a resume only inside a trusted gesture. Any other call waits, as a
      // call before the first gesture does, and is answered by the unlock that comes later.
      resume() {
        note("resume", { before: this.state, event: inEvent() });
        if (!this.__hold) {
          super.resume().catch(() => {});
          return Promise.resolve();
        }
        const gesture = window.event;
        if (!(counts(gesture) && ["click", "keydown", "touchend"].includes(gesture.type))) {
          return new Promise((resolve) => this.__waiters.push(resolve));
        }
        this.__hold = null;
        super.resume().catch(() => {});
        const settled = Promise.resolve();
        // The browsers settle the promise first and fire `statechange` in a later task.
        settled.then(() => setTimeout(() => this.dispatchEvent(new Event("statechange")), 0));
        for (const answer of this.__waiters.splice(0)) settled.then(answer);
        return settled;
      }
      createBufferSource() {
        if (world.cfg.failSource) {
          note("source-fail");
          throw new Error("createBufferSource refused by the test");
        }
        const source = super.createBufferSource();
        const start = source.start.bind(source);
        source.start = (...rest) => {
          note("source-start");
          return start(...rest);
        };
        return source;
      }
      decodeAudioData(...rest) {
        note("decode");
        return super.decodeAudioData(...rest);
      }
    }
    window.AudioContext = LoggedContext;
    if (window.webkitAudioContext) window.webkitAudioContext = LoggedContext;
  }

  HTMLMediaElement.prototype.play = function play() {
    note("audio-play", { src: where(this.currentSrc || this.src), volume: Math.round(this.volume * 100) / 100 });
    return world.cfg.failAudio ? Promise.reject(new DOMException("blocked by the test", "NotAllowedError")) : Promise.resolve();
  };

  Object.defineProperty(document, "hidden", { configurable: true, get: () => world.cfg.hidden });
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => (world.cfg.hidden ? "hidden" : "visible") });
  document.hasFocus = () => world.cfg.focus;

  const nativeFetch = window.fetch.bind(window);
  window.fetch = (input, init) => {
    const request = typeof input === "string" || input instanceof URL ? null : input;
    const url = where(request ? request.url : input);
    if (url.startsWith("/sounds/") || url.startsWith("/icons/") || url.includes("ios-a2hs-dismiss")) {
      note("fetch", {
        url,
        method: (init && init.method) || (request && request.method) || "GET",
        keepalive: Boolean((init && init.keepalive) || (request && request.keepalive)),
      });
    }
    return nativeFetch(input, init);
  };
  const nativeLog = console.log.bind(console);
  console.log = (...rest) => {
    if (typeof rest[0] === "string" && rest[0].startsWith("[aiia] started")) note("aiia-started");
    nativeLog(...rest);
  };

  window.addEventListener("notification-permission-changed", (event) => {
    note("permission-event", { permission: event.detail && event.detail.permission });
  });
  document.addEventListener("DOMContentLoaded", () => {
    const element = document.querySelector("title");
    if (element) {
      new MutationObserver(() => note("title", { title: document.title })).observe(element, {
        childList: true,
        characterData: true,
        subtree: true,
      });
    }
    new MutationObserver((records) => {
      for (const record of records) {
        for (const node of record.addedNodes) {
          if (node.id === "ios-a2hs-hint-banner") {
            note("banner-added", { html: node.outerHTML });
          }
        }
        for (const node of record.removedNodes) {
          if (node.id === "ios-a2hs-hint-banner") note("banner-removed");
        }
        if (record.type === "attributes" && record.target.id === "ios-a2hs-hint-banner") {
          note("banner-class", { className: record.target.className });
        }
      }
    }).observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["class"] });
  });
}

const worldScript = (config) => `(${installWorld.toString()})(${JSON.stringify(config)})`;

const NO_TASKS = JSON.stringify({
  server_time: 1796184577.97,
  stats: { active: 0, completed: 0, max: 10, pending: 0, total: 0 },
  success: true,
  tasks: [],
});

async function openOld(context, running, { serverConfig, base = running.oracle.base } = {}) {
  const page = await context.newPage();
  const logs = { console: [], errors: [] };
  captureConsole(page, logs);
  page.on("pageerror", (error) => logs.errors.push(String(error)));
  await page.route("**/api/tasks", (route) => route.fulfill({ status: 200, contentType: "application/json", body: NO_TASKS }));
  if (serverConfig) {
    await page.route("**/api/get-notification-config", async (route) => {
      const response = await fetchReadable(route);
      const body = await response.json();
      await route.fulfill({ response, json: { ...body, config: { ...body.config, ...serverConfig } } });
    });
  }
  for (let attempt = 0; attempt < 8; attempt += 1) {
    const response = await page.goto(`${base}/`, { waitUntil: "load" });
    if (response && response.status() !== 429) break;
    await sleep(4000);
  }
  await sleep(1500);
  return { page, logs };
}

// The calls that S3, S4 and S9 will make, as one function that runs in the page. `side` is `old`
// (`notificationManager`) or `rust` (the exports of the glue).
const call = (page, side, name, argv = []) =>
  page.evaluate(
    async ({ side, name, argv }) => {
      const glue = side === "rust" ? await window.__glue() : null;
      const manager = side === "old" ? notificationManager : null;
      const bytes = (text) => Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
      const timeout = (ms, value) => new Promise((resolve) => setTimeout(() => resolve(value), ms));
      switch (name) {
        case "init":
          return Promise.race([
            (side === "old" ? manager.init() : glue.s8_init()).then(() => "done"),
            timeout(8000, "timeout"),
          ]);
        case "status":
          return side === "old"
            ? {
                supported: manager.isSupported,
                permission: manager.permission,
                serviceWorkerRegistered: Boolean(manager.serviceWorkerRegistration),
                audioContext: manager.audioContext ? manager.audioContext.state : "unavailable",
              }
            : JSON.parse(glue.s8_status());
        case "config":
          return side === "old" ? (manager.updateConfig(argv[0]), true) : glue.s8_update_config(JSON.stringify(argv[0]));
        case "dispatch":
          if (side === "old") {
            manager.dispatchEvent({ type: "new_tasks", count: argv[0], taskIds: argv[1], summary: argv[2] });
            return true;
          }
          return glue.s8_dispatch_new_tasks(argv[0], argv[1], argv[2]);
        case "send": {
          const [title, message, options] = argv;
          if (side === "old") return manager.sendNotification(title, message, options);
          return JSON.parse(await glue.s8_send(title, message, JSON.stringify(options)));
        }
        case "play":
          return side === "old" ? manager.playSound(argv[0]) : glue.s8_play_sound(argv[0]);
        case "save": {
          const [name, type, data] = argv;
          const file = new File([bytes(data)], name, { type });
          if (side === "old") {
            const answer = await manager.saveCustomSoundFromFile(file);
            const meta = answer.meta ? { name: answer.meta.name, mime: answer.meta.mime, size: answer.meta.size } : undefined;
            return { success: answer.success, error: answer.error, meta };
          }
          const answer = JSON.parse(await glue.s8_save_sound(file));
          return { success: answer.success, error: answer.error, meta: answer.meta };
        }
        case "clear":
          return side === "old" ? (manager.clearCustomSound(), true) : (glue.s8_clear_sound(), true);
        case "meta":
          return side === "old" ? manager.getCustomSoundMeta() : JSON.parse(glue.s8_sound_meta());
        case "test":
          if (side === "old") {
            await testNotification();
            return true;
          }
          glue.s8_run_test();
          return true;
        case "prepare":
          if (side === "old") delete window.showNewTaskVisualHint;
          return true;
        case "display":
          document.getElementById("no-content-container").style.display = argv[0];
          return true;
        default:
          throw new Error(`no call ${name}`);
      }
    },
    { side, name, argv },
  );

// What the page shows, for the comparison. The cards are compared as markup and as the styles that
// the browser computed from it.
const snapshot = (page) =>
  page.evaluate(async () => {
    // A card slides in over 300 ms, from a frame that each page gets at its own time. The state
    // that counts is the one after the slide, so wait for the transitions of the cards.
    if (typeof document.getAnimations === "function") {
      const sliding = document
        .getAnimations()
        .filter((animation) => animation.effect && animation.effect.target && animation.effect.target.closest && animation.effect.target.closest(".in-page-notification"))
        .map((animation) => animation.finished.catch(() => null));
      await Promise.race([Promise.all(sliding), new Promise((resolve) => setTimeout(resolve, 1500))]);
    }
    const cards = [...document.querySelectorAll(".in-page-notification")].map((element) => {
      const style = getComputedStyle(element);
      const close = element.querySelector(".in-page-notification-close");
      return {
        html: element.outerHTML,
        computed: {
          position: style.position,
          top: style.top,
          right: style.right,
          zIndex: style.zIndex,
          opacity: style.opacity,
          transform: style.transform,
          transition: style.transition,
          borderRadius: style.borderRadius,
          padding: style.padding,
          maxWidth: style.maxWidth,
          color: style.color,
          backgroundColor: style.backgroundColor,
          closeColor: close ? getComputedStyle(close).color : null,
        },
      };
    });
    let events = null;
    try {
      const raw = localStorage.getItem("ai-intervention-fallback-events");
      events = raw
        ? JSON.parse(raw).map((entry) => ({
            ...entry,
            timestamp: typeof entry.timestamp,
            url: String(entry.url).split(location.origin).join("<origin>"),
            userAgent: entry.userAgent === navigator.userAgent ? "<ua>" : entry.userAgent,
          }))
        : null;
    } catch (error) {
      events = `unreadable: ${error}`;
    }
    const stored = localStorage.getItem("aiia.notif.customSound.v1");
    let custom = null;
    if (stored) {
      const entry = JSON.parse(stored);
      custom = { ...entry, uploadedAt: typeof entry.uploadedAt, dataUri: `${entry.dataUri.length}:${entry.dataUri.slice(0, 40)}` };
    }
    const toast = document.getElementById("_aiia-toast");
    const inline = (id) => {
      const element = document.getElementById(id);
      return element ? { text: element.textContent, className: element.className, display: element.style.display } : null;
    };
    return {
      cards,
      title: document.title,
      events,
      custom,
      toast: toast ? { text: toast.textContent, opacity: toast.style.opacity } : null,
      task: inline("status-message"),
      waiting: inline("no-content-status-message"),
    };
  });

const wait = (ms) => ({ do: "wait", ms });
const mark = { do: "mark" };
const click = { do: "click" };
const snap = (name) => ({ do: "snap", name });

async function runStep(side, page, stepSpec, record, pending) {
  const spec = stepSpec;
  switch (spec.do) {
    case "wait":
      await sleep(spec.ms);
      return;
    case "mark":
      await page.evaluate(() => window.__mark());
      return;
    case "click":
      await page.bringToFront();
      await page.mouse.click(2, 2);
      return;
    case "key":
      await page.bringToFront();
      await page.keyboard.press("x");
      return;
    case "escape":
      await page.bringToFront();
      await page.keyboard.press("Escape");
      return;
    case "touch":
      await page.evaluate(() => document.body.dispatchEvent(new Event("touchstart", { bubbles: true })));
      return;
    case "touchend":
      await page.evaluate(() => document.body.dispatchEvent(new Event("touchend", { bubbles: true })));
      return;
    case "hold":
      await page.evaluate((state) => window.__world.context.hold(state), spec.state);
      return;
    case "notification-click":
      await page.evaluate(() => {
        const last = window.__world.notifications.at(-1);
        if (last && typeof last.onclick === "function") last.onclick(new Event("click"));
      });
      return;
    case "set":
      await page.evaluate((cfg) => Object.assign(window.__world.cfg, cfg), spec.cfg);
      return;
    case "snap":
      record.snaps[spec.name] = await snapshot(page);
      return;
    case "status":
      record.results.push({ status: await call(page, side, "status") });
      return;
    case "send":
      record.results.push({ send: await call(page, side, "send", [spec.title, spec.message, spec.options || {}]) });
      return;
    case "play": {
      const running = call(page, side, "play", [spec.name ?? null]).then((value) => record.results.push({ play: value }));
      if (spec.background) pending.push(running);
      else await running;
      return;
    }
    case "save":
      record.results.push({ save: await call(page, side, "save", [spec.name, spec.type, spec.data]) });
      return;
    case "meta":
      record.results.push({ meta: await call(page, side, "meta") });
      return;
    case "dispatch":
      await call(page, side, "dispatch", [spec.count, spec.ids, spec.summary]);
      return;
    case "config":
      await call(page, side, "config", [spec.update]);
      return;
    default:
      await call(page, side, spec.do, spec.argv || []);
  }
}

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

function firstDiff(a, b) {
  const left = typeof a === "string" ? a : JSON.stringify(a);
  const right = typeof b === "string" ? b : JSON.stringify(b);
  if (left === right) return `equal, ${left.length} characters`;
  let at = 0;
  while (at < left.length && at < right.length && left[at] === right[at]) at += 1;
  const cut = (text) => JSON.stringify(text.slice(Math.max(0, at - 40), at + 70));
  return `at ${at}: old ${cut(left)} Rust ${cut(right)}`;
}

// The log without times and without the address of the page.
const bare = (log, origin) => log.map(({ at, ...rest }) => JSON.parse(JSON.stringify(rest).split(origin).join("<origin>")));
const sorted = (list) => list.map((entry) => JSON.stringify(entry)).sort();

function summary(log) {
  const counts = {};
  for (const entry of log) counts[entry.kind] = (counts[entry.kind] || 0) + 1;
  return JSON.stringify(counts);
}

function compareLog(engine, row, label, oldLog, rustLog, origins, { ordered = true, tolerance = 350, timed = true } = {}) {
  const a = bare(oldLog, origins.old);
  const b = bare(rustLog, origins.rust);
  const sameSequence = same(a, b);
  const sameMembers = same(sorted(a), sorted(b));
  if (sameSequence) {
    check(engine, row, `${label}: the same ${a.length} log entries in the same order (${summary(oldLog)})`, true);
    if (timed) {
      const deviation = Math.max(0, ...oldLog.map((entry, index) => Math.abs(entry.at - rustLog[index].at)));
      check(engine, row, `${label}: the entries come at the same times, within ${tolerance} ms`, deviation <= tolerance, `largest difference ${deviation} ms`);
    }
    return;
  }
  const detail = sameMembers ? `same entries in another order: ${firstDiff(a, b)}` : firstDiff(a, b);
  check(engine, row, `${label}: the same log entries${ordered ? " in the same order" : ""}`, !ordered && sameMembers, `${detail}; old ${summary(oldLog)}; Rust ${summary(rustLog)}`);
}

// A text of the Rust page that still holds `{{name}}` or an ICU block is a lookup that did not
// render. The comparison with the old page fails on such a text, and the row `S8-i18n` says why.
const FILLER = /\{\{\w+\}\}|\{\w+,\s*(?:plural|selectordinal|select),/;
function rawTemplates(value, found = []) {
  if (typeof value === "string") {
    if (FILLER.test(value)) found.push(value);
  } else if (Array.isArray(value)) {
    for (const item of value) rawTemplates(item, found);
  } else if (value && typeof value === "object") {
    for (const item of Object.values(value)) rawTemplates(item, found);
  }
  return found;
}

function compareRecords(engine, row, scenario, old, rust, origins) {
  const raw = rawTemplates({ startup: rust.startup, log: rust.log, snaps: rust.snaps, results: rust.results });
  check(engine, "S8-i18n", `${scenario.name}: ${raw.length} texts of the Rust page show a raw template`, raw.length === 0, raw.slice(0, 3).map((text) => JSON.stringify(text)).join(" "));
  // The writes to the title at load belong to S1, so they are left out. The times of the start
  // depend on when each page began, so they are left out too.
  const startOf = (log) => log.filter((entry) => entry.kind !== "title");
  compareLog(engine, "S8-init", `${scenario.name}, start`, startOf(old.startup), startOf(rust.startup), origins, { ordered: false, timed: false });
  compareLog(engine, row, scenario.name, old.log, rust.log, origins, { ordered: scenario.ordered !== false, tolerance: scenario.tolerance });
  // A scenario with `titleFree` lets its snapshots land near a tick of the title flash. The flash
  // has rows of its own (F-04, F-11), so the prefix that the flash puts in front of the title is
  // cut from the title here.
  const shown = (snap) => (scenario.titleFree && snap && typeof snap.title === "string" ? { ...snap, title: snap.title.replace(/^\[Notification\] /, "") } : snap);
  for (const name of Object.keys(old.snaps)) {
    check(engine, row, `${scenario.name}, ${name}: the page shows the same`, same(shown(old.snaps[name]), shown(rust.snaps[name])), firstDiff(shown(old.snaps[name]), shown(rust.snaps[name])));
  }
  check(engine, row, `${scenario.name}: the same ${old.results.length} answers`, same(old.results, rust.results), firstDiff(old.results, rust.results));

  const stored = (record) => Object.values(record.snaps).map((snap) => snap.events);
  if (stored(old).some(Boolean)) {
    check(engine, "F-10", `${scenario.name}: the stored fallback events have the same shape`, same(stored(old), stored(rust)), firstDiff(stored(old), stored(rust)));
  }
  const flashes = (record) => record.log.filter((entry) => entry.kind === "title");
  const oldFlash = flashes(old);
  if (oldFlash.length) {
    const rustFlash = flashes(rust);
    const texts = (list) => list.map((entry) => entry.title);
    const gaps = (list) => list.slice(1).map((entry, index) => entry.at - list[index].at);
    const oldGaps = gaps(oldFlash);
    const rustGaps = gaps(rustFlash);
    const together = oldGaps.length === rustGaps.length && oldGaps.every((gap, index) => Math.abs(gap - rustGaps[index]) <= 300);
    check(engine, "F-11", `${scenario.name}: the title shows the same texts, with the same gaps`, same(texts(oldFlash), texts(rustFlash)) && together, JSON.stringify({ old: texts(oldFlash), rust: texts(rustFlash), oldGaps, rustGaps }));
  }
}

const wav = ({ seconds, extra = 0 }) => {
  const rate = 8000;
  const samples = Math.round(seconds * rate) + extra;
  const buffer = Buffer.alloc(44 + samples);
  buffer.write("RIFF", 0);
  buffer.writeUInt32LE(36 + samples, 4);
  buffer.write("WAVE", 8);
  buffer.write("fmt ", 12);
  buffer.writeUInt32LE(16, 16);
  buffer.writeUInt16LE(1, 20);
  buffer.writeUInt16LE(1, 22);
  buffer.writeUInt32LE(rate, 24);
  buffer.writeUInt32LE(rate, 28);
  buffer.writeUInt16LE(1, 32);
  buffer.writeUInt16LE(8, 34);
  buffer.write("data", 36);
  buffer.writeUInt32LE(samples, 40);
  for (let i = 0; i < samples; i += 1) buffer[44 + i] = 128 + Math.round(40 * Math.sin(i / 12));
  return buffer.toString("base64");
};

// 716,800 bytes is the limit of the custom sound: 700 KiB.
const LIMIT_BYTES = 700 * 1024;
const WAV_SMALL = wav({ seconds: 1 });
const WAV_LONG = wav({ seconds: 31 });
const WAV_AT_LIMIT = wav({ seconds: (LIMIT_BYTES - 44) / 8000 });
const WAV_OVER_LIMIT = wav({ seconds: (LIMIT_BYTES - 44) / 8000, extra: 1 });

// The old page has no task, so it shows the waiting page, and the Rust page has no task list yet.
// Both get the task page, so that the status line takes the same branch.
const SETTLE = [{ do: "display", argv: ["none"] }, wait(600), mark];

const SCENARIOS = [
  {
    name: "permission, default, answered granted",
    row: "F-02",
    world: { permission: "default", answer: "granted" },
    steps: [...SETTLE, { do: "status" }, click, wait(300), { do: "status" }, click, { do: "key" }, { do: "touch" }, wait(300), { do: "status" }],
  },
  {
    name: "permission, default, answered denied",
    row: "F-02",
    world: { permission: "default", answer: "denied" },
    steps: [...SETTLE, click, wait(300), { do: "status" }, click, { do: "key" }, wait(300)],
  },
  {
    name: "permission, default, prompt closed",
    row: "F-02",
    world: { permission: "default", answer: "default" },
    steps: [...SETTLE, { do: "touch" }, wait(300), click, wait(150), { do: "key" }, wait(300), { do: "status" }],
  },
  {
    name: "permission, granted, no request on a click",
    row: "F-02",
    world: { permission: "granted" },
    steps: [...SETTLE, { do: "status" }, click, { do: "key" }, wait(300)],
  },
  {
    name: "permission, denied, no request on a click",
    row: "F-02",
    world: { permission: "denied" },
    steps: [...SETTLE, { do: "status" }, click, { do: "key" }, wait(300)],
  },
  {
    name: "automatic request off",
    row: "F-02",
    world: { permission: "default", answer: "granted" },
    server: { auto_request_permission: false },
    steps: [...SETTLE, click, wait(300), { do: "status" }],
  },
  {
    name: "new task, tab hidden, permission granted",
    row: "F-03",
    world: { permission: "granted", hidden: true },
    steps: [...SETTLE, { do: "dispatch", count: 1, ids: ["t1"], summary: "Please review the plan" }, wait(1500), snap("after")],
    ordered: false,
  },
  {
    name: "new task, tab hidden, permission granted, three tasks",
    row: "F-03",
    world: { permission: "granted", hidden: true },
    steps: [...SETTLE, { do: "dispatch", count: 3, ids: ["a", "b", "c"], summary: "" }, wait(1500), snap("after")],
    ordered: false,
  },
  {
    name: "new task, tab hidden, no service worker (vibration)",
    row: "F-09",
    world: { permission: "granted", hidden: true, swFails: true },
    steps: [...SETTLE, { do: "dispatch", count: 1, ids: ["t1"], summary: "Please review the plan" }, wait(1500), snap("after")],
    ordered: false,
  },
  {
    name: "new task, tab hidden, service worker drops the notification",
    row: "F-03",
    world: { permission: "granted", hidden: true, swDrops: true },
    steps: [...SETTLE, { do: "dispatch", count: 1, ids: ["t1"], summary: "Hello" }, wait(1500), snap("after")],
    ordered: false,
  },
  // The title flash starts with a timer of one second and toggles at each tick. A snapshot taken
  // 100 ms from a tick shows the old page or the Rust page one phase ahead, whichever the load
  // favors, so the snapshots of the three rows that watch the title (here and at the test button)
  // sit in the middle of a phase: 3.5 s after the dispatch, and 1.5 s after the test.
  {
    name: "new task, tab hidden, permission denied",
    row: "F-04",
    world: { permission: "denied", hidden: true },
    steps: [
      ...SETTLE,
      { do: "dispatch", count: 1, ids: ["t1"], summary: "Please review the plan" },
      wait(500),
      snap("card"),
      wait(3000),
      snap("title flashing"),
      wait(3600),
      snap("card gone"),
      wait(2000),
      snap("title back"),
    ],
    ordered: false,
  },
  {
    name: "new task, tab hidden, permission default and no gesture",
    row: "F-04",
    world: { permission: "default", answer: "granted", hidden: true },
    steps: [...SETTLE, { do: "dispatch", count: 2, ids: ["a", "b"], summary: "" }, wait(1500), snap("after")],
    ordered: false,
  },
  {
    name: "new task, tab hidden, permission default after a click",
    row: "F-04",
    world: { permission: "default", answer: "denied", hidden: true },
    steps: [...SETTLE, click, wait(200), { do: "dispatch", count: 1, ids: ["t1"], summary: "Hello" }, wait(1500), snap("after")],
    ordered: false,
  },
  {
    name: "new task, tab visible",
    row: "F-05",
    world: { permission: "granted", hidden: false },
    prepare: true,
    steps: [
      ...SETTLE,
      { do: "dispatch", count: 2, ids: ["a", "b"], summary: "" },
      wait(500),
      snap("card"),
      wait(3600),
      snap("card gone"),
      { do: "dispatch", count: 1, ids: ["t9"], summary: "Please review the plan" },
      wait(500),
      snap("card, one task"),
    ],
    ordered: false,
  },
  {
    name: "a tab without focus counts as away",
    row: "F-03",
    world: { permission: "granted", hidden: false, focus: false },
    prepare: true,
    steps: [...SETTLE, { do: "dispatch", count: 1, ids: ["t1"], summary: "Hello" }, wait(1200), snap("after")],
    ordered: false,
  },
  {
    name: "the sound waits for the first click",
    row: "F-06",
    world: { permission: "granted", audioLocked: true },
    steps: [...SETTLE, { do: "status" }, { do: "play", background: true }, wait(150), click, wait(1500), { do: "status" }],
    ordered: false,
    expect: (rust) => {
      const states = rust.results.filter((entry) => entry.status).map((entry) => entry.status.audioContext);
      const plays = rust.results.filter((entry) => "play" in entry).map((entry) => entry.play);
      const resumes = rust.log.filter((entry) => entry.kind === "resume").map((entry) => entry.event);
      const started = rust.log.filter((entry) => entry.kind === "source-start").length;
      return [
        ["the context is suspended before the click and runs after it", same(states, ["suspended", "running"]), JSON.stringify(states)],
        ["the sound that waited plays once, after the click", same(plays, [true]) && started === 1, JSON.stringify({ plays, started })],
        ["the sound asks for a resume outside a gesture, and the click answers it", same(resumes, [null, "click"]), JSON.stringify(resumes)],
      ];
    },
  },
  {
    name: "the sound after a click plays at once",
    row: "F-06",
    world: { permission: "granted", audioLocked: true },
    steps: [...SETTLE, click, wait(300), { do: "play" }, wait(300), { do: "status" }],
    ordered: false,
    expect: (rust) => {
      const states = rust.results.filter((entry) => entry.status).map((entry) => entry.status.audioContext);
      const plays = rust.results.filter((entry) => "play" in entry).map((entry) => entry.play);
      const resumes = rust.log.filter((entry) => entry.kind === "resume").map((entry) => entry.event);
      return [
        ["the click unlocks the context with one resume", same(resumes, ["click"]) && same(states, ["running"]), JSON.stringify({ resumes, states })],
        ["the sound plays at once, through the context", same(plays, [true]) && rust.log.filter((entry) => entry.kind === "source-start").length === 1, JSON.stringify(plays)],
      ];
    },
  },
  {
    name: "a running context plays a sound with no click at all",
    row: "F-06",
    world: {},
    steps: [...SETTLE, { do: "play" }, wait(300)],
    ordered: false,
  },
  {
    name: "a failed sound is retried twice, then the audio element plays",
    row: "F-08",
    errors: "same",
    world: { failSource: true },
    steps: [...SETTLE, click, wait(200), { do: "play" }, wait(300), snap("after")],
  },
  {
    name: "a failed sound and a blocked audio element vibrate",
    row: "F-08",
    errors: "same",
    world: { failSource: true, failAudio: true },
    steps: [...SETTLE, click, wait(200), { do: "play" }, wait(300), snap("after")],
  },
  {
    name: "send, permission granted",
    row: "F-03",
    world: { permission: "granted" },
    steps: [...SETTLE, click, wait(200), { do: "send", title: "Title", message: "Body", options: { tag: "test-notification", requireInteraction: false } }, wait(300)],
    ordered: false,
  },
  {
    name: "send, permission denied",
    row: "F-04",
    world: { permission: "denied" },
    steps: [...SETTLE, click, wait(200), { do: "send", title: "Title", message: "Body", options: { tag: "settings-test", requireInteraction: false } }, wait(500), snap("after")],
    ordered: false,
  },
  {
    name: "configuration: notifications off",
    row: "F-03",
    world: { permission: "granted", hidden: true },
    steps: [
      ...SETTLE,
      click,
      wait(200),
      { do: "config", update: { enabled: false } },
      { do: "dispatch", count: 1, ids: ["t1"], summary: "Hello" },
      { do: "send", title: "T", message: "M" },
      wait(800),
    ],
    ordered: false,
  },
  {
    name: "configuration: web off, sound muted, then sound on",
    row: "F-03",
    world: { permission: "granted", hidden: true },
    steps: [
      ...SETTLE,
      click,
      wait(200),
      { do: "config", update: { webEnabled: false } },
      { do: "send", title: "T", message: "M" },
      { do: "config", update: { soundMute: true } },
      { do: "send", title: "T", message: "M" },
      { do: "config", update: { soundMute: false, soundVolume: 0.3, timeout: 800 } },
      { do: "send", title: "T", message: "M" },
      wait(800),
    ],
    ordered: false,
  },
  {
    name: "the test button, permission granted",
    row: "F-03",
    world: { permission: "granted", hidden: false },
    steps: [...SETTLE, { do: "display", argv: ["none"] }, click, wait(200), { do: "test" }, wait(900), snap("status")],
    ordered: false,
  },
  {
    name: "the test button, permission denied",
    row: "F-04",
    world: { permission: "denied", hidden: false },
    steps: [...SETTLE, { do: "display", argv: ["none"] }, click, wait(200), { do: "test" }, wait(1500), snap("status")],
    ordered: false,
  },
  {
    name: "the test button on the waiting page",
    row: "F-04",
    world: { permission: "denied", hidden: false },
    steps: [...SETTLE, { do: "display", argv: ["block"] }, click, wait(200), { do: "test" }, wait(1500), snap("status")],
    ordered: false,
  },
  {
    name: "a custom sound under the limits is stored, and one over is refused",
    row: "F-07",
    world: {},
    // Decoding a file takes as long as the engine wants, once per file and page.
    tolerance: 800,
    steps: [
      ...SETTLE,
      click,
      wait(200),
      { do: "save", name: "ding.wav", type: "audio/wav", data: WAV_SMALL },
      { do: "meta" },
      snap("stored"),
      { do: "play" },
      wait(500),
      { do: "save", name: "big.wav", type: "audio/wav", data: WAV_OVER_LIMIT },
      { do: "meta" },
      snap("after the refusal"),
      { do: "clear" },
      { do: "meta" },
      snap("cleared"),
    ],
    ordered: false,
  },
  {
    name: "a custom sound, every refusal and the limit",
    row: "F-07",
    world: {},
    // Decoding a file takes as long as the engine wants, once per file and page.
    tolerance: 800,
    steps: [
      ...SETTLE,
      click,
      wait(200),
      { do: "save", name: "long.wav", type: "audio/wav", data: WAV_LONG },
      { do: "save", name: "limit.wav", type: "audio/wav", data: WAV_AT_LIMIT },
      { do: "save", name: "notes.txt", type: "text/plain", data: WAV_SMALL },
      { do: "save", name: "tone.mp3", type: "", data: WAV_SMALL },
      { do: "meta" },
      snap("stored"),
      { do: "save", name: "broken.wav", type: "audio/wav", data: Buffer.from("not audio at all").toString("base64") },
      { do: "meta" },
      snap("after the broken file"),
    ],
    ordered: false,
  },
  {
    name: "a page notification: a click focuses the window and closes it, and the timeout closes it",
    row: "F-03",
    world: { permission: "granted", hidden: true, swFails: true },
    steps: [
      ...SETTLE,
      click,
      wait(200),
      { do: "config", update: { timeout: 600, soundEnabled: false } },
      { do: "send", title: "First", message: "Closed by the timeout" },
      wait(900),
      { do: "send", title: "Second", message: "Closed by a click" },
      { do: "notification-click" },
      wait(900),
    ],
    ordered: false,
    expect: (rust) => {
      const kinds = rust.log.map((entry) => entry.kind);
      const closes = rust.log.filter((entry) => entry.kind === "page-notification-close").map((entry) => entry.title);
      const focusAt = kinds.indexOf("window-focus");
      return [
        ["the page asks for no more than two notifications and vibrates for each", kinds.filter((kind) => kind === "page-notification").length === 2 && kinds.filter((kind) => kind === "vibrate").length === 2, JSON.stringify(kinds)],
        ["the timeout closes the first one, and the second one is closed by the click and again by its timer", same(closes, ["First", "Second", "Second"]), JSON.stringify(closes)],
        ["the click focuses the window and then closes the notification", focusAt >= 0 && kinds[focusAt + 1] === "page-notification-close", JSON.stringify(kinds)],
      ];
    },
  },
  {
    name: "a new task before any gesture: the request for permission waits for the first one",
    row: "F-02",
    // The last snapshot is 2.1 s after the first task plus the time of the click and the dispatch,
    // which puts it near the tick of the flash at 2 s or at 3 s when an engine is slow.
    titleFree: true,
    world: { permission: "default", answer: "granted", hidden: true, fresh: true },
    steps: [
      ...SETTLE,
      { do: "dispatch", count: 1, ids: ["t1"], summary: "Hello" },
      wait(800),
      snap("before the gesture"),
      click,
      wait(500),
      snap("after the gesture"),
      { do: "dispatch", count: 1, ids: ["t2"], summary: "Again" },
      wait(800),
      snap("granted"),
    ],
    ordered: false,
    expect: (rust) => {
      const requests = rust.log.filter((entry) => entry.kind === "request-permission");
      const shown = rust.log.filter((entry) => entry.kind === "sw-notify").map((entry) => entry.title);
      return [
        ["one request for permission, made inside the first click", requests.length === 1 && requests[0].event === "click", JSON.stringify(requests)],
        ["the first task fell back, the second one went to the service worker", shown.length === 1 && (rust.snaps["before the gesture"].events || []).length > 0, JSON.stringify({ shown, events: rust.snaps["before the gesture"].events })],
      ];
    },
  },
  {
    name: "a locked audio context: a sound is given up, gestures that do not count change nothing, a click unlocks",
    row: "F-06",
    world: { permission: "granted", audioLocked: true, fresh: true },
    steps: [
      ...SETTLE,
      { do: "status" },
      { do: "play" },
      wait(500),
      snap("sound given up"),
      { do: "escape" },
      { do: "touchend" },
      wait(200),
      { do: "status" },
      { do: "play" },
      wait(500),
      click,
      wait(300),
      { do: "status" },
      click,
      { do: "key" },
      wait(200),
      { do: "play" },
      wait(300),
      { do: "status" },
      snap("after the unlock"),
    ],
    ordered: false,
    expect: (rust) => {
      const states = rust.results.filter((entry) => entry.status).map((entry) => entry.status.audioContext);
      const plays = rust.results.filter((entry) => "play" in entry).map((entry) => entry.play);
      const resumes = rust.log.filter((entry) => entry.kind === "resume").map((entry) => entry.event);
      const started = rust.log.filter((entry) => entry.kind === "source-start").length;
      const events = (rust.snaps["after the unlock"].events || []).map((entry) => entry.data && entry.data.reason);
      return [
        ["the context stays suspended until the click, then runs", same(states, ["suspended", "suspended", "running", "running"]), JSON.stringify(states)],
        ["the two sounds before the click are given up and the one after it plays", same(plays, [false, false, true]) && started === 1, JSON.stringify({ plays, started })],
        ["the unlock tries a resume on Escape, on an untrusted touchend and on the click, and never after it", same(resumes, ["keydown", "touchend", "click"]), JSON.stringify(resumes)],
        ["each sound that was given up is recorded as audio_locked", same(events, ["audio_locked", "audio_locked"]), JSON.stringify(events)],
      ];
    },
  },
  {
    name: "Safari interrupts a running context: the unlock listeners come back and the next click unlocks it",
    row: "F-06",
    world: { permission: "granted", fresh: true },
    steps: [
      ...SETTLE,
      click,
      wait(200),
      { do: "play" },
      wait(200),
      { do: "hold", state: "interrupted" },
      { do: "status" },
      { do: "play" },
      wait(500),
      click,
      wait(300),
      { do: "status" },
      { do: "play" },
      wait(300),
    ],
    ordered: false,
    expect: (rust) => {
      const states = rust.results.filter((entry) => entry.status).map((entry) => entry.status.audioContext);
      const plays = rust.results.filter((entry) => "play" in entry).map((entry) => entry.play);
      const resumes = rust.log.filter((entry) => entry.kind === "resume").map((entry) => `${entry.before} in ${entry.event}`);
      return [
        ["the state goes interrupted and comes back to running", same(states, ["interrupted", "running"]), JSON.stringify(states)],
        ["the sound plays, is given up while interrupted, and plays after the click", same(plays, [true, false, true]), JSON.stringify(plays)],
        ["the sound tries one resume outside a gesture, and the click tries the one that unlocks", same(resumes, ["interrupted in null", "interrupted in click"]), JSON.stringify(resumes)],
      ];
    },
  },
];

async function openRust(context, running) {
  const opened = await openPage(context, `${running.site.base}/`);
  opened.logs.page = opened.page;
  await sleep(300);
  return opened;
}

async function runScenario(engine, browser, running, scenario) {
  const context = await newContext(browser, { viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript({ content: worldScript(scenario.world) });
  const row = scenario.row;
  const origins = { old: running.oracle.base, rust: running.site.base };
  try {
    const old = await openOld(context, running, { serverConfig: scenario.server });
    const rust = await openRust(context, running);
    // What S9 does for the Rust page: apply the stored settings, then start the manager. The
    // settings are the ones that the old page ended up with.
    const config = await old.page.evaluate(() => ({ ...notificationManager.config }));
    // Each page starts its manager in front. WebKit starts the audio of a page in the background
    // later than the audio of one in front, and that would make the two pages differ.
    await old.page.bringToFront();
    const initial = { old: await call(old.page, "old", "init") };
    await rust.page.bringToFront();
    await call(rust.page, "rust", "config", [config]);
    initial.rust = await call(rust.page, "rust", "init");
    await sleep(300);
    check(engine, "S8-init", `${scenario.name}: init finishes in both pages`, initial.old === "done" && initial.rust === "done", JSON.stringify(initial));
    if (scenario.prepare) {
      await call(old.page, "old", "prepare");
    }

    const records = {};
    for (const [side, opened] of [
      ["old", old],
      ["rust", rust],
    ]) {
      const page = opened.page;
      await page.bringToFront();
      const record = { snaps: {}, results: [] };
      const pending = [];
      for (const spec of scenario.steps) await runStep(side, page, spec, record, pending);
      await Promise.all(pending);
      await sleep(150);
      Object.assign(record, await page.evaluate(() => window.__take()));
      record.errors = opened.logs.console.filter((entry) => entry.type === "error").map((entry) => entry.text);
      records[side] = record;
    }
    compareRecords(engine, row, scenario, records.old, records.rust, origins);
    if (scenario.expect) {
      for (const [claim, pass, detail] of scenario.expect(records.rust)) check(engine, row, `${scenario.name}: ${claim}`, pass, detail);
    }
    if (scenario.errors === "same") {
      // The old code logs the Error object, so its text starts with "Error: " and holds a stack.
      // The Rust code logs the message. The first line without that prefix is what both share.
      const firstLine = (text) => text.split("\n")[0].replace(": Error: ", ": ");
      // Firefox words an Error argument as its class name (`Play sound failed: Error`), and the
      // message is not in the text. In Firefox the old line is compared up to its first ": ", and
      // the lines of the Rust page, which are plain texts, must hold the message that the test makes.
      const upToColon = (text) => (engine === "firefox" ? text.replace(/(?<=: ).*$/, "") : text);
      const oldErrors = records.old.errors.map(firstLine);
      const rustErrors = records.rust.errors.map(firstLine);
      const messageThere = engine !== "firefox" || rustErrors.every((text) => text.endsWith("createBufferSource refused by the test"));
      check(engine, row, `${scenario.name}: both pages log the same console errors, first line`, same(oldErrors.map(upToColon), rustErrors.map(upToColon)) && messageThere && rust.logs.errors.length === 0, JSON.stringify({ old: oldErrors, rust: rustErrors, pageErrors: rust.logs.errors }));
    } else {
      const explained = explainedOracleLimit(rust.logs);
      const consoleErrors = rust.logs.console
        .filter((entry) => entry.type === "error" && !explained.has(entry))
        .map((entry) => entry.text);
      const noise = rust.logs.errors.length + consoleErrors.length;
      check(engine, row, `${scenario.name}: no console error or page error in the Rust page`, noise === 0, JSON.stringify({ errors: rust.logs.errors, console: consoleErrors }));
    }
  } finally {
    await context.close();
  }
}

const IPHONE_UA =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1";
const IOS_KEY = "aiia.iosA2hsDismissed.v1";

const IOS_VARIANTS = [
  { name: "iPhone, nothing stored", ua: IPHONE_UA, dismiss: true },
  { name: "iPhone, the template says dismissed", ua: IPHONE_UA, flag: true },
  { name: "iPhone, a dismissal is stored", ua: IPHONE_UA, stored: JSON.stringify({ dismissed: true, dismissed_at: 1700000000000, schema_version: 1 }) },
  { name: "iPhone, the stored entry says not dismissed", ua: IPHONE_UA, stored: JSON.stringify({ dismissed: false }), dismiss: true },
  { name: "iPhone, the stored text is not JSON", ua: IPHONE_UA, stored: "oops", dismiss: true },
  { name: "iPhone, already on the home screen", ua: IPHONE_UA, standalone: true },
  { name: "a desktop browser" },
];

const FLAG_LINE = /window\.AIIA_IOS_A2HS_DISMISSED = (true|false);/;

// One side of one variant, in a context of its own so that the storage starts empty.
async function iosSide(engine, browser, running, side, variant) {
  // Playwright does not route a request that a worker has seen, and WebKit sends the POST of the
  // old page around the route when the worker controls the page. The hint needs no worker.
  const context = await browser.newContext({
    viewport: { width: 390, height: 844 },
    locale: "en-US",
    serviceWorkers: "block",
    ...(variant.ua ? { userAgent: variant.ua } : {}),
  });
  await context.addInitScript({ content: worldScript({}) });
  if (variant.stored !== undefined) {
    await context.addInitScript({ content: `try { if (!sessionStorage.getItem("seeded")) { localStorage.setItem(${JSON.stringify(IOS_KEY)}, ${JSON.stringify(variant.stored)}); sessionStorage.setItem("seeded", "1"); } } catch (e) {}` });
  }
  if (variant.standalone) {
    await context.addInitScript({ content: 'Object.defineProperty(navigator, "standalone", { value: true, configurable: true });' });
  }
  const posts = [];
  await context.route("**/api/system/ios-a2hs-dismiss", (route) => {
    const request = route.request();
    posts.push({ method: request.method(), path: new URL(request.url()).pathname, contentType: request.headers()["content-type"] ?? null, body: request.postData() });
    return route.fulfill({ status: 200, contentType: "application/json", body: '{"status":"success"}' });
  });
  const flagged = (text) => text.replace(FLAG_LINE, `window.AIIA_IOS_A2HS_DISMISSED = ${variant.flag ? "true" : "false"};`);
  try {
    let opened;
    if (side === "old") {
      // The server keeps a dismissal in its config, so the flag of the template is set by the
      // test in every variant. A page that an earlier run dismissed shows the hint like a new one.
      await context.route(`${running.oracle.base}/`, async (route) => {
        const response = await fetchReadable(route);
        await route.fulfill({ response, body: flagged(await response.text()) });
      });
      opened = await openOld(context, running);
      await sleep(0);
    } else {
      const shell = running.site.state.shells.get("auto");
      running.site.state.shells.set("ios", { html: flagged(shell.html), csp: shell.csp });
      running.site.state.variant = "ios";
      try {
        opened = await openPage(context, `${running.site.base}/`);
      } finally {
        running.site.state.variant = "auto";
      }
    }
    const page = opened.page;
    const observe = async (waitMs) => {
      const end = Date.now() + waitMs;
      while (Date.now() < end) {
        if (await page.evaluate(() => window.__world.log.some((entry) => entry.kind === "banner-added"))) break;
        await sleep(40);
      }
      await sleep(250);
      return page.evaluate(() => {
        const nav = performance.getEntriesByType("navigation")[0];
        const log = window.__world.log;
        const at = (kind) => {
          const entry = log.find((item) => item.kind === kind);
          return entry ? window.__world.t0 + entry.at : null;
        };
        const added = log.find((item) => item.kind === "banner-added");
        return {
          shown: Boolean(added),
          inDom: Boolean(document.getElementById("ios-a2hs-hint-banner")),
          kinds: log.map((item) => item.kind).filter((kind) => kind !== "title"),
          html: added ? added.html : null,
          classes: log.filter((item) => item.kind === "banner-class").map((item) => item.className),
          addedAt: at("banner-added"),
          visibleAt: at("banner-class"),
          startedAt: at("aiia-started"),
          dcl: nav.domContentLoadedEventStart,
          removed: log.some((item) => item.kind === "banner-removed"),
          dismissFetch: log.filter((item) => item.kind === "fetch").map(({ at: _at, ...rest }) => rest),
        };
      });
    };
    const record = { first: await observe(3200), posts };
    if (record.first.shown && variant.dismiss) {
      const clickedAt = Date.now();
      await page.click("#ios-a2hs-dismiss, #ios-a2hs-hint-dismiss");
      await sleep(700);
      record.after = await page.evaluate((key) => ({
        stored: localStorage.getItem(key),
        probe: localStorage.getItem("__aiia_ios_a2hs_probe__"),
        flag: window.AIIA_IOS_A2HS_DISMISSED,
        present: Boolean(document.getElementById("ios-a2hs-hint-banner")),
        removed: window.__world.log.some((entry) => entry.kind === "banner-removed"),
        fetches: window.__world.log.filter((entry) => entry.kind === "fetch" && entry.url.startsWith("/api/system/ios-a2hs-dismiss")).map(({ at: _at, ...rest }) => rest),
      }), IOS_KEY);
      record.clickedAt = clickedAt;
      await page.reload({ waitUntil: "load" });
      record.reload = await observe(2800);
    }
    record.logs = opened.logs;
    return record;
  } finally {
    await context.close();
  }
}

async function checkIos(engine, browser, running) {
  for (const variant of IOS_VARIANTS) {
    const old = await iosSide(engine, browser, running, "old", variant);
    const rust = await iosSide(engine, browser, running, "rust", variant);
    const row = "H-05";
    const name = variant.name;
    const wantShown = Boolean(variant.ua) && !variant.flag && !variant.standalone && (variant.stored === undefined || variant.stored === JSON.stringify({ dismissed: false }) || variant.stored === "oops");
    check(engine, row, `${name}: the hint ${wantShown ? "shows" : "stays away"} in both pages`, old.first.shown === wantShown && rust.first.shown === wantShown, `old ${old.first.shown}, Rust ${rust.first.shown}${old.first.shown === wantShown ? "" : `; old page: in the DOM ${old.first.inDom}, log ${JSON.stringify(old.first.kinds)}`}`);
    if (!old.first.shown || !rust.first.shown) continue;
    check(engine, row, `${name}: the banner markup is equal`, old.first.html === rust.first.html, firstDiff(old.first.html, rust.first.html));
    check(engine, row, `${name}: the banner has role="dialog" and the dismiss button`, /role="dialog"/.test(rust.first.html) && /id="ios-a2hs-hint-dismiss"/.test(rust.first.html));
    check(engine, row, `${name}: the fade-in class comes one frame later in both`, same(old.first.classes, rust.first.classes) && old.first.classes.length === 1 && old.first.classes[0].includes("ios-a2hs-banner--visible"), JSON.stringify({ old: old.first.classes, rust: rust.first.classes }));
    const oldDelay = old.first.addedAt - old.first.dcl;
    const rustFromInit = rust.first.addedAt - rust.first.startedAt;
    const rustFromDcl = rust.first.addedAt - rust.first.dcl;
    // Both pages wait 1500 ms with a timer, and a timer is late on a busy machine: a run at a load average of 10 saw
    // 2057 ms on the Rust page, and the runs of a calm machine saw 1547 to 1669 ms. A timer does not fire early, so the
    // lower bound stays, and the upper bound is 2500 ms: a wrong constant (3 s) fails, a busy machine does not.
    check(engine, row, `${name}: the old page shows the hint about 1.5 s after DOMContentLoaded and the Rust page about 1.5 s after it starts`, oldDelay >= 1400 && oldDelay <= 2500 && rustFromInit >= 1400 && rustFromInit <= 2500, `old ${Math.round(oldDelay)} ms after DCL, Rust ${Math.round(rustFromInit)} ms after the start and ${Math.round(rustFromDcl)} ms after DCL`);
    let frameOld = old.first.visibleAt - old.first.addedAt;
    let frameRust = rust.first.visibleAt - rust.first.addedAt;
    // Two frames are 33 ms. A busy machine stretches a frame, and it stretches the frames of the old
    // page as much (the baseline run saw 123 ms on the old page and 121 ms on the Rust page). So the
    // bound is 120 ms, or the delay of the old page plus 50 ms, and neither may pass 400 ms.
    const followed = (delay, other) => delay >= 0 && delay < 400 && (delay < 120 || delay <= other + 50);
    let fadeOk = followed(frameOld, frameRust) && followed(frameRust, frameOld);
    // One independent re-sample under the same constants when Chromium stretches a single rAF.
    if (!fadeOk) {
      const againOld = await iosSide(engine, browser, running, "old", variant);
      const againRust = await iosSide(engine, browser, running, "rust", variant);
      if (againOld.first.shown && againRust.first.shown) {
        frameOld = againOld.first.visibleAt - againOld.first.addedAt;
        frameRust = againRust.first.visibleAt - againRust.first.addedAt;
        fadeOk = followed(frameOld, frameRust) && followed(frameRust, frameOld);
      }
    }
    check(engine, row, `${name}: the fade-in class follows within a frame or two`, fadeOk, `old ${Math.round(frameOld)} ms, Rust ${Math.round(frameRust)} ms`);
    if (!variant.dismiss) continue;
    const parse = (record) => {
      try {
        return JSON.parse(record.after.stored);
      } catch {
        return null;
      }
    };
    const a = parse(old);
    const b = parse(rust);
    const shape = (entry, record) => (entry ? { keys: Object.keys(entry), dismissed: entry.dismissed, schema_version: entry.schema_version, number: typeof entry.dismissed_at, near: Math.abs(entry.dismissed_at - record.clickedAt) < 3000 } : null);
    check(engine, row, `${name}: the dismissal is stored as {"dismissed":true,"dismissed_at":N,"schema_version":1}`, same(shape(a, old), shape(b, rust)) && b && b.dismissed === true && b.schema_version === 1 && shape(b, rust).near && same(Object.keys(b), ["dismissed", "dismissed_at", "schema_version"]), JSON.stringify({ old: old.after.stored, rust: rust.after.stored }));
    check(engine, row, `${name}: the window flag is set, the probe key is gone and the banner is removed`, same({ ...old.after, stored: null, fetches: null }, { ...rust.after, stored: null, fetches: null }) && rust.after.flag === true && rust.after.probe === null && rust.after.present === false && rust.after.removed, JSON.stringify({ old: { ...old.after, stored: null }, rust: { ...rust.after, stored: null } }));
    check(engine, row, `${name}: one POST to /api/system/ios-a2hs-dismiss, the same in both pages, with keepalive`, old.posts.length === 1 && same(old.posts, rust.posts) && old.after.fetches.length === 1 && same(old.after.fetches, rust.after.fetches) && rust.after.fetches[0].keepalive === true, JSON.stringify({ old: old.posts, rust: rust.posts, oldFetch: old.after.fetches, rustFetch: rust.after.fetches }));
    check(engine, row, `${name}: after a reload the hint stays away in both pages`, !old.reload.shown && !rust.reload.shown, `old ${old.reload.shown}, Rust ${rust.reload.shown}`);
    const noise = rust.logs.errors.length + rust.logs.console.filter((entry) => entry.type === "error").length;
    check(engine, row, `${name}: no console error or page error in the Rust page`, noise === 0, JSON.stringify(rust.logs));
  }
}

// What a page of one origin sees of the files that the manager and the install need.
const readInstall = (page) =>
  page.evaluate(async () => {
    const pick = (headers, names) => Object.fromEntries(names.map((name) => [name, headers.get(name)]));
    const hash = async (buffer) => {
      const digest = await crypto.subtle.digest("SHA-256", buffer);
      return [...new Uint8Array(digest)].slice(0, 6).map((b) => b.toString(16).padStart(2, "0")).join("");
    };
    const files = {};
    const fetchFile = async (url, headerNames) => {
      const response = await fetch(url, { cache: "no-store" });
      const buffer = await response.arrayBuffer();
      files[url] = { status: response.status, headers: pick(response.headers, headerNames), bytes: buffer.byteLength, hash: await hash(buffer) };
      return { response, buffer };
    };
    const common = ["content-type", "cache-control", "x-content-type-options"];
    const manifest = await fetchFile("/manifest.webmanifest", common);
    const json = JSON.parse(new TextDecoder().decode(manifest.buffer));
    for (const icon of json.icons || []) await fetchFile(icon.src, common);
    await fetchFile("/icons/manifest.webmanifest", common);
    await fetchFile("/icons/icon-192.png", common);
    await fetchFile("/sounds/deng.wav", common);
    await fetchFile("/sounds/deng%5B%E5%99%94%5D.mp3", common);
    const worker = await fetchFile("/notification-service-worker.js", [...common, "service-worker-allowed"]);
    // Since 2.0.1 the worker script is a new text: the offline page has a new look and an animation
    // that the worker keeps next to it (OFFLINE_ASSET_URLS) under a new cache name. The script is
    // compared with the old one by its status and headers; what it names is read here.
    const workerText = new TextDecoder().decode(worker.buffer);
    const offlineCache = (/OFFLINE_CACHE_NAME\s*=\s*'([^']+)'/.exec(workerText) || [])[1] || null;
    const assetList = (/OFFLINE_ASSET_URLS\s*=\s*\[([^\]]*)\]/.exec(workerText) || [])[1] || "";
    const offlineAssets = [...assetList.matchAll(/'([^']+)'/g)].map((match) => match[1]);
    let registration = null;
    for (let attempt = 0; attempt < 40 && navigator.serviceWorker; attempt += 1) {
      registration = await navigator.serviceWorker.getRegistration("/");
      if (registration && registration.active) break;
      await new Promise((resolve) => setTimeout(resolve, 150));
    }
    let names = [];
    for (let attempt = 0; attempt < 40 && window.caches; attempt += 1) {
      names = (await caches.keys()).sort();
      if (names.includes("aiia-static-v2") && names.some((name) => /^aiia-offline-v\d+$/.test(name))) break;
      await new Promise((resolve) => setTimeout(resolve, 150));
    }
    // What the worker kept for the offline page, once the install has stored all of it.
    const kept = {};
    if (offlineCache && window.caches) {
      const cache = await caches.open(offlineCache);
      for (let attempt = 0; attempt < 40; attempt += 1) {
        if ((await cache.keys()).length >= 1 + offlineAssets.length) break;
        await new Promise((resolve) => setTimeout(resolve, 150));
      }
      for (const request of await cache.keys()) {
        const response = await cache.match(request);
        const buffer = await response.arrayBuffer();
        kept[new URL(request.url).pathname] = { status: response.status, bytes: buffer.byteLength, hash: await hash(buffer) };
      }
    }
    return {
      manifest: json,
      files,
      registration: registration
        ? { scope: new URL(registration.scope).pathname, active: registration.active ? new URL(registration.active.scriptURL).pathname : null, state: registration.active ? registration.active.state : null }
        : null,
      caches: names,
      offlineCache,
      offlineAssets,
      kept,
      log: window.__world.log.filter((entry) => entry.kind.startsWith("sw-")).map(({ at, ...rest }) => rest),
    };
  });

async function installSide(engine, browser, running, label, base, rustPage) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript({ content: worldScript({ permission: "granted" }) });
  try {
    let opened;
    if (!rustPage) {
      opened = await openOld(context, running);
    } else {
      opened = await openPage(context, `${base}/`);
      await call(opened.page, "rust", "init");
    }
    const state = await readInstall(opened.page);
    // The files of the offline page as the server sends them. They are read here, outside the page:
    // a page that the worker controls gets the copy that the worker kept, not the file.
    state.network = {};
    for (const url of state.offlineAssets) {
      const response = await fetch(`${base}${url}`);
      const bytes = Buffer.from(await response.arrayBuffer());
      state.network[url] = { status: response.status, bytes: bytes.length, hash: createHash("sha256").update(bytes).digest("hex").slice(0, 12) };
    }
    state.noise = opened.logs.errors.length + opened.logs.console.filter((entry) => entry.type === "error").length;
    return state;
  } finally {
    await context.close();
  }
}

async function checkInstall(engine, browser, running, rustServer) {
  const states = {
    old: await installSide(engine, browser, running, "old page", running.oracle.base, false),
    proxy: await installSide(engine, browser, running, "Rust page behind the proxy", running.site.base, true),
  };
  if (rustServer) states.server = await installSide(engine, browser, running, "Rust page from the Rust server", rustServer.base, true);
  const names = Object.keys(states);
  // The worker script is a new text since 2.0.1 (see readInstall): only its status and headers are
  // compared with the old script. The row "the worker keeps the animation" looks at what it holds.
  const filesOf = (state) => Object.fromEntries(Object.entries(state.files).map(([url, file]) => [url, url === "/notification-service-worker.js" ? { status: file.status, headers: file.headers } : file]));
  for (const name of names) {
    const state = states[name];
    const manifest = state.files["/manifest.webmanifest"];
    check(engine, "H-01", `${name}: the manifest and every icon in it answer 200`, manifest.status === 200 && Object.values(state.files).every((file) => file.status === 200), JSON.stringify(Object.entries(state.files).filter(([, file]) => file.status !== 200)));
  }
  for (const name of names.filter((item) => item !== "old")) {
    const a = filesOf(states.old);
    const b = filesOf(states[name]);
    const differences = Object.keys(a).filter((url) => !same(a[url], b[url])).map((url) => `${url}: old ${JSON.stringify(a[url])} against ${JSON.stringify(b[url])}`);
    check(engine, "H-01", `${name}: the same manifest, icons and sounds as the old page, and a worker script with the same status and headers (${Object.keys(a).length} files: status, headers, size and hash, except the text of the worker)`, differences.length === 0, differences.join(" | "));
    check(engine, "H-01", `${name}: the manifest JSON is equal`, same(states.old.manifest, states[name].manifest), firstDiff(states.old.manifest, states[name].manifest));
  }
  for (const name of names) {
    const state = states[name];
    const worker = state.files["/notification-service-worker.js"];
    check(engine, "H-02", `${name}: the worker script comes with Service-Worker-Allowed: /`, worker.headers["service-worker-allowed"] === "/", JSON.stringify(worker.headers));
    if (state.registration) {
      check(engine, "H-02", `${name}: the worker is registered with scope / and its script is /notification-service-worker.js`, state.registration.scope === "/" && state.registration.active === "/notification-service-worker.js", JSON.stringify(state.registration));
      check(engine, "H-02", `${name}: the caches are aiia-static-v2 and the cache of the offline page that the worker names (${state.offlineCache})`, /^aiia-offline-v\d+$/.test(state.offlineCache || "") && same(state.caches, [state.offlineCache, "aiia-static-v2"].sort()), JSON.stringify(state.caches));
      if (name !== "old") {
        // The offline page draws its animation from a file. The page is opened when the server is
        // down, so the worker keeps the file with the page at install, and the copy is the file.
        const urls = state.offlineAssets;
        check(engine, "H-02", `${name}: the worker keeps the page and the files of OFFLINE_ASSET_URLS (${urls.join(", ")}) in ${state.offlineCache}`, urls.length === 1 && urls[0] === "/static/lottie/overview.json" && same(Object.keys(state.kept).sort(), ["/offline.html", ...urls].sort()), JSON.stringify({ urls, kept: Object.keys(state.kept) }));
        const unequal = urls.filter((url) => !(state.network[url] && state.network[url].status === 200 && state.kept[url] && state.kept[url].status === 200 && same(state.kept[url], state.network[url])));
        check(engine, "H-02", `${name}: each kept copy has the bytes of the file that the server sends`, urls.length > 0 && unequal.length === 0, JSON.stringify({ unequal, network: state.network, kept: state.kept }));
      }
    } else {
      check(engine, "H-02", `${name}: this engine registered no worker, so the state is compared with the old page only`, same(state.registration, states.old.registration), JSON.stringify(state.registration));
    }
    check(engine, "H-02", `${name}: the register call is the one of the old page`, same(state.log, states.old.log), firstDiff(states.old.log, state.log));
    check(engine, "H-02", `${name}: no console error or page error`, state.noise === 0);
  }
}

const OFFLINE_TITLE = "Offline · AI Intervention Agent";
const OFFLINE_FILES = ["/static/css/main.css", "/static/js/code-highlight.js"];

// The offline page sets a mark in the session storage and reloads. The scripts of the app remove
// the mark at once, so the page that follows the recovery keeps a copy for the check.
const RECOVERY_NOTE = `try { const mark = sessionStorage.getItem("aiia:offline-recovered-at"); if (mark) sessionStorage.setItem("test:recovered-mark", mark); } catch (error) {}`;

// In Playwright's Firefox an offline context stops the fetches of a page (NS_ERROR_OFFLINE), but a
// reload gets through: the server still sees the request and the fallback of the service worker never
// runs, so a reload offline never reaches the offline page. In Firefox the page is opened through a
// relay that this function can shut: a closed door refuses a connection, as a server that is down
// does, and the worker falls back to its cache as it does offline.
async function startGate(targetBase) {
  const target = new URL(targetBase);
  const open = new Set();
  const relay = (client) => {
    const upstream = net.connect(Number(target.port), target.hostname);
    open.add(client);
    open.add(upstream);
    const drop = () => {
      client.destroy();
      upstream.destroy();
      open.delete(client);
      open.delete(upstream);
    };
    client.on("error", drop);
    upstream.on("error", drop);
    client.on("close", drop);
    upstream.on("close", drop);
    client.pipe(upstream);
    upstream.pipe(client);
  };
  let server = net.createServer(relay);
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = server.address().port;
  const close = () => {
    const closed = new Promise((resolve) => server.close(resolve));
    for (const socket of open) socket.destroy();
    open.clear();
    return closed;
  };
  return {
    base: `http://127.0.0.1:${port}`,
    cut: close,
    async restore() {
      server = net.createServer(relay);
      await new Promise((resolve, reject) => {
        server.once("error", reject);
        server.listen(port, "127.0.0.1", resolve);
      });
    },
    stop: close,
  };
}

// What the offline page shows of its animation. The first frames of the file are empty, so the
// canvas is looked at again until something is drawn on it.
const readOfflineArt = (page) =>
  page.evaluate(async () => {
    const root = document.getElementById("art");
    const canvas = document.getElementById("art-canvas");
    const fallback = root && root.querySelector(".art-fallback");
    const look = () => ({
      ready: Boolean(root) && root.classList.contains("is-ready"),
      failed: Boolean(root) && root.classList.contains("is-failed"),
      canvasShown: Boolean(canvas) && getComputedStyle(canvas).visibility === "visible",
      fallbackShown: Boolean(fallback) && getComputedStyle(fallback).display !== "none",
      size: canvas ? [canvas.width, canvas.height] : null,
      box: root ? [Math.round(root.getBoundingClientRect().width), Math.round(root.getBoundingClientRect().height)] : null,
    });
    // The page canvas is copied to a canvas of this script before it is read: repeated reads of
    // the page canvas make the browser warn about "willReadFrequently", and the page must not
    // set that flag (it would draw in software).
    const copy = document.createElement("canvas");
    const copyContext = copy.getContext("2d", { willReadFrequently: true });
    const painted = () => {
      copy.width = canvas.width;
      copy.height = canvas.height;
      copyContext.drawImage(canvas, 0, 0);
      const data = copyContext.getImageData(0, 0, copy.width, copy.height).data;
      let count = 0;
      for (let index = 3; index < data.length; index += 16) if (data[index] > 0) count += 1;
      return count;
    };
    let seen = look();
    for (let attempt = 0; attempt < 60; attempt += 1) {
      seen = look();
      if (seen.failed) return { ...seen, painted: 0 };
      if (seen.ready && painted() > 50) return { ...seen, painted: painted() };
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    return { ...seen, painted: seen.ready ? painted() : 0 };
  });

// The same, when the worker has no copy of the animation and the network is gone: the page shows
// the still picture and goes on as before.
async function offlineFallbackSide(engine, browser, running) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript({ content: worldScript({ permission: "granted" }) });
  const gate = engine === "firefox" ? await startGate(running.site.base) : null;
  try {
    const opened = await openPage(context, `${gate ? gate.base : running.site.base}/`);
    const { page } = opened;
    await call(page, "rust", "init");
    const emptied = await page.evaluate(async () => {
      for (let attempt = 0; attempt < 80 && !navigator.serviceWorker.controller; attempt += 1) await new Promise((resolve) => setTimeout(resolve, 100));
      const name = (await caches.keys()).find((item) => /^aiia-offline-v\d+$/.test(item));
      if (!name) return { controlled: Boolean(navigator.serviceWorker.controller), name: null, deleted: false };
      const cache = await caches.open(name);
      for (let attempt = 0; attempt < 50 && !(await cache.match("/static/lottie/overview.json")); attempt += 1) await new Promise((resolve) => setTimeout(resolve, 100));
      return { controlled: Boolean(navigator.serviceWorker.controller), name, deleted: await cache.delete("/static/lottie/overview.json") };
    });
    if (gate) await gate.cut();
    else await context.setOffline(true);
    await page.reload();
    await page.waitForSelector("#retry-btn", { timeout: 8000 });
    const art = await readOfflineArt(page);
    const page_ = await page.evaluate(() => ({ title: document.title, heading: document.getElementById("offline-title").textContent, button: document.getElementById("retry-btn").textContent.trim() }));
    return { emptied, art, page: page_ };
  } finally {
    await context.close();
    if (gate) await gate.stop();
  }
}

async function offlineSide(engine, browser, running, rustPage) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript({ content: worldScript({ permission: "granted" }) });
  await context.addInitScript({ content: RECOVERY_NOTE });
  const gate = engine === "firefox" ? await startGate(rustPage ? running.site.base : running.oracle.base) : null;
  const goOffline = () => (gate ? gate.cut() : context.setOffline(true));
  const goOnline = () => (gate ? gate.restore() : context.setOffline(false));
  try {
    const opened = rustPage ? await openPage(context, `${gate ? gate.base : running.site.base}/`) : await openOld(context, running, gate ? { base: gate.base } : {});
    const { page } = opened;
    if (rustPage) await call(page, "rust", "init");
    const started = () => opened.logs.console.filter((entry) => entry.text.startsWith("[aiia] started")).length;
    const pings = [];
    page.on("requestfailed", (request) => {
      if (request.method() === "HEAD" && request.url().includes("_offline_ping=1")) pings.push(Date.now());
    });

    // The worker only sees a request when it controls the page, so the files are loaded again
    // after it took control. It stores a copy a moment after it answers.
    const warmed = await page.evaluate(async (fixed) => {
      for (let attempt = 0; attempt < 80 && !navigator.serviceWorker.controller; attempt += 1) await new Promise((resolve) => setTimeout(resolve, 100));
      const own = performance
        .getEntriesByType("resource")
        .map((entry) => new URL(entry.name))
        .filter((url) => url.origin === location.origin && url.pathname.startsWith("/static/js/"))
        .map((url) => url.pathname + url.search);
      const urls = [...new Set([...fixed, ...own])].slice(0, 8);
      const sizes = {};
      for (const url of urls) {
        const response = await fetch(url);
        sizes[url] = { status: response.status, length: (await response.arrayBuffer()).byteLength };
      }
      const cache = await caches.open("aiia-static-v2");
      for (let attempt = 0; attempt < 50; attempt += 1) {
        if ((await Promise.all(urls.map((url) => cache.match(url)))).every(Boolean)) break;
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      return { controlled: Boolean(navigator.serviceWorker.controller), urls, sizes };
    }, OFFLINE_FILES);

    await goOffline();
    const offline = await page.evaluate(async (urls) => {
      const answer = async (url, options) => {
        try {
          const response = await fetch(url, options);
          return { status: response.status, mark: response.headers.get("x-aiia-sw-offline"), length: (await response.arrayBuffer()).byteLength };
        } catch (error) {
          return { error: String((error && error.name) || error) };
        }
      };
      const fromCache = {};
      for (const url of urls) fromCache[url] = await answer(url);
      return {
        fromCache,
        missing: await answer("/static/js/never-loaded.js"),
        api: await answer("/api/config"),
        head: await answer("/?_offline_ping=1", { method: "HEAD", cache: "no-store", redirect: "manual" }),
      };
    }, warmed.urls);

    await page.reload();
    await page.waitForSelector("#retry-btn", { timeout: 8000 });
    const loadedAt = Date.now();
    pings.length = 0;
    // The Rust page draws an animation from the copy that the worker kept (the old page has none).
    const art = rustPage ? await readOfflineArt(page) : null;
    // The words of the page, not its line breaks: the old page ends with the name in a paragraph of
    // a card, the new one in a footer (the page has a new look since 2.0.1).
    const offlinePage = await page.evaluate(() => ({ title: document.title, heading: document.getElementById("offline-title").textContent, text: document.body.innerText.replace(/\s+/g, " ").trim() }));
    // The page waits 5 s after a probe has failed, and a failure can take a second on a busy machine.
    await sleep(13000);
    const times = pings.map((at) => at - loadedAt);

    const onlineAt = Date.now();
    await goOnline();
    let backAfter = null;
    while (Date.now() - onlineAt < 12000) {
      await sleep(200);
      const gone = await page.evaluate(() => !document.getElementById("retry-btn")).catch(() => false);
      // The old script declares the manager with `const`, so it is a global name and no property of the window.
      const alive = gone && (rustPage ? started() >= 2 : await page.evaluate(() => typeof notificationManager === "object").catch(() => false));
      if (alive) {
        backAfter = Date.now() - onlineAt;
        break;
      }
    }
    const recovered = await page.evaluate(() => ({ path: location.pathname, title: document.title, mark: sessionStorage.getItem("test:recovered-mark") })).catch(() => null);
    return { warmed, offline, offlinePage, art, times, onlineAt, backAfter, recovered };
  } finally {
    await context.close();
    if (gate) await gate.stop();
  }
}

async function checkOffline(engine, browser, running) {
  const sides = {
    "old page": await offlineSide(engine, browser, running, false),
    "Rust page": await offlineSide(engine, browser, running, true),
  };
  for (const [label, side] of Object.entries(sides)) {
    const files = Object.entries(side.offline.fromCache);
    const wrong = files.filter(([url, got]) => !(got.status === 200 && got.mark === null && side.warmed.sizes[url] && got.length === side.warmed.sizes[url].length));
    check(engine, "H-03", `${label}: ${files.length} static files answer from the cache while offline, with the size they had online`, side.warmed.controlled && files.length >= OFFLINE_FILES.length && wrong.length === 0, JSON.stringify({ controlled: side.warmed.controlled, wrong }));
    const missing = side.offline.missing;
    check(engine, "H-03", `${label}: a static file that was never loaded answers the empty 503 with X-AIIA-SW-Offline: 1`, missing.status === 503 && missing.mark === "1" && missing.length === 0, JSON.stringify(missing));
    check(engine, "H-03", `${label}: an API call and the probe fail while offline`, side.offline.api.error === "TypeError" && side.offline.head.error === "TypeError", JSON.stringify({ api: side.offline.api, head: side.offline.head }));
    check(engine, "H-03", `${label}: a reload offline shows the offline page`, side.offlinePage.title === OFFLINE_TITLE && side.offlinePage.heading.length > 0, JSON.stringify(side.offlinePage.title));
    const gaps = side.times.slice(1).map((at, index) => at - side.times[index]);
    check(engine, "H-03", `${label}: the offline page probes with HEAD /?_offline_ping=1 every 5 s (${side.times.length} probes in 13 s)`, side.times.length === 2 && side.times[0] >= 4000 && side.times[0] <= 7000 && gaps.every((gap) => gap >= 4000 && gap <= 7500), JSON.stringify({ times: side.times, gaps }));
    check(engine, "H-04", `${label}: the page comes back by itself when the network returns (${side.backAfter} ms)`, side.backAfter !== null && side.backAfter <= 8000, JSON.stringify({ backAfter: side.backAfter }));
    const mark = Number(side.recovered && side.recovered.mark);
    check(engine, "H-04", `${label}: the page that comes back is the app, and the offline page left its recovery mark`, Boolean(side.recovered) && side.recovered.path === "/" && side.recovered.title !== OFFLINE_TITLE && mark >= side.onlineAt - 200 && mark <= Date.now(), JSON.stringify(side.recovered));
  }
  const old = sides["old page"];
  const rust = sides["Rust page"];
  const art = rust.art;
  check(engine, "H-03", `Rust page: the offline page draws its animation from the copy that the worker kept (${art.painted} sampled pixels drawn on a ${art.size && art.size.join("x")} canvas)`, art.ready && !art.failed && art.canvasShown && !art.fallbackShown && art.painted > 50 && art.size[0] === art.size[1] && art.size[0] >= art.box[0], JSON.stringify(art));
  const fallback = await offlineFallbackSide(engine, browser, running);
  const still = fallback.art;
  check(engine, "H-03", `Rust page: without a kept copy of the animation and without a network the offline page shows the still picture, and the page itself is the same`, fallback.emptied.controlled && fallback.emptied.deleted && still.failed && !still.ready && still.fallbackShown && !still.canvasShown && fallback.page.title === OFFLINE_TITLE && fallback.page.heading === rust.offlinePage.heading && fallback.page.button.length > 0, JSON.stringify(fallback));
  check(engine, "H-03", "Rust page: the offline page and the empty 503 are the same as in the old page", same(old.offlinePage, rust.offlinePage) && same(old.offline.missing, rust.offline.missing), firstDiff({ page: old.offlinePage, missing: old.offline.missing }, { page: rust.offlinePage, missing: rust.offline.missing }));
}

// Runs before every script of the page. Counts the listeners and the timers that the glue of the
// Rust page adds and does not take away, by the stack of the call.
function installSpy() {
  const fromGlue = () => String(new Error().stack || "").includes("/static/js/wasm/app.js");
  const listeners = new Map();
  const ids = new WeakMap();
  let nextId = 1;
  const idOf = (target) => {
    let id = ids.get(target);
    if (!id) {
      id = nextId;
      nextId += 1;
      ids.set(target, id);
    }
    return id;
  };
  const keyOf = (target, type, options) => `${idOf(target)}|${type}|${typeof options === "boolean" ? options : Boolean(options && options.capture)}`;
  const add = EventTarget.prototype.addEventListener;
  const remove = EventTarget.prototype.removeEventListener;
  EventTarget.prototype.addEventListener = function addEventListener(type, listener, options) {
    if (listener) {
      const key = keyOf(this, type, options);
      if (!listeners.has(key)) listeners.set(key, new Map());
      if (!listeners.get(key).has(listener)) listeners.get(key).set(listener, { glue: fromGlue(), type });
    }
    return add.call(this, type, listener, options);
  };
  EventTarget.prototype.removeEventListener = function removeEventListener(type, listener, options) {
    const set = listeners.get(keyOf(this, type, options));
    if (set) set.delete(listener);
    return remove.call(this, type, listener, options);
  };
  const timers = new Map();
  const wrap = (name, cancelName, once) => {
    const original = window[name];
    const cancel = window[cancelName];
    window[name] = function timer(callback, ...rest) {
      const glue = fromGlue();
      let id = 0;
      const run =
        once && typeof callback === "function"
          ? function onceOnly(...argv) {
              timers.delete(`${name}:${id}`);
              return callback.apply(this, argv);
            }
          : callback;
      id = original.call(window, run, ...rest);
      timers.set(`${name}:${id}`, { glue, name });
      return id;
    };
    window[cancelName] = function cancelTimer(id) {
      timers.delete(`${name}:${id}`);
      return cancel.call(window, id);
    };
  };
  wrap("setTimeout", "clearTimeout", true);
  wrap("setInterval", "clearInterval", false);
  wrap("requestAnimationFrame", "cancelAnimationFrame", true);
  window.__spy = {
    listeners() {
      const byType = {};
      let glue = 0;
      for (const set of listeners.values()) {
        for (const meta of set.values()) {
          if (meta.glue) {
            glue += 1;
            byType[meta.type] = (byType[meta.type] || 0) + 1;
          }
        }
      }
      return { glue, byType };
    },
    timers() {
      const byName = {};
      let glue = 0;
      for (const meta of timers.values()) {
        if (meta.glue) {
          glue += 1;
          byName[meta.name] = (byName[meta.name] || 0) + 1;
        }
      }
      return { glue, byName };
    },
  };
}

async function checkTeardown(engine, browser, running) {
  const row = "S8-teardown";
  // The manager in the middle of a fallback: a card, the title flash and the timers behind them.
  let context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript({ content: worldScript({ permission: "denied", hidden: true }) });
  await context.addInitScript({ content: `(${installSpy.toString()})()` });
  try {
    const { page, logs } = await openRust(context, running);
    await call(page, "rust", "init");
    await call(page, "rust", "dispatch", [1, ["t1"], "Please review the plan"]);
    await sleep(1500);
    const before = await page.evaluate(() => ({
      listeners: window.__spy.listeners(),
      timers: window.__spy.timers(),
      cards: document.querySelectorAll(".in-page-notification").length,
      title: document.title,
    }));
    check(engine, row, "before the teardown the manager holds listeners, timers and a card", before.listeners.glue > 0 && before.timers.glue > 0 && before.cards === 1, JSON.stringify(before));
    await page.evaluate(async () => {
      window.__mark();
      (await window.__glue()).teardown();
    });
    await sleep(400);
    const after = await page.evaluate(() => ({
      listeners: window.__spy.listeners(),
      timers: window.__spy.timers(),
      cards: document.querySelectorAll(".in-page-notification").length,
      title: document.title,
    }));
    check(engine, row, "after the teardown no listener and no timer of the page is left", after.listeners.glue === 0 && after.timers.glue === 0, JSON.stringify(after));
    check(engine, row, "after the teardown the card is gone", after.cards === 0, JSON.stringify(after));
    const answers = await page.evaluate(async () => {
      const glue = await window.__glue();
      return { status: glue.s8_status(), dispatched: glue.s8_dispatch_new_tasks(1, ["t2"], "x"), meta: glue.s8_sound_meta() };
    });
    check(engine, row, "after the teardown the test exports refuse", answers.status === "null" && answers.dispatched === false && answers.meta === "null", JSON.stringify(answers));
    await sleep(7500);
    const later = await page.evaluate(() => ({ take: window.__world.log.slice(window.__world.markIndex), cards: document.querySelectorAll(".in-page-notification").length, title: document.title }));
    check(engine, row, "nothing happens in the page for 7.5 s after the teardown: no title write, no card, no sound", later.take.filter((entry) => entry.kind !== "title" || entry.at > 0).length === later.take.length && later.take.every((entry) => !["source-start", "audio-play", "sw-notify", "page-notification"].includes(entry.kind)) && later.cards === 0, JSON.stringify(later));
    const noise = logs.errors.length + logs.console.filter((entry) => entry.type === "error").length;
    check(engine, row, "no console error or page error", noise === 0, JSON.stringify(logs));
  } finally {
    await context.close();
  }

  // The iOS hint: torn down before it shows, and torn down while it shows.
  for (const when of ["before the hint shows", "while the hint shows"]) {
    context = await browser.newContext({ viewport: { width: 390, height: 844 }, locale: "en-US", userAgent: IPHONE_UA });
    await context.addInitScript({ content: worldScript({}) });
    await context.addInitScript({ content: `(${installSpy.toString()})()` });
    try {
      const { page } = await openRust(context, running);
      const early = when === "before the hint shows";
      const bannerShown = () => page.evaluate(() => Boolean(document.getElementById("ios-a2hs-hint-banner")));
      let present = false;
      if (early) {
        await sleep(400);
        present = await bannerShown();
      } else {
        // The hint comes 1.5 s after the start of the page, and a loaded machine starts it late.
        for (let waited = 0; waited < 8000 && !present; waited += 100) {
          await sleep(100);
          present = await bannerShown();
        }
      }
      await page.evaluate(async () => (await window.__glue()).teardown());
      await sleep(3000);
      const state = await page.evaluate(() => ({ banner: Boolean(document.getElementById("ios-a2hs-hint-banner")), listeners: window.__spy.listeners().glue, timers: window.__spy.timers().glue }));
      check(engine, row, `the iOS hint torn down ${when}: no banner and nothing left`, present === !early && state.banner === false && state.listeners === 0 && state.timers === 0, JSON.stringify({ present, ...state }));
    } finally {
      await context.close();
    }
  }
}

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  // A server keeps a dismissal of the iOS hint in its config and renders every page with the
  // flag. A run that stopped after a dismissal would hide the hint on all pages of the next run.
  for (const state of ["oracle-state", "rust-state"]) {
    const file = path.join(WORK, state, "config.toml");
    if (fs.existsSync(file)) fs.writeFileSync(file, fs.readFileSync(file, "utf8").replace(/^ios_a2hs_hint_dismissed = true$/m, "ios_a2hs_hint_dismissed = false"));
  }
  const running = await startSite({ work: WORK, lang: "en" });
  console.log(`oracle on ${running.oracle.base}, Rust page on ${running.site.base}, wasm version ${running.version}`);
  let rustServer = null;
  try {
    rustServer = await startRust({ work: WORK });
    console.log(`Rust server on ${rustServer.base}`);
  } catch (error) {
    console.log(`no Rust server, the install rows run without it: ${String(error.message).split("\n")[0]}`);
  }
  try {
    for (const engineName of ENGINES) {
      const launchOptions = engineName === "chromium" ? { args: ["--autoplay-policy=user-gesture-required"] } : {};
      const browser = await playwright[engineName].launch(launchOptions);
      try {
        const guarded = async (row, name, work) => {
          try {
            await work();
          } catch (error) {
            const first = String((error && error.stack) || error).split("\n").slice(0, 3).join(" | ");
            check(engineName, row, `${name}: the section ran to its end`, false, first);
          }
        };
        const wanted = (row, name) => !ONLY.length || ONLY.some((word) => name.includes(word) || row === word);
        // Sample H-05 before the heavy F-04 scenario loop so Chromium rAF stretch is less likely.
        if (wanted("H-05", "ios")) await guarded("H-05", "ios", () => checkIos(engineName, browser, running));
        for (const scenario of SCENARIOS) {
          if (wanted(scenario.row, scenario.name)) await guarded(scenario.row, scenario.name, () => runScenario(engineName, browser, running, scenario));
        }
        if (wanted("H-02", "install") || wanted("H-01", "install")) await guarded("H-01", "install", () => checkInstall(engineName, browser, running, rustServer));
        if (wanted("H-03", "offline") || wanted("H-04", "offline")) await guarded("H-03", "offline", () => checkOffline(engineName, browser, running));
        if (wanted("S8-teardown", "teardown")) await guarded("S8-teardown", "teardown", () => checkTeardown(engineName, browser, running));
      } finally {
        await browser.close();
      }
    }
  } finally {
    if (rustServer) rustServer.stop();
    running.stop();
  }
  fs.writeFileSync(OUT, JSON.stringify({ version: VERSION, results }, null, 2));
  const failed = results.filter((item) => !item.pass);
  console.log(`\n${results.length - failed.length} of ${results.length} checks pass. Report: ${OUT}`);
  if (failed.length) {
    for (const item of failed) console.log(`FAIL [${item.engine}] ${item.row} ${item.name}  ${item.detail}`);
    process.exitCode = 1;
  }
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
