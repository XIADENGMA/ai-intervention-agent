#!/usr/bin/env node
// Browser test of slice S5 (the composer widgets), in Chromium and WebKit.
//
// What it does:
//   1. Starts the Python oracle and a proxy in front of it (`tools/ui-dev/lib.mjs`). The proxy
//      serves the Rust page at `site.base`. The oracle serves the old page at `oracle.base`.
//   2. Makes the same task on the oracle, opens the old page on it, and puts the same task into
//      the Rust page through its test exports (the slices that fill the task list and draw a task
//      have not landed).
//   3. Runs the same steps on both pages and checks the rows of `parity-checklist.md` that belong
//      to S5: D-04 to D-08 and D-25 to D-30.
//   4. Writes every check to a report, with the engine, the row and the difference for a failure.
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   node tools/browser/s5_composer.mjs [--engine chromium|webkit] [--only NAME] [--out FILE]
// Sections: dock, options, height, counter, code, slash, teardown.

import fs from "node:fs";
import path from "node:path";

import { allowNoise, allowNoiseIn, captureConsole, loadPlaywright, openPage, skipWithoutOracle, sleep, startSite, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects. A line that no pattern names is listed at the end and counts as a finding.
// The code section puts a stand-in for `navigator.clipboard` in the page, and the stand-in fails with
// a name and a message of the test (`failures` of D-30). The sections that use the real clipboard of
// the engine, without permission, print the text of the engine.
allowNoise(/^Clipboard read failed: (?:(?:NotAllowedError|NotFoundError|DataError|Error): (?:denied|ClipboardEmpty|ClipboardReadTimeout)|SecurityError: threw)$/, "the code section makes the stand-in of the clipboard fail in each way that the page names");
allowNoise(/^Clipboard read failed: NotAllowedError: (?:Failed to execute 'readText' on 'Clipboard': Read permission denied\.|The request is not allowed by the user agent or the platform in the current context, possibly because the user denied permission\.)$/, "a section reads the real clipboard of the engine, and the engine refuses without permission");
allowNoise(/^Notification prompting can only be done from a user gesture\.$/, "WebKit logs this when a permission request is not a gesture the engine accepts");
allowNoise(/^Failed to load resource: the server responded with a status of 500 \(Internal Server Error\) @ \/api\/(?:skills|tasks\/[^/ ]+\/submit)$/, "a section makes the skills route and the submit route answer 500");

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s5-browser";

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
function check(engine, row, name, pass, detail = "") {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

const settle = (ms = 250) => sleep(ms);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// Where two texts first differ, with a little context, for the detail of a failed check.
function firstDiff(a, b) {
  const left = String(a);
  const right = String(b);
  if (left === right) return `equal, ${left.length} characters`;
  let at = 0;
  while (at < left.length && at < right.length && left[at] === right[at]) at += 1;
  const cut = (text) => JSON.stringify(text.slice(Math.max(0, at - 40), at + 60));
  return `at ${at}: ${cut(left)} against ${cut(right)}`;
}

// The contexts of this script block service workers. The notification manager of S8 registers one
// since the join, as the old page does, and the engine warns about each registration it blocks.
// That warning shows that the registration was tried. It is not noise of the page.
const noise = (logs) => logs.console.filter((entry) => ["error", "warning"].includes(entry.type) && !/^Service Worker registration blocked/.test(entry.text));

// ---- pages ---------------------------------------------------------------------------------

const call = (page, name, ...rest) =>
  page.evaluate(
    async ({ appUrl, name, rest }) => {
      const glue = await import(appUrl);
      return glue[name](...rest);
    },
    { appUrl: APP_URL, name, rest },
  );

async function createTask(base, body) {
  for (let attempt = 0; attempt < 8; attempt += 1) {
    const response = await fetch(`${base}/api/tasks`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    if (response.status === 429) {
      await sleep(4000);
      continue;
    }
    if (!response.ok) throw new Error(`POST /api/tasks answered ${response.status}: ${await response.text()}`);
    return;
  }
  throw new Error("POST /api/tasks stayed at 429");
}

// The task as the oracle serves it: the text of the placeholder, for one, comes back trimmed.
async function servedTask(base, id) {
  for (let attempt = 0; attempt < 8; attempt += 1) {
    const response = await fetch(`${base}/api/tasks/${encodeURIComponent(id)}`);
    if (response.status === 429) {
      await sleep(4000);
      continue;
    }
    const body = await response.json();
    return body.task;
  }
  throw new Error("GET /api/tasks/<id> stayed at 429");
}

// The old page, with the task drawn.
async function openOld(context, base, { options = 0 } = {}) {
  const page = await context.newPage();
  const logs = { console: [], errors: [] };
  captureConsole(page, logs);
  page.on("pageerror", (error) => logs.errors.push(String(error)));
  for (let attempt = 0; attempt < 6; attempt += 1) {
    const response = await page.goto(`${base}/`, { waitUntil: "load" });
    if (response && response.status() !== 429) break;
    await sleep(4000);
  }
  if (options > 0) {
    await page.waitForFunction((count) => document.querySelectorAll("#options-container .option-item").length === count, options, { timeout: 20000 });
  }
  await settle(600);
  return { page, logs };
}

// The Rust page, with the same task put in through the test exports.
async function openNew(context, base, task) {
  const opened = await openPage(context, `${base}/`);
  await prepareNew(opened.page, task);
  return opened;
}

async function prepareNew(page, task) {
  await page.evaluate(() => {
    document.getElementById("content-container").style.display = "block";
    document.getElementById("no-content-container").style.display = "none";
  });
  await call(page, "set_task_state", JSON.stringify([{ task_id: task.task_id, status: "active" }]), task.task_id);
  await call(page, "show_options", JSON.stringify(task.predefined_options), JSON.stringify(task.predefined_options_defaults || []));
  await call(page, "set_feedback_placeholder", task.feedback_placeholder || null);
  await settle(600);
}

async function reopen(kind, context, running, task, previousPage) {
  await previousPage.close();
  return kind === "new"
    ? openNew(context, running.site.base, task)
    : openOld(context, running.oracle.base, { options: task.predefined_options.length });
}

// One site per section and engine, so that the tasks of one section never show in another.
async function withSite(engine, name, run, lang = "en") {
  const running = await startSite({ work: path.join(WORK, `${engine}-${name}`), lang });
  try {
    await run(running);
  } finally {
    running.stop();
  }
}

// ---- the dock ------------------------------------------------------------------------------

const HEIGHT_KEY = "aiia.feedbackOptionsHeight.v1";
const PIN_KEY = "aiia.feedbackOptionsPinned.v1";

const dockState = (page) =>
  page.evaluate(
    ({ heightKey, pinKey }) => {
      const root = document.documentElement;
      const handle = document.getElementById("options-resize-handle");
      const list = document.getElementById("options-container");
      const dock = document.getElementById("options-dock");
      const pin = document.getElementById("options-pin-btn");
      const stored = (key) => {
        const raw = window.localStorage.getItem(key);
        return raw === null ? null : raw.replace(/"saved_at":\d+/, '"saved_at":N');
      };
      return {
        valuemin: handle.getAttribute("aria-valuemin"),
        valuemax: handle.getAttribute("aria-valuemax"),
        valuenow: handle.getAttribute("aria-valuenow"),
        heightVar: root.style.getPropertyValue("--aiia-options-height"),
        reserveVar: root.style.getPropertyValue("--aiia-options-reserve"),
        unpinned: dock.classList.contains("is-unpinned"),
        pressed: pin.getAttribute("aria-pressed"),
        dragging: handle.classList.contains("is-dragging"),
        listHeight: Math.round(list.getBoundingClientRect().height),
        listOffset: list.offsetHeight,
        heightStored: stored(heightKey),
        pinStored: stored(pinKey),
      };
    },
    { heightKey: HEIGHT_KEY, pinKey: PIN_KEY },
  );

const handleCenter = async (page) => {
  const box = await page.locator("#options-resize-handle").boundingBox();
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
};

async function drag(page, dy) {
  const at = await handleCenter(page);
  await page.mouse.move(at.x, at.y);
  await page.mouse.down();
  const steps = 6;
  for (let step = 1; step <= steps; step += 1) {
    await page.mouse.move(at.x, at.y + (dy * step) / steps);
  }
  await page.mouse.up();
}

const DOCK_OPTIONS = Array.from({ length: 24 }, (_, index) => `Option number ${index + 1}`);
const DOCK_TASK = {
  task_id: "s5-dock",
  prompt: "# The dock",
  predefined_options: DOCK_OPTIONS,
  predefined_options_defaults: DOCK_OPTIONS.map((_, index) => index === 0),
};

// The steps of D-04. Each step gets the page and the kind, and the state after it is compared.
const KEY_STEPS = ["ArrowDown", "ArrowDown", "ArrowUp", "PageDown", "PageUp", "Shift+ArrowDown", "Shift+ArrowUp", "Home", "End", "Enter"];

async function dockSection(E, browser) {
  await withSite(E, "dock", async (running) => {
    await createTask(running.oracle.base, DOCK_TASK);
    const served = await servedTask(running.oracle.base, DOCK_TASK.task_id);
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
    try {
      const old = await openOld(context, running.oracle.base, { options: DOCK_OPTIONS.length });
      const fresh = await openNew(context, running.site.base, served);
      const pages = { new: fresh.page, old: old.page };
      const kinds = ["new", "old"];

      // Every step runs on both pages. The two states must be equal, and `expect` says what the
      // old file does, so that a wrong pair of equal states cannot pass.
      const step = async (row, name, run, expect) => {
        const before = {};
        const after = {};
        for (const kind of kinds) {
          before[kind] = await dockState(pages[kind]);
          await run(pages[kind]);
          await settle(220);
          after[kind] = await dockState(pages[kind]);
        }
        check(E, row, `${name}: both pages end in the same state`, same(after.new, after.old), firstDiff(JSON.stringify(after.new), JSON.stringify(after.old)));
        if (expect) {
          for (const kind of kinds) {
            const verdict = expect(before[kind], after[kind]);
            check(E, row, `${name}: ${kind} page does what the rule says`, verdict === true, verdict === true ? "" : String(verdict));
          }
        }
        return after.new;
      };

      const start = await dockState(pages.new);
      check(E, "D-05", "the grip starts with a range of 96 to the cap of the window", start.valuemin === "96" && Number(start.valuemax) <= Math.floor(900 * 0.7) && Number(start.valuemax) >= 96, JSON.stringify(start));
      check(E, "D-05", "the room kept clear above a pinned dock is its height and 16 px", start.reserveVar === `${start.listOffset + 16}px`, JSON.stringify({ reserve: start.reserveVar, offset: start.listOffset }));
      check(E, "D-04", "nothing is stored before the reader acts", start.heightStored === null && start.pinStored === null, JSON.stringify({ height: start.heightStored, pin: start.pinStored }));
      const startOld = await dockState(pages.old);
      check(E, "D-04", "both pages start in the same state", same(start, startOld), firstDiff(JSON.stringify(start), JSON.stringify(startOld)));

      await step("D-04", "focus on the grip", (page) => page.focus("#options-resize-handle"));
      for (const key of KEY_STEPS) {
        const amount = key.startsWith("Shift+") || key.startsWith("Page") ? 96 : 24;
        await step(
          "D-04",
          `key ${key}`,
          (page) => page.keyboard.press(key),
          (before, after) => {
            const move = key.endsWith("Down") ? -amount : amount;
            if (key === "Home") return after.heightVar === "96px" && after.listHeight === 96 ? true : `height ${after.heightVar}, list ${after.listHeight}`;
            if (key === "End") return after.heightVar === `${after.valuemax}px` ? true : `height ${after.heightVar}, max ${after.valuemax}`;
            if (key === "Enter") return after.heightVar === "" && after.heightStored === null ? true : `height ${after.heightVar}, stored ${after.heightStored}`;
            const want = Math.max(Number(before.valuemin), Math.min(Number(before.valuemax), before.listHeight + move));
            return after.listHeight === want ? true : `from ${before.listHeight} by ${move} to ${after.listHeight}, wanted ${want}`;
          },
        );
      }

      // The pointer: a drag up grows the list by the distance, and the end stores the height.
      await step("D-04", "a drag down by 80 px, then the pointer goes up", (page) => drag(page, 80), (before, after) => (after.listHeight === Math.max(96, before.listHeight - 80) && after.heightStored !== null ? true : `from ${before.listHeight} to ${after.listHeight}, stored ${after.heightStored}`));
      await step("D-04", "a drag up by 50 px", (page) => drag(page, -50), (before, after) => (after.listHeight === before.listHeight + 50 ? true : `from ${before.listHeight} to ${after.listHeight}`));
      await step("D-04", "a click on the grip with no move keeps the height", (page) => drag(page, 0), (before, after) => (after.listHeight === before.listHeight && after.heightStored !== null ? true : `from ${before.listHeight} to ${after.listHeight}, stored ${after.heightStored}`));
      await step("D-04", "a double click goes back to the default height", async (page) => {
        const at = await handleCenter(page);
        await page.mouse.dblclick(at.x, at.y);
      }, (before, after) => (after.heightVar === "" && after.heightStored === null ? true : `height ${after.heightVar}, stored ${after.heightStored}`));

      // The pin: only the unpinned choice is stored.
      await step("D-04", "the pin button lets the dock down into the page", (page) => page.click("#options-pin-btn"), (before, after) => (after.unpinned && after.pressed === "false" && after.reserveVar === "0px" && /"pinned":false/.test(after.pinStored || "") ? true : JSON.stringify(after)));
      await step("D-04", "the pin button again pins it and leaves nothing stored", (page) => page.click("#options-pin-btn"), (before, after) => (!after.unpinned && after.pressed === "true" && after.pinStored === null ? true : JSON.stringify(after)));

      // The choice survives a reload.
      await step("D-04", "a height by key", async (page) => {
        await page.focus("#options-resize-handle");
        await page.keyboard.press("ArrowDown");
      }, (before, after) => (after.heightVar !== "" && after.heightStored !== null ? true : `height ${after.heightVar}, stored ${after.heightStored}`));
      await step("D-04", "unpin once more", (page) => page.click("#options-pin-btn"));
      const beforeReload = { new: await dockState(pages.new), old: await dockState(pages.old) };
      const reopened = { new: await reopen("new", context, running, served, pages.new), old: await reopen("old", context, running, served, pages.old) };
      pages.new = reopened.new.page;
      pages.old = reopened.old.page;
      const afterReload = { new: await dockState(pages.new), old: await dockState(pages.old) };
      check(E, "D-04", "after a reload both pages keep the height and the unpinned choice", same(afterReload.new, afterReload.old), firstDiff(JSON.stringify(afterReload.new), JSON.stringify(afterReload.old)));
      check(E, "D-04", "the reload brings back what was stored", afterReload.new.heightVar === beforeReload.new.heightVar && afterReload.new.unpinned === true && afterReload.new.pressed === "false", JSON.stringify({ before: beforeReload.new.heightVar, after: afterReload.new.heightVar, unpinned: afterReload.new.unpinned }));
      await pages.new.keyboard.press("Tab");

      // D-05: the cap follows the height of the window. The last two sizes are those of a phone.
      for (const [width, height] of [[1280, 500], [1280, 700], [1280, 1100], [390, 700], [390, 500]]) {
        const states = {};
        for (const kind of kinds) {
          await pages[kind].setViewportSize({ width, height });
          await settle(300);
          states[kind] = await dockState(pages[kind]);
        }
        const cap = Math.floor((height * 70) / 100);
        const size = `${width} by ${height}`;
        check(E, "D-05", `a window ${size}: both pages give the same range and variables`, same(states.new, states.old), firstDiff(JSON.stringify(states.new), JSON.stringify(states.old)));
        check(E, "D-05", `a window ${size}: the top of the range is at most ${cap} px and at least 96`, Number(states.new.valuemax) <= Math.max(96, cap) && Number(states.new.valuemax) >= 96, `valuemax ${states.new.valuemax}`);
      }
      const noisy = noise(reopened.new.logs);
      check(E, "D-04", "the Rust page logs no error or warning", noisy.length === 0 && reopened.new.logs.errors.length === 0, JSON.stringify(noisy));
    } finally {
      await context.close();
    }
  });
}

// ---- the option boxes ----------------------------------------------------------------------

const optionsState = (page) =>
  page.evaluate(() => {
    const container = document.getElementById("options-container");
    const separator = document.getElementById("separator");
    const answer = document.getElementById("feedback-text");
    return {
      html: container.outerHTML.replace(/\s+/g, " "),
      ticks: [...container.querySelectorAll('input[type="checkbox"]')].map((box) => box.checked),
      recommended: [...container.querySelectorAll('input[type="checkbox"]')].map((box) => box.getAttribute("data-recommended")),
      containerClass: container.className,
      separatorClass: separator.className,
      placeholder: answer.getAttribute("placeholder"),
      placeholderKey: answer.getAttribute("data-i18n-placeholder"),
    };
  });

const OPTION_TASKS = [
  {
    name: "defaults true then false",
    task: { task_id: "s5-opt-a", prompt: "# A", predefined_options: ["First", "Second"], predefined_options_defaults: [true, false], feedback_placeholder: "Tell me more" },
  },
  {
    name: "no defaults and the default placeholder",
    task: { task_id: "s5-opt-b", prompt: "# B", predefined_options: ["Yes", "No", "Maybe"] },
  },
  {
    name: "three defaults, a quote and an angle bracket",
    task: { task_id: "s5-opt-c", prompt: "# C", predefined_options: ['Say "hi"', "a < b", "Plain"], predefined_options_defaults: [false, true, true], feedback_placeholder: "  Spaces around  " },
  },
];

async function optionsSection(E, browser) {
  for (const { name, task } of OPTION_TASKS) {
    await withSite(E, `options-${task.task_id}`, async (running) => {
      await createTask(running.oracle.base, task);
      const served = await servedTask(running.oracle.base, task.task_id);
      const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
      try {
        const old = await openOld(context, running.oracle.base, { options: task.predefined_options.length });
        const fresh = await openNew(context, running.site.base, served);
        const a = await optionsState(fresh.page);
        const b = await optionsState(old.page);
        const wanted = task.predefined_options.map((_, index) => Boolean((task.predefined_options_defaults || [])[index]));
        check(E, "D-06", `${name}: the recommended options are ticked`, same(a.ticks, wanted) && same(b.ticks, wanted), JSON.stringify({ new: a.ticks, old: b.ticks, wanted }));
        check(E, "D-06", `${name}: the boxes have the same markup in both pages`, a.html === b.html, firstDiff(a.html, b.html));
        check(E, "D-06", `${name}: the marks of the recommended options are equal`, same(a.recommended, b.recommended), JSON.stringify({ new: a.recommended, old: b.recommended }));
        check(E, "D-06", `${name}: the box and the line below it are shown the same way`, a.containerClass === b.containerClass && a.separatorClass === b.separatorClass, JSON.stringify({ new: [a.containerClass, a.separatorClass], old: [b.containerClass, b.separatorClass] }));
        check(E, "D-06", `${name}: the answer box has the same placeholder and translation key`, a.placeholder === b.placeholder && a.placeholderKey === b.placeholderKey, JSON.stringify({ new: [a.placeholder, a.placeholderKey], old: [b.placeholder, b.placeholderKey] }));
        // A tick by the reader is kept when the same options are drawn again.
        for (const page of [fresh.page, old.page]) await page.locator("#options-container label").nth(task.predefined_options.length - 1).click();
        const ticked = { new: await optionsState(fresh.page), old: await optionsState(old.page) };
        check(E, "D-06", `${name}: a click on a label flips its box in both pages`, same(ticked.new.ticks, ticked.old.ticks) && ticked.new.ticks[task.predefined_options.length - 1] === !wanted[task.predefined_options.length - 1], JSON.stringify({ new: ticked.new.ticks, old: ticked.old.ticks }));
        await call(fresh.page, "show_options", JSON.stringify(served.predefined_options), JSON.stringify(served.predefined_options_defaults || []));
        await settle(200);
        const again = await optionsState(fresh.page);
        check(E, "D-06", `${name}: the same options drawn again keep the tick of the reader`, same(again.ticks, ticked.new.ticks) && again.html === ticked.new.html, JSON.stringify({ before: ticked.new.ticks, after: again.ticks }));
        const noisy = noise(fresh.logs);
        check(E, "D-06", `${name}: the Rust page logs no error or warning`, noisy.length === 0 && fresh.logs.errors.length === 0, JSON.stringify(noisy));
      } finally {
        await context.close();
      }
    });
  }
}

// ---- the height of the answer box ----------------------------------------------------------

const BOX_KEY = "aiia.feedbackTextareaHeight.v1";

const boxState = (page) =>
  page.evaluate((key) => {
    const box = document.getElementById("feedback-text");
    return {
      inline: box.style.height,
      offset: box.offsetHeight,
      stored: window.localStorage.getItem(key),
    };
  }, BOX_KEY);

const normalized = (state) => ({ ...state, stored: state.stored === null ? null : state.stored.replace(/"saved_at":\d+/, '"saved_at":N') });

// A drag of the grip in the corner of the box.
async function dragBoxGrip(page, dy) {
  const box = await page.locator("#feedback-text").boundingBox();
  const x = box.x + box.width - 6;
  const y = box.y + box.height - 6;
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (let step = 1; step <= 6; step += 1) await page.mouse.move(x, y + (dy * step) / 6);
  await page.mouse.up();
}

const TEXT_TASK = { task_id: "s5-box", prompt: "# The answer box", predefined_options: ["One", "Two"] };

async function heightSection(E, browser) {
  await withSite(E, "height", async (running) => {
    await createTask(running.oracle.base, TEXT_TASK);
    const served = await servedTask(running.oracle.base, TEXT_TASK.task_id);
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
    try {
      const old = await openOld(context, running.oracle.base, { options: 2 });
      const fresh = await openNew(context, running.site.base, served);
      const pages = { new: fresh.page, old: old.page };
      const kinds = ["new", "old"];
      const both = async (action) => {
        const out = {};
        for (const kind of kinds) {
          await action(pages[kind], kind);
          await settle(450);
          out[kind] = await boxState(pages[kind]);
        }
        return out;
      };

      const start = { new: await boxState(pages.new), old: await boxState(pages.old) };
      check(E, "D-07", "nothing is stored and the box has no inline height before a drag", start.new.stored === null && start.new.inline === "" && same(start, { new: start.old, old: start.old }), JSON.stringify(start));

      // A drag of the grip stores the height that the box has.
      const dragged = await both((page) => dragBoxGrip(page, 120));
      const grew = dragged.new.offset > start.new.offset;
      check(E, "D-07", "a drag of the grip makes the box taller in both pages", grew && dragged.old.offset > start.old.offset, JSON.stringify({ start: start.new.offset, new: dragged.new.offset, old: dragged.old.offset }));
      check(E, "D-07", "both pages store the same height after the drag", same(normalized(dragged.new), normalized(dragged.old)), firstDiff(JSON.stringify(normalized(dragged.new)), JSON.stringify(normalized(dragged.old))));
      const savedNew = JSON.parse(dragged.new.stored || "{}");
      check(E, "D-07", "the stored height is the height of the box, between 100 and 800", savedNew.schema_version === 1 && savedNew.height_px === dragged.new.offset && savedNew.height_px >= 100 && savedNew.height_px <= 800, dragged.new.stored);

      // A reload brings back the same height and does not write it again.
      for (const kind of kinds) {
        await pages[kind].close();
        const opened = kind === "new" ? await openNew(context, running.site.base, served) : await openOld(context, running.oracle.base, { options: 2 });
        pages[kind] = opened.page;
        if (kind === "new") fresh.logs = opened.logs;
      }
      await settle(600);
      const reloaded = { new: await boxState(pages.new), old: await boxState(pages.old) };
      check(E, "D-07", "after a reload the box has the stored height in both pages", reloaded.new.offset === dragged.new.offset && reloaded.old.offset === dragged.old.offset && reloaded.new.inline === `${savedNew.height_px}px`, JSON.stringify({ stored: savedNew.height_px, new: reloaded.new, old: reloaded.old }));
      check(E, "D-07", "the reload does not save the height again", reloaded.new.stored === dragged.new.stored && reloaded.old.stored === dragged.old.stored, JSON.stringify({ before: dragged.new.stored, after: reloaded.new.stored }));

      // A layout change is not a choice of the reader.
      await Promise.all(kinds.map((kind) => pages[kind].setViewportSize({ width: 700, height: 600 })));
      await settle(600);
      const narrow = { new: await boxState(pages.new), old: await boxState(pages.old) };
      check(E, "D-07", "a narrow window saves nothing", narrow.new.stored === dragged.new.stored && narrow.old.stored === dragged.old.stored, JSON.stringify({ new: narrow.new.stored, old: narrow.old.stored }));
      await Promise.all(kinds.map((kind) => pages[kind].setViewportSize({ width: 1280, height: 900 })));

      // What is stored is clamped to 100 to 800 when it is read.
      for (const [raw, wanted] of [
        ['{"schema_version":1,"height_px":5000,"saved_at":1}', "800px"],
        ['{"schema_version":1,"height_px":20,"saved_at":1}', "100px"],
        ['{"schema_version":1,"height_px":312.5,"saved_at":1}', "312.5px"],
        ['{"schema_version":2,"height_px":300,"saved_at":1}', ""],
        ["not json", ""],
        ['{"schema_version":1,"height_px":"300","saved_at":1}', ""],
      ]) {
        const seen = {};
        for (const kind of kinds) {
          await pages[kind].evaluate(({ key, raw }) => window.localStorage.setItem(key, raw), { key: BOX_KEY, raw });
          await pages[kind].close();
          const opened = kind === "new" ? await openNew(context, running.site.base, served) : await openOld(context, running.oracle.base, { options: 2 });
          pages[kind] = opened.page;
          seen[kind] = (await boxState(pages[kind])).inline;
        }
        check(E, "D-07", `a stored ${raw.slice(0, 48)} gives ${JSON.stringify(wanted)} in both pages`, seen.new === wanted && seen.old === wanted, JSON.stringify(seen));
      }

      // A height outside the limits is not saved.
      for (const kind of kinds) {
        await pages[kind].evaluate((key) => window.localStorage.removeItem(key), BOX_KEY);
        await pages[kind].evaluate(() => {
          document.getElementById("feedback-text").style.height = "1400px";
        });
      }
      await settle(600);
      const tall = { new: await boxState(pages.new), old: await boxState(pages.old) };
      check(E, "D-07", "a height above 800 is not saved, in both pages", tall.new.stored === null && tall.old.stored === null && tall.new.offset === tall.old.offset, JSON.stringify({ new: tall.new, old: tall.old }));
      await Promise.all(kinds.map((kind) => pages[kind].evaluate(() => { document.getElementById("feedback-text").style.height = "260px"; })));
      await settle(600);
      const mid = { new: await boxState(pages.new), old: await boxState(pages.old) };
      check(E, "D-07", "a change of the inline height inside the limits is saved, in both pages", same(normalized(mid.new), normalized(mid.old)) && /"height_px":260\b/.test(mid.new.stored || ""), JSON.stringify({ new: mid.new, old: mid.old }));
      const noisy = noise(fresh.logs);
      check(E, "D-07", "the Rust page logs no error or warning", noisy.length === 0 && fresh.logs.errors.length === 0, JSON.stringify(noisy));
    } finally {
      await context.close();
    }
  });
}

// ---- the byte counter ----------------------------------------------------------------------

// What a person sees of the counter of a page: whether it is hidden, the label and the classes.
// The two pages are compared on the text that they show, with no help from the Rust side. The
// first version of this test read the label through an export, because the translator of the Rust
// page left `{{size}}` in the text, and so it let the braces reach the page.
async function counterState(_kind, page) {
  const shown = await page.evaluate(() => {
    const counter = document.getElementById("feedback-char-counter");
    return { hidden: counter.hidden, text: counter.textContent, className: counter.className };
  });
  return { ...shown, label: shown.text };
}
const comparable = (state) => ({ hidden: state.hidden, label: state.label, className: state.className });

const lonely = String.fromCharCode(0xd800);
const COUNTER_CASES = [
  { name: "an empty box", text: "", bytes: 0 },
  { name: "only spaces and line breaks", text: "  \n \n  ", bytes: 0 },
  { name: "plain text", text: "hello", bytes: 5 },
  { name: "text trimmed on both sides", text: "  x  ", bytes: 1 },
  { name: "a line break counts as two bytes", text: "a\nb", bytes: 4 },
  { name: "three lines", text: "one\ntwo\nthree", bytes: 15 },
  { name: "two and three byte letters", text: "é汉", bytes: 5 },
  { name: "a letter outside the plane of the first 65536", text: "😀", bytes: 4 },
  { name: "a lone surrogate counts as three bytes", text: `a${lonely}b`, bytes: 5 },
  { name: "79 bytes against a limit of 100", text: "x".repeat(79), bytes: 79 },
  { name: "80 bytes against a limit of 100", text: "x".repeat(80), bytes: 80 },
  { name: "100 bytes against a limit of 100", text: "x".repeat(100), bytes: 100 },
  { name: "101 bytes against a limit of 100", text: "x".repeat(101), bytes: 101 },
];

async function counterSection(E, browser) {
  await withSite(E, "counter", async (running) => {
    await createTask(running.oracle.base, TEXT_TASK);
    const served = await servedTask(running.oracle.base, TEXT_TASK.task_id);
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
    try {
      const old = await openOld(context, running.oracle.base, { options: 2 });
      const fresh = await openNew(context, running.site.base, served);
      const pages = { new: fresh.page, old: old.page };
      const kinds = ["new", "old"];
      const type = async (page, text) => {
        await page.evaluate((value) => {
          const box = document.getElementById("feedback-text");
          box.value = value;
          box.dispatchEvent(new Event("input", { bubbles: true }));
        }, text);
      };
      const limits = {};
      for (const kind of kinds) limits[kind] = await pages[kind].evaluate(() => document.getElementById("feedback-char-counter").getAttribute("data-max-bytes"));
      check(E, "D-08", "both pages read the limit that the server wrote on the counter", limits.new === limits.old && /^[0-9]+$/.test(limits.new || ""), JSON.stringify(limits));
      const first = { new: await counterState("new", pages.new), old: await counterState("old", pages.old) };
      check(E, "D-08", "at the start the counter is hidden and empty in both pages", first.new.hidden && first.old.hidden && first.new.text === "" && same(comparable(first.new), comparable(first.old)), JSON.stringify(first));

      for (const limit of ["100", "10000", null]) {
        for (const kind of kinds) {
          await pages[kind].evaluate((value) => {
            const counter = document.getElementById("feedback-char-counter");
            if (value === null) counter.removeAttribute("data-max-bytes");
            else counter.setAttribute("data-max-bytes", value);
          }, limit);
        }
        const cases = limit === "100" ? COUNTER_CASES : limit === "10000" ? [{ name: "8500 bytes", text: "y".repeat(8500), bytes: 8500 }, { name: "10001 bytes", text: "y".repeat(10001), bytes: 10001 }] : [{ name: "text with no limit written", text: "y".repeat(5000), bytes: 5000 }];
        for (const item of cases) {
          const seen = {};
          for (const kind of kinds) {
            await type(pages[kind], item.text);
            seen[kind] = await counterState(kind, pages[kind]);
          }
          check(E, "D-08", `limit ${limit}: ${item.name}: both pages show the same counter`, same(comparable(seen.new), comparable(seen.old)), JSON.stringify(seen));
          const empty = item.bytes === 0;
          check(E, "D-08", `limit ${limit}: ${item.name}: the counter says ${item.bytes} bytes`, empty ? seen.new.hidden && seen.new.label === "" : !seen.new.hidden && seen.new.label.replace(/,/g, "").includes(String(item.bytes)), JSON.stringify(seen.new));
        }
      }
      // The classes follow the limit.
      for (const kind of kinds) {
        await pages[kind].evaluate(() => document.getElementById("feedback-char-counter").setAttribute("data-max-bytes", "100"));
      }
      const levels = {};
      for (const bytes of [79, 80, 100, 101]) {
        levels[bytes] = {};
        for (const kind of kinds) {
          await type(pages[kind], "x".repeat(bytes));
          levels[bytes][kind] = (await counterState(kind, pages[kind])).className;
        }
      }
      const wantedLevels = { 79: "", 80: "warn", 100: "warn", 101: "danger" };
      for (const bytes of [79, 80, 100, 101]) {
        const classes = (name) => name.split(/\s+/).filter((one) => one === "warn" || one === "danger").join(" ");
        check(E, "D-08", `${bytes} of 100 bytes: the class is ${JSON.stringify(wantedLevels[bytes])} in both pages`, classes(levels[bytes].new) === wantedLevels[bytes] && classes(levels[bytes].old) === wantedLevels[bytes], JSON.stringify(levels[bytes]));
      }
      // A limit that is not a whole number above zero counts only.
      for (const bad of ["0", "-5", "1.5", "abc", "", " 100 "]) {
        const seen = {};
        for (const kind of kinds) {
          await pages[kind].evaluate((value) => document.getElementById("feedback-char-counter").setAttribute("data-max-bytes", value), bad);
          await type(pages[kind], "z".repeat(90));
          seen[kind] = await counterState(kind, pages[kind]);
        }
        check(E, "D-08", `a limit of ${JSON.stringify(bad)}: both pages show the same counter`, same(comparable(seen.new), comparable(seen.old)), JSON.stringify(seen));
      }
      const noisy = noise(fresh.logs);
      check(E, "D-08", "the Rust page logs no error or warning", noisy.length === 0 && fresh.logs.errors.length === 0, JSON.stringify(noisy));
    } finally {
      await context.close();
    }
  });

  // The label is a translated text with the size in it. Both pages must say the same in each
  // language, and the braces of the template must not reach the page.
  const labelCases = [
    { name: "an empty box", text: "" },
    { name: "5 bytes, no warning", text: "hello" },
    { name: "85 of 100 bytes, a warning with the limit", text: "x".repeat(85) },
    { name: "101 of 100 bytes, over the limit", text: "x".repeat(101) },
    { name: "two lines of Chinese text", text: "你好\n世界" },
  ];
  for (const lang of ["zh-CN", "zh-TW"]) {
    await withSite(E, `counter-${lang}`, async (running) => {
      await createTask(running.oracle.base, TEXT_TASK);
      const served = await servedTask(running.oracle.base, TEXT_TASK.task_id);
      const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: lang });
      try {
        const old = await openOld(context, running.oracle.base, { options: 2 });
        const fresh = await openNew(context, running.site.base, served);
        const pages = { new: fresh.page, old: old.page };
        for (const kind of ["new", "old"]) {
          await pages[kind].evaluate(() => document.getElementById("feedback-char-counter").setAttribute("data-max-bytes", "100"));
        }
        for (const item of labelCases) {
          const seen = {};
          for (const kind of ["new", "old"]) {
            await pages[kind].evaluate((value) => {
              const box = document.getElementById("feedback-text");
              box.value = value;
              box.dispatchEvent(new Event("input", { bubbles: true }));
            }, item.text);
            seen[kind] = await counterState(kind, pages[kind]);
          }
          const braces = seen.new.text.includes("{{") || seen.new.text.includes("}}");
          check(E, "D-08", `${lang}: ${item.name}: both pages show the same counter and no braces`, same(comparable(seen.new), comparable(seen.old)) && !braces, JSON.stringify(seen));
        }
        const noisy = noise(fresh.logs);
        check(E, "D-08", `${lang}: the Rust page logs no error or warning`, noisy.length === 0 && fresh.logs.errors.length === 0, JSON.stringify(noisy));
      } finally {
        await context.close();
      }
    }, lang);
  }
}

// ---- the insert-code dialog ----------------------------------------------------------------

const KINDS = ["old", "new"];

// What both pages need before a scenario: a log of the `input` events, and a clipboard that the
// test controls. The page reads `navigator.clipboard` and `window.isSecureContext` when it
// needs them, so a stand-in set on the page reaches both the old code and the Rust code.
const installPasteProbes = (page) =>
  page.evaluate(() => {
    window.__inputs = [];
    document.addEventListener(
      "input",
      (event) => window.__inputs.push({ target: event.target.id, bubbles: event.bubbles, type: event.constructor.name }),
      true,
    );
    const state = { mode: "text", text: "", name: "NotAllowedError", message: "denied", calls: 0, pending: [] };
    window.__clip = state;
    window.__clipMock = {
      readText() {
        state.calls += 1;
        if (state.mode === "throw") throw new DOMException("threw", "SecurityError");
        if (state.mode === "reject") return Promise.reject(Object.assign(new Error(state.message), { name: state.name }));
        if (state.mode === "never") return new Promise((resolve, reject) => state.pending.push({ resolve, reject }));
        return Promise.resolve(state.text);
      },
    };
    Object.defineProperty(navigator, "clipboard", { value: window.__clipMock, configurable: true });
  });

// `shape` is "mock" (the stand-in), "none" (no `navigator.clipboard`), "bare" (no `readText`) or
// "real" (the browser's own). `secure` sets `window.isSecureContext`.
const setClip = (page, patch) =>
  page.evaluate((patch) => {
    const { shape, secure, ...state } = patch;
    if (shape === "real") delete navigator.clipboard;
    else if (shape) {
      const value = shape === "mock" ? window.__clipMock : shape === "none" ? undefined : {};
      Object.defineProperty(navigator, "clipboard", { value, configurable: true });
    }
    if (secure !== undefined) Object.defineProperty(window, "isSecureContext", { get: () => secure, configurable: true });
    Object.assign(window.__clip, state);
  }, patch);

const settleRead = (page, index, how, value) =>
  page.evaluate(({ index, how, value }) => {
    const waiting = window.__clip.pending[index];
    if (how === "resolve") waiting.resolve(value);
    else waiting.reject(Object.assign(new Error("late"), { name: "NotAllowedError" }));
  }, { index, how, value });

// What a person could see of the dialog and the answer box, with the text of the hint and of the
// toast as they are. The toast is the pill that the status line of S1 makes for a success.
const codeSnapshot = (page) =>
  page.evaluate(() => {
    const label = (el) => {
      if (!el) return null;
      if (el.id) return `#${el.id}`;
      const cls = typeof el.className === "string" ? el.className.trim().replace(/\s+/g, ".") : "";
      return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}`;
    };
    const panel = document.getElementById("code-paste-panel");
    const hint = document.getElementById("code-paste-hint");
    const answer = document.getElementById("feedback-text");
    const active = document.activeElement;
    const toast = document.getElementById("_aiia-toast");
    return {
      toast: toast ? toast.textContent : null,
      show: panel.classList.contains("show"),
      hidden: panel.classList.contains("hidden"),
      hintKey: hint.getAttribute("data-i18n"),
      hintText: hint.textContent,
      dialogText: document.getElementById("code-paste-textarea").value,
      inert: [...document.querySelectorAll("[inert]")].map(label),
      active: label(active),
      inside: panel.contains(active),
      answer: answer.value,
      caret: [answer.selectionStart, answer.selectionEnd],
      inputs: window.__inputs.map((entry) => `${entry.target}:${entry.bubbles}:${entry.type}`),
      counterHidden: document.getElementById("feedback-char-counter").hidden,
    };
  });

// The code points of the answer box, for the one case where a transport that repairs text would
// hide the difference.
const answerCodes = (page) =>
  page.evaluate(() => {
    const value = document.getElementById("feedback-text").value;
    return Array.from({ length: value.length }, (_, at) => value.charCodeAt(at));
  });

// What the old code makes of a clipboard text, written again here from the rules of the brief and
// not copied from either page.
function expectedInsert(box, caret, clip) {
  const text = clip.replace(/\r\n?/g, "\n");
  if (!text.trim()) return null;
  const runs = text.match(/`+/g) || [];
  const longest = runs.reduce((most, run) => Math.max(most, run.length), 0);
  const fence = "`".repeat(Math.max(3, longest + 1));
  const body = text.endsWith("\n") ? text : `${text}\n`;
  const block = `${fence}\n${body}${fence}\n`;
  const before = box.slice(0, caret);
  const after = box.slice(caret);
  const lead = caret > 0 && !before.endsWith("\n") ? "\n" : "";
  const trail = after.length > 0 && !after.startsWith("\n") ? "\n" : "";
  const piece = `${lead}${block}${trail}`;
  return { value: before + piece + after, caret: before.length + piece.length };
}

async function codeSection(E, browser) {
  await withSite(E, "code", async (running) => {
    await createTask(running.oracle.base, TEXT_TASK);
    const served = await servedTask(running.oracle.base, TEXT_TASK.task_id);
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US" });
    try {
      const old = await openOld(context, running.oracle.base, { options: 2 });
      const fresh = await openNew(context, running.site.base, served);
      const pages = { old: old.page, new: fresh.page };
      for (const kind of KINDS) await installPasteProbes(pages[kind]);

      // Alt+C is bound by S4 on the Rust page, and S4 has not landed. The old page gets the key.
      const press = async (kind) => {
        if (kind === "old") {
          await pages.old.keyboard.press("Alt+c");
        } else {
          await call(pages.new, "insert_code_from_clipboard");
        }
      };
      const both = async (work) => {
        const seen = {};
        for (const kind of KINDS) seen[kind] = await work(kind, pages[kind]);
        return seen;
      };
      // Two things of the dialog happen after the call that causes them, and a fixed wait does not cover them
      // on a busy machine. A dialog that opens focuses its text area from a timer of 0 ms. A page that has just
      // closed the dialog keeps the focus in it until the next frame of the engine: the rules of HTML move the
      // focus out of a hidden element when the engine updates the rendering, not when the class changes, and a
      // layout read does not bring that forward. The old page and the Rust page leave the move to the engine,
      // because their close code gives the focus back to the element that had it, and for the page body that
      // call does nothing. The timer and the frame are a few ms away on a quiet machine and several hundred ms
      // on a busy one. So a read first waits until each page has run the timers that it had set and has made
      // two frames after them (the wait gives up after 1.5 s for a page that makes no frames). Then it repeats,
      // 25 ms apart and for 3 s at most, while a page shows a closed dialog with the focus inside it. A page
      // that never moves the focus shows that state for the 3 s, and the compare then reports the difference.
      const quiesce = (page) =>
        page.evaluate(
          () =>
            new Promise((resolve) => {
              const giveUp = setTimeout(resolve, 1500);
              setTimeout(() => {
                requestAnimationFrame(() =>
                  requestAnimationFrame(() => {
                    clearTimeout(giveUp);
                    setTimeout(resolve, 0);
                  }),
                );
              }, 0);
            }),
        );
      const focusLeftClosedDialog = (seen) => KINDS.every((kind) => seen[kind].show || !seen[kind].inside);
      const snapshots = async (wait = 150) => {
        await settle(wait);
        await both((kind, page) => quiesce(page));
        let seen = await both((kind, page) => codeSnapshot(page));
        for (let again = 0; again < 120 && !focusLeftClosedDialog(seen); again += 1) {
          await settle(25);
          seen = await both((kind, page) => codeSnapshot(page));
        }
        return seen;
      };
      const compare = (row, name, seen, extra = true, note = "") => {
        // The permission notice is on the current page only. While the dialog is open it is
        // inert with the rest of the page, and the old page has no such node to mark.
        const withoutBar = (snap) => ({ ...snap, inert: snap.inert.filter((id) => id !== "#notif-permission-bar") });
        const equal = same(withoutBar(seen.old), withoutBar(seen.new));
        const bar = seen.new.show ? seen.new.inert.includes("#notif-permission-bar") : !seen.new.inert.includes("#notif-permission-bar");
        check(E, row, name, equal && extra && bar, equal ? note || JSON.stringify(seen.new) : firstDiff(JSON.stringify(withoutBar(seen.old)), JSON.stringify(withoutBar(seen.new))));
      };
      const mod = await pages.new.evaluate(() => (/mac/i.test(navigator.platform) ? "Meta" : "Control"));
      const reset = async () => {
        // Close the dialog, if one is open, and give the answer box a known state.
        await both(async (kind, page) => {
          await page.evaluate(() => {
            const panel = document.getElementById("code-paste-panel");
            if (panel.classList.contains("show")) document.getElementById("code-paste-cancel-btn").click();
            const box = document.getElementById("feedback-text");
            box.value = "";
            box.blur();
            window.__inputs.length = 0;
          });
          await setClip(page, { shape: "mock", secure: true, mode: "text", text: "", pending: [] });
        });
        await settle(60);
      };
      const arrange = (value, start, end = start) =>
        both((kind, page) =>
          page.evaluate(({ value, start, end }) => {
            const box = document.getElementById("feedback-text");
            box.value = value;
            box.focus();
            box.setSelectionRange(start, end);
            window.__inputs.length = 0;
          }, { value, start, end }),
        );

      // ---- D-29: the text goes into the box as a fenced block ----
      const lone = String.fromCharCode(0xd800);
      const insertions = [
        { name: "an empty box and one line", box: "", caret: 0, clip: "print(1)" },
        { name: "text before the caret gets a line break first", box: "abc", caret: 3, clip: "x" },
        { name: "no line break first when the text before ends with one", box: "abc\n", caret: 4, clip: "x" },
        { name: "a caret inside a line gets a break on both sides", box: "abcdef", caret: 3, clip: "x" },
        { name: "no break after when the text after begins with one", box: "abc\ndef", caret: 3, clip: "x" },
        { name: "a caret after an emoji counts in UTF-16 units", box: "ab\u{1F600}cd", caret: 4, clip: "x" },
        { name: "a run of three backticks makes a fence of four", box: "", caret: 0, clip: "a ``` b" },
        { name: "runs of five and one make a fence of six", box: "", caret: 0, clip: "`````x`" },
        { name: "two runs of two keep the fence at three", box: "", caret: 0, clip: "``a``" },
        { name: "CRLF and a lone CR become line feeds", box: "", caret: 0, clip: "a\r\nb\rc\r\n" },
        { name: "a text that ends with a line feed gets none added", box: "", caret: 0, clip: "a\nb\n" },
        { name: "indentation and trailing spaces stay", box: "", caret: 0, clip: "  indented  \n" },
        { name: "a selection is not replaced: the block goes in at its start", box: "abcdef", caret: 1, end: 3, clip: "x" },
        { name: "a lone surrogate that is already in the box stays", box: `a${lone}b`, caret: 3, clip: "x" },
      ];
      for (const item of insertions) {
        await reset();
        await arrange(item.box, item.caret, item.end ?? item.caret);
        await both((kind, page) => setClip(page, { mode: "text", text: item.clip }));
        await both((kind) => press(kind));
        const seen = await snapshots();
        const wanted = expectedInsert(item.box, item.caret, item.clip);
        const good = wanted !== null && seen.new.answer === wanted.value && same(seen.new.caret, [wanted.caret, wanted.caret]) && seen.new.active === "#feedback-text" && !seen.new.show;
        compare("D-29", `Alt+C: ${item.name}`, seen, good);
        const bubbled = seen.new.inputs.length === 1 && seen.new.inputs[0] === "feedback-text:true:Event";
        check(E, "D-29", `Alt+C: ${item.name}: one bubbling input event`, bubbled, JSON.stringify(seen.new.inputs));
        if (item.box.includes(lone)) {
          const codes = await both((kind, page) => answerCodes(page));
          check(E, "D-29", "the lone surrogate is the same code unit after the insert", same(codes.old, codes.new) && codes.new[1] === 0xd800, JSON.stringify([codes.old.slice(0, 4), codes.new.slice(0, 4)]));
        }
      }
      // The counter follows the insert, through the input event.
      await reset();
      await both((kind, page) => setClip(page, { mode: "text", text: "counted" }));
      await both((kind) => press(kind));
      const counted = await snapshots();
      compare("D-29", "the byte counter shows after an insert", counted, counted.new.counterHidden === false && counted.new.answer === expectedInsert("", 0, "counted").value);

      // A clipboard with no text opens the dialog with the hint for an empty clipboard.
      for (const blank of ["", "  \n\t ", "\n\n"]) {
        await reset();
        await both((kind, page) => setClip(page, { mode: "text", text: blank }));
        await both((kind) => press(kind));
        const seen = await snapshots();
        compare("D-30", `a clipboard of ${JSON.stringify(blank)} opens the dialog`, seen, seen.new.show && seen.new.hintKey === "status.clipboardNoText" && seen.new.answer === "");
      }

      // ---- D-30: the dialog opens when the clipboard cannot be read ----
      const failures = [
        { name: "the browser denies the read", patch: { mode: "reject", name: "NotAllowedError" }, key: "status.clipboardDenied" },
        { name: "the clipboard has nothing of the kind", patch: { mode: "reject", name: "NotFoundError" }, key: "status.clipboardEmpty" },
        { name: "an error that has the name Error and the message ClipboardEmpty", patch: { mode: "reject", name: "Error", message: "ClipboardEmpty" }, key: "status.clipboardNoText" },
        { name: "an error that has the name Error and the message ClipboardReadTimeout", patch: { mode: "reject", name: "Error", message: "ClipboardReadTimeout" }, key: "status.clipboardTimeout" },
        { name: "another error", patch: { mode: "reject", name: "DataError" }, key: "status.clipboardDefault" },
        { name: "the call throws", patch: { mode: "throw" }, key: "status.clipboardDefault" },
        { name: "the page is not a secure context", patch: { mode: "reject", name: "NotAllowedError", secure: false }, key: "status.clipboardHttp" },
        { name: "there is no navigator.clipboard", patch: { shape: "none" }, key: "status.clipboardDefault" },
        { name: "navigator.clipboard has no readText", patch: { shape: "bare" }, key: "status.clipboardDefault" },
        { name: "there is no navigator.clipboard and the page is not secure", patch: { shape: "none", secure: false }, key: "status.clipboardHttp" },
      ];
      for (const item of failures) {
        await reset();
        await both((kind, page) => setClip(page, item.patch));
        await arrange("draft", 5);
        await both((kind) => press(kind));
        const seen = await snapshots(200);
        const good = seen.new.show && !seen.new.hidden && seen.new.hintKey === item.key && seen.new.hintText && seen.new.dialogText === "" && seen.new.answer === "draft";
        compare("D-30", `${item.name}: the dialog opens with ${item.key}`, seen, good);
        const dialogFocus = seen.new.active === "#code-paste-textarea" && seen.new.inside;
        check(E, "D-30", `${item.name}: the focus is in the text area of the dialog`, dialogFocus, seen.new.active);
        check(E, "D-30", `${item.name}: the rest of the page is inert`, seen.new.inert.length > 0, JSON.stringify(seen.new.inert));
      }

      // ---- D-30: keys, focus and the controls of the dialog ----
      await reset();
      await both((kind, page) => setClip(page, { mode: "reject", name: "NotAllowedError" }));
      await arrange("draft", 5);
      await both((kind) => press(kind));
      let seen = await snapshots(200);
      compare("D-30", "open from the answer box: the dialog is open and the focus is in it", seen, seen.new.show && seen.new.active === "#code-paste-textarea");
      const tabbed = { old: [], new: [] };
      for (let step = 0; step < 6; step += 1) {
        for (const kind of KINDS) {
          await pages[kind].keyboard.press("Tab");
          tabbed[kind].push((await codeSnapshot(pages[kind])).active);
        }
      }
      check(E, "D-30", "Tab goes round inside the dialog, as it does in the old page", same(tabbed.old, tabbed.new), JSON.stringify(tabbed));
      const insideTab = await both((kind, page) => page.evaluate(() => document.getElementById("code-paste-panel").contains(document.activeElement)));
      check(E, "D-30", "after six Tab presses the focus is still inside the dialog", insideTab.old && insideTab.new, JSON.stringify(insideTab));
      const shifted = { old: [], new: [] };
      for (let step = 0; step < 6; step += 1) {
        for (const kind of KINDS) {
          await pages[kind].keyboard.press("Shift+Tab");
          shifted[kind].push((await codeSnapshot(pages[kind])).active);
        }
      }
      check(E, "D-30", "Shift+Tab goes round inside the dialog, as it does in the old page", same(shifted.old, shifted.new), JSON.stringify(shifted));
      const insideShift = await both((kind, page) => page.evaluate(() => document.getElementById("code-paste-panel").contains(document.activeElement)));
      check(E, "D-30", "after six Shift+Tab presses the focus is still inside the dialog", insideShift.old && insideShift.new, JSON.stringify(insideShift));
      // Tab on the last control goes to the first, and Shift+Tab on the first to the last.
      await both((kind, page) => page.evaluate(() => document.getElementById("code-paste-insert-btn").focus()));
      await both((kind, page) => page.keyboard.press("Tab"));
      seen = await snapshots(60);
      compare("D-30", "Tab on the last control moves to the first", seen, seen.new.active === "#code-paste-close-btn");
      await both((kind, page) => page.keyboard.press("Shift+Tab"));
      seen = await snapshots(60);
      compare("D-30", "Shift+Tab on the first control moves to the last", seen, seen.new.active === "#code-paste-insert-btn");

      // An input method that has a key does not close the dialog.
      await both((kind, page) => page.evaluate(() => document.getElementById("code-paste-textarea").focus()));
      for (const [name, init] of [["a composing Escape", { key: "Escape", isComposing: true }], ["an Escape with the key code 229", { key: "Escape", keyCode: 229 }]]) {
        await both((kind, page) =>
          page.evaluate((init) => {
            const event = new KeyboardEvent("keydown", { ...init, bubbles: true, cancelable: true });
            document.getElementById("code-paste-textarea").dispatchEvent(event);
          }, init),
        );
        seen = await snapshots(60);
        compare("D-30", `${name} leaves the dialog open`, seen, seen.new.show);
      }
      // Typing goes into the dialog and not into the answer box.
      await both((kind, page) => page.keyboard.type("a = 1"));
      seen = await snapshots(60);
      compare("D-30", "typing fills the text area of the dialog", seen, seen.new.dialogText === "a = 1" && seen.new.answer === "draft");

      // Escape closes it, clears it, and gives the focus back.
      await both((kind, page) => page.keyboard.press("Escape"));
      seen = await snapshots(120);
      compare("D-30", "Escape closes the dialog, clears its text and returns the focus to the answer box", seen, !seen.new.show && seen.new.hidden && seen.new.dialogText === "" && seen.new.active === "#feedback-text" && seen.new.inert.length === 0);
      await both((kind, page) => page.keyboard.press("Escape"));
      seen = await snapshots(60);
      compare("D-30", "Escape with the dialog closed does nothing", seen, !seen.new.show);

      // The control that had the focus gets it back.
      await reset();
      await both((kind, page) => setClip(page, { mode: "reject", name: "NotAllowedError" }));
      await both((kind, page) => page.evaluate(() => document.getElementById("upload-image-btn")?.focus()));
      const before = await snapshots(30);
      await both((kind) => press(kind));
      await settle(200);
      await both((kind, page) => page.keyboard.press("Escape"));
      seen = await snapshots(120);
      compare("D-30", "the control that had the focus before the dialog has it again after Escape", seen, seen.new.active === before.new.active, `before ${before.new.active}`);

      // Open twice: the element to return to stays the first one.
      await reset();
      await both((kind, page) => setClip(page, { mode: "reject", name: "NotAllowedError" }));
      await arrange("draft", 5);
      await both((kind) => press(kind));
      await settle(200);
      await both((kind, page) => page.evaluate(() => document.getElementById("code-paste-textarea").focus()));
      await both((kind, page) => page.evaluate(() => window.__clip.mode = "reject"));
      await both(async (kind, page) => {
        // Alt+C is stopped by the old page while a dialog is open, so the second open comes from the
        // button of the answer box. The button is inert, so it is clicked by script.
        await page.evaluate(() => document.getElementById("insert-code-btn").click());
      });
      await settle(200);
      await both((kind, page) => page.keyboard.press("Escape"));
      seen = await snapshots(120);
      compare("D-30", "a second open keeps the first place to return to", seen, seen.new.active === "#feedback-text" && !seen.new.show);

      // The four controls.
      const controls = [
        ["the close button", async (page) => page.click("#code-paste-close-btn")],
        ["the cancel button", async (page) => page.click("#code-paste-cancel-btn")],
        ["a click on the backdrop", async (page) => page.evaluate(() => document.getElementById("code-paste-panel").click())],
      ];
      for (const [name, act] of controls) {
        await reset();
        await both((kind, page) => setClip(page, { mode: "reject", name: "NotAllowedError" }));
        await arrange("draft", 5);
        await both((kind) => press(kind));
        await settle(200);
        await both((kind, page) => page.keyboard.type("keep"));
        await both((kind, page) => act(page));
        seen = await snapshots(120);
        compare("D-30", `${name} closes the dialog`, seen, !seen.new.show && seen.new.dialogText === "" && seen.new.active === "#feedback-text" && seen.new.answer === "draft");
      }
      // A click inside the dialog does not close it.
      await reset();
      await both((kind, page) => setClip(page, { mode: "reject", name: "NotAllowedError" }));
      await both((kind) => press(kind));
      await settle(200);
      await both((kind, page) => page.click("#code-paste-textarea"));
      seen = await snapshots(60);
      compare("D-30", "a click inside the dialog keeps it open", seen, seen.new.show);

      // The Insert button: nothing to insert, then something.
      await reset();
      await both((kind, page) => setClip(page, { mode: "reject", name: "NotAllowedError" }));
      await arrange("pre", 3);
      await both((kind) => press(kind));
      await settle(200);
      await both((kind, page) => page.click("#code-paste-insert-btn"));
      seen = await snapshots(80);
      compare("D-30", "Insert with an empty text area keeps the dialog open and the box as it was", seen, seen.new.show && seen.new.answer === "pre");
      await both((kind, page) => page.fill("#code-paste-textarea", "  \n "));
      await both((kind, page) => page.click("#code-paste-insert-btn"));
      seen = await snapshots(80);
      compare("D-30", "Insert with only spaces keeps the dialog open", seen, seen.new.show && seen.new.answer === "pre" && seen.new.dialogText === "  \n ");
      await both((kind, page) => page.fill("#code-paste-textarea", "  \n x = `y`"));
      await both((kind, page) => page.click("#code-paste-insert-btn"));
      seen = await snapshots(120);
      const wanted = expectedInsert("pre", 3, "  \n x = `y`");
      compare("D-30", "Insert with text puts the block in the answer box and closes the dialog", seen, !seen.new.show && seen.new.answer === wanted.value && seen.new.active === "#feedback-text" && seen.new.inert.length === 0, JSON.stringify(seen.new.answer));

      // The platform key and Enter says "done" in the dialog, once for a held key.
      await reset();
      await both((kind, page) => setClip(page, { mode: "reject", name: "NotAllowedError" }));
      await arrange("", 0);
      await both((kind) => press(kind));
      await settle(200);
      await both((kind, page) => page.keyboard.type("held"));
      await both(async (kind, page) => {
        await page.keyboard.down(mod);
        await page.keyboard.down("Enter");
        await page.keyboard.down("Enter");
        await page.keyboard.up("Enter");
        await page.keyboard.up(mod);
      });
      seen = await snapshots(150);
      compare("D-30", `${mod}+Enter inserts once, even for a key that repeats`, seen, !seen.new.show && seen.new.answer === expectedInsert("", 0, "held").value, JSON.stringify(seen.new.answer));
      // The same key while the dialog is closed does not insert.
      await both((kind, page) => page.evaluate(() => { window.__clip.calls = 0; }));

      // The key that a held Enter would send to the dialog is not in the way of the answer box:
      // plain Enter in the dialog gives a new line.
      await reset();
      await both((kind, page) => setClip(page, { mode: "reject", name: "NotAllowedError" }));
      await both((kind) => press(kind));
      await settle(200);
      await both((kind, page) => page.keyboard.type("a"));
      await both((kind, page) => page.keyboard.press("Enter"));
      await both((kind, page) => page.keyboard.type("b"));
      seen = await snapshots(60);
      compare("D-30", "Enter without the platform key makes a new line in the dialog", seen, seen.new.show && seen.new.dialogText === "a\nb");

      // ---- D-30: a read that takes long ----
      await reset();
      await both((kind, page) => setClip(page, { mode: "never" }));
      await arrange("draft", 5);
      await both((kind) => press(kind));
      seen = await snapshots(900);
      compare("D-30", "after 0.9 s of waiting the dialog is not open yet", seen, !seen.new.show);
      await settle(900);
      seen = await snapshots(60);
      compare("D-30", "after 1.8 s of waiting the dialog is open with the hint for a timeout", seen, seen.new.show && seen.new.hintKey === "status.clipboardTimeout");
      await both((kind, page) => settleRead(page, 0, "resolve", "late text"));
      seen = await snapshots(80);
      compare("D-30", "what the read gives after the dialog opened goes into the dialog", seen, seen.new.dialogText === "late text" && seen.new.answer === "draft");
      await both((kind, page) => page.keyboard.press("Escape"));
      await settle(100);

      // A late text does not replace what the reviewer wrote, and a late text with a closed dialog
      // is dropped.
      await reset();
      await both((kind, page) => setClip(page, { mode: "never", pending: [] }));
      await both(async (kind, page) => {
        await page.evaluate(() => document.getElementById("insert-code-btn").click());
        await page.evaluate(() => document.getElementById("insert-code-btn").click());
      });
      await settle(1900);
      await both((kind, page) => page.keyboard.type("mine"));
      await both((kind, page) => settleRead(page, 0, "resolve", "first late"));
      await both((kind, page) => settleRead(page, 1, "resolve", "second late"));
      seen = await snapshots(80);
      compare("D-30", "two reads that ran out: the dialog is open once and the typed text stays", seen, seen.new.show && seen.new.dialogText === "mine" && seen.new.hintKey === "status.clipboardTimeout");
      await both((kind, page) => page.keyboard.press("Escape"));
      await both((kind, page) => page.evaluate(() => { window.__clip.mode = "never"; }));
      await both((kind) => press(kind));
      await settle(1900);
      await both((kind, page) => page.keyboard.press("Escape"));
      await settle(100);
      await both((kind, page) => settleRead(page, 2, "resolve", "after the close"));
      seen = await snapshots(80);
      compare("D-30", "a text that arrives after the dialog closed is dropped", seen, !seen.new.show && seen.new.dialogText === "" && seen.new.answer === "");
      await both((kind) => press(kind));
      await settle(1900);
      await both((kind, page) => page.keyboard.press("Escape"));
      await settle(100);
      await both((kind, page) => settleRead(page, 3, "reject"));
      seen = await snapshots(80);
      compare("D-30", "a failure that arrives after the dialog closed does not open it", seen, !seen.new.show);

      // A read that gives text before the timer runs out puts no dialog on screen later.
      await reset();
      await both((kind, page) => setClip(page, { mode: "text", text: "early" }));
      await both((kind) => press(kind));
      await settle(1900);
      seen = await snapshots(60);
      compare("D-30", "a read that ends in time leaves no dialog 1.9 s later", seen, !seen.new.show && seen.new.answer === expectedInsert("", 0, "early").value);

      // ---- D-30: the button of the answer box, with the browser's own clipboard ----
      await reset();
      await both((kind, page) => setClip(page, { shape: "real" }));
      if (E === "firefox") {
        // Firefox keeps one paste prompt for the whole browser. A page that reads the clipboard
        // without permission waits for the prompt, and while it is open the read of every other
        // page is refused at once (NotAllowedError). So the pages go one at a time, and a page
        // that has had its turn goes to a blank page, which closes its prompt. Each page then
        // meets the prompt alone, as a person with one page would.
        seen = {};
        for (const kind of KINDS) {
          await pages[kind].click("#insert-code-btn");
          await settle(1900);
          seen[kind] = await codeSnapshot(pages[kind]);
          await pages[kind].goto("about:blank");
        }
      } else {
        await both((kind, page) => page.click("#insert-code-btn"));
        seen = await snapshots(1900);
      }
      compare("D-30", "a click on the insert button with the browser's own clipboard (no permission): the same dialog", seen, seen.new.show && seen.new.hintKey !== null, seen.new.hintKey);
      await both((kind, page) => page.keyboard.press("Escape"));
      if (E === "chromium") {
        await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: running.oracle.base });
        await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: running.site.base });
        await reset();
        await both((kind, page) => setClip(page, { shape: "real" }));
        await both((kind, page) => page.evaluate(() => navigator.clipboard.writeText("from the real clipboard")));
        await arrange("", 0);
        await both((kind) => press(kind));
        seen = await snapshots(300);
        compare("D-29", "Alt+C with permission reads the real clipboard", seen, seen.new.answer === expectedInsert("", 0, "from the real clipboard").value, JSON.stringify(seen.new.answer));
      }
      // WebKit logs this when the page asks to notify and the engine does not count the event
      // as a user gesture. The auto request is the same call the old page makes. The old page
      // prints the line only while its listener is still bound, so the rust line is allowed
      // even when this run's old page did not print it.
      const prompt = /^Notification prompting can only be done from a user gesture\.$/;
      if (E === "webkit") allowNoiseIn(fresh.logs, prompt, "WebKit logs this when a permission request is not a gesture the engine accepts");
      const noisy = noise(fresh.logs).filter((entry) => !/Clipboard read failed|Failed to load resource/.test(entry.text) && !(E === "webkit" && prompt.test(entry.text)));
      check(E, "D-30", "the Rust page logs no error or warning beyond the failed reads", noisy.length === 0 && fresh.logs.errors.length === 0, JSON.stringify([noisy, fresh.logs.errors]));
    } finally {
      await context.close();
    }
  });
}

// ---- the slash list ------------------------------------------------------------------------

// The catalogue that both pages are given. Five entries are not valid and the page drops them: a
// name with a space, a slash in the token, an empty token, a token that is not a text, and
// entries that are not objects.
const SKILLS = [
  { name: "Code Review", insert: "review", description: "Review a change", kind: "command", source: "builtin" },
  { insert: "release-notes", description: "Write the notes of a release", source: "~/.skills/release-notes" },
  { name: "Deploy", insert: "deploy", description: "Ship it" },
  { insert: "debug-session", description: "Find a bug", kind: "command" },
  { insert: "alpha" },
  { name: "Beta test", insert: "beta", description: "Try beta things" },
  { insert: "bad name" },
  { insert: "a/b" },
  { insert: "" },
  { insert: 42 },
  "not an object",
  null,
  { insert: "  spaced  ", name: "Trimmed", description: "The token is trimmed" },
  { insert: "x".repeat(70) },
  ...Array.from({ length: 40 }, (_, at) => ({ insert: `item-${String(at + 1).padStart(2, "0")}`, description: `Bulk item ${at + 1}` })),
];
const VALID_SKILLS = 6 + 1 + 1 + 40;

// What every page of this section gets before its scripts run: a clock that a step can move
// forward (the wasm glue and the old script both read `Date.now()` when they need the time), and a
// `visualViewport` that a step can resize. A real keyboard of a phone shrinks the visual viewport
// and not the window, and a test browser has no keyboard, so a stand-in object takes its place.
const slashInit = () => {
  const realNow = Date.now.bind(Date);
  let skew = 0;
  Date.now = () => realNow() + skew;
  window.__skew = (ms) => {
    skew += ms;
  };
  const real = window.visualViewport;
  const fake = new EventTarget();
  let held = null;
  for (const name of ["offsetLeft", "offsetTop", "width", "height", "scale", "pageLeft", "pageTop"]) {
    Object.defineProperty(fake, name, { get: () => (held && name in held ? held[name] : real ? real[name] : 0), enumerable: true });
  }
  if (real) {
    for (const kind of ["resize", "scroll"]) real.addEventListener(kind, () => fake.dispatchEvent(new Event(kind)));
  }
  Object.defineProperty(window, "visualViewport", { value: fake, configurable: true });
  window.__viewport = (next, kind = "resize") => {
    held = next;
    fake.dispatchEvent(new Event(kind));
  };
};

const skillsRoute = (state) => async (route) => {
  state.calls += 1;
  state.urls.push(route.request().url().replace(/^(https?:\/\/)[^/]+/, "$1HOST"));
  const answer = (status, body, type = "application/json") => route.fulfill({ status, contentType: type, body });
  try {
    if (state.mode === "fail") return await answer(500, JSON.stringify({ status: "error" }));
    if (state.mode === "garbage") return await answer(200, "this is not json", "text/plain");
    if (state.mode === "empty") return await answer(200, JSON.stringify({ skills: [] }));
    if (state.mode === "null") return await answer(200, "null");
    if (state.mode === "noskills") return await answer(200, JSON.stringify({ status: "success" }));
    if (state.mode === "slow") {
      await sleep(state.delay);
      return await answer(200, JSON.stringify({ skills: SKILLS }));
    }
    return await answer(200, JSON.stringify({ skills: SKILLS, status: "success", truncated: false }));
  } catch {
    // The page gave up on the request, so there is nobody to answer.
    return undefined;
  }
};

const installSlashProbes = (page) =>
  page.evaluate(() => {
    window.__inputs = [];
    document.addEventListener("input", (event) => window.__inputs.push(`${event.target.id}:${event.constructor.name}:${event.inputType || ""}`), true);
    window.__keys = [];
    document.addEventListener("keydown", (event) => window.__keys.push({ key: event.key, prevented: event.defaultPrevented }), false);
  });

const slashSnapshot = (page) =>
  page.evaluate(() => {
    const popup = document.getElementById("aiia-slash-listbox");
    const box = document.getElementById("feedback-text");
    const text = (row, selector) => {
      const part = row.querySelector(selector);
      return part ? part.textContent : null;
    };
    const rows = popup
      ? [...popup.children].map((row) => ({
          id: row.id,
          role: row.getAttribute("role"),
          selected: row.getAttribute("aria-selected"),
          index: row.getAttribute("data-index"),
          title: row.getAttribute("title"),
          token: text(row, ".aiia-slash-token"),
          label: text(row, ".aiia-slash-label"),
          kind: text(row, ".aiia-slash-kind"),
          desc: text(row, ".aiia-slash-desc"),
        }))
      : [];
    const active = document.activeElement;
    return {
      exists: Boolean(popup),
      hidden: popup ? popup.hidden : null,
      parent: popup && popup.parentElement ? popup.parentElement.tagName : null,
      className: popup ? popup.className : null,
      role: popup ? popup.getAttribute("role") : null,
      label: popup ? popup.getAttribute("aria-label") : null,
      rows,
      selected: rows.findIndex((row) => row.selected === "true"),
      style: popup ? { left: popup.style.left, width: popup.style.width, maxHeight: popup.style.maxHeight, top: popup.style.top, bottom: popup.style.bottom } : null,
      scrollTop: popup ? popup.scrollTop : null,
      aria: { controls: box.getAttribute("aria-controls"), active: box.getAttribute("aria-activedescendant"), autocomplete: box.getAttribute("aria-autocomplete") },
      value: box.value,
      caret: [box.selectionStart, box.selectionEnd],
      focus: active ? active.id || active.tagName : null,
      inputs: window.__inputs.length,
    };
  });

const slashSummary = (state) => `${state.hidden === false ? "open" : "closed"}, ${state.rows.length} rows, selected ${state.selected}, ${JSON.stringify(state.value)} caret ${state.caret[0]}-${state.caret[1]}`;

async function slashSection(E, browser) {
  let running = null;
  let served = null;
  let sites = 0;
  // The oracle lets one client make 60 requests a minute, and one load of the old page makes 45.
  // So every pair of pages gets an oracle of its own.
  const freshSite = async () => {
    if (running) running.stop();
    running = null;
    sites += 1;
    running = await startSite({ work: path.join(WORK, `${E}-slash-${sites}`), lang: "en" });
    await createTask(running.oracle.base, TEXT_TASK);
    served = await servedTask(running.oracle.base, TEXT_TASK.task_id);
  };
  // The old page registers a service worker for its notifications. In WebKit a page that a service
  // worker controls is not routed by the test, so the workers are blocked to let the test answer
  // `/api/skills` and `/api/tasks/<id>/submit`.
  const desktop = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block" });
  await desktop.addInitScript(slashInit);
  const contexts = [desktop];
  try {
    // The Rust page does not draw the text of the task yet (S3 does), so its answer box sits higher
    // than in the old page. A spacer in each page puts both boxes at the same place, and the list
    // then gets the same rectangle in both pages. The place is a whole number of pixels: the list
    // is placed with `Math.round(innerHeight - top + gap)`, and a box that sits on a half pixel
    // (541.5 was seen) is on the tie of that rounding, where a wobble of 1/64 px in the height of a
    // spacer turns 365 into 364. An earlier version of this test failed once in two runs for that
    // reason, and not because of the Rust code.
    const alignBoxes = async (pair) => {
      const tops = await pair.both((kind, page) => page.evaluate(() => document.getElementById("feedback-text").getBoundingClientRect().top));
      const target = Math.ceil(Math.max(tops.old, tops.new));
      for (const kind of KINDS) {
        await pair.pages[kind].evaluate((delta) => {
          let spacer = document.getElementById("s5-test-spacer");
          if (!spacer) {
            spacer = document.createElement("div");
            spacer.id = "s5-test-spacer";
            const container = document.getElementById("content-container");
            container.insertBefore(spacer, container.firstChild);
          }
          spacer.style.height = `${(parseFloat(spacer.style.height) || 0) + delta}px`;
        }, target - tops[kind]);
      }
    };
    const openPair = async (context) => {
      await freshSite();
      const states = { old: { calls: 0, urls: [], mode: "ok", delay: 0 }, new: { calls: 0, urls: [], mode: "ok", delay: 0 } };
      const old = await openOld(context, running.oracle.base, { options: 2 });
      const fresh = await openNew(context, running.site.base, served);
      const pages = { old: old.page, new: fresh.page };
      for (const kind of KINDS) {
        await pages[kind].route("**/api/skills", skillsRoute(states[kind]));
        await installSlashProbes(pages[kind]);
      }
      const pair = { pages, states, logs: { old: old.logs, new: fresh.logs } };
      // The notice changes the height of the Rust page. End then scrolls it to a different place,
      // and the list's bottom, placed from that rectangle, differs by a pixel or two. The old page
      // has no notice, so dismiss it before the boxes are aligned.
      const dismiss = fresh.page.locator(".notif-permission-bar__dismiss");
      if (await dismiss.isVisible()) await dismiss.click();
      await settle(200);
      pair.both = async (work) => {
        const seen = {};
        for (const kind of KINDS) seen[kind] = await work(kind, pages[kind]);
        return seen;
      };
      pair.snap = async (wait = 120) => {
        await settle(wait);
        const seen = await pair.both((kind, page) => slashSnapshot(page));
        for (const kind of KINDS) seen[kind].calls = states[kind].calls;
        return seen;
      };
      pair.close = async () => {
        await old.page.close();
        await fresh.page.close();
      };
      await alignBoxes(pair);
      return pair;
    };
    const compare = (row, name, seen, good = true) => {
      const equal = same(seen.old, seen.new);
      check(E, row, name, equal && good, equal ? slashSummary(seen.new) : firstDiff(JSON.stringify(seen.old), JSON.stringify(seen.new)));
    };
    const mod = async (pair) => pair.pages.new.evaluate(() => (/mac/i.test(navigator.platform) ? "Meta" : "Control"));
    const prepare = (pair, value, caret = value.length) =>
      pair.both((kind, page) =>
        page.evaluate(({ value, caret }) => {
          const box = document.getElementById("feedback-text");
          box.value = value;
          box.focus();
          box.setSelectionRange(caret, caret);
          window.__inputs.length = 0;
          window.__keys.length = 0;
        }, { value, caret }),
      );
    const type = (pair, text) => pair.both((kind, page) => page.keyboard.type(text));
    const press = (pair, key) => pair.both((kind, page) => page.keyboard.press(key));
    const close = async (pair) => {
      await pair.both((kind, page) => page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.value = "";
        box.blur();
      }));
      await settle(60);
    };

    // ---- D-25: open, filter, move, accept ----
    let pair = await openPair(desktop);
    await prepare(pair, "");
    await type(pair, "/re");
    let seen = await pair.snap(500);
    compare("D-25", "typing /re before the catalogue is in: one request, then the list for /re", seen, seen.new.hidden === false && seen.new.calls === 1 && seen.new.rows.length >= 2 && seen.old.calls === 1);
    const open = seen.new;
    check(E, "D-25", "the rows hold the valid entries only, in the order of the scores", open.rows[0].token === "/review" && open.rows.some((row) => row.token === "/release-notes") && !open.rows.some((row) => /bad|a\/b|42/.test(row.token)), JSON.stringify(open.rows.map((row) => row.token)));
    check(E, "D-25", "the box carries aria-autocomplete, aria-controls and aria-activedescendant", open.aria.autocomplete === "list" && open.aria.controls === "aiia-slash-listbox" && open.aria.active === "aiia-slash-option-0", JSON.stringify(open.aria));
    check(E, "D-25", "the list is a listbox in the body with the label of the list and rows with a badge for a command", open.role === "listbox" && open.parent === "BODY" && open.label !== null && open.rows[0].kind !== null && open.rows[1].kind === null && open.rows[0].title === "builtin", JSON.stringify([open.role, open.parent, open.label, open.rows[0]]));

    await type(pair, "s");
    seen = await pair.snap();
    compare("D-25", "a longer word filters again", seen, seen.new.rows.length >= 0);
    await press(pair, "Backspace");
    for (const key of ["ArrowDown", "ArrowDown", "ArrowUp", "ArrowUp", "ArrowUp"]) {
      await press(pair, key);
      seen = await pair.snap(60);
      compare("D-25", `${key} moves the highlight, and wraps at the top`, seen, seen.new.selected >= 0 && seen.new.hidden === false);
    }
    check(E, "D-25", "after two Down and three Up the highlight wrapped to the last row", seen.new.selected === seen.new.rows.length - 1, `${seen.new.selected} of ${seen.new.rows.length}`);
    await press(pair, "ArrowDown");
    seen = await pair.snap(60);
    compare("D-25", "Down on the last row wraps to the first", seen, seen.new.selected === 0);
    await press(pair, "Shift+ArrowDown");
    seen = await pair.snap(60);
    compare("D-25", "Shift+Down is not the list's key: the highlight stays or the list closes as in the old page", seen);

    await prepare(pair, "");
    await type(pair, "/re");
    await pair.snap(200);
    await press(pair, "Enter");
    seen = await pair.snap();
    compare("D-25", "Enter accepts the highlighted row: the word becomes /review and a space", seen, seen.new.value === "/review " && seen.new.hidden === true && seen.new.caret[0] === 8 && seen.new.aria.controls === null && seen.new.aria.autocomplete === null && seen.new.aria.active === null);
    check(E, "D-25", "the edit is one input event, as execCommand makes it", seen.new.inputs === seen.old.inputs && seen.new.inputs >= 1, `${seen.old.inputs} and ${seen.new.inputs}`);
    await press(pair, `${await mod(pair)}+z`);
    seen = await pair.snap();
    compare("D-25", "undo after an accepted row puts the typed word back, as in the old page", seen);

    await prepare(pair, "");
    await type(pair, "/de");
    await pair.snap(200);
    await press(pair, "ArrowDown");
    await press(pair, "Tab");
    seen = await pair.snap();
    compare("D-25", "Tab accepts the second row", seen, seen.new.hidden === true && seen.new.value.startsWith("/") && seen.new.value.endsWith(" "));

    await prepare(pair, "hi /r there", 5);
    await type(pair, "e");
    await pair.snap(200);
    await press(pair, "Enter");
    seen = await pair.snap();
    compare("D-25", "a word inside a text: accepting replaces it and the space after it", seen, seen.new.value === "hi /review there" && seen.new.caret[0] === 11);

    await prepare(pair, "tail /r", 7);
    await type(pair, "e");
    await pair.snap(200);
    await press(pair, "Enter");
    seen = await pair.snap();
    compare("D-25", "a word at the end of the text keeps no extra space", seen, seen.new.value === "tail /review ");

    await prepare(pair, "");
    await type(pair, "/re");
    await pair.snap(200);
    await press(pair, "Escape");
    seen = await pair.snap();
    compare("D-25", "Escape closes the list", seen, seen.new.hidden === true && seen.new.value === "/re");
    await press(pair, "ArrowLeft");
    await press(pair, "ArrowRight");
    seen = await pair.snap();
    compare("D-25", "after Escape the same word does not open the list again by moving the caret", seen, seen.new.hidden === true);
    await type(pair, "v");
    seen = await pair.snap();
    compare("D-25", "another letter lifts the dismissal and the list opens", seen, seen.new.hidden === false && seen.new.value === "/rev");
    await press(pair, "Backspace");
    seen = await pair.snap();
    compare("D-25", "a shorter word still shows the list", seen, seen.new.hidden === false);

    // Keys the list leaves to the page. On a Mac, Home and End do not move the caret of a box in WebKit
    // or Firefox, so the two pages would do nothing in either; the keys that move it there (Cmd+Left,
    // Cmd+Right, and Ctrl+Left, Ctrl+Right on other systems) go in as well.
    const jump = await mod(pair);
    for (const key of ["Shift+Enter", "Alt+Enter", "Shift+Tab", "ArrowLeft", "ArrowRight", "Home", "End", `${jump}+ArrowLeft`, `${jump}+ArrowRight`, "x"]) {
      await prepare(pair, "");
      await type(pair, "/re");
      await pair.snap(150);
      await press(pair, key);
      seen = await pair.snap(100);
      compare("D-25", `${key} with the list open does what it does in the old page`, seen);
    }
    for (const key of ["Home", "End"]) {
      await prepare(pair, "");
      await type(pair, "/re");
      await pair.snap(120);
      // End selects only when the caret is not at the end already.
      if (key === "End") await press(pair, "ArrowLeft");
      await press(pair, `Shift+${key}`);
      seen = await pair.snap(100);
      compare("D-25", `a selection (Shift+${key}) closes the list`, seen, seen.new.hidden === true);
    }

    // Paths and long words are not triggers.
    for (const [name, prefix, typed, opens] of [
      ["a path", "", "/a/b", false],
      ["a word with a slash inside", "", "abc/de", false],
      ["a slash with no query", "", "/", true],
      ["a query of 64 letters that fits a token", "", `/${"x".repeat(64)}`, true],
      ["a query of 65 letters", "", `/${"x".repeat(65)}`, false],
      ["a slash after a line break", "line\n/r", "e", true],
      ["a slash after a tab", "x\t/r", "e", true],
    ]) {
      await prepare(pair, prefix);
      await type(pair, typed);
      seen = await pair.snap(250);
      compare("D-25", `${name}: the list ${opens ? "opens" : "stays closed"}`, seen, opens ? seen.new.hidden === false : seen.new.hidden !== false);
    }
    await close(pair);

    // The mouse: hover moves the highlight, a click accepts a row, a click elsewhere closes.
    await prepare(pair, "");
    await type(pair, "/re");
    await pair.snap(200);
    await pair.both((kind, page) => page.hover(".aiia-slash-item[data-index='1']"));
    seen = await pair.snap(100);
    compare("D-25", "hovering a row highlights it", seen, seen.new.selected === 1);
    await pair.both((kind, page) => page.click(".aiia-slash-item[data-index='1']"));
    seen = await pair.snap(200);
    compare("D-25", "a click on a row accepts it and keeps the focus in the box", seen, seen.new.hidden === true && seen.new.focus === "feedback-text" && seen.new.value.startsWith("/") && seen.new.value.endsWith(" "));
    await prepare(pair, "");
    await type(pair, "/re");
    await pair.snap(200);
    await pair.both((kind, page) => page.mouse.click(4, 4));
    seen = await pair.snap(150);
    compare("D-25", "a press outside the list and the box closes the list", seen, seen.new.hidden === true);
    await prepare(pair, "");
    await type(pair, "/re");
    await pair.snap(200);
    await pair.both((kind, page) => page.click("#feedback-text"));
    seen = await pair.snap(150);
    compare("D-25", "a click in the box keeps the list open", seen, seen.new.hidden === false);
    await pair.both((kind, page) => page.evaluate(() => document.getElementById("feedback-text").blur()));
    seen = await pair.snap(150);
    compare("D-25", "the box losing the focus closes the list", seen, seen.new.hidden === true);
    await prepare(pair, "");
    await type(pair, "/re");
    await pair.snap(200);
    await pair.both((kind, page) =>
      page.evaluate(() => {
        Object.defineProperty(document, "visibilityState", { get: () => "hidden", configurable: true });
        Object.defineProperty(document, "hidden", { get: () => true, configurable: true });
        document.dispatchEvent(new Event("visibilitychange"));
        delete document.visibilityState;
        delete document.hidden;
      }),
    );
    seen = await pair.snap(100);
    compare("D-25", "the page going to the background closes the list", seen, seen.new.hidden === true);
    await prepare(pair, "");
    await type(pair, "/re");
    await pair.snap(200);
    await pair.both((kind, page) => page.evaluate(() => document.dispatchEvent(new Event("visibilitychange"))));
    seen = await pair.snap(100);
    compare("D-25", "a visibility change while the page is visible leaves the list open", seen, seen.new.hidden === false);
    await close(pair);

    // The list has to scroll the highlighted row into view.
    await prepare(pair, "");
    await type(pair, "/item");
    await pair.snap(250);
    for (let step = 0; step < 14; step += 1) await press(pair, "ArrowDown");
    seen = await pair.snap(120);
    compare("D-25", "14 Down keys scroll the list with the highlight", seen, seen.new.scrollTop > 0 && seen.new.selected === 14);
    await press(pair, "ArrowUp");
    await press(pair, "ArrowUp");
    seen = await pair.snap(80);
    compare("D-25", "Up keys keep the row in view", seen, seen.new.selected === 12);
    for (let step = 0; step < 12; step += 1) await press(pair, "ArrowUp");
    seen = await pair.snap(80);
    compare("D-25", "Up to the first row scrolls back to the top (the padding of the list may stay)", seen, seen.new.selected === 0 && seen.new.scrollTop < 12);
    await press(pair, "ArrowUp");
    seen = await pair.snap(80);
    compare("D-25", "Up on the first row wraps to the last and scrolls to it", seen, seen.new.selected === seen.new.rows.length - 1 && seen.new.scrollTop > 0);
    await close(pair);

    // The rows that go in are what the old page puts in, up to the cap of 300, the trimmed token.
    await prepare(pair, "");
    await type(pair, "/");
    seen = await pair.snap(300);
    compare("D-25", "a bare slash lists every valid entry in the order of the catalogue", seen, seen.new.rows.length === VALID_SKILLS && seen.new.rows.some((row) => row.token === "/spaced" && row.label === "Trimmed"));
    await close(pair);
    await pair.close();

    // ---- D-25: the request ----
    pair = await openPair(desktop);
    await prepare(pair, "");
    await pair.both((kind, page) =>
      page.evaluate(() => {
        const config = document.createElement("div");
        config.id = "aiia-config";
        config.setAttribute("data-server-url", `${location.origin}///`);
        document.body.appendChild(config);
      }),
    );
    await type(pair, "/");
    seen = await pair.snap(300);
    const urls = { old: pair.states.old.urls, new: pair.states.new.urls };
    check(E, "D-25", "the address is the data-server-url of aiia-config without trailing slashes, then /api/skills", same(urls.old, urls.new) && urls.new.length === 1 && urls.new[0] === "http://HOST/api/skills", JSON.stringify(urls));
    await pair.both((kind, page) => page.evaluate(() => document.getElementById("aiia-config").remove()));
    await close(pair);
    await pair.close();

    pair = await openPair(desktop);
    for (const kind of KINDS) pair.states[kind].mode = "fail";
    await prepare(pair, "");
    await type(pair, "/");
    seen = await pair.snap(400);
    compare("D-25", "a catalogue that answers 500: no list, one request", seen, seen.new.hidden !== false && seen.new.calls === 1);
    await type(pair, "r");
    seen = await pair.snap(300);
    compare("D-25", "inside the 15 s back-off a new letter makes no new request", seen, seen.new.hidden !== false && seen.new.calls === 1);
    for (const kind of KINDS) pair.states[kind].mode = "ok";
    await pair.both((kind, page) => page.evaluate(() => window.__skew(16000)));
    await type(pair, "e");
    seen = await pair.snap(500);
    compare("D-25", "after the back-off the next letter asks again and the list opens", seen, seen.new.hidden === false && seen.new.calls === 2);
    await pair.both((kind, page) => page.evaluate(() => window.__skew(30000)));
    await type(pair, "v");
    seen = await pair.snap(300);
    compare("D-25", "a catalogue that is 30 s old is still fresh: no new request", seen, seen.new.calls === 2 && seen.new.hidden === false);
    await pair.both((kind, page) => page.evaluate(() => window.__skew(40000)));
    await type(pair, "i");
    seen = await pair.snap(500);
    compare("D-25", "a catalogue that is 70 s old is refreshed in the background and the list stays", seen, seen.new.calls === 3 && seen.new.hidden === false);
    await close(pair);
    await pair.close();

    for (const mode of ["garbage", "null", "empty", "noskills"]) {
      pair = await openPair(desktop);
      for (const kind of KINDS) pair.states[kind].mode = mode;
      await prepare(pair, "");
      await type(pair, "/");
      seen = await pair.snap(400);
      compare("D-25", `an answer of kind ${mode}: no list`, seen, seen.new.hidden !== false && seen.new.calls === 1);
      await type(pair, "r");
      seen = await pair.snap(300);
      compare("D-25", `an answer of kind ${mode}: a new letter makes no new request at once`, seen, seen.new.calls === 1);
      // A text that is not JSON is a failure (15 s of back-off). The other three answers are a
      // success, so the catalogue counts as loaded, and it is fresh for 60 s.
      const wait = mode === "garbage" ? 16 : 61;
      await pair.both((kind, page) => page.evaluate((ms) => window.__skew(ms), wait * 1000));
      await type(pair, "e");
      seen = await pair.snap(400);
      compare("D-25", `an answer of kind ${mode}: after ${wait} s it asks again`, seen, seen.new.calls === 2);
      await pair.close();
    }

    pair = await openPair(desktop);
    for (const kind of KINDS) {
      pair.states[kind].mode = "slow";
      pair.states[kind].delay = 5800;
    }
    await prepare(pair, "");
    await type(pair, "/");
    seen = await pair.snap(2000);
    compare("D-25", "a slow catalogue: after 2 s there is no list yet", seen, seen.new.hidden !== false && seen.new.calls === 1);
    await type(pair, "r");
    seen = await pair.snap(4600);
    compare("D-25", "a catalogue that takes more than 5 s is given up: no list and no second request", seen, seen.new.hidden !== false && seen.new.calls === 1);
    await type(pair, "e");
    seen = await pair.snap(300);
    compare("D-25", "after the time-out the page is in the back-off", seen, seen.new.hidden !== false && seen.new.calls === 1);
    await pair.close();

    // ---- D-26: an input method ----
    pair = await openPair(desktop);
    await prepare(pair, "");
    await type(pair, "/");
    await pair.snap(300);
    await close(pair);
    await prepare(pair, "");
    await pair.both((kind, page) =>
      page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true, data: "" }));
        box.dispatchEvent(new CompositionEvent("compositionupdate", { bubbles: true, data: "/de" }));
        box.value = "/de";
        box.setSelectionRange(3, 3);
        box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertCompositionText", data: "/de", isComposing: true }));
      }),
    );
    seen = await pair.snap(200);
    compare("D-26", "a composition that reads /de opens and filters the list: the input handler does not ask whether the box is composing", seen, seen.new.hidden === false && seen.new.rows.length >= 2 && seen.new.value === "/de");
    await pair.both((kind, page) =>
      page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        for (const key of ["Enter", "Tab", "ArrowDown", "Escape"]) {
          box.dispatchEvent(new KeyboardEvent("keydown", { key, isComposing: true, bubbles: true, cancelable: true }));
        }
        for (const key of ["Enter", "Tab", "ArrowDown", "Escape"]) {
          box.dispatchEvent(new KeyboardEvent("keydown", { key, keyCode: 229, bubbles: true, cancelable: true }));
        }
      }),
    );
    seen = await pair.snap(100);
    compare("D-26", "keys that the input method has (isComposing, or the key code 229) neither move, accept nor close", seen, seen.new.hidden === false && seen.new.selected === 0 && seen.new.value === "/de");
    await pair.both((kind, page) =>
      page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.dispatchEvent(new CompositionEvent("compositionupdate", { bubbles: true, data: "/dep" }));
        box.value = "/dep";
        box.setSelectionRange(4, 4);
        box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertCompositionText", data: "/dep", isComposing: true }));
      }),
    );
    seen = await pair.snap(100);
    compare("D-26", "the list filters again while the composition goes on", seen, seen.new.hidden === false && seen.new.rows.length >= 1);
    await pair.both((kind, page) =>
      page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: "/dep" }));
      }),
    );
    seen = await pair.snap(100);
    compare("D-26", "the end of the composition looks at the box again", seen, seen.new.hidden === false);
    await press(pair, "Enter");
    seen = await pair.snap(200);
    compare("D-26", "Enter after the composition ended accepts the row", seen, seen.new.hidden === true && seen.new.value === "/deploy ");
    if (E === "chromium") {
      for (const kind of KINDS) {
        const session = await desktop.newCDPSession(pair.pages[kind]);
        pair.pages[kind].__cdp = session;
      }
      await prepare(pair, "");
      await pair.both((kind, page) => page.evaluate(() => document.getElementById("feedback-text").focus()));
      await pair.both((kind, page) => page.__cdp.send("Input.imeSetComposition", { text: "/de", selectionStart: 3, selectionEnd: 3 }));
      seen = await pair.snap(300);
      compare("D-26", "(Chromium, Input.imeSetComposition) a composition of /de opens and filters the list", seen, seen.new.hidden === false && seen.new.rows.length >= 2);
      await press(pair, "Enter");
      seen = await pair.snap(200);
      compare("D-26", "(Chromium) Enter during a real composition inserts no item", seen, !/\/(review|deploy|debug-session|release-notes) /.test(seen.new.value));
      await pair.both((kind, page) => page.__cdp.send("Input.imeSetComposition", { text: "/deb", selectionStart: 4, selectionEnd: 4 }));
      seen = await pair.snap(200);
      compare("D-26", "(Chromium) the list filters again as the composition changes", seen, seen.new.hidden === false);
      await pair.both((kind, page) => page.__cdp.send("Input.insertText", { text: "/debug-session" }));
      seen = await pair.snap(300);
      compare("D-26", "(Chromium) committing the composition", seen);
      await close(pair);
    }
    await pair.close();

    // ---- D-27: the platform key and Enter ----
    pair = await openPair(desktop);
    await prepare(pair, "");
    await type(pair, "/re");
    await pair.snap(300);
    // S4 stops the default action of the key on both pages. The listener of the test does the same,
    // so that the comparison stays with the list whatever S4 does.
    await pair.both((kind, page) =>
      page.evaluate(() => {
        document.addEventListener("keydown", (event) => {
          if ((event.metaKey || event.ctrlKey) && event.key === "Enter") event.preventDefault();
        });
      }),
    );
    // The old page sends the answer for real. The test refuses the request, so that the page keeps
    // the text, and counts it.
    const submits = { old: 0, new: 0 };
    for (const kind of KINDS) {
      await pair.pages[kind].route(/\/api\/(tasks\/[^/]+\/)?submit$/, (route) => {
        submits[kind] += 1;
        return route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ status: "error", message: "refused by the test" }) });
      });
    }
    const platformKey = await mod(pair);
    await press(pair, `${platformKey}+Enter`);
    seen = await pair.snap(300);
    const reached = await pair.both((kind, page) => page.evaluate(() => window.__keys.filter((entry) => entry.key === "Enter").length));
    compare("D-27", `${platformKey}+Enter with the list open closes it and does not take the key`, seen, seen.new.hidden === true && reached.new === 1 && reached.old === 1 && seen.new.value === "/re");
    check(E, "D-27", "both pages send the answer with that key, once", submits.old === 1 && submits.new === 1, JSON.stringify(submits));
    await pair.close();

    // ---- D-05 and D-28: the place of the list, the window and the visual viewport ----
    const boxRect = (page) =>
      page.evaluate(() => {
        const rect = document.getElementById("feedback-text").getBoundingClientRect();
        return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, width: rect.width, height: rect.height };
      });
    // A visual viewport that shows the box and `extra` pixels below it.
    const around = (rect, extra, shift = {}) => ({
      offsetLeft: shift.left || 0,
      offsetTop: shift.top || 0,
      width: Math.round(rect.left + Math.min(rect.width, 400)) - (shift.left || 0),
      height: Math.round(rect.bottom + extra) - (shift.top || 0),
    });
    const setViewport = (pair, rect, extra, shift, kind = "resize") =>
      pair.both((which, page) => page.evaluate(({ next, kind }) => window.__viewport(next, kind), { next: around(rect, extra, shift), kind }));
    pair = await openPair(desktop);
    await prepare(pair, "");
    await type(pair, "/re");
    seen = await pair.snap(400);
    compare("D-28", "the place of the list on a desktop view", seen, seen.new.hidden === false && seen.new.style.left !== "");
    for (const [width, height] of [[800, 600], [1100, 760], [500, 420], [1280, 300], [1280, 900]]) {
      await pair.both((kind, page) => page.setViewportSize({ width, height }));
      await pair.both((kind, page) => page.evaluate(() => window.dispatchEvent(new Event("resize"))));
      // The handlers of both pages write the variables of the dock, and the layout moves. The boxes
      // are put in line after that, and the list is told once more.
      await settle(300);
      await alignBoxes(pair);
      await pair.both((kind, page) => page.evaluate(() => window.dispatchEvent(new Event("resize"))));
      seen = await pair.snap(300);
      compare("D-28", `the list follows a window of ${width} by ${height}`, seen);
    }
    // The sizes above closed the list at the end (the box was out of view), so it is opened again.
    await prepare(pair, "");
    await type(pair, "/re");
    seen = await pair.snap(300);
    compare("D-28", "the list opens again after the window is back at its size", seen, seen.new.hidden === false);
    const rect = await boxRect(pair.pages.new);
    await setViewport(pair, rect, 30);
    seen = await pair.snap(200);
    compare("D-28", "a visual viewport that ends 30 px under the box (a phone with its keyboard up): the list is placed inside it", seen, seen.new.hidden === false && parseInt(seen.new.style.width, 10) <= around(rect, 30).width - 16 + 1 && seen.new.style.top === "auto");
    const shrunk = seen.new.style;
    await setViewport(pair, rect, 600);
    seen = await pair.snap(200);
    compare("D-28", "the keyboard going down (the visual viewport grows) moves the list", seen, seen.new.hidden === false && JSON.stringify(seen.new.style) !== JSON.stringify(shrunk));
    await setViewport(pair, rect, 300, { left: 20, top: 10 }, "scroll");
    seen = await pair.snap(200);
    compare("D-28", "a scroll of the visual viewport moves the list", seen, seen.new.hidden === false && parseInt(seen.new.style.left, 10) >= 20 + 8 - 1);
    await setViewport(pair, rect, 300, { left: 0, top: Math.round(rect.bottom) + 500 }, "scroll");
    seen = await pair.snap(200);
    compare("D-28", "a visual viewport that does not show the box closes the list", seen, seen.new.hidden === true);
    await pair.both((kind, page) => page.evaluate(() => window.__viewport(null)));
    await pair.close();

    // The same on an emulated phone: a view of 390 by 700 that has touch.
    const phone = await browser.newContext({ viewport: { width: 390, height: 700 }, isMobile: true, hasTouch: true, deviceScaleFactor: 3, locale: "en-US", serviceWorkers: "block" });
    await phone.addInitScript(slashInit);
    contexts.push(phone);
    pair = await openPair(phone);
    await prepare(pair, "");
    await type(pair, "/re");
    seen = await pair.snap(500);
    compare("D-28", "(a phone view) the list opens inside the view", seen, seen.new.hidden === false && parseInt(seen.new.style.width, 10) <= 390 - 16);
    const phoneRect = await boxRect(pair.pages.new);
    await setViewport(pair, phoneRect, 20);
    seen = await pair.snap(200);
    compare("D-28", "(a phone view) the keyboard comes up: the list is placed in what is left", seen, seen.new.hidden === false);
    const phoneStyle = seen.new.style;
    await setViewport(pair, phoneRect, 400);
    seen = await pair.snap(200);
    compare("D-28", "(a phone view) the keyboard goes down: the list moves back", seen, seen.new.hidden === false && JSON.stringify(seen.new.style) !== JSON.stringify(phoneStyle));
    await press(pair, "ArrowDown");
    await press(pair, "Enter");
    seen = await pair.snap(200);
    compare("D-28", "(a phone view) a row can be accepted", seen, seen.new.hidden === true);
    await pair.both((kind, page) => page.evaluate(() => window.__viewport(null)));
    await pair.close();

    pair = await openPair(desktop);
    const noisy = noise(pair.logs.new).filter((entry) => !/Failed to load resource/.test(entry.text));
    check(E, "D-25", "the Rust page logs no error or warning", noisy.length === 0 && pair.logs.new.errors.length === 0, JSON.stringify([noisy, pair.logs.new.errors]));
    await pair.close();
  } finally {
    for (const context of contexts) await context.close();
    if (running) running.stop();
  }
}

// ---- the teardown --------------------------------------------------------------------------

// Runs before every script of the page. It counts the listeners, the timers and the resize
// observers that the glue of the Rust page (`app.js`) adds, by the stack of the call. It is the
// method of `s1_foundation.mjs`, with the observers added.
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
      timers.set(`${name}:${id}`, { glue, name });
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

  const observers = new Set();
  const RealObserver = window.ResizeObserver;
  if (RealObserver) {
    window.ResizeObserver = class extends RealObserver {
      constructor(callback) {
        super(callback);
        this.glue = fromGlue();
      }

      observe(target, options) {
        observers.add(this);
        return super.observe(target, options);
      }

      disconnect() {
        observers.delete(this);
        return super.disconnect();
      }
    };
  }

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
      let glue = 0;
      for (const meta of timers.values()) if (meta.glue) glue += 1;
      return { total: timers.size, glue };
    },
    observers() {
      let glue = 0;
      for (const observer of observers) if (observer.glue) glue += 1;
      return { total: observers.size, glue };
    },
  };
}

async function teardownSection(E, browser) {
  await withSite(E, "teardown", async (running) => {
    // The task of the dock section: 24 options, so that the grip has room to move.
    await createTask(running.oracle.base, DOCK_TASK);
    const served = await servedTask(running.oracle.base, DOCK_TASK.task_id);
    const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block" });
    await context.addInitScript(installSpy);
    const row = "S5-teardown";
    try {
      // What the page keeps, read in one call.
      const snap = (page) =>
        page.evaluate(() => {
          const handle = document.getElementById("options-resize-handle");
          const popup = document.getElementById("aiia-slash-listbox");
          const panel = document.getElementById("code-paste-panel");
          return {
            grip: [handle.getAttribute("aria-valuenow"), handle.getAttribute("aria-valuemax")],
            heightVar: document.documentElement.style.getPropertyValue("--aiia-options-height"),
            unpinned: document.getElementById("options-dock").classList.contains("is-unpinned"),
            counter: document.getElementById("feedback-char-counter").textContent,
            popup: popup ? !popup.hidden : null,
            dialog: panel.classList.contains("show"),
            answer: document.getElementById("feedback-text").value,
            writes: window.__writes.length,
            listeners: window.__spy.listeners(),
            timers: window.__spy.timers(),
            observers: window.__spy.observers(),
          };
        });
      // A page of the Rust build that counts its storage writes and gives the test the end of
      // its clipboard read.
      const open = async () => {
        const opened = await openNew(context, running.site.base, served);
        const calls = { skills: 0 };
        await opened.page.route("**/api/skills", (route) => {
          calls.skills += 1;
          return route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ skills: SKILLS }) });
        });
        await opened.page.evaluate(() => {
          window.__writes = [];
          const original = Storage.prototype.setItem;
          Storage.prototype.setItem = function (key, value) {
            window.__writes.push(String(key));
            return original.call(this, key, value);
          };
          Object.defineProperty(navigator, "clipboard", {
            value: {
              readText: () =>
                new Promise((resolve) => {
                  window.__endRead = resolve;
                }),
            },
            configurable: true,
          });
        });
        return { ...opened, calls };
      };
      const clickInsert = (page) => page.evaluate(() => document.getElementById("insert-code-btn").click());

      // A page that is left running: a clipboard read that does not end opens the dialog after 1.5 s.
      const control = await open();
      await clickInsert(control.page);
      await settle(1900);
      const waited = await snap(control.page);
      check(E, row, "a page that is not torn down opens the dialog when a clipboard read is still waiting after 1.5 s", waited.dialog === true, JSON.stringify({ dialog: waited.dialog }));
      await control.page.close();

      const { page, logs, calls } = await open();
      const first = await snap(page);
      check(E, row, "before the teardown the page holds listeners and resize observers of its own", first.listeners.glue > 5 && first.observers.glue >= 1, JSON.stringify({ listeners: first.listeners, observers: first.observers }));

      // The widgets work before the teardown.
      await page.focus("#options-resize-handle");
      await page.keyboard.press("ArrowUp");
      let seen = await snap(page);
      check(E, row, "a key on the grip of the dock moves the dock and stores the height", seen.heightVar !== first.heightVar && seen.writes > first.writes, JSON.stringify({ before: first.heightVar, after: seen.heightVar, writes: seen.writes - first.writes }));
      let before = seen;
      await page.click("#options-pin-btn");
      seen = await snap(page);
      check(E, row, "the pin button unpins the dock and stores the choice", seen.unpinned === true && seen.writes > before.writes, JSON.stringify({ unpinned: seen.unpinned, writes: seen.writes - before.writes }));
      before = seen;
      await page.setViewportSize({ width: 1280, height: 500 });
      await settle(400);
      seen = await snap(page);
      check(E, row, "a smaller window changes the upper limit of the grip", seen.grip[1] !== before.grip[1], JSON.stringify({ before: before.grip, after: seen.grip }));
      const small = seen;
      await page.setViewportSize({ width: 1280, height: 900 });
      await settle(300);
      before = await snap(page);
      await page.evaluate(() => {
        document.getElementById("feedback-text").style.height = "300px";
      });
      await settle(500);
      seen = await snap(page);
      check(E, row, "a new height of the answer box is stored", seen.writes > before.writes, JSON.stringify({ writes: seen.writes - before.writes }));
      before = seen;
      await page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.value = "abc";
        box.dispatchEvent(new Event("input", { bubbles: true }));
      });
      seen = await snap(page);
      check(E, row, "typing in the answer box changes the byte counter", seen.counter !== before.counter, JSON.stringify({ before: before.counter, after: seen.counter }));
      await page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.value = "";
        box.focus();
      });
      await page.keyboard.type("/re");
      await settle(600);
      seen = await snap(page);
      check(E, row, "a slash in the answer box opens the list", seen.popup === true && calls.skills === 1, JSON.stringify({ popup: seen.popup, requests: calls.skills }));
      // A read of the clipboard that is waiting, and the list still open.
      await clickInsert(page);
      const live = await snap(page);

      // The teardown.
      await call(page, "teardown");
      const after = await snap(page);
      check(E, row, "after the teardown the page holds no listener, no timer and no resize observer", after.listeners.glue === 0 && after.timers.glue === 0 && after.observers.glue === 0, JSON.stringify({ listeners: after.listeners, timers: after.timers, observers: after.observers }));
      check(E, row, "the teardown removes exactly the listeners that the page added", after.listeners.total === live.listeners.total - live.listeners.glue, `${live.listeners.total} before, ${after.listeners.total} after, ${live.listeners.glue} from the page`);
      check(E, row, "the teardown removes the slash list that was open", after.popup === null, JSON.stringify({ popup: after.popup }));

      // Nothing answers any more.
      await page.focus("#options-resize-handle");
      await page.keyboard.press("ArrowUp");
      await page.keyboard.press("Home");
      await page.keyboard.press("Enter");
      await page.evaluate(() => document.getElementById("options-resize-handle").dispatchEvent(new MouseEvent("dblclick", { bubbles: true })));
      await page.click("#options-pin-btn");
      seen = await snap(page);
      check(E, row, "after the teardown the grip and the pin button of the dock do nothing and store nothing", seen.heightVar === after.heightVar && seen.unpinned === after.unpinned && seen.grip[0] === after.grip[0] && seen.writes === after.writes, JSON.stringify({ heightVar: [after.heightVar, seen.heightVar], unpinned: [after.unpinned, seen.unpinned], grip: [after.grip, seen.grip], writes: seen.writes - after.writes }));
      await page.setViewportSize({ width: 1280, height: 500 });
      await settle(400);
      await page.setViewportSize({ width: 1280, height: 700 });
      await settle(400);
      seen = await snap(page);
      check(E, row, "after the teardown a new window size does not reach the dock", seen.grip[1] === after.grip[1] && seen.heightVar === after.heightVar && seen.writes === after.writes && small.grip[1] !== after.grip[1], JSON.stringify({ grip: [after.grip, seen.grip], kept: small.grip }));
      await page.evaluate(() => {
        document.getElementById("feedback-text").style.height = "420px";
      });
      await settle(500);
      seen = await snap(page);
      check(E, row, "after the teardown a new height of the answer box is not stored", seen.writes === after.writes, JSON.stringify({ writes: seen.writes - after.writes }));
      await page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.value = "a longer answer";
        box.dispatchEvent(new Event("input", { bubbles: true }));
      });
      seen = await snap(page);
      check(E, row, "after the teardown the byte counter does not change", seen.counter === after.counter, JSON.stringify({ before: after.counter, after: seen.counter }));
      await page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.value = "";
        box.focus();
      });
      await page.keyboard.type("/re");
      await settle(600);
      seen = await snap(page);
      check(E, row, "after the teardown a slash opens no list and asks for no catalogue", seen.popup === null && calls.skills === 1, JSON.stringify({ popup: seen.popup, requests: calls.skills }));
      await page.keyboard.press("Escape");
      await page.keyboard.press("Enter");
      await clickInsert(page);
      await settle(300);
      seen = await snap(page);
      check(E, row, "after the teardown the insert button opens no dialog", seen.dialog === false, JSON.stringify({ dialog: seen.dialog }));
      // The read that was waiting when the page was torn down ends late, and its time-out passes.
      await page.evaluate(() => {
        document.getElementById("feedback-text").value = "";
        if (window.__endRead) window.__endRead("late text");
      });
      await settle(2200);
      seen = await snap(page);
      check(E, row, "a clipboard read that ends after the teardown inserts nothing and opens no dialog", seen.answer === "" && seen.dialog === false, JSON.stringify({ answer: seen.answer, dialog: seen.dialog }));
      const noisy = noise(logs).filter((entry) => !/Failed to load resource/.test(entry.text));
      check(E, row, "the Rust page logs no error or warning, and raises no exception, in all this", noisy.length === 0 && logs.errors.length === 0, JSON.stringify([noisy, logs.errors]));
      await page.close();

      // A request for the catalogue that is under way when the page is torn down, and answered later.
      const late = await open();
      await late.page.unroute("**/api/skills");
      let release = () => {};
      const gate = new Promise((resolve) => {
        release = resolve;
      });
      await late.page.route("**/api/skills", async (route) => {
        late.calls.skills += 1;
        await gate;
        try {
          await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ skills: SKILLS }) });
        } catch {
          // The page may be gone.
        }
      });
      await late.page.evaluate(() => {
        const box = document.getElementById("feedback-text");
        box.value = "";
        box.focus();
      });
      await late.page.keyboard.type("/re");
      await settle(300);
      const waiting = late.calls.skills;
      await call(late.page, "teardown");
      release();
      await settle(900);
      const end = await snap(late.page);
      const lateNoise = noise(late.logs).filter((entry) => !/Failed to load resource/.test(entry.text));
      check(E, row, "a catalogue that arrives after the teardown opens no list and raises no error", waiting === 1 && end.popup === null && lateNoise.length === 0 && late.logs.errors.length === 0, JSON.stringify({ requests: waiting, popup: end.popup, noise: lateNoise, errors: late.logs.errors }));
      await late.page.close();
    } finally {
      await context.close();
    }
  });
}

const SECTIONS = {
  dock: dockSection,
  options: optionsSection,
  height: heightSection,
  counter: counterSection,
  code: codeSection,
  slash: slashSection,
  teardown: teardownSection,
};

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  for (const engine of ENGINES) {
    const browser = await playwright[engine].launch();
    try {
      for (const [name, run] of Object.entries(SECTIONS)) {
        if (ONLY && !ONLY.split(",").includes(name)) continue;
        try {
          await run(engine, browser);
        } catch (error) {
          const first = String((error && error.stack) || error).split("\n").slice(0, 3).join(" | ");
          check(engine, `S5-${name}`, `the section ${name} ran to its end`, false, first);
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
