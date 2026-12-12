#!/usr/bin/env node
// Browser test of slice S1 (foundation and shell), in Chromium and WebKit.
//
// What it does:
//   1. Starts the Python oracle. The shell of the Rust page is the page the current binary
//      renders, four times: language `auto`, `en`, `zh-CN` and `zh-TW`.
//   2. Makes a static copy of each rendering: the external scripts of the page are gone and
//      `boot.js` of the Rust page stands in their place. The inline scripts stay, because they
//      carry the page globals. The copy is served with the page CSP. The proxy answers the
//      current static files of this checkout, and the API goes through to the oracle.
//   3. Drives the copy in each engine and checks the rows of `parity-checklist.md` that belong to
//      S1: A-02, A-04, A-10, A-11, the language switch, the teardown, and the error screen.
//   4. Loads the old page and compares the translated page with the Rust page, element by element.
//
// The page is the whole page now, so it reads the config and the task list, and live updates
// choose between the task page and the waiting page. The script no longer fakes the choice by
// writing `display` on `#no-content-container`. It starts the oracle with a prompt for the task
// page, and a second one without a prompt for the waiting page.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`). The
//     browsers come from `~/Library/Caches/ms-playwright`.
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   node tools/browser/s1_foundation.mjs [--engine chromium|webkit] [--out FILE] [--only NAME]

import fs from "node:fs";
import path from "node:path";

import {
  REPO,
  allowNoiseIn,
  loadPlaywright,
  makeShell,
  renderCurrentPage,
  onConsole,
  openPage,
  skipWithoutOracle,
  sleep,
  startOracle as startOracleIn,
  startProxy,
  wasmManifest,
} from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-foundation-browser";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const OUT = option("out", path.join(WORK, "report.json"));
const ONLY = option("only", "");

const playwright = loadPlaywright();

const startOracle = () => startOracleIn({ work: WORK });
const startServer = (oracle) => startProxy(oracle, { serveProduct: true });

// The oracle with `--prompt` has a config that says "has content" and an empty queue, so the page
// shows the task page for a moment and then the waiting page. A task in the queue makes the page
// keep the task page. The timeout is long, so that the task is still there at the end of a run.
async function addTask(oracle, id = "s1-task") {
  const response = await fetch(`${oracle.base}/api/tasks`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      task_id: id,
      prompt: "# S1 task",
      predefined_options: ["A", "B"],
      predefined_options_defaults: [true, false],
      auto_resubmit_timeout: 3000,
      header_label: id,
    }),
  });
  if (response.status < 200 || response.status >= 300) throw new Error(`the oracle refused the task: ${response.status}`);
}

// A shell that the Rust page cannot bind: one id is missing, one id names the wrong element.
function breakShell(html) {
  let out = html.replace('id="submit-btn"', 'id="submit-btn-renamed"');
  out = out.replace('id="feedback-text"', 'id="feedback-text-renamed"');
  const button = /<button\b([^>]*)\bid="close-btn"([^>]*)>([\s\S]*?)<\/button>/;
  if (!button.test(out)) throw new Error("no #close-btn button to change");
  out = out.replace(button, '<div $1 id="close-btn" $2>$3</div>');
  return out;
}

// ---- the page spy --------------------------------------------------------------------------

// Runs before every script of the page. It counts the listeners and the timers that the glue of
// the Rust page (`app.js`) adds, by the stack of the call, and gives the counts to the test.
function installSpy() {
  const fromGlue = () => String(new Error().stack || "").includes("/static/js/wasm/app.js");
  const active = new Map();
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
  const addListener = EventTarget.prototype.addEventListener;
  const removeListener = EventTarget.prototype.removeEventListener;
  EventTarget.prototype.addEventListener = function (type, listener, options) {
    if (listener) {
      const capture = typeof options === "boolean" ? options : Boolean(options && options.capture);
      const key = `${idOf(this)}|${type}|${capture}`;
      if (!active.has(key)) active.set(key, new Map());
      const set = active.get(key);
      if (!set.has(listener)) set.set(listener, { glue: fromGlue(), type });
    }
    return addListener.call(this, type, listener, options);
  };
  EventTarget.prototype.removeEventListener = function (type, listener, options) {
    const capture = typeof options === "boolean" ? options : Boolean(options && options.capture);
    const set = active.get(`${idOf(this)}|${type}|${capture}`);
    if (set) set.delete(listener);
    return removeListener.call(this, type, listener, options);
  };

  // The requests in flight. A request holds the timer that stops it in its future, and the future
  // outlives the context that `teardown()` drops. The teardown check needs to know which requests
  // were still on their way.
  const nativeTimeout = window.setTimeout;
  const inflight = new Map();
  let nextRequest = 1;
  const nativeFetch = window.fetch;
  window.fetch = function (input, init) {
    const id = nextRequest;
    nextRequest += 1;
    inflight.set(id, typeof input === "string" ? input : (input && input.url) || String(input));
    const finish = () => {
      inflight.delete(id);
    };
    const promise = nativeFetch.call(window, input, init);
    promise.then(finish, finish);
    return promise;
  };

  const timers = new Map();
  const wrap = (name, cancelName, once) => {
    const original = window[name];
    const cancel = window[cancelName];
    window[name] = function (callback, ...rest) {
      const glue = fromGlue();
      let id = 0;
      const run =
        once && typeof callback === "function"
          ? function (...argv) {
              timers.delete(`${name}:${id}`);
              return callback.apply(this, argv);
            }
          : callback;
      id = original.call(window, run, ...rest);
      timers.set(`${name}:${id}`, { glue, name, delay: typeof rest[0] === "number" ? rest[0] : null });
      return id;
    };
    window[cancelName] = function (id) {
      timers.delete(`${name}:${id}`);
      return cancel.call(window, id);
    };
  };
  wrap("setTimeout", "clearTimeout", true);
  wrap("setInterval", "clearInterval", false);
  wrap("requestAnimationFrame", "cancelAnimationFrame", true);

  window.__spy = {
    listeners() {
      let total = 0;
      let glue = 0;
      const byType = {};
      for (const set of active.values()) {
        for (const meta of set.values()) {
          total += 1;
          if (meta.glue) {
            glue += 1;
            byType[meta.type] = (byType[meta.type] || 0) + 1;
          }
        }
      }
      return { total, glue, byType };
    },
    timers() {
      const byName = {};
      const delays = [];
      let glue = 0;
      for (const meta of timers.values()) {
        if (meta.glue) {
          glue += 1;
          byName[meta.name] = (byName[meta.name] || 0) + 1;
          delays.push(meta.delay);
        }
      }
      return { total: timers.size, glue, byName, delays };
    },
    // The paths of the requests that have not ended.
    inflight() {
      return [...inflight.values()];
    },
    // Wait until no request is in flight, at most `deadlineMs`. The wait uses the native timer, so
    // that the spy does not count it.
    async untilQuiet(deadlineMs) {
      const end = performance.now() + deadlineMs;
      while (inflight.size > 0 && performance.now() < end) {
        await new Promise((resolve) => nativeTimeout.call(window, resolve, 50));
      }
      return { quiet: inflight.size === 0, inflight: [...inflight.values()], timers: window.__spy.timers() };
    },
  };
}

// ---- the report ----------------------------------------------------------------------------

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  const mark = pass ? "pass" : "FAIL";
  console.log(`[${engine}] ${row} ${mark}  ${name}${detail ? `  (${detail})` : ""}`);
}

// ---- helpers for pages ---------------------------------------------------------------------

const manifest = wasmManifest();
const VERSION = manifest.version;

const appUrl = `/static/js/wasm/app.js?v=${VERSION}`;

// Wait until the page has chosen between the task page and the waiting page. The choice is the
// `display` of `#no-content-container`: `none` for the task page, `flex` for the waiting page.
async function waitForPage(page, which) {
  const display = which === "task" ? "none" : "flex";
  await page.waitForFunction((display) => document.getElementById("no-content-container").style.display === display, display, { timeout: 8000 });
  // The first list read may still be on its way. A moment later the choice has to be the same.
  await sleep(300);
  const now = await page.evaluate(() => document.getElementById("no-content-container").style.display);
  if (now !== display) throw new Error(`the page chose ${now}, not ${display}`);
}

// Open the dialogs the way the old tests did: the classes decide which statuses are toasts.
async function setDialogs(page, { settingsOpen = false, pasteOpen = false }) {
  await page.evaluate(
    ({ settingsOpen, pasteOpen }) => {
      document.getElementById("settings-panel").classList.toggle("hidden", !settingsOpen);
      document.getElementById("code-paste-panel").classList.toggle("hidden", !pasteOpen);
    },
    { settingsOpen, pasteOpen },
  );
}

// Show a status through the exported function, then sample the page for `ms` milliseconds.
async function watchStatus(page, { message, kind, ms, step = 40 }) {
  return page.evaluate(
    async ({ appUrl, message, kind, ms, step }) => {
      const glue = await import(appUrl);
      const read = () => {
        const toast = document.getElementById("_aiia-toast");
        const inline = (id) => {
          const element = document.getElementById(id);
          return { text: element.textContent, className: element.className, display: element.style.display };
        };
        return {
          toast: toast
            ? { text: toast.textContent, opacity: toast.style.opacity, transform: toast.style.transform }
            : null,
          task: inline("status-message"),
          waiting: inline("no-content-status-message"),
        };
      };
      const t0 = performance.now();
      // The samples below are read on a timer, and a timer that runs late makes a toast look late.
      // The observer notes the moment of the first style change that leaves the pill at opacity 1.
      let shownAt = null;
      const observer = new MutationObserver(() => {
        const toast = document.getElementById("_aiia-toast");
        if (shownAt === null && toast && toast.style.opacity === "1") shownAt = performance.now() - t0;
      });
      observer.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["style"] });
      const accepted = glue.show_status(message, kind);
      const samples = [{ at: 0, ...read() }];
      await new Promise((resolve) => {
        const tick = () => {
          const at = performance.now() - t0;
          samples.push({ at, ...read() });
          if (at >= ms) resolve();
          else setTimeout(tick, step);
        };
        setTimeout(tick, step);
      });
      observer.disconnect();
      return { accepted, samples, shownAt };
    },
    { appUrl, message, kind, ms, step },
  );
}

// The first sample time at which `pick(sample)` holds after `from`, or null.
function firstAt(samples, pick, from = 0) {
  const sample = samples.find((item) => item.at >= from && pick(item));
  return sample ? Math.round(sample.at) : null;
}

const within = (value, low, high) => value !== null && value >= low && value <= high;

// What the language pass wrote, for every element that asks for a translation.
async function collectTranslations(page) {
  return page.evaluate(() => {
    const result = {};
    const seen = {};
    const selector = [
      "[data-i18n]",
      "[data-i18n-html]",
      "[data-i18n-title]",
      "[data-i18n-placeholder]",
      "[data-i18n-alt]",
      "[data-i18n-aria-label]",
      "[data-i18n-value]",
    ].join(",");
    const add = (kind, key, value) => {
      const slot = `${kind}:${key}`;
      const n = (seen[slot] = (seen[slot] ?? -1) + 1);
      result[`${slot}#${n}`] = value;
    };
    for (const element of document.querySelectorAll(selector)) {
      for (const [attribute, kind, read] of [
        ["data-i18n", "text", (el) => el.textContent],
        ["data-i18n-html", "html", (el) => el.innerHTML],
        ["data-i18n-title", "title", (el) => el.title],
        ["data-i18n-placeholder", "placeholder", (el) => el.placeholder],
        ["data-i18n-alt", "alt", (el) => el.alt],
        ["data-i18n-aria-label", "aria-label", (el) => el.getAttribute("aria-label")],
        ["data-i18n-value", "value", (el) => el.value],
      ]) {
        if (element.hasAttribute(attribute)) add(kind, element.getAttribute(attribute), read(element));
      }
    }
    return result;
  });
}

function diffMaps(a, b) {
  const onlyA = Object.keys(a).filter((key) => !(key in b));
  const onlyB = Object.keys(b).filter((key) => !(key in a));
  const different = Object.keys(a)
    .filter((key) => key in b && a[key] !== b[key])
    .map((key) => ({ key, old: a[key], rust: b[key] }));
  return { onlyOld: onlyA, onlyRust: onlyB, different };
}

// Slots that the old scripts write again after the translation pass. Each entry names the old code
// and the slice that ports it. The Rust page may hold the plain text of the table or, for the slot
// that has a form in REWRITTEN_FORMS, the sentence that its own port writes.
const REWRITTEN_LATER = {
  "title:page.themeToggle": "theme.js updateToggleButton writes 'Theme: ...' (S10)",
  "aria-label:page.themeToggle": "theme.js updateToggleButton writes 'Theme: ...' (S10)",
  "title:settings.openConfigInIde": "settings-manager.js initOpenConfigFileButton writes 'Open with <editor>' (S9)",
  "text:page.loading": "app.js and multi_task.js replace the content of #description when a task shows (S2, S7)",
  "value:page.loading": "settings-manager.js writes the config file path into #config-file-path and drops data-i18n-value (S9)",
};

// The sentence that a port writes into a slot once its request is answered. Both pages ask the
// server which editor can open the config file when the page starts. The two answers come at
// different times, so at the moment of the snapshot either page can already hold the sentence and
// the other still the table text. The editor name is whatever the server found. `s9_settings.mjs`
// compares the sentence of the two pages against answers that the script controls.
const REWRITTEN_FORMS = {
  "title:settings.openConfigInIde": "settings.openConfigInIdeReady",
};

function isWrittenForm(lang, slot, text) {
  const key = REWRITTEN_FORMS[slot];
  if (!key || typeof text !== "string") return false;
  return [lang, "en"].some((code) => {
    const template = lookupTable(code, key);
    if (typeof template !== "string" || template.split("{editor}").length !== 2) return false;
    const [head, tail] = template.split("{editor}");
    const name = text.slice(head.length, text.length - tail.length);
    return text.startsWith(head) && text.endsWith(tail) && name.trim() !== "" && !/[{}]/.test(name);
  });
}

// The fault of one slot that a later slice owns, or null. The Rust page may hold the table text
// or the sentence of its port. When the old page holds a sentence too, the two must be the same
// sentence: two sentences that differ name two different editors.
function rewrittenFault(key, lang, slot, rust, old) {
  const tableKey = slot.slice(slot.indexOf(":") + 1);
  const plain = lookupTable(lang, tableKey);
  const english = lookupTable("en", tableKey);
  if (rust === plain || rust === english) return null;
  if (!isWrittenForm(lang, slot, rust)) return `${key}: Rust wrote ${JSON.stringify(rust)}, the table says ${JSON.stringify(plain)}`;
  if (old !== undefined && old !== rust && isWrittenForm(lang, slot, old)) return `${key}: Rust wrote ${JSON.stringify(rust)} and the old page ${JSON.stringify(old)}`;
  return null;
}

// Slots that a merged slice writes when the page starts. The old page writes them later, when the
// dialog opens, so the two pages differ at boot. The owner compares the rows with the old page in
// its own script (`s9_settings.mjs`). Here the text has to be a sentence and not a template or a key.
const WRITTEN_AT_START = {
  "text:settings.detecting": "settings-manager.js updateStatus builds the four notification rows (S9, with S8)",
};

// Slots of the permission notice. The frozen old page has no such notice, so the Rust page has
// these slots alone. The text still has to be the sentence of the table.
const CURRENT_PAGE_ONLY = new Set([
  "text:notify.permissionBar.blocked",
  "text:notify.permissionBar.enable",
  "text:notify.permissionBar.enableButton",
  "title:notify.permissionBar.dismiss",
  "aria-label:notify.permissionBar.dismiss",
]);

const slotName = (key) => key.slice(0, key.indexOf("#"));
const isSentence = (text) => Boolean(text) && !/\{\{/.test(text) && !/^[A-Za-z]+(\.[A-Za-z0-9]+)+$/.test(text);

function lookupTable(lang, key) {
  const table = JSON.parse(fs.readFileSync(path.join(REPO, "src/ai_intervention_agent/static/locales", `${lang}.json`), "utf8"));
  return key.split(".").reduce((node, part) => (node && typeof node === "object" ? node[part] : undefined), table);
}

// Sort a difference into what a later slice owns and what is a real fault. A slot that a later
// slice owns must hold the plain text of the table in the Rust page.
function judge(diff, lang, rustMap) {
  const faults = [];
  const owned = new Set();
  if (diff.onlyOld.length) faults.push(...diff.onlyOld.map((key) => `only in the old page: ${key}`));
  for (const key of diff.onlyRust) {
    const slot = slotName(key);
    if (WRITTEN_AT_START[slot]) {
      owned.add(slot);
      if (!isSentence(rustMap[key])) faults.push(`${key}: Rust wrote ${JSON.stringify(rustMap[key])}, a row of the dialog must be a sentence`);
      continue;
    }
    if (CURRENT_PAGE_ONLY.has(slot)) {
      owned.add(slot);
      const want = lookupTable(lang, slot.slice(slot.indexOf(":") + 1));
      if (rustMap[key] !== want) faults.push(`${key}: Rust wrote ${JSON.stringify(rustMap[key])}, the table says ${JSON.stringify(want)}`);
      continue;
    }
    if (!REWRITTEN_LATER[slot]) {
      faults.push(`only in the Rust page: ${key}`);
      continue;
    }
    owned.add(slot);
    const fault = rewrittenFault(key, lang, slot, rustMap[key]);
    if (fault) faults.push(fault);
  }
  for (const item of diff.different) {
    const slot = slotName(item.key);
    if (WRITTEN_AT_START[slot]) {
      owned.add(slot);
      if (!isSentence(item.rust)) faults.push(`${item.key}: Rust wrote ${JSON.stringify(item.rust)}, a row of the dialog must be a sentence`);
      continue;
    }
    if (!REWRITTEN_LATER[slot]) {
      faults.push(`different: ${item.key}: old ${JSON.stringify(item.old)} Rust ${JSON.stringify(item.rust)}`);
      continue;
    }
    owned.add(slot);
    const fault = rewrittenFault(item.key, lang, slot, item.rust, item.old);
    if (fault) faults.push(fault);
  }
  return { faults, owned: [...owned] };
}

const langOfFlow = (name) => {
  if (name === "boot auto" || name === "switch to auto" || name === "boot en" || name === "switch to en") return "en";
  if (name === "boot auto?lang=zh-CN") return "zh-CN";
  return name.replace(/^(boot|switch to) /, "");
};

async function selectLanguage(page, value) {
  await page.evaluate((value) => {
    const select = document.getElementById("language-select");
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  }, value);
}

// ---- the checks ----------------------------------------------------------------------------

function boundIds() {
  const source = fs.readFileSync(path.join(REPO, "crates/aiia-ui-web/src/els.rs"), "utf8");
  const table = source.slice(source.indexOf("els! {"));
  return [...table.matchAll(/:\s*\w+\s*=\s*"([^"]+)",/g)].map((match) => match[1]);
}

function notBound() {
  const source = fs.readFileSync(path.join(REPO, "crates/aiia-ui-web/src/els.rs"), "utf8");
  const block = source.slice(source.indexOf("pub const NOT_BOUND"), source.indexOf("/// An id whose element"));
  return [...block.matchAll(/\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)/g)].map((match) => ({ id: match[1], reason: match[2] }));
}

// Ids that the page makes while it runs, one for each item of a task. No code looks them up in a
// table, so they cannot be in `NOT_BOUND`. The old page makes the same ids (`multi_task.js`).
const MADE_BY_THE_PAGE = [
  { pattern: /^option-\d+$/, reason: "the checkbox of one option of a task; the page makes one for each option, as the old page does" },
  { pattern: /^notif-permission-bar$/, reason: "the notification permission notice added after the frozen shell; `render_permission_hint` finds it by this id, and `Els::bind()` does not" },
];

// The reason for an id that `Els::bind()` does not look up, or `undefined` if there is none.
function reasonForUnbound(reasons, id) {
  const listed = reasons.find((item) => item.id === id);
  if (listed) return listed.reason;
  const made = MADE_BY_THE_PAGE.find((item) => item.pattern.test(id));
  return made ? made.reason : undefined;
}

// The timeouts of the requests of the page, from the constants in `aiia-ui` and `aiia-ui-core`:
// the slash menu 5 s, the board reads 6 s, the other reads, the tab switch and the close 10 s,
// the submit 30 s.
const REQUEST_TIMEOUTS_MS = [5000, 6000, 10000, 30000];

// The calls that the page may make: the request table of `api-usage.md`, as method and a pattern
// for the path (`{id}` stands for one segment). The page may use no other API path.
function documentedCalls() {
  const text = fs.readFileSync(path.join(REPO, "docs/rust-rewrite/frontend/api-usage.md"), "utf8");
  const escape = (piece) => piece.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const calls = [];
  for (const row of text.matchAll(/^\|\s*\d+\s*\|\s*`([A-Z]+) (\/api\/[^`\s?]*)[^`]*`/gm)) {
    const pattern = row[2]
      .split("{id}")
      .map(escape)
      .join("[^/]+");
    calls.push({ method: row[1], route: row[2], pattern: new RegExp(`^${pattern}$`) });
  }
  return calls;
}

async function runEngine(engineName, oracle, site, waitingSite, taskSite) {
  const engine = playwright[engineName];
  const browser = await engine.launch();
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installSpy);
  const E = engineName;
  const wants = (name) => !ONLY || ONLY.split(",").includes(name);
  const report = { engine: E, version: browser.version() };
  // The locale files come with `?v=` and are cached for a year, so a gate or a patch on one of
  // them only works in a context that has not fetched it yet.
  const freshContext = async () => {
    const fresh = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
    await fresh.addInitScript(installSpy);
    return fresh;
  };
  // A section that throws is one failed check and not a crash that hides the other sections.
  const section = async (name, work) => {
    if (!wants(name)) return;
    try {
      await work();
    } catch (error) {
      const first = String((error && error.message) || error).split("\n")[0];
      check(E, `S1-${name}`, `the section ${name} ran to its end`, false, first);
    }
  };

  try {
    // -- boot, console, ids, same version -----------------------------------------------------
    await section("boot", async () => {
      site.state.variant = "auto";
      const mark = site.state.log.length;
      const { page, logs } = await openPage(context, `${site.base}/`);
      await sleep(500);
      const problems = logs.console.filter((entry) => ["error", "warning"].includes(entry.type));
      check(E, "A-04", "no console error or warning at load", problems.length === 0 && logs.errors.length === 0 && logs.failed.length === 0,
        JSON.stringify({ problems, errors: logs.errors, failed: logs.failed }));
      const started = logs.console.find((entry) => entry.text.startsWith("[aiia] started"));
      check(E, "S1-boot", "the page starts and says which inits ran", Boolean(started), started && started.text);
      check(E, "S1-boot", "no error screen", (await page.locator("#aiia-boot-error").count()) === 0);

      const domIds = await page.evaluate(() => [...document.querySelectorAll("[id]")].map((el) => el.id));
      const bound = boundIds();
      const absent = bound.filter((id) => !domIds.includes(id));
      const unbound = domIds.filter((id) => !bound.includes(id));
      const reasons = notBound();
      const explained = unbound.every((id) => reasonForUnbound(reasons, id) !== undefined);
      check(E, "A-02", "Els::bind() finds every id of its table", absent.length === 0 && bound.length > 100,
        `${bound.length} bound, ${absent.length} absent: ${absent.join(", ")}`);
      check(E, "A-02", "every id that is not bound has a reason", explained, unbound.map((id) => `${id}: ${reasonForUnbound(reasons, id)}`).join(" | "));
      report.ids = { dom: domIds.length, bound: bound.length, unbound: unbound.map((id) => ({ id, reason: reasonForUnbound(reasons, id) })) };

      const requests = site.state.log.slice(mark);
      const versions = requests
        .filter((request) => ["/static/js/wasm/boot.js", "/static/js/wasm/app.js", "/static/js/wasm/app_bg.wasm"].includes(request.path))
        .map((request) => `${request.path}${request.search}`);
      const sameVersion = versions.length === 3 && versions.every((item) => item.endsWith(`?v=${VERSION}`));
      check(E, "S1-loader", "boot.js, app.js and app_bg.wasm come with the same ?v=", sameVersion, versions.join(" "));
      const apiCalls = requests.filter((request) => request.path.startsWith("/api/"));
      const documented = documentedCalls();
      const strays = apiCalls.filter((request) => !documented.some((call) => call.method === request.method && call.pattern.test(request.path)));
      check(E, "S1-net", "the page calls only the paths of api-usage.md", documented.length >= 20 && apiCalls.length > 0 && strays.length === 0,
        `${documented.length} documented calls, ${apiCalls.length} made, strays: ${strays.map((request) => `${request.method} ${request.path}`).join(" ") || "none"}`);
      const locales = requests.filter((request) => request.path.startsWith("/static/locales/"));
      check(E, "S1-net", "boot fetches the English table once and nothing else", locales.length === 1 && locales[0].path === "/static/locales/en.json",
        locales.map((request) => `${request.path}${request.search}`).join(" "));
      report.bootRequests = requests.map((request) => `${request.method} ${request.path}${request.search}`);
      const lang = await page.evaluate(() => ({ lang: document.documentElement.lang, dir: document.documentElement.dir, stored: localStorage.getItem("aiia-page-language") }));
      check(E, "S1-lang", "boot sets <html lang>, dir and the offline key", lang.lang === "en" && lang.dir === "ltr" && lang.stored === "en", JSON.stringify(lang));
      await page.close();

      // The server writes lang and dir into <html> already. A shell without them shows that the
      // page writes them itself.
      site.state.variant = "bare";
      const bare = await openPage(context, `${site.base}/`);
      await sleep(500);
      const written = await bare.page.evaluate(() => ({ lang: document.documentElement.getAttribute("lang"), dir: document.documentElement.getAttribute("dir") }));
      check(E, "S1-lang", "boot writes <html lang> and dir into a shell that has none", written.lang === "en" && written.dir === "ltr", JSON.stringify(written));
      await bare.page.close();
    });

    // -- toast and inline statuses -----------------------------------------------------------
    // The page chooses by itself between the task page and the waiting page: the oracle with a
    // task in its queue gives the task page, and the oracle without one gives the waiting page.
    // The checks wait for the choice and do not write it.
    await section("status", async () => {
      taskSite.state.variant = "auto";
      const { page, logs } = await openPage(context, `${taskSite.base}/`);
      await page.bringToFront();
      await waitForPage(page, "task");

      // A-10, task page: success is a toast of 1.8 s.
      let run = await watchStatus(page, { message: "Saved", kind: "success", ms: 2600 });
      let samples = run.samples;
      // Two readings of the moment the pill shows: the first sample that sees it (late by as much as the
      // timer ran late), and the style change itself. The earlier one is the better estimate.
      const sampledAt = firstAt(samples, (s) => s.toast && s.toast.opacity === "1");
      const seenAt = [sampledAt, run.shownAt === null ? null : Math.round(run.shownAt)].filter((value) => value !== null);
      const shownAt = seenAt.length > 0 ? Math.min(...seenAt) : null;
      const hiddenAt = firstAt(samples, (s) => s.toast && s.toast.opacity === "0", (shownAt ?? 0) + 1);
      check(E, "A-10", "task page, success: a toast shows within a frame", within(shownAt, 0, 150), `shown at ${shownAt} ms (the style change at ${run.shownAt === null ? "none" : Math.round(run.shownAt)} ms, the first sample at ${sampledAt} ms)`);
      check(E, "A-10", "task page, success: the toast hides after 1.8 s", within(hiddenAt, 1750, 2300), `hidden at ${hiddenAt} ms`);
      const pill = await page.evaluate(() => {
        const toast = document.getElementById("_aiia-toast");
        return { role: toast.getAttribute("role"), live: toast.getAttribute("aria-live"), parent: toast.parentElement.tagName, count: document.querySelectorAll("#_aiia-toast").length, text: toast.textContent };
      });
      check(E, "A-09", "the pill has role=status, aria-live=polite, one element, in <body>", pill.role === "status" && pill.live === "polite" && pill.parent === "BODY" && pill.count === 1, JSON.stringify(pill));
      check(E, "A-10", "task page, success: no inline text", samples.every((s) => s.task.display !== "block" && s.waiting.display !== "block"));
      await sleep(400);

      // A new toast replaces the text of the same pill.
      run = await watchStatus(page, { message: "Warned", kind: "warning", ms: 2300 });
      const again = await page.evaluate(() => document.querySelectorAll("#_aiia-toast").length);
      check(E, "A-10", "task page, warning: the same pill shows the new text for 1.8 s",
        again === 1 && run.samples.some((s) => s.toast && s.toast.text === "Warned" && s.toast.opacity === "1") &&
          within(firstAt(run.samples, (s) => s.toast.opacity === "0", 300), 1750, 2300));
      await sleep(400);

      // info shows nowhere on the task page.
      run = await watchStatus(page, { message: "Just so", kind: "info", ms: 600 });
      check(E, "A-10", "task page, info: shows nowhere", run.accepted && run.samples.every((s) => s.task.display !== "block" && s.waiting.display !== "block" && (!s.toast || s.toast.text !== "Just so")));

      // error inline on the task page, 10 s.
      run = await watchStatus(page, { message: "Broke", kind: "error", ms: 10600, step: 100 });
      const taskShown = firstAt(run.samples, (s) => s.task.display === "block");
      const taskHidden = firstAt(run.samples, (s) => s.task.display === "none", 100);
      check(E, "A-10", "task page, error: inline in #status-message, hides after 10 s",
        within(taskShown, 0, 150) && within(taskHidden, 9950, 10500) && run.samples[1].task.className === "status-message status-error" && run.samples[1].task.text === "Broke",
        `shown ${taskShown} hidden ${taskHidden} class ${run.samples[1].task.className}`);

      // A-11: a dialog is open, so statuses are toasts. Success 1.8 s, error 6 s.
      await setDialogs(page, { settingsOpen: true });
      run = await watchStatus(page, { message: "Over dialog", kind: "success", ms: 2500 });
      const overHidden = firstAt(run.samples, (s) => s.toast && s.toast.opacity === "0", 300);
      check(E, "A-11", "settings open, success: toast, hides after 1.8 s", run.samples.some((s) => s.toast && s.toast.opacity === "1") && within(overHidden, 1750, 2300), `hidden at ${overHidden}`);
      await sleep(400);
      run = await watchStatus(page, { message: "Over dialog error", kind: "error", ms: 6800, step: 100 });
      const errHidden = firstAt(run.samples, (s) => s.toast && s.toast.opacity === "0", 300);
      check(E, "A-11", "settings open, error: toast, hides after 6 s", run.samples.some((s) => s.toast && s.toast.opacity === "1") && within(errHidden, 5950, 6500) && run.samples.every((s) => s.task.display !== "block"), `hidden at ${errHidden}`);
      const taskLogs = logs.console.filter((entry) => ["error", "warning"].includes(entry.type));
      check(E, "A-04", "no console error or warning while the statuses ran on the task page", taskLogs.length === 0 && logs.errors.length === 0, JSON.stringify(taskLogs));
      await page.close();

      // The waiting page: 3 s, 5 s, 10 s, info stays.
      waitingSite.state.variant = "auto";
      const waiting = await openPage(context, `${waitingSite.base}/`);
      const wait = waiting.page;
      await wait.bringToFront();
      await waitForPage(wait, "waiting");
      for (const [kind, low, high] of [["success", 2950, 3500], ["warning", 4950, 5500]]) {
        run = await watchStatus(wait, { message: `W ${kind}`, kind, ms: high + 200, step: 100 });
        const hidden = firstAt(run.samples, (s) => s.waiting.display === "none", 100);
        check(E, "A-10", `waiting page, ${kind}: inline in #no-content-status-message with the class of the kind`,
          run.samples[1].waiting.display === "block" && run.samples[1].waiting.className === `status-message status-${kind}` && run.samples[1].waiting.text === `W ${kind}`,
          `class ${run.samples[1].waiting.className}`);
        check(E, "A-10", `waiting page, ${kind}: hides after ${low + 50} ms or so`, within(hidden, low, high), `hidden at ${hidden}`);
      }
      run = await watchStatus(wait, { message: "Waiting error", kind: "error", ms: 10600, step: 100 });
      const waitHidden = firstAt(run.samples, (s) => s.waiting.display === "none", 100);
      check(E, "A-10", "waiting page, error: hides after 10 s", within(waitHidden, 9950, 10500), `hidden at ${waitHidden}`);
      run = await watchStatus(wait, { message: "A note", kind: "info", ms: 3600, step: 200 });
      check(E, "A-10", "waiting page, info: stays", run.samples.at(-1).waiting.display === "block" && run.samples.at(-1).waiting.text === "A note");

      // A-11, paste dialog open on the waiting page.
      await setDialogs(wait, { pasteOpen: true });
      run = await watchStatus(wait, { message: "Paste open", kind: "warning", ms: 2400 });
      // The info message of the earlier step is still in the waiting box. The new warning must not replace it.
      check(E, "A-11", "paste dialog open on the waiting page, warning: toast, not inline",
        run.samples.some((s) => s.toast && s.toast.text === "Paste open" && s.toast.opacity === "1") && run.samples.every((s) => s.waiting.text === "A note"));
      const after = waiting.logs.console.filter((entry) => ["error", "warning"].includes(entry.type));
      check(E, "A-04", "no console error or warning while the statuses ran on the waiting page", after.length === 0 && waiting.logs.errors.length === 0, JSON.stringify(after));
      await wait.close();
    });

    // -- language ----------------------------------------------------------------------------
    await section("lang", async () => {
      const rows = {};
      for (const [variant, query] of [["auto", ""], ["auto", "?lang=zh-CN"], ["zh-CN", ""], ["zh-TW", ""], ["en", ""]]) {
        site.state.variant = variant;
        const { page } = await openPage(context, `${site.base}/${query}`);
        await sleep(600);
        const expected = query ? "zh-CN" : variant === "auto" ? "en" : variant;
        const state = await page.evaluate(() => ({ lang: document.documentElement.lang, dir: document.documentElement.dir, stored: localStorage.getItem("aiia-page-language"), title: document.querySelector("[data-i18n]")?.textContent }));
        check(E, "S1-lang", `boot in ${variant}${query}: <html lang> is ${expected}`, state.lang === expected && state.stored === expected, JSON.stringify(state));
        rows[`${variant}${query}`] = await collectTranslations(page);
        await page.close();
      }
      // switching by the select
      site.state.variant = "auto";
      const { page, logs } = await openPage(context, `${site.base}/`);
      await sleep(400);
      const seen = [];
      await page.evaluate(() => {
        window.__langEvents = [];
        window.addEventListener("aiia:langchange", (event) => window.__langEvents.push(event.detail.lang));
      });
      const byLang = {};
      for (const target of ["zh-CN", "zh-TW", "en", "auto"]) {
        await selectLanguage(page, target);
        const want = target === "auto" ? "en" : target;
        try {
          await page.waitForFunction((want) => document.documentElement.lang === want && window.__langEvents.at(-1) === want, want, { timeout: 5000 });
        } catch {
          // the check below reports it
        }
        const state = await page.evaluate(() => ({ lang: document.documentElement.lang, stored: localStorage.getItem("aiia-page-language"), events: window.__langEvents.slice() }));
        seen.push(state.events.length);
        check(E, "S1-lang", `select ${target}: <html lang>, the offline key and aiia:langchange follow`, state.lang === want && state.stored === want && state.events.at(-1) === want, JSON.stringify(state));
        byLang[target] = await collectTranslations(page);
      }
      check(E, "S1-lang", "one aiia:langchange per switch", seen.join(",") === "1,2,3,4", seen.join(","));
      check(E, "S1-lang", "the three tables differ from each other", JSON.stringify(byLang["zh-CN"]) !== JSON.stringify(byLang["zh-TW"]) && JSON.stringify(byLang["zh-CN"]) !== JSON.stringify(byLang.en));
      check(E, "S1-lang", "no console error during the switches", logs.console.every((entry) => !["error", "warning"].includes(entry.type)) && logs.errors.length === 0);
      report.translations = { switched: byLang, boot: rows };
      await page.close();

      // `data-i18n-html` is the opt-in for markup. No shipped table has any, so the table of zh-TW
      // gets one here, and the element must show it as markup and not as text.
      site.state.patches.set("/static/locales/zh-TW.json", (table) => ({ ...table, harness: { markup: "<b>bold</b> &amp; plain" } }));
      site.state.variant = "auto";
      const fresh = await freshContext();
      try {
        const probe = await openPage(fresh, `${site.base}/`);
        await sleep(400);
        await probe.page.evaluate(() => {
          const span = document.createElement("span");
          span.id = "probe-html";
          span.setAttribute("data-i18n-html", "harness.markup");
          document.body.appendChild(span);
        });
        await selectLanguage(probe.page, "zh-TW");
        try {
          await probe.page.waitForFunction(() => document.documentElement.lang === "zh-TW", null, { timeout: 5000 });
        } catch {
          // the check below reports it
        }
        const probed = await probe.page.evaluate(() => {
          const span = document.getElementById("probe-html");
          return { lang: document.documentElement.lang, html: span.innerHTML, bold: span.querySelector("b") ? span.querySelector("b").textContent : null };
        });
        check(E, "S1-lang", "data-i18n-html writes markup and not text", probed.bold === "bold" && probed.html === "<b>bold</b> &amp; plain", JSON.stringify(probed));
      } finally {
        site.state.patches.delete("/static/locales/zh-TW.json");
        await fresh.close();
      }
    });

    // -- teardown ----------------------------------------------------------------------------
    await section("teardown", async () => {
      taskSite.state.variant = "auto";
      const { page, logs } = await openPage(context, `${taskSite.base}/`);
      await waitForPage(page, "task");
      const outcome = await page.evaluate(async ({ appUrl }) => {
        const glue = await import(appUrl);
        glue.show_status("Pending", "success");
        const before = { listeners: window.__spy.listeners(), timers: window.__spy.timers() };
        const accepted = glue.show_status("Still pending", "warning");
        glue.teardown();
        const after = { listeners: window.__spy.listeners(), timers: window.__spy.timers(), inflight: window.__spy.inflight() };
        const refused = glue.show_status("After", "success");
        const select = document.getElementById("language-select");
        select.value = "zh-TW";
        select.dispatchEvent(new Event("change", { bubbles: true }));
        await new Promise((resolve) => setTimeout(resolve, 500));
        glue.teardown();
        // A request that was on its way answers into a context that is gone. That must be quiet.
        const settled = await window.__spy.untilQuiet(8000);
        return { before, after, settled, accepted, refused, lang: document.documentElement.lang, pill: document.getElementById("_aiia-toast")?.textContent };
      }, { appUrl });
      check(E, "S1-teardown", "before the teardown the glue holds listeners and timers", outcome.before.listeners.glue > 0 && outcome.before.timers.glue > 0, JSON.stringify(outcome.before));
      // The timer that stops a request is held by the future of the request (`http.rs`), not by
      // the context, so `teardown()` cannot drop it. It ends with the request. The page code holds
      // it, not the generated glue. A boot request can still be on its way at the moment of the
      // teardown, so the check allows one `setTimeout` with the delay of a request timeout for each
      // request in flight, and the next check requires that none is left once the requests ended.
      const heldByRequests =
        outcome.after.timers.glue <= outcome.after.inflight.length &&
        Object.keys(outcome.after.timers.byName).every((name) => name === "setTimeout") &&
        outcome.after.timers.delays.every((delay) => REQUEST_TIMEOUTS_MS.includes(delay));
      check(E, "S1-teardown", "after the teardown the glue holds no listener, and no timer except the abort timer of a request still in flight",
        outcome.after.listeners.glue === 0 && (outcome.after.timers.glue === 0 || heldByRequests), JSON.stringify(outcome.after));
      check(E, "S1-teardown", "when the requests in flight have ended (8 s at most) the glue holds no timer and the page said nothing",
        outcome.settled.quiet && outcome.settled.timers.glue === 0 && logs.errors.length === 0 && logs.console.every((entry) => !["error", "warning"].includes(entry.type)), JSON.stringify(outcome.settled));
      check(E, "S1-teardown", "the teardown removes exactly the listeners that the glue added", outcome.after.listeners.total === outcome.before.listeners.total - outcome.before.listeners.glue, `${outcome.before.listeners.total} before, ${outcome.after.listeners.total} after, ${outcome.before.listeners.glue} from the glue`);
      check(E, "S1-teardown", "after the teardown a status is refused and a language change does nothing", outcome.accepted === true && outcome.refused === false && outcome.lang === "en", JSON.stringify({ accepted: outcome.accepted, refused: outcome.refused, lang: outcome.lang }));
      check(E, "S1-teardown", "no console error", logs.console.every((entry) => !["error", "warning"].includes(entry.type)) && logs.errors.length === 0, JSON.stringify(logs.console.filter((entry) => ["error", "warning"].includes(entry.type))));
      const dropped = logs.console.map((entry) => /^\[aiia\] torn down: (\d+) guards dropped$/.exec(entry.text)).find(Boolean);
      check(E, "S1-teardown", "the teardown says how many guards it dropped", Boolean(dropped) && Number(dropped[1]) >= 3, dropped ? dropped[0] : "no message");
      report.teardown = outcome;
      await page.close();

      // A read that is on its way at the teardown. The proxy holds the answer, so the case does not
      // depend on the timing of the boot. The abort timer of the read is the only thing the glue
      // may still hold, the answer must write nothing into the page, and the page must say nothing.
      // Before the spawner was stopped by the teardown, this answer panicked on a context that was
      // gone.
      {
        const release = taskSite.hold("/api/tasks");
        const held = await openPage(context, `${taskSite.base}/`, { waitStarted: false });
        try {
          await held.page.waitForFunction(() => window.__spy.inflight().some((url) => url.includes("/api/tasks")), null, { timeout: 10000 });
          const during = await held.page.evaluate(async ({ appUrl }) => {
            const glue = await import(appUrl);
            glue.teardown();
            return {
              listeners: window.__spy.listeners(),
              timers: window.__spy.timers(),
              inflight: window.__spy.inflight(),
              body: document.body.innerHTML,
            };
          }, { appUrl });
          release();
          const settled = await held.page.evaluate(async () => ({ ...(await window.__spy.untilQuiet(8000)), body: document.body.innerHTML }));
          const leftover = during.timers.glue <= during.inflight.length &&
            Object.keys(during.timers.byName).every((name) => name === "setTimeout") &&
            during.timers.delays.every((delay) => REQUEST_TIMEOUTS_MS.includes(delay));
          check(E, "S1-teardown", "a read in flight at the teardown leaves no listener and at most its abort timer",
            during.listeners.glue === 0 && during.inflight.some((url) => url.includes("/api/tasks")) && leftover,
            JSON.stringify({ listeners: during.listeners, timers: during.timers, inflight: during.inflight }));
          check(E, "S1-teardown", "the late answer of that read ends its timer and writes nothing into the page",
            settled.quiet && settled.timers.glue === 0 && settled.body === during.body, JSON.stringify({ quiet: settled.quiet, timers: settled.timers, sameBody: settled.body === during.body }));
          check(E, "S1-teardown", "the late answer logs no error and no warning",
            held.logs.errors.length === 0 && held.logs.console.every((entry) => !["error", "warning"].includes(entry.type)), JSON.stringify({ errors: held.logs.errors, console: held.logs.console.filter((entry) => ["error", "warning"].includes(entry.type)) }));
        } finally {
          release();
          await held.page.close();
        }
      }

      // A switch that waits for its file when the page is torn down must write nothing when the
      // file comes.
      site.state.variant = "auto";
      const fresh = await freshContext();
      const release = site.hold("/static/locales/zh-TW.json");
      try {
        const late = await openPage(fresh, `${site.base}/`);
        await sleep(400);
        const mark = site.state.log.length;
        await late.page.evaluate(async ({ appUrl }) => {
          const glue = await import(appUrl);
          const select = document.getElementById("language-select");
          select.value = "zh-TW";
          select.dispatchEvent(new Event("change", { bubbles: true }));
          await new Promise((resolve) => setTimeout(resolve, 300));
          glue.teardown();
        }, { appUrl });
        const waiting = site.state.log.slice(mark).filter((request) => request.path === "/static/locales/zh-TW.json").length;
        release();
        await sleep(800);
        const afterLate = await late.page.evaluate(() => ({ lang: document.documentElement.lang, stored: localStorage.getItem("aiia-page-language") }));
        check(E, "S1-teardown", "a switch that waits for its file when the page is torn down writes nothing", waiting === 1 && afterLate.lang === "en" && afterLate.stored === "en", JSON.stringify({ waiting, ...afterLate }));
      } finally {
        release();
        await fresh.close();
      }
    });

    // -- the error screen --------------------------------------------------------------------
    // The page that the broken variant serves cannot start, and it says so once in the console.
    await section("broken", async () => {
      site.state.variant = "broken";
      const { page, logs } = await openPage(context, `${site.base}/`, { waitStarted: false, rust: true });
      allowNoiseIn(logs, /The page could not start, because its HTML does not match the code/, "the broken section serves a page that cannot start, on purpose");
      let screen = null;
      try {
        await page.waitForSelector("#aiia-boot-error", { timeout: 15000 });
        screen = await page.evaluate(() => ({ text: document.getElementById("aiia-boot-error").textContent, role: document.getElementById("aiia-boot-error").getAttribute("role") }));
      } catch {
        // reported below
      }
      check(E, "S1-error", "a shell that does not match shows the error screen", Boolean(screen) && screen.role === "alert", JSON.stringify(screen));
      check(E, "S1-error", "the screen names the missing ids and the wrong element",
        Boolean(screen) && screen.text.includes("submit-btn") && screen.text.includes("feedback-text") && screen.text.includes("close-btn") && screen.text.includes("HtmlButtonElement"), screen && screen.text);
      check(E, "S1-error", "the console has the same text and the page did not start", logs.console.some((entry) => entry.type === "error" && entry.text.includes("submit-btn")) && !logs.console.some((entry) => entry.text.startsWith("[aiia] started")));
      await page.close();
    });

    // -- the page code that does not load ----------------------------------------------------
    // A browser that does not run WebAssembly, or a file that the server lost, leaves the shell and
    // nothing else. boot.js then puts up the error screen, with a button that reloads the page.
    // The section runs in a fresh context. The section boot has registered the service worker in
    // the main one, and Playwright does not route a request that a worker handles, so the route
    // cannot cut the file there: the page code came through and the app started. Alone, the
    // section passed, because no worker existed yet.
    await section("no-wasm", async () => {
      site.state.variant = "auto";
      const fresh = await freshContext();
      await fresh.route("**/app_bg.wasm*", (route) => route.abort());
      try {
        const { page, logs } = await openPage(fresh, `${site.base}/`, { waitStarted: false, rust: true });
        // The page says so itself, and Chromium and WebKit add the line of the aborted request. The
        // allowances cover this page only, and the second one names the file.
        allowNoiseIn(logs, /^\[aiia\] the page code did not load /, "the section no-wasm cuts the file of the page code on purpose");
        allowNoiseIn(logs, /^Failed to load resource: (?:net::ERR_FAILED|WebKit encountered an internal error) @ \/[^ ]*app_bg\.wasm(?:\?[^ ]*)?$/, "the section no-wasm cuts the file of the page code on purpose");
        let screen = null;
        try {
          await page.waitForSelector("#aiia-boot-error", { timeout: 15000 });
          screen = await page.evaluate(() => {
            const element = document.getElementById("aiia-boot-error");
            const button = element.querySelector("button");
            return { role: element.getAttribute("role"), text: element.textContent, button: button && button.textContent };
          });
        } catch {
          // reported below
        }
        check(E, "S1-no-wasm", "a page whose code does not load shows the error screen with a Reload button",
          Boolean(screen) && screen.role === "alert" && screen.button === "Reload" && screen.text.includes("did not load"), JSON.stringify(screen));
        check(E, "S1-no-wasm", "the console says so once and the app did not start",
          logs.console.filter((entry) => entry.type === "error" && entry.text.startsWith("[aiia] the page code did not load")).length === 1
            && !logs.console.some((entry) => entry.text.startsWith("[aiia] started")), JSON.stringify(logs.console.map((entry) => entry.text.slice(0, 80))));
        const loads = () => site.state.log.filter((request) => request.method === "GET" && request.path === "/").length;
        const before = loads();
        if (screen) await Promise.all([page.waitForEvent("load"), page.click("#aiia-boot-error button")]);
        check(E, "S1-no-wasm", "the Reload button loads the page again", loads() === before + 1, `${before} loads of / before, ${loads()} after`);
        await page.close();
      } finally {
        await fresh.close();
      }
    });
  } finally {
    await context.close();
    await browser.close();
  }
  return report;
}

// ---- the old page ---------------------------------------------------------------------------

// The old page, translated by the old `i18n.js`. The language switch writes to the server in the
// old page, so that request is answered here and never reaches the oracle.
async function collectOldPage(engineName, oracle) {
  const engine = playwright[engineName];
  const browser = await engine.launch();
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  const out = { boot: {}, switched: {}, notes: [] };
  try {
    const openOld = async (configLang, query, wantLang) => {
      oracle.setLanguage(configLang);
      await sleep(2000);
      const page = await context.newPage();
      await page.route("**/api/config", (route) =>
        route.request().method() === "POST" ? route.fulfill({ status: 200, contentType: "application/json", body: '{"status":"success"}' }) : route.continue(),
      );
      onConsole(page, (entry) => {
        if (["error", "warning"].includes(entry.type)) out.notes.push(`${entry.type}: ${entry.text}`);
      });
      page.on("pageerror", (error) => out.notes.push(`pageerror: ${error}`));
      await page.goto(`${oracle.base}/${query}`, { waitUntil: "load" });
      await page.waitForFunction((want) => window.AIIA_I18N && window.AIIA_I18N.getLang() === want, wantLang, { timeout: 15000 });
      await sleep(1500);
      return page;
    };

    // The same pages that the Rust side loads, and the language that each one shows.
    for (const [configLang, query, wantLang] of [
      ["auto", "", "en"],
      ["auto", "?lang=zh-CN", "zh-CN"],
      ["zh-CN", "", "zh-CN"],
      ["zh-TW", "", "zh-TW"],
      ["en", "", "en"],
    ]) {
      const page = await openOld(configLang, query, wantLang);
      out.boot[`${configLang}${query}`] = await collectTranslations(page);
      if (configLang === "auto" && query === "") {
        // the switch, by the select, on this page
        for (const target of ["zh-CN", "zh-TW", "en", "auto"]) {
          await selectLanguage(page, target);
          const want = target === "auto" ? "en" : target;
          try {
            await page.waitForFunction((want) => document.documentElement.lang === want, want, { timeout: 8000 });
          } catch (error) {
            const state = await page.evaluate(() => ({ lang: document.documentElement.lang, i18n: window.AIIA_I18N && window.AIIA_I18N.getLang(), value: document.getElementById("language-select").value }));
            throw new Error(`the old page did not switch to ${target}: ${JSON.stringify(state)} ${out.notes.join(" | ")}`, { cause: error });
          }
          await sleep(800);
          out.switched[target] = await collectTranslations(page);
        }
      }
      await page.close();
    }
  } finally {
    await context.close();
    await browser.close();
  }
  return out;
}

// ---- main -----------------------------------------------------------------------------------

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  const oracle = await startOracle();
  const site = await startServer(oracle);
  // The oracle without a prompt has no task, so its page is the waiting page.
  const waitingOracle = await startOracleIn({ work: path.join(WORK, "waiting"), prompt: "" });
  const waitingSite = await startServer(waitingOracle);
  // The oracle with a task in its queue has the task page.
  const taskOracle = await startOracleIn({ work: path.join(WORK, "task") });
  await addTask(taskOracle);
  const taskSite = await startServer(taskOracle);
  const reports = [];
  try {
    const waitingShell = await renderCurrentPage("auto");
    waitingSite.state.shells.set("auto", makeShell(waitingShell.html, waitingShell.csp, VERSION));
    const taskShell = await renderCurrentPage("auto");
    taskSite.state.shells.set("auto", makeShell(taskShell.html, taskShell.csp, VERSION));
    for (const lang of ["auto", "en", "zh-CN", "zh-TW"]) {
      const { html, csp } = await renderCurrentPage(lang);
      site.state.shells.set(lang, makeShell(html, csp, VERSION));
      if (lang === "auto") {
        const shell = makeShell(html, csp, VERSION);
        site.state.shells.set("broken", { html: breakShell(shell.html), csp: shell.csp });
        // The same page with a bare <html>, so that the page has to write lang and dir itself.
        if (!shell.html.includes('<html lang="en" dir="ltr">')) throw new Error("the shell has no <html lang dir> to remove");
        site.state.shells.set("bare", { html: shell.html.replace('<html lang="en" dir="ltr">', "<html>"), csp: shell.csp });
      }
    }
    console.log(`oracle on ${oracle.base}, static copy on ${site.base}, wasm version ${VERSION}`);
    for (const engineName of ENGINES) {
      const report = ONLY === "old" ? { engine: engineName } : await runEngine(engineName, oracle, site, waitingSite, taskSite);
      if (ONLY === "old") {
        report.old = await collectOldPage(engineName, oracle);
        console.log(`[${engineName}] the old page switched through ${Object.keys(report.old).join(", ")}`);
      } else if (!ONLY || ONLY.split(",").includes("lang")) {
        const old = await collectOldPage(engineName, oracle);
        report.old = old;
        const rust = report.translations;
        if (rust) {
          report.differential = {};
          const pairs = [
            ...Object.keys(old.boot).map((key) => [`boot ${key}`, old.boot[key], rust.boot[key]]),
            ...Object.keys(old.switched).map((key) => [`switch to ${key}`, old.switched[key], rust.switched[key]]),
          ];
          for (const [name, oldMap, rustMap] of pairs) {
            const diff = diffMaps(oldMap, rustMap);
            const verdict = judge(diff, langOfFlow(name), rustMap);
            const union = new Set([...Object.keys(oldMap), ...Object.keys(rustMap)]).size;
            const same = Object.keys(oldMap).filter((key) => key in rustMap && oldMap[key] === rustMap[key]).length;
            report.differential[name] = { slots: union, same, ...diff, ...verdict };
            check(engineName, "S1-diff", `${name}: ${same} of ${union} translated slots are identical in the old page and the Rust page`,
              verdict.faults.length === 0,
              verdict.faults.length ? verdict.faults.join(" | ") : `${union - same} are rewritten later by old scripts of other slices: ${verdict.owned.join(", ")}`);
          }
        }
      }
      reports.push(report);
    }
  } finally {
    site.close();
    oracle.stop();
    waitingSite.close();
    waitingOracle.stop();
    taskSite.close();
    taskOracle.stop();
  }
  fs.writeFileSync(OUT, JSON.stringify({ version: VERSION, results, reports }, null, 2));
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
