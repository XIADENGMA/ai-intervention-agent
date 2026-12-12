#!/usr/bin/env node
// Browser test of slice S10 (theme, sprout animation, tri-state panel, shortcut help), in
// Chromium and WebKit.
//
// What it does:
//   1. Starts the Python oracle and a proxy in front of it (`tools/ui-dev/lib.mjs`). The proxy
//      serves the Rust page at `site.base`. The oracle serves the old page at `oracle.base`.
//   2. Runs the same steps on both pages and checks the rows of `parity-checklist.md` that belong
//      to S10: A-06, G-07, G-08, I-01 to I-07 and D-24.
//   3. Writes every check to a report, with the engine, the row and the difference for a failure.
//
// The keys `T` and `Ctrl+/` and the states of the no-task page belong to slices that have not
// landed. The Rust page offers three exports for them (`toggle_theme`, `show_shortcut_help`,
// `animation_call`), and the old page gets the real key or a stubbed `/api/tasks`.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   node tools/browser/s10_theme.mjs [--engine chromium|webkit] [--only NAME] [--out FILE]
// Sections: first-paint, theme, tri-state, sprout, help, teardown.

import fs from "node:fs";
import path from "node:path";

import { REPO, allowNoiseIn, captureConsole, explainNoise, holdColorScheme, loadPlaywright, noiseText, openPage, skipWithoutOracle, sleep, startSite, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects. A line that no pattern names is listed at the end and counts as a finding.

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s10-browser";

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

// A context that remembers which routes answered 429 to each of its pages, for `noise`.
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

const results = [];
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

// Runs before every script of every page of a context.
function installHelpers() {
  // The hash covers the pixels of the canvas, and not the PNG that `toDataURL` makes: Firefox puts
  // a `deBG` chunk with 16 characters into each PNG of a page from an http address. The characters
  // hold for one page and change from page to page, so the same frame in the old page and in the
  // Rust page gives two different data URLs. The pixels are read from a copy that the probe owns
  // and made for readbacks. A readback from the canvas of the page makes Chromium write a warning about
  // `willReadFrequently` into the console of the page, and that is a line that the test would cause.
  window.__canvas = () => {
    const canvas = document.querySelector("#hourglass-lottie canvas");
    if (!canvas) return null;
    try {
      if (!window.__copy) {
        window.__copy = document.createElement("canvas");
        window.__copyContext = window.__copy.getContext("2d", { willReadFrequently: true });
      }
      const copy = window.__copy;
      const context = window.__copyContext;
      let pixels = [];
      if (canvas.width > 0 && canvas.height > 0) {
        if (copy.width !== canvas.width || copy.height !== canvas.height) {
          copy.width = canvas.width;
          copy.height = canvas.height;
        }
        context.clearRect(0, 0, copy.width, copy.height);
        context.drawImage(canvas, 0, 0);
        pixels = context.getImageData(0, 0, copy.width, copy.height).data;
      }
      let h = 2166136261;
      for (let i = 0; i < pixels.length; i += 1) {
        h ^= pixels[i];
        h = Math.imul(h, 16777619);
      }
      return (h >>> 0).toString(16);
    } catch (_error) {
      return "unreadable";
    }
  };
  // The hash of the canvas at each animation frame of the browser for `ms` milliseconds.
  window.__sample = (ms) =>
    new Promise((resolve) => {
      const out = [];
      const t0 = performance.now();
      const tick = () => {
        const at = performance.now() - t0;
        out.push([Math.round(at), window.__canvas()]);
        if (at < ms) requestAnimationFrame(tick);
        else resolve(out);
      };
      requestAnimationFrame(tick);
    });
  window.__events = [];
  window.addEventListener("theme-changed", (event) => {
    window.__events.push({ type: "theme-changed", detail: event.detail });
  });
  document.addEventListener("aiia:tri-state-panel-ready", (event) => {
    const detail = event.detail || {};
    window.__events.push({
      type: "ready",
      detail: {
        version: detail.VERSION,
        states: detail.VALID_STATES_FROZEN,
        errorModes: detail.ERROR_MODES_FROZEN,
        emptyModes: detail.EMPTY_MODES_FROZEN,
        frozen: [detail.VALID_STATES_FROZEN, detail.ERROR_MODES_FROZEN, detail.EMPTY_MODES_FROZEN].map((list) => Object.isFrozen(list)),
        controller: typeof detail.TriStatePanelController,
      },
    });
  });
}

const settle = (ms = 700) => sleep(ms);

// Where two texts first differ, with a little context, for the detail of a failed check.
function firstDiff(a, b) {
  const left = String(a);
  const right = String(b);
  if (left === right) return `equal, ${left.length} characters`;
  let at = 0;
  while (at < left.length && at < right.length && left[at] === right[at]) at += 1;
  const cut = (text) => JSON.stringify(text.slice(Math.max(0, at - 30), at + 50));
  return `at ${at}: ${cut(left)} against ${cut(right)}`;
}

// The no-task answer of the oracle: the old page then shows its own waiting page.
const NO_TASKS = JSON.stringify({ server_time: 1796184577.97, stats: { active: 0, completed: 0, max: 10, pending: 0, total: 0 }, success: true, tasks: [] });

async function openOld(context, url, { noTasks = false } = {}) {
  const page = await context.newPage();
  const logs = { console: [], errors: [], page };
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

async function openNew(context, url, options = {}) {
  const opened = await openPage(context, url, options);
  opened.logs.page = opened.page;
  await settle();
  return opened;
}

// Both pages of a context, on the same URL path.
async function openBoth(context, running, search = "", options = {}) {
  const fresh = await openNew(context, `${running.site.base}/${search}`, options);
  const old = await openOld(context, `${running.oracle.base}/${search}`, options);
  return { fresh, old };
}

const call = (page, name, ...rest) =>
  page.evaluate(
    async ({ appUrl, name, rest }) => {
      const glue = await import(appUrl);
      return glue[name](...rest);
    },
    { appUrl: APP_URL, name, rest },
  );

// The oracle limits a route that has no limit of its own to 60 answers a minute. A page asks for
// the feedback prompts three times when it starts (the first-load sequence of `api-usage.md`), the
// old page as often as the Rust page, and this script loads a page of each kind for every row, so
// the rows late in a minute get a 429 on that route. Both pages see it (the baseline run printed
// the same console line for the old page in WebKit). `explained` names the lines of one page that
// those answers cause: a line counts as explained while that page has a 429 answer of the route
// that is not used up yet. `noise` leaves them out of the check, and `explainNoise` leaves the same
// lines out of K-02, so a 429 of another route, or one more than the page was given, is a finding in
// both. The old page also says it in its own words, one warning for each failed answer
// (`multi_task.js`, `fetchFeedbackPromptsFresh`: "Failed to fetch feedback prompts; using in-memory
// defaults: Error: HTTP 429"). WebKit prints that warning and may print no line for the status.
// Firefox prints an Error argument as its class name, so its warning ends in "Error". The two kinds
// of line have each their own count, and both counts are the number of 429 answers of the route.
const LIMITED_ROUTE = "/api/get-feedback-prompts";
const OLD_PROMPTS_WARNING = /^Failed to fetch feedback prompts; using in-memory defaults:(?:[\s\S]*HTTP 429| Error$)/;
const onLimitedRoute = (entry) => (noiseText(entry).split(" @ ")[1] || "").split("?")[0] === LIMITED_ROUTE;
const explained = (logs) => {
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
explainNoise(`the oracle limits ${LIMITED_ROUTE} and both pages ask for it three times at the start`, explained);
const noise = (logs) => {
  const lines = explained(logs);
  return logs.console.filter((entry) => ["error", "warning"].includes(entry.type) && !lines.has(entry));
};

const themeState = (page) =>
  page.evaluate(() => ({
    dataTheme: document.documentElement.getAttribute("data-theme"),
    meta: (document.querySelector('meta[name="theme-color"]') || {}).content || null,
    stored: window.localStorage.getItem("theme-preference"),
    buttons: [...document.querySelectorAll(".theme-toggle-btn")].map((button) => button.outerHTML),
  }));

const pressT = async (kind, page) => {
  if (kind === "new") await call(page, "toggle_theme");
  else await page.keyboard.press("t");
};

// The same flip without a key event. A key press ends a blur, which a test of a paused frame must
// not do. The old page keeps `ThemeManager` as a global constant, which a script can name.
const flip = async (kind, page) => {
  if (kind === "new") await call(page, "toggle_theme");
  else await page.evaluate(() => ThemeManager.toggle());
};

async function themeSection(E, browser, running) {
  const row = "G-07";
  // Two tabs of one origin: the first flips, the second follows through the storage event.
  for (const kind of ["new", "old"]) {
    const context = await newContext(browser, { viewport: { width: 1280, height: 900 }, locale: "en-US" });
    await context.addInitScript(installHelpers);
    try {
      const url = kind === "new" ? running.site.base : running.oracle.base;
      const open = kind === "new" ? openNew : openOld;
      const tabA = (await open(context, `${url}/`)).page;
      const tabB = (await open(context, `${url}/`)).page;
      const before = await themeState(tabA);
      await tabA.bringToFront();
      await pressT(kind, tabA);
      await settle(400);
      const afterA = await themeState(tabA);
      const afterB = await themeState(tabB);
      check(E, row, `${kind}: T flips the first tab and stores theme-preference`, afterA.dataTheme !== before.dataTheme && afterA.stored === afterA.dataTheme, JSON.stringify({ before: before.dataTheme, after: afterA.dataTheme, stored: afterA.stored }));
      check(E, row, `${kind}: the second tab follows`, afterB.dataTheme === afterA.dataTheme && afterB.meta === afterA.meta, JSON.stringify({ a: afterA.dataTheme, b: afterB.dataTheme, metaA: afterA.meta, metaB: afterB.meta }));
      check(E, row, `${kind}: the meta theme-color matches the theme`, afterA.meta === (afterA.dataTheme === "light" ? "#f8fafc" : "#1a1a1f"), String(afterA.meta));
      await pressT(kind, tabA);
      await settle(400);
      const back = await themeState(tabA);
      const backB = await themeState(tabB);
      check(E, row, `${kind}: a second T flips back, in both tabs`, back.dataTheme === before.dataTheme && backB.dataTheme === before.dataTheme, JSON.stringify({ first: before.dataTheme, back: back.dataTheme, b: backB.dataTheme }));
      const events = await tabA.evaluate(() => window.__events.filter((item) => item.type === "theme-changed").map((item) => item.detail));
      check(E, row, `${kind}: theme-changed fires with {theme, mode} for each change`, events.length >= 2 && events.every((detail) => detail && typeof detail.theme === "string" && typeof detail.mode === "string"), JSON.stringify(events));
      await tabA.close();
      await tabB.close();
    } finally {
      await context.close();
    }
  }

  // The same actions on both pages must leave the same markup behind.
  const context = await newContext(browser, { viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installHelpers);
  try {
    const { fresh, old } = await openBoth(context, running);
    const begin = { fresh: await themeState(fresh.page), old: await themeState(old.page) };
    check(E, "G-07", "both pages start with the same theme, meta and buttons", JSON.stringify(begin.fresh) === JSON.stringify(begin.old), firstDiff(JSON.stringify(begin.fresh), JSON.stringify(begin.old)));
    await pressT("new", fresh.page);
    await pressT("old", old.page);
    await settle(400);
    const after = { fresh: await themeState(fresh.page), old: await themeState(old.page) };
    check(E, "G-07", "after T both pages have the same theme, meta, stored value and buttons", JSON.stringify(after.fresh) === JSON.stringify(after.old), JSON.stringify({ fresh: after.fresh.buttons, old: after.old.buttons }));
    // The button of the page does what the key does.
    await fresh.page.click(".theme-toggle-btn");
    await old.page.click(".theme-toggle-btn");
    await settle(400);
    const clicked = { fresh: await themeState(fresh.page), old: await themeState(old.page) };
    check(E, "G-07", "a click on the toggle button leaves both pages in the same state", JSON.stringify(clicked.fresh) === JSON.stringify(clicked.old) && clicked.fresh.dataTheme === begin.fresh.dataTheme, JSON.stringify({ fresh: clicked.fresh.dataTheme, old: clicked.old.dataTheme }));
    const eventsFresh = await fresh.page.evaluate(() => window.__events.filter((item) => item.type === "theme-changed").map((item) => item.detail));
    const eventsOld = await old.page.evaluate(() => window.__events.filter((item) => item.type === "theme-changed").map((item) => item.detail));
    check(E, "G-07", "both pages send the same theme-changed details", JSON.stringify(eventsFresh) === JSON.stringify(eventsOld), JSON.stringify({ fresh: eventsFresh, old: eventsOld }));
  } finally {
    await context.close();
  }

  // G-08: mode auto follows the system.
  for (const kind of ["new", "old"]) {
    const context = await newContext(browser, { viewport: { width: 1280, height: 900 }, locale: "en-US", colorScheme: "dark" });
    await context.addInitScript(installHelpers);
    try {
      const url = kind === "new" ? running.site.base : running.oracle.base;
      const opened = kind === "new" ? await openNew(context, `${url}/`) : await openOld(context, `${url}/`);
      const page = opened.page;
      // Firefox drops the dark scheme of the context for the old page (see `holdColorScheme`).
      if (await holdColorScheme(page, "dark")) await settle();
      const dark = await themeState(page);
      check(E, "G-08", `${kind}: with no stored mode and a dark system the page is dark`, dark.dataTheme === "dark" && dark.meta === "#1a1a1f" && dark.stored === null, JSON.stringify({ theme: dark.dataTheme, meta: dark.meta, stored: dark.stored }));
      await page.emulateMedia({ colorScheme: "light" });
      await settle(400);
      const light = await themeState(page);
      check(E, "G-08", `${kind}: a system change to light flips the page and the meta`, light.dataTheme === "light" && light.meta === "#f8fafc", JSON.stringify({ theme: light.dataTheme, meta: light.meta }));
      await page.emulateMedia({ colorScheme: "dark" });
      await settle(400);
      const again = await themeState(page);
      check(E, "G-08", `${kind}: and back to dark`, again.dataTheme === "dark" && again.meta === "#1a1a1f", JSON.stringify({ theme: again.dataTheme, meta: again.meta }));
      // An explicit choice stops the following.
      await pressT(kind, page);
      await settle(300);
      const chosen = await themeState(page);
      await page.emulateMedia({ colorScheme: "light" });
      await settle(400);
      const held = await themeState(page);
      check(E, "G-08", `${kind}: after T the system no longer moves the page`, held.dataTheme === chosen.dataTheme && chosen.stored === chosen.dataTheme, JSON.stringify({ chosen: chosen.dataTheme, held: held.dataTheme, stored: chosen.stored }));
    } finally {
      await context.close();
    }
  }
}

const panelState = (page) =>
  page.evaluate(() => {
    const root = document.getElementById("aiia-tri-state-panel");
    if (!root) return null;
    const style = getComputedStyle(root);
    return {
      html: root.outerHTML.replace(/\s+/g, " "),
      state: root.getAttribute("data-state"),
      errorMode: root.getAttribute("data-error-mode"),
      emptyMode: root.getAttribute("data-empty-mode"),
      role: root.getAttribute("role"),
      live: root.getAttribute("aria-live"),
      busy: root.getAttribute("aria-busy"),
      display: style.display,
      visible: root.getBoundingClientRect().height > 0 && style.visibility !== "hidden",
    };
  });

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
      for (let i = 0; i < left.data.length; i += 4) {
        const worst = Math.max(
          Math.abs(left.data[i] - right.data[i]),
          Math.abs(left.data[i + 1] - right.data[i + 1]),
          Math.abs(left.data[i + 2] - right.data[i + 2]),
          Math.abs(left.data[i + 3] - right.data[i + 3]),
        );
        if (worst > 48) over += 1;
      }
      return { sameSize: true, pixels: left.width * left.height, over };
    },
    { a: a.toString("base64"), b: b.toString("base64") },
  );
}

async function panelShot(page) {
  const locator = page.locator("#aiia-tri-state-panel");
  return locator.screenshot({ animations: "disabled" });
}

const TRI_CASES = [
  { name: "no override", search: "" },
  { name: "skeleton", search: "?aiia_tri_state=skeleton" },
  { name: "loading", search: "?aiia_tri_state=loading" },
  { name: "empty default", search: "?aiia_tri_state=empty" },
  { name: "empty filtered", search: "?aiia_tri_state=empty&aiia_tri_state_empty=filtered" },
  { name: "error unknown", search: "?aiia_tri_state=error" },
  { name: "error network", search: "?aiia_tri_state=error&aiia_tri_state_error=network" },
  { name: "error server_500", search: "?aiia_tri_state=error&aiia_tri_state_error=server_500" },
  { name: "error timeout", search: "?aiia_tri_state=error&aiia_tri_state_error=timeout" },
  { name: "ready", search: "?aiia_tri_state=ready" },
  { name: "mode without a state", search: "?aiia_tri_state_error=timeout&aiia_tri_state_empty=filtered" },
  { name: "values that are not on the lists", search: "?aiia_tri_state=bogus&aiia_tri_state_error=nope&aiia_tri_state_empty=zzz" },
];

async function triStateSection(E, browser, running) {
  const context = await newContext(browser, { viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installHelpers);
  const blank = await context.newPage();
  try {
    for (const item of TRI_CASES) {
      const { fresh, old } = await openBoth(context, running, item.search);
      const row = item.search === "" ? "I-01" : "I-02";
      // The notice sits above the panel and puts it on a fractional pixel. The old page has no
      // notice. Dismissing it puts the panel back where the old page draws it.
      const dismiss = fresh.page.locator(".notif-permission-bar__dismiss");
      if (await dismiss.isVisible()) await dismiss.click();
      await settle(200);
      const a = await panelState(fresh.page);
      const b = await panelState(old.page);
      if (item.search === "") {
        check(E, row, "with no override the panel is hidden, in both pages", a && b && !a.visible && !b.visible && a.state === "ready" && b.state === "ready", JSON.stringify({ fresh: a && a.visible, old: b && b.visible }));
      }
      const attrs = (state) => state && { state: state.state, errorMode: state.errorMode, emptyMode: state.emptyMode, role: state.role, live: state.live, busy: state.busy, visible: state.visible };
      check(E, row, `${item.name}: the same data attributes, role, aria and visibility`, JSON.stringify(attrs(a)) === JSON.stringify(attrs(b)), JSON.stringify({ fresh: attrs(a), old: attrs(b) }));
      check(E, row, `${item.name}: the same DOM`, a && b && a.html === b.html, a && b && a.html !== b.html ? `fresh ${a.html.length} chars, old ${b.html.length} chars` : "");
      if (a && b && a.visible && b.visible) {
        const shotA = await panelShot(fresh.page);
        const shotB = await panelShot(old.page);
        const diff = await pixelDiff(blank, shotA, shotB);
        const ratio = diff.sameSize ? diff.over / diff.pixels : 1;
        check(E, row, `${item.name}: the screenshots match, at most 0.1% of the pixels differ by more than 48`, diff.sameSize && ratio <= 0.001, JSON.stringify(diff));
      }
      const noisy = noise(fresh.logs);
      check(E, row, `${item.name}: the Rust page logs no error or warning`, noisy.length === 0 && fresh.logs.errors.length === 0, JSON.stringify(noisy));
      const ready = await fresh.page.evaluate(() => window.__events.filter((event) => event.type === "ready"));
      const readyOld = await old.page.evaluate(() => window.__events.filter((event) => event.type === "ready"));
      // The old detail also holds the controller class. The Rust page has none, and nothing used it.
      const lists = (events) => JSON.stringify(events.map((event) => ({ ...event.detail, controller: undefined })));
      check(E, row, `${item.name}: aiia:tri-state-panel-ready fires once, with the version and the same three frozen lists`, ready.length === 1 && readyOld.length === 1 && ready[0].detail.states.length === 5 && lists(ready) === lists(readyOld), JSON.stringify({ fresh: ready, old: readyOld }));
      const mounted = fresh.logs.console.filter((entry) => entry.text.startsWith("[tri-state-panel] mounted"));
      const mountedOld = old.logs.console.filter((entry) => entry.text.startsWith("[tri-state-panel] mounted"));
      check(E, row, `${item.name}: the mounted line is the same in both pages`, mounted.length === 1 && mountedOld.length === 1 && mounted[0].text === mountedOld[0].text, JSON.stringify({ fresh: mounted.map((m) => m.text), old: mountedOld.map((m) => m.text) }));
      await fresh.page.close();
      await old.page.close();
    }

    // A click on an action goes to the table that the page offers.
    const { fresh, old } = await openBoth(context, running, "?aiia_tri_state=error&aiia_tri_state_error=network");
    const clicks = {};
    for (const [kind, page] of [["fresh", fresh.page], ["old", old.page]]) {
      await page.evaluate(() => {
        window.__actions = [];
        window.AIIA_TRI_STATE_PANEL_ACTIONS = {
          retry: (meta) => window.__actions.push({ action: "retry", event: meta && meta.event && meta.event.type, source: meta && meta.sourceElement && meta.sourceElement.getAttribute("data-tsp-action") }),
        };
      });
      const target = page.locator('#aiia-tri-state-panel [data-tsp-action="retry"]:visible').first();
      const count = await target.count();
      if (count > 0) await target.click();
      await settle(200);
      clicks[kind] = { count, actions: await page.evaluate(() => window.__actions) };
    }
    check(E, "I-02", "a click on a retry button calls the action table once, with the event and the element", clicks.fresh.count > 0 && JSON.stringify(clicks.fresh) === JSON.stringify(clicks.old) && clicks.fresh.actions.length === 1, JSON.stringify(clicks));
  } finally {
    await context.close();
  }
}

// The waiting page on each side. The old page shows it when the task list is empty. The Rust page
// has no slice that shows it yet, so the test shows the container and tells the player.
async function openWaiting(context, running, kind, { theme = null, blockSprout = false, badSprout = false } = {}) {
  if (theme) {
    await context.addInitScript((value) => {
      try {
        window.localStorage.setItem("theme-preference", value);
      } catch (_error) {
        // no storage
      }
    }, theme);
  }
  // The waiting page picks one of six loops. These checks are about the sprout, the loop the
  // old page draws in the same comparison, so every other file is answered with the sprout.
  // A blocked or unreadable file has to fail for whichever loop the page picked.
  const sprout = fs.readFileSync(path.join(REPO, "src/ai_intervention_agent/static/lottie/sprout.json"));
  if (blockSprout) await context.route("**/static/lottie/*.json", (route) => route.abort());
  else if (badSprout) {
    await context.route("**/static/lottie/*.json", (route) =>
      route.fulfill({ status: 200, contentType: "application/json", body: "<!doctype html><p>not json</p>" }),
    );
  } else {
    await context.route("**/static/lottie/*.json", (route) => {
      if (route.request().url().includes("/sprout.json")) return route.continue();
      return route.fulfill({ status: 200, contentType: "application/json", body: sprout });
    });
  }
  if (kind === "old") {
    const opened = await openOld(context, `${running.oracle.base}/`, { noTasks: true });
    await settle(500);
    return opened;
  }
  const opened = await openNew(context, `${running.site.base}/`);
  // The page says that the animation failed, and an aborted request adds the line of the engine.
  // The allowances cover this page only.
  if (badSprout) {
    allowNoiseIn(opened.logs, /^(?:Empty-state|Sprout) animation data failed to load(?::|; trying sprout:) the animation file is not JSON: expected value at line \d+ column \d+$/, "the section serves a file that is not JSON for the animation");
  }
  if (blockSprout) {
    allowNoiseIn(opened.logs, /^(?:Empty-state|Sprout) animation data failed to load(?::|; trying sprout:) the request to \/static\/lottie\/[a-z]+\.json failed: (?:Failed to fetch|Load failed|NetworkError when attempting to fetch resource\.)$/, "the section aborts the request for the animation");
    allowNoiseIn(opened.logs, /^Failed to load resource: (?:net::ERR_FAILED|WebKit encountered an internal error) @ \/static\/lottie\/[a-z]+\.json$/, "the section aborts the request for the animation");
  }
  await opened.page.evaluate(() => {
    document.getElementById("no-content-container").style.display = "flex";
  });
  await call(opened.page, "animation_call", "sync_playback");
  await settle(500);
  return opened;
}

const containerState = (page) =>
  page.evaluate(() => {
    const box = document.getElementById("hourglass-lottie");
    const rect = box.getBoundingClientRect();
    const canvas = box.querySelector("canvas");
    return {
      visible: rect.width > 0 && rect.height > 0 && getComputedStyle(document.getElementById("no-content-container")).display !== "none",
      canvas: canvas ? { width: canvas.width, height: canvas.height } : null,
      svg: box.querySelector("svg") !== null,
      html: canvas ? null : box.innerHTML.replace(/\s+/g, " ").trim(),
      paused: document.documentElement.classList.contains("aiia-ambient-paused"),
    };
  });

const distinct = (samples) => new Set(samples.map((item) => item[1]).filter((hash) => hash && hash !== "unreadable"));
const changes = (samples) => samples.slice(1).filter((item, index) => item[1] !== samples[index][1]).length;

async function sproutSection(E, browser, running) {
  const viewport = { width: 1280, height: 900 };
  // I-03 and I-04: the loop runs at 12 fps and repeats, and both pages draw the same frames.
  const frames = {};
  for (const theme of ["light", "dark"]) {
    for (const kind of ["new", "old"]) {
      const context = await newContext(browser, { viewport, locale: "en-US" });
      await context.addInitScript(installHelpers);
      try {
        const { page, logs } = await openWaiting(context, running, kind === "new" ? "new" : "old", { theme });
        const state = await containerState(page);
        check(E, "I-03", `${kind} ${theme}: the waiting page shows a canvas in the container`, state.visible && state.canvas && state.canvas.width > 0 && !state.svg, JSON.stringify(state));
        const samples = await page.evaluate(() => window.__sample(7500));
        const seen = distinct(samples);
        const first = samples.find((item) => item[1] && item[1] !== "unreadable");
        const later = samples.filter((item) => item[0] > 5200).some((item) => first && item[1] === first[1]);
        const fps = changes(samples) / (samples[samples.length - 1][0] / 1000);
        check(E, "I-03", `${kind} ${theme}: the canvas changes about 12 times a second`, fps > 9 && fps < 14, `${fps.toFixed(1)} changes per second, ${seen.size} different frames`);
        check(E, "I-03", `${kind} ${theme}: the loop comes back to its first frame within 7.5 s`, later, `${seen.size} different frames`);
        check(E, "I-03", `${kind} ${theme}: no console error or warning`, noise(logs).length === 0 && logs.errors.length === 0, JSON.stringify(noise(logs)));
        frames[`${kind}-${theme}`] = seen;
      } finally {
        await context.close();
      }
    }
    const mine = frames[`new-${theme}`];
    const theirs = frames[`old-${theme}`];
    const common = [...mine].filter((hash) => theirs.has(hash)).length;
    check(E, "I-04", `${theme}: the Rust page draws the frames that lottie-web draws, pixel for pixel`, mine.size >= 50 && common === mine.size && common === theirs.size, `${mine.size} frames in the Rust page, ${theirs.size} in the old page, ${common} equal`);
  }
  check(E, "I-04", "the light frames differ from the dark frames", ![...frames["new-light"]].some((hash) => frames["new-dark"].has(hash)), "");

  // I-05: a hidden page and a blurred window pause the loop and keep its frame.
  for (const kind of ["new", "old"]) {
    const context = await newContext(browser, { viewport, locale: "en-US" });
    await context.addInitScript(installHelpers);
    try {
      const { page } = await openWaiting(context, running, kind);
      const running1 = changes(await page.evaluate(() => window.__sample(600)));
      check(E, "I-05", `${kind}: the loop runs before the pause`, running1 > 2, String(running1));
      await page.evaluate(() => window.dispatchEvent(new Event("blur")));
      await settle(200);
      const blurred = await page.evaluate(() => window.__sample(700));
      const heldBlur = (await containerState(page)).paused;
      check(E, "I-05", `${kind}: a blur pauses the loop and marks the page`, changes(blurred) === 0 && heldBlur, `${changes(blurred)} changes, paused class ${heldBlur}`);
      const frozen = blurred[blurred.length - 1][1];
      // The first sample comes within a frame of the focus, before the loop has moved on.
      const resumed = await page.evaluate(() => {
        window.dispatchEvent(new Event("focus"));
        return window.__sample(700);
      });
      check(E, "I-05", `${kind}: focus resumes the loop from the frame it stopped on`, changes(resumed) > 2 && !(await containerState(page)).paused && resumed[0][1] === frozen, `${changes(resumed)} changes, first frame ${resumed[0][1]} against ${frozen}`);
      await page.evaluate(() => {
        Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
        document.dispatchEvent(new Event("visibilitychange"));
      });
      await settle(200);
      const hidden = await page.evaluate(() => window.__sample(700));
      check(E, "I-05", `${kind}: a hidden page pauses the loop`, changes(hidden) === 0 && (await containerState(page)).paused, `${changes(hidden)} changes`);
      await page.evaluate(() => {
        delete document.hidden;
        document.dispatchEvent(new Event("visibilitychange"));
      });
      await settle(200);
      const shown = await page.evaluate(() => window.__sample(700));
      check(E, "I-05", `${kind}: a shown page resumes the loop`, changes(shown) > 2 && !(await containerState(page)).paused, `${changes(shown)} changes`);
      // A blur that nothing undoes ends at the next click.
      await page.evaluate(() => window.dispatchEvent(new Event("blur")));
      await settle(200);
      await page.mouse.click(5, 5);
      await settle(200);
      const clicked = await page.evaluate(() => window.__sample(700));
      check(E, "I-05", `${kind}: a click after a blur resumes the loop`, changes(clicked) > 2, `${changes(clicked)} changes`);
    } finally {
      await context.close();
    }
  }

  // I-06: with sprout.json blocked, or answered with text that is not JSON, the inline SVG takes
  // the place of the canvas.
  const fallback = {};
  for (const [label, options] of [["a blocked", { blockSprout: true }], ["a not-JSON", { badSprout: true }]]) {
    for (const kind of ["new", "old"]) {
      const context = await newContext(browser, { viewport, locale: "en-US" });
      await context.addInitScript(installHelpers);
      try {
        const { page, logs } = await openWaiting(context, running, kind, options);
        const state = await containerState(page);
        fallback[`${label}-${kind}`] = state;
        const warned = logs.console.filter((entry) => /Sprout animation data failed to load/.test(entry.text));
        check(E, "I-06", `${kind}: ${label} sprout.json shows the fallback SVG and no canvas`, state.svg && state.canvas === null, JSON.stringify({ svg: state.svg, canvas: state.canvas }));
        check(E, "I-06", `${kind}: ${label} sprout.json makes the console say that the data failed to load`, warned.length >= 1, JSON.stringify(warned.map((entry) => entry.text)));
      } finally {
        await context.close();
      }
    }
    const [mine, theirs] = [fallback[`${label}-new`], fallback[`${label}-old`]];
    check(E, "I-06", `${label} sprout.json: the fallback markup is the same in both pages`, mine && theirs && mine.html === theirs.html, mine && theirs ? `${(mine.html || "").length} and ${(theirs.html || "").length} chars` : "");
  }

  // I-07: a theme change repaints with the other palette and keeps the frame.
  for (const kind of ["new", "old"]) {
    const context = await newContext(browser, { viewport, locale: "en-US" });
    await context.addInitScript(installHelpers);
    try {
      const { page } = await openWaiting(context, running, kind, { theme: "dark" });
      const warm = await page.evaluate(() => window.__sample(1500));
      const startHash = warm.find((item) => item[1] && item[1] !== "unreadable")[1];
      await page.evaluate(() => window.dispatchEvent(new Event("blur")));
      await settle(300);
      const stopped = (await page.evaluate(() => window.__sample(300))).pop()[1];
      check(E, "I-07", `${kind}: the loop stands on a frame after the first second`, stopped !== startHash, "");
      await flip(kind, page);
      await settle(600);
      const light = (await page.evaluate(() => window.__sample(300))).pop()[1];
      const lightAgain = (await page.evaluate(() => window.__sample(300))).pop()[1];
      check(E, "I-07", `${kind}: the theme change repaints the paused frame with the other palette`, light && light !== stopped && light === lightAgain, "");
      await flip(kind, page);
      await settle(600);
      const back = (await page.evaluate(() => window.__sample(300))).pop()[1];
      check(E, "I-07", `${kind}: and back, the same frame comes back, so the frame was kept`, back === stopped, "");
      const paused = (await containerState(page)).paused;
      check(E, "I-07", `${kind}: the loop stays paused through the changes`, paused, "");
    } finally {
      await context.close();
    }
  }
}

const OVERLAY = "#aiia-keyboard-shortcut-help-overlay";

const helpState = (page) =>
  page.evaluate((selector) => {
    const overlay = document.querySelector(selector);
    const container = document.querySelector(".container");
    const children = container ? [...container.children] : [];
    const active = document.activeElement;
    return {
      open: overlay !== null,
      html: overlay ? overlay.outerHTML : null,
      role: overlay ? overlay.getAttribute("role") : null,
      modal: overlay ? overlay.getAttribute("aria-modal") : null,
      label: overlay ? overlay.getAttribute("aria-label") : null,
      inert: children.length > 0 && children.every((child) => child.hasAttribute("inert")),
      someInert: children.some((child) => child.hasAttribute("inert")),
      children: children.length,
      inBody: overlay ? overlay.parentNode === document.body : null,
      active: active ? (active.className || active.id || active.tagName) : null,
      onCard: active ? active.classList.contains("aiia-kshelp-card") : false,
      scrollY: window.scrollY,
    };
  }, OVERLAY);

async function helpSection(E, browser, running) {
  const context = await newContext(browser, { viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installHelpers);
  try {
    const { fresh, old } = await openBoth(context, running);
    const pages = { fresh: fresh.page, old: old.page };
    const seen = {};
    for (const [kind, page] of Object.entries(pages)) {
      await page.bringToFront();
      // Focus a control that is not a text box, so that `?` is not typed into it.
      await page.evaluate(() => {
        const button = document.querySelector(".theme-toggle-btn");
        button.focus();
        window.__focused = button;
      });
      await page.keyboard.press("?");
      await settle(200);
      const open = await helpState(page);
      seen[kind] = { open };
      check(E, "D-24", `${kind}: ? opens the help with role=dialog and aria-modal`, open.open && open.role === "dialog" && open.modal === "true" && open.inBody, JSON.stringify({ role: open.role, modal: open.modal, inBody: open.inBody }));
      check(E, "D-24", `${kind}: every child of .container is inert`, open.inert && open.children > 0, `${open.children} children`);
      check(E, "D-24", `${kind}: the focus is on the card`, open.onCard, String(open.active));
      await page.keyboard.press("Tab");
      await page.keyboard.press("Tab");
      const tabbed = await helpState(page);
      await page.keyboard.press("Shift+Tab");
      const shifted = await helpState(page);
      check(E, "D-24", `${kind}: Tab and Shift+Tab keep the focus on the card`, tabbed.onCard && shifted.onCard, JSON.stringify({ tab: tabbed.active, shift: shifted.active }));
      await page.keyboard.press("?");
      const again = await helpState(page);
      check(E, "D-24", `${kind}: ? while it is open does nothing`, again.open && again.html === open.html, "");
      await page.keyboard.press("Escape");
      await settle(200);
      const closed = await helpState(page);
      const restored = await page.evaluate(() => document.activeElement === window.__focused);
      check(E, "D-24", `${kind}: Escape closes it, lifts the inert marks and gives the focus back`, !closed.open && !closed.someInert && restored, JSON.stringify({ open: closed.open, someInert: closed.someInert, restored }));
      // A click outside the card closes it. A click on the card does not.
      await page.keyboard.press("?");
      await settle(100);
      await page.click(".aiia-kshelp-card");
      await settle(100);
      const afterCard = await helpState(page);
      await page.mouse.click(4, 4);
      await settle(100);
      const afterOutside = await helpState(page);
      check(E, "D-24", `${kind}: a click on the card keeps it open and a click outside closes it`, afterCard.open && !afterOutside.open && !afterOutside.someInert, JSON.stringify({ card: afterCard.open, outside: afterOutside.open }));
      // In a text box the key is a letter. The reply box of the old page is hidden while no task
      // is open, so both pages get a box of the test.
      await page.evaluate(() => {
        const box = document.createElement("textarea");
        box.id = "s10-probe";
        document.body.appendChild(box);
        box.focus();
      });
      await page.keyboard.type("?");
      const typed = await helpState(page);
      const text = await page.inputValue("#s10-probe");
      check(E, "D-24", `${kind}: ? typed in a text box is text and opens nothing`, !typed.open && text === "?", JSON.stringify({ open: typed.open, text }));
      await page.evaluate(() => document.getElementById("s10-probe").remove());
      // Ctrl and Meta with ? do nothing.
      await page.keyboard.press("Control+?");
      await page.keyboard.press("Alt+?");
      const modified = await helpState(page);
      check(E, "D-24", `${kind}: Ctrl+? and Alt+? do not open it`, !modified.open, "");
    }
    check(E, "D-24", "the overlay markup is the same in both pages", seen.fresh.open.html === seen.old.open.html, seen.fresh.open.html === seen.old.open.html ? "" : `${(seen.fresh.open.html || "").length} and ${(seen.old.open.html || "").length} chars`);
    // The seam that Ctrl+/ calls opens the same overlay.
    await fresh.page.evaluate(() => document.activeElement && document.activeElement.blur());
    const accepted = await call(fresh.page, "show_shortcut_help");
    await settle(200);
    const viaSeam = await helpState(fresh.page);
    check(E, "D-24", "the seam of Ctrl+/ opens the same overlay", accepted === true && viaSeam.open && viaSeam.html === seen.old.open.html, String(accepted));
    await fresh.page.keyboard.press("Escape");
    // The help is built from the translations, and the language switch does not break it.
    const noisy = noise(fresh.logs);
    check(E, "D-24", "the Rust page logs no error or warning", noisy.length === 0 && fresh.logs.errors.length === 0, JSON.stringify(noisy));
  } finally {
    await context.close();
  }
}

async function teardownSection(E, browser, running) {
  const context = await newContext(browser, { viewport: { width: 1280, height: 900 }, locale: "en-US" });
  await context.addInitScript(installHelpers);
  try {
    const { page, logs } = await openWaiting(context, running, "new");
    await page.keyboard.press("?");
    await settle(200);
    const before = await helpState(page);
    const outcome = await page.evaluate(async ({ appUrl }) => {
      const glue = await import(appUrl);
      glue.teardown();
      await new Promise((resolve) => setTimeout(resolve, 300));
      const container = document.querySelector(".container");
      return {
        overlay: document.getElementById("aiia-keyboard-shortcut-help-overlay") !== null,
        inert: container ? [...container.children].some((child) => child.hasAttribute("inert")) : null,
        canvas: document.querySelector("#hourglass-lottie canvas") !== null,
        paused: document.documentElement.classList.contains("aiia-ambient-paused"),
        refusedHelp: glue.show_shortcut_help(),
        refusedTheme: glue.toggle_theme(),
        refusedAnimation: glue.animation_call("retire"),
      };
    }, { appUrl: APP_URL });
    check(E, "S10-teardown", "the help was open before the teardown", before.open && before.inert, "");
    check(E, "S10-teardown", "the teardown takes the overlay, the inert marks and the canvas away", !outcome.overlay && outcome.inert === false && !outcome.canvas, JSON.stringify(outcome));
    check(E, "S10-teardown", "the exports refuse a page that is not running", outcome.refusedHelp === false && outcome.refusedTheme === false && outcome.refusedAnimation === false, JSON.stringify(outcome));
    await page.keyboard.press("?");
    await settle(200);
    const after = await helpState(page);
    check(E, "S10-teardown", "after the teardown ? opens nothing", !after.open, "");
    check(E, "S10-teardown", "no console error", noise(logs).length === 0 && logs.errors.length === 0, JSON.stringify(noise(logs)));
  } finally {
    await context.close();
  }
}

// A-06: the first paint with the dark theme stored. A script cannot take a picture of the first
// frame: a screenshot waits for a frame after the load. What it can read is what that frame is
// made from. A script that runs before the page keeps `data-theme` and the colors of `<html>` and
// `<body>` at DOMContentLoaded, at the first animation frame and when the engine reports a paint,
// and every value that `data-theme` takes before then. A light value anywhere is a flash.
function paintWatch() {
  const log = { history: [], dcl: null, frame: null, paints: [] };
  window.__paint = log;
  const read = () => {
    const root = document.documentElement;
    const body = document.body;
    return {
      theme: root ? root.getAttribute("data-theme") : null,
      rootBackground: root ? getComputedStyle(root).backgroundColor : null,
      bodyBackground: body ? getComputedStyle(body).backgroundColor : null,
      colorScheme: root ? getComputedStyle(root).colorScheme : null,
      meta: (document.querySelector('meta[name="theme-color"]') || {}).content || null,
    };
  };
  new MutationObserver(() => log.history.push(document.documentElement.getAttribute("data-theme"))).observe(document, {
    attributes: true,
    subtree: true,
    attributeFilter: ["data-theme"],
  });
  document.addEventListener("DOMContentLoaded", () => {
    log.dcl = read();
    requestAnimationFrame(() => {
      log.frame = read();
    });
  });
  try {
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) log.paints.push({ name: entry.name, ...read() });
    }).observe({ type: "paint", buffered: true });
  } catch {
    // an engine without paint timing keeps the list empty, and the check says so
  }
}

const luminance = (color) => {
  const [red, green, blue] = (/rgba?\((\d+),\s*(\d+),\s*(\d+)/.exec(color || "") || []).slice(1).map(Number);
  return red === undefined ? null : (0.2126 * red + 0.7152 * green + 0.0722 * blue) / 255;
};

async function firstPaintSection(E, browser, running) {
  const row = "A-06";
  const seen = {};
  for (const kind of ["new", "old"]) {
    const context = await newContext(browser, { viewport: { width: 1280, height: 900 }, locale: "en-US", colorScheme: "light" });
    await context.addInitScript(() => window.localStorage.setItem("theme-preference", "dark"));
    await context.addInitScript(paintWatch);
    try {
      const opened = kind === "new" ? await openNew(context, `${running.site.base}/`) : await openOld(context, `${running.oracle.base}/`);
      await settle(600);
      seen[kind] = await opened.page.evaluate(() => ({
        ...window.__paint,
        stored: window.localStorage.getItem("theme-preference"),
        settledMeta: (document.querySelector('meta[name="theme-color"]') || {}).content || null,
      }));
    } finally {
      await context.close();
    }
  }
  const show = (value) => JSON.stringify(value);
  for (const kind of ["new", "old"]) {
    const capture = seen[kind];
    const label = kind === "new" ? "the Rust page" : "the old page";
    check(E, row, `${label}: the stored dark theme is on <html> at DOMContentLoaded`, capture.dcl && capture.dcl.theme === "dark" && capture.stored === "dark", show(capture.dcl));
    check(E, row, `${label}: data-theme was never light up to the first frame`, !capture.history.includes("light") && capture.frame && capture.frame.theme === "dark", show({ history: capture.history, frame: capture.frame }));
    check(E, row, `${label}: the page behind the first frame is dark (body luminance below 0.25)`, luminance(capture.dcl && capture.dcl.bodyBackground) !== null && luminance(capture.dcl.bodyBackground) < 0.25 && luminance(capture.frame.bodyBackground) < 0.25, show({ dcl: capture.dcl && capture.dcl.bodyBackground, frame: capture.frame && capture.frame.bodyBackground }));
    check(E, row, `${label}: every paint that the engine reports (${capture.paints.length}) was made with the dark theme`, capture.paints.every((entry) => entry.theme === "dark" && luminance(entry.bodyBackground) < 0.25), show(capture.paints));
  }
  // The color of the browser toolbar (`theme-color`) is not part of the page. The old page sets it
  // in a DOMContentLoaded handler of `theme.js`, so it is set before the first frame. The Rust
  // page sets it when the WebAssembly page starts, which can be after the first frame. Its value
  // when the page has settled is compared, and the value at the first frame goes into the detail.
  const pageOnly = (reading) => reading && { theme: reading.theme, rootBackground: reading.rootBackground, bodyBackground: reading.bodyBackground, colorScheme: reading.colorScheme };
  check(E, row, "both pages read the same page colors at DOMContentLoaded and at the first frame", JSON.stringify([pageOnly(seen.new.dcl), pageOnly(seen.new.frame)]) === JSON.stringify([pageOnly(seen.old.dcl), pageOnly(seen.old.frame)]), show({ new: [pageOnly(seen.new.dcl), pageOnly(seen.new.frame)], old: [pageOnly(seen.old.dcl), pageOnly(seen.old.frame)] }));
  check(E, row, "the theme-color meta is the same at DOMContentLoaded and once the page has started", seen.new.dcl.meta === seen.old.dcl.meta && seen.new.settledMeta === seen.old.settledMeta && seen.new.settledMeta === "#1a1a1f", `at DOMContentLoaded new ${seen.new.dcl.meta}, old ${seen.old.dcl.meta}; at the first frame new ${seen.new.frame.meta}, old ${seen.old.frame.meta}; settled new ${seen.new.settledMeta}, old ${seen.old.settledMeta}`);
  check(E, row, "both pages report the same paints", JSON.stringify(seen.new.paints.map((entry) => entry.name)) === JSON.stringify(seen.old.paints.map((entry) => entry.name)), show({ new: seen.new.paints.map((entry) => entry.name), old: seen.old.paints.map((entry) => entry.name) }));
}

const SECTIONS = {
  "first-paint": firstPaintSection,
  theme: themeSection,
  "tri-state": triStateSection,
  sprout: sproutSection,
  help: helpSection,
  teardown: teardownSection,
};

// How a browser starts. On the Mac that ran these checks, Chromium gave a page between 10 and 35
// frames a second, and the rate changed from minute to minute. WebKit gave 54 to 60 on the same
// Mac. I-03 and I-04 look at every frame of the sprout loop, which runs at 12 fps. A page that gets
// fewer than about 24 frames a second (twice that rate) can skip frames. The old page and the Rust
// page then draw different sets of frames, and the checks fail with no change in either page. With
// the frame rate limit off, a page that draws gets its next frame at once. The flag is Chromium's.
// WebKit gets none. `tools/browser/README.md` has the numbers.
function launchOptions(engine) {
  return engine === "chromium" ? { args: ["--disable-frame-rate-limit"] } : {};
}

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  const running = await startSite({ work: WORK, lang: "en" });
  try {
    for (const engine of ENGINES) {
      const browser = await playwright[engine].launch(launchOptions(engine));
      try {
        for (const [name, run] of Object.entries(SECTIONS)) {
          if (ONLY && !ONLY.split(",").includes(name)) continue;
          try {
            await run(engine, browser, running);
          } catch (error) {
            const first = String((error && error.stack) || error).split("\n").slice(0, 3).join(" | ");
            check(engine, `S10-${name}`, `the section ${name} ran to its end`, false, first);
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
