#!/usr/bin/env node
// Browser check of the page tests that slice gap-page-c locks, in Chromium and WebKit.
//
// The Python tests of the slice read the old scripts, or run them in node. The Rust page has no
// script to read, so a host test drives the settings manager with fakes. This script is the part
// that needs a real engine: the events of a slider, the value of a select box after a reload, the
// header that the browser sends and the nodes that the page keeps.
//
// For each flow it starts the Python oracle and a proxy in front of it (`tools/ui-dev/lib.mjs`),
// twice: one run for the old page and one for the Rust page. Both start from an empty home. The
// two pages are driven with the same steps and the two traces must be equal step by step. Some
// checks also read the trace of the Rust page alone, for what the Python tests demand.
//
// Rows (the id is in the notes of `judgments.d/gap-page-c.tsv`):
//   PC-r1039  the number beside the volume slider follows `input`, and `change` stores and sends.
//   PC-r1018  the language box shows the saved preference after a switch and after a reload.
//   PC-r987   the requests of the page carry `Accept-Language` with the language on screen.
//   PC-bug6   the config path box keeps the real path when the language changes.
//   PC-r885   the rows of the two reply lists keep their nodes and their typed text across a
//             language switch.
//   PC-r709   the description, the feedback box and the connection light keep what the page
//             wrote into them when the language changes.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
//   - For the section `language`: `cargo build -p ai-intervention-agent` after the build of the
//     page, so that the binary holds the build. The Rust server renders the page in the saved
//     language, which a reload needs.
//
// Usage:
//   node tools/browser/g_page_c.mjs [--engine chromium|webkit] [--only NAME,...] [--out FILE]
//                                   [--server oracle|rust]
// Sections: volume, language, path, rows, dynamic.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { loadPlaywright, openPage, skipWithoutOracle, sleep, startRust, startSite, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-gap-page-c-browser";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const ONLY = option("only", "");
const OUT = option("out", path.join(WORK, "report.json"));
// `oracle`: the Rust page behind the proxy of the oracle. `rust`: the Rust page served by the Rust
// server (build it first). The language section always uses the Rust server.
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

// Empty a work folder, which must lie in a temporary directory.
function cleanFolder(folder) {
  const full = path.resolve(folder);
  if (!full.startsWith("/private/tmp/") && !full.startsWith(`${os.tmpdir()}/`)) {
    throw new Error(`the work folder ${full} is not in a temporary directory`);
  }
  fs.rmSync(full, { recursive: true, force: true });
  fs.mkdirSync(full, { recursive: true });
}

// The two runs have their own server port and their own work folder.
const host = (text) =>
  String(text)
    .replace(/\d{1,3}(?:\.\d{1,3}){3}:\d+/g, "HOST")
    .replace(/\/private\/tmp\/[^"'<>\s]*?\/[a-z0-9-]+-(?:old|new)\/(?:oracle|rust)-state\//g, "/WORK/");

// The old page asks for the permission to notify when a setting changes, and WebKit logs an error
// for a request that has no user gesture. That belongs to the notification manager, so the line
// is left out of both pages.
const isNotifyPrompt = (entry) => /^Notification prompting can only be done from a user gesture/.test(entry.text);
const noise = (logs) => logs.console.filter((entry) => ["error", "warning"].includes(entry.type) && !isNotifyPrompt(entry));

// What the console said at the level of a warning or an error, as a key: the level and the first
// string. The text of an HTTP status that the browser prints differs in case between the oracle
// and the proxy, so the text is compared in lower case.
function consoleKey(entry) {
  const text = entry.text.replace(/\d{1,3}(?:\.\d{1,3}){3}:\d+/g, "HOST").toLowerCase();
  const cut = text.indexOf(": ");
  return `${entry.type}: ${cut >= 0 && !text.startsWith("failed to load resource") ? text.slice(0, cut) : text}`;
}

// Runs before every script of every page of a context.
function installHelpers() {
  window.__marker = "first load";
}

// ---- the two pages ---------------------------------------------------------------------------

async function openOld(context, url) {
  const page = await context.newPage();
  const logs = { console: [], errors: [] };
  page.on("console", (message) => logs.console.push({ type: message.type(), text: message.text() }));
  page.on("pageerror", (error) => logs.errors.push(String(error)));
  for (let attempt = 0; attempt < 6; attempt += 1) {
    const response = await page.goto(url, { waitUntil: "load" });
    if (response && response.status() !== 429) break;
    await sleep(4000);
  }
  await sleep(1200);
  return { page, logs };
}

async function openNew(context, url) {
  const opened = await openPage(context, url);
  await sleep(1200);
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
  await sleep(1200);
}

// The routes that the flows read. The page asks for others too (the task list, the event stream),
// and the two pages ask for those at different times.
const WATCH = new Set([
  "/api/get-notification-config",
  "/api/update-notification-config",
  "/api/get-feedback-prompts",
  "/api/system/open-config-file/info",
  "/api/update-language",
]);

// What a page sent to the watched routes, in order, with the `Accept-Language` that went out.
// `take()` returns what came since the last call.
class Probe {
  constructor(page, engine) {
    this.requests = [];
    this.mark = 0;
    this.engine = engine;
    this.inflight = 0;
    this.lastEvent = 0;
    const watched = (request) => WATCH.has(new URL(request.url()).pathname);
    page.on("request", (request) => {
      if (!watched(request)) return;
      const url = new URL(request.url());
      this.inflight += 1;
      this.lastEvent = Date.now();
      const record = { method: request.method(), path: url.pathname, body: request.postData() || "", lang: null };
      this.requests.push(record);
      request
        .allHeaders()
        .then((headers) => {
          record.lang = headers["accept-language"] ?? null;
        })
        .catch(() => {});
    });
    const ended = (request) => {
      if (!watched(request)) return;
      this.inflight -= 1;
      this.lastEvent = Date.now();
    };
    page.on("requestfinished", ended);
    page.on("requestfailed", ended);
  }

  // Wait until every watched request is answered and none has started for a moment.
  async idle(quiet = 150, cap = 8000) {
    const began = Date.now();
    while (Date.now() - began < cap) {
      if (this.inflight <= 0 && Date.now() - this.lastEvent >= quiet) return;
      await sleep(20);
    }
  }

  take() {
    const out = this.requests.slice(this.mark).map(({ method, path: route, body, lang }) => ({ method, path: route, body, lang }));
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
// the proxy, which serves a copy of the page that the oracle rendered once, or the Rust server,
// which renders the page for each request. A flow that reloads the page to see what the server
// saved needs the Rust server. Either way `running.oracle` is the server whose config the flow
// reads.
async function startRunning(kind, work, server) {
  if (kind === "new" && server === "rust") {
    const rust = await startRust({ work, language: "en" });
    return { oracle: rust, site: rust, stop: () => rust.stop() };
  }
  return startSite({ work, lang: "en" });
}

// One run of a flow on the old page or on the Rust page, with its own server. `flow` gets the
// page, the probe, the kind and the server, and returns { steps }. Each step is { name, ...data }.
async function runFlow(browser, kind, tag, flow, server) {
  const engine = browser.browserType().name();
  const work = path.join(WORK, `${tag}-${engine}-${kind}`);
  // A folder that an earlier run left would hold its config file, and the two pages would then
  // start from a state that the flow did not make.
  cleanFolder(work);
  const running = await startRunning(kind, work, server);
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installHelpers);
  try {
    const url = kind === "new" ? running.site.base : running.oracle.base;
    const opened = kind === "new" ? await openNew(context, `${url}/`) : await openOld(context, `${url}/`);
    const probe = new Probe(opened.page, engine);
    probe.take();
    const traced = await flow({ page: opened.page, probe, running, kind });
    return { ...traced, noise: noise(opened.logs), errors: opened.logs.errors };
  } finally {
    await context.close();
    running.stop();
  }
}

// Run `flow` on both pages and hand back the traces.
async function both(browser, tag, flow, server = SERVER) {
  const old = await runFlow(browser, "old", tag, flow, server);
  const fresh = await runFlow(browser, "new", tag, flow, server);
  return { old, fresh };
}

// Compare the steps of two traces one by one. Each step is a check of `row`.
function compareSteps(E, row, traces) {
  const { old, fresh } = traces;
  const count = Math.max(old.steps.length, fresh.steps.length);
  for (let at = 0; at < count; at += 1) {
    const left = old.steps[at];
    const right = fresh.steps[at];
    const name = (left && left.name) || (right && right.name) || `step ${at}`;
    if (!left || !right) {
      check(E, row, name, false, "one page has no such step");
      continue;
    }
    if (left.name !== right.name) {
      check(E, row, name, false, `step names differ: ${left.name} against ${right.name}`);
      continue;
    }
    const { name: _left, ...leftData } = left;
    const { name: _right, ...rightData } = right;
    same(E, row, `the old page and the Rust page agree: ${name}`, leftData, rightData);
  }
}

// What the console said at the level of a warning or an error. Both pages must say the same, and
// the Rust page must say nothing.
function quiet(E, row, traces) {
  const { old, fresh } = traces;
  const texts = (trace) => trace.noise.map(consoleKey);
  same(E, row, "the console holds the same warnings and errors in both pages", { messages: texts(old), errors: old.errors }, { messages: texts(fresh), errors: fresh.errors });
  const pass = fresh.noise.length === 0 && fresh.errors.length === 0;
  check(E, row, "the Rust page has no console warning or error and no page error", pass, JSON.stringify({ messages: fresh.noise, errors: fresh.errors }));
}

// ---- driving the dialog ----------------------------------------------------------------------

async function openDialog(page, probe, wait = 600) {
  await page.click("#settings-btn");
  await sleep(wait);
  await probe.idle();
}

// Set a box the way a person does: the value is set and `input` is sent, as a key does.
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

// The lists of the reply settings sit in folds that start closed.
async function openFolds(page) {
  for (const id of ["resubmit-followups-fold", "suffix-presets-fold"]) {
    await page.click(`#${id} > summary`);
  }
  await sleep(100);
}

const SETTINGS_KEY = "ai-intervention-agent-settings";
const stepper = () => {
  const steps = [];
  return { steps, step: (name, data) => steps.push({ name, ...data }) };
};

// ---- PC-r1039: the volume label --------------------------------------------------------------

const volumeState = (page) =>
  page.evaluate((key) => {
    const stored = JSON.parse(window.localStorage.getItem(key) || "{}");
    return {
      label: document.querySelector(".volume-value").textContent,
      slider: document.getElementById("sound-volume").value,
      stored: stored.soundVolume ?? null,
    };
  }, SETTINGS_KEY);

const DRAG = [10, 35, 90, 0, 100, 35];

async function volumeFlow({ page, probe, kind }) {
  const { steps, step } = stepper();
  await openDialog(page, probe);
  probe.take();
  step("the dialog shows the saved volume", { state: await volumeState(page) });
  for (const value of DRAG) {
    // A drag sends `input` dozens of times and `change` once, when the slider is let go.
    await page.evaluate((next) => {
      const el = document.getElementById("sound-volume");
      el.value = String(next);
      el.dispatchEvent(new Event("input", { bubbles: true }));
    }, value);
    await sleep(120);
    step(`the slider is dragged to ${value}`, { state: await volumeState(page), requests: probe.take() });
  }
  await page.evaluate(() => document.getElementById("sound-volume").dispatchEvent(new Event("change", { bubbles: true })));
  await sleep(1500);
  await probe.idle();
  step("the slider is let go", { state: await volumeState(page), requests: probe.take() });
  await page.focus("#sound-volume");
  await page.keyboard.press("ArrowRight");
  await sleep(1500);
  await probe.idle();
  step("ArrowRight on the slider moves it by one", { state: await volumeState(page), requests: probe.take() });
  await reload(kind, page);
  await openDialog(page, probe);
  step("after a reload the slider and the label show the saved volume", { state: await volumeState(page) });
  return { steps };
}

async function volumeSection(E, browser) {
  const traces = await both(browser, "volume", volumeFlow);
  compareSteps(E, "PC-r1039", traces);
  quiet(E, "PC-r1039", traces);
  const byName = (name) => traces.fresh.steps.find((item) => item.name === name);
  const drags = DRAG.map((value) => ({ value, step: byName(`the slider is dragged to ${value}`) }));
  check(E, "PC-r1039", "the label follows every input event of a drag", drags.every(({ value, step }) => step.state.label === `${value}%`), JSON.stringify(drags.map(({ step }) => step.state.label)));
  check(E, "PC-r1039", "a drag stores nothing and sends nothing", drags.every(({ step }) => step.requests.length === 0 && step.state.stored === drags[0].step.state.stored), JSON.stringify(drags.map(({ step }) => [step.state.stored, step.requests.length])));
  const letGo = byName("the slider is let go");
  const posts = letGo.requests.filter((request) => request.method === "POST" && request.path === "/api/update-notification-config");
  check(E, "PC-r1039", "letting the slider go stores the volume and sends it once", letGo.state.stored === 35 && letGo.state.label === "35%" && posts.length === 1 && JSON.parse(posts[0].body).soundVolume === 35, JSON.stringify({ stored: letGo.state.stored, posts: posts.map((request) => request.body) }));
  const key = byName("ArrowRight on the slider moves it by one");
  check(E, "PC-r1039", "a key on the slider moves label, storage and server together", key.state.label === "36%" && key.state.stored === 36, JSON.stringify(key.state));
  const again = byName("after a reload the slider and the label show the saved volume");
  check(E, "PC-r1039", "after a reload the label shows the saved volume", again.state.label === "36%" && again.state.slider === "36", JSON.stringify(again.state));
}

// ---- PC-r1018 and PC-r987: the language box and the language of the requests -----------------

const languageState = (page) =>
  page.evaluate(() => ({
    select: document.getElementById("language-select").value,
    htmlLang: document.documentElement.getAttribute("lang"),
    configLang: window.AIIA_CONFIG_LANG,
    title: document.title,
    marker: window.__marker,
  }));

const SWITCHES = ["zh-CN", "zh-TW", "auto", "en"];
const RELOADS = ["zh-TW", "auto", "zh-CN", "en"];

async function languageFlow({ page, probe, kind }) {
  const { steps, step } = stepper();
  // The reads that a page makes while it starts still carry the language that it had before its
  // language table was in, so their `Accept-Language` is not compared between the pages. The reads
  // that the opened dialog makes are compared with it.
  const reloadLangs = [];
  await openDialog(page, probe);
  step("the dialog opens", { requests: probe.take(), state: await languageState(page) });
  for (const value of SWITCHES) {
    await page.selectOption("#language-select", value);
    await sleep(1100);
    await probe.idle();
    step(`the box goes to ${value}`, { requests: probe.take(), state: await languageState(page) });
  }
  for (const value of RELOADS) {
    await page.selectOption("#language-select", value);
    await sleep(1100);
    await probe.idle();
    probe.take();
    await reload(kind, page);
    const boot = probe.take();
    await openDialog(page, probe);
    const opened = probe.take();
    const state = await languageState(page);
    reloadLangs.push({ saved: value, htmlLang: state.htmlLang, boot: boot.map((request) => request.lang), opened: opened.map((request) => request.lang) });
    step(`after a reload with ${value} saved`, { boot: boot.map(({ lang: _lang, ...rest }) => rest), requests: opened, state });
  }
  return { steps, reloadLangs };
}

async function languageSection(E, browser) {
  const traces = await both(browser, "language", languageFlow, "rust");
  compareSteps(E, "PC-r1018", traces);
  quiet(E, "PC-r1018", traces);
  const fresh = traces.fresh.steps;
  const goes = fresh.filter((item) => item.name.startsWith("the box goes to"));
  check(E, "PC-r1018", "the box shows the word that was chosen, also auto", goes.every((item) => item.name.endsWith(` ${item.state.select}`)), JSON.stringify(goes.map((item) => item.state.select)));
  check(E, "PC-r1018", "the page is not reloaded by a switch", goes.every((item) => item.state.marker === "first load"), "");
  const reloads = fresh.filter((item) => item.name.startsWith("after a reload with"));
  check(E, "PC-r1018", "after a reload the box shows the saved preference, auto included", reloads.every((item) => item.name.includes(`with ${item.state.select} saved`)), JSON.stringify(reloads.map((item) => item.state.select)));
  // The page names its own language in every request to its API. The browser would send
  // `en-US` from its locale, so a short name is the page's.
  const own = ["en", "zh-CN", "zh-TW"];
  const sent = [...fresh.flatMap((item) => (item.boot ? [] : item.requests || [])).map((request) => request.lang), ...traces.fresh.reloadLangs.flatMap((item) => [...item.boot, ...item.opened])];
  check(E, "PC-r987", "every watched request carries a language of the page, not the locale of the browser", sent.length > 0 && sent.every((lang) => own.includes(lang)), JSON.stringify([...new Set(sent)]));
  const later = traces.fresh.reloadLangs.filter((item) => item.saved !== "auto");
  check(E, "PC-r987", "the reads of the opened dialog after a reload carry the language that was saved", later.length > 0 && later.every((item) => item.opened.length > 0 && item.opened.every((lang) => lang === item.saved && lang === item.htmlLang)), JSON.stringify(traces.fresh.reloadLangs));
  // What the old page sent is recorded and not compared: in WebKit it sometimes asks in `en` while its table loads.
  check(E, "PC-r987", "the languages of the reads after a reload, as the old page sent them (recorded)", true, JSON.stringify(traces.old.reloadLangs));
  const after = goes.filter((item) => item.name !== "the box goes to auto");
  const followed = after.every((item) => item.requests.filter((request) => request.method === "GET").every((request) => request.lang === item.state.htmlLang));
  check(E, "PC-r987", "the reads after a switch carry the language that the switch chose", followed, JSON.stringify(after.map((item) => [item.state.htmlLang, item.requests.map((request) => request.lang)])));
}

// ---- PC-bug6: the config path box ------------------------------------------------------------

const pathState = async (page) => {
  const raw = await page.evaluate(() => {
    const el = document.getElementById("config-file-path");
    return { value: el.value, attr: el.getAttribute("data-i18n-value"), readonly: el.readOnly };
  });
  return { ...raw, value: host(raw.value) };
};

async function pathFlow({ page, probe, kind }) {
  const { steps, step } = stepper();
  step("before the dialog opens", { state: await pathState(page) });
  await openDialog(page, probe, 900);
  step("the dialog is open and the path is filled", { state: await pathState(page) });
  for (const value of ["zh-CN", "zh-TW", "en"]) {
    await page.selectOption("#language-select", value);
    await sleep(1100);
    await probe.idle();
    step(`the language goes to ${value}`, { state: await pathState(page) });
  }
  await reload(kind, page);
  step("after a reload, before the dialog opens", { state: await pathState(page) });
  await openDialog(page, probe, 900);
  step("the dialog opens again", { state: await pathState(page) });
  return { steps };
}

async function pathSection(E, browser) {
  const traces = await both(browser, "path", pathFlow);
  compareSteps(E, "PC-bug6", traces);
  quiet(E, "PC-bug6", traces);
  const fresh = traces.fresh.steps;
  const paths = fresh.filter((item) => item.name !== "before the dialog opens" && item.name !== "after a reload, before the dialog opens");
  check(E, "PC-bug6", "the box holds the real path after the dialog opens and after each language switch", paths.every((item) => /^\/WORK\/config\.toml$/.test(item.state.value)), JSON.stringify(paths.map((item) => item.state.value)));
  const filled = fresh[1].state;
  check(E, "PC-bug6", "the box no longer names the text for loading once the path is in", filled.attr === null, JSON.stringify(filled));
}

// ---- PC-r885: the rows of the reply lists across a language switch ---------------------------

const listsState = (page) =>
  page.evaluate(() =>
    Object.fromEntries(
      ["resubmit-followups-list", "suffix-presets-list"].map((id) => [
        id,
        [...document.getElementById(id).children].map((row) => ({
          mark: row.__mark || null,
          html: row.outerHTML.replace(/\s+/g, " "),
          values: [...row.querySelectorAll("textarea, input")].map((box) => box.value),
        })),
      ]),
    ),
  );

async function rowsFlow({ page, probe }) {
  const { steps, step } = stepper();
  await openDialog(page, probe);
  await openFolds(page);
  const followups = "#resubmit-followups-list .prompt-row";
  const presets = "#suffix-presets-list .prompt-row";
  await page.click("#resubmit-followups-add");
  await sleep(150);
  await typeInto(page, `${followups}:nth-child(1) textarea`, "keep me");
  await page.click("#suffix-presets-add");
  await sleep(150);
  const phase = `${presets}:nth-child(1) .prompt-preset-conditions > .prompt-field:nth-child(1) input`;
  const label = `${presets}:nth-child(1) .prompt-preset-conditions > .prompt-field:nth-child(2) input`;
  await typeInto(page, phase, "phase one");
  await typeInto(page, label, "Label");
  await typeInto(page, `${presets}:nth-child(1) textarea`, "keep this suffix");
  await sleep(1200);
  await probe.idle();
  probe.take();
  await page.evaluate(() => {
    for (const [id, name] of [["resubmit-followups-list", "followup"], ["suffix-presets-list", "preset"]]) {
      [...document.getElementById(id).children].forEach((row, at) => {
        row.__mark = `${name}-${at}`;
      });
    }
  });
  step("the rows are typed and marked", { lists: await listsState(page) });
  for (const value of ["zh-TW", "zh-CN", "en"]) {
    await page.selectOption("#language-select", value);
    await sleep(1100);
    await probe.idle();
    step(`the language goes to ${value}`, { requests: probe.take(), lists: await listsState(page) });
  }
  return { steps };
}

async function rowsSection(E, browser) {
  const traces = await both(browser, "rows", rowsFlow);
  compareSteps(E, "PC-r885", traces);
  quiet(E, "PC-r885", traces);
  const [typed, ...switches] = traces.fresh.steps;
  const keeps = switches.every((item) => ["resubmit-followups-list", "suffix-presets-list"].every((id) => item.lists[id].length === 1 && item.lists[id][0].mark === typed.lists[id][0].mark));
  check(E, "PC-r885", "a language switch keeps the row nodes", keeps, JSON.stringify(switches.map((item) => Object.values(item.lists).map((rows) => rows.map((row) => row.mark)))));
  const values = (item) => Object.fromEntries(Object.entries(item.lists).map(([id, rows]) => [id, rows.map((row) => row.values)]));
  check(E, "PC-r885", "a language switch keeps what was typed", switches.every((item) => JSON.stringify(values(item)) === JSON.stringify(values(typed))), JSON.stringify(values(switches[0])));
  check(E, "PC-r885", "a language switch rewrites the texts of a row", switches[0].lists["resubmit-followups-list"][0].html !== typed.lists["resubmit-followups-list"][0].html, "");
}

// ---- PC-r709: the texts that the page writes keep their words across a language switch ------

const dynamicState = (page) =>
  page.evaluate(() => {
    const host = (text) => String(text).replace(/\d{1,3}(?:\.\d{1,3}){3}:\d+/g, "HOST");
    const pick = (id) => {
      const el = document.getElementById(id);
      if (!el) return null;
      const keep = [...el.attributes].filter((attribute) => attribute.name.startsWith("data-i18n") || ["placeholder", "title", "aria-label"].includes(attribute.name));
      return {
        text: host(el.textContent.replace(/\s+/g, " ").trim().slice(0, 200)),
        attrs: Object.fromEntries(keep.map((attribute) => [attribute.name, host(attribute.value)])),
      };
    };
    return {
      lang: document.documentElement.getAttribute("lang"),
      description: pick("description"),
      feedback: pick("feedback-text"),
      sse: pick("sse-status-indicator"),
      sound: pick("custom-sound-status"),
    };
  });

async function dynamicFlow({ page, probe }) {
  const { steps, step } = stepper();
  step("the page after the first load", { state: await dynamicState(page) });
  await openDialog(page, probe);
  step("the dialog is open", { state: await dynamicState(page) });
  for (const value of ["zh-CN", "zh-TW", "en"]) {
    await page.selectOption("#language-select", value);
    await sleep(1100);
    await probe.idle();
    step(`the language goes to ${value}`, { state: await dynamicState(page) });
  }
  return { steps };
}

async function dynamicSection(E, browser) {
  const traces = await both(browser, "dynamic", dynamicFlow);
  compareSteps(E, "PC-r709", traces);
  quiet(E, "PC-r709", traces);
  const [first, ...later] = traces.fresh.steps;
  const words = (item) => item.state.description && item.state.description.text;
  check(E, "PC-r709", "the task text is on the page", Boolean(words(first)) && words(first) !== "Loading…", JSON.stringify(first.state.description));
  check(E, "PC-r709", "a language switch leaves the task text as it was", later.every((item) => words(item) === words(first)), JSON.stringify(later.map(words)));
  check(E, "PC-r709", "the task text no longer carries a key for the translation pass", later.every((item) => item.state.description && !("data-i18n" in item.state.description.attrs)), JSON.stringify(first.state.description));
  check(E, "PC-r709", "the connection light names its state in a title and a label key", later.every((item) => item.state.sse && "data-i18n-title" in item.state.sse.attrs && "data-i18n-aria-label" in item.state.sse.attrs), JSON.stringify(first.state.sse));
}

const SECTIONS = {
  volume: volumeSection,
  language: languageSection,
  path: pathSection,
  rows: rowsSection,
  dynamic: dynamicSection,
};

const wanted = (name) => !ONLY || ONLY.split(",").includes(name);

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
          check(engine, `PC-${name}`, `the section ${name} ran to its end`, false, first);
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
