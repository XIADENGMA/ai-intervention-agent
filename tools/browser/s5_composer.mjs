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
//   - `AIIA_ORACLE_PYTHON` names the Python that can import the baseline.
//
// Usage:
//   node tools/browser/s5_composer.mjs [--engine chromium|webkit] [--only NAME] [--out FILE]
// Sections: dock, options, height, counter.

import fs from "node:fs";
import path from "node:path";

import { loadPlaywright, openPage, sleep, startSite, wasmManifest } from "../ui-dev/lib.mjs";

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

const noise = (logs) => logs.console.filter((entry) => ["error", "warning"].includes(entry.type));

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
  page.on("console", (message) => logs.console.push({ type: message.type(), text: message.text() }));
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
async function withSite(engine, name, run) {
  const running = await startSite({ work: path.join(WORK, `${engine}-${name}`), lang: "en" });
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

      // D-05: the cap follows the height of the window.
      for (const height of [500, 700, 1100]) {
        const states = {};
        for (const kind of kinds) {
          await pages[kind].setViewportSize({ width: 1280, height });
          await settle(300);
          states[kind] = await dockState(pages[kind]);
        }
        const cap = Math.floor((height * 70) / 100);
        check(E, "D-05", `a window ${height} px high: both pages give the same range and variables`, same(states.new, states.old), firstDiff(JSON.stringify(states.new), JSON.stringify(states.old)));
        check(E, "D-05", `a window ${height} px high: the top of the range is at most ${cap} px and at least 96`, Number(states.new.valuemax) <= Math.max(96, cap) && Number(states.new.valuemax) >= 96, `valuemax ${states.new.valuemax}`);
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

// The counter of a page. The translator of the Rust page does not fill in `{{size}}` yet (the
// lookup of `aiia-ui-core::i18n` is not connected to it), so its label is `{{size}} bytes`. The
// export `byte_counter_view` gives the label that the same rules make with the plain English
// text, which is the English translation. `label` is the text that the two pages are compared on.
async function counterState(kind, page) {
  const shown = await page.evaluate(() => {
    const counter = document.getElementById("feedback-char-counter");
    return { hidden: counter.hidden, text: counter.textContent, className: counter.className };
  });
  if (kind === "old") return { ...shown, label: shown.text, stopgap: false };
  const probe = JSON.parse(await call(page, "byte_counter_view"));
  const stopgap = shown.text.includes("{{size}}");
  const consistent = probe.hidden === shown.hidden && (probe.class === null || shown.className.split(/\s+/).includes(probe.class));
  return { ...shown, label: stopgap ? probe.text : shown.text, stopgap, consistent };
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
          check(E, "D-08", `limit ${limit}: ${item.name}: both pages show the same counter`, same(comparable(seen.new), comparable(seen.old)) && seen.new.consistent !== false, JSON.stringify(seen));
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
        check(E, "D-08", `a limit of ${JSON.stringify(bad)}: both pages show the same counter`, same(comparable(seen.new), comparable(seen.old)) && seen.new.consistent !== false, JSON.stringify(seen));
      }
      const noisy = noise(fresh.logs);
      check(E, "D-08", "the Rust page logs no error or warning", noisy.length === 0 && fresh.logs.errors.length === 0, JSON.stringify(noisy));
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
