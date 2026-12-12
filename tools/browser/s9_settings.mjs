#!/usr/bin/env node
// Browser test of slice S9 (the settings dialog), in Chromium and WebKit.
//
// What it does:
//   1. For each flow it starts the Python oracle and a proxy in front of it
//      (`tools/ui-dev/lib.mjs`), twice: one run for the old page (the oracle, old scripts) and
//      one for the Rust page (the proxy, WebAssembly build). Each run has its own server with its
//      own config file in a temporary home, so both start from the same state.
//   2. Drives both pages with the same steps and records, for each step, the requests that the
//      page sent, the text kept in `localStorage`, the state of the controls, the toast and the
//      focus. The two traces must be equal step by step.
//   3. Checks the rows of `parity-checklist.md` that belong to S9: G-01 to G-05, G-09 to G-11,
//      G-13, F-01, F-12, A-11 and K-01. Reload checks read the config file of the oracle too.
//   4. The `faults-*` sections put `fetch` behind a table of canned answers (a status that says
//      no, a body that is not JSON, a network failure, a slow answer) and compare what each page
//      asks, shows and logs. `layout` compares screenshots of the dialog in light and dark, on a
//      wide and a narrow screen.
//
// The keys of other slices (the platform key and `,`), the live updates that give `config_changed`
// and the real notification manager are not on the Rust page yet. The report of the slice names
// what that leaves open.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   node tools/browser/s9_settings.mjs [--engine chromium|webkit] [--only NAME,...] [--out FILE]
//                                      [--server oracle|rust]
// Sections: dialog, notify, bark, status, reply, language, stale, detect, faults-load,
// faults-notify, faults-reply, faults-language, faults-bark, faults-open, faults-base, layout.
// `--only faults` runs all the `faults-*` sections. `--server rust` serves the Rust page from the
// Rust server (build it first) instead of the proxy of the oracle. `S9_DUMP=1` keeps the traces
// of each flow in the work folder.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { allowNoise, allowNoiseIn, captureConsole, holdColorScheme, loadPlaywright, openPage, skipWithoutOracle, sleep, startRust, startSite, trackPage, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. The flows of the `faults-*` sections
// put `fetch` behind a table of canned answers, and the page names each failure that it meets with the
// label of the request. `runFlow` allows these lines on the Rust page of such a flow only, so every
// other section stays at zero. The lines after the list come from other sections. A line that no
// pattern names is listed at the end and counts as a finding.
const FAULT_LINES = [
  /^Load settings failed; using defaults: /,
  /^Load settings from server failed; falling back to localStorage: /,
  /^Load feedback config failed: /,
  /^Sync notification config to server failed: /,
  /^Bark notification send failed: /,
  /^Bark test notification failed: /,
  /^Save feedback config failed: /,
  /^Reset feedback config failed: /,
  /^Persist language preference failed: /,
  /^open-config-file info fetch failed: /,
  /^Open config file failed: /,
  /^network-base-url-status fetch failed: /,
];
allowNoise(/^Bark notification send failed: \{"message":"Could not send the Bark push\. Check your Bark settings\.","status":"error"\}$/, "the bark section pushes to an address that nobody serves, and the server answers that it could not send");
allowNoise(/^Failed to load resource: the server responded with a status of 500 \(Internal Server Error\) @ \/api\/test-bark$/, "the bark section tests a push to an address that nobody serves, and the server answers 500");
allowNoise(/^The specified value "soon" cannot be parsed, or is out of range\.$/, "the test types text into the number box of the countdown, and Chromium warns about it");

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s9-browser";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const ONLY = option("only", "");
const OUT = option("out", path.join(WORK, "report.json"));
// `oracle`: the Rust page behind the proxy of the Python oracle. `rust`: the Rust page served by
// the Rust server, which then answers every request of the dialog itself.
const SERVER = option("server", "oracle");

const playwright = loadPlaywright();
const VERSION = wasmManifest().version;

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

// Where two texts first differ, with a little context, for the detail of a failed check.
function firstDiff(a, b) {
  const left = String(a);
  const right = String(b);
  if (left === right) return `equal, ${left.length} characters`;
  let at = 0;
  while (at < left.length && at < right.length && left[at] === right[at]) at += 1;
  const cut = (text) => JSON.stringify(text.slice(Math.max(0, at - 60), at + 90));
  return `at ${at}: old ${cut(left)} against new ${cut(right)}`;
}

function same(engine, row, name, oldValue, newValue) {
  const left = JSON.stringify(oldValue);
  const right = JSON.stringify(newValue);
  check(engine, row, name, left === right, left === right ? "" : firstDiff(left, right));
}

const settle = (ms = 800) => sleep(ms);

// Empty a work folder, which must lie in a temporary directory.
function cleanFolder(folder) {
  const full = path.resolve(folder);
  if (!full.startsWith("/private/tmp/") && !full.startsWith(`${os.tmpdir()}/`)) {
    throw new Error(`the work folder ${full} is not in a temporary directory`);
  }
  fs.rmSync(full, { recursive: true, force: true });
  fs.mkdirSync(full, { recursive: true });
}
// The old page asks for the permission to notify when a setting changes, and WebKit logs an error
// for a request that has no user gesture. That is the notification manager of S8, which the Rust
// page does not have yet, so the line is left out of both pages.
const isNotifyPrompt = (entry) => /^Notification prompting can only be done from a user gesture/.test(entry.text);
const noise = (logs) => logs.console.filter((entry) => ["error", "warning"].includes(entry.type) && !isNotifyPrompt(entry));

// The routes of the settings dialog. The page asks for others too (the task list, the event
// stream), and slices that have not landed make those differ.
const WATCH = new Set([
  "/api/get-notification-config",
  "/api/update-notification-config",
  "/api/get-feedback-prompts",
  "/api/update-feedback-config",
  "/api/reset-feedback-config",
  "/api/system/open-config-file/info",
  "/api/system/open-config-file",
  "/api/system/network-base-url-status",
  "/api/test-bark",
  "/api/update-language",
]);

// What the console said at the level of a warning or an error, as a key: the level and the first
// string. The arguments after it (an error, an object) are formatted by the engine and not
// compared. The text of an HTTP status that the browser prints differs in case between the
// oracle and the proxy, so the text is compared in lower case.
function consoleKey(entry) {
  const text = entry.text.replace(/\d{1,3}(?:\.\d{1,3}){3}:\d+/g, "HOST").toLowerCase();
  const cut = text.indexOf(": ");
  return `${entry.type}: ${cut >= 0 && !text.startsWith("failed to load resource") ? text.slice(0, cut) : text}`;
}

// Runs before every script of every page of a context.
function installHelpers() {
  window.__marker = "first load";
  window.__langEvents = [];
  window.addEventListener("aiia:langchange", (event) => {
    window.__langEvents.push(event.detail && event.detail.lang);
  });
}

// Runs before every script of every page of a context that has `setup.timers`. It notes, in the
// page, when a timer of 800 ms starts (the quiet time of the reply settings) and when a reply
// save goes out. Both times come from the clock of the page, so the slow round trips of the
// test driver on a busy machine do not count.
function installTimers() {
  const mark = { starts: [], posts: [] };
  window.__mark = mark;
  const setTimer = window.setTimeout.bind(window);
  window.setTimeout = (callback, delay, ...rest) => {
    if (delay === 800) mark.starts.push(Date.now());
    return setTimer(callback, delay, ...rest);
  };
  const send = window.fetch.bind(window);
  window.fetch = (input, init) => {
    const url = typeof input === "string" ? input : input && input.url;
    if (String(url).includes("/api/update-feedback-config")) mark.posts.push(Date.now());
    return send(input, init);
  };
}

// Runs before every script of every page of a context that has `setup.canned`. It puts `fetch`
// behind a table of answers that a flow changes while it runs, so that the old page and the Rust
// page get the very same answer, including the ones that a real server does not give. A route
// with no rule goes on to the server. The key is `METHOD /path`. A rule is `{ status, body,
// delay, throws }` or `{ sequence: [rule, ...] }`: each call takes the next rule, and the last
// one stays. The table lives in `sessionStorage` too, so that a reload keeps it. The page also
// keeps the text of every toast, because a toast is gone before a slow step looks for it.
function installCanned() {
  const original = window.fetch.bind(window);
  let rules = {};
  try {
    rules = JSON.parse(window.sessionStorage.getItem("__canned_rules") || "{}");
  } catch {
    rules = {};
  }
  const canned = { rules, taken: {}, seen: [], pending: 0, lastAt: 0, toasts: [] };
  window.__canned = canned;
  const bodyOf = async (input, init) => {
    if (init && init.body !== undefined && init.body !== null) return String(init.body);
    if (input && typeof input === "object" && typeof input.clone === "function") {
      try {
        return await input.clone().text();
      } catch {
        return "";
      }
    }
    return "";
  };
  window.fetch = async (input, init) => {
    const url = typeof input === "string" ? input : (input && input.url) || String(input);
    const route = new URL(url, window.location.href).pathname;
    const method = String((init && init.method) || (input && input.method) || "GET").toUpperCase();
    const key = `${method} ${route}`;
    let rule = canned.rules[key];
    if (!rule) return original(input, init);
    if (rule.sequence) {
      const at = canned.taken[key] || 0;
      canned.taken[key] = at + 1;
      rule = rule.sequence[Math.min(at, rule.sequence.length - 1)];
    }
    canned.pending += 1;
    canned.lastAt = Date.now();
    try {
      canned.seen.push({ method, path: route, body: await bodyOf(input, init) });
      if (rule.delay) await new Promise((resolve) => setTimeout(resolve, rule.delay));
      if (rule.throws) throw new TypeError(rule.throws);
      return new Response(rule.body, { status: rule.status, headers: { "Content-Type": "application/json" } });
    } finally {
      canned.pending -= 1;
      canned.lastAt = Date.now();
    }
  };
  new MutationObserver((records) => {
    let last = null;
    for (const record of records) {
      if (record.target && record.target.id === "_aiia-toast") last = record.target.textContent;
    }
    if (last !== null) canned.toasts.push(last);
  }).observe(document, { childList: true, subtree: true });
}

// ---- the two pages ---------------------------------------------------------------------------

async function openOld(context, url) {
  const page = await context.newPage();
  const logs = { console: [], errors: [] };
  captureConsole(page, logs);
  page.on("pageerror", (error) => logs.errors.push(String(error)));
  for (let attempt = 0; attempt < 6; attempt += 1) {
    const response = await page.goto(url, { waitUntil: "load" });
    if (response && response.status() !== 429) break;
    await sleep(4000);
  }
  await settle(1200);
  return { page, logs };
}

async function openNew(context, url) {
  const opened = await openPage(context, url);
  await settle(1200);
  return opened;
}

// Reload and wait until the page has started again.
async function reload(kind, page) {
  if (kind === "new") {
    const started = page.waitForEvent("console", {
      predicate: (message) => message.text().startsWith("[aiia] started"),
      timeout: 20000,
    });
    await page.reload({ waitUntil: "load" });
    await started;
  } else {
    await page.reload({ waitUntil: "load" });
  }
  await settle(1200);
}

// What a page sent to the routes of the dialog, in order. `take()` returns what came since the
// last call. A confirm box is accepted and its text is kept.
class Probe {
  constructor(page, engine) {
    this.requests = [];
    this.mark = 0;
    this.confirms = [];
    this.engine = engine;
    this.inflight = 0;
    this.lastEvent = 0;
    const watched = (request) => WATCH.has(new URL(request.url()).pathname);
    page.on("request", (request) => {
      if (!watched(request)) return;
      const url = new URL(request.url());
      this.inflight += 1;
      this.lastEvent = Date.now();
      this.requests.push({ method: request.method(), path: url.pathname, body: request.postData() || "", at: Date.now() });
    });
    const ended = (request) => {
      if (!watched(request)) return;
      this.inflight -= 1;
      this.lastEvent = Date.now();
    };
    page.on("requestfinished", ended);
    page.on("requestfailed", ended);
    page.on("dialog", async (dialog) => {
      this.confirms.push(dialog.message());
      await dialog.accept();
    });
  }

  // Wait until every request of the dialog is answered and none has started for a moment. A change
  // that comes while an earlier request is still out is held by the queue of the page and merged
  // with the next change. Both pages do that, but a slow answer on a busy machine would then move
  // a request from one step to the next, so each step waits for the answers first.
  async idle(quiet = 120, cap = 8000) {
    const began = Date.now();
    while (Date.now() - began < cap) {
      if (this.inflight <= 0 && Date.now() - this.lastEvent >= quiet) return;
      await sleep(20);
    }
  }

  take() {
    const out = this.requests.slice(this.mark).map(({ method, path: route, body }) => ({ method, path: route, body }));
    this.mark = this.requests.length;
    return this.engine === "webkit" ? sortGetRuns(out) : out;
  }
}

// WebKit reports the requests that one task starts in no fixed order, so each run of GETs is put
// into the order of its paths. The order of a POST against the other requests is kept.
function sortGetRuns(list) {
  const out = [];
  let run = [];
  const flush = () => {
    out.push(...run.sort((a, b) => a.path.localeCompare(b.path)));
    run = [];
  };
  for (const item of list) {
    if (item.method === "GET") {
      run.push(item);
    } else {
      flush();
      out.push(item);
    }
  }
  flush();
  return out;
}

// The server of one run. The old page always has the oracle. The Rust page has the oracle behind
// the proxy, or the Rust server when the run was started with `--server rust`. Either way
// `running.oracle` is the server whose config file the flow reads.
async function startRunning(kind, work) {
  if (kind === "new" && SERVER === "rust") {
    const rust = await startRust({ work, language: "en" });
    return { oracle: rust, site: rust, version: wasmManifest().version, stop: () => rust.stop() };
  }
  return startSite({ work, lang: "en" });
}

// One run of a flow on the old page or on the Rust page, with its own server. `flow` gets the
// page, the probe, the server, the kind, the context, the address and the console log, and
// returns { steps, extra }. Each step is { name, ...data }. `setup.viewport` and `setup.context`
// change the browser context (`setup.context` may be a function of the engine). `setup.canned`
// puts `fetch` behind the table of answers (see `installCanned`).
async function runFlow(browser, kind, tag, flow, setup = {}) {
  const engine = browser.browserType().name();
  // The engine is in the name, so that a run of each engine can go at the same time.
  const work = path.join(WORK, `${tag}-${engine}-${kind}`);
  // Both servers start from an empty home. A folder that an earlier run left would hold its
  // config file, and the two pages would then start from a state that the flow did not make.
  cleanFolder(work);
  const running = await startRunning(kind, work);
  const extra = typeof setup.context === "function" ? setup.context(engine) : setup.context;
  const context = await browser.newContext({
    viewport: setup.viewport || { width: 1280, height: 900 },
    locale: "en-US",
    ...(extra || {}),
  });
  await context.addInitScript(installHelpers);
  if (setup.canned) await context.addInitScript(installCanned);
  if (setup.timers) await context.addInitScript(installTimers);
  try {
    const url = kind === "new" ? running.site.base : running.oracle.base;
    const opened = kind === "new" ? await openNew(context, `${url}/`) : await openOld(context, `${url}/`);
    // The fault flows make requests fail on purpose, and the Rust page names each one in the console.
    if (kind === "new" && setup.canned) for (const pattern of FAULT_LINES) allowNoiseIn(opened.logs, pattern, "a fault flow makes a request fail in each way that the page names");
    // Firefox drops the color scheme of the context for the old page (see `holdColorScheme`).
    if (await holdColorScheme(opened.page, extra && extra.colorScheme)) await settle(1200);
    const probe = new Probe(opened.page, browser.browserType().name());
    probe.take();
    const traced = await flow({ page: opened.page, probe, running, kind, context, url, logs: opened.logs });
    return { ...traced, noise: noise(opened.logs), errors: opened.logs.errors };
  } finally {
    await context.close();
    running.stop();
  }
}

// Run `flow` on both pages and hand back the traces.
async function both(browser, tag, flow, setup = {}) {
  const old = await runFlow(browser, "old", tag, flow, setup);
  const fresh = await runFlow(browser, "new", tag, flow, setup);
  // With S9_DUMP set, the traces of each flow are kept next to the report, for reading a failure.
  // The views of the layout flows are images and stay out of it.
  if (process.env.S9_DUMP && !tag.startsWith("layout")) {
    fs.writeFileSync(path.join(WORK, `dump-${tag}-${browser.browserType().name()}.json`), JSON.stringify({ old, fresh }, null, 2));
  }
  return { old, fresh };
}

// Compare the steps of two traces one by one. Each step is a check of `row`. `rowOf` may give a
// step another row.
function compareSteps(E, row, traces, label = "") {
  const { old, fresh } = traces;
  const count = Math.max(old.steps.length, fresh.steps.length);
  for (let at = 0; at < count; at += 1) {
    const left = old.steps[at];
    const right = fresh.steps[at];
    const name = (left && left.name) || (right && right.name) || `step ${at}`;
    if (!left || !right) {
      check(E, row, `${label}${name}`, false, "one page has no such step");
      continue;
    }
    if (left.name !== right.name) {
      check(E, row, `${label}${name}`, false, `step names differ: ${left.name} against ${right.name}`);
      continue;
    }
    const { name: _left, ...leftData } = left;
    const { name: _right, ...rightData } = right;
    // The permission notice is on the current page only, and an open dialog marks it inert
    // with the other blocks. The old page has no such node.
    const withoutBar = (data) => {
      if (!Array.isArray(data.inert)) return data;
      return { ...data, inert: data.inert.filter((id) => !String(id).includes("notif-permission-bar")) };
    };
    same(E, row, `${label}${name}`, withoutBar(leftData), withoutBar(rightData));
  }
}

// What the console said at the level of a warning or an error (see `consoleKey`). Both pages
// must say the same, and with `expectNone` nothing at all.
function quiet(E, row, traces, { label = "", expectNone = true } = {}) {
  const { old, fresh } = traces;
  const texts = (trace) => trace.noise.map(consoleKey);
  same(E, row, `${label}the console holds the same warnings and errors in both pages`, { messages: texts(old), errors: old.errors }, { messages: texts(fresh), errors: fresh.errors });
  if (expectNone) {
    const pass = fresh.noise.length === 0 && fresh.errors.length === 0;
    check(E, row, `${label}the Rust page has no console warning or error and no page error`, pass, JSON.stringify({ messages: fresh.noise, errors: fresh.errors }));
  }
}

// ---- reading the page ------------------------------------------------------------------------

const describeScript = `
  (el) => {
    if (!el) return null;
    // The classes of the body come from other slices (no-content-mode), so the body is just "body".
    if (el === document.body) return "body";
    const cls = typeof el.className === "string" ? el.className.trim().split(/\\s+/).filter(Boolean).join(".") : "";
    return el.tagName.toLowerCase() + (el.id ? "#" + el.id : "") + (cls ? "." + cls : "");
  }
`;

// `before` is a statement that runs in the same task as the read, so that no timer of the page can
// run between the action and the state.
const dialogState = (page, before = "") =>
  page.evaluate(`(() => {
    ${before};
    const describe = ${describeScript};
    const panel = document.getElementById("settings-panel");
    const container = document.querySelector(".container");
    return {
      hiddenClass: panel.classList.contains("hidden"),
      display: panel.style.display,
      role: panel.getAttribute("role"),
      modal: panel.getAttribute("aria-modal"),
      overflow: container ? container.style.overflow : null,
      inert: [...document.querySelectorAll("[inert]")].map(describe),
      focus: describe(document.activeElement),
      focusInPanel: panel.contains(document.activeElement),
    };
  })()`);

const focusState = (page) =>
  page.evaluate(`(() => {
    const describe = ${describeScript};
    const panel = document.getElementById("settings-panel");
    return { focus: describe(document.activeElement), inPanel: panel.contains(document.activeElement) };
  })()`);

// The controls of the panel, the two lists, the four status rows, the texts that the language
// changes and the state of the panel.
const panelState = (page) =>
  page.evaluate(() => {
    // The two runs have their own server port and their own work folder. The old page also
    // rewrites the shortcut hints of the dialog for macOS (`Cmd+`, `Option+`), which is the work
    // of the shortcuts slice (S4), so the hints are compared in their plain form.
    const host = (text) =>
      String(text)
        .replace(/\d{1,3}(?:\.\d{1,3}){3}:\d+/g, "HOST")
        .replace(/\/[^ "'<>]*\/[a-z0-9-]+-(?:old|new)\/(?:oracle|rust)-state\//g, "/WORK/")
        .replace(/\bCmd\+/g, "Ctrl+")
        .replace(/\bOption\+/g, "Alt+");
    const norm = (text) => host(String(text || "").replace(/\s+/g, " ").trim());
    // The rows for the permission and the audio show what the notification manager of S8 says. In
    // the Rust page that is a double until S8 lands, so only their shape is compared: the number
    // of icons and whether there is a text.
    const S8_ROWS = new Set(["notification-permission-status", "audio-status"]);
    const shapeOf = (el) => {
      const html = el.innerHTML;
      const icons = (html.match(/<svg class="status-icon status-icon-[a-z]+"/g) || []).length;
      const hasText = html.replace(/<svg[\s\S]*?<\/svg>/g, "").trim().length > 0;
      return "<row icons=" + icons + " text=" + hasText + ">";
    };
    const words = (el) => {
      if (S8_ROWS.has(el.id)) return shapeOf(el);
      if (!el.querySelector("#notification-permission-status, #audio-status")) return norm(el.textContent);
      // A block that holds those rows: its text without them.
      const copy = el.cloneNode(true);
      for (const id of S8_ROWS) {
        const inner = copy.querySelector("#" + id);
        if (inner) inner.textContent = shapeOf(document.getElementById(id));
      }
      return norm(copy.textContent);
    };
    const panel = document.getElementById("settings-panel");
    const controls = {};
    for (const el of panel.querySelectorAll("[id]")) {
      const tag = el.tagName.toLowerCase();
      const entry = { shown: el.getClientRects().length > 0 };
      if (["input", "select", "textarea"].includes(tag)) {
        entry.value = el.type === "file" ? "" : host(el.value);
        if (el.type === "checkbox") entry.checked = el.checked;
        if (el.disabled) entry.disabled = true;
      } else {
        entry.text = words(el).slice(0, 300);
        if (tag === "button" && el.disabled) entry.disabled = true;
      }
      for (const name of ["title", "aria-label", "aria-checked", "aria-pressed", "aria-expanded", "aria-live", "role", "data-state", "hidden", "type", "placeholder"]) {
        if (el.hasAttribute(name)) entry[name] = host(el.getAttribute(name));
      }
      entry.cls = typeof el.className === "string" ? norm(el.className) : "";
      controls[el.id] = entry;
    }
    const lists = {};
    for (const id of ["resubmit-followups-list", "suffix-presets-list"]) {
      const list = document.getElementById(id);
      lists[id] = list
        ? [...list.children].map((row) => ({ html: norm(row.outerHTML), values: [...row.querySelectorAll("textarea, input")].map((box) => box.value) }))
        : null;
    }
    const rows = {};
    for (const id of ["browser-support-status", "notification-permission-status", "audio-status", "notification-secure-context-status"]) {
      const el = document.getElementById(id);
      rows[id] = el ? (S8_ROWS.has(id) ? shapeOf(el) : host(el.innerHTML)) : null;
    }
    const i18n = [...panel.querySelectorAll("[data-i18n],[data-i18n-title],[data-i18n-placeholder],[data-i18n-aria-label]")].map((el) => [
      el.getAttribute("data-i18n") || "",
      words(el).slice(0, 200),
      host(el.getAttribute("title") || ""),
      host(el.getAttribute("placeholder") || ""),
      host(el.getAttribute("aria-label") || ""),
    ]);
    return {
      controls,
      lists,
      rows,
      i18n,
      hiddenClass: panel.classList.contains("hidden"),
      display: panel.style.display,
      lang: document.documentElement.getAttribute("lang"),
      dir: document.documentElement.getAttribute("dir"),
    };
  });

const localSettings = (page) => page.evaluate(() => window.localStorage.getItem("ai-intervention-agent-settings"));

const toastState = (page) =>
  page.evaluate(() => {
    const el = document.getElementById("_aiia-toast");
    return el ? { text: el.textContent, opacity: el.style.opacity } : null;
  });

// Wait for the toast to show and then to go. Gives its text and how long it stayed, or null when
// it never showed. The toast shows when its opacity reads "1" and goes when it reads "0".
async function toastStay(page, { appear = 4000, limit = 9000 } = {}) {
  const began = Date.now();
  let shown = null;
  let text = null;
  while (Date.now() - began < appear) {
    const state = await toastState(page);
    if (state && state.opacity === "1") {
      shown = Date.now();
      text = state.text;
      break;
    }
    await sleep(20);
  }
  if (shown === null) return null;
  while (Date.now() - shown < limit) {
    const state = await toastState(page);
    if (!state || state.opacity === "0") return { text, stay: Date.now() - shown };
    await sleep(20);
  }
  return { text, stay: null };
}

// Wait until no toast shows, so that the next one is the one that a step caused.
async function toastGone(page, limit = 9000) {
  const began = Date.now();
  while (Date.now() - began < limit) {
    const state = await toastState(page);
    if (!state || state.opacity !== "1") return;
    await sleep(40);
  }
}

// Set a control the way a person does: a box is changed and then left, so it sends `input` and
// then `change`. A tick box sends `change`.
async function setControl(page, id, value) {
  await page.evaluate(
    ({ id, value }) => {
      const el = document.getElementById(id);
      if (!el) throw new Error(`no element ${id}`);
      if (el.type === "checkbox") {
        el.checked = Boolean(value);
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return;
      }
      el.value = String(value);
      el.dispatchEvent(new Event("input", { bubbles: true }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
    },
    { id, value },
  );
}

// Type into a box: the value is set and `input` is sent, as a key does.
async function typeInto(page, selector, text) {
  await page.evaluate(
    ({ selector, text }) => {
      const el = document.querySelector(selector);
      if (!el) throw new Error(`no element ${selector}`);
      el.focus();
      el.value = text;
      el.dispatchEvent(new Event("input", { bubbles: true }));
    },
    { selector, text },
  );
}

async function openDialog(page, wait = 450) {
  await page.click("#settings-btn");
  await sleep(wait);
}

// The lists of the reply settings sit in folds that start closed.
async function openFolds(page) {
  for (const id of ["resubmit-followups-fold", "suffix-presets-fold"]) {
    await page.click(`#${id} > summary`);
  }
  await sleep(100);
}

const boxesOf = (state, prefix) => Object.fromEntries(Object.entries(state.controls).filter(([key]) => key.startsWith(prefix)).map(([key, entry]) => [key, entry.shown]));

// The keys of `[notification]` and `[web_ui]` in the config file of the oracle.
function configLines(running) {
  const text = fs.readFileSync(running.oracle.configPath, "utf8");
  const keep = {};
  let section = "";
  for (const line of text.split("\n")) {
    const head = /^\[(.+)\]\s*$/.exec(line.trim());
    if (head) {
      section = head[1];
      continue;
    }
    const pair = /^([A-Za-z0-9_]+)\s*=\s*(.*)$/.exec(line.trim());
    if (pair && (section === "notification" || section === "web_ui")) keep[`${section}.${pair[1]}`] = pair[2];
  }
  return keep;
}

// ---- dialog: G-01 and A-11 -------------------------------------------------------------------

async function dialogFlow({ page, probe }) {
  const steps = [];
  const step = (name, data) => steps.push({ name, ...data });
  await page.focus("#settings-btn");
  step("the dialog is closed at the start", await dialogState(page));

  step("a click on the gear shows the panel and marks the other blocks inert at once", await dialogState(page, 'document.getElementById("settings-btn").click()'));
  await sleep(200);
  step("the focus is on the close button after 50 ms", await dialogState(page));

  const ring = [];
  for (let at = 0; at < 70; at += 1) {
    await page.keyboard.press("Tab");
    ring.push(await focusState(page));
  }
  step("70 Tab presses stay in the dialog, in the same order", { ring });
  const back = [];
  for (let at = 0; at < 8; at += 1) {
    await page.keyboard.press("Shift+Tab");
    back.push(await focusState(page));
  }
  step("Shift+Tab goes back through the same ring", { back });
  await page.focus("#settings-close-btn");
  await page.keyboard.press("Shift+Tab");
  step("Shift+Tab on the first control goes to the last", await focusState(page));
  await page.keyboard.press("Tab");
  step("Tab on the last control goes to the first", await focusState(page));

  await page.evaluate(() => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", isComposing: true, bubbles: true })));
  await sleep(30);
  step("Escape while an input method composes does not close", await dialogState(page));
  await page.evaluate(() => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", keyCode: 229, bubbles: true })));
  await sleep(30);
  step("key code 229 does not close", await dialogState(page));

  await page.keyboard.press("Escape");
  await sleep(60);
  step("Escape closes, lifts the marks and gives the focus back to the gear", await dialogState(page));
  await page.keyboard.press("Escape");
  await sleep(30);
  step("Escape with the dialog closed does nothing", await dialogState(page));

  await page.focus("#settings-btn");
  await page.click("#settings-btn");
  await sleep(300);
  await page.evaluate(() => document.getElementById("settings-btn").click());
  await sleep(100);
  step("a second click on the gear while open leaves it open", await dialogState(page));
  await page.mouse.click(4, 4);
  await sleep(100);
  step("a click on the backdrop closes", await dialogState(page));
  await page.focus("#settings-btn");
  await page.click("#settings-btn");
  await sleep(300);
  await page.click("#settings-close-btn");
  await sleep(100);
  step("the close button closes and the focus returns to the gear", await dialogState(page));

  // A text box that holds the focus is the opener this time.
  await page.evaluate(() => {
    const box = document.createElement("input");
    box.id = "s9-opener";
    document.body.appendChild(box);
    box.focus();
    document.getElementById("settings-btn").click();
  });
  await sleep(300);
  await page.keyboard.press("Escape");
  await sleep(60);
  step("the focus goes back to the element that held it before the click", await dialogState(page));
  await page.evaluate(() => document.getElementById("s9-opener").remove());

  // A-11: a status while the dialog is open is a toast.
  await openDialog(page);
  await setControl(page, "bark-notification-enabled", true);
  await sleep(150);
  // The toggle may have caused a toast of its own. Let it go first.
  await toastGone(page);
  probe.take();
  await page.click("#test-bark-notification-btn");
  const warned = await toastStay(page);
  step("a Bark test with no key shows a warning toast and sends nothing", { toast: warned && warned.text, requests: probe.take() });
  await toastGone(page);
  await page.click("#reset-feedback-config-btn");
  const done = await toastStay(page);
  step("a reply reset shows a success toast", { toast: done && done.text, confirms: probe.confirms.slice() });
  return { steps, extra: { warnStay: warned && warned.stay, successStay: done && done.stay, warnText: warned && warned.text, successText: done && done.text } };
}

async function dialogSection(E, browser) {
  const traces = await both(browser, "dialog", dialogFlow);
  compareSteps(E, "G-01", traces);
  quiet(E, "G-01", traces);
  const opened = traces.fresh.steps[1];
  check(E, "G-01", "the open dialog marks some blocks inert", opened.inert.length > 0, JSON.stringify(opened.inert));
  check(E, "G-01", "the open dialog marks the permission notice inert", opened.inert.some((id) => String(id).includes("notif-permission-bar")), JSON.stringify(opened.inert));
  check(E, "G-01", "the panel is a modal dialog", opened.role === "dialog" && opened.modal === "true", JSON.stringify({ role: opened.role, modal: opened.modal }));
  // In WebKit the native Tab from a closed fold goes to the body, in both pages and at the same steps.
  // Chromium and Firefox move the focus to buttons and boxes with Tab, so in them it never leaves.
  const left = (trace) => trace.steps[3].ring.map((item, at) => (item.inPanel ? -1 : at)).filter((at) => at >= 0);
  check(E, "G-01", "Tab leaves the dialog at the same steps as in the old page, and never in Chromium or Firefox", JSON.stringify(left(traces.old)) === JSON.stringify(left(traces.fresh)) && (E === "webkit" || left(traces.fresh).length === 0), JSON.stringify({ old: left(traces.old), new: left(traces.fresh) }));
  check(E, "G-01", "the focus is on the close button", String(traces.fresh.steps[2].focus).startsWith("button#settings-close-btn"), String(traces.fresh.steps[2].focus));
  const { old, fresh } = traces;
  const near = (a, b, low, high) => a !== null && b !== null && a >= low && a <= high && b >= low && b <= high && Math.abs(a - b) < 250;
  check(E, "A-11", "a success toast stays about 1.8 s in both pages", near(old.extra.successStay, fresh.extra.successStay, 1500, 2400), JSON.stringify({ old: [old.extra.successStay, old.extra.successText], new: [fresh.extra.successStay, fresh.extra.successText] }));
  check(E, "A-11", "a warning toast stays about 1.8 s in both pages", near(old.extra.warnStay, fresh.extra.warnStay, 1500, 2400), JSON.stringify({ old: [old.extra.warnStay, old.extra.warnText], new: [fresh.extra.warnStay, fresh.extra.warnText] }));
}

// ---- notify: G-02 and the survival of the settings --------------------------------------------

const NOTIFY_ACTIONS = [
  ["notification-enabled", false],
  ["notification-enabled", true],
  ["web-notification-enabled", false],
  ["web-notification-enabled", true],
  ["auto-request-permission", false],
  ["auto-request-permission", true],
  ["sound-notification-enabled", false],
  ["sound-notification-enabled", true],
  ["sound-mute", true],
  ["sound-mute", false],
  ["sound-volume", "35"],
  ["sound-volume", "100"],
  ["mobile-vibrate", false],
  ["mobile-vibrate", true],
  ["bark-notification-enabled", true],
  ["bark-device-key", "  abc123  "],
  ["bark-url", "https://example.com/push"],
  ["bark-icon", "https://example.com/i.png"],
  ["bark-action", "url"],
  ["bark-action", "copy"],
  ["bark-url-template", "{base_url}/x?task_id={task_id}"],
  ["bark-level", "timeSensitive"],
  ["bark-level", "critical"],
  ["bark-volume", "7"],
  ["bark-volume", "99"],
  ["bark-volume", "-3"],
  ["bark-level", "passive"],
  ["bark-sound", "alarm"],
  ["bark-sound", "not a sound!"],
  ["bark-call", true],
  ["bark-subtitle", "  A subtitle  "],
  ["bark-subtitle", "x".repeat(150)],
  ["bark-group", "group one"],
  ["bark-image", "https://example.com/p.png"],
  ["bark-image", "ftp://example.com/p.png"],
  ["bark-markdown", true],
  ["bark-is-archive", "always"],
  ["bark-ttl", "3600"],
  ["bark-ttl", "99999999999"],
  ["bark-retract", true],
  ["bark-notification-enabled", false],
  ["bark-notification-enabled", true],
];

async function notifyFlow({ page, probe, running, kind }) {
  const steps = [];
  const step = (name, data) => steps.push({ name, ...data });
  await openDialog(page, 600);
  step("opening reads both settings", { requests: probe.take(), local: await localSettings(page), state: await panelState(page) });
  for (const [id, value] of NOTIFY_ACTIONS) {
    await setControl(page, id, value);
    await sleep(160);
    await probe.idle();
    const state = await panelState(page);
    step(`${id} = ${JSON.stringify(value).slice(0, 40)}`, { requests: probe.take(), local: await localSettings(page), control: state.controls[id], bark: boxesOf(state, "bark-") });
  }
  const before = await panelState(page);
  const settingsBefore = await localSettings(page);
  const filed = configLines(running);
  await page.keyboard.press("Escape");
  await sleep(100);
  await reload(kind, page);
  probe.take();
  await openDialog(page, 700);
  const after = await panelState(page);
  const settingsAfter = await localSettings(page);
  step("after a reload the dialog shows the same settings", { requests: probe.take(), local: settingsAfter, state: after });
  return { steps, extra: { survived: JSON.stringify(before.controls) === JSON.stringify(after.controls), localKept: settingsBefore === settingsAfter, filed } };
}

async function notifySection(E, browser) {
  const traces = await both(browser, "notify", notifyFlow);
  compareSteps(E, "G-02", traces);
  quiet(E, "G-02", traces);
  const { old, fresh } = traces;
  check(E, "G-02", "the controls are the same after a reload in the new page when they are in the old page", fresh.extra.survived || !old.extra.survived, JSON.stringify({ old: old.extra.survived, new: fresh.extra.survived }));
  check(E, "G-02", "the saved copy in the browser is the same after a reload", fresh.extra.localKept && old.extra.localKept, JSON.stringify({ old: old.extra.localKept, new: fresh.extra.localKept }));
  same(E, "G-02", "the config file of the server holds the same notification keys", old.extra.filed, fresh.extra.filed);
  const bodies = fresh.steps.flatMap((item) => (item.requests || []).filter((request) => request.path === "/api/update-notification-config")).map((request) => JSON.parse(request.body));
  const keys = bodies.length ? Object.keys(bodies[0]) : [];
  check(E, "G-02", "a body has 25 camelCase keys from enabled to barkRetract", keys.length === 25 && keys[0] === "enabled" && keys[keys.length - 1] === "barkRetract", JSON.stringify(keys));
  const posts = (trace) => trace.steps.slice(1, 1 + NOTIFY_ACTIONS.length).map((item) => item.requests.filter((request) => request.method === "POST").length);
  check(E, "G-02", "every change sent one request to the server, except the values that the page refuses, and the old page did the same", JSON.stringify(posts(old)) === JSON.stringify(posts(fresh)) && posts(fresh).filter((count) => count !== 1).length <= 4, JSON.stringify({ old: posts(old), new: posts(fresh) }));
}

// ---- bark and reset: F-12 and G-03 ------------------------------------------------------------

async function barkFlow({ page, probe, kind }) {
  const steps = [];
  const step = (name, data) => steps.push({ name, ...data });
  await openDialog(page, 600);
  probe.take();
  const fieldsAt = async () => boxesOf(await panelState(page), "bark-");
  // A change that comes while an earlier save is still out is held by the queue of the page and
  // sent with the next one. Both pages do that, but on a busy machine a slow answer would move a
  // request from one step to the next, so each step waits for the answers first.
  const saved = async () => {
    await sleep(200);
    await probe.idle();
  };
  step("with Bark off its fields are hidden", { fields: await fieldsAt() });
  await setControl(page, "bark-notification-enabled", true);
  await saved();
  step("ticking Bark shows its fields", { fields: await fieldsAt(), requests: probe.take() });
  await setControl(page, "bark-level", "critical");
  await saved();
  step("the critical level shows the volume", { fields: await fieldsAt(), requests: probe.take() });
  await setControl(page, "bark-level", "passive");
  await saved();
  step("another level hides the volume", { fields: await fieldsAt(), requests: probe.take() });
  await setControl(page, "bark-action", "url");
  await saved();
  step("the action url shows the link fields", { fields: await fieldsAt(), requests: probe.take() });
  await setControl(page, "bark-action", "none");
  await saved();
  step("the action none hides them", { fields: await fieldsAt(), requests: probe.take() });

  // The key box.
  await page.click("#bark-device-key-toggle");
  await sleep(100);
  const shown = await panelState(page);
  step("the eye button shows the key box as text", { key: shown.controls["bark-device-key"], toggle: shown.controls["bark-device-key-toggle"] });
  await page.click("#bark-device-key-toggle");
  await sleep(100);
  step("the eye button hides it again", { key: (await panelState(page)).controls["bark-device-key"] });

  // A test with no key stops before a request. A toast of an earlier save goes first.
  await toastGone(page);
  probe.take();
  await page.click("#test-bark-notification-btn");
  const empty = await toastStay(page);
  step("the test with no key says so and sends nothing", { toast: empty && empty.text, requests: probe.take() });

  // A test with a fake key goes to a port that nobody listens on, so the server answers at once.
  await setControl(page, "bark-device-key", "fakekey123");
  await setControl(page, "bark-url", "http://127.0.0.1:9/push");
  await saved();
  probe.take();
  await page.click("#test-bark-notification-btn");
  await sleep(40);
  const button = (await panelState(page)).controls["test-bark-notification-btn"];
  const answered = await toastStay(page, { appear: 12000 });
  step("the test sends the settings and shows the answer of the server", { requests: probe.take(), toast: answered && answered.text, button });

  // G-03: the reset keeps the address and the key.
  await sleep(200);
  probe.take();
  await page.click("#reset-settings-btn");
  await sleep(300);
  await probe.idle();
  step("a reset sends the defaults with the Bark address and key kept", { requests: probe.take(), local: await localSettings(page), state: await panelState(page), confirms: probe.confirms.slice() });
  await page.keyboard.press("Escape");
  await sleep(100);
  await reload(kind, page);
  probe.take();
  await openDialog(page, 700);
  step("after a reload the defaults are still there", { requests: probe.take(), local: await localSettings(page), state: await panelState(page) });
  return { steps, extra: { emptyStay: empty && empty.stay, emptyText: empty && empty.text, errorStay: answered && answered.stay, errorText: answered && answered.text } };
}

async function barkSection(E, browser) {
  const traces = await both(browser, "bark", barkFlow);
  const isReset = (name) => name.startsWith("a reset") || name.startsWith("after a reload");
  const part = (trace, wanted) => ({ ...trace, steps: trace.steps.filter((item) => wanted(item.name)) });
  compareSteps(E, "F-12", { old: part(traces.old, (name) => !isReset(name)), fresh: part(traces.fresh, (name) => !isReset(name)) });
  compareSteps(E, "G-03", { old: part(traces.old, isReset), fresh: part(traces.fresh, isReset) });
  quiet(E, "F-12", traces, { expectNone: false });
  const asked = traces.fresh.steps.find((item) => item.name.startsWith("the test sends the settings"));
  const { old: oldRun, fresh: freshRun } = traces;
  const near = (a, b, low, high) => a !== null && b !== null && a >= low && a <= high && b >= low && b <= high && Math.abs(a - b) < 250;
  check(E, "A-11", "an error toast stays about 6 s in both pages", near(oldRun.extra.errorStay, freshRun.extra.errorStay, 5500, 6900), JSON.stringify({ old: [oldRun.extra.errorStay, oldRun.extra.errorText], new: [freshRun.extra.errorStay, freshRun.extra.errorText] }));
  check(E, "A-11", "a warning toast stays about 1.8 s in both pages", near(oldRun.extra.emptyStay, freshRun.extra.emptyStay, 1500, 2400), JSON.stringify({ old: [oldRun.extra.emptyStay, oldRun.extra.emptyText], new: [freshRun.extra.emptyStay, freshRun.extra.emptyText] }));
  const posted = asked.requests.filter((request) => request.path === "/api/test-bark");
  check(E, "F-12", "the test sent one request to /api/test-bark", posted.length === 1, JSON.stringify(posted.map((item) => item.body)));
  const reset = traces.fresh.steps.find((item) => item.name.startsWith("a reset"));
  check(E, "G-03", "the reset sent the notification settings once", reset.requests.filter((request) => request.path === "/api/update-notification-config").length === 1, JSON.stringify(reset.requests.map((request) => request.path)));
  const settings = reset.local ? JSON.parse(reset.local) : {};
  check(E, "G-03", "the reset kept the Bark address and key and gave back the other defaults", settings.barkDeviceKey === "fakekey123" && settings.barkUrl === "http://127.0.0.1:9/push" && settings.enabled === true && settings.barkEnabled === false, JSON.stringify(settings));
}

// ---- status: F-01 -----------------------------------------------------------------------------

const BOARD = ["browser-support-status", "notification-permission-status", "audio-status", "notification-secure-context-status"];

// What the four rows hold. The rows for the permission and the audio depend on the notification
// manager of S8, which is a double in the Rust page until S8 lands. So only the rows that S9 owns
// the inputs of are compared as they are (the support row, which is `supported` in both pages, and
// the secure context row). The other two are compared by their shape: one icon and a text.
const boardState = (page) =>
  page.evaluate((ids) => {
    const host = (text) => String(text).replace(/\d{1,3}(?:\.\d{1,3}){3}:\d+/g, "HOST");
    const html = Object.fromEntries(ids.map((id) => [id, host(document.getElementById(id).innerHTML)]));
    const shape = (text) => ({
      icons: (text.match(/<svg class="status-icon status-icon-[a-z]+"/g) || []).length,
      hasText: text.replace(/<svg[\s\S]*?<\/svg>/g, "").trim().length > 0,
    });
    return {
      support: html["browser-support-status"],
      secure: html["notification-secure-context-status"],
      permission: shape(html["notification-permission-status"]),
      audio: shape(html["audio-status"]),
    };
  }, BOARD);

async function statusFlow({ page, probe }) {
  const steps = [];
  const step = (name, data) => steps.push({ name, ...data });
  await openDialog(page, 600);
  step("the four status rows hold the same markup where the dialog owns the inputs", await boardState(page));
  await page.keyboard.press("Escape");
  await sleep(100);
  probe.take();
  await openDialog(page, 500);
  step("opening a second time keeps the rows", await boardState(page));
  return { steps };
}

async function statusSection(E, browser) {
  const traces = await both(browser, "status", statusFlow);
  compareSteps(E, "F-01", traces);
  quiet(E, "F-01", traces);
}

// ---- reply: G-04 and G-05 ---------------------------------------------------------------------

// The reply form as the page holds it: the four boxes, the two lists and the rows that count them.
async function feedbackSnapshot(page) {
  const state = await panelState(page);
  return {
    countdown: state.controls["feedback-countdown"].value,
    mode: state.controls["feedback-resubmit-mode"].value,
    prompt: state.controls["feedback-resubmit-prompt"].value,
    suffix: state.controls["feedback-prompt-suffix"].value,
    lists: state.lists,
    counts: Object.fromEntries(["resubmit-followups-count", "resubmit-followups-badge", "resubmit-followups-empty", "suffix-presets-count", "suffix-presets-badge", "suffix-presets-empty", "resubmit-followups-add", "suffix-presets-add"].map((id) => [id, state.controls[id]])),
  };
}

async function replyFlow({ page, probe, running, kind }) {
  const steps = [];
  const step = (name, data) => steps.push({ name, ...data });
  const delays = [];
  await openDialog(page, 700);
  await openFolds(page);
  probe.take();

  // Waits until the page sends a feedback save and says how long it took from the last start of the
  // quiet time to the call of `fetch`, both read from the clock of the page. That is the 800 ms of
  // the old script plus the lateness of its timer. `null` when no save went out within `limit`.
  async function afterEdit(action, limit) {
    const from = Date.now();
    const seen = probe.requests.length;
    await page.evaluate(() => {
      window.__mark.starts.length = 0;
      window.__mark.posts.length = 0;
    });
    await action();
    let sent = false;
    while (Date.now() - from < limit) {
      if (probe.requests.slice(seen).some((request) => request.path === "/api/update-feedback-config")) {
        sent = true;
        break;
      }
      await sleep(15);
    }
    await sleep(1100);
    if (!sent) return null;
    return page.evaluate(() => {
      const start = window.__mark.starts[window.__mark.starts.length - 1];
      const post = window.__mark.posts.find((at) => at >= start);
      return start === undefined || post === undefined ? null : post - start;
    });
  }

  const snapshot = () => feedbackSnapshot(page);

  const record = async (name, action, limit = 3000) => {
    const delay = await afterEdit(action, limit);
    delays.push({ name, delay });
    step(name, { requests: probe.take(), ...(await snapshot()) });
  };

  await record("countdown 90 is saved alone", () => setControl(page, "feedback-countdown", "90"));
  await record("countdown 5000 is clamped to 3600 in the box and the body", () => setControl(page, "feedback-countdown", "5000"));
  await record("countdown 0 turns the countdown off", () => setControl(page, "feedback-countdown", "0"));
  await record("a countdown that is no number goes back and saves nothing", () => setControl(page, "feedback-countdown", "soon"), 1500);
  await record("the mode rotate is saved", () => setControl(page, "feedback-resubmit-mode", "rotate"));
  await record("typing the resubmit prompt is saved once", async () => {
    await typeInto(page, "#feedback-resubmit-prompt", "a");
    await sleep(100);
    await typeInto(page, "#feedback-resubmit-prompt", "ab");
    await sleep(100);
    await typeInto(page, "#feedback-resubmit-prompt", "again please");
  });
  await record("two boxes within 800 ms are merged into one request", async () => {
    await typeInto(page, "#feedback-prompt-suffix", "tail");
    await sleep(200);
    await setControl(page, "feedback-countdown", "45");
  });

  // The two lists.
  const followups = "#resubmit-followups-list .prompt-row";
  await record("a new followup row saves nothing", () => page.click("#resubmit-followups-add"), 1500);
  await record("a followup is typed into the first row", () => typeInto(page, `${followups}:nth-child(1) textarea`, "first followup"));
  await record("a second row is added and typed", async () => {
    await page.click("#resubmit-followups-add");
    await sleep(200);
    await typeInto(page, `${followups}:nth-child(2) textarea`, "second followup");
  });
  await record("the second row moves up", () => page.click(`${followups}:nth-child(2) .prompt-row-btn[data-action="up"]`));
  await record("the first row moves down", () => page.click(`${followups}:nth-child(1) .prompt-row-btn[data-action="down"]`));
  await record("a row is removed", () => page.click(`${followups}:nth-child(1) .prompt-row-btn[data-action="remove"]`));
  const presets = "#suffix-presets-list .prompt-row";
  const phase = `${presets}:nth-child(1) .prompt-preset-conditions > .prompt-field:nth-child(1) input`;
  const label = `${presets}:nth-child(1) .prompt-preset-conditions > .prompt-field:nth-child(2) input`;
  await record("a preset row is added and its three boxes are typed", async () => {
    await page.click("#suffix-presets-add");
    await sleep(200);
    await typeInto(page, phase, "  phase one ");
    await page.dispatchEvent(phase, "change");
    await typeInto(page, label, "Label");
    await page.dispatchEvent(label, "change");
    await typeInto(page, `${presets}:nth-child(1) textarea`, "preset suffix");
  });
  await record("the preset row is removed", () => page.click(`${presets}:nth-child(1) .prompt-row-btn[data-action="remove"]`));

  // The limit of the list.
  await page.evaluate(() => {
    for (let at = 0; at < 25; at += 1) document.getElementById("resubmit-followups-add").click();
  });
  await sleep(300);
  const limit = await panelState(page);
  step("the add button stops at 20 rows", { rows: limit.lists["resubmit-followups-list"].length, add: limit.controls["resubmit-followups-add"], count: limit.controls["resubmit-followups-count"] });
  await sleep(900);
  probe.take();

  // What a reload gives: the settings come back from the server.
  await record("before the reload a followup is typed", () => typeInto(page, `${followups}:nth-child(1) textarea`, "kept followup"));
  const before = await snapshot();
  const filed = configLines(running);
  await page.keyboard.press("Escape");
  await sleep(100);
  await reload(kind, page);
  probe.take();
  await openDialog(page, 800);
  const after = await snapshot();
  step("after a reload the reply settings come back from the server", { requests: probe.take(), ...after });

  // G-05: the reset.
  probe.take();
  await page.click("#reset-feedback-config-btn");
  await sleep(700);
  const toast = await toastState(page);
  step("the reply reset asks the server and reads again", { requests: probe.take(), toast, confirms: probe.confirms.slice(), ...(await snapshot()) });
  return { steps, extra: { delays, survived: JSON.stringify(before) === JSON.stringify(after), filed } };
}

async function replySection(E, browser) {
  const traces = await both(browser, "reply", replyFlow, { timers: true });
  const part = (trace, wanted) => ({ ...trace, steps: trace.steps.filter((item) => wanted(item.name)) });
  const isReset = (name) => name.startsWith("the reply reset");
  compareSteps(E, "G-04", { old: part(traces.old, (name) => !isReset(name)), fresh: part(traces.fresh, (name) => !isReset(name)) });
  compareSteps(E, "G-05", { old: part(traces.old, isReset), fresh: part(traces.fresh, isReset) });
  // The test types "soon" into the number box of the countdown, and the browser warns about that
  // in both pages. The two consoles must still agree.
  quiet(E, "G-04", traces, { expectNone: false });
  const first = traces.fresh.steps[0];
  check(E, "G-04", "the first save is the countdown alone", first.requests.length === 1 && first.requests[0].body === '{"frontend_countdown":90}', JSON.stringify(first.requests));
  const clamp = traces.fresh.steps[1];
  check(E, "G-04", "5000 is clamped to 3600 in the field and in the body", clamp.countdown === "3600" && clamp.requests.some((request) => request.body === '{"frontend_countdown":3600}'), JSON.stringify({ countdown: clamp.countdown, requests: clamp.requests }));
  for (const [kind, trace] of [["old", traces.old], ["new", traces.fresh]]) {
    const timed = trace.extra.delays.filter((item) => item.delay !== null);
    const slow = timed.filter((item) => item.delay < 760 || item.delay > 1150);
    check(E, "G-04", `${kind}: a save goes out about 800 ms after the last edit`, timed.length > 8 && slow.length === 0, JSON.stringify(slow.length ? slow : timed.map((item) => item.delay)));
  }
  check(E, "G-04", "the reply settings are the same after a reload in the new page when they are in the old page", traces.fresh.extra.survived || !traces.old.extra.survived, JSON.stringify({ old: traces.old.extra.survived, new: traces.fresh.extra.survived }));
  same(E, "G-04", "the config file of the server holds the same reply keys", traces.old.extra.filed, traces.fresh.extra.filed);
  const reset = traces.fresh.steps.find((item) => isReset(item.name));
  check(E, "G-05", "the reset is one POST to reset-feedback-config, and a new read if the answer has no defaults", reset.requests.filter((request) => request.path === "/api/reset-feedback-config").length === 1, JSON.stringify(reset.requests.map((request) => `${request.method} ${request.path}`)));
}

// ---- language: G-09 to G-11 and G-13 ----------------------------------------------------------

async function languageFlow({ page, probe, running }) {
  const steps = [];
  const step = (name, data) => steps.push({ name, ...data });
  await openDialog(page, 600);
  const read = async () => {
    const state = await panelState(page);
    return {
      lang: state.lang,
      dir: state.dir,
      title: await page.title(),
      select: state.controls["language-select"].value,
      configLang: await page.evaluate(() => window.AIIA_CONFIG_LANG),
      marker: await page.evaluate(() => window.__marker),
      i18n: state.i18n,
      texts: Object.fromEntries(Object.entries(state.controls).filter(([, entry]) => entry.text !== undefined).map(([key, entry]) => [key, entry.text])),
      lists: state.lists,
      rows: state.rows,
    };
  };
  step("the dialog starts in English", { state: await read() });
  for (const value of ["zh-CN", "zh-TW", "auto", "en", "zh-CN"]) {
    probe.take();
    await page.evaluate(() => {
      window.__langEvents.length = 0;
    });
    await page.selectOption("#language-select", value);
    await sleep(1100);
    step(`the language select goes to ${value}`, { requests: probe.take(), events: await page.evaluate(() => window.__langEvents.slice()), state: await read() });
  }

  // A row of a reply list, so that the rebuilt row texts are compared too.
  await openFolds(page);
  await page.click("#resubmit-followups-add");
  await sleep(200);
  await page.selectOption("#language-select", "zh-TW");
  await sleep(1100);
  step("a row of the followup list is written again in the new language", { state: await read() });
  await page.selectOption("#language-select", "en");
  await sleep(900);
  return { steps, extra: { filed: configLines(running)["web_ui.language"] } };
}

async function languageSection(E, browser) {
  const traces = await both(browser, "language", languageFlow);
  compareSteps(E, "G-09", traces);
  quiet(E, "G-09", traces);
  const switches = traces.fresh.steps.filter((item) => item.name.startsWith("the language select goes to"));
  const word = (item) => item.name.replace("the language select goes to ", "");
  check(E, "G-09", "the page is not reloaded by a switch", switches.every((item) => item.state.marker === "first load"), "");
  const langs = switches.map((item) => item.state.lang);
  check(E, "G-09", "html lang follows each switch", langs[0] === "zh-CN" && langs[1] === "zh-TW" && langs[3] === "en" && langs[4] === "zh-CN", JSON.stringify(langs));
  const requestOf = (item) => item.requests.filter((request) => request.path === "/api/update-language");
  check(E, "G-10", "each switch sends one POST /api/update-language with the chosen word", switches.every((item) => requestOf(item).length === 1 && JSON.parse(requestOf(item)[0].body).language === word(item)), JSON.stringify(switches.map((item) => requestOf(item).map((request) => request.body))));
  check(E, "G-11", "aiia:langchange fires once per switch", switches.every((item) => item.events.length === 1), JSON.stringify(switches.map((item) => item.events)));
  check(E, "G-10", "the server keeps the last language", traces.fresh.extra.filed === '"en"' && traces.old.extra.filed === '"en"', JSON.stringify({ old: traces.old.extra.filed, new: traces.fresh.extra.filed }));
}

// A switch that another switch has overtaken: the locale file of zh-TW is held back.
async function staleFlow({ page, probe, context }) {
  const steps = [];
  const step = (name, data) => steps.push({ name, ...data });
  // The locale file of zh-TW is held inside the page, in the `fetch` of both pages. A route of the
  // browser cannot do it: the old page registers a service worker, and WebKit does not route the
  // requests of a page that one controls.
  await openDialog(page, 600);
  await page.evaluate(() => {
    window.__zhHeld = 0;
    const gate = new Promise((resolve) => {
      window.__zhRelease = resolve;
    });
    const original = window.fetch.bind(window);
    window.fetch = (input, init) => {
      const url = typeof input === "string" ? input : (input && input.url) || String(input);
      if (/\/static\/locales\/zh-TW\.json/.test(url)) {
        window.__zhHeld += 1;
        return gate.then(() => original(input, init));
      }
      return original(input, init);
    };
  });
  probe.take();
  await page.evaluate(() => {
    window.__langEvents.length = 0;
  });
  await page.selectOption("#language-select", "zh-TW");
  await sleep(500);
  await page.selectOption("#language-select", "en");
  await sleep(800);
  step("en is chosen while zh-TW still loads", { requests: probe.take(), lang: await page.evaluate(() => document.documentElement.getAttribute("lang")), configLang: await page.evaluate(() => window.AIIA_CONFIG_LANG) });
  await page.evaluate(() => window.__zhRelease());
  await sleep(1200);
  step("the late locale does not win", {
    requests: probe.take(),
    lang: await page.evaluate(() => document.documentElement.getAttribute("lang")),
    configLang: await page.evaluate(() => window.AIIA_CONFIG_LANG),
    select: await page.evaluate(() => document.getElementById("language-select").value),
    events: await page.evaluate(() => window.__langEvents.slice()),
  });
  return { steps, extra: { held: await page.evaluate(() => window.__zhHeld) } };
}

async function staleSection(E, browser) {
  const traces = await both(browser, "stale", staleFlow);
  compareSteps(E, "G-10", traces, "stale: ");
  quiet(E, "G-10", traces, { label: "stale: " });
  const late = traces.fresh.steps[1];
  check(E, "G-10", "the file of zh-TW was held in both pages while en was chosen", traces.old.extra.held === 1 && traces.fresh.extra.held === 1, JSON.stringify({ old: traces.old.extra.held, new: traces.fresh.extra.held }));
  check(E, "G-10", "a stale switch is ignored: no request for zh-TW, the page stays in en", late.requests.every((request) => !request.body.includes("zh-TW")) && late.lang === "en" && late.configLang === "en", JSON.stringify(late));
}

// G-13 belongs to the language loader of S1. It is run here because the dialog hands S1 the
// language word. Each address is opened in a new page of the same context.
async function detectFlow({ page, context, url }) {
  const steps = [];
  const step = (name, data) => steps.push({ name, ...data });
  const read = (target) =>
    target.evaluate(() => ({
      lang: document.documentElement.getAttribute("lang"),
      dir: document.documentElement.getAttribute("dir"),
      title: document.title,
      configLang: window.AIIA_CONFIG_LANG,
      first: (document.querySelector("[data-i18n]") || {}).textContent,
    }));
  step("the default page", await read(page));
  for (const lang of ["zh-CN", "zh-TW", "en", "de", "auto"]) {
    const other = await context.newPage();
    trackPage(other);
    await other.goto(`${url}/?lang=${lang}`, { waitUntil: "load" });
    await sleep(1800);
    step(`the address ?lang=${lang}`, await read(other));
    await other.close();
  }
  return { steps };
}

async function detectSection(E, browser) {
  const traces = await both(browser, "detect", detectFlow);
  compareSteps(E, "G-13", traces);
}

// ---- answers that a real server does not give -------------------------------------------------
//
// Each flow here sets a canned answer for one route (see `installCanned`), does what makes the
// page ask, and notes what the page asked, which toasts it showed and what it logged. The old page
// and the Rust page get the same answer, and the notes must be the same.

const json = (status, value, extra = {}) => ({ status, body: JSON.stringify(value), ...extra });
const raw = (status, body, extra = {}) => ({ status, body, ...extra });
const broken = (message, extra = {}) => ({ throws: message, ...extra });

const setRule = (page, key, rule) =>
  page.evaluate(
    ({ key, rule }) => {
      const canned = window.__canned;
      delete canned.taken[key];
      if (rule) canned.rules[key] = rule;
      else delete canned.rules[key];
      window.sessionStorage.setItem("__canned_rules", JSON.stringify(canned.rules));
    },
    { key, rule },
  );

// Run `action`, wait until the canned answers are in and the page has been quiet, and say what
// the page asked for, which toasts it showed and what it logged. `expect` is how many canned
// requests the action must cause. A save that waits for a quiet time has not asked when the
// action returns, so the wait is for that count and not for quiet alone. With `requests: false`
// the requests of the other routes are left out: a reload sends the start-up requests of every
// slice, and those differ while the slices are not all ported.
async function observe(ctx, name, action, { expect = 0, requests = true } = {}) {
  const { page, probe, logs } = ctx;
  await page.evaluate(() => {
    window.__canned.seen.length = 0;
    window.__canned.toasts.length = 0;
  });
  const mark = logs.console.length;
  probe.take();
  await action();
  const began = Date.now();
  while (Date.now() - began < 9000) {
    const state = await page.evaluate(() => ({
      seen: window.__canned.seen.length,
      pending: window.__canned.pending,
      idle: Date.now() - window.__canned.lastAt,
    }));
    if (state.seen >= expect && state.pending <= 0 && state.idle >= 250 && probe.inflight <= 0) break;
    await sleep(40);
  }
  await sleep(250);
  const seen = await page.evaluate(() => ({ asked: window.__canned.seen.slice(), toasts: window.__canned.toasts.slice() }));
  const others = probe.take();
  return {
    name,
    expect,
    asked: seen.asked,
    toasts: seen.toasts,
    requests: requests ? others : undefined,
    console: logs.console
      .slice(mark)
      .filter((entry) => (entry.type === "error" || entry.type === "warning") && !isNotifyPrompt(entry))
      .map(consoleKey),
  };
}

// Run a flow of canned answers on both pages and compare the notes. Every step must also have
// reached its route, or the check would pass with nothing tried.
async function faultsRun(E, browser, { tag, row, flow, setup = {} }) {
  const traces = await both(browser, tag, flow, { canned: true, ...setup });
  compareSteps(E, row, traces, `${tag}: `);
  quiet(E, row, traces, { label: `${tag}: `, expectNone: false });
  const missed = (trace) => trace.steps.filter((step) => step.expect > 0 && step.asked.length < step.expect).map((step) => step.name);
  check(E, row, `${tag}: every step reached the route that it had an answer for, in both pages`, missed(traces.old).length === 0 && missed(traces.fresh).length === 0, JSON.stringify({ old: missed(traces.old), new: missed(traces.fresh) }));
  return traces;
}

// The answers that a route can give: the good one, the ones with a status that says no, the ones
// that are not JSON, an empty one, a JSON null and a call that fails before an answer.
const NOTIFY_POST = "POST /api/update-notification-config";
const NOTIFY_ANSWERS = [
  ["a success", json(200, { status: "success" })],
  ["a success that the file did not take", json(200, { status: "success", persisted: false })],
  ["a success that says persisted", json(200, { status: "success", persisted: true })],
  ["an error answer with a message", json(200, { status: "error", message: "nope" })],
  ["an error status with a message", json(500, { status: "error", message: "broken" })],
  ["an error status that is not JSON", raw(500, "<html>boom</html>")],
  ["a success status that is not JSON", raw(200, "ok")],
  ["an empty body", raw(200, "")],
  ["a JSON null", raw(200, "null")],
  ["a status that is not success", json(200, { status: "pending" })],
  ["a network failure", broken("offline")],
];

async function faultsNotifyFlow(ctx) {
  const { page } = ctx;
  const steps = [];
  await openDialog(page, 700);
  let on = false;
  const flip = async () => {
    on = !on;
    await setControl(page, "sound-mute", on);
  };
  for (const [name, rule] of NOTIFY_ANSWERS) {
    await setRule(page, NOTIFY_POST, rule);
    steps.push(await observe(ctx, `the save gets ${name}`, flip, { expect: 1 }));
  }
  // A change that comes while a save is out waits for it and goes with the next one. The last
  // answer of the two is the one that the person hears about.
  const twoChanges = async () => {
    await flip();
    await sleep(120);
    await setControl(page, "mobile-vibrate", on);
  };
  await setRule(page, NOTIFY_POST, { sequence: [json(500, { status: "error", message: "first" }, { delay: 500 }), json(200, { status: "success" })] });
  steps.push(await observe(ctx, "a failed save and a good one behind it", twoChanges, { expect: 2 }));
  await setRule(page, NOTIFY_POST, { sequence: [json(200, { status: "success" }, { delay: 500 }), json(500, { status: "error", message: "second" })] });
  steps.push(await observe(ctx, "a good save and a failed one behind it", twoChanges, { expect: 2 }));
  return { steps };
}

const LANGUAGE_POST = "POST /api/update-language";
const LANGUAGE_ANSWERS = [
  ["zh-CN", "an error status", json(500, { status: "error" })],
  ["zh-TW", "a network failure", broken("offline")],
  ["en", "a success that the file did not take", json(200, { status: "success", persisted: false })],
  ["zh-CN", "a success status that is not JSON", raw(200, "ok")],
  ["en", "a success", json(200, { status: "success" })],
  ["zh-TW", "a JSON null", raw(200, "null")],
  ["en", "a success that says persisted", json(200, { status: "success", persisted: true })],
];

async function faultsLanguageFlow(ctx) {
  const { page } = ctx;
  const steps = [];
  await openDialog(page, 700);
  for (const [lang, name, rule] of LANGUAGE_ANSWERS) {
    await setRule(page, LANGUAGE_POST, rule);
    const step = await observe(ctx, `the switch to ${lang} gets ${name}`, () => page.selectOption("#language-select", lang), { expect: 1 });
    steps.push({
      ...step,
      lang: await page.evaluate(() => document.documentElement.getAttribute("lang")),
      configLang: await page.evaluate(() => window.AIIA_CONFIG_LANG),
      select: await page.evaluate(() => document.getElementById("language-select").value),
    });
  }
  return { steps };
}

const FEEDBACK_POST = "POST /api/update-feedback-config";
const FEEDBACK_RESET_POST = "POST /api/reset-feedback-config";
const FEEDBACK_SAVES = [
  ["a success", json(200, { status: "success" })],
  ["a success that the file did not take", json(200, { status: "success", persisted: false })],
  ["an error answer with a message", json(200, { status: "error", message: "too long" })],
  ["an error answer without a message", json(200, { status: "error" })],
  ["an error status with a message", json(400, { status: "error", message: "bad value" })],
  ["an error status that is not JSON", raw(500, "boom")],
  ["a success status that is not JSON", raw(200, "ok")],
  ["a JSON null", raw(200, "null")],
  ["a network failure", broken("offline")],
];
const FEEDBACK_DEFAULTS = {
  frontend_countdown: 111,
  resubmit_prompt: "again",
  prompt_suffix: "tail",
  resubmit_followups: ["a", "b"],
  resubmit_mode: "rotate",
  prompt_suffix_presets: [{ phase: "x", label: "y", suffix: "z" }],
};
const FEEDBACK_RESETS = [
  ["defaults in the answer", json(200, { status: "success", defaults: FEEDBACK_DEFAULTS })],
  ["a part of the defaults", json(200, { status: "success", defaults: { frontend_countdown: 99 } })],
  ["defaults that are no object", json(200, { status: "success", defaults: "none" })],
  ["no defaults, so the page reads again", json(200, { status: "success" })],
  ["defaults that the file did not take", json(200, { status: "success", persisted: false, defaults: { frontend_countdown: 50 } })],
  ["an error answer with a message", json(200, { status: "error", message: "locked" })],
  ["an error status", json(500, { status: "error" })],
  ["an error status that is not JSON", raw(500, "boom")],
  ["a success status that is not JSON", raw(200, "ok")],
  ["a JSON null", raw(200, "null")],
  ["a network failure", broken("offline")],
];

async function faultsReplyFlow(ctx) {
  const { page } = ctx;
  const steps = [];
  await openDialog(page, 700);
  await openFolds(page);
  let countdown = 100;
  const edit = async () => {
    countdown += 1;
    await setControl(page, "feedback-countdown", String(countdown));
  };
  const note = async (step) => steps.push({ ...step, ...(await feedbackSnapshot(page)) });
  for (const [name, rule] of FEEDBACK_SAVES) {
    await setRule(page, FEEDBACK_POST, rule);
    await note(await observe(ctx, `the reply save gets ${name}`, edit, { expect: 1 }));
  }
  // The second edit comes while the first save is out, so it goes after it. The first answer is
  // slow enough that the quiet time of the second edit ends before it.
  const twoEdits = async () => {
    await edit();
    await sleep(1000);
    await edit();
  };
  await setRule(page, FEEDBACK_POST, { sequence: [json(500, { status: "error", message: "first failed" }, { delay: 1800 }), json(200, { status: "success" })] });
  await note(await observe(ctx, "a failed reply save and a good one behind it", twoEdits, { expect: 2 }));
  await setRule(page, FEEDBACK_POST, { sequence: [json(200, { status: "success" }, { delay: 1800 }), json(500, { status: "error", message: "second failed" })] });
  await note(await observe(ctx, "a good reply save and a failed one behind it", twoEdits, { expect: 2 }));
  for (const [name, rule] of FEEDBACK_RESETS) {
    await setRule(page, FEEDBACK_RESET_POST, rule);
    const step = await observe(ctx, `the reply reset gets ${name}`, () => page.click("#reset-feedback-config-btn"), { expect: 1 });
    await note({ ...step, confirms: ctx.probe.confirms.length });
  }
  return { steps };
}

const BARK_POST = "POST /api/test-bark";
const BARK_ANSWERS = [
  ["a success", json(200, { status: "success", message: "Bark sent" })],
  ["a success without a message", json(200, { status: "success" })],
  ["an error answer with a message", json(200, { status: "error", message: "bad key" })],
  ["an error answer without a message", json(200, { status: "error" })],
  ["an error status with a message", json(400, { status: "error", message: "refused" })],
  ["an error status that is not JSON", raw(502, "<html>bad gateway</html>")],
  ["a success status that is not JSON", raw(200, "fine")],
  ["a network failure", broken("offline")],
  ["a JSON null", raw(200, "null")],
];

async function faultsBarkFlow(ctx) {
  const { page, probe } = ctx;
  const steps = [];
  await openDialog(page, 700);
  await setControl(page, "bark-notification-enabled", true);
  await setControl(page, "bark-device-key", "abc123key");
  await sleep(300);
  await probe.idle();
  // A null answer is read as `null.status`, and each engine words that error in its own way. The
  // Rust page words it as Chrome does, so the case runs in Chromium only.
  const wanted = probe.engine !== "chromium" ? BARK_ANSWERS.filter(([name]) => name !== "a JSON null") : BARK_ANSWERS;
  for (const [name, rule] of wanted) {
    await setRule(page, BARK_POST, rule);
    steps.push(await observe(ctx, `the test gets ${name}`, () => page.click("#test-bark-notification-btn"), { expect: 1 }));
  }
  return { steps };
}

const INFO_GET = "GET /api/system/open-config-file/info";
const OPEN_POST = "POST /api/system/open-config-file";
const EDITOR_FOUND = { success: true, editor: "Cursor", editor_available: true, system_fallback_available: false };
const INFO_ANSWERS = [
  ["a 403", json(403, { success: false })],
  ["a 500", json(500, { success: false })],
  ["success false", json(200, { success: false })],
  ["a JSON null", raw(200, "null")],
  ["a body that is not JSON", raw(200, "ok")],
  ["a network failure", broken("offline")],
  ["no editor and no fallback", json(200, { success: true, editor_available: false, system_fallback_available: false })],
  ["no editor and a fallback", json(200, { success: true, editor_available: false, system_fallback_available: true })],
  ["an editor", json(200, EDITOR_FOUND)],
  ["an editor with no name", json(200, { success: true, editor_available: true })],
  ["a name with no editor", json(200, { success: true, editor: "Zed", editor_available: false, system_fallback_available: true })],
];
const OPEN_ANSWERS = [
  ["a success with an editor and a path", json(200, { success: true, path: "/tmp/x/config.toml", editor: "Cursor" })],
  ["a success with nothing else", json(200, { success: true })],
  ["a success with another editor and path", json(200, { success: true, path: "/tmp/other.toml", editor: "Zed" })],
  ["an error with a message", json(500, { success: false, error: "no editor" })],
  ["an error with no message", json(500, { success: false })],
  ["success false with a status 200", json(200, { success: false, error: "denied" })],
  ["a 403 that is not JSON", raw(403, "forbidden")],
  ["a 200 that is not JSON", raw(200, "ok")],
  ["a JSON null", raw(200, "null")],
  ["a network failure", broken("offline")],
];

const openState = (page) =>
  page.evaluate(() => {
    const button = document.getElementById("open-config-file-btn");
    const status = document.getElementById("open-config-file-status");
    const box = document.getElementById("config-file-path");
    // The state folder is `<work>/<tag>-<engine>-old` for one page and `...-new` for the other. The
    // folder above it depends on where the run started, so the pattern takes any parent.
    const host = (text) =>
      String(text)
        .replace(/\d{1,3}(?:\.\d{1,3}){3}:\d+/g, "HOST")
        .replace(/\/[^ "'<>]*\/[a-z0-9-]+-(?:old|new)\/(?:oracle|rust)-state\//g, "/WORK/");
    return {
      disabled: button.disabled,
      ariaDisabled: button.getAttribute("aria-disabled"),
      title: button.title,
      status: status ? { text: host(status.textContent), cls: status.className } : null,
      path: box ? { value: host(box.value), i18n: box.hasAttribute("data-i18n-value") } : null,
    };
  });

async function faultsOpenFlow(ctx) {
  const { page, kind } = ctx;
  const steps = [];
  await openDialog(page, 600);
  // The check of the editor runs when the dialog starts, so each answer needs a new page.
  const reopen = async () => {
    await reload(kind, page);
    await openDialog(page, 500);
  };
  for (const [name, rule] of INFO_ANSWERS) {
    await setRule(page, INFO_GET, rule);
    const step = await observe(ctx, `the editor check gets ${name}`, reopen, { expect: 1, requests: false });
    steps.push({ ...step, state: await openState(page) });
  }
  await setRule(page, INFO_GET, json(200, EDITOR_FOUND));
  await observe(ctx, "an editor is found", reopen, { expect: 1, requests: false });
  for (const [name, rule] of OPEN_ANSWERS) {
    await setRule(page, OPEN_POST, rule);
    const step = await observe(ctx, `the open button gets ${name}`, () => page.click("#open-config-file-btn"), { expect: 1 });
    steps.push({ ...step, state: await openState(page) });
  }
  // A new language asks for the check again, through the same code as the first time.
  await setRule(page, INFO_GET, json(200, { success: true, editor_available: false, system_fallback_available: true }));
  steps.push({ ...(await observe(ctx, "a language switch asks the editor check again", () => page.selectOption("#language-select", "zh-CN"), { expect: 1 })), state: await openState(page) });
  return { steps };
}

const BASE_GET = "GET /api/system/network-base-url-status";
const LOOPBACK_WITH_LAN = { success: true, is_loopback: true, effective_base_url: "http://127.0.0.1:8080", suggested_lan_base_url: "http://192.168.1.5:8080", recommendation: "warn" };
const BASE_ANSWERS = [
  ["ok", json(200, { success: true, is_loopback: false, effective_base_url: "http://192.168.1.5:8080", suggested_lan_base_url: "", recommendation: "ok" })],
  ["no recommendation", json(200, { success: true, effective_base_url: "http://host:1" })],
  ["a loopback address and a LAN address", json(200, LOOPBACK_WITH_LAN)],
  ["a loopback address and no LAN address", json(200, { success: true, is_loopback: true, effective_base_url: "http://127.0.0.1:8080", suggested_lan_base_url: "", recommendation: "warn" })],
  ["no address to reach", json(200, { success: true, is_loopback: false, effective_base_url: "", suggested_lan_base_url: "", recommendation: "warn" })],
  ["another address and a LAN address", json(200, { success: true, is_loopback: false, effective_base_url: "http://example.com", suggested_lan_base_url: "http://10.0.0.2:8080", recommendation: "warn" })],
  ["success false", json(200, { success: false })],
  ["a 500", json(500, { success: false })],
  ["a JSON null", raw(200, "null")],
  ["a body that is not JSON", raw(200, "ok")],
  ["a network failure", broken("offline")],
];

// The first status comes from the real server and names its address and port, which differ
// between two servers, so an address with a port is written as HOST.
const baseState = (page) =>
  page.evaluate(() => {
    const host = (text) => String(text).replace(/\d{1,3}(?:\.\d{1,3}){3}:\d+/g, "HOST");
    const item = document.getElementById("bark-base-url-status-item");
    const copy = document.getElementById("bark-base-url-copy-btn");
    return {
      hidden: item.hidden,
      cls: item.className,
      message: host(document.getElementById("bark-base-url-status-message").textContent),
      suggestion: host(document.getElementById("bark-base-url-status-suggestion").textContent),
      copy: copy ? { hidden: copy.hidden, title: host(copy.title), lan: host(copy.dataset.lanUrl || ""), label: copy.textContent.replace(/\s+/g, " ").trim() } : null,
    };
  });

const recheck = (page) => page.evaluate(() => document.getElementById("bark-base-url-recheck-btn").click());

async function faultsBaseFlow(ctx) {
  const { page } = ctx;
  const steps = [];
  await openDialog(page, 700);
  await setControl(page, "bark-notification-enabled", true);
  // The address status sits with the link fields, which show when a tap opens a link. The copy
  // button is clicked for real below, and a button inside a closed fold is not visible either.
  await setControl(page, "bark-action", "url");
  await page.evaluate(() => {
    for (const details of document.querySelectorAll("#settings-panel details")) details.open = true;
  });
  await sleep(300);
  await ctx.probe.idle();
  for (const [name, rule] of BASE_ANSWERS) {
    await setRule(page, BASE_GET, rule);
    const step = await observe(ctx, `the address check gets ${name}`, () => recheck(page), { expect: 1 });
    steps.push({ ...step, state: await baseState(page) });
  }
  // The copy button. The label goes back 1.5 s after the last click, and a second click within that
  // time starts the count again. Both clicks are real ones: WebKit lets a clipboard write through
  // only inside a user gesture, and the gesture of a script call runs out after about a second.
  // Before the second click both ways of copying are made to fail, so that the label of a failure
  // is seen in every engine and not only where the browser refuses.
  await setRule(page, BASE_GET, json(200, LOOPBACK_WITH_LAN));
  await observe(ctx, "the address check offers a LAN address", () => recheck(page), { expect: 1 });
  const label = () => page.evaluate(() => document.querySelector("#bark-base-url-copy-btn span").textContent);
  const copied = { before: await label() };
  await page.click("#bark-base-url-copy-btn");
  await sleep(300);
  copied.afterFirst = await label();
  await page.evaluate(() => {
    navigator.clipboard.writeText = () => Promise.reject(new Error("refused"));
    document.execCommand = () => false;
  });
  await sleep(500);
  await page.click("#bark-base-url-copy-btn");
  await sleep(900);
  copied.afterSecond = await label();
  await sleep(1000);
  copied.reverted = await label();
  steps.push({ name: "the copy button says what happened and goes back", copied });
  return { steps };
}

const NOTIFY_GET = "GET /api/get-notification-config";
const FEEDBACK_GET = "GET /api/get-feedback-prompts";
const NOTIFY_FULL = {
  enabled: false,
  web_enabled: false,
  auto_request_permission: false,
  sound_enabled: false,
  sound_mute: true,
  sound_volume: 35,
  mobile_optimized: false,
  mobile_vibrate: false,
  bark_enabled: true,
  bark_url: "  ",
  bark_device_key: "dev-key",
  bark_icon: "https://i.example/icon.png",
  bark_action: "url",
  bark_url_template: "{base_url}/{id}",
  bark_level: " Critical ",
  bark_volume: "12",
  bark_sound: "bad sound!",
  bark_call: "yes",
  bark_group: "  a   b  ",
  bark_is_archive: "ALWAYS",
  bark_ttl: "3600.9",
  bark_subtitle: "sub",
  bark_image: "ftp://x",
  bark_markdown: 1,
  bark_retract: "off",
};
const NOTIFY_READS = [
  ["a full config with odd values", json(200, { status: "success", config: NOTIFY_FULL })],
  ["an empty config", json(200, { status: "success", config: {} })],
  ["a config of nulls", json(200, { status: "success", config: Object.fromEntries(Object.keys(NOTIFY_FULL).map((key) => [key, null])) })],
  ["a status that is not success", json(200, { status: "error", config: NOTIFY_FULL })],
  ["no config", json(200, { status: "success" })],
  ["a 500", json(500, { status: "error" })],
  ["a body that is not JSON", raw(200, "ok")],
  ["a JSON null", raw(200, "null")],
  ["a network failure", broken("offline")],
];
// The scalars have the types that a server sends. A text where a number belongs (`"7"`) stays a
// text in the old page and is the default in the Rust page. No server sends that, and the port
// names it as a difference (`settings_rules/mod.rs`).
const FEEDBACK_ODD = {
  frontend_countdown: 7,
  resubmit_prompt: "five",
  prompt_suffix: null,
  resubmit_followups: ["first", "  ", 3, "second\nline"],
  resubmit_mode: " ROTATE ",
  prompt_suffix_presets: [{ phase: " p ", label: "L", suffix: "s" }, {}, "x", { suffix: "only" }],
};
const FEEDBACK_READS = [
  ["a config with odd values", json(200, { status: "success", config: FEEDBACK_ODD })],
  ["lists given as a text and an object", json(200, { status: "success", config: { resubmit_followups: "one sentence", prompt_suffix_presets: { phase: "x", label: "y", suffix: "z" } } })],
  ["more rows than the limit", json(200, { status: "success", config: { resubmit_followups: Array.from({ length: 25 }, (_, at) => `row ${at}`), prompt_suffix_presets: Array.from({ length: 25 }, (_, at) => ({ suffix: `s${at}` })) } })],
  ["an empty config", json(200, { status: "success", config: {} })],
  ["no config", json(200, { status: "success" })],
  ["a status that is not success", json(200, { status: "error", config: FEEDBACK_ODD })],
  ["a 500", json(500, { status: "error" })],
  ["a body that is not JSON", raw(200, "ok")],
  ["a JSON null", raw(200, "null")],
  ["a network failure", broken("offline")],
];

const formOf = async (page) => {
  const state = await panelState(page);
  return { controls: state.controls, lists: state.lists };
};

async function faultsLoadFlow(ctx) {
  const { page, probe } = ctx;
  const steps = [];
  await openDialog(page, 700);
  await openFolds(page);
  // A saved copy in the browser, for the answers that make the page fall back to it.
  await setControl(page, "sound-mute", true);
  await setControl(page, "bark-group", "stored group");
  await sleep(300);
  await probe.idle();
  const reopen = async () => {
    await page.keyboard.press("Escape");
    await sleep(120);
    await openDialog(page, 100);
  };
  for (const [name, rule] of NOTIFY_READS) {
    await setRule(page, NOTIFY_GET, rule);
    const step = await observe(ctx, `the settings read gets ${name}`, reopen, { expect: 1 });
    steps.push({ ...step, local: await localSettings(page), ...(await formOf(page)) });
  }
  // A saved copy that cannot be read. The old script reads it whenever the server gave no settings,
  // so a refusal with a good status counts as much as a failed call.
  await page.evaluate(() => window.localStorage.setItem("ai-intervention-agent-settings", "{broken"));
  for (const [name, rule] of [["a 500", json(500, { status: "error" })], ["a refusal with a status 200", json(200, { status: "error", message: "no" })]]) {
    await setRule(page, NOTIFY_GET, rule);
    steps.push({ ...(await observe(ctx, `the settings read gets ${name} and the saved copy is broken`, reopen, { expect: 1 })), ...(await formOf(page)) });
  }
  await setRule(page, NOTIFY_GET, null);
  for (const [name, rule] of FEEDBACK_READS) {
    await setRule(page, FEEDBACK_GET, rule);
    const step = await observe(ctx, `the reply read gets ${name}`, reopen, { expect: 1 });
    steps.push({ ...step, ...(await feedbackSnapshot(page)) });
  }
  return { steps };
}

const faultsNotifySection = (E, browser) => faultsRun(E, browser, { tag: "faults-notify", row: "G-02", flow: faultsNotifyFlow });
const faultsLanguageSection = (E, browser) => faultsRun(E, browser, { tag: "faults-language", row: "G-10", flow: faultsLanguageFlow });
const faultsReplySection = (E, browser) => faultsRun(E, browser, { tag: "faults-reply", row: "G-04", flow: faultsReplyFlow });
const faultsBarkSection = (E, browser) => faultsRun(E, browser, { tag: "faults-bark", row: "F-12", flow: faultsBarkFlow });
const faultsOpenSection = (E, browser) => faultsRun(E, browser, { tag: "faults-open", row: "S9-open", flow: faultsOpenFlow });
const faultsLoadSection = (E, browser) => faultsRun(E, browser, { tag: "faults-load", row: "G-02", flow: faultsLoadFlow });

async function faultsBaseSection(E, browser) {
  // The copy button needs the permission of the clipboard in Chromium. WebKit has no such name.
  const context = (engine) => (engine === "chromium" ? { permissions: ["clipboard-read", "clipboard-write"] } : {});
  await faultsRun(E, browser, { tag: "faults-base", row: "S9-base", flow: faultsBaseFlow, setup: { context } });
}

// ---- layout: K-01 -----------------------------------------------------------------------------

// The pixels of two PNGs that differ by more than 48 in any channel, counted in a blank page.
async function pixelDiff(page, a, b) {
  return page.evaluate(
    async ({ a, b }) => {
      const decode = async (base64) => {
        const bytes = Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
        const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
        const canvas = document.createElement("canvas");
        canvas.width = bitmap.width;
        canvas.height = bitmap.height;
        const context = canvas.getContext("2d");
        context.drawImage(bitmap, 0, 0);
        return { width: bitmap.width, height: bitmap.height, data: context.getImageData(0, 0, bitmap.width, bitmap.height).data };
      };
      const [left, right] = [await decode(a), await decode(b)];
      if (left.width !== right.width || left.height !== right.height) {
        return { sameSize: false, left: [left.width, left.height], right: [right.width, right.height] };
      }
      let over = 0;
      const box = [left.width, left.height, -1, -1];
      for (let i = 0; i < left.data.length; i += 4) {
        const worst = Math.max(
          Math.abs(left.data[i] - right.data[i]),
          Math.abs(left.data[i + 1] - right.data[i + 1]),
          Math.abs(left.data[i + 2] - right.data[i + 2]),
          Math.abs(left.data[i + 3] - right.data[i + 3]),
        );
        if (worst > 48) {
          over += 1;
          const at = i / 4;
          const x = at % left.width;
          const y = Math.floor(at / left.width);
          box[0] = Math.min(box[0], x);
          box[1] = Math.min(box[1], y);
          box[2] = Math.max(box[2], x);
          box[3] = Math.max(box[3], y);
        }
      }
      return { sameSize: true, pixels: left.width * left.height, over, box: over ? box : null };
    },
    { a, b },
  );
}

// The dialog as a person sees it, one view for each page of its scroll. With `expanded` the folds
// are open, Bark is on with its options, a row is in each list and the address status shows a
// warning with the copy button. The path of the config file and that status are fixed, because
// they differ between two servers.
const layoutFlow = (expanded) => async (ctx) => {
  const { page, probe } = ctx;
  const steps = [];
  await openDialog(page, 900);
  // The path of the config file holds the name of the work folder, which differs between the two
  // runs, so both pages show the same text. The engines cut a long path at different places.
  await page.evaluate(() => {
    document.getElementById("config-file-path").value = "/fixed/config.toml";
  });
  if (expanded) {
    await setControl(page, "bark-notification-enabled", true);
    await setControl(page, "bark-action", "url");
    await setControl(page, "bark-level", "critical");
    await sleep(300);
    await probe.idle();
    await setRule(page, BASE_GET, json(200, LOOPBACK_WITH_LAN));
    await page.evaluate(() => {
      for (const details of document.querySelectorAll("#settings-panel details")) {
        if (details.id !== "notify-check-fold" && details.id !== "shortcuts-fold") details.open = true;
      }
      document.getElementById("bark-base-url-recheck-btn").click();
    });
    await page.click("#resubmit-followups-add");
    await page.click("#suffix-presets-add");
    await sleep(600);
    await probe.idle();
  }
  await page.evaluate(() => {
    if (document.activeElement && document.activeElement.blur) document.activeElement.blur();
  });
  // The pointer rests where the last click was, and a scroll moves a control under it. Firefox
  // applies the hover of that control a little later in one page than in the other, so the pointer
  // goes to the corner, where no control has a hover.
  await page.mouse.move(0, 0);
  await sleep(300);
  const plan = await page.evaluate(() => {
    const content = document.querySelector("#settings-panel .settings-content");
    const scroller = [document.querySelector("#settings-panel .settings-body"), content].find((el) => el && el.scrollHeight > el.clientHeight + 1 && ["auto", "scroll"].includes(getComputedStyle(el).overflowY));
    const rect = content.getBoundingClientRect();
    return {
      rect: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
      total: scroller ? scroller.scrollHeight : 0,
      view: scroller ? scroller.clientHeight : 0,
    };
  });
  const views = plan.view > 0 ? Math.ceil(plan.total / plan.view) : 1;
  for (let at = 0; at < views; at += 1) {
    await page.evaluate((top) => {
      const content = document.querySelector("#settings-panel .settings-content");
      const scroller = [document.querySelector("#settings-panel .settings-body"), content].find((el) => el && el.scrollHeight > el.clientHeight + 1 && ["auto", "scroll"].includes(getComputedStyle(el).overflowY));
      if (scroller) scroller.scrollTop = top;
    }, at * plan.view);
    await sleep(150);
    const shot = await page.screenshot({ clip: plan.rect, animations: "disabled" });
    // The element under the pointer, innermost first. It tells a hover apart from a difference of the pages.
    const hover = await page.evaluate(() => {
      const list = document.querySelectorAll(":hover");
      const last = list[list.length - 1];
      return last ? (last.id ? `#${last.id}` : last.tagName.toLowerCase()) : null;
    });
    steps.push({ name: `view ${at + 1}`, shot: shot.toString("base64"), hover });
  }
  return { steps, extra: { views, rect: plan.rect } };
};

const LAYOUTS = [
  { name: "desktop light", viewport: { width: 1280, height: 900 }, colorScheme: "light" },
  { name: "desktop dark", viewport: { width: 1280, height: 900 }, colorScheme: "dark" },
  { name: "mobile light", viewport: { width: 390, height: 844 }, colorScheme: "light" },
  { name: "mobile dark", viewport: { width: 390, height: 844 }, colorScheme: "dark" },
];

async function layoutSection(E, browser) {
  const blankContext = await browser.newContext();
  const blank = await blankContext.newPage();
  try {
    for (const layout of LAYOUTS) {
      for (const expanded of [false, true]) {
        const label = `${layout.name}, ${expanded ? "folds open and Bark on" : "as it opens"}`;
        const tag = `layout-${layout.name.replace(" ", "-")}-${expanded ? "open" : "closed"}`;
        const setup = { viewport: layout.viewport, context: { colorScheme: layout.colorScheme }, canned: expanded };
        const traces = await both(browser, tag, layoutFlow(expanded), setup);
        const left = traces.old.steps;
        const right = traces.fresh.steps;
        same(E, "K-01", `${label}: both pages scroll through the dialog in as many views, of the same size`, { views: traces.old.extra.views, rect: traces.old.extra.rect }, { views: traces.fresh.extra.views, rect: traces.fresh.extra.rect });
        for (let at = 0; at < Math.min(left.length, right.length); at += 1) {
          const diff = await pixelDiff(blank, left[at].shot, right[at].shot);
          const ratio = diff.sameSize ? diff.over / diff.pixels : 1;
          const pass = diff.sameSize && ratio <= 0.001;
          // A failing pair is kept next to the report, to look at where the pages differ.
          if (!pass) {
            for (const [kind, step] of [["old", left[at]], ["new", right[at]]]) {
              fs.writeFileSync(path.join(WORK, `${tag}-${E}-view${at + 1}-${kind}.png`), Buffer.from(step.shot, "base64"));
            }
          }
          check(E, "K-01", `${label}, view ${at + 1} of ${left.length}: the screenshots match, at most 0.1% of the pixels differ by more than 48`, pass, JSON.stringify(pass ? diff : { ...diff, hover: [left[at].hover, right[at].hover] }));
        }
        quiet(E, "K-01", traces, { label: `${label}: `, expectNone: false });
      }
    }
  } finally {
    await blankContext.close();
  }
}

const SECTIONS = {
  dialog: dialogSection,
  notify: notifySection,
  bark: barkSection,
  status: statusSection,
  reply: replySection,
  language: languageSection,
  stale: staleSection,
  detect: detectSection,
  "faults-load": faultsLoadSection,
  "faults-notify": faultsNotifySection,
  "faults-reply": faultsReplySection,
  "faults-language": faultsLanguageSection,
  "faults-bark": faultsBarkSection,
  "faults-open": faultsOpenSection,
  "faults-base": faultsBaseSection,
  layout: layoutSection,
};

// `--only faults` runs every section whose name starts with `faults-`.
const wanted = (name) => !ONLY || ONLY.split(",").some((word) => name === word || name.startsWith(`${word}-`));

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  for (const engine of ENGINES) {
    const browser = await playwright[engine].launch();
    try {
      for (const [name, run] of Object.entries(SECTIONS)) {
        if (!wanted(name)) continue;
        try {
          await run(engine, browser);
        } catch (error) {
          const first = String((error && error.stack) || error).split("\n").slice(0, 14).join(" | ");
          check(engine, `S9-${name}`, `the section ${name} ran to its end`, false, first);
        }
      }
    } finally {
      await browser.close();
    }
  }
  const failed = results.filter((item) => !item.pass);
  fs.writeFileSync(OUT, JSON.stringify({ version: VERSION, results }, null, 2));
  console.log(`\n${results.length - failed.length} of ${results.length} checks pass. Report: ${OUT}`);
  if (failed.length) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
