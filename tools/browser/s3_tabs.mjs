#!/usr/bin/env node
// Browser checks of slice S3 (tabs and composer parking). One Python oracle serves two pages in
// turn: the Rust page through a proxy that carries the WebAssembly shell, and the old page as the
// oracle serves it. Each scenario runs the same steps on both pages and compares what the rows of
// `docs/rust-rewrite/frontend/parity-checklist.md` name: B-01 to B-19 and D-01 to D-03.
//
// The Rust page is the one that `cargo xtask build-ui` wrote for this tree: the merged page, with
// the prompt and the options of a task drawn by the slices that own them.
// `docs/rust-rewrite/frontend/evidence/ui-s3-tabs.md` has the rows.
//
// Usage:
//   node tools/browser/s3_tabs.mjs [--engine chromium|webkit|chromium,webkit] [--only a,b] [--work DIR]
//
// `--work` names the folder for the state of the oracle and for the pictures, and defaults to
// `AIIA_BROWSER_WORK`, which `run-all.sh` sets. Two runs that go at the same time need two
// folders.
//
// The sections are labels, changes, overflow, resize, copy, links, switching, hint, plural, unsent,
// state, rotation and drafts.
// Prerequisites are in `tools/ui-dev/README.md`.

import { createHash } from "node:crypto";
import fs from "node:fs";
import { isDeepStrictEqual } from "node:util";

import { allowNoise, loadPlaywright, makeShell, openPage, renderCurrentPage, skipWithoutOracle, sleep, startOracle, startProxy, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects. A line that no pattern names is listed at the end and counts as a finding.
allowNoise(/^Failed to load resource: the server responded with a status of 500 \(Internal Server Error\) @ \/api\/tasks\/[^/ ]+\/activate$/, "a section makes the activation of a task answer 500");
allowNoise(/^Failed to load resource: (?:net::ERR_INTERNET_DISCONNECTED|WebKit encountered an internal error) @ \/api\/tasks$/, "a section cuts the network, so the read of the task list fails");
allowNoise(/^Activate task failed: boom$/, "a section makes the activation fail with the message boom");

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : fallback;
};
const engines = option("--engine", "chromium,webkit").split(",");
const only = option("--only", "").split(",").filter(Boolean);

const WORK = option("--work", process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s3-tabs");
const DRAFTS_KEY = "aiia.feedbackDrafts.v1";

const results = [];
const check = (engine, row, name, pass, detail = "") => {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
};

// Runs in every page before its own scripts. It keeps what is short lived (toasts, hints, the
// status line), the events on `window` and on `document`, the clipboard calls, and it lets a
// test hide the page without a second browser window.
function watchScript() {
  const state = {
    window: [],
    document: [],
    clipboard: [],
    fallback: [],
    toasts: [],
    statuses: [],
    hints: [],
    hintMarkup: [],
    flashes: [],
    mode: "ok",
    hidden: false,
  };
  window.__w = state;
  for (const name of ["taskSwitchStart", "taskSwitchComplete"]) {
    window.addEventListener(name, (event) => state.window.push({ name, detail: event.detail ?? null }));
    document.addEventListener(name, () => state.document.push({ name }));
  }
  Object.defineProperty(document, "hidden", { configurable: true, get: () => state.hidden });
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => (state.hidden ? "hidden" : "visible") });
  state.setHidden = (hidden) => {
    state.hidden = hidden;
    document.dispatchEvent(new Event("visibilitychange"));
  };
  if (navigator.clipboard) {
    navigator.clipboard.writeText = (text) => {
      state.clipboard.push(String(text));
      return state.mode === "ok" ? Promise.resolve() : Promise.reject(new DOMException("denied", "NotAllowedError"));
    };
  }
  const execCommand = document.execCommand.bind(document);
  document.execCommand = (command, ...rest) => {
    if (command !== "copy") return execCommand(command, ...rest);
    const active = document.activeElement;
    const selected = active && typeof active.value === "string" ? active.value.substring(active.selectionStart, active.selectionEnd) : String(document.getSelection());
    state.fallback.push(selected);
    return true;
  };
  // The flash of a copied label is short, so the history says more than a read at one moment.
  new MutationObserver((records) => {
    for (const record of records) {
      const target = record.target;
      if (!target.hasAttribute || !target.hasAttribute("data-copyable-task-id")) continue;
      const kind = target.classList.contains("copy-flash-ok") ? "ok" : target.classList.contains("copy-flash-err") ? "err" : "none";
      state.flashes.push({ t: Date.now(), kind });
    }
  }).observe(document, { attributes: true, attributeFilter: ["class"], subtree: true });
  let lastToast = false;
  let lastStatus = null;
  let lastHint = null;
  setInterval(() => {
    const now = Date.now();
    const toast = document.getElementById("_aiia-toast");
    const shown = Boolean(toast) && Number.parseFloat(toast.style.opacity || "0") > 0.5;
    if (shown && !lastToast) state.toasts.push({ t: now, text: toast.textContent, role: `${toast.getAttribute("role")}/${toast.getAttribute("aria-live")}` });
    lastToast = shown;
    const status = document.getElementById("status-message");
    const text = status ? status.textContent.trim() : null;
    if (text !== lastStatus) {
      state.statuses.push({ t: now, text });
      lastStatus = text;
    }
    const hint = document.getElementById("new-task-hint");
    const label = hint ? hint.textContent.trim() : null;
    if (label !== lastHint) {
      state.hints.push({ t: now, text: label });
      // The markup of the card as it came, so that the two pages can be compared.
      if (hint) state.hintMarkup.push(hint.outerHTML);
      lastHint = label;
    }
  }, 25);
}

async function waitFor(read, { timeoutMs = 10000, stepMs = 50 } = {}) {
  const until = Date.now() + timeoutMs;
  for (;;) {
    const value = await read();
    if (value) return value;
    if (Date.now() > until) return null;
    await sleep(stepMs);
  }
}

const show = (value) => JSON.stringify(value);

async function startPair() {
  const manifest = wasmManifest();
  const options = { work: WORK, prompt: "# First", options: "A|||B" };
  const pair = { options, manifest, version: manifest.version };
  pair.oracle = await startOracle(options);
  pair.backend = { port: pair.oracle.port };
  pair.fresh = await startProxy(pair.backend, { serveProduct: true });
  pair.old = await startProxy(pair.backend);
  await pair.oracle.render("en");
  const rendered = await renderCurrentPage("en");
  pair.fresh.state.shells.set("auto", makeShell(rendered.html, rendered.csp, manifest.version));
  pair.api = async (method, route, body) => {
    const response = await fetch(`http://127.0.0.1:${pair.backend.port}${route}`, {
      method,
      headers: body ? { "content-type": "application/json" } : {},
      body: body ? JSON.stringify(body) : undefined,
    });
    return { status: response.status, json: await response.json().catch(() => null) };
  };
  pair.createTask = (id, extra = {}) =>
    pair.api("POST", "/api/tasks", {
      task_id: id,
      prompt: `Prompt of ${id}`,
      predefined_options: ["Opt A", "Opt B"],
      predefined_options_defaults: [false, false],
      auto_resubmit_timeout: 600,
      ...extra,
    });
  pair.answer = async (id) => {
    const form = new FormData();
    form.set("feedback_text", "answered from outside");
    form.set("selected_options", "[]");
    const response = await fetch(`http://127.0.0.1:${pair.backend.port}/api/tasks/${encodeURIComponent(id)}/submit`, { method: "POST", body: form });
    return response.status;
  };
  pair.list = async () => (await pair.api("GET", "/api/tasks")).json;
  // Close every open task, so that the next scenario starts from an empty board.
  pair.reset = async () => {
    for (let round = 0; round < 4; round += 1) {
      const open = ((await pair.list())?.tasks ?? []).filter((task) => task.status !== "completed");
      if (!open.length) return;
      for (const task of open) await pair.answer(task.task_id);
      await sleep(250);
    }
  };
  // The tasks of a scenario, created in order, so that the first one is the active one.
  pair.make = async (specs) => {
    for (const spec of specs) {
      const [id, extra] = typeof spec === "string" ? [spec, {}] : spec;
      const { status } = await pair.createTask(id, extra);
      if (status !== 200 && status !== 201) throw new Error(`creating ${id} gave ${status}`);
    }
  };
  pair.restart = async () => {
    pair.oracle.stop();
    for (let attempt = 0; attempt < 40; attempt += 1) {
      await sleep(150);
      try {
        await fetch(`http://127.0.0.1:${pair.backend.port}/api/health`);
      } catch {
        break;
      }
    }
    pair.oracle = await startOracle(options);
    pair.backend.port = pair.oracle.port;
  };
  pair.stop = () => {
    pair.fresh.close();
    pair.old.close();
    pair.oracle.stop();
  };
  return pair;
}

async function newContext(env, extra = {}, seed = null) {
  const context = await env.browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block", ...extra });
  await context.addInitScript(watchScript);
  if (seed) {
    await context.addInitScript((entries) => {
      if (sessionStorage.getItem("__seeded")) return;
      sessionStorage.setItem("__seeded", "1");
      for (const [key, value] of Object.entries(entries)) localStorage.setItem(key, value);
    }, seed);
  }
  return context;
}

// The markup is compared without what changes with time: the number and the dash offset of the
// ring, the class of the entrance and its delay. White space between tags is not text of the tab.
const tabsOf = (page) =>
  page.evaluate(() =>
    [...document.querySelectorAll("#task-tabs .task-tab:not(.task-tab-exit)")].map((tab) => {
      const circle = tab.querySelector(".countdown-ring circle");
      return {
        id: tab.getAttribute("data-task-id"),
        label: tab.querySelector(".task-tab-text")?.textContent ?? null,
        title: tab.querySelector(".task-tab-text")?.getAttribute("title") ?? null,
        badge: tab.querySelector(".task-tab-iter")?.textContent ?? null,
        role: tab.getAttribute("role"),
        selected: tab.getAttribute("aria-selected"),
        tabindex: tab.getAttribute("tabindex"),
        active: tab.classList.contains("active"),
        stroke: circle ? circle.getAttribute("stroke") : null,
        html: tab.outerHTML
          .replace(/>\s+</g, "><")
          .replace(/ task-tab-enter/g, "")
          .replace(/ style="animation-delay: \d+ms;"/g, "")
          .replace(/ stroke-dashoffset="[^"]*"/g, "")
          .replace(/ title="\d+s /g, ' title="Ns ')
          .replace(/(<span class="countdown-number">)[^<]*/g, "$1"),
      };
    }),
  );
const idsOf = async (page) => (await tabsOf(page)).map((tab) => tab.id);
const activeOf = (page) => page.evaluate(() => document.querySelector("#task-tabs .task-tab.active:not(.task-tab-exit)")?.getAttribute("data-task-id") ?? null);
const valueOf = (page, selector) => page.evaluate((query) => document.querySelector(query)?.value ?? null, selector);
const watched = (page) => page.evaluate(() => ({ ...window.__w, setHidden: undefined }));
const drafts = (page) => page.evaluate((key) => JSON.parse(localStorage.getItem(key) || "null"), DRAFTS_KEY);
// The task that the server holds as active. The list has no top-level field for it, only the
// status of each task.
const serverActive = async (pair) => ((await pair.list())?.tasks ?? []).find((task) => task.status === "active")?.task_id ?? null;
const tabSelector = (id) => `#task-tabs .task-tab[data-task-id="${id}"]`;

// What the Rust page said that it should not have: an uncaught error, or a console error that is
// not a missing file.
const noiseOf = (logs) => [...logs.errors, ...logs.console.filter((entry) => entry.type === "error" && !/Failed to load resource/.test(entry.text)).map((entry) => entry.text)];

// The page of one kind, ready when its tabs are drawn. The old page does not log the start line.
async function openSide(ctx, search = "", { tabs } = {}) {
  const { page, logs } = await openPage(ctx.context, `${ctx.site.base}/${search}`, { waitStarted: ctx.kind === "rust" });
  ctx.pages.push(logs);
  if (tabs !== undefined) {
    const drawn = await waitFor(async () => (await idsOf(page)).length === tabs, { timeoutMs: 15000 });
    if (!drawn) throw new Error(`${ctx.kind}: wanted ${tabs} tabs, saw ${show(await idsOf(page))}`);
  }
  return { page, logs };
}

// Run one scenario on the Rust page and on the old page, and compare what each returns. `equal`
// can name the parts that must match. `expect` states what the checklist row says, for both.
async function scenario(env, row, name, body, { equal, expect, seed, context: contextOptions, noisy = false } = {}) {
  const seen = {};
  const noise = [];
  for (const kind of ["rust", "old"]) {
    const site = kind === "rust" ? env.pair.fresh : env.pair.old;
    const context = await newContext(env, contextOptions, seed);
    const pages = [];
    try {
      await env.pair.restart();
      await env.pair.reset();
      site.state.patches.clear();
      seen[kind] = await body({ ...env, kind, site, context, pages });
      if (kind === "rust") noise.push(...pages.flatMap(noiseOf));
    } catch (error) {
      seen[kind] = { error: String(error.stack || error).split("\n").slice(0, 3).join(" | ") };
    } finally {
      site.state.patches.clear();
      await context.close();
    }
  }
  if (process.env.AIIA_DUMP) fs.writeFileSync(`${WORK}/dump-${env.engine}-${row.replace(/ /g, "_")}-${name.slice(0, 12).replace(/\W/g, "_")}.json`, JSON.stringify(seen, null, 2));
  const view = equal ? equal(seen.rust) : seen.rust;
  const oldView = equal ? equal(seen.old) : seen.old;
  const same = isDeepStrictEqual(view, oldView) && !seen.rust.error;
  const expected = expect ? expect(seen.rust) && expect(seen.old) : true;
  const quiet = noisy || noise.length === 0;
  const detail = !same ? `rust ${show(view)} old ${show(oldView)}` : !expected ? `expectation failed: rust ${show(seen.rust)} old ${show(seen.old)}` : !quiet ? `the Rust page logged ${show(noise)}` : "";
  check(env.engine, row, name, same && expected && quiet, detail);
  return seen;
}

// B-01, B-02, B-06.
async function labels(env) {
  await scenario(
    env,
    "B-01 B-02 B-06",
    "labels, the iteration badge, the roles and the focus order match the old page",
    async (ctx) => {
      await ctx.pair.make([
        ["pa-one", { header_label: "A label that is far too long to fit" }],
        "pb-three-long-id-abcdef",
        ["pc-30", { iteration_label: " Round 2 " }],
        ["pd-multi", { header_label: "日本語のラベルがとても長い場合の切り詰め確認" }],
      ]);
      const { page } = await openSide(ctx, "", { tabs: 4 });
      // The markup is read when the last tab has come in: its animation takes the class and the
      // delay away.
      await waitFor(() => page.evaluate(() => !document.querySelector(".task-tab-enter")), { timeoutMs: 4000 });
      await sleep(200);
      // The focus order: from the active tab, the next stops forward and back.
      const at = () => page.evaluate(() => {
        const element = document.activeElement;
        if (element?.closest?.("#notif-permission-bar")) return "bar";
        return element ? `${element.tagName.toLowerCase()}#${element.id}.${element.getAttribute("data-task-id") ?? ""}` : null;
      });
      // The permission notice is on the current page only. A stop inside it is not part of the
      // order the old page has, so the walk continues in the same direction until a shared stop.
      const advance = async (key) => {
        await page.keyboard.press(key);
        for (let n = 0; n < 6 && (await at()) === "bar"; n += 1) await page.keyboard.press(key);
        return at();
      };
      await page.evaluate(() => document.querySelector("#task-tabs .task-tab.active").focus());
      const order = [await at()];
      for (const key of ["Tab", "Tab", "Shift+Tab", "Shift+Tab", "Shift+Tab"]) {
        order.push(await advance(key));
      }
      return { tabs: await tabsOf(page), order };
    },
    {
      expect: (seen) => {
        const text = seen.tabs?.map((tab) => tab.label);
        return text?.[0] === "A label that is" && text?.[1] === "pb-three-lo... abcdef" && text?.[2] === "pc 30" && seen.tabs[2].badge === "Round 2" && seen.tabs.filter((tab) => tab.tabindex === "0").length === 1 && seen.tabs.every((tab) => tab.role === "tab" && tab.selected === (tab.active ? "true" : "false") && tab.tabindex === (tab.active ? "0" : "-1"));
      },
    },
  );

  // The tooltip is built with the id in front of the hint, so no `data-i18n` names it. The old
  // page redraws it on `aiia:langchange`, and the Rust page has to as well.
  await scenario(
    env,
    "B-02",
    "the tooltips of the tabs follow a change of language and come back",
    async (ctx) => {
      await ctx.pair.make(["lg-a", "lg-b"]);
      const { page } = await openSide(ctx, "", { tabs: 2 });
      await sleep(900);
      const tips = () =>
        page.evaluate(() =>
          [...document.querySelectorAll(".task-tab-text[data-copyable-task-id]")].map((span) => ({
            id: span.getAttribute("data-copyable-task-id"),
            title: span.title,
            suffix: span.getAttribute("data-copy-hint-suffix"),
          })),
        );
      const seen = { en: await tips() };
      for (const [name, lang] of [["zhCN", "zh-CN"], ["zhTW", "zh-TW"], ["back", "en"]]) {
        await page.evaluate((value) => {
          const select = document.getElementById("language-select");
          select.value = value;
          select.dispatchEvent(new Event("change", { bubbles: true }));
        }, lang);
        await waitFor(() => page.evaluate((want) => document.documentElement.lang === want, lang), { timeoutMs: 6000 });
        await sleep(500);
        seen[name] = await tips();
      }
      return seen;
    },
    {
      expect: (seen) =>
        seen.en?.length === 2 &&
        seen.zhCN?.length === 2 &&
        seen.zhCN.every((tip) => tip.suffix && tip.suffix !== seen.en[0].suffix && tip.title === `${tip.id}\n${tip.suffix}`) &&
        seen.zhTW?.[0]?.suffix !== seen.zhCN[0].suffix &&
        isDeepStrictEqual(seen.back, seen.en),
    },
  );
}

// B-03 and B-04.
async function changes(env) {
  await scenario(
    env,
    "B-03",
    "an answered task fades out, the others stay, and the active tab moves",
    async (ctx) => {
      await ctx.pair.make(["ch-a", "ch-b", "ch-c", "ch-d"]);
      const { page } = await openSide(ctx, "", { tabs: 4 });
      await sleep(300);
      await page.evaluate(() => document.querySelectorAll(".task-tab").forEach((tab) => (tab.__mark = tab.getAttribute("data-task-id"))));
      const first = await activeOf(page);
      await ctx.pair.answer("ch-c");
      const fading = await waitFor(() => page.evaluate(() => document.querySelector('.task-tab[data-task-id="ch-c"]')?.classList.contains("task-tab-exit") ?? false), { timeoutMs: 5000 });
      const gone = await waitFor(() => page.evaluate(() => !document.querySelector('.task-tab[data-task-id="ch-c"]')), { timeoutMs: 5000 });
      const kept = await page.evaluate(() => [...document.querySelectorAll(".task-tab")].filter((tab) => tab.__mark === tab.getAttribute("data-task-id")).map((tab) => tab.__mark));
      await ctx.pair.answer(first);
      await waitFor(async () => !(await idsOf(page)).includes(first), { timeoutMs: 6000 });
      await sleep(500);
      return { first, fading: Boolean(fading), gone: Boolean(gone), kept, afterFirst: await idsOf(page), activeAfter: await activeOf(page) };
    },
    { expect: (seen) => seen.fading && seen.gone && seen.kept?.length === 3 && !seen.afterFirst.includes(seen.first) && seen.afterFirst.includes(seen.activeAfter) },
  );

  for (const extra of [0, 1, 2]) {
    const total = extra + 1;
    await scenario(
      env,
      "B-04",
      `${total} change${total === 1 ? "" : "s"} at once ${total <= 2 ? "animate in place" : "rebuild the bar"}`,
      async (ctx) => {
        await ctx.pair.make(["bd-a", "bd-b", "bd-c"]);
        const { page } = await openSide(ctx, "", { tabs: 3 });
        await sleep(600);
        await page.evaluate(() => document.querySelectorAll(".task-tab").forEach((tab) => (tab.__mark = tab.getAttribute("data-task-id"))));
        // The task that the test creates is one change. The patch adds the others to the list that
        // the page reads, so that all of them arrive in one list.
        ctx.site.state.patches.set("/api/tasks", (list) => {
          const template = list.tasks[0];
          for (let at = 0; at < extra; at += 1) list.tasks.push({ ...template, task_id: `bd-fab-${at}`, status: "pending", header_label: `fab ${at}` });
          return list;
        });
        await ctx.pair.createTask("bd-new");
        const drawn = await waitFor(async () => (await idsOf(page)).length === 3 + total, { timeoutMs: 8000 });
        await sleep(400);
        const kept = await page.evaluate(() => [...document.querySelectorAll(".task-tab")].filter((tab) => tab.__mark === tab.getAttribute("data-task-id")).length);
        return { drawn: Boolean(drawn), kept };
      },
      { expect: (seen) => seen.drawn && seen.kept === (total <= 2 ? 3 : 0) },
    );
  }
}

// B-05.
async function overflow(env) {
  await scenario(
    env,
    "B-05",
    "eight tabs in a narrow window show the overflow hint, and it follows the scroll",
    async (ctx) => {
      // No countdown ring, so that the bar looks the same at any time and a picture can be compared.
      await ctx.pair.make(Array.from({ length: 8 }, (_, at) => [`ov-${at}`, { header_label: `Overflow task ${at}`, auto_resubmit_timeout: 0 }]));
      const { page } = await openSide(ctx, "", { tabs: 8 });
      await sleep(900);
      // The notice of the current page moves the tab bar to a fractional pixel, and the picture
      // of the bar then differs from the old page by the raster of that pixel. Dismissing the
      // notice puts the bar back where the old page has it. The old page has no notice.
      if (ctx.kind === "rust") {
        const dismiss = page.locator(".notif-permission-bar__dismiss");
        if (await dismiss.isVisible()) await dismiss.click();
        await sleep(200);
        const still = await page.locator("#notif-permission-bar").isVisible();
        if (still) throw new Error("the permission notice came back after it was dismissed");
      }
      const flags = () => page.evaluate(() => ({ left: document.getElementById("task-tabs-container").getAttribute("data-overflow-left"), right: document.getElementById("task-tabs-container").getAttribute("data-overflow-right") }));
      const picture = async (state) => {
        const bytes = await page.locator("#task-tabs-container").screenshot({ animations: "disabled" });
        fs.writeFileSync(`${WORK}/shot-${ctx.engine}-${ctx.kind}-${state}.png`, bytes);
        return createHash("sha1").update(bytes).digest("hex");
      };
      const start = await flags();
      const shotStart = await picture("start");
      await page.evaluate(() => {
        const bar = document.getElementById("task-tabs");
        bar.scrollLeft = bar.scrollWidth;
      });
      await sleep(500);
      const end = await flags();
      const shotEnd = await picture("end");
      await page.evaluate(() => {
        document.getElementById("task-tabs").scrollLeft = 0;
      });
      await sleep(500);
      return { start, end, back: await flags(), shotStart, shotEnd };
    },
    {
      context: { viewport: { width: 420, height: 800 } },
      expect: (seen) => seen.start?.right === "true" && seen.start?.left === "false" && seen.end?.right === "false" && seen.end?.left === "true" && seen.back?.left === "false",
    },
  );
}

// B-05 again, for the resize listener.
async function resize(env) {
  await scenario(
    env,
    "B-05",
    "the overflow hint follows the width of the window",
    async (ctx) => {
      await ctx.pair.make(Array.from({ length: 3 }, (_, at) => [`rs-${at}`, { header_label: `Resize task ${at}`, auto_resubmit_timeout: 0 }]));
      const { page } = await openSide(ctx, "", { tabs: 3 });
      await sleep(700);
      const flags = () => page.evaluate(() => document.getElementById("task-tabs-container").getAttribute("data-overflow-right"));
      const seen = { wide: await flags() };
      await page.setViewportSize({ width: 300, height: 800 });
      await sleep(500);
      seen.narrow = await flags();
      await page.setViewportSize({ width: 1280, height: 800 });
      await sleep(500);
      seen.wideAgain = await flags();
      return seen;
    },
    { expect: (seen) => seen.wide === "false" && seen.narrow === "true" && seen.wideAgain === "false" },
  );
}

// B-07 and B-10.
async function copy(env) {
  const copySteps = async (ctx, mode) => {
    await ctx.pair.make([["cp-one", { header_label: "Copy me" }], "cp-two-abcdef"]);
    const { page } = await openSide(ctx, "", { tabs: 2 });
    await sleep(500);
    await page.evaluate((value) => (window.__w.mode = value), mode);
    const label = `${tabSelector("cp-one")} .task-tab-text`;
    await page.dblclick(label);
    await sleep(1100);
    await page.dblclick(label, { modifiers: ["Shift"] });
    await sleep(1100);
    const seen = await watched(page);
    const origin = new URL(page.url()).origin;
    // The class list is written more than once for one flash, and how often is the business of
    // the script. A flash is a run of the same state. It lasted from its first write to the first
    // write of the next state.
    const runs = [];
    for (const entry of seen.flashes) if (!runs.length || runs[runs.length - 1].kind !== entry.kind) runs.push(entry);
    const lasted = runs.flatMap((entry, at) => (entry.kind === "none" || !runs[at + 1] ? [] : [runs[at + 1].t - entry.t]));
    return {
      clipboard: seen.clipboard.map((text) => text.split(origin).join("<origin>")),
      fallback: seen.fallback.map((text) => text.split(origin).join("<origin>")),
      toasts: seen.toasts.map((toast) => toast.text),
      toastRoles: seen.toasts.map((toast) => toast.role),
      flashes: runs.map((entry) => entry.kind),
      lasted,
      active: await activeOf(page),
    };
  };
  const kept = (seen) => ({ ...seen, lasted: undefined });
  const flashLasts = (seen) => seen.lasted?.length === 2 && seen.lasted.every((ms) => ms > 450 && ms < 900);
  // A-09: the pill that says "copied" is a polite status for a screen reader.
  const pillIsStatus = (seen) => seen.toastRoles?.length > 0 && seen.toastRoles.every((role) => role === "status/polite");
  await scenario(env, "B-07", "double-click copies the id, Shift plus double-click copies the link", (ctx) => copySteps(ctx, "ok"), {
    equal: kept,
    expect: (seen) => (seen.clipboard?.length === 2 ? seen.clipboard[0] === "cp-one" && seen.clipboard[1] === "<origin>/?task_id=cp-one" : seen.fallback?.[0] === "cp-one" && seen.fallback[1] === "<origin>/?task_id=cp-one") && flashLasts(seen) && pillIsStatus(seen),
  });
  await scenario(env, "B-10", "with the clipboard denied the copy works through the fallback", (ctx) => copySteps(ctx, "deny"), {
    equal: kept,
    expect: (seen) => seen.fallback?.[0] === "cp-one" && seen.fallback[1] === "<origin>/?task_id=cp-one" && flashLasts(seen) && pillIsStatus(seen),
  });
}

// B-08 and B-09.
async function links(env) {
  // B-02 may leave the oracle language on zh-TW while the Rust shell stays English. Resync before
  // toast-text parity (B-09), the same way plural() restores English after G-12.
  await env.pair.oracle.render("en");
  const rendered = await renderCurrentPage("en");
  env.pair.fresh.state.shells.set("auto", makeShell(rendered.html, rendered.csp, env.pair.version));
  const forms = [
    ["task_id", "dl-b"],
    ["taskId", "dl-c"],
    ["tid", "dl-b"],
  ];
  await scenario(
    env,
    "B-08",
    "task_id, taskId and tid open the task; an id over 200 characters, ?task= and the hash forms do nothing",
    async (ctx) => {
      await ctx.pair.make(["dl-a", "dl-b", "dl-c"]);
      const out = { opened: [], requests: [] };
      for (const [key, id] of forms) {
        const mark = ctx.site.state.log.length;
        const { page } = await openSide(ctx, `?${key}=${id}`, { tabs: 3 });
        const switched = await waitFor(async () => (await activeOf(page)) === id, { timeoutMs: 6000 });
        await sleep(800);
        out.opened.push({ key, active: await activeOf(page), switched: Boolean(switched), server: await serverActive(ctx.pair) });
        out.requests.push(ctx.site.state.log.slice(mark).filter((item) => item.method === "POST" && item.path.endsWith("/activate")).map((item) => item.path));
        await page.close();
      }
      const long = "x".repeat(201);
      const mark = ctx.site.state.log.length;
      const { page } = await openSide(ctx, `?task_id=${long}`, { tabs: 3 });
      await sleep(1200);
      out.long = { active: await activeOf(page), server: await serverActive(ctx.pair), posts: ctx.site.state.log.slice(mark).filter((item) => item.method === "POST").length };
      await page.close();
      // The brief names `?task=` and hash forms. The old code reads neither, so a task that
      // stays where it was is the answer.
      out.unknown = [];
      for (const search of ["?task=dl-c", "#task_id=dl-c", "#dl-c"]) {
        const from = await serverActive(ctx.pair);
        const since = ctx.site.state.log.length;
        const opened = await openSide(ctx, search, { tabs: 3 });
        await sleep(1200);
        out.unknown.push({
          search,
          from,
          active: await activeOf(opened.page),
          server: await serverActive(ctx.pair),
          posts: ctx.site.state.log.slice(since).filter((item) => item.method === "POST").length,
        });
        await opened.page.close();
      }
      return out;
    },
    {
      expect: (seen) =>
        seen.opened?.every((entry, at) => entry.active === forms[at][1] && entry.server === forms[at][1] && entry.switched) &&
        seen.long?.active === "dl-b" &&
        seen.long.server === "dl-b" &&
        seen.long.posts === 0 &&
        seen.unknown?.length === 3 &&
        seen.unknown.every((entry) => entry.active === entry.from && entry.server === entry.from && entry.posts === 0),
    },
  );

  await scenario(
    env,
    "B-09",
    "/?aiia_test=1 shows the Bark test toast, and so do true and yes",
    async (ctx) => {
      await ctx.pair.make(["bk-a"]);
      const out = {};
      for (const value of ["1", "true", "yes", "0"]) {
        const { page } = await openSide(ctx, `?aiia_test=${value}`, { tabs: 1 });
        await sleep(2200);
        out[value] = (await watched(page)).toasts.map((toast) => toast.text);
        await page.close();
      }
      return out;
    },
    { expect: (seen) => ["1", "true", "yes"].every((value) => seen[value]?.length === 1 && /bark/i.test(seen[value][0])) && seen["0"]?.length === 0 },
  );
}

// B-11, B-12 and B-13.
async function switching(env) {
  await scenario(
    env,
    "B-11",
    "fast tab clicks make one activate and one details request per switch, and the cached prompt comes first",
    async (ctx) => {
      await ctx.pair.make(["sw-a", "sw-b", "sw-c"]);
      const { page } = await openSide(ctx, "", { tabs: 3 });
      await sleep(800);
      const trace = [];
      const began = Date.now();
      page.on("request", (request) => {
        const url = new URL(request.url());
        if (url.pathname.startsWith("/api/")) trace.push({ t: Date.now() - began, method: request.method(), path: url.pathname });
      });
      await page.click(tabSelector("sw-b"));
      await sleep(60);
      await page.click(tabSelector("sw-a"));
      await sleep(60);
      await page.click(tabSelector("sw-b"));
      await sleep(1800);
      const settled = await activeOf(page);
      const release = ctx.site.hold("/api/tasks/sw-c");
      await page.click(tabSelector("sw-c"));
      await sleep(400);
      const early = await page.evaluate(() => document.getElementById("description")?.textContent.trim() ?? null);
      release();
      await sleep(600);
      if (process.env.AIIA_TRACE) console.log(ctx.kind, trace.map((entry) => `${entry.t} ${entry.method} ${entry.path}`).join("\n  "));
      // A switch is an activate, and its details request leaves with it. After the lock opens the
      // page reads the list again and then the details of the task on screen. That second read
      // follows the events of the server, so how often it happens is not part of the row.
      const activates = trace.filter((entry) => entry.method === "POST" && entry.path.endsWith("/activate"));
      const details = (id) => trace.filter((entry) => entry.method === "GET" && entry.path === `/api/tasks/${id}`);
      const switches = activates.map((entry) => {
        const id = entry.path.split("/")[3];
        return { id, withIt: details(id).filter((other) => other.t >= entry.t && other.t - entry.t <= 40).length };
      });
      return { switches, settled, early, late: await page.evaluate(() => document.getElementById("description")?.textContent.trim() ?? null), later: trace.filter((entry) => entry.method === "GET" && entry.path === "/api/tasks").length };
    },
    {
      equal: (seen) => ({ ...seen, later: undefined }),
      expect: (seen) => seen.early === "Prompt of sw-c" && seen.switches?.length === 4 && seen.switches.every((one) => one.withIt === 1) && seen.later >= 1,
    },
  );

  await scenario(
    env,
    "B-12",
    "a failed activate shows the inline error and reads the list once",
    async (ctx) => {
      await ctx.pair.make(["fl-a", "fl-b"]);
      const { page, logs } = await openSide(ctx, "", { tabs: 2 });
      await sleep(800);
      await ctx.context.route("**/api/tasks/*/activate", (route) => route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ success: false, error: "boom" }) }));
      const mark = ctx.site.state.log.length;
      await page.click(tabSelector("fl-b"));
      await sleep(1500);
      const reads = ctx.site.state.log.slice(mark).filter((item) => item.method === "GET" && item.path === "/api/tasks").length;
      const statuses = (await watched(page)).statuses.map((entry) => entry.text).filter(Boolean);
      // The failure is the point of the row, so the console error is expected. Both pages say it.
      const errors = noiseOf(logs);
      return { reads, statuses: statuses.filter((text) => /switch/i.test(text)), activeAfter: await activeOf(page), errors };
    },
    { noisy: true, expect: (seen) => seen.reads === 1 && seen.statuses?.includes("Could not switch. Try again.") && seen.errors?.length === 1 && seen.errors[0] === "Activate task failed: boom" },
  );

  await scenario(
    env,
    "B-13",
    "taskSwitchStart and taskSwitchComplete fire on window in order, and document sees nothing",
    async (ctx) => {
      await ctx.pair.make(["ev-a", "ev-b"]);
      const { page } = await openSide(ctx, "", { tabs: 2 });
      await sleep(800);
      await page.click(tabSelector("ev-b"));
      await sleep(1500);
      const seen = await watched(page);
      return { window: seen.window, document: seen.document };
    },
    { expect: (seen) => seen.window?.map((entry) => entry.name).join() === "taskSwitchStart,taskSwitchComplete" && seen.document?.length === 0 },
  );
}

// B-14, B-15 and B-16.
async function hint(env) {
  const shownTexts = (seen) => seen.hints.map((entry) => entry.text);
  await scenario(
    env,
    "B-14",
    "a new task shows the hint for about 3 s, and two within 150 ms show one hint",
    async (ctx) => {
      await ctx.pair.make(["nt-a"]);
      const { page } = await openSide(ctx, "", { tabs: 1 });
      await sleep(1500);
      await ctx.pair.createTask("nt-b");
      await waitFor(async () => (await watched(page)).hints.some((entry) => entry.text), { timeoutMs: 6000 });
      await sleep(4500);
      const one = await watched(page);
      const mark = one.hints.length;
      await Promise.all([ctx.pair.createTask("nt-c"), ctx.pair.createTask("nt-d")]);
      await waitFor(async () => (await watched(page)).hints.slice(mark).some((entry) => entry.text), { timeoutMs: 6000 });
      await sleep(4500);
      const two = await watched(page);
      const span = (history) => {
        const shown = history.find((entry) => entry.text);
        const gone = history.find((entry) => !entry.text && entry.t > (shown?.t ?? 0));
        return shown && gone ? gone.t - shown.t : null;
      };
      return {
        first: one.hints.map((entry) => entry.text),
        firstMs: span(one.hints),
        second: two.hints.slice(mark).map((entry) => entry.text),
        secondMs: span(two.hints.slice(mark)),
        markup: two.hintMarkup,
      };
    },
    {
      equal: (seen) => ({ first: seen.first, second: seen.second, markup: seen.markup, error: seen.error }),
      expect: (seen) => seen.first?.includes("Received 1 new question") && seen.second?.filter(Boolean).length === 1 && /2/.test(seen.second.filter(Boolean)[0]) && seen.firstMs > 2400 && seen.firstMs < 3700,
    },
  );

  // The card takes its colors from `data-theme` on the root element when it is built.
  await scenario(
    env,
    "B-14",
    "in the light theme the hint card is built with the light colors",
    async (ctx) => {
      await ctx.pair.make(["lt-a"]);
      const { page } = await openSide(ctx, "", { tabs: 1 });
      await sleep(1200);
      await page.evaluate(() => document.documentElement.setAttribute("data-theme", "light"));
      await ctx.pair.createTask("lt-b");
      await waitFor(async () => (await watched(page)).hints.some((entry) => entry.text), { timeoutMs: 6000 });
      const seen = await watched(page);
      return { texts: seen.hints.map((entry) => entry.text).filter(Boolean), markup: seen.hintMarkup };
    },
    { expect: (seen) => seen.texts?.length === 1 && seen.markup?.length === 1 && seen.markup[0].includes("250, 249, 245") },
  );

  await scenario(
    env,
    "B-15",
    "a new task while the page is hidden shows no hint",
    async (ctx) => {
      await ctx.pair.make(["hd-a"]);
      const { page } = await openSide(ctx, "", { tabs: 1 });
      await sleep(1200);
      await page.evaluate(() => window.__w.setHidden(true));
      await ctx.pair.createTask("hd-b");
      await waitFor(async () => (await idsOf(page)).length === 2, { timeoutMs: 6000 });
      await sleep(1500);
      return { hints: shownTexts(await watched(page)).filter(Boolean) };
    },
    { expect: (seen) => seen.hints?.length === 0 },
  );

  await scenario(
    env,
    "B-16",
    "a reload with tasks present shows no announcement",
    async (ctx) => {
      await ctx.pair.make(["rl-a", "rl-b", "rl-c"]);
      const { page } = await openSide(ctx, "", { tabs: 3 });
      await sleep(3000);
      return { hints: shownTexts(await watched(page)).filter(Boolean) };
    },
    { expect: (seen) => seen.hints?.length === 0 },
  );

  await scenario(
    env,
    "B-16",
    "after the connection was down only the task that was not seen announces",
    async (ctx) => {
      await ctx.pair.make(["of-a", "of-b"]);
      const { page } = await openSide(ctx, "", { tabs: 2 });
      await sleep(2500);
      await ctx.context.setOffline(true);
      await sleep(3000);
      await ctx.pair.createTask("of-c");
      await sleep(1500);
      await ctx.context.setOffline(false);
      const drawn = await waitFor(async () => (await idsOf(page)).length === 3, { timeoutMs: 40000, stepMs: 250 });
      await sleep(4500);
      return { drawn: Boolean(drawn), hints: shownTexts(await watched(page)).filter(Boolean) };
    },
    { expect: (seen) => seen.drawn && seen.hints?.length === 1 && seen.hints[0] === "Received 1 new question" },
  );
}

// B-17 and B-18.
async function unsent(env) {
  const bar = (page) =>
    page.evaluate(() => ({ hidden: document.getElementById("unsent-text-bar")?.hidden ?? null, preview: document.getElementById("unsent-text-preview")?.textContent ?? null }));
  const long = `${"word ".repeat(30)}tail`;
  await scenario(
    env,
    "B-17",
    "text left in a task that closed comes back as a bar, cut at 80 characters, restored after a blank line",
    async (ctx) => {
      await ctx.pair.make(["us-a", "us-b"]);
      const { page } = await openSide(ctx, "", { tabs: 2 });
      await sleep(800);
      const first = await activeOf(page);
      await page.fill("#feedback-text", long);
      await ctx.pair.answer(first);
      const shown = await waitFor(async () => (await bar(page)).hidden === false, { timeoutMs: 8000 });
      const preview = await bar(page);
      await sleep(600);
      await page.fill("#feedback-text", "Z");
      await page.click("#unsent-text-restore-btn");
      await sleep(300);
      return { first, shown: Boolean(shown), preview, previewLength: Array.from(preview.preview ?? "").length, restored: await valueOf(page, "#feedback-text"), after: await bar(page) };
    },
    { expect: (seen) => seen.shown && seen.previewLength === 80 && seen.preview.preview.endsWith("…") && seen.restored === `Z\n\n${long}` && seen.after.hidden === true },
  );

  await scenario(
    env,
    "B-18",
    "with two closed tasks that hold text, the task on screen wins",
    async (ctx) => {
      await ctx.pair.make(["ug-a", "ug-b", "ug-c"]);
      const { page } = await openSide(ctx, "", { tabs: 3 });
      await sleep(800);
      await page.fill("#feedback-text", "text of A");
      await page.click(tabSelector("ug-b"));
      await waitFor(async () => (await activeOf(page)) === "ug-b", { timeoutMs: 5000 });
      await sleep(900);
      await page.fill("#feedback-text", "text of B");
      ctx.site.state.patches.set("/api/tasks", (list) => ({ ...list, tasks: list.tasks.filter((task) => !["ug-a", "ug-b"].includes(task.task_id)) }));
      await ctx.pair.createTask("ug-d");
      const shown = await waitFor(async () => (await bar(page)).hidden === false, { timeoutMs: 8000 });
      return { shown: Boolean(shown), preview: (await bar(page)).preview };
    },
    { expect: (seen) => seen.shown && seen.preview === "text of B" },
  );

  // Dismiss is the other button of F-009. The rows name only Restore, so this one is extra.
  await scenario(
    env,
    "B-17",
    "Dismiss hides the bar, leaves the box as it was, puts the focus in the box, and the bar stays away",
    async (ctx) => {
      await ctx.pair.make(["ud-a", "ud-b"]);
      const { page } = await openSide(ctx, "", { tabs: 2 });
      await sleep(800);
      const first = await activeOf(page);
      await page.fill("#feedback-text", "left behind");
      await ctx.pair.answer(first);
      const shown = await waitFor(async () => (await bar(page)).hidden === false, { timeoutMs: 8000 });
      await sleep(600);
      await page.fill("#feedback-text", "Z");
      await page.click("#unsent-text-dismiss-btn");
      await sleep(300);
      const after = await bar(page);
      const focused = await page.evaluate(() => document.activeElement?.id ?? null);
      const text = await valueOf(page, "#feedback-text");
      await sleep(2500);
      return { shown: Boolean(shown), after, focused, text, later: await bar(page) };
    },
    { expect: (seen) => seen.shown && seen.after?.hidden === true && seen.focused === "feedback-text" && seen.text === "Z" && seen.later?.hidden === true },
  );
}

// B-19.
async function state(env) {
  await scenario(
    env,
    "B-19",
    "text and an option return after switching away and back, and the saved state goes with the task",
    async (ctx) => {
      await ctx.pair.make(["ps-a", "ps-b"]);
      const { page } = await openSide(ctx, "", { tabs: 2 });
      await sleep(1000);
      const first = await activeOf(page);
      await page.fill("#feedback-text", "keep me");
      await page.check("#option-1");
      await sleep(300);
      const other = first === "ps-a" ? "ps-b" : "ps-a";
      await page.click(tabSelector(other));
      await waitFor(async () => (await activeOf(page)) === other, { timeoutMs: 5000 });
      await sleep(1200);
      const away = { text: await valueOf(page, "#feedback-text"), option: await page.evaluate(() => document.getElementById("option-1")?.checked ?? null) };
      await page.click(tabSelector(first));
      await waitFor(async () => (await activeOf(page)) === first, { timeoutMs: 5000 });
      await sleep(1200);
      const back = { text: await valueOf(page, "#feedback-text"), option: await page.evaluate(() => document.getElementById("option-1")?.checked ?? null) };
      // Hiding the page writes the text of every task to the store, the parked ones too.
      await page.evaluate(() => window.__w.setHidden(true));
      await sleep(150);
      const stored = Boolean((await drafts(page))?.drafts?.[first]);
      await page.evaluate(() => window.__w.setHidden(false));
      await ctx.pair.answer(first);
      await waitFor(async () => !(await idsOf(page)).includes(first), { timeoutMs: 6000 });
      await sleep(800);
      const lingering = Boolean((await drafts(page))?.drafts?.[first]);
      // The store drops the entry of a closed task at the next sync, and hiding the page is one.
      await page.evaluate(() => window.__w.setHidden(true));
      await sleep(150);
      const after = Boolean((await drafts(page))?.drafts?.[first]);
      return { first, away, back, stored, lingering, after };
    },
    { expect: (seen) => seen.away?.text === "" && seen.back?.text === "keep me" && seen.back.option === true && seen.away.option === false && seen.stored && !seen.after },
  );
}

// B-19 with three tasks: each task keeps what it was given while the others are on screen.
async function rotation(env) {
  const boxes = (page) => page.evaluate(() => [...document.querySelectorAll("#options-container input[type=checkbox]")].map((box) => box.checked));
  await scenario(
    env,
    "B-19",
    "three tasks keep their own text and option through a rotation of the tabs and back",
    async (ctx) => {
      await ctx.pair.make(["ro-a", "ro-b", "ro-c"]);
      const { page } = await openSide(ctx, "", { tabs: 3 });
      await sleep(1000);
      const ids = await idsOf(page);
      const go = async (id) => {
        await page.click(tabSelector(id));
        await waitFor(async () => (await activeOf(page)) === id, { timeoutMs: 5000 });
        // The lock of a switch lasts 200 ms and the details redraw the boxes after that.
        await sleep(1100);
      };
      const read = async () => ({ text: await valueOf(page, "#feedback-text"), boxes: await boxes(page) });
      const given = {};
      for (const [at, id] of ids.entries()) {
        if (id !== (await activeOf(page))) await go(id);
        const box = at % 2;
        await page.fill("#feedback-text", `text of ${id}`);
        await page.check(`#option-${box}`);
        given[id] = { text: `text of ${id}`, boxes: [box === 0, box === 1] };
        await sleep(250);
      }
      const seen = [];
      for (const id of [...ids, ...ids.slice().reverse()]) {
        await go(id);
        seen.push({ id, ...(await read()) });
      }
      return { ids, given, seen };
    },
    {
      expect: (seen) => seen.ids?.length === 3 && seen.seen?.length === 6 && seen.seen.every((entry) => isDeepStrictEqual({ text: entry.text, boxes: entry.boxes }, seen.given[entry.id])),
    },
  );
}

// D-01, D-02 and D-03.
async function draftRows(env) {
  const shape = (envelope) => ({
    keys: envelope ? Object.keys(envelope).sort() : null,
    version: envelope?.schema_version ?? null,
    entries: envelope ? Object.fromEntries(Object.entries(envelope.drafts).map(([id, entry]) => [id, { keys: Object.keys(entry).sort(), text: entry.text }])) : null,
  });
  await scenario(
    env,
    "D-01",
    "a typed draft is saved in the envelope, returns after a reload, and an empty text removes the entry",
    async (ctx) => {
      await ctx.pair.make(["dr-a"]);
      const { page } = await openSide(ctx, "", { tabs: 1 });
      await sleep(600);
      await page.fill("#feedback-text", "draft text");
      await sleep(1200);
      const saved = shape(await drafts(page));
      await page.reload({ waitUntil: "load" });
      await waitFor(async () => (await idsOf(page)).length === 1, { timeoutMs: 15000 });
      await sleep(1000);
      const restored = await valueOf(page, "#feedback-text");
      await page.fill("#feedback-text", "");
      await sleep(1200);
      const emptied = shape(await drafts(page));
      return { saved, restored, emptied };
    },
    { expect: (seen) => seen.saved?.version === 1 && seen.saved.keys?.join() === "drafts,saved_at,schema_version" && seen.saved.entries?.["dr-a"]?.text === "draft text" && seen.restored === "draft text" && !seen.emptied?.entries?.["dr-a"] },
  );

  await scenario(
    env,
    "D-01",
    "the drafts of two tasks come back after a reload, and each shows in its own task",
    async (ctx) => {
      await ctx.pair.make(["dt-a", "dt-b"]);
      const { page } = await openSide(ctx, "", { tabs: 2 });
      await sleep(800);
      const first = await activeOf(page);
      const other = first === "dt-a" ? "dt-b" : "dt-a";
      await page.fill("#feedback-text", `text of ${first}`);
      // The save of a draft waits 500 ms and goes to the task that is on screen when it runs.
      await sleep(900);
      await page.click(tabSelector(other));
      await waitFor(async () => (await activeOf(page)) === other, { timeoutMs: 5000 });
      await sleep(900);
      await page.fill("#feedback-text", `text of ${other}`);
      await sleep(900);
      const stored = shape(await drafts(page));
      await page.reload({ waitUntil: "load" });
      await waitFor(async () => (await idsOf(page)).length === 2, { timeoutMs: 15000 });
      await sleep(1200);
      const afterReload = { active: await activeOf(page), text: await valueOf(page, "#feedback-text") };
      await page.click(tabSelector(first));
      await waitFor(async () => (await activeOf(page)) === first, { timeoutMs: 5000 });
      await sleep(1200);
      const afterSwitch = { active: await activeOf(page), text: await valueOf(page, "#feedback-text") };
      return { first, other, stored, afterReload, afterSwitch };
    },
    {
      expect: (seen) =>
        seen.stored?.entries?.[seen.first]?.text === `text of ${seen.first}` &&
        seen.stored.entries[seen.other]?.text === `text of ${seen.other}` &&
        seen.afterReload?.active === seen.other &&
        seen.afterReload.text === `text of ${seen.other}` &&
        seen.afterSwitch?.active === seen.first &&
        seen.afterSwitch.text === `text of ${seen.first}`,
    },
  );

  const now = Date.now();
  const seeded = { drafts: {}, schema_version: 1, saved_at: now };
  for (let at = 0; at < 51; at += 1) seeded.drafts[`seed-${String(at).padStart(2, "0")}`] = { text: `seed ${at}`, saved_at: now - 60000 - at * 1000 };
  seeded.drafts["seed-old"] = { text: "old", saved_at: now - 8 * 24 * 3600 * 1000 };
  await scenario(
    env,
    "D-02",
    "51 drafts and one 8 days old: typing keeps the newest 50 within 7 days",
    async (ctx) => {
      await ctx.pair.make(["dq-a"]);
      const { page } = await openSide(ctx, "", { tabs: 1 });
      await sleep(600);
      await page.fill("#feedback-text", "typed now");
      await sleep(1200);
      const envelope = await drafts(page);
      const ids = Object.keys(envelope?.drafts ?? {}).sort();
      return { count: ids.length, hasTyped: ids.includes("dq-a"), hasOld: ids.includes("seed-old"), lastKept: ids.filter((id) => id.startsWith("seed-")).pop(), droppedNewest: ["seed-49", "seed-50"].filter((id) => ids.includes(id)) };
    },
    {
      seed: { [DRAFTS_KEY]: JSON.stringify(seeded) },
      expect: (seen) => seen.count === 50 && seen.hasTyped && !seen.hasOld && seen.droppedNewest?.length === 0,
    },
  );

  await scenario(
    env,
    "D-03",
    "typing and hiding the page at once flushes the draft",
    async (ctx) => {
      await ctx.pair.make(["dh-a"]);
      const { page } = await openSide(ctx, "", { tabs: 1 });
      await sleep(600);
      await page.fill("#feedback-text", "flush me");
      await page.evaluate(() => window.__w.setHidden(true));
      await sleep(80);
      return shape(await drafts(page));
    },
    { expect: (seen) => seen.entries?.["dh-a"]?.text === "flush me" },
  );
}

// G-12: the hint of new tasks counts in the language of the page. English has two forms, and the
// two Chinese languages have one, so the texts for 1 and for 2 differ only by the number. The
// language is the one in the config of the server. The current page writes it into the shell,
// and the oracle writes the same language into the old page.
async function plural(env) {
  const TEXTS = {
    en: { one: "Received 1 new question", other: "Received 2 new questions" },
    "zh-CN": { one: "收到 1 条新提问", other: "收到 2 条新提问" },
    "zh-TW": { one: "收到 1 條新提問", other: "收到 2 條新提問" },
  };
  const shellIn = async (lang) => {
    await env.pair.oracle.render(lang);
    const rendered = await renderCurrentPage(lang);
    env.pair.fresh.state.shells.set("auto", makeShell(rendered.html, rendered.csp, env.pair.version));
  };
  try {
    for (const [lang, texts] of Object.entries(TEXTS)) {
      await shellIn(lang);
      await scenario(
        env,
        "G-12",
        `${lang}: the hint shows the plural text for one new task and for two`,
        async (ctx) => {
          await ctx.pair.make(["pl-a"]);
          const { page } = await openSide(ctx, "", { tabs: 1 });
          await sleep(1500);
          await ctx.pair.createTask("pl-b");
          await waitFor(async () => (await watched(page)).hints.some((entry) => entry.text), { timeoutMs: 6000 });
          await sleep(4500);
          const one = await watched(page);
          const mark = one.hints.length;
          await Promise.all([ctx.pair.createTask("pl-c"), ctx.pair.createTask("pl-d")]);
          await waitFor(async () => (await watched(page)).hints.slice(mark).some((entry) => entry.text), { timeoutMs: 6000 });
          const two = await watched(page);
          const said = (history) => history.map((entry) => entry.text).filter(Boolean);
          return { lang: await page.evaluate(() => document.documentElement.lang), one: said(one.hints), two: said(two.hints.slice(mark)) };
        },
        {
          equal: (seen) => ({ lang: seen.lang, one: seen.one, two: seen.two, error: seen.error }),
          expect: (seen) => seen.lang === lang && isDeepStrictEqual(seen.one, [texts.one]) && isDeepStrictEqual(seen.two, [texts.other]),
        },
      );
    }
  } finally {
    await shellIn("en");
  }
}

const SECTIONS = { labels, changes, overflow, resize, copy, links, switching, hint, plural, unsent, state, rotation, drafts: draftRows };

async function main() {
  const playwright = loadPlaywright();
  fs.mkdirSync(WORK, { recursive: true });
  const pair = await startPair();
  try {
    for (const engine of engines) {
      const browser = await playwright[engine].launch();
      try {
        for (const [name, section] of Object.entries(SECTIONS)) {
          if (only.length && !only.includes(name)) continue;
          try {
            await section({ engine, browser, pair });
          } catch (error) {
            check(engine, name, "the section ran to its end", false, String(error.stack || error).split("\n").slice(0, 3).join(" | "));
          }
        }
      } finally {
        await browser.close();
      }
    }
  } finally {
    pair.stop();
  }
  const failed = results.filter((item) => !item.pass);
  fs.writeFileSync(`${WORK}/results.json`, JSON.stringify(results, null, 2));
  console.log(`\n${results.length - failed.length} of ${results.length} checks pass.`);
  if (failed.length) process.exitCode = 1;
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
