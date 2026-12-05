#!/usr/bin/env node
// Browser test of slice S4 (the Submit button, the countdown, the closed card and the keys), in
// Chromium and WebKit.
//
// What it does:
//   1. Starts the Python oracle and a proxy in front of it (`tools/ui-dev/lib.mjs`). The proxy
//      serves the Rust page at `site.base`. The oracle serves the old page at `oracle.base`.
//   2. Runs the same steps on both pages and compares what each one sent and showed. The answers
//      of `/api/submit` and `/api/close` are stubbed with `page.route`. The real `/api/close`
//      stops the oracle, and a real submit ends the task.
//   3. Writes every check to a report, with the engine, the row and the difference of a failure.
//
// Both pages get the task of the oracle through their own live updates. The old page sends its
// answer to `/api/tasks/<id>/submit` and so does the Rust page. The harness maps that address to
// `/api/submit` in its log, so a request of the one page compares with a request of the other.
//
// The sections `timeline` and `rust-timeline` run each page in real time against an oracle of its
// own, with tasks of 10 s, and record when the answer and the extension go out. The first is the
// old page, which gives the numbers. The second is the Rust page and must give the same. It has no
// tab bar before slice S3, so the rows of the ring (C-01 to C-03 and C-11) are for the old page
// alone.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   node tools/browser/s4_submit.mjs [--engine chromium|webkit] [--only NAME] [--out FILE]
// Sections: start, keys, answer, modes, ime, failures, close, real, timeline, rust-timeline.

import fs from "node:fs";
import path from "node:path";

import { allowNoise, captureConsole, loadPlaywright, openPage, skipWithoutOracle, sleep, startOracle, startSite, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects. A line that no pattern names is listed at the end and counts as a finding.
allowNoise(/^Failed to load resource: the server responded with a status of (?:400|404|409|500) \((?:Bad Request|Not Found|Conflict|Internal Server Error)\) @ \/api\/(?:submit|tasks\/[^/ ]+\/submit)$/, "the failures section makes the submit route answer 400, 404, 409 and 500");
allowNoise(/^Failed to load resource: the server responded with a status of (?:422|500) \((?:Unprocessable Entity|Internal Server Error)\) @ \/api\/tasks\/[^/ ]+\/extend$/, "the failures section makes the extend route answer 422 and 500");
allowNoise(/^Failed to load resource: the server responded with a status of 500 \(Internal Server Error\) @ \/api\/close$/, "the failures section makes the close route answer 500");
allowNoise(/^Failed to load resource: net::ERR_FAILED @ \/api\/(?:submit|tasks\/[^/ ]+\/submit|close)$/, "the failures section aborts the submit and the close request as a dead network does");

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s4-browser";

// The old page registers a service worker for its notifications. In WebKit the fetches of a page
// that one controls skip `page.route`, so the stubs of the harness would miss them and a real
// `/api/close` would stop the oracle. The worker has nothing to do with these rows, so it is blocked.
const CONTEXT_OPTIONS = { viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block" };

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const ENGINES = option("engine", "chromium,webkit").split(",");
const ONLY = option("only", "");
const OUT = option("out", path.join(WORK, "report.json"));

const playwright = loadPlaywright();
const VERSION = wasmManifest().version;

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

const settle = (ms = 700) => sleep(ms);

// Where two texts first differ, with a little context, for the detail of a failed check.
function firstDiff(a, b) {
  const left = String(a);
  const right = String(b);
  if (left === right) return `equal, ${left.length} characters`;
  let at = 0;
  while (at < left.length && at < right.length && left[at] === right[at]) at += 1;
  const cut = (text) => JSON.stringify(text.slice(Math.max(0, at - 40), at + 80));
  return `at ${at}: ${cut(left)} against ${cut(right)}`;
}

// Compare what the two pages did. `fresh` is the Rust page and `old` is the page of the oracle.
function same(engine, row, name, fresh, old) {
  const a = JSON.stringify(fresh);
  const b = JSON.stringify(old);
  check(engine, row, name, a === b, a === b ? "" : firstDiff(a, b));
}

// ---- the pages -----------------------------------------------------------------------------

// Runs before every script of every page of a context.
function installHelpers() {
  window.__keys = [];
  window.__clicks = {};
  // The keys, as the page gets them in the capture phase, before any handler of the page.
  document.addEventListener(
    "keydown",
    (event) => {
      window.__keys.push({ key: event.key, ctrl: event.ctrlKey, meta: event.metaKey, shift: event.shiftKey, composing: event.isComposing, code: event.keyCode });
    },
    true,
  );
  // The keys of the page click `#settings-btn` and `#upload-image-btn`. Counting the click and
  // stopping it keeps the old page from opening its panel and its file picker, so every scenario
  // starts from the same page.
  document.addEventListener(
    "click",
    (event) => {
      const target = event.target && event.target.closest ? event.target.closest("#settings-btn, #upload-image-btn") : null;
      if (!target) return;
      window.__clicks[target.id] = (window.__clicks[target.id] || 0) + 1;
      event.preventDefault();
      event.stopImmediatePropagation();
    },
    true,
  );
}

// The platform that the page sees. The browser says `MacIntel` on this machine.
function pretendWindows() {
  Object.defineProperty(Navigator.prototype, "platform", { get: () => "Win32", configurable: true });
  Object.defineProperty(Navigator.prototype, "userAgent", {
    get: () => "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
    configurable: true,
  });
}

// The no-task answer of the oracle: the old page then shows its own waiting page.
const NO_TASKS = JSON.stringify({ server_time: 1796184577.97, stats: { active: 0, completed: 0, max: 10, pending: 0, total: 0 }, success: true, tasks: [] });

async function openOld(context, url, { noTasks = false } = {}) {
  const page = await context.newPage();
  const logs = { console: [], errors: [] };
  captureConsole(page, logs);
  page.on("pageerror", (error) => logs.errors.push(String(error)));
  if (noTasks) {
    await page.route("**/api/tasks", (route) => route.fulfill({ status: 200, contentType: "application/json", body: NO_TASKS }));
  }
  for (let attempt = 0; attempt < 6; attempt += 1) {
    const response = await page.goto(url, { waitUntil: "load" });
    if (response && response.status() !== 429) break;
    await sleep(4000);
  }
  await settle();
  return { page, logs };
}

async function openNew(context, url) {
  const opened = await openPage(context, url);
  await settle();
  return opened;
}

// ---- the stubbed server --------------------------------------------------------------------

// The fields of a multipart body, as [name, text] pairs. A file part gives [name, {file, size}].
function parseForm(contentType, buffer) {
  const match = /boundary=(?:"([^"]+)"|([^;]+))/.exec(contentType || "");
  if (!match || !buffer) return null;
  const boundary = `--${match[1] || match[2]}`;
  const parts = [];
  for (const chunk of buffer.toString("latin1").split(boundary).slice(1)) {
    if (chunk.startsWith("--")) break;
    const [head, ...rest] = chunk.replace(/^\r\n/, "").split("\r\n\r\n");
    const body = rest.join("\r\n\r\n").replace(/\r\n$/, "");
    const name = (/name="([^"]*)"/.exec(head) || [])[1];
    const file = (/filename="([^"]*)"/.exec(head) || [])[1];
    parts.push(file === undefined ? [name, Buffer.from(body, "latin1").toString("utf8")] : [name, { file, size: body.length }]);
  }
  return parts;
}

const ANSWERS = {
  ok: { status: 200, body: JSON.stringify({ status: "success", message: "Stub accepted", clear_content: true, persistent: true }) },
  400: { status: 400, body: JSON.stringify({ success: false, message: "Stub says bad request" }) },
  404: { status: 404, body: JSON.stringify({ success: false, message: "Stub says gone" }) },
  409: { status: 409, body: JSON.stringify({ success: false, message: "Stub says conflict" }) },
  500: { status: 500, body: JSON.stringify({ success: false, message: "Stub server error" }) },
  html200: { status: 200, body: "<html>not json</html>", type: "text/html" },
  null200: { status: 200, body: "null" },
  refusal: { status: 200, body: JSON.stringify({ success: false, message: "Stub refuses" }) },
  bare200: { status: 200, body: "{}" },
};

// Records every submit and close request of a page and answers them. `mode` names an entry of
// `ANSWERS`, `abort` fails the request as a dead network does, and `pass` lets it reach the oracle.
function makeRecorder() {
  const rec = { log: [], closes: 0, mode: "ok", closeMode: "ok" };
  const answer = async (route, mode) => {
    if (mode === "pass") return route.continue();
    if (mode === "abort") return route.abort("failed");
    const entry = ANSWERS[mode];
    return route.fulfill({ status: entry.status, contentType: entry.type || "application/json", body: entry.body });
  };
  rec.submit = async (route) => {
    const request = route.request();
    const headers = await request.allHeaders();
    rec.log.push({
      method: request.method(),
      path: new URL(request.url()).pathname.replace(/^\/api\/tasks\/[^/]+\/submit$/, "/api/submit"),
      acceptLanguage: headers["accept-language"] || null,
      type: String(headers["content-type"] || "").replace(/;.*$/, ""),
      fields: parseForm(headers["content-type"], request.postDataBuffer()),
    });
    await answer(route, rec.mode);
  };
  rec.close = async (route) => {
    rec.closes += 1;
    await answer(route, rec.closeMode);
  };
  return rec;
}

async function stub(page, rec) {
  await page.route("**/api/submit", rec.submit);
  await page.route("**/api/tasks/*/submit", rec.submit);
  await page.route("**/api/close", rec.close);
}

// A task for the old page. The first task of the oracle stays active until a real answer ends it.
async function ensureActiveTask(running) {
  const answer = await (await fetch(`${running.oracle.base}/api/tasks`)).json();
  if ((answer.tasks || []).some((task) => task.status === "active")) return;
  const id = `s4-${Date.now()}`;
  await fetch(`${running.oracle.base}/api/tasks`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ task_id: id, prompt: "Task for the browser test", predefined_options: ["A", "B"], auto_resubmit_timeout: 3600 }),
  });
}

// Both pages of one context, with the same stubs. `variant` is `mac` (the browser's own platform)
// or `win` (a page that says Win32).
async function openBoth(E, browser, running, { variant = "mac", noTasks = false } = {}) {
  await ensureActiveTask(running);
  const context = await browser.newContext(CONTEXT_OPTIONS);
  await context.addInitScript(installHelpers);
  if (variant === "win") await context.addInitScript(pretendWindows);
  // Both pages must see the same list. The Rust page has live updates now, so without this it
  // would read the task of the oracle and leave the card at once, as the old page would too.
  if (noTasks) await context.route("**/api/tasks", (route) => route.fulfill({ status: 200, contentType: "application/json", body: NO_TASKS }));
  const fresh = await openNew(context, `${running.site.base}/`);
  const old = await openOld(context, `${running.oracle.base}/`, { noTasks });
  const recs = { fresh: makeRecorder(), old: makeRecorder() };
  await stub(fresh.page, recs.fresh);
  await stub(old.page, recs.old);
  const pages = { fresh: fresh.page, old: old.page };
  const logs = { fresh: fresh.logs, old: old.logs };
  return { context, pages, recs, logs, close: () => context.close() };
}

// ---- what a page shows ---------------------------------------------------------------------

const norm = (text) => String(text || "").replace(/\s+/g, " ").trim();

// The options that the old page draws for its task. The Rust page has no task, so the same two
// boxes are put in its container.
const addOptions = (page) =>
  page.evaluate(() => {
    const container = document.getElementById("options-container");
    if (container.querySelectorAll('input[type="checkbox"]').length > 0) return;
    container.classList.remove("hidden");
    container.innerHTML = ["A", "B"]
      .map((label, index) => `<div class="option-item"><input type="checkbox" id="option-${index}" value="${label}"><label for="option-${index}">${label}</label></div>`)
      .join("");
  });

const reset = (page, rec) => {
  rec.log.length = 0;
  rec.closes = 0;
  rec.mode = "ok";
  rec.closeMode = "ok";
  return page.evaluate(() => {
    document.getElementById("feedback-text").value = "";
    for (const box of document.querySelectorAll('#options-container input[type="checkbox"]')) box.checked = false;
    window.__keys.length = 0;
    window.__clicks = {};
    // The toast of the step before may still be on screen, and the two pages hide it at their own
    // moments. A step must read its own toast and no other.
    const toast = document.getElementById("_aiia-toast");
    if (toast) toast.style.opacity = "0";
  });
};

const outcome = (page) =>
  page.evaluate(() => {
    const flat = (text) => String(text || "").replace(/\s+/g, " ").trim();
    const status = document.getElementById("status-message");
    const toast = document.getElementById("_aiia-toast");
    const button = document.getElementById("submit-btn");
    return {
      status: status ? { text: flat(status.textContent), cls: status.className, display: status.style.display } : null,
      toast: toast && Number.parseFloat(toast.style.opacity) > 0.5 ? flat(toast.textContent) : null,
      button: { disabled: button.disabled, text: flat(button.textContent) },
      box: document.getElementById("feedback-text").value,
      options: [...document.querySelectorAll('#options-container input[type="checkbox"]')].map((box) => box.checked),
    };
  });

const state = (page) =>
  page.evaluate(() => ({
    theme: document.documentElement.getAttribute("data-theme"),
    settings: window.__clicks["settings-btn"] || 0,
    upload: window.__clicks["upload-image-btn"] || 0,
    help: document.getElementById("aiia-keyboard-shortcut-help-overlay") !== null,
    box: document.getElementById("feedback-text").value,
  }));

const typeInto = async (page, text) => {
  await page.click("#feedback-text");
  await page.keyboard.type(text);
};

const blurAll = (page) =>
  page.evaluate(() => {
    if (document.activeElement && document.activeElement !== document.body) document.activeElement.blur();
  });

const bothPages = async (open, work) => {
  const done = {};
  for (const kind of ["fresh", "old"]) {
    try {
      done[kind] = await work(kind, open.pages[kind], open.recs[kind]);
    } catch (error) {
      throw new Error(`${kind} page: ${String((error && error.message) || error).split("\n").slice(0, 2).join(" | ")}`);
    }
  }
  return done;
};

const noise = (logs) => logs.errors;

// ---- start ---------------------------------------------------------------------------------

async function startSection(E, browser, running) {
  for (const variant of ["mac", "win"]) {
    const open = await openBoth(E, browser, running, { variant });
    try {
      const seen = await bothPages(open, (_kind, page) =>
        page.evaluate(() => ({
          hints: ["shortcut-submit", "shortcut-code", "shortcut-paste", "shortcut-upload", "shortcut-delete"].map((id) => {
            const element = document.getElementById(id);
            return element ? element.textContent : null;
          }),
          mode: document.getElementById("feedback-submit-mode-select").value,
          storage: window.localStorage.getItem("aiia.submitMode.v1"),
        })),
      );
      same(E, "D-22", `${variant}: the hints of the shortcut list and the mode select start the same`, seen.fresh, seen.old);
      const modifier = variant === "mac" ? "Cmd" : "Ctrl";
      check(E, "D-22", `${variant}: the hints name the platform key`, seen.fresh.hints[0] === `${modifier}+Enter`, JSON.stringify(seen.fresh.hints));
      check(E, "S4-start", `${variant}: no page error on the Rust page`, noise(open.logs.fresh).length === 0, JSON.stringify(noise(open.logs.fresh)));
    } finally {
      await open.close();
    }
  }
}

// ---- keys ----------------------------------------------------------------------------------

async function keysSection(E, browser, running) {
  for (const variant of ["mac", "win"]) {
    const open = await openBoth(E, browser, running, { variant });
    const platform = variant === "mac" ? "Meta" : "Control";
    const other = variant === "mac" ? "Control" : "Meta";
    try {
      const none = { theme: "same", settings: 0, upload: 0, help: false, box: "" };
      const cases = [
        // [row, name, focus, keys, what the Rust page must have done]
        ["D-22", "T outside a field flips the theme", "body", ["t"], { ...none, theme: "flipped" }],
        ["D-22", "the platform key plus comma clicks the settings button", "body", [`${platform}+,`], { ...none, settings: 1 }],
        ["D-22", "the other key plus comma does nothing", "body", [`${other}+,`], none],
        ["D-22", "the platform key plus slash opens the help", "body", [`${platform}+/`], { ...none, help: true }],
        ["D-22", "a question mark opens the help", "body", ["?"], { ...none, help: true }],
        ["D-22", "the square brackets switch no tab when there are none", "body", ["[", "]"], none],
        ["D-23", "the platform key plus U clicks the upload button", "body", [`${platform}+u`], { ...none, upload: 1 }],
        ["D-22", "T inside the box types a letter and flips nothing", "box", ["t"], { ...none, box: "t" }],
        ["D-22", "the platform key plus comma inside the box does nothing", "box", [`${platform}+,`], none],
        ["D-22", "the platform key plus slash inside the box opens the help", "box", [`${platform}+/`], { ...none, help: true }],
        ["D-22", "a question mark inside the box is typed and opens nothing", "box", ["?"], { ...none, box: "?" }],
        ["D-23", "the platform key plus U inside the box clicks the upload button too", "box", [`${platform}+u`], { ...none, upload: 1 }],
        ["D-22", "the square brackets inside the box are typed", "box", ["[", "]"], { ...none, box: "[]" }],
      ];
      for (const [row, name, focus, keys, expected] of cases) {
        const seen = await bothPages(open, async (_kind, page, rec) => {
          await reset(page, rec);
          await blurAll(page);
          if (focus === "box") await page.click("#feedback-text");
          const before = await state(page);
          for (const key of keys) await page.keyboard.press(key);
          await settle(250);
          const after = await state(page);
          // The help is a dialog. A press of Escape puts the page back for the next case.
          if (after.help) {
            await page.keyboard.press("Escape");
            await settle(250);
          }
          // Only what the keys changed, so that the state of an earlier case does not count.
          return {
            theme: before.theme === after.theme ? "same" : "flipped",
            settings: after.settings - before.settings,
            upload: after.upload - before.upload,
            help: after.help,
            box: after.box,
          };
        });
        same(E, row, `${variant}: ${name}`, seen.fresh, seen.old);
        check(E, row, `${variant}: ${name}, the Rust page did what the table says`, JSON.stringify(seen.fresh) === JSON.stringify(expected), JSON.stringify({ seen: seen.fresh, expected }));
        // One flip of the theme, then the same key flips it back, so a case never starts in the
        // state that the one before left.
        if (name.startsWith("T outside")) {
          await bothPages(open, async (_kind, page) => {
            await blurAll(page);
            await page.keyboard.press("t");
            await settle(250);
          });
        }
      }
      // A key that an answer needs must reach the page whatever the focus is.
      check(E, "S4-keys", `${variant}: no page error on the Rust page`, noise(open.logs.fresh).length === 0, JSON.stringify(noise(open.logs.fresh)));
    } finally {
      await open.close();
    }
  }
}

// ---- answer --------------------------------------------------------------------------------

async function answerSection(E, browser, running) {
  const open = await openBoth(E, browser, running);
  try {
    await bothPages(open, (_kind, page) => addOptions(page));

    // D-16: text only, options only, nothing.
    const text = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await typeInto(page, "hello answer");
      await page.click("#submit-btn");
      await settle(500);
      return { requests: rec.log, outcome: await outcome(page) };
    });
    same(E, "D-16", "text only: the same request, the same messages and the same box", text.fresh, text.old);
    check(E, "D-16", "text only: one request with the typed text and no options", text.fresh.requests.length === 1 && JSON.stringify(text.fresh.requests[0].fields) === JSON.stringify([["feedback_text", "hello answer"], ["selected_options", "[]"]]), JSON.stringify(text.fresh.requests));
    check(E, "D-20", "the request is a multipart form with the language of the browser", text.fresh.requests[0] && text.fresh.requests[0].type === "multipart/form-data" && /^en/.test(text.fresh.requests[0].acceptLanguage || ""), JSON.stringify(text.fresh.requests[0] && [text.fresh.requests[0].type, text.fresh.requests[0].acceptLanguage]));

    const options = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await page.check('#options-container input[type="checkbox"][value="B"]');
      await page.click("#submit-btn");
      await settle(500);
      return { requests: rec.log, outcome: await outcome(page) };
    });
    same(E, "D-16", "options only: the same request and the same messages", options.fresh, options.old);
    check(E, "D-16", "options only: the chosen option goes out as a JSON list", options.fresh.requests.length === 1 && JSON.stringify(options.fresh.requests[0].fields) === JSON.stringify([["feedback_text", ""], ["selected_options", '["B"]']]), JSON.stringify(options.fresh.requests));

    const both = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await typeInto(page, "text and option");
      await page.check('#options-container input[type="checkbox"][value="A"]');
      await page.click("#submit-btn");
      await settle(500);
      return { requests: rec.log, outcome: await outcome(page) };
    });
    same(E, "D-16", "text and option: the same request and the same box", both.fresh, both.old);

    // r941: a submit unticks the boxes of the answer and no other check box. A box of the settings
    // panel is stood in for by one beside the form, ticked before the submit and read after it.
    const toggle = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await page.evaluate(() => {
        const box = document.createElement("input");
        box.type = "checkbox";
        box.id = "g-page-d-toggle";
        box.checked = true;
        document.body.appendChild(box);
      });
      await typeInto(page, "answer with a toggle beside it");
      await page.check('#options-container input[type="checkbox"][value="A"]');
      await page.click("#submit-btn");
      await settle(500);
      const seen = { requests: rec.log, outcome: await outcome(page), toggle: await page.evaluate(() => document.getElementById("g-page-d-toggle").checked) };
      await page.evaluate(() => document.getElementById("g-page-d-toggle").remove());
      return seen;
    });
    same(E, "D-16", "a check box outside the answer: the same request and the same page", toggle.fresh, toggle.old);
    check(E, "D-16", "a submit unticks the answer boxes and leaves a check box outside the answer ticked", toggle.fresh.toggle === true && toggle.old.toggle === true && toggle.fresh.outcome.options.length === 2 && toggle.fresh.outcome.options.every((on) => on === false) && toggle.fresh.outcome.box === "", JSON.stringify({ fresh: toggle.fresh.toggle, old: toggle.old.toggle, options: toggle.fresh.outcome.options, box: toggle.fresh.outcome.box }));

    const nothing = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await page.click("#submit-btn");
      await settle(500);
      return { requests: rec.log, outcome: await outcome(page) };
    });
    same(E, "D-16", "nothing: no request, the same message and the button still enabled", nothing.fresh, nothing.old);
    check(E, "D-16", "nothing: the message asks for a reply and the button is enabled", nothing.fresh.requests.length === 0 && nothing.fresh.outcome.button.disabled === false && /Type a reply/i.test(`${nothing.fresh.outcome.status && nothing.fresh.outcome.status.text}${nothing.fresh.outcome.toast}`), JSON.stringify(nothing.fresh.outcome));

    const blank = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await typeInto(page, "   ");
      await page.click("#submit-btn");
      await settle(500);
      return { requests: rec.log, outcome: await outcome(page) };
    });
    same(E, "D-16", "spaces only: no request and the same message", blank.fresh, blank.old);

    // D-17: the platform key plus Enter, then the other key.
    for (const variant of ["mac", "win"]) {
      const keyed = await openBoth(E, browser, running, { variant });
      try {
        const platform = variant === "mac" ? "Meta" : "Control";
        const other = variant === "mac" ? "Control" : "Meta";
        for (const focus of ["box", "body"]) {
          const seen = await bothPages(keyed, async (_kind, page, rec) => {
            await reset(page, rec);
            await typeInto(page, `by key from ${focus}`);
            if (focus === "body") await blurAll(page);
            await page.keyboard.press(`${platform}+Enter`);
            await settle(500);
            const first = { requests: rec.log.length, box: (await outcome(page)).box };
            await typeInto(page, `second from ${focus}`);
            if (focus === "body") await blurAll(page);
            await page.keyboard.press(`${other}+Enter`);
            await settle(500);
            return { first, requests: rec.log.map((item) => item.fields), after: (await outcome(page)).box };
          });
          same(E, "D-17", `${variant}, from the ${focus}: the platform key sends once and the other key sends nothing`, seen.fresh, seen.old);
          const text = `by key from ${focus}`;
          check(E, "D-17", `${variant}, from the ${focus}: one request for the platform key and none for the other`, seen.fresh.first.requests === 1 && seen.fresh.requests.length === 1 && JSON.stringify(seen.fresh.requests[0][0]) === JSON.stringify(["feedback_text", text]), JSON.stringify(seen.fresh));
        }
      } finally {
        await keyed.close();
      }
    }
    check(E, "S4-answer", "no page error on the Rust page", noise(open.logs.fresh).length === 0, JSON.stringify(noise(open.logs.fresh)));
  } finally {
    await open.close();
  }
}

// ---- modes ---------------------------------------------------------------------------------

const setMode = (page, mode) =>
  page.evaluate((mode) => {
    const select = document.getElementById("feedback-submit-mode-select");
    select.value = mode;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  }, mode);

async function modesSection(E, browser, running) {
  const open = await openBoth(E, browser, running);
  try {
    await bothPages(open, (_kind, page) => addOptions(page));
    await bothPages(open, (_kind, page) => setMode(page, "enter"));
    const stored = await bothPages(open, (_kind, page) => page.evaluate(() => JSON.parse(window.localStorage.getItem("aiia.submitMode.v1") || "null")));
    check(E, "D-18", "the stored mode has the same shape on both pages", stored.fresh && stored.old && JSON.stringify(Object.keys(stored.fresh)) === JSON.stringify(Object.keys(stored.old)) && stored.fresh.mode === "enter" && stored.old.mode === "enter", JSON.stringify(stored));

    const enter = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await typeInto(page, "sent by enter");
      await page.keyboard.press("Enter");
      await settle(500);
      return { requests: rec.log.map((item) => item.fields), outcome: await outcome(page) };
    });
    same(E, "D-18", "in enter mode Enter sends the text once and clears the box", enter.fresh, enter.old);
    check(E, "D-18", "in enter mode Enter sent one request", enter.fresh.requests.length === 1 && enter.fresh.outcome.box === "", JSON.stringify(enter.fresh));

    const shift = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await typeInto(page, "line one");
      await page.keyboard.press("Shift+Enter");
      await page.keyboard.type("line two");
      await settle(300);
      return { requests: rec.log.length, box: (await outcome(page)).box };
    });
    same(E, "D-18", "in enter mode Shift plus Enter adds a line and sends nothing", shift.fresh, shift.old);
    check(E, "D-18", "Shift plus Enter made a second line", shift.fresh.requests === 0 && shift.fresh.box === "line one\nline two", JSON.stringify(shift.fresh));

    const held = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      rec.mode = "ok";
      await typeInto(page, "held enter");
      // A held key repeats the keydown. The first sends and the repeats do not.
      await page.keyboard.down("Enter");
      await page.keyboard.down("Enter");
      await page.keyboard.down("Enter");
      await page.keyboard.up("Enter");
      await settle(500);
      return { requests: rec.log.length };
    });
    same(E, "D-18", "a held Enter sends once", held.fresh, held.old);

    const ctrl = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await typeInto(page, "with a modifier");
      await page.keyboard.press("Alt+Enter");
      await settle(300);
      return { requests: rec.log.length, box: (await outcome(page)).box };
    });
    same(E, "D-18", "in enter mode Alt plus Enter does not send", ctrl.fresh, ctrl.old);

    await bothPages(open, (_kind, page) => setMode(page, "ctrl_enter"));
    const back = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await typeInto(page, "plain enter");
      await page.keyboard.press("Enter");
      await settle(300);
      return { requests: rec.log.length, box: (await outcome(page)).box };
    });
    same(E, "D-18", "back in ctrl_enter mode a plain Enter sends nothing", back.fresh, back.old);
    check(E, "S4-modes", "no page error on the Rust page", noise(open.logs.fresh).length === 0, JSON.stringify(noise(open.logs.fresh)));
  } finally {
    await open.close();
  }
}

// ---- ime -----------------------------------------------------------------------------------

async function imeSection(E, browser, running) {
  if (E !== "chromium") return;
  const open = await openBoth(E, browser, running);
  try {
    await bothPages(open, (_kind, page) => addOptions(page));
    await bothPages(open, (_kind, page) => setMode(page, "enter"));
    const seen = {};
    for (const kind of ["fresh", "old"]) {
      const page = open.pages[kind];
      const rec = open.recs[kind];
      await reset(page, rec);
      const cdp = await open.context.newCDPSession(page);
      await page.click("#feedback-text");
      await cdp.send("Input.imeSetComposition", { text: "ni", selectionStart: 2, selectionEnd: 2 });
      await page.keyboard.press("Enter");
      await settle(300);
      const during = { requests: rec.log.length, keys: await page.evaluate(() => window.__keys.map((item) => ({ key: item.key, composing: item.composing }))) };
      await cdp.send("Input.insertText", { text: "你好" });
      await page.keyboard.press("Enter");
      await settle(500);
      seen[kind] = { during, requests: rec.log.map((item) => item.fields), outcome: await outcome(page) };
      await cdp.detach();
    }
    same(E, "D-19", "an Enter during a composition sends nothing, and after the commit it sends once", seen.fresh, seen.old);
    check(E, "D-19", "the Enter of the open composition has isComposing true and sends nothing", seen.fresh.during.requests === 0 && seen.fresh.during.keys.some((item) => item.key === "Enter" && item.composing), JSON.stringify(seen.fresh.during));
    check(E, "D-19", "after the commit Enter sends the text once and clears the box", seen.fresh.requests.length === 1 && JSON.stringify(seen.fresh.requests[0]) === JSON.stringify([["feedback_text", "你好"], ["selected_options", "[]"]]) && seen.fresh.outcome.box === "", JSON.stringify(seen.fresh));
    check(E, "S4-ime", "no page error on the Rust page", noise(open.logs.fresh).length === 0, JSON.stringify(noise(open.logs.fresh)));
  } finally {
    await open.close();
  }
}

// ---- failures ------------------------------------------------------------------------------

async function failuresSection(E, browser, running) {
  const open = await openBoth(E, browser, running);
  try {
    await bothPages(open, (_kind, page) => addOptions(page));
    const modes = ["abort", "404", "409", "500", "400", "refusal", "html200", "null200", "bare200"];
    for (const mode of modes) {
      const seen = await bothPages(open, async (_kind, page, rec) => {
        await reset(page, rec);
        rec.mode = mode;
        await typeInto(page, `fails with ${mode}`);
        await page.check('#options-container input[type="checkbox"][value="A"]');
        await page.click("#submit-btn");
        await settle(800);
        return { requests: rec.log.length, outcome: await outcome(page) };
      });
      same(E, "D-21", `${mode}: the same message and the same state of the box and the button`, seen.fresh, seen.old);
      // The state after a failure: the text and the option stay, the button works again.
      if (["abort", "404", "409", "500"].includes(mode)) {
        const kept = seen.fresh.outcome;
        check(E, "D-21", `${mode}: the answer stays in the box and the button is enabled`, kept.box === `fails with ${mode}` && kept.options[0] === true && kept.button.disabled === false, JSON.stringify(kept));
      }
    }
    check(E, "S4-failures", "no uncaught error on the Rust page", noise(open.logs.fresh).length === 0, JSON.stringify(noise(open.logs.fresh)));
  } finally {
    await open.close();
  }
}

// ---- close ---------------------------------------------------------------------------------

const showNoContent = (page) =>
  page.evaluate(() => {
    const show = (id, display) => {
      const element = document.getElementById(id);
      if (element) element.style.display = display;
    };
    show("content-container", "none");
    show("no-content-container", "flex");
    show("no-content-buttons", "block");
    document.body.classList.add("no-content-mode");
  });

const card = (page) =>
  page.evaluate(() => {
    const flat = (text) => String(text || "").replace(/\s+/g, " ").trim();
    const query = (selector) => document.querySelector(selector);
    const status = document.getElementById("no-content-status-message");
    const buttons = document.getElementById("no-content-buttons");
    return {
      title: flat((query("#no-content-container .no-content-title") || {}).textContent),
      description: flat((query("#no-content-container .no-content-description") || {}).textContent),
      progress: flat((query("#no-content-container .no-content-progress") || {}).textContent),
      // The style of the canvas of the hourglass is written by the player of slice S10.
      icon: flat((document.getElementById("hourglass-lottie") || {}).innerHTML).replace(/<canvas[^>]*>/g, "<canvas>"),
      buttons: buttons ? getComputedStyle(buttons).display : null,
      status: status ? { text: flat(status.textContent), cls: status.className, display: getComputedStyle(status).display } : null,
    };
  });

async function closeSection(E, browser, running) {
  const open = await openBoth(E, browser, running, { noTasks: true });
  try {
    for (const kind of Object.keys(open.pages)) await showNoContent(open.pages[kind]);
    const before = await bothPages(open, (_kind, page) => card(page));
    same(E, "A-12", "before the close both pages show the same waiting card", before.fresh, before.old);

    const closed = await bothPages(open, async (_kind, page, rec) => {
      await reset(page, rec);
      await page.click("#close-btn");
      await settle(900);
      return { closes: rec.closes, card: await card(page) };
    });
    same(E, "A-12", "a click on close sends one request and shows the same card", closed.fresh, closed.old);
    check(E, "A-12", "one POST /api/close and the card of a stopped service", closed.fresh.closes === 1 && closed.fresh.card.buttons === "none" && closed.fresh.card.icon.includes("svg"), JSON.stringify(closed.fresh));

    // Where the card goes away. Both pages leave the card with the first list that comes after
    // five seconds, and a list inside the five seconds leaves it up.
    await sleep(1500);
    await api(running.oracle, "POST", "/api/tasks", { task_id: `s4-grace-${Date.now()}`, prompt: "Inside the grace", predefined_options: [], auto_resubmit_timeout: 3600 });
    await sleep(1200);
    const within = {};
    for (const kind of ["old", "fresh"]) within[kind] = await card(open.pages[kind]);
    for (const [kind, label] of [["old", "old"], ["fresh", "Rust"]]) {
      check(E, "A-13", `${label}: a list that comes inside the five seconds leaves the card up`, within[kind].title === "Service stopped" && within[kind].buttons === "none", JSON.stringify(within[kind]));
    }
    await sleep(2500);
    await api(running.oracle, "POST", "/api/tasks", { task_id: `s4-after-${Date.now()}`, prompt: "After the grace", predefined_options: [], auto_resubmit_timeout: 3600 });
    await sleep(1500);
    const later = {};
    for (const kind of ["old", "fresh"]) later[kind] = await card(open.pages[kind]);
    for (const [kind, label] of [["old", "old"], ["fresh", "Rust"]]) {
      check(E, "A-13", `${label}: a list that comes after the five seconds takes the card away`, later[kind].title !== "Service stopped" && later[kind].buttons !== "none" && !later[kind].icon.includes('<svg width="72"'), JSON.stringify(later[kind]));
    }
  } finally {
    await open.close();
  }

  // A-12, language: a switch while the card is up translates the card, and a switch back gives the
  // English card again. The copy of the card keeps `data-i18n` pointed at the closed text, so the
  // new language writes its own words (tests/test_closed_card_goes_away_when_the_service_is_back.py,
  // TestTheCopyOfTheCard). It has a pair of its own, because the grace above is five seconds long.
  const lang = await openBoth(E, browser, running, { noTasks: true });
  try {
    for (const kind of Object.keys(lang.pages)) await showNoContent(lang.pages[kind]);
    await bothPages(lang, async (_kind, page, rec) => {
      await reset(page, rec);
      await page.click("#close-btn");
      await settle(900);
    });
    const switchTo = (language) =>
      bothPages(lang, async (_kind, page) => {
        await page.evaluate((value) => {
          const select = document.getElementById("language-select");
          select.value = value;
          select.dispatchEvent(new Event("change", { bubbles: true }));
        }, language);
        await settle(1100);
        return card(page);
      });
    const chinese = await switchTo("zh-CN");
    same(E, "A-12", "a language switch translates the card on both pages", chinese.fresh, chinese.old);
    check(E, "A-12", "the card is in Chinese and is still the card", /[\u4e00-\u9fff]/.test(chinese.fresh.title) && chinese.fresh.buttons === "none", JSON.stringify(chinese.fresh));
    const english = await switchTo("en");
    same(E, "A-12", "a switch back gives the same English card on both pages", english.fresh, english.old);
    check(E, "A-12", "the English card is the card of a stopped service again", english.fresh.title === "Service stopped" && english.fresh.buttons === "none", JSON.stringify(english.fresh));
  } finally {
    await lang.close();
  }

  // A-14: a 500 on /api/close shows an error and reloads the page after two seconds.
  const failing = await openBoth(E, browser, running, { noTasks: true });
  try {
    for (const kind of Object.keys(failing.pages)) {
      await showNoContent(failing.pages[kind]);
      failing.recs[kind].closeMode = "500";
    }
    const seen = {};
    for (const kind of Object.keys(failing.pages)) {
      const page = failing.pages[kind];
      let loads = 0;
      page.on("load", () => {
        loads += 1;
      });
      const clickedAt = Date.now();
      await page.click("#close-btn");
      await settle(500);
      const error = await card(page);
      let reloadedAt = null;
      for (let waited = 0; waited < 4000 && loads === 0; waited += 100) await sleep(100);
      if (loads > 0) reloadedAt = Date.now() - clickedAt;
      seen[kind] = { closes: failing.recs[kind].closes, status: error.status, titleKept: error.title, reloaded: loads > 0, delay: reloadedAt };
    }
    const strip = (item) => ({ ...item, delay: undefined });
    same(E, "A-14", "a failing close shows the same error and reloads", strip(seen.fresh), strip(seen.old));
    check(E, "A-14", "the page reloads two seconds after the failure", seen.fresh.reloaded && seen.fresh.delay >= 1800 && seen.fresh.delay <= 3500, JSON.stringify(seen));
    check(E, "A-14", "the old page reloads at the same time", seen.old.reloaded && Math.abs(seen.old.delay - seen.fresh.delay) < 1200, JSON.stringify(seen));
  } finally {
    await failing.close();
  }
}

// ---- real ----------------------------------------------------------------------------------

// The Rust page sends a real answer to the oracle, and the oracle takes it.
async function realSection(E, browser, running) {
  await ensureActiveTask(running);
  const before = await (await fetch(`${running.oracle.base}/api/tasks`)).json();
  const active = (before.tasks || []).find((task) => task.status === "active");
  const context = await browser.newContext(CONTEXT_OPTIONS);
  await context.addInitScript(installHelpers);
  try {
    const fresh = await openNew(context, `${running.site.base}/`);
    const rec = makeRecorder();
    rec.mode = "pass";
    await stub(fresh.page, rec);
    // The page does not draw the options of the task before the join of S7 and S5, so the boxes
    // are put in as in the other sections. The answer is read from them.
    await addOptions(fresh.page);
    await typeInto(fresh.page, `real answer from ${E}`);
    await fresh.page.check('#options-container input[type="checkbox"][value="A"]');
    const reply = fresh.page.waitForResponse((response) => response.url().endsWith(`/api/tasks/${active.task_id}/submit`), { timeout: 10000 });
    await fresh.page.click("#submit-btn");
    const response = await reply;
    await settle(600);
    const detail = await (await fetch(`${running.oracle.base}/api/tasks/${active.task_id}`)).json();
    const done = detail.task || {};
    check(E, "D-20", "the oracle takes the multipart answer of the Rust page", response.status() === 200, `status ${response.status()}`);
    check(E, "D-20", "the task of the oracle holds the typed text and the chosen option", done.status === "completed" && done.result && done.result.user_input === `real answer from ${E}` && JSON.stringify(done.result.selected_options) === '["A"]', JSON.stringify(done.result || done.status));
    check(E, "S4-real", "no page error on the Rust page", noise(fresh.logs).length === 0, JSON.stringify(noise(fresh.logs)));
  } finally {
    await context.close();
  }
}

// ---- timeline ------------------------------------------------------------------------------

// The old page against its own oracle, in real time. Each scenario has an oracle of its own, so
// the scenarios run side by side and the whole section takes as long as the longest one.
const PROMPT = "请立即调用 interactive_feedback 工具";

async function api(oracle, method, route, body) {
  const response = await fetch(`${oracle.base}${route}`, {
    method,
    headers: body ? { "content-type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
  });
  return { status: response.status, json: await response.json().catch(() => null) };
}

// Records the answers and the extensions that the page sends, with the second they went out,
// counted from `clock.t0`.
function watchRequests(page, clock) {
  const seen = { submits: [], extends: [] };
  page.on("request", (request) => {
    if (request.method() !== "POST") return;
    const url = new URL(request.url());
    const at = (Date.now() - clock.t0) / 1000;
    const task = (/^\/api\/tasks\/([^/]+)\/(submit|extend)$/.exec(url.pathname) || [])[1];
    if (url.pathname.endsWith("/submit")) {
      seen.submits.push({ at, task, fields: parseForm(request.headers()["content-type"], request.postDataBuffer()) });
    } else if (url.pathname.endsWith("/extend")) {
      seen.extends.push({ at, task, body: request.postData() });
    }
  });
  return seen;
}

const field = (submit, name) => {
  const hit = (submit.fields || []).find(([key]) => key === name);
  return hit ? hit[1] : undefined;
};

const near = (value, target, slack) => value !== undefined && value !== null && Math.abs(value - target) <= slack;
const round = (value) => (typeof value === "number" ? Math.round(value * 10) / 10 : value);

// One scenario: an oracle with no task, the old page open on it, and then the tasks of the scenario
// (a list of [id, timeout]). `clock.t0` is the moment the first task was made. The page has
// to show its first task before the scenario runs.
async function timelineScenario(browser, name, tasks, run, { rust = false } = {}) {
  // The Rust page needs the proxy in front of the oracle, so its scenarios start a site.
  const site = rust ? await startSite({ work: path.join(WORK, `timeline-rust-${name}`), lang: "en" }) : null;
  const oracle = rust ? site.oracle : await startOracle({ work: path.join(WORK, `timeline-${name}`) });
  const context = await browser.newContext(CONTEXT_OPTIONS);
  await context.addInitScript(installHelpers);
  try {
    const first = await api(oracle, "GET", "/api/tasks");
    for (const task of first.json.tasks || []) await api(oracle, "POST", `/api/tasks/${task.task_id}/close`);
    const { page, logs } = rust ? await openNew(context, `${site.site.base}/`) : await openOld(context, `${oracle.base}/`);
    const clock = { t0: Date.now() };
    const seen = watchRequests(page, clock);
    for (const [id, timeout] of tasks) {
      const made = await api(oracle, "POST", "/api/tasks", { task_id: id, prompt: `Timeline ${id}`, predefined_options: [], auto_resubmit_timeout: timeout });
      if (made.status !== 200) throw new Error(`the oracle refused the task ${id}: ${made.status}`);
      if (id === tasks[0][0]) clock.t0 = Date.now();
    }
    const [firstId, firstTimeout] = tasks[0];
    // The ring sits in the tab of the task, and the Rust page has no tabs before slice S3. So the
    // Rust page is ready when the box of the task is on screen.
    const ready = await waitFor(async () => (firstTimeout > 0 && !rust ? await page.evaluate((id) => document.getElementById(`countdown-${id}`) !== null, firstId) : await page.isVisible("#feedback-text")), 15000);
    const shownAt = (Date.now() - clock.t0) / 1000;
    const outcome = await run({ page, seen, oracle, clock, logs, ready, shownAt });
    return { ready, shownAt, ...outcome };
  } finally {
    await context.close();
    if (site) site.stop();
    else oracle.stop();
  }
}

const waitFor = async (condition, ms) => {
  for (let waited = 0; waited < ms; waited += 100) {
    if (await condition()) return true;
    await sleep(100);
  }
  return false;
};

// Types one letter a second for `ms` milliseconds. Gives the second of each letter.
async function keepTyping(page, ms, clock) {
  const stamps = [];
  const end = Date.now() + ms;
  while (Date.now() < end) {
    // The box goes away when the task ends, so a click that cannot land ends the typing.
    if (!(await page.isVisible("#feedback-text"))) break;
    const clicked = await page.click("#feedback-text", { timeout: 3000 }).then(() => true, () => false);
    if (!clicked) break;
    await page.keyboard.type("k");
    stamps.push((Date.now() - clock.t0) / 1000);
    await sleep(1000);
  }
  return stamps;
}

async function timelineRun(E, browser, rust) {
  const who = rust ? "Rust" : "old";
  const results = await Promise.all([
    // C-04: an empty box at zero sends the resubmit prompt, once, marked as automatic.
    timelineScenario(browser, "c04", [["tl-a", 10]], async ({ seen, ready }) => {
      await waitFor(() => seen.submits.length > 0, 25000);
      await sleep(3000);
      return { name: "c04", ready, submits: seen.submits, extends: seen.extends };
    }, { rust }),
    // C-04, without a prompt: nothing goes out.
    timelineScenario(browser, "c04b", [["tl-a", 10]], async ({ page, seen, ready }) => {
      await page.route("**/api/get-feedback-prompts", (route) =>
        route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ status: "success", config: { resubmit_prompt: "" } }) }),
      );
      await sleep(18000);
      return { name: "c04b", ready, submits: seen.submits, extends: seen.extends };
    }, { rust }),
    // C-05: typed text near the end asks for one extension at once and goes out about 70 s in.
    timelineScenario(browser, "c05", [["tl-a", 10]], async ({ page, seen, clock, ready, shownAt }) => {
      await typeInto(page, "typed near the end");
      const typedAt = (Date.now() - clock.t0) / 1000;
      await waitFor(() => seen.submits.length > 0, 90000);
      return { name: "c05", ready, shownAt, typedAt, submits: seen.submits, extends: seen.extends };
    }, { rust }),
    // C-06: a failing answer is tried again at most once in 30 s. A countdown that has ended stops
    // its timer, so the next try comes with the next task list. The test makes lists by creating
    // tasks with no countdown: one at 18 s (inside the 30 s) and one at 40 s (outside).
    timelineScenario(browser, "c06", [["tl-a", 10]], async ({ page, seen, oracle, clock, ready }) => {
      await page.route("**/api/tasks/*/submit", (route) => route.fulfill({ status: 500, contentType: "application/json", body: ANSWERS[500].body }));
      const lists = [];
      for (const [at, id] of [[18, "tl-r1"], [40, "tl-r2"]]) {
        await sleep(Math.max(0, at * 1000 - (Date.now() - clock.t0)));
        const made = await api(oracle, "POST", "/api/tasks", { task_id: id, prompt: `Refresh ${id}`, predefined_options: [], auto_resubmit_timeout: 0 });
        lists.push({ id, at: round((Date.now() - clock.t0) / 1000), status: made.status });
      }
      await sleep(5000);
      return { name: "c06", ready, lists, submits: seen.submits, extends: seen.extends };
    }, { rust }),
    // C-08: typing keeps the countdown. The extension is refused, so the page asks again after six
    // seconds. Ten idle seconds end the hold and the text goes out.
    timelineScenario(browser, "c08", [["tl-a", 10]], async ({ page, seen, clock, ready }) => {
      await page.route("**/api/tasks/*/extend", (route) => route.fulfill({ status: 500, contentType: "application/json", body: ANSWERS[500].body }));
      const stamps = await keepTyping(page, 22000, clock);
      await waitFor(() => seen.submits.length > 0, 30000);
      return { name: "c08", ready, stamps, submits: seen.submits, extends: seen.extends };
    }, { rust }),
    // C-09: after 422 extends_limit_reached no more extensions are asked, and the countdown sends
    // the typed text although the typing goes on.
    timelineScenario(browser, "c09", [["tl-a", 10]], async ({ page, seen, clock, ready }) => {
      await page.route("**/api/tasks/*/extend", (route) =>
        route.fulfill({ status: 422, contentType: "application/json", body: JSON.stringify({ success: false, code: "extends_limit_reached", message: "limit" }) }),
      );
      const typing = keepTyping(page, 20000, clock);
      await waitFor(() => seen.submits.length > 0, 30000);
      const stamps = await typing;
      return { name: "c09", ready, stamps, submits: seen.submits, extends: seen.extends };
    }, { rust }),
    // C-07 and C-10: a task in the background is answered at zero, and typing in the task on
    // screen does not extend it.
    timelineScenario(browser, "c07", [["tl-a", 3600], ["tl-b", 10]], async ({ page, seen, clock, ready }) => {
      await typeInto(page, "typed in A");
      const typedAt = (Date.now() - clock.t0) / 1000;
      await waitFor(() => seen.submits.length > 0, 30000);
      await sleep(2500);
      return { name: "c07", ready, typedAt, submits: seen.submits, extends: seen.extends };
    }, { rust }),
    // C-01, C-02, C-03 and C-11: the ring.
    rust ? Promise.resolve({ name: "ring", ready: true, shownAt: 0 }) : timelineScenario(browser, "ring", [["tl-a", 3600], ["tl-none", 0]], async ({ page, ready }) => {
      const read = () =>
        page.evaluate(() => {
          const rings = [...document.querySelectorAll(".countdown-ring")].map((ring) => ({
            id: ring.id,
            number: (ring.querySelector(".countdown-number") || {}).textContent,
            offset: (ring.querySelector("circle") || { getAttribute: () => null }).getAttribute("stroke-dashoffset"),
            hidden: getComputedStyle(ring).display === "none",
          }));
          return rings;
        });
      const first = await read();
      await sleep(3000);
      const second = await read();
      // Hide the page for eight seconds and look at what the ring does meanwhile.
      await page.evaluate(() => {
        window.__writes = 0;
        const ring = document.querySelector(".countdown-ring");
        window.__observer = new MutationObserver((list) => {
          window.__writes += list.length;
        });
        window.__observer.observe(ring, { attributes: true, childList: true, subtree: true, characterData: true });
        Object.defineProperty(document, "hidden", { get: () => true, configurable: true });
        document.dispatchEvent(new Event("visibilitychange"));
      });
      const shown = await read();
      await sleep(8000);
      const writesWhileHidden = await page.evaluate(() => window.__writes);
      const hiddenRead = await read();
      const hiddenNumber = hiddenRead[0] && hiddenRead[0].number;
      await page.evaluate(() => {
        delete document.hidden;
        document.dispatchEvent(new Event("visibilitychange"));
      });
      await sleep(150);
      const back = await read();
      return { name: "ring", ready, first, second, shown, writesWhileHidden, hiddenNumber, back };
    }, { rust }),
  ]);
  const by = Object.fromEntries(results.map((item) => [item.name, item]));
  const prompt = (submit) => field(submit, "feedback_text");
  for (const item of results) check(E, "S4-timeline", `${who} ${item.name}: the page showed its first task before the scenario began`, item.ready, `shown at ${round(item.shownAt)} s`);
  const verdict = (row, name, pass, detail) => check(E, row, name.replace(/^old:/, `${who}:`), pass, detail);

  const c04 = by.c04;
  verdict("C-04", "old: an empty box sends one answer at zero, with the resubmit prompt, no option and auto_resubmit=1", c04.submits.length === 1 && near(c04.submits[0].at, 10, 3) && prompt(c04.submits[0]) === PROMPT && field(c04.submits[0], "selected_options") === "[]" && field(c04.submits[0], "auto_resubmit") === "1" && c04.extends.length === 0, JSON.stringify({ at: round(c04.submits[0] && c04.submits[0].at), fields: c04.submits[0] && c04.submits[0].fields, extends: c04.extends.length }));
  verdict("C-04", "old: with no prompt nothing goes out at zero", by.c04b.submits.length === 0 && by.c04b.extends.length === 0, JSON.stringify(by.c04b));

  const c05 = by.c05;
  verdict("C-05", "old: typed text near the end asks for one extension of 60 s at once", c05.extends.length === 1 && JSON.parse(c05.extends[0].body).seconds === 60 && JSON.parse(c05.extends[0].body).reason === "typing" && near(c05.extends[0].at, c05.typedAt, 2), JSON.stringify({ typedAt: round(c05.typedAt), extends: c05.extends.map((item) => ({ at: round(item.at), body: item.body })) }));
  verdict("C-05", "old: the typed text goes out about 70 s in, with no auto_resubmit", c05.submits.length === 1 && near(c05.submits[0].at, 70, 3) && prompt(c05.submits[0]) === "typed near the end" && field(c05.submits[0], "auto_resubmit") === undefined, JSON.stringify({ at: round(c05.submits[0] && c05.submits[0].at), fields: c05.submits[0] && c05.submits[0].fields }));

  const c06 = by.c06;
  const tries = c06.submits.map((item) => item.at);
  const gaps = tries.slice(1).map((at, index) => at - tries[index]);
  verdict("C-06", "old: the first answer goes out at zero and fails", tries.length >= 1 && near(tries[0], 8, 3) && c06.lists.every((item) => item.status === 200), JSON.stringify({ tries: tries.map(round), lists: c06.lists }));
  verdict("C-06", "old: a new task list inside 30 s of a try starts no second try", tries.every((at) => !(at > tries[0] + 0.5 && at < tries[0] + 29.5)), JSON.stringify({ tries: tries.map(round), lists: c06.lists.map((item) => item.at) }));
  verdict("C-06", "old: a new task list after 30 s starts one more try, no more than one", tries.length === 2 && gaps.every((gap) => gap >= 29.5) && near(tries[1], 40, 3), JSON.stringify({ tries: tries.map(round), gaps: gaps.map(round) }));

  const c08 = by.c08;
  const apart = c08.extends.slice(1).map((item, index) => item.at - c08.extends[index].at);
  const lastKey = c08.stamps[c08.stamps.length - 1];
  verdict("C-08", "old: refused extensions are asked again at least 6 s apart", c08.extends.length >= 3 && apart.every((gap) => gap >= 5.9 && gap <= 8.5), JSON.stringify({ extends: c08.extends.map((item) => round(item.at)), apart: apart.map(round) }));
  verdict("C-08", "old: ten idle seconds end the hold and the typed text goes out", c08.submits.length === 1 && near(c08.submits[0].at, lastKey + 10, 2.5) && c08.extends.every((item) => item.at <= lastKey + 10), JSON.stringify({ lastKey: round(lastKey), submit: round(c08.submits[0] && c08.submits[0].at), lastExtend: round(c08.extends[c08.extends.length - 1] && c08.extends[c08.extends.length - 1].at) }));

  const c09 = by.c09;
  verdict("C-09", "old: after a 422 extends_limit_reached there is one request and the countdown sends the typed text at zero", c09.extends.length === 1 && c09.submits.length === 1 && near(c09.submits[0].at, 10, 3) && (prompt(c09.submits[0]) || "").startsWith("k") && field(c09.submits[0], "auto_resubmit") === undefined, JSON.stringify({ extends: c09.extends.map((item) => round(item.at)), submit: round(c09.submits[0] && c09.submits[0].at), text: prompt(c09.submits[0] || { fields: [] }) }));

  const c07 = by.c07;
  const answeredB = c07.submits.filter((item) => item.task === "tl-b");
  verdict("C-07", "old: a task in the background is answered at zero", answeredB.length >= 1 && near(answeredB[0].at, 10, 3), JSON.stringify(c07.submits.map((item) => ({ task: item.task, at: round(item.at), fields: item.fields }))));
  verdict("C-10", "old: typing in task A does not extend task B", c07.extends.filter((item) => item.task === "tl-b").length === 0, JSON.stringify(c07.extends));

  if (!rust) {
    const ring = by.ring;
    const active = (list) => list.find((item) => item.id === "countdown-tl-a");
    const dropped = active(ring.first) && active(ring.second) ? Number(active(ring.first).number) - Number(active(ring.second).number) : null;
    verdict("C-01", "old: the number of the ring falls one a second", dropped !== null && dropped >= 2 && dropped <= 4, JSON.stringify({ first: ring.first, second: ring.second }));
    verdict("C-02", "old: a task with no countdown has no ring", ring.first.every((item) => !/tl-none/.test(item.id || "")), JSON.stringify(ring.first));
    verdict("C-11", "old: the ring is not written while the page is hidden", ring.writesWhileHidden === 0, JSON.stringify({ writes: ring.writesWhileHidden }));
    const hiddenStart = active(ring.shown);
    const returned = active(ring.back);
    verdict("C-03", "old: on return the number has caught up with the deadline", hiddenStart && returned && Number(hiddenStart.number) - Number(returned.number) >= 7, JSON.stringify({ shown: hiddenStart && hiddenStart.number, back: returned && returned.number, hiddenNumber: ring.hiddenNumber }));
  }
  fs.mkdirSync(WORK, { recursive: true });
  fs.writeFileSync(path.join(WORK, `timeline-${who}-${E}.json`), JSON.stringify(by, null, 2));
}


const timelineSection = (E, browser) => timelineRun(E, browser, false);
const rustTimelineSection = (E, browser) => timelineRun(E, browser, true);

const SECTIONS = {
  start: startSection,
  keys: keysSection,
  answer: answerSection,
  modes: modesSection,
  ime: imeSection,
  failures: failuresSection,
  close: closeSection,
  real: realSection,
  timeline: timelineSection,
  "rust-timeline": rustTimelineSection,
};

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  const running = await startSite({ work: WORK, lang: "en" });
  try {
    for (const engine of ENGINES) {
      const browser = await playwright[engine].launch();
      try {
        for (const [name, run] of Object.entries(SECTIONS)) {
          if (ONLY && !ONLY.split(",").includes(name)) continue;
          // The timeline of the old page does not depend on the engine, so it runs once.
          if (name === "timeline" && engine !== ENGINES[0]) continue;
          try {
            await run(engine, browser, running);
          } catch (error) {
            const first = String((error && error.stack) || error).split("\n").slice(0, 3).join(" | ");
            check(engine, `S4-${name}`, `the section ${name} ran to its end`, false, first);
          }
        }
      } finally {
        await browser.close();
      }
    }
  } finally {
    running.stop();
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
