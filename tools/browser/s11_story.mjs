#!/usr/bin/env node
// Browser test of the joined page (job ui-join-2): the session of one person, in Chromium and
// WebKit.
//
// What it does:
//   Starts the Rust server with no task, opens the page, and plays one
//   session. Every step reads the DOM and the requests that the page sent and the server
//   answered, and asks the server what it holds. The oracle is not used.
//     1. The page waits. It shows the waiting text, has no tab bar, and has read the list.
//     2. A task arrives over HTTP, with a Markdown text, a picture, three options and one
//        option ticked by default. The page shows the text, the picture, the boxes and one tab.
//     3. The person ticks a second option, types, attaches a picture and presses Submit. The
//        request holds the text, the two options and the picture, the server holds the same
//        answer, and the page goes back to waiting.
//     4. Three tasks arrive, one of them with a countdown. The bar shows three tabs, the first
//        task is shown, and the ring of the countdown task counts down.
//     5. The person ticks a box and types a draft in the first task, switches to the second and
//        types another, then switches back. Each draft and the box are where they were left, and
//        the server was told of each switch.
//     6. The countdown task runs out. The page answers it by itself with the configured reply,
//        the server holds that answer, and the tab goes.
//     7. The person opens the settings and changes the language, then changes the theme. The page
//        follows, the server was told of the language, and the browser keeps both choices.
//     8. Another client answers a task. Its tab goes, and the page sent no answer for it.
//   At the end the console holds no error, no warning and no failed request.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`, and then
//     `cargo build -p ai-intervention-agent` has made a binary that holds it. The binary is
//     `AIIA_RUST_BINARY`, `--binary`, or the debug binary of `CARGO_TARGET_DIR`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//
// Usage:
//   node tools/browser/s11_story.mjs [--engine chromium,webkit] [--binary PATH] [--out FILE]

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { REPO, loadPlaywright, openPage, rustBinary, sleep, startRust, wasmManifest } from "../ui-dev/lib.mjs";

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-s11-browser";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const BINARY = option("binary", rustBinary());
const OUT = option("out", path.join(WORK, "report.json"));

const playwright = loadPlaywright();
const VERSION = wasmManifest().version;

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

const json = (value) => JSON.stringify(value);

// What the console shows with no fault of the page. The test blocks the service worker, so the
// browser says that it did. The old page warns that no audio context exists before the person has
// touched the page, and then tries to vibrate, which Chromium refuses without a gesture. Both
// lines come from `notification-manager.js` and the page of S8 repeats them.
const HARNESS_NOISE = [
  /Service Worker registration blocked by Playwright/,
  /^Audio context not initialized; trying fallback$/,
  /Blocked call to navigator\.vibrate/,
];
// A reload cuts off the requests that are on their way. Chromium calls that `net::ERR_ABORTED`,
// WebKit `cancelled` and Firefox `NS_ERROR_ABORT`.
const ABORTED = /ERR_ABORTED|cancelled|aborted|NS_ERROR_ABORT/i;

// The errors and warnings of a page that are the page's own.
const noiseOf = (logs) => logs.console.filter((entry) => ["error", "warning"].includes(entry.type) && !HARNESS_NOISE.some((pattern) => pattern.test(entry.text)));

function same(engine, row, name, got, want) {
  const pass = json(got) === json(want);
  check(engine, row, name, pass, pass ? "" : `got ${json(got)}, want ${json(want)}`);
}

// A folder of the story must lie in a temporary directory, so that emptying it is safe.
function cleanFolder(folder) {
  const full = path.resolve(folder);
  if (!full.startsWith("/private/tmp/") && !full.startsWith(`${os.tmpdir()}/`)) {
    throw new Error(`the work folder ${full} is not in a temporary directory`);
  }
  fs.rmSync(full, { recursive: true, force: true });
  fs.mkdirSync(full, { recursive: true });
}

// ---- the texts that the page must show -------------------------------------------------------

const locale = (lang) => JSON.parse(fs.readFileSync(path.join(REPO, "src/ai_intervention_agent/static/locales", `${lang}.json`), "utf8"));
const phrase = (lang, key) => key.split(".").reduce((node, part) => (node === undefined ? node : node[part]), locale(lang));

// A picture that the browser draws. The page drops a picture of one pixel without a word, as the
// old page does, so the picture has a size that both pages take.
async function makePicture(page) {
  const base64 = await page.evaluate(
    () =>
      new Promise((resolve) => {
        const canvas = document.createElement("canvas");
        canvas.width = 24;
        canvas.height = 24;
        const g = canvas.getContext("2d");
        const fill = g.createLinearGradient(0, 0, 24, 24);
        fill.addColorStop(0, "#d33");
        fill.addColorStop(1, "#33d");
        g.fillStyle = fill;
        g.fillRect(0, 0, 24, 24);
        canvas.toBlob(async (blob) => {
          const bytes = new Uint8Array(await blob.arrayBuffer());
          let text = "";
          for (const byte of bytes) text += String.fromCharCode(byte);
          resolve(btoa(text));
        }, "image/png");
      }),
  );
  return Buffer.from(base64, "base64");
}

// ---- talking to the server --------------------------------------------------------------------

async function api(server, method, route, body) {
  const response = await fetch(`${server.base}${route}`, {
    method,
    headers: body === undefined ? {} : { "Content-Type": "application/json" },
    body: body === undefined ? undefined : json(body),
  });
  const text = await response.text();
  let parsed = null;
  try {
    parsed = JSON.parse(text);
  } catch {
    // an answer that is not JSON stays text
  }
  return { status: response.status, json: parsed, text };
}

const addTask = (server, task) => api(server, "POST", "/api/tasks", task);

// A client that is not the page answers a task.
async function answerFromElsewhere(server, id, text) {
  const form = new FormData();
  form.set("feedback_text", text);
  form.set("selected_options", "[]");
  const response = await fetch(`${server.base}/api/tasks/${id}/submit`, { method: "POST", body: form });
  return { status: response.status, json: await response.json().catch(() => null) };
}

async function taskOf(server, id) {
  const answer = await api(server, "GET", `/api/tasks/${id}`);
  return answer.json && answer.json.task ? answer.json.task : null;
}

// ---- watching the requests of the page --------------------------------------------------------

// The `/api/` requests of the page in the order they were sent, with the status that came back.
// The bodies of the answers come from a route that lets the request go on, because the browser
// does not show the body of a form with a file in the `request` event.
async function watchRequests(page) {
  const list = [];
  const byRequest = new Map();
  page.on("request", (request) => {
    const url = new URL(request.url());
    if (!url.pathname.startsWith("/api/")) return;
    const entry = {
      method: request.method(),
      path: url.pathname,
      body: request.postDataBuffer(),
      status: null,
    };
    list.push(entry);
    byRequest.set(request, entry);
  });
  page.on("response", (response) => {
    const entry = byRequest.get(response.request());
    if (entry) entry.status = response.status();
  });
  list.bodies = [];
  await page.route(/\/api\/tasks\/[^/]+\/submit$/, async (route) => {
    const request = route.request();
    list.bodies.push({ path: new URL(request.url()).pathname, body: request.postDataBuffer() });
    await route.continue();
  });
  return list;
}

// The body of an answer that the page sent, as the parts of a form.
const formOf = (list, entry) => formParts(list.bodies.find((item) => item.path === entry.path) || {});

// A browser writes every line break of a form field as CRLF (the rule of the HTML standard for a
// multipart body), and the server stores the text with LF. A reply of more than one line, like the
// default of `resubmit_prompt`, is in the first form in the request and in the second form on the
// server.
const lf = (text) => (typeof text === "string" ? text.replace(/\r\n?/g, "\n") : text);

// The parts of a `multipart/form-data` body: the text parts by name, and for a file the name,
// the type and the size. The first line of the body is the boundary. The header of the request is
// no source for it, because the browser adds it after the request event.
function formParts(entry) {
  if (!entry.body) return null;
  const text = entry.body.toString("latin1");
  const boundary = text.split("\r\n", 1)[0];
  if (!boundary.startsWith("--")) return null;
  const parts = {};
  for (const chunk of text.split(boundary)) {
    const at = chunk.indexOf("\r\n\r\n");
    if (at < 0) continue;
    const head = chunk.slice(0, at);
    const body = chunk.slice(at + 4).replace(/\r\n$/, "");
    const name = /name="([^"]*)"/.exec(head);
    if (!name) continue;
    const file = /filename="([^"]*)"/.exec(head);
    const type = /Content-Type:\s*([^\r\n]+)/i.exec(head);
    parts[name[1]] = file
      ? { file: file[1], type: type ? type[1] : "", size: body.length }
      : Buffer.from(body, "latin1").toString("utf8");
  }
  return parts;
}

const isSubmit = (entry, id) => entry.method === "POST" && entry.path === `/api/tasks/${id}/submit`;
const label = (entry) => `${entry.method} ${entry.path}${entry.status === null ? "" : ` ${entry.status}`}`;

// ---- reading the page -------------------------------------------------------------------------

function readPage() {
  const shown = (selector) => {
    const el = document.querySelector(selector);
    return Boolean(el) && getComputedStyle(el).display !== "none" && !el.classList.contains("hidden");
  };
  const submit = document.getElementById("submit-btn");
  return {
    lang: document.documentElement.lang,
    theme: document.documentElement.getAttribute("data-theme"),
    waiting: shown("#no-content-container"),
    waitingText: (document.getElementById("no-content-container") || {}).innerText || "",
    content: shown("#content-container"),
    tabBar: Boolean(document.getElementById("task-tabs-container")) && !document.getElementById("task-tabs-container").classList.contains("hidden"),
    tabs: [...document.querySelectorAll("#task-tabs .task-tab")]
      .filter((tab) => !tab.classList.contains("task-tab-exit"))
      .map((tab) => ({
        id: tab.dataset.taskId,
        active: tab.classList.contains("active"),
        label: (tab.querySelector(".task-tab-text") || {}).textContent || "",
        ring: tab.querySelector(".countdown-number") ? tab.querySelector(".countdown-number").textContent : null,
      })),
    heading: (document.querySelector("#description h1, #description h2, #description h3") || {}).textContent || "",
    description: (document.getElementById("description") || {}).innerText || "",
    pictures: [...document.querySelectorAll("#description img")].map((img) => ({ src: img.getAttribute("src"), loaded: img.complete && img.naturalWidth > 0 })),
    options: [...document.querySelectorAll("#options-container .option-item")].map((item) => ({
      label: (item.querySelector("label") || {}).textContent.trim(),
      checked: Boolean(item.querySelector("input") && item.querySelector("input").checked),
    })),
    box: (document.getElementById("feedback-text") || {}).value || "",
    previews: document.querySelectorAll("#image-previews .image-preview-item").length,
    count: (document.getElementById("image-count") || {}).textContent || "",
    submitLabel: submit ? submit.textContent.trim() : null,
    settingsOpen: Boolean(document.getElementById("settings-panel")) && !document.getElementById("settings-panel").classList.contains("hidden"),
    storage: {
      language: localStorage.getItem("aiia-page-language"),
      theme: localStorage.getItem("theme-preference"),
    },
  };
}

const read = (page) => page.evaluate(readPage);

// Wait until `test(state)` holds for the page, for at most `timeout` ms. The last state comes back
// with the verdict, so a failed check can say what the page showed.
async function until(page, test, timeout = 25000) {
  const stop = Date.now() + timeout;
  let state = await read(page);
  while (!test(state) && Date.now() < stop) {
    await sleep(150);
    state = await read(page);
  }
  return { ok: Boolean(test(state)), state };
}

async function untilRequest(list, test, timeout = 25000) {
  const stop = Date.now() + timeout;
  let found = list.find(test);
  while (!found && Date.now() < stop) {
    await sleep(100);
    found = list.find(test);
  }
  return found || null;
}

const tabIds = (state) => state.tabs.map((tab) => tab.id);

// Load the page again and wait until it says that it has started, which the console line of the
// boot shows. The lines of the first load are counted out.
async function reload(page, logs) {
  const started = () => logs.console.filter((entry) => entry.text.startsWith("[aiia] started")).length;
  const before = started();
  await page.reload({ waitUntil: "load" });
  const stop = Date.now() + 25000;
  while (started() === before && Date.now() < stop) await sleep(100);
  return started() > before;
}

// ---- the story --------------------------------------------------------------------------------

const ONE = {
  task_id: "story-one",
  header_label: "First",
  prompt: "# First question\n\nPick what applies.\n\n![pic](/icons/icon-96.png)",
  predefined_options: ["Alpha", "Beta", "Gamma"],
  predefined_options_defaults: [false, true, false],
  auto_resubmit_timeout: 3600,
};
const TWO = {
  task_id: "story-two",
  header_label: "Second",
  prompt: "## Second question\n\nRed or blue?",
  predefined_options: ["Red", "Blue"],
  predefined_options_defaults: [false, false],
  auto_resubmit_timeout: 3600,
};
const THREE = {
  task_id: "story-three",
  header_label: "Third",
  prompt: "## Third question\n\nLeft or right?",
  predefined_options: ["Left", "Right"],
  predefined_options_defaults: [false, false],
  auto_resubmit_timeout: 3600,
};
// The countdown is long enough for the steps that come before it, and short enough to wait for.
const COUNT = {
  task_id: "story-count",
  header_label: "Count",
  prompt: "## Counting\n\nThis one runs out.",
  predefined_options: [],
  predefined_options_defaults: [],
  auto_resubmit_timeout: 45,
};
const AWAY = {
  task_id: "story-away",
  header_label: "Away",
  prompt: "## Away\n\nAnother client answers this one.",
  predefined_options: [],
  predefined_options_defaults: [],
  auto_resubmit_timeout: 3600,
};

async function story(engine, browser) {
  const work = path.join(WORK, engine);
  cleanFolder(work);
  // The language of the server is `auto`, so that the page takes its language from the query and
  // from the browser, which is the order that the first load of A-01 names.
  const server = await startRust({ work, binary: BINARY, language: "auto", prompt: "", options: "" });
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block" });
  try {
    const { page, logs } = await openPage(context, `${server.base}/`);
    const requests = await watchRequests(page);
    const clickTab = (id) => page.click(`#task-tabs .task-tab[data-task-id="${id}"] .task-tab-text`);

    // 1. The page waits.
    {
      const row = "story-1";
      const { ok, state } = await until(page, (now) => now.waiting && !now.content);
      check(engine, row, "the page shows the waiting text and no task", ok, ok ? "" : json(state));
      check(engine, row, "the waiting text names the title of the locale", state.waitingText.includes(phrase("en", "page.noContent.title")), json(state.waitingText));
      check(engine, row, "the tab bar is hidden", state.tabBar === false && state.tabs.length === 0, json(state.tabs));
      const first = await untilRequest(requests, (entry) => entry.method === "GET" && entry.path === "/api/tasks");
      check(engine, row, "the page has read the list of tasks, and sent no POST", Boolean(first) && !requests.some((entry) => entry.method === "POST"), requests.map(label).join(", "));
      const list = await api(server, "GET", "/api/tasks");
      same(engine, row, "the server holds no task", (list.json.tasks || []).length, 0);
      // One load for each language of the query string, in a context of its own, because a load
      // with `?lang=` stores the language for the origin. The card has the title of its locale.
      const apart = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block" });
      try {
        for (const lang of ["zh-CN", "zh-TW", "en"]) {
          // A route that has the default limit answers 429 after 10 requests in a second, and a
          // load asks for the feedback prompts up to three times. Four loads in under a second on a
          // fast machine reach the limit, and the page then logs the refusal. So the loads keep
          // more than a second apart.
          await sleep(1100);
          const other = await openPage(apart, `${server.base}/?lang=${lang}`);
          const seen = await until(other.page, (now) => now.waiting && !now.content && now.lang === lang);
          check(engine, row, `?lang=${lang}: the waiting card shows the title of that locale`, seen.ok && seen.state.waitingText.includes(phrase(lang, "page.noContent.title")), json({ lang: seen.state.lang, text: seen.state.waitingText }));
          same(engine, row, `?lang=${lang}: the console holds no error and no warning besides the ones of the harness`, noiseOf(other.logs), []);
          await other.page.close();
        }
      } finally {
        await apart.close();
      }
    }

    // 2. A task arrives and the page shows it.
    {
      const row = "story-2";
      const at = requests.length;
      await page.evaluate(() => {
        window.__story = "same page";
      });
      const sent = Date.now();
      const created = await addTask(server, ONE);
      check(engine, row, "the server accepts the task", created.status === 200 || created.status === 201, `${created.status} ${created.text.slice(0, 120)}`);
      const { ok, state } = await until(page, (now) => now.content && now.tabs.length === 1 && now.options.length === 3 && now.pictures.length === 1 && now.pictures[0].loaded);
      const shownAfter = Date.now() - sent;
      check(engine, row, "the page shows the task, its three boxes, its picture and one tab", ok, ok ? "" : json(state));
      check(engine, row, "the waiting card is replaced within 2 s of the task, with no reload", ok && shownAfter <= 2000 && (await page.evaluate(() => window.__story)) === "same page", `${shownAfter} ms`);
      same(engine, row, "the text of the task is drawn", state.heading, "First question");
      same(engine, row, "the picture comes from the server", state.pictures.map((picture) => picture.src), ["/icons/icon-96.png"]);
      same(engine, row, "the boxes are in the order of the task and the default is ticked", state.options, [
        { label: "Alpha", checked: false },
        { label: "Beta", checked: true },
        { label: "Gamma", checked: false },
      ]);
      same(engine, row, "the one tab is the task, active", state.tabs.map((tab) => [tab.id, tab.active, tab.label]), [["story-one", true, "First"]]);
      same(engine, row, "the waiting text is gone and the box is empty", [state.waiting, state.box], [false, ""]);
      const seen = requests.slice(at).map(label);
      check(engine, row, "the page asked the server for the task", seen.some((line) => line.startsWith("GET /api/tasks/story-one ")), seen.join(", "));
      const held = await taskOf(server, "story-one");
      same(engine, row, "the server holds the task as active", held && held.status, "active");
    }

    // 3. The person answers.
    {
      const row = "story-3";
      await page.click('#options-container label[for="option-0"]');
      await page.fill("#feedback-text", "My answer for one");
      await page.setInputFiles("#file-upload-input", { name: "dot.png", mimeType: "image/png", buffer: await makePicture(page) });
      const ready = await until(page, (now) => now.previews === 1 && /1/.test(now.count));
      check(engine, row, "the picture is attached and counted", ready.ok, ready.ok ? "" : json({ previews: ready.state.previews, count: ready.state.count }));
      same(engine, row, "the second box is ticked beside the default", ready.state.options.map((entry) => entry.checked), [true, true, false]);
      const at = requests.length;
      await page.click("#submit-btn");
      const sent = await untilRequest(requests, (entry) => isSubmit(entry, "story-one"));
      check(engine, row, "the page sent the answer of the task", Boolean(sent), requests.slice(at).map(label).join(", "));
      if (sent) {
        const form = formOf(requests, sent);
        same(engine, row, "the request holds the text", form && form.feedback_text, "My answer for one");
        same(engine, row, "the request holds the two ticked options", form && JSON.parse(form.selected_options), ["Alpha", "Beta"]);
        check(engine, row, "the request holds the picture as a file part", Boolean(form && form.image_0 && form.image_0.file === "dot.png" && form.image_0.type === "image/png"), json(form && form.image_0));
        const done = await untilRequest(requests, (entry) => isSubmit(entry, "story-one") && entry.status !== null);
        same(engine, row, "the server accepted the answer", done && done.status, 200);
      }
      const held = await taskOf(server, "story-one");
      same(engine, row, "the server holds the task as completed", held && held.status, "completed");
      const result = held && held.result;
      same(engine, row, "the server holds the text and the options of the answer", result && [result.user_input, result.selected_options], ["My answer for one", ["Alpha", "Beta"]]);
      same(engine, row, "the server holds one picture", result && (result.images || []).length, 1);
      const after = await until(page, (now) => now.waiting && !now.content && !now.tabBar);
      check(engine, row, "the page goes back to waiting and hides the tab bar", after.ok, after.ok ? "" : json(after.state));
      same(engine, row, "the box and the pictures are empty again", [after.state.box, after.state.previews], ["", 0]);
      const restarted = await reload(page, logs);
      const again = await until(page, (now) => now.waiting && !now.content && !now.tabBar && now.tabs.length === 0);
      check(engine, row, "after a reload the waiting card is there again, as the server holds no open task", restarted && again.ok, restarted ? (again.ok ? "" : json(again.state)) : "the page did not start again");
    }

    // 4. Three tasks arrive.
    let countFrom = 0;
    {
      const row = "story-4";
      countFrom = requests.length;
      for (const task of [TWO, THREE, COUNT]) await addTask(server, task);
      const { ok, state } = await until(page, (now) => now.content && now.tabs.length === 3 && now.options.length === 2);
      check(engine, row, "the bar shows three tabs and the page shows a task", ok, ok ? "" : json(state));
      same(engine, row, "the tabs are in the order of arrival", tabIds(state), ["story-two", "story-three", "story-count"]);
      same(engine, row, "the first task is shown and active", [state.tabs[0].active, state.heading], [true, "Second question"]);
      same(engine, row, "the others are not active", state.tabs.slice(1).map((tab) => tab.active), [false, false]);
      const ring = state.tabs[2].ring;
      check(engine, row, "the countdown task has a ring that counts seconds", /^\d+$/.test(ring || "") && Number(ring) > 0 && Number(ring) <= 45, `ring ${ring}`);
      check(engine, row, "a long countdown shows its seconds", Number(state.tabs[0].ring) > 3000, `ring ${state.tabs[0].ring}`);
    }

    // 5. Drafts survive a switch.
    {
      const row = "story-5";
      await page.click('#options-container label[for="option-1"]');
      await page.fill("#feedback-text", "draft one");
      const at = requests.length;
      await clickTab("story-three");
      const third = await until(page, (now) => now.heading === "Third question" && now.box === "" && now.options.length === 2);
      check(engine, row, "the second tab shows its own task and an empty box", third.ok, third.ok ? "" : json(third.state));
      same(engine, row, "the boxes are the ones of the second task, none ticked", third.state.options, [
        { label: "Left", checked: false },
        { label: "Right", checked: false },
      ]);
      same(engine, row, "the second tab is the active one", third.state.tabs.map((tab) => tab.active), [false, true, false]);
      const asked = await untilRequest(requests, (entry) => entry.method === "POST" && entry.path === "/api/tasks/story-three/activate");
      check(engine, row, "the page told the server of the switch", Boolean(asked), requests.slice(at).map(label).join(", "));
      await sleep(500);
      await page.click('#options-container label[for="option-1"]');
      await page.fill("#feedback-text", "draft three");
      await clickTab("story-two");
      const back = await until(page, (now) => now.heading === "Second question" && now.box === "draft one" && now.options.length === 2);
      check(engine, row, "back in the first tab the first draft is there", back.ok, back.ok ? "" : json(back.state));
      same(engine, row, "the box that was ticked is still ticked", back.state.options, [
        { label: "Red", checked: false },
        { label: "Blue", checked: true },
      ]);
      await sleep(500);
      await clickTab("story-three");
      const again = await until(page, (now) => now.heading === "Third question" && now.box === "draft three" && now.options.length === 2);
      check(engine, row, "in the second tab the second draft is there", again.ok, again.ok ? "" : json(again.state));
      same(engine, row, "the box of the second task is ticked", again.state.options.map((entry) => entry.checked), [false, true]);
      const held = await api(server, "GET", "/api/tasks");
      same(engine, row, "the server holds the last switch", (held.json.tasks || []).filter((task) => task.status === "active").map((task) => task.task_id), ["story-three"]);
      check(engine, row, "no answer was sent for the two tasks while the person switched", !requests.slice(at).some((entry) => isSubmit(entry, "story-two") || isSubmit(entry, "story-three")), requests.slice(at).map(label).join(", "));
    }

    // 6. The countdown runs out.
    {
      const row = "story-6";
      const reply = (await api(server, "GET", "/api/get-feedback-prompts")).json.config.resubmit_prompt;
      const sent = await untilRequest(requests, (entry) => isSubmit(entry, "story-count"), 90000);
      check(engine, row, "the page answered the countdown task by itself", Boolean(sent), requests.slice(countFrom).map(label).join(", "));
      if (sent) {
        const form = formOf(requests, sent);
        same(engine, row, "the request holds the configured reply and says it is automatic", form && [lf(form.feedback_text), form.auto_resubmit], [reply, "1"]);
        const done = await untilRequest(requests, (entry) => isSubmit(entry, "story-count") && entry.status !== null);
        same(engine, row, "the server accepted the answer", done && done.status, 200);
      }
      const held = await taskOf(server, "story-count");
      same(engine, row, "the server holds the task as completed with the reply", held && [held.status, held.result && held.result.user_input], ["completed", reply]);
      const after = await until(page, (now) => now.tabs.length === 2);
      same(engine, row, "its tab is gone and the others stay", tabIds(after.state), ["story-two", "story-three"]);
      same(engine, row, "the person stays on the second task with its draft", [after.state.heading, after.state.box], ["Third question", "draft three"]);
    }

    // 7. Settings: language and theme.
    {
      const row = "story-7";
      const before = await read(page);
      const at = requests.length;
      await page.click("#settings-btn");
      const opened = await until(page, (now) => now.settingsOpen);
      check(engine, row, "the settings open", opened.ok, lastState(opened));
      await page.selectOption("#language-select", "zh-CN");
      const followed = await until(page, (now) => now.lang === "zh-CN" && now.submitLabel === phrase("zh-CN", "page.submitFeedbackBtn"));
      check(engine, row, "the page follows the language: the document and the Send button", followed.ok, followed.ok ? "" : json({ lang: followed.state.lang, label: followed.state.submitLabel }));
      same(engine, row, "the browser keeps the language", followed.state.storage.language, "zh-CN");
      const saved = await untilRequest(requests, (entry) => entry.method === "POST" && entry.path === "/api/update-language" && entry.status !== null);
      same(engine, row, "the page told the server of the language", saved && [saved.status, saved.body && JSON.parse(saved.body.toString("utf8")).language], [200, "zh-CN"]);
      const config = await api(server, "GET", "/api/config");
      same(engine, row, "the server answers with the language", config.json.language, "zh-CN");
      same(engine, row, "the tasks and the draft are untouched by the language", [tabIds(followed.state), followed.state.box], [["story-two", "story-three"], "draft three"]);
      await page.click("#settings-close-btn");
      const closed = await until(page, (now) => !now.settingsOpen);
      check(engine, row, "the settings close", closed.ok, lastState(closed));
      await page.click("#theme-toggle-btn");
      const themed = await until(page, (now) => now.theme !== before.theme && now.storage.theme === now.theme);
      check(engine, row, "the page follows the theme: the attribute and the browser's copy", themed.ok, json({ before: before.theme, now: themed.state.theme, stored: themed.state.storage.theme }));
      check(engine, row, "the settings answered neither of the two tasks", !requests.slice(at).some((entry) => isSubmit(entry, "story-two") || isSubmit(entry, "story-three")), requests.slice(at).map(label).join(", "));
      // The choices outlive a reload. The theme is on the document at DOMContentLoaded, before the
      // first paint of the page, and the language is the one that the server renders.
      await page.addInitScript(() => {
        document.addEventListener("DOMContentLoaded", () => {
          window.__atDcl = { theme: document.documentElement.getAttribute("data-theme"), lang: document.documentElement.lang };
        });
      });
      const restarted = await reload(page, logs);
      const kept = await until(page, (now) => now.tabs.length === 2 && now.box === "draft three");
      const atDcl = await page.evaluate(() => window.__atDcl || null);
      check(engine, row, "after a reload the page starts again", restarted, restarted ? "" : "the page did not start again");
      same(engine, row, "the theme is on the document at DOMContentLoaded, as chosen", atDcl && atDcl.theme, themed.state.theme);
      same(engine, row, "the language is the chosen one at DOMContentLoaded and on the page", [atDcl && atDcl.lang, kept.state.lang, kept.state.submitLabel], ["zh-CN", "zh-CN", phrase("zh-CN", "page.submitFeedbackBtn")]);
      check(engine, row, "the two tasks and the draft of the active one are back", kept.ok && json(tabIds(kept.state)) === json(["story-two", "story-three"]), kept.ok ? "" : json(kept.state));
    }

    // 8. Another client answers a task.
    {
      const row = "story-8";
      await addTask(server, AWAY);
      const shown = await until(page, (now) => now.tabs.length === 3);
      same(engine, row, "the new task has a tab", tabIds(shown.state), ["story-two", "story-three", "story-away"]);
      const at = requests.length;
      const other = await answerFromElsewhere(server, "story-away", "answered elsewhere");
      same(engine, row, "the other client's answer is accepted", other.status, 200);
      const gone = await until(page, (now) => now.tabs.length === 2);
      same(engine, row, "its tab goes", tabIds(gone.state), ["story-two", "story-three"]);
      same(engine, row, "the person stays where they were", [gone.state.heading, gone.state.box], ["Third question", "draft three"]);
      const held = await taskOf(server, "story-away");
      same(engine, row, "the server holds the answer of the other client", held && [held.status, held.result && held.result.user_input], ["completed", "answered elsewhere"]);
      check(engine, row, "the page sent no answer for it", !requests.slice(at).some((entry) => isSubmit(entry, "story-away")), requests.slice(at).map(label).join(", "));
    }

    // The console of the whole story.
    {
      const row = "story-console";
      same(engine, row, "the console holds no error and no warning besides the ones of the harness", noiseOf(logs), []);
      const failed = logs.failed.filter((entry) => !ABORTED.test(entry.error));
      same(engine, row, "the page threw no error and no request failed besides the ones that a reload cut off", [logs.errors, failed], [[], []]);
    }
  } finally {
    await context.close();
    server.stop();
  }
}

// What a failed wait says: the last state of the page.
function lastState(waited) {
  return waited.ok ? "" : json(waited.state);
}

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  for (const engine of ENGINES) {
    const browser = await playwright[engine].launch();
    try {
      await story(engine, browser);
    } catch (error) {
      const first = String((error && error.stack) || error).split("\n").slice(0, 14).join(" | ");
      check(engine, "story", "the story ran to its end", false, first);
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
