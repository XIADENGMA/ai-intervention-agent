#!/usr/bin/env node
// Browser test of the copy buttons of the page, in Chromium and WebKit (job gap-page-b).
//
// The Python tests of the copy buttons read or run the old scripts: `test_copy_buttons_one_clipboard_path_r810.py`,
// `test_copy_code_without_clipboard_api_r808.py`, `test_copy_button_feedback_timer_r744.py`,
// `test_copy_button_label_i18n_r773.py`, `test_feat_one_click_copy_taskid.py` and
// `test_feat_mining2_session_link_copy.py`. They go away at the cutover with the scripts. This
// script runs the same situations on the old page and on the Rust page, and compares what each
// of them did. A row that the two pages answer alike and that the Python test states is a lock
// of that test.
//
// What it does:
//   1. Starts the Python oracle and a proxy in front of it, one pair for each engine. The proxy
//      serves the Rust page at `site.base`. The oracle serves the old page at `oracle.base`. Both
//      pages talk to the same oracle, so a task that the script makes shows on both. The engines
//      do not share a site, because the tasks keep their ids and the old page keeps the language
//      that a section gave it. Section `submit` has a site of its own too (see "The limit of the oracle").
//   2. Sections `code` and `tabs` put a clipboard double into the page (a Clipboard API that
//      works, refuses, throws, has no `writeText` or is not there at all, and an `execCommand`
//      that works, refuses or throws), do the gesture, and read what the page wrote, which
//      helper it made, what it did with the focus and the selection, and what the button or the
//      tab showed.
//   3. Section `words` changes the language of the page under a button that already exists, and
//      puts markup in the words of the locale file.
//   4. Section `held` runs on a server whose language is `auto`, so that the page has no table of
//      its own. It holds the request for the locale file back while the code block of a task is
//      drawn, reads the button, and lets the file through. It starts a server of its own.
//
// The limit of the oracle: the route that activates a task answers 60 calls in a window that starts on
// the wall-clock minute. A click on a label of a tab makes each page post `/api/tasks/<id>/activate`,
// also when the tab is already the active one. Section `tabs` clicks 6 times for each page and cell
// (a click, a double click, a Shift double click and a click), so its 5 cells and 2 pages make exactly
// 60 calls. Section `submit` used to follow on the same oracle. When `tabs` had lain inside one window,
// the click of `submit` was the 61st call, the oracle answered 429 (`rate_limit_exceeded`), the Rust
// page stayed on `gb-one`, and its send went to the wrong task. So `submit` starts a server of its own,
// and `tabs` waits for a new window when the calls that are left in this one would not cover a cell.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   node tools/browser/g_page_b.mjs [--engine chromium|webkit] [--only code,timers,tabs,submit,words,markup,held] [--out FILE]

import fs from "node:fs";
import path from "node:path";
import { isDeepStrictEqual } from "node:util";

import { FIXED_NONCE, REPO, allowNoise, captureConsole, fetchReadable, loadPlaywright, makeShell, openPage, renderCurrentPage, skipWithoutOracle, sleep, startOracle, startProxy, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects, and the line of a failed request is named with its route (`@ <path>`), so the
// failure of any other request stays a finding. A line that no pattern names is listed at the end
// and counts as a finding.
// The `submit` section makes the server answer 500 to the send of a task. Both pages talk to one
// oracle and so share its one active task, and the Rust page may send either of the two tasks.
allowNoise(/^Failed to load resource: the server responded with a status of 500 \(Internal Server Error\) @ \/api\/tasks\/gb-sub-(?:old|rust)\/submit$/, "the submit section makes the server answer 500 to the send of a task");
allowNoise(/^Notification prompting can only be done from a user gesture\.$/, "both pages ask for the permission at the start, and WebKit refuses a request that no gesture made");

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-gpageb-browser";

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
const APP_URL = `/static/js/wasm/app.js?v=${VERSION}`;

const results = [];
// A passing check prints its name only. The report file keeps the detail of every check.
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${!pass && detail ? `  (${detail})` : ""}`);
}

const show = (value) => JSON.stringify(value);
const same = (left, right) => isDeepStrictEqual(left, right);

// The shell of the Rust page, made from the page of the oracle: `makeShell` strips every script,
// and the three that the template of the Rust page keeps are put back where they were.
const KEEP = ["mathjax-loader.js", "marked.js", "prism.min.js"];
function renderShell(html, csp, version) {
  const kept = [];
  const marked = html.replace(/<script\b[^>]*\bsrc="[^"]*"[^>]*>\s*<\/script>/g, (tag) => {
    if (!KEEP.some((file) => tag.includes(`/static/js/${file}`))) return tag;
    kept.push(tag);
    return `<!--gb-keep-${kept.length - 1}-->`;
  });
  const shell = makeShell(marked, csp, version);
  const original = /nonce-([A-Za-z0-9_-]+)/.exec(csp)[1];
  let out = shell.html;
  kept.forEach((tag, index) => {
    out = out.replace(`<!--gb-keep-${index}-->`, tag.split(original).join(FIXED_NONCE));
  });
  return { html: out, csp: shell.csp };
}

// The first 68 lines of `mathjax-loader.js`: what the Rust page needs of it.
const TRIMMED_MATHJAX = `${fs.readFileSync(path.join(REPO, "src/ai_intervention_agent/static/js/mathjax-loader.js"), "utf8").split("\n").slice(0, 68).join("\n")}\n`;

// `lang` is the language that the server writes into the page. With `en` the page carries its own
// table. With `auto` it carries none and asks for the file of the language of the browser.
async function startSite(work, { lang = "en", prompt = "# Hello" } = {}) {
  const oracle = await startOracle({ work, prompt, options: "A|||B" });
  try {
    const site = await startProxy(oracle, { serveProduct: true });
    await oracle.render(lang);
    const { html, csp } = await renderCurrentPage(lang);
    site.state.shells.set("auto", renderShell(html, csp, VERSION));
    const createTask = async (id) => {
      const answer = await fetch(`${oracle.base}/api/tasks`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ task_id: id, prompt: `Prompt of ${id}`, predefined_options: ["A", "B"], predefined_options_defaults: [false, false], auto_resubmit_timeout: 0 }),
      });
      if (answer.status !== 200 && answer.status !== 201) throw new Error(`the oracle refused the task ${id}: ${answer.status}`);
    };
    return {
      oracle,
      site,
      createTask,
      stop: () => {
        site.close();
        oracle.stop();
      },
    };
  } catch (error) {
    oracle.stop();
    throw error;
  }
}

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
  await sleep(900);
  return { page, logs };
}

const call = (page, name, ...rest) =>
  page.evaluate(
    async ({ appUrl, name, rest }) => {
      const glue = await import(appUrl);
      return glue[name](...rest);
    },
    { appUrl: APP_URL, name, rest },
  );

// A Rust page and an old page, each in a context of its own so that the caches do not mix.
// `patch` can change a locale file for both of them.
async function openPair(browser, running, { patch = null } = {}) {
  const make = async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block" });
    if (browser.browserType().name() === "chromium") await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    if (patch) {
      await context.route(/\/static\/locales\/(en|zh-CN)\.json/, async (route) => {
        const response = await fetchReadable(route);
        const body = await response.json();
        patch(body, /zh-CN/.test(route.request().url()) ? "zh-CN" : "en");
        // The headers of the answer name an encoding that the new body does not have.
        await route.fulfill({ status: 200, contentType: "application/json; charset=utf-8", body: JSON.stringify(body) });
      });
    }
    return context;
  };
  const freshContext = await make();
  const oldContext = await make();
  await freshContext.route("**/static/js/mathjax-loader.js*", (route) => route.fulfill({ status: 200, contentType: "text/javascript; charset=utf-8", body: TRIMMED_MATHJAX }));
  const fresh = await openPage(freshContext, `${running.site.base}/`);
  await sleep(600);
  const old = await openOld(oldContext, `${running.oracle.base}/`);
  await call(fresh.page, "description_probe");
  return {
    fresh: { ...fresh, context: freshContext },
    old: { ...old, context: oldContext },
    both: (fn, arg) => Promise.all([fresh.page.evaluate(fn, arg), old.page.evaluate(fn, arg)]),
    close: async () => {
      await freshContext.close();
      await oldContext.close();
    },
  };
}

// A Rust page and an old page whose locale files are held back. A page with the language `auto`
// asks for the file of the language of the browser, and a task is drawn while that request waits.
// `release()` lets every held request through. `asked` lists what each page asked for.
async function openHeldPair(browser, running, { locale }) {
  let open;
  const gate = new Promise((resolve) => {
    open = resolve;
  });
  const asked = { rust: [], old: [] };
  const make = async (side) => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale, serviceWorkers: "block" });
    if (browser.browserType().name() === "chromium") await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await context.route(/\/static\/locales\/[^/?]+\.json/, async (route) => {
      asked[side].push(new URL(route.request().url()).pathname);
      await gate;
      await route.continue();
    });
    return context;
  };
  const freshContext = await make("rust");
  const oldContext = await make("old");
  await freshContext.route("**/static/js/mathjax-loader.js*", (route) => route.fulfill({ status: 200, contentType: "text/javascript; charset=utf-8", body: TRIMMED_MATHJAX }));
  // The Rust page does not say that it started before its table is there, so nothing waits for it.
  const fresh = await openPage(freshContext, `${running.site.base}/`, { waitStarted: false });
  const old = await openOld(oldContext, `${running.oracle.base}/`);
  return {
    fresh: { ...fresh, context: freshContext },
    old: { ...old, context: oldContext },
    asked,
    release: () => open(),
    both: (fn, arg) => Promise.all([fresh.page.evaluate(fn, arg), old.page.evaluate(fn, arg)]),
    close: async () => {
      open();
      await freshContext.close();
      await oldContext.close();
    },
  };
}

// A box on a stage that is fixed to the window, with `text` rendered into it on both pages.
function makeBox(id) {
  const stale = document.getElementById(id);
  if (stale) stale.remove();
  let stage = document.getElementById("gb-stage");
  if (!stage) {
    stage = document.createElement("div");
    stage.id = "gb-stage";
    stage.style.cssText = "position:fixed;left:0;top:0;width:672px;max-height:100vh;overflow:auto;z-index:2147483000;background:#fff;";
    document.body.appendChild(stage);
  }
  const box = document.createElement("div");
  box.id = id;
  box.style.cssText = "width:640px;padding:4px;background:#fff;color:#000;font:16px/1.5 Helvetica,Arial,sans-serif;position:relative;";
  stage.appendChild(box);
  return true;
}

const BLOCK = "```\nline one\nline two\n```";

async function renderBoth(pair, id, text = BLOCK) {
  await pair.both(makeBox, id);
  await Promise.all([
    call(pair.fresh.page, "description_render", id, text),
    pair.old.page.evaluate(([id, text]) => renderMarkdownContent(document.getElementById(id), text, true), [id, text]),
  ]);
  await Promise.all([pair.fresh.page, pair.old.page].map((page) => page.waitForSelector(`#${id} .copy-button`, { timeout: 15000 })));
}

// Puts the doubles in the page, clicks the button of the box, and reports what happened. The page
// holds an input that has the focus and a paragraph that the reader selected, so that what the
// copy does to them can be seen.
async function copyRun({ selector, api, exec }) {
  const written = [];
  const execs = [];
  const apis = {
    ok: () => ({ writeText: async (text) => void written.push(String(text)) }),
    refused: () => ({
      writeText: (text) => {
        written.push(`refused:${text}`);
        return Promise.reject(new Error("denied"));
      },
    }),
    throws: () => ({
      writeText: (text) => {
        written.push(`threw:${text}`);
        throw new Error("at once");
      },
    }),
    missing: () => ({}),
    none: () => undefined,
  };
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: apis[api]() });
  document.execCommand = (command) => {
    const helper = document.activeElement;
    execs.push({
      command,
      tag: helper ? helper.tagName : null,
      value: helper && helper.tagName === "TEXTAREA" ? helper.value : null,
      readonly: helper ? helper.getAttribute("readonly") : null,
      position: helper ? helper.style.position : null,
      offscreen: helper ? [helper.style.top, helper.style.left] : null,
      attached: helper ? document.body.contains(helper) : null,
      selected: helper && helper.tagName === "TEXTAREA" ? [helper.selectionStart, helper.selectionEnd] : null,
      insideEvent: window.event ? window.event.type : null,
    });
    if (exec === "throws") throw new Error("command");
    return exec === "true";
  };
  const probe = document.createElement("input");
  probe.id = "focus-probe";
  document.body.appendChild(probe);
  probe.focus();
  const words = document.createElement("p");
  words.id = "selected-words";
  words.textContent = "some words that the reader selected";
  document.body.appendChild(words);
  const range = document.createRange();
  range.selectNodeContents(words);
  getSelection().removeAllRanges();
  getSelection().addRange(range);
  const button = document.querySelector(selector);
  const before = document.querySelectorAll("textarea").length;
  const heldBefore = getSelection().rangeCount ? getSelection().getRangeAt(0).toString() : "";
  button.click();
  const sync = execs.length;
  await new Promise((resolve) => setTimeout(resolve, 300));
  const seen = {
    sync,
    written,
    execs,
    state: button.className,
    leftover: document.querySelectorAll("textarea").length - before,
    heldBefore,
    focused: document.activeElement ? document.activeElement.id : null,
    // With a text field in focus some engines answer `String(getSelection())` with the text of the
    // field, so the range is read instead.
    selected: getSelection().rangeCount ? getSelection().getRangeAt(0).toString() : "",
  };
  probe.remove();
  words.remove();
  getSelection().removeAllRanges();
  return seen;
}

// The matrix of what the browser lets the page do, and what each cell must give.
const COPY_CELLS = [
  { name: "a working API is used alone", api: "ok", exec: "true", want: (run) => run.written.length === 1 && run.execs.length === 0 && run.state === "copy-button copied" },
  { name: "a refused write falls back to the selection", api: "refused", exec: "true", want: (run) => run.written.length === 1 && run.execs.length === 1 && run.state === "copy-button copied" },
  { name: "a refused write and a refused command show the failure", api: "refused", exec: "false", want: (run) => run.execs.length === 1 && run.state === "copy-button error" },
  { name: "a write that throws at once falls back to the selection", api: "throws", exec: "true", want: (run) => run.execs.length === 1 && run.state === "copy-button copied" },
  { name: "a clipboard object without writeText counts as missing", api: "missing", exec: "true", want: (run) => run.written.length === 0 && run.execs.length === 1 && run.state === "copy-button copied" },
  { name: "with no clipboard the selection copy runs inside the click", api: "none", exec: "true", want: (run) => run.sync === 1 && run.execs[0].insideEvent === "click" && run.state === "copy-button copied" },
  { name: "with no clipboard a refused command shows the failure", api: "none", exec: "false", want: (run) => run.execs.length === 1 && run.state === "copy-button error" },
  { name: "with no clipboard a command that throws shows the failure and no error", api: "none", exec: "throws", want: (run) => run.execs.length === 1 && run.state === "copy-button error" },
  { name: "a refused write and a command that throws show the failure", api: "refused", exec: "throws", want: (run) => run.execs.length === 1 && run.state === "copy-button error" },
];

// r808, r810 (the task helper and the LAN button run the same two paths), r744 (the failure look).
async function codeSection(E, browser, running) {
  const pair = await openPair(browser, running);
  try {
    for (const [at, cell] of COPY_CELLS.entries()) {
      const id = `cell${at}`;
      await renderBoth(pair, id);
      const selector = `#${id} .copy-button`;
      const [rust, old] = await pair.both(copyRun, { selector, api: cell.api, exec: cell.exec });
      const code = (run) => run.execs.map((entry) => entry.value).concat(run.written);
      check(E, "r808", `code button: ${cell.name}: both pages do the same`, same(rust, old), same(rust, old) ? "" : `rust ${show(rust)} old ${show(old)}`);
      check(E, "r808", `code button: ${cell.name}: the cell states the Python expectation`, cell.want(rust) && code(rust).every((text) => /line one\nline two/.test(text)), show(rust));
      if (rust.execs.length > 0) {
        const call = rust.execs[0];
        check(E, "r808", `code button: ${cell.name}: the helper is a read-only fixed text area, off screen, with its text selected, and nothing stays`, call.command === "copy" && call.tag === "TEXTAREA" && call.readonly === "" && call.position === "fixed" && call.offscreen[0] === "-1000px" && call.offscreen[1] === "-1000px" && call.attached && call.selected[0] === 0 && call.selected[1] === call.value.length && rust.leftover === 0, show(call));
        check(E, "r808", `code button: ${cell.name}: the focus of the page comes back`, rust.focused === "focus-probe" && old.focused === "focus-probe", show({ rust: rust.focused, old: old.focused }));
        // WebKit hands out live ranges, so a saved range follows the selection of the helper and
        // comes back empty. The old page restores the selection the same way and loses it the same
        // way, so there the Rust page is held to the old page.
        const held = "some words that the reader selected";
        const selectionBack = E === "webkit" ? rust.selected === old.selected : rust.selected === held && old.selected === held;
        check(E, "r808", `code button: ${cell.name}: the selection of the page comes back${E === "webkit" ? " as on the old page" : ""}`, selectionBack, show({ rust: rust.selected, old: old.selected, heldBefore: rust.heldBefore }));
      }
    }
  } finally {
    await pair.close();
  }
}

const inPage = {
  // What a button of a code block shows now.
  button: (selector) => {
    const button = document.querySelector(selector);
    const mark = button.querySelector("[data-i18n]");
    return {
      html: button.innerHTML.replace(/<svg[\s\S]*?<\/svg>/g, "<svg/>"),
      label: mark ? mark.textContent : null,
      key: mark ? mark.getAttribute("data-i18n") : null,
      name: button.getAttribute("aria-label"),
      bound: button.getAttribute("data-i18n-aria-label"),
      cls: button.className,
    };
  },
  language: (lang) => {
    const select = document.getElementById("language-select");
    select.value = lang;
    select.dispatchEvent(new Event("change", { bubbles: true }));
    return select.value;
  },
  // The Clipboard API works, or refuses, and the command refuses. Then the button is clicked.
  click: ({ selector, mode }) => {
    const works = mode === "ok";
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: () => (works ? Promise.resolve() : Promise.reject(new Error("denied"))) } });
    document.execCommand = () => works;
    document.querySelector(selector).click();
    return true;
  },
  // The click, the second click inside the window, and what the button was at each change.
  twice: async (selector) => {
    const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async () => {} } });
    const button = document.querySelector(selector);
    const t0 = performance.now();
    const seen = [];
    new MutationObserver(() => seen.push({ at: Math.round(performance.now() - t0), cls: button.className })).observe(button, { attributes: true, childList: true, subtree: true, characterData: true });
    button.click();
    await wait(1200);
    button.click();
    await wait(2800);
    return seen;
  },
  // A copy that fails, and a copy that works right after it.
  flip: async (selector) => {
    const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    const button = document.querySelector(selector);
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: () => Promise.reject(new Error("denied")) } });
    document.execCommand = () => false;
    button.click();
    await wait(300);
    const afterFailure = button.className;
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async () => {} } });
    button.click();
    await wait(300);
    const afterSuccess = button.className;
    await wait(2100);
    return { afterFailure, afterSuccess, idle: button.className };
  },
};

// r744 (the web page half): the feedback timer of the button of a code block.
async function timersSection(E, browser, running) {
  const pair = await openPair(browser, running);
  try {
    await renderBoth(pair, "tm1");
    await renderBoth(pair, "tm2");
    const [rust, old] = await pair.both(inPage.twice, "#tm1 .copy-button");
    const idleAt = (seen) => seen.find((entry) => entry.cls === "copy-button" && entry.at > 300)?.at ?? null;
    const early = (seen) => seen.filter((entry) => entry.cls === "copy-button" && entry.at > 300 && entry.at < 2900).length;
    const ok = (seen) => idleAt(seen) !== null && idleAt(seen) > 3000 && idleAt(seen) < 3700 && early(seen) === 0 && seen[0].cls === "copy-button copied";
    check(E, "r744", "a second click inside the window starts the 2 s count again, and the first timer never restores the label", ok(rust) && ok(old), `rust ${show(rust)} old ${show(old)}`);

    const [flipRust, flipOld] = await pair.both(inPage.flip, "#tm2 .copy-button");
    const want = { afterFailure: "copy-button error", afterSuccess: "copy-button copied", idle: "copy-button" };
    check(E, "r744", "a failed copy shows the error, a success right after it replaces the error, and the button goes back to idle", same(flipRust, want) && same(flipOld, want), `rust ${show(flipRust)} old ${show(flipOld)}`);
  } finally {
    await pair.close();
  }
}

// r773: the words of the button follow the language, and are text.
async function wordsSection(E, browser, running) {
  const pair = await openPair(browser, running);
  try {
    await renderBoth(pair, "lw1");
    const pick = (read) => ({ label: read.label, key: read.key, name: read.name, bound: read.bound });
    const first = await pair.both(inPage.button, "#lw1 .copy-button");
    const english = { label: "Copy code", key: "page.copyCode", name: "Copy code", bound: "page.copyCode" };
    check(E, "r773", "a button built in English names its label and its name in English and is marked for the translation pass", same(pick(first[0]), english) && same(pick(first[1]), english), show(first.map(pick)));

    await pair.both(inPage.language, "zh-CN");
    await sleep(1500);
    const second = await pair.both(inPage.button, "#lw1 .copy-button");
    const chinese = { label: "复制代码", key: "page.copyCode", name: "复制代码", bound: "page.copyCode" };
    check(E, "r773", "a language switch translates the label and the name of a button that already exists", same(pick(second[0]), chinese) && same(pick(second[1]), chinese), show(second.map(pick)));

    await pair.both(inPage.click, { selector: "#lw1 .copy-button", mode: "ok" });
    await sleep(300);
    const copied = await pair.both(inPage.button, "#lw1 .copy-button");
    check(E, "r773", "the feedback of a click is read in the language of the moment, and a copy says Copied in words", copied.every((read) => read.html.includes("已复制") && !read.html.includes("page.copied") && read.cls === "copy-button copied"), show(copied.map((read) => read.html)));
    await sleep(2200);
    const restored = await pair.both(inPage.button, "#lw1 .copy-button");
    check(E, "r773", "the label comes back in the language of the moment and never as a key", restored.every((read) => read.label === "复制代码" && read.cls === "copy-button"), show(restored.map(pick)));

    await renderBoth(pair, "lw2");
    await pair.both(inPage.click, { selector: "#lw2 .copy-button", mode: "ok" });
    await sleep(300);
    const during = await pair.both(inPage.button, "#lw2 .copy-button");
    await pair.both(inPage.language, "en");
    await sleep(1500);
    const afterSwitch = await pair.both(inPage.button, "#lw2 .copy-button");
    check(E, "r773", "a language switch during the feedback leaves the feedback alone", same(during[0].html, afterSwitch[0].html) && same(during[1].html, afterSwitch[1].html) && during.every((read) => read.html.includes("已复制")), show({ during: during.map((read) => read.html), afterSwitch: afterSwitch.map((read) => read.html) }));
    await sleep(800);
    const idle = await pair.both(inPage.button, "#lw2 .copy-button");
    check(E, "r773", "the label that comes back after a switch is in the new language", idle.every((read) => read.label === "Copy code" && read.name === "Copy code"), show(idle.map(pick)));

    await renderBoth(pair, "lw3");
    await pair.both(inPage.click, { selector: "#lw3 .copy-button", mode: "refuse" });
    await sleep(300);
    const failed = await pair.both(inPage.button, "#lw3 .copy-button");
    check(E, "r773", "a failed copy names the failure in words and never as a key", failed.every((read) => read.html.includes("Copy failed") && !read.html.includes("page.copyFailed") && read.cls === "copy-button error"), show(failed.map((read) => read.html)));
  } finally {
    await pair.close();
  }
}

// The doubles of the tabs section, and what they keep: what the page wrote to the clipboard, what
// it asked of the selection copy, which labels flashed, and how many double clicks reached the
// document. The observers are put in once. Every gesture clears the lists first.
function tabInstall({ api, exec }) {
  const state = (window.__gbTabs = window.__gbTabs || { once: false, written: [], execs: [], flashes: [], docDouble: 0, prevented: [] });
  if (!state.once) {
    state.once = true;
    document.addEventListener("dblclick", () => {
      state.docDouble += 1;
    });
    // The page may cancel the default action while the event travels. The flag stays readable
    // after the event is done.
    window.addEventListener("dblclick", (event) => setTimeout(() => state.prevented.push(event.defaultPrevented), 0), true);
    new MutationObserver((records) => {
      for (const record of records) {
        const target = record.target;
        if (!target.hasAttribute || !target.hasAttribute("data-copyable-task-id")) continue;
        const kind = target.classList.contains("copy-flash-ok") ? "ok" : target.classList.contains("copy-flash-err") ? "err" : "none";
        state.flashes.push({ t: performance.now(), kind });
      }
    }).observe(document, { attributes: true, attributeFilter: ["class"], subtree: true });
  }
  const apis = {
    ok: () => ({ writeText: async (text) => void state.written.push(String(text)) }),
    refused: () => ({
      writeText: (text) => {
        state.written.push(`refused:${text}`);
        return Promise.reject(new Error("denied"));
      },
    }),
    none: () => undefined,
  };
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: apis[api]() });
  document.execCommand = (command) => {
    const helper = document.activeElement;
    state.execs.push({
      command,
      tag: helper ? helper.tagName : null,
      value: helper && helper.tagName === "TEXTAREA" ? helper.value : null,
      insideEvent: window.event ? window.event.type : null,
    });
    return exec === "true";
  };
  return true;
}

function tabClear() {
  const state = window.__gbTabs;
  state.written.length = 0;
  state.execs.length = 0;
  state.flashes.length = 0;
  state.prevented.length = 0;
  state.docDouble = 0;
  return true;
}

function tabRead() {
  const state = window.__gbTabs;
  const own = (text) => String(text).split(location.origin).join("<origin>");
  const runs = [];
  for (const entry of state.flashes) if (!runs.length || runs[runs.length - 1].kind !== entry.kind) runs.push(entry);
  // A flash lasts from its first write of the class to the first write of the next state.
  const lasted = runs.flatMap((entry, at) => (entry.kind === "none" || !runs[at + 1] ? [] : [Math.round(runs[at + 1].t - entry.t)]));
  const toast = document.getElementById("_aiia-toast");
  return {
    written: state.written.map(own),
    execs: state.execs.map((entry) => ({ ...entry, value: entry.value === null ? null : own(entry.value) })),
    flashes: runs.map((entry) => entry.kind),
    lasted,
    docDouble: state.docDouble,
    prevented: state.prevented.slice(),
    toast: toast && Number.parseFloat(toast.style.opacity || "0") > 0.5 ? toast.textContent : null,
    status: (document.getElementById("status-message")?.textContent ?? "").trim(),
    active: document.querySelector("#task-tabs .task-tab.active:not(.task-tab-exit)")?.getAttribute("data-task-id") ?? null,
  };
}

const tabLabel = (id) => `#task-tabs .task-tab[data-task-id="${id}"] .task-tab-text`;

// Calls to `/api/tasks/<id>/activate` that the oracle still allows in its window, read from the answers
// of both pages (they count against one oracle). `spend(n)` returns when n more calls fit.
const ACTIVATE = /\/api\/tasks\/[^/]+\/activate$/;
function watchActivations(...pages) {
  const last = { remaining: null, resetAt: 0 };
  for (const page of pages) {
    page.context().on("response", (response) => {
      if (!ACTIVATE.test(new URL(response.url()).pathname)) return;
      const headers = response.headers();
      const remaining = Number(headers["x-ratelimit-remaining"]);
      const reset = Number(headers["x-ratelimit-reset"]);
      if (Number.isFinite(remaining) && Number.isFinite(reset)) {
        last.remaining = remaining;
        last.resetAt = reset * 1000;
      }
    });
  }
  return {
    last,
    async spend(needed) {
      const waitMs = last.resetAt - Date.now();
      if (last.remaining === null || waitMs <= 0 || last.remaining >= needed) return 0;
      await sleep(waitMs + 300);
      return waitMs + 300;
    },
  };
}

// One gesture on a label, and what the page did with it. The toast is read while it shows.
async function tabGesture(page, selector, action) {
  await page.evaluate(tabClear);
  await action(page, selector);
  await sleep(450);
  const early = await page.evaluate(tabRead);
  await sleep(700);
  const late = await page.evaluate(tabRead);
  return { ...late, toast: early.toast, status: early.status };
}

// A page and cell: a click on gb-two, a double click and a Shift double click on gb-two, a click on gb-one.
const TAB_ACTIVATIONS = 1 + 2 + 2 + 1;
// Calls that stay in hand, so that a call that a page makes on its own does not meet the limit.
const TAB_ACTIVATION_MARGIN = 4;

const TAB_CELLS = [
  { name: "a working clipboard is used alone", api: "ok", exec: "true", ok: true },
  { name: "a refused write falls back to the selection", api: "refused", exec: "true", ok: true },
  { name: "a refused write and a refused command show the failure", api: "refused", exec: "false", ok: false },
  { name: "without a clipboard the selection copy runs inside the double click", api: "none", exec: "true", ok: true },
  { name: "without a clipboard a refused command shows the failure", api: "none", exec: "false", ok: false },
];

// What the Python tests of the label of a tab say about one gesture.
function tabWanted(cell, text, read, words) {
  const written = cell.api === "none" ? [] : [cell.api === "ok" ? text : `refused:${text}`];
  const execs = cell.api === "ok" ? 0 : 1;
  return (
    same(read.written, written) &&
    read.execs.length === execs &&
    (execs === 0 || (read.execs[0].command === "copy" && read.execs[0].value === text)) &&
    (cell.api !== "none" || read.execs[0].insideEvent === "dblclick") &&
    same(read.flashes, [cell.ok ? "ok" : "err", "none"]) &&
    read.lasted.length === 1 &&
    read.lasted[0] > 450 &&
    read.lasted[0] < 900 &&
    // A success shows a toast, and a failure writes the status line.
    (cell.ok ? typeof read.toast === "string" && read.toast.includes(words.copied) : read.status.includes(words.failed)) &&
    read.docDouble === 0 &&
    read.active === "gb-two"
  );
}

// The copy of a task id or a link to the task from the label of its tab: feat_one_click_copy_taskid,
// feat_mining2_session_link_copy, feat_copy_hint_tooltip, and the task helper of r810.
async function tabsSection(E, browser, running) {
  await running.createTask("gb-one");
  await running.createTask("gb-two");
  const pair = await openPair(browser, running);
  try {
    const locale = JSON.parse(fs.readFileSync(path.join(REPO, "src/ai_intervention_agent/static/locales/en.json"), "utf8"));
    const words = { copied: locale.status.copied, failed: locale.status.copyFailed };
    const sides = { rust: pair.fresh.page, old: pair.old.page };
    for (const page of Object.values(sides)) await page.waitForSelector(tabLabel("gb-two"), { timeout: 15000 });
    await sleep(600);
    const activations = watchActivations(sides.rust, sides.old);

    const marks = {};
    for (const [name, page] of Object.entries(sides)) {
      marks[name] = await page.evaluate(() =>
        [...document.querySelectorAll(".task-tab-text[data-copyable-task-id]")].map((span) => ({
          id: span.getAttribute("data-copyable-task-id"),
          title: span.title,
          suffix: span.getAttribute("data-copy-hint-suffix"),
        })),
      );
    }
    const ids = (list) => list.map((entry) => entry.id);
    check(E, "taskid", "the label of each tab is marked copyable with its task id", ids(marks.rust).includes("gb-one") && ids(marks.rust).includes("gb-two") && same(ids(marks.rust), ids(marks.old)), show(marks));
    const tipped = (list) => list.every((entry) => entry.suffix && entry.title === `${entry.id}\n${entry.suffix}`);
    check(E, "hint", "the tooltip of a label is the task id and the hint on a second line, and the hint is kept in an attribute", tipped(marks.rust) && tipped(marks.old) && same(marks.rust, marks.old), show(marks));

    for (const cell of TAB_CELLS) {
      const seen = {};
      for (const [name, page] of Object.entries(sides)) {
        // One page and cell post 6 activations (see "The limit of the oracle" at the top), and the guard keeps 4 more in hand.
        await activations.spend(TAB_ACTIVATIONS + TAB_ACTIVATION_MARGIN);
        await page.click(tabLabel("gb-two"));
        await sleep(900);
        await page.evaluate(tabInstall, { api: cell.api, exec: cell.exec });
        const id = await tabGesture(page, tabLabel("gb-two"), (target, selector) => target.dblclick(selector));
        const link = await tabGesture(page, tabLabel("gb-two"), (target, selector) => target.dblclick(selector, { modifiers: ["Shift"] }));
        const single = await tabGesture(page, tabLabel("gb-one"), (target, selector) => target.click(selector));
        seen[name] = { id, link, single };
      }
      // The flash is a timed thing, so two pages are alike when each flash lasts a proper while.
      const level = (read) => ({ ...read, lasted: read.lasted.map((ms) => ms > 450 && ms < 900) });
      for (const [kind, row, text] of [
        ["id", "taskid", "gb-two"],
        ["link", "link", "<origin>/?task_id=gb-two"],
      ]) {
        const rust = seen.rust[kind];
        const old = seen.old[kind];
        check(E, "r810", `a label of a tab, ${kind}: ${cell.name}: both pages do the same`, same(level(rust), level(old)), `rust ${show(rust)} old ${show(old)}`);
        check(E, row, `${kind === "id" ? "a double click copies the task id" : "a Shift double click copies the link to the task"}: ${cell.name}`, tabWanted(cell, text, rust, words) && tabWanted(cell, text, old, words), `rust ${show(rust)} old ${show(old)}`);
        check(E, row, `${kind === "id" ? "a double click" : "a Shift double click"} on a label does not reach the document, and the page cancels the default action: ${cell.name}`, rust.docDouble === 0 && old.docDouble === 0 && rust.prevented.every(Boolean) && same(rust.prevented, old.prevented) && rust.prevented.length === 1, `rust ${show(rust.prevented)} old ${show(old.prevented)}`);
      }
      const clean = (read) => read.written.length === 0 && read.execs.length === 0 && read.flashes.length === 0;
      check(E, "taskid", `a single click on a label copies nothing and only switches the tab: ${cell.name}`, clean(seen.rust.single) && clean(seen.old.single) && seen.rust.single.active === "gb-one" && seen.old.single.active === "gb-one", `rust ${show(seen.rust.single)} old ${show(seen.old.single)}`);
    }
  } finally {
    await pair.close();
  }
}

// r734: the answer box is cleared after a send without an `input` event, and the byte counter is
// asked again. A failed send leaves the text and the counter alone.
const submitProbe = {
  watch: () => {
    if (!window.__gbWatch) {
      window.__gbWatch = { inputs: 0 };
      document.getElementById("feedback-text").addEventListener("input", () => {
        window.__gbWatch.inputs += 1;
      });
    }
    window.__gbWatch.inputs = 0;
    return true;
  },
  read: () => {
    const counter = document.getElementById("feedback-char-counter");
    return {
      value: document.getElementById("feedback-text").value,
      counterHidden: counter ? counter.hidden : null,
      counterText: counter ? counter.textContent : null,
      inputs: window.__gbWatch ? window.__gbWatch.inputs : null,
      status: (document.getElementById("status-message")?.textContent ?? "").trim(),
    };
  },
};

async function submitSection(E, browser, running) {
  await running.createTask("gb-sub-rust");
  await running.createTask("gb-sub-old");
  const pair = await openPair(browser, running);
  try {
    const sides = { rust: [pair.fresh, "gb-sub-rust"], old: [pair.old, "gb-sub-old"] };
    for (const [side, id] of Object.values(sides)) {
      await side.page.waitForSelector(tabLabel(id), { timeout: 15000 });
      await side.page.click(tabLabel(id));
    }
    await sleep(1200);
    // Both pages share the one active task of the oracle, so either page may end on either task of this
    // section. A page that shows any other task would send to a task that this section did not make.
    const own = new Set(Object.values(sides).map(([, id]) => id));
    const shown = {};
    for (const [name, [side]] of Object.entries(sides)) {
      shown[name] = await side.page.evaluate(() => document.querySelector("#task-tabs .task-tab.active:not(.task-tab-exit)")?.getAttribute("data-task-id") ?? null);
    }
    check(E, "r734", "each page shows a task of this section before the send", Object.values(shown).every((id) => own.has(id)), show(shown));

    // A send that the server refuses.
    for (const [side] of Object.values(sides)) {
      await side.context.route("**/api/tasks/*/submit", (route) => route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ success: false, message: "boom" }) }));
    }
    const failed = {};
    for (const [name, [side]] of Object.entries(sides)) {
      await side.page.fill("#feedback-text", "answer that must survive");
      await side.page.evaluate(submitProbe.watch);
      const before = await side.page.evaluate(submitProbe.read);
      await side.page.click("#submit-btn");
      await sleep(1200);
      failed[name] = { before, after: await side.page.evaluate(submitProbe.read) };
    }
    const kept = (run) => run.after.value === "answer that must survive" && run.after.counterHidden === run.before.counterHidden && run.after.counterText === run.before.counterText && run.after.inputs === 0;
    check(E, "r734", "a failed send keeps the text and the byte counter, and sends no input event", kept(failed.rust) && kept(failed.old) && same(failed.rust.after, failed.old.after), show(failed));
    for (const [side] of Object.values(sides)) await side.context.unroute("**/api/tasks/*/submit");

    // A send that works.
    const sent = {};
    for (const [name, [side]] of Object.entries(sides)) {
      await side.page.fill("#feedback-text", "answer that was just sent");
      await side.page.evaluate(submitProbe.watch);
      const before = await side.page.evaluate(submitProbe.read);
      await side.page.click("#submit-btn");
      await sleep(1800);
      sent[name] = { before, after: await side.page.evaluate(submitProbe.read) };
    }
    const cleared = (run) => run.after.value === "" && run.after.inputs === 0 && (run.after.counterHidden !== run.before.counterHidden || run.after.counterText !== run.before.counterText);
    check(E, "r734", "a send that works clears the box with no input event, and the byte counter follows the clear", cleared(sent.rust) && cleared(sent.old) && same(sent.rust.after, sent.old.after), show(sent));
  } finally {
    await pair.close();
  }
}

const HOSTILE = "<img src=x onerror=alert(1)>";

// r773: a label with markup is text in every state of the button.
async function markupSection(E, browser, running) {
  const pair = await openPair(browser, running, {
    patch: (body) => {
      for (const key of ["copyCode", "copied", "copyFailed"]) body.page[key] = HOSTILE;
    },
  });
  try {
    // The server writes the language of the page into the page, so the file of that language is
    // never asked for. The file of another language is, and it is the one that carries the markup.
    await pair.both(inPage.language, "zh-CN");
    await sleep(1500);
    await renderBoth(pair, "hl1");
    const shape = (read) => ({ images: read.images, text: read.text, cls: read.cls });
    const seeIn = ({ selector }) => {
      const button = document.querySelector(selector);
      return { images: button.querySelectorAll("img").length, text: button.textContent, cls: button.className, name: button.getAttribute("aria-label") };
    };
    const states = {};
    states.idle = await pair.both(seeIn, { selector: "#hl1 .copy-button" });
    await pair.both(inPage.click, { selector: "#hl1 .copy-button", mode: "ok" });
    await sleep(300);
    states.copied = await pair.both(seeIn, { selector: "#hl1 .copy-button" });
    await sleep(2200);
    await pair.both(inPage.click, { selector: "#hl1 .copy-button", mode: "refuse" });
    await sleep(300);
    states.failed = await pair.both(seeIn, { selector: "#hl1 .copy-button" });
    for (const [name, [rust, old]] of Object.entries(states)) {
      const text = rust.text.includes(HOSTILE);
      check(E, "r773", `a label with markup is text in the ${name} state, and no element comes of it`, rust.images === 0 && old.images === 0 && text && same(shape(rust), shape(old)), show({ rust, old }));
    }
  } finally {
    await pair.close();
  }
}

// A task with a code block, and the two languages that the held section runs in. `locale` is the
// language of the browser, which `auto` follows. The words come from the shipped tables.
const HELD_PROMPT = "Run this:\n\n```\nline one\nline two\n```\n";
const HELD_BUTTON = "#description .copy-button";
const HELD_LANGUAGES = [
  { lang: "en", locale: "en-US" },
  { lang: "zh-CN", locale: "zh-CN" },
].map((entry) => {
  const table = JSON.parse(fs.readFileSync(path.join(REPO, "src/ai_intervention_agent/static/locales", `${entry.lang}.json`), "utf8"));
  return { ...entry, words: { copyCode: table.page.copyCode, copied: table.page.copied } };
});

// r773, the three cases of a button that is built before the locale arrives
// (`TestButtonBuiltBeforeTheLocaleArrives`). The language is `auto`, so the page carries no table.
// The request for the locale file is held while the code block of a task is drawn, and then the
// file is let through. The Python test builds the button in a fake DOM before any table exists.
// Here the same moment is made by a real page.
async function heldSection(E, browser, work) {
  const running = await startSite(work, { lang: "auto", prompt: HELD_PROMPT });
  try {
    for (const { lang, locale, words } of HELD_LANGUAGES) {
      const pair = await openHeldPair(browser, running, { locale });
      try {
        const pages = [pair.fresh.page, pair.old.page];
        const pick = (read) => ({ label: read.label, key: read.key, name: read.name, bound: read.bound });
        // The button is read from the document. Whether the page shows the content area yet does not matter here.
        const drawn = await Promise.all(pages.map((page) => page.waitForSelector(HELD_BUTTON, { state: "attached", timeout: 15000 }).then(() => true, () => false)));
        check(E, "r773", `${lang}: the code block of a task is drawn while the request for the locale file is held back`, drawn.every(Boolean) && pair.asked.rust.length > 0 && pair.asked.old.length > 0, show({ drawn, asked: pair.asked }));
        if (!drawn.every(Boolean)) continue;

        const early = await pair.both(inPage.button, HELD_BUTTON);
        const unfilled = (read) => read.label === "" && read.key === "page.copyCode" && read.bound === "page.copyCode" && !read.html.includes(">page.copyCode<");
        check(E, "r773", `${lang}: a button built before the table arrives has an empty label, not the key, and is marked for the translation pass`, early.every(unfilled) && same(pick(early[0]), pick(early[1])), show(early.map(pick)));

        pair.release();
        await Promise.all(
          pages.map((page) =>
            page
              .waitForFunction(
                ({ selector, label }) => {
                  const button = document.querySelector(selector);
                  const mark = button && button.querySelector("[data-i18n]");
                  return Boolean(mark) && mark.textContent === label && button.getAttribute("aria-label") === label;
                },
                { selector: HELD_BUTTON, label: words.copyCode },
                { timeout: 15000 },
              )
              .catch(() => null),
          ),
        );
        const after = await pair.both(inPage.button, HELD_BUTTON);
        const named = { label: words.copyCode, key: "page.copyCode", name: words.copyCode, bound: "page.copyCode" };
        check(E, "r773", `${lang}: the translation pass that follows the table fills the label and the name in, in the words of the language`, same(pick(after[0]), named) && same(pick(after[1]), named), show(after.map(pick)));

        await pair.both(inPage.click, { selector: HELD_BUTTON, mode: "ok" });
        await sleep(300);
        const copied = await pair.both(inPage.button, HELD_BUTTON);
        check(E, "r773", `${lang}: a click on a button that was built too early says Copied in words and never as a key`, copied.every((read) => read.html.includes(words.copied) && !read.html.includes("page.copied") && read.cls === "copy-button copied"), show(copied.map((read) => read.html)));
        await sleep(2200);
        const restored = await pair.both(inPage.button, HELD_BUTTON);
        check(E, "r773", `${lang}: the label of a button that was built too early comes back in words and never as a key`, restored.every((read) => read.label === words.copyCode && !read.html.includes("page.copyCode<") && read.cls === "copy-button"), show(restored.map(pick)));
      } finally {
        await pair.close();
      }
    }
  } finally {
    running.stop();
  }
}

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  const wanted = (name) => !ONLY || ONLY.split(",").includes(name);
  for (const E of ENGINES) {
    // Each engine gets a site of its own. The tabs and submit sections make tasks with fixed ids, and
    // the old page keeps the language that a section switched it to, so a site shared by two
    // engines refuses the second engine with a 409 and starts its old page in the wrong language.
    const running = await startSite(path.join(WORK, `site-${E}`));
    try {
      const browser = await playwright[E].launch();
      try {
        const run = async (name, body) => {
          if (!wanted(name)) return;
          try {
            await body();
          } catch (error) {
            const first = String((error && error.stack) || error).split("\n").slice(0, 3).join(" | ");
            check(E, `gb-${name}`, `the section ${name} ran to its end`, false, first);
          }
        };
        await run("code", () => codeSection(E, browser, running));
        await run("timers", () => timersSection(E, browser, running));
        await run("tabs", () => tabsSection(E, browser, running));
        await run("submit", async () => {
          const own = await startSite(path.join(WORK, `submit-${E}`));
          try {
            await submitSection(E, browser, own);
          } finally {
            own.stop();
          }
        });
        await run("words", () => wordsSection(E, browser, running));
        await run("markup", () => markupSection(E, browser, running));
        await run("held", () => heldSection(E, browser, path.join(WORK, `held-${E}`)));
      } finally {
        await browser.close();
      }
    } finally {
      running.stop();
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
