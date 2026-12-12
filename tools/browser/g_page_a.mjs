#!/usr/bin/env node
// Browser test of slice `gap-page-a` (the keys, the focus and the inert marks of the dialogs, and
// the shortcut help), in Chromium and WebKit.
//
// The slice closes the gaps of 24 Python tests (`tests/test_*_r1033.py`, `_r1042`, `_r1063`,
// `_r238`, `_r240`, `_r244`, `_r245`, `_r264`, `_r277`, `_r732`, `_r735`, `_r452` and the a11y
// cycle files). Most of their cases have a lock in a host test or in a vector. This script holds
// the cases that need a layout engine and real key events: what a person sees and can do with the
// three dialogs (settings, code paste, image view) and with the help sheet.
//
// What it does:
//   1. Starts the Python oracle and the proxy of `tools/ui-dev/lib.mjs`. The oracle serves the old
//      page at `oracle.base`. The proxy serves the Rust page at `site.base`.
//   2. Runs the same steps on both pages in one context and compares what each one did. The
//      answers of `/api/tasks/<id>/submit` are stubbed with `page.route`, so a real submit never
//      ends the task, and the stub counts what was sent.
//   3. Checks the rule of the Python test on the Rust page too, so a page that fails in the same
//      way as the old one does not pass.
//   4. Writes every check to a report with the engine, the row and the difference of a failure.
//
// Rows:
//   GPA-01  keys behind a dialog (settings, code, image, help) do nothing, and work again when it is closed (r1033, r1063)
//   GPA-02  keys of an input method are left alone by the settings dialog and the code box (r1042)
//   GPA-03  the focus goes back to what opened a dialog, or to the fallback (r264, cycle 8, r238)
//   GPA-04  the page behind an open dialog is inert, in three shapes of the page (r240, r244, r245, r732)
//   GPA-05  a click on the backdrop closes a dialog, a click inside does not (r277)
//   GPA-06  the image view has no inline handler, a labelled close button, and a backdrop that works without it (r735)
//   GPA-07  Tab stays in a dialog and skips what is hidden (r238, cycle 8)
//   GPA-08  the help sheet: capture phase, focus fallback, second opener, Tab after it (r144, cycle 1, r452, r959)
//
// Prerequisites:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`).
//   - `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`, and
//     `AIIA_ORACLE_PYTHON` names the Python that can import the baseline. Without the
//     worktree the script prints `skipped` and exits with status 0.
//
// Usage:
//   node tools/browser/g_page_a.mjs [--engine chromium|webkit] [--only NAME] [--out FILE]
// Sections: keys, ime, focus, inert, backdrop, markup, trap, help.

import fs from "node:fs";
import path from "node:path";

import { allowNoise, captureConsole, fetchReadable, loadPlaywright, openPage, skipWithoutOracle, sleep, startSite, wasmManifest } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// K-02: the console lines that this script provokes on purpose. Each pattern names a failure that
// a section injects. A line that no pattern names is listed at the end and counts as a finding.
allowNoise(/^Clipboard read failed: NotAllowedError: denied$/, "the test makes the clipboard refuse, so that the code dialog opens at once and empty");
allowNoise(/^Notification prompting can only be done from a user gesture\.$/, "both pages ask for the permission at the start, and WebKit refuses a request that no gesture made");

const WORK = process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-gpa-browser";

// The old page registers a service worker. In WebKit the fetches of a page that one controls skip
// `page.route`, so the stubs would miss them. The worker has nothing to do with these rows.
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

function firstDiff(a, b) {
  const left = String(a);
  const right = String(b);
  if (left === right) return `equal, ${left.length} characters`;
  let at = 0;
  while (at < left.length && at < right.length && left[at] === right[at]) at += 1;
  const cut = (text) => JSON.stringify(text.slice(Math.max(0, at - 60), at + 100));
  return `at ${at}: ${cut(left)} against ${cut(right)}`;
}

// Compare what the two pages did. `fresh` is the Rust page and `old` is the page of the oracle.
function same(engine, row, name, fresh, old) {
  const a = JSON.stringify(fresh);
  const b = JSON.stringify(old);
  check(engine, row, name, a === b, a === b ? "" : firstDiff(a, b));
}

const show = (value) => JSON.stringify(value);

// ---- the pages -----------------------------------------------------------------------------

// Runs before every script of every page of a context.
function installHelpers() {
  window.__seen = [];
  // A short name for an element, as a person would tell two of them apart.
  window.__label = (el) => {
    if (!el) return null;
    if (el.id) return `#${el.id}`;
    const cls = typeof el.className === "string" ? el.className.trim().replace(/\s+/g, ".") : "";
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}`;
  };
  // The keys as they leave the page: at the window, in the bubble phase, after every handler of
  // the page has run. `prevented` is then what the page decided.
  window.addEventListener("keydown", (event) => {
    window.__seen.push({ key: event.key, prevented: event.defaultPrevented, composing: event.isComposing, code: event.keyCode });
  });
  // The clipboard says "denied" at once, so the code dialog opens at once and with no text.
  Object.defineProperty(navigator, "clipboard", {
    value: { readText: () => Promise.reject(Object.assign(new Error("denied"), { name: "NotAllowedError" })) },
    configurable: true,
  });
}

// The platform that the page sees. The browser says `MacIntel` on this machine.
function pretendWindows() {
  Object.defineProperty(Navigator.prototype, "platform", { get: () => "Win32", configurable: true });
  Object.defineProperty(Navigator.prototype, "userAgent", {
    get: () => "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
    configurable: true,
  });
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
  await sleep(700);
  return { page, logs };
}

// A task for both pages. The first task of the oracle stays active until a real answer ends it.
async function ensureActiveTask(running) {
  for (let attempt = 0; attempt < 8; attempt += 1) {
    const response = await fetch(`${running.oracle.base}/api/tasks`);
    if (response.status === 429) {
      await sleep(3000);
      continue;
    }
    const answer = await response.json();
    if ((answer.tasks || []).some((task) => task.status === "active")) return;
    await fetch(`${running.oracle.base}/api/tasks`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ task_id: `gpa-${Date.now()}`, prompt: "Task for the browser test", predefined_options: ["A", "B"], auto_resubmit_timeout: 3600 }),
    });
    return;
  }
}

// Counts the answers that a page sends and says that each one was taken, so the task stays.
function makeRecorder() {
  const rec = { submits: 0, chooser: 0 };
  rec.route = async (route) => {
    rec.submits += 1;
    await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ status: "success", message: "Stub accepted", clear_content: true, persistent: true }) });
  };
  return rec;
}

// Both pages of one context. `variant` is `mac` (the platform of the browser) or `win`.
async function openBoth(browser, running, { variant = "mac", html = null } = {}) {
  await ensureActiveTask(running);
  const context = await browser.newContext(CONTEXT_OPTIONS);
  await context.addInitScript(installHelpers);
  if (variant === "win") await context.addInitScript(pretendWindows);
  if (html) {
    // The same change to the document of both pages, before any script of the page runs.
    await context.route(
      (url) => url.pathname === "/",
      async (route) => {
        const response = await fetchReadable(route);
        await route.fulfill({ response, body: html(await response.text()) });
      },
    );
  }
  const fresh = await openPage(context, `${running.site.base}/`);
  await sleep(700);
  const old = await openOld(context, `${running.oracle.base}/`);
  const recs = { fresh: makeRecorder(), old: makeRecorder() };
  for (const kind of ["fresh", "old"]) {
    const page = kind === "fresh" ? fresh.page : old.page;
    await page.route("**/api/submit", recs[kind].route);
    await page.route("**/api/tasks/*/submit", recs[kind].route);
    page.on("filechooser", () => {
      recs[kind].chooser += 1;
    });
  }
  const png = await makePng(old.page);
  return { context, pages: { fresh: fresh.page, old: old.page }, recs, logs: { fresh: fresh.logs, old: old.logs }, png, variant, close: () => context.close() };
}

// A picture that both pages accept, drawn by the browser.
async function makePng(page) {
  const base64 = await page.evaluate(async () => {
    const canvas = document.createElement("canvas");
    canvas.width = 64;
    canvas.height = 48;
    const g = canvas.getContext("2d");
    const fill = g.createLinearGradient(0, 0, 64, 48);
    fill.addColorStop(0, "#d33");
    fill.addColorStop(1, "#33d");
    g.fillStyle = fill;
    g.fillRect(0, 0, 64, 48);
    const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let text = "";
    for (const byte of bytes) text += String.fromCharCode(byte);
    return btoa(text);
  });
  return Buffer.from(base64, "base64");
}

const bothPages = async (open, work) => {
  const done = {};
  for (const kind of ["fresh", "old"]) {
    try {
      done[kind] = await work(kind, open.pages[kind], open.recs[kind], open);
    } catch (error) {
      throw new Error(`${kind} page: ${String((error && error.message) || error).split("\n").slice(0, 2).join(" | ")}`);
    }
  }
  return done;
};

// ---- what a page shows and what a person can do ---------------------------------------------

const OVERLAY = "aiia-keyboard-shortcut-help-overlay";

const DIALOGS = {
  settings: { id: "settings-panel", opener: "#settings-btn" },
  code: { id: "code-paste-panel", opener: "#insert-code-btn" },
  image: { id: "image-modal", opener: "#image-previews .image-preview-item:first-child .image-preview-thumbnail" },
  // The help sheet opens by a key and not by a click, and it is a dialog (`aria-modal`) too.
  help: { id: OVERLAY, press: "?" },
};

// Whether a person sees the element: it takes room, it is not hidden, and it is not `hidden`.
const isOpen = (page, id) =>
  page.evaluate((id) => {
    const el = document.getElementById(id);
    if (!el) return false;
    const style = getComputedStyle(el);
    return style.display !== "none" && style.visibility !== "hidden" && !el.hidden;
  }, id);

async function dialogsOpen(page) {
  const out = {};
  for (const [name, dialog] of Object.entries(DIALOGS)) out[name] = await isOpen(page, dialog.id);
  return out;
}

// Two things of a dialog happen after the call that causes them, and a fixed wait does not cover them on a busy
// machine. A dialog that opens focuses its control from a timer: 0 ms for the code dialog, 50 ms for the settings
// dialog. A dialog that closes and gives the focus to nothing (the opener is gone, or the page body had it) keeps
// the focus on its own hidden control until the next frame of the engine: the rules of HTML move the focus out of
// a hidden element when the engine updates the rendering, not when the class changes. The timer and the frame are
// a few ms away on a quiet machine and several hundred ms on a busy one (`tools/browser/README.md`).
// `afterFrames` waits until the page has run the timers that it had set and has made two frames after them. It
// gives up after 1.5 s for a page that makes no frames.
const afterFrames = (page) =>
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

// Wait until the dialog that has just opened holds the focus, and then until the frames are done. The timer of the
// settings dialog is longer than the frames of a quiet engine, so the frames alone do not cover it. A dialog that
// never takes the focus costs the 3 s here, and the checks that follow report it.
async function dialogTookFocus(page, name) {
  const id = DIALOGS[name].id;
  const holds = () => page.evaluate((id) => document.getElementById(id) !== null && document.getElementById(id).contains(document.activeElement), id);
  for (let again = 0; again < 120 && !(await holds()); again += 1) await sleep(25);
  await afterFrames(page);
}

// Whether a closed dialog still holds the focus. `isOpen` says what a closed dialog is.
const closedDialogHasFocus = (page) =>
  page.evaluate((ids) => {
    const active = document.activeElement;
    return ids.some((id) => {
      const el = document.getElementById(id);
      if (!el || !el.contains(active)) return false;
      const style = getComputedStyle(el);
      return style.display === "none" || style.visibility === "hidden" || el.hidden;
    });
  }, Object.values(DIALOGS).map((dialog) => dialog.id));

// Wait until the focus has settled: the frames are done, and no closed dialog holds it. A page that never moves the
// focus out of its closed dialog shows that state for the 3 s, and the read that follows reports it.
async function focusSettled(page) {
  await afterFrames(page);
  for (let again = 0; again < 120 && (await closedDialogHasFocus(page)); again += 1) await sleep(25);
}

// The label of the focused element, read once the focus has settled.
async function activeLabel(page) {
  await focusSettled(page);
  return page.evaluate(() => window.__label(document.activeElement));
}

const imageCount = (page) => page.evaluate(() => document.querySelectorAll("#image-previews .image-preview-item").length);

async function ensureImage(page, png) {
  if ((await imageCount(page)) >= 1) return;
  await page.setInputFiles("#file-upload-input", { name: "gpa.png", mimeType: "image/png", buffer: png });
  for (let attempt = 0; attempt < 80; attempt += 1) {
    if ((await imageCount(page)) >= 1) break;
    await sleep(150);
  }
  await sleep(600);
}

// Open a dialog the way a person does, and wait for the focus timers of the pages.
async function openDialog(page, name) {
  const dialog = DIALOGS[name];
  if (dialog.press) await page.keyboard.press(dialog.press);
  else await page.click(dialog.opener);
  await sleep(350);
  await dialogTookFocus(page, name);
  return isOpen(page, dialog.id);
}

// Press Escape until no dialog is left, and say how many presses it took.
async function closeAll(page) {
  for (let presses = 0; presses < 4; presses += 1) {
    const now = await dialogsOpen(page);
    if (!Object.values(now).some(Boolean)) return presses;
    await page.keyboard.press("Escape");
    await sleep(250);
  }
  return -1;
}

const answerBox = (page) => page.evaluate(() => document.getElementById("feedback-text").value);

// A clean start for one case: no dialog, one picture, a text in the answer box, nothing counted.
async function resetPage(open, kind) {
  const page = open.pages[kind];
  const rec = open.recs[kind];
  await closeAll(page);
  await ensureImage(page, open.png);
  await page.evaluate(() => {
    document.getElementById("feedback-text").value = "answer";
    window.__seen.length = 0;
    if (document.activeElement && document.activeElement !== document.body) document.activeElement.blur();
  });
  rec.submits = 0;
  rec.chooser = 0;
}

const observe = async (page, rec) => {
  await focusSettled(page);
  return page.evaluate(
    (rec) => ({
      submits: rec.submits,
      chooser: rec.chooser,
      images: document.querySelectorAll("#image-previews .image-preview-item").length,
      box: document.getElementById("feedback-text").value,
      prevented: window.__seen.length ? window.__seen[window.__seen.length - 1].prevented : null,
      active: window.__label(document.activeElement),
    }),
    { submits: rec.submits, chooser: rec.chooser },
  );
};

// ---- GPA-01: the keys behind a dialog ---------------------------------------------------------

async function keysSection(E, browser, running) {
  for (const variant of ["mac", "win"]) {
    const open = await openBoth(browser, running, { variant });
    const mod = variant === "mac" ? "Meta" : "Control";
    try {
      const keys = [
        { name: "Mod+Enter", combo: `${mod}+Enter`, after: { submits: 1 } },
        { name: "Alt+C", combo: "Alt+c", after: { code: true } },
        { name: "Mod+U", combo: `${mod}+u`, after: { chooser: 1 } },
        { name: "Delete", combo: "Delete", after: { images: 0 } },
      ];
      for (const dialog of ["settings", "code", "image", "help"]) {
        for (const key of keys) {
          if (variant === "win" && key.name !== "Mod+Enter" && key.name !== "Mod+U") continue;
          const seen = await bothPages(open, async (kind, page, rec) => {
            await resetPage(open, kind);
            const opened = await openDialog(page, dialog);
            const before = await dialogsOpen(page);
            await page.keyboard.press(key.combo);
            await sleep(350);
            const behind = { ...(await observe(page, rec)), dialogs: await dialogsOpen(page) };
            const closed = await closeAll(page);
            // The same key with no dialog open: it works again.
            await page.evaluate(() => {
              window.__seen.length = 0;
            });
            rec.submits = 0;
            rec.chooser = 0;
            await page.keyboard.press(key.combo);
            await sleep(350);
            const afterwards = { ...(await observe(page, rec)), dialogs: await dialogsOpen(page) };
            await closeAll(page);
            return { opened, before, behind, closed, afterwards };
          });
          const label = `${variant}: ${dialog} open, ${key.name}`;
          same(E, "GPA-01", label, seen.fresh, seen.old);
          const behind = seen.fresh.behind;
          const stays = JSON.stringify(behind.dialogs) === JSON.stringify(seen.fresh.before);
          check(E, "GPA-01", `${label}: nothing is sent, picked, opened or deleted behind it`, seen.fresh.opened && behind.submits === 0 && behind.chooser === 0 && behind.images === 1 && stays && behind.box === "answer", show(behind));
          const wanted = key.after;
          const after = seen.fresh.afterwards;
          const worked =
            (wanted.submits === undefined || after.submits === wanted.submits) &&
            (wanted.chooser === undefined || after.chooser === wanted.chooser) &&
            (wanted.images === undefined || after.images === wanted.images) &&
            (wanted.code === undefined || after.dialogs.code === wanted.code);
          check(E, "GPA-01", `${label}: with the dialog closed the key works again`, worked, show({ wanted, after }));
        }
      }
      const noisy = open.logs.fresh.errors;
      check(E, "GPA-01", `${variant}: no page error on the Rust page`, noisy.length === 0, show(noisy));
    } finally {
      await open.close();
    }
  }
}

// ---- GPA-02: the keys of an input method --------------------------------------------------------

const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

// A keydown that is sent to the element in focus. A key code is a legacy member, so the page that
// reads it back says whether this engine kept it.
const fire = (page, spec) =>
  page.evaluate(
    ({ spec, focusable }) => {
      const target = document.activeElement || document.body;
      const event = new KeyboardEvent("keydown", { key: spec.key, code: spec.code || "", keyCode: spec.keyCode, isComposing: spec.isComposing, metaKey: spec.meta, ctrlKey: spec.ctrl, shiftKey: spec.shift, bubbles: true, cancelable: true });
      const before = window.__label(document.activeElement);
      const kept = event.keyCode === spec.keyCode;
      target.dispatchEvent(event);
      return { prevented: event.defaultPrevented, kept, before, after: window.__label(document.activeElement), focusable: focusable.length };
    },
    { spec, focusable: FOCUSABLE },
  );

// Focus the last control that a person can reach in the dialog, so that a Tab would wrap.
const focusLast = (page, id) =>
  page.evaluate(
    ({ id, selector }) => {
      const panel = document.getElementById(id);
      const reachable = [...panel.querySelectorAll(selector)].filter((el) => el.offsetParent !== null);
      const last = reachable[reachable.length - 1];
      last.focus();
      return window.__label(last);
    },
    { id, selector: FOCUSABLE },
  );

async function imeSection(E, browser, running) {
  const open = await openBoth(browser, running, { variant: "mac" });
  const MARKS = [
    { name: "inside the composition", isComposing: true, keyCode: 229 },
    { name: "composition flag only", isComposing: true, keyCode: 0 },
    { name: "key code 229 after compositionend", isComposing: false, keyCode: 229 },
  ];
  const PLAIN = { Escape: 27, Tab: 9, Enter: 13 };
  try {
    for (const dialog of ["settings", "code"]) {
      const keys = dialog === "settings" ? ["Escape", "Tab"] : ["Escape", "Tab", "Mod+Enter"];
      for (const keyName of keys) {
        for (const mark of MARKS) {
          const seen = await bothPages(open, async (kind, page) => {
            await resetPage(open, kind);
            await openDialog(page, dialog);
            if (dialog === "code") await page.fill("#code-paste-textarea", "x = 1");
            if (keyName === "Tab") await focusLast(page, DIALOGS[dialog].id);
            const spec = { key: keyName === "Mod+Enter" ? "Enter" : keyName, keyCode: mark.keyCode, isComposing: mark.isComposing, meta: keyName === "Mod+Enter" };
            const marked = await fire(page, spec);
            await sleep(250);
            const state = { open: await isOpen(page, DIALOGS[dialog].id), box: await answerBox(page), active: await activeLabel(page) };
            const text = dialog === "code" ? await page.inputValue("#code-paste-textarea") : null;
            // The same key with no mark does the work of the key, so the mark is what held it back.
            const control = await fire(page, { key: spec.key, keyCode: PLAIN[spec.key], isComposing: false, meta: spec.meta });
            await sleep(300);
            const after = { open: await isOpen(page, DIALOGS[dialog].id), box: await answerBox(page), active: await activeLabel(page) };
            await closeAll(page);
            return { marked, state, text, control, after };
          });
          const label = `${dialog} dialog, ${keyName}, ${mark.name}`;
          same(E, "GPA-02", label, seen.fresh, seen.old);
          const f = seen.fresh;
          check(E, "GPA-02", `${label}: the engine kept the key code`, f.marked.kept, show(f.marked));
          // Escape and the platform key plus Enter are also keys of the handler of the page, which
          // cancels them behind a dialog whatever the mark. Tab has no such owner, so it must pass.
          const unprevented = keyName !== "Tab" || f.marked.prevented === false;
          check(E, "GPA-02", `${label}: the dialog is left as it was${keyName === "Tab" ? " and the key is not prevented" : ""}`, f.state.open && unprevented && f.state.active === f.marked.before && f.state.box === "answer" && (f.text === null || f.text === "x = 1"), show({ state: f.state, marked: f.marked }));
          const worked = keyName === "Escape" ? !f.after.open : keyName === "Tab" ? f.control.prevented === true && f.after.active !== f.marked.before : f.after.box !== "answer" && !f.after.open;
          check(E, "GPA-02", `${label}: the same key with no mark does its work`, worked, show({ control: f.control, after: f.after }));
        }
      }
    }
    check(E, "GPA-02", "no page error on the Rust page", open.logs.fresh.errors.length === 0, show(open.logs.fresh.errors));
  } finally {
    await open.close();
  }
}

// ---- GPA-03: the focus goes back --------------------------------------------------------------

// A button in the container that stands for the element that had the focus when a dialog opened.
const addOpener = (page, id) =>
  page.evaluate((id) => {
    const button = document.createElement("button");
    button.id = id;
    button.type = "button";
    button.textContent = id;
    document.querySelector(".container").prepend(button);
    button.focus();
    return window.__label(document.activeElement);
  }, id);

const removeOpener = (page, id) => page.evaluate((id) => document.getElementById(id)?.remove(), id);

// Open a dialog by a click of the script, so that the focus stays where the script put it.
const openByScript = async (page, name) => {
  await page.evaluate((selector) => document.querySelector(selector).click(), DIALOGS[name].opener);
  await sleep(350);
  await dialogTookFocus(page, name);
};

const CLOSERS = {
  Escape: (page) => page.keyboard.press("Escape"),
  "close button": (page, name) =>
    page.evaluate((name) => {
      const selector = { settings: "#settings-close-btn", code: "#code-paste-close-btn", image: "#image-modal .image-modal-close" }[name];
      document.querySelector(selector).click();
    }, name),
  backdrop: (page) => page.mouse.click(4, 4),
};

async function focusSection(E, browser, running) {
  const open = await openBoth(browser, running, { variant: "mac" });
  const FALLBACK = { settings: "#settings-btn", code: "#feedback-text", image: null };
  try {
    for (const dialog of ["settings", "code", "image"]) {
      for (const closer of Object.keys(CLOSERS)) {
        const seen = await bothPages(open, async (kind, page) => {
          await resetPage(open, kind);
          const opener = await addOpener(page, "gpa-opener");
          await openByScript(page, dialog);
          const during = await isOpen(page, DIALOGS[dialog].id);
          await CLOSERS[closer](page, dialog);
          await sleep(350);
          const state = { opener, during, closed: !(await isOpen(page, DIALOGS[dialog].id)), active: await activeLabel(page) };
          await removeOpener(page, "gpa-opener");
          await closeAll(page);
          return state;
        });
        const label = `${dialog}, closed by ${closer}`;
        same(E, "GPA-03", `${label}: the focus goes back to what had it`, seen.fresh, seen.old);
        const f = seen.fresh;
        // The old page wires the backdrop of the settings dialog twice. The first listener gives the
        // focus back to the opener, and the second finds nothing noted and sends it to the gear.
        const wanted = dialog === "settings" && closer === "backdrop" ? "#settings-btn" : f.opener;
        check(E, "GPA-03", `${label}: the focus is on ${wanted === f.opener ? "the opener" : "the gear"} again`, f.during && f.closed && f.active === wanted, show(f));
      }
      // The opener left the page while the dialog was open: the fallback, or nothing.
      const gone = await bothPages(open, async (kind, page) => {
        await resetPage(open, kind);
        await addOpener(page, "gpa-opener");
        await openByScript(page, dialog);
        await removeOpener(page, "gpa-opener");
        await page.keyboard.press("Escape");
        await sleep(350);
        const active = await activeLabel(page);
        await closeAll(page);
        return { active };
      });
      same(E, "GPA-03", `${dialog}: the opener is gone, so the focus goes where the old page puts it`, gone.fresh, gone.old);
      if (FALLBACK[dialog]) {
        check(E, "GPA-03", `${dialog}: the fallback is ${FALLBACK[dialog]}`, gone.fresh.active === FALLBACK[dialog], show(gone.fresh));
      } else {
        check(E, "GPA-03", `${dialog}: nothing is focused by force when the opener is gone`, gone.fresh.active !== "#gpa-opener", show(gone.fresh));
      }
      // A second opening notes its own opener, and the first one is forgotten.
      const twice = await bothPages(open, async (kind, page) => {
        await resetPage(open, kind);
        const first = await addOpener(page, "gpa-first");
        await openByScript(page, dialog);
        await page.keyboard.press("Escape");
        await sleep(350);
        const back = await activeLabel(page);
        await removeOpener(page, "gpa-first");
        const second = await addOpener(page, "gpa-second");
        await openByScript(page, dialog);
        await page.keyboard.press("Escape");
        await sleep(350);
        const again = await activeLabel(page);
        await removeOpener(page, "gpa-second");
        await closeAll(page);
        return { first, back, second, again };
      });
      same(E, "GPA-03", `${dialog}: a second opening gives the focus back to its own opener`, twice.fresh, twice.old);
      check(E, "GPA-03", `${dialog}: both openers got the focus back`, twice.fresh.back === twice.fresh.first && twice.fresh.again === twice.fresh.second, show(twice.fresh));
    }
    check(E, "GPA-03", "no page error on the Rust page", open.logs.fresh.errors.length === 0, show(open.logs.fresh.errors));
  } finally {
    await open.close();
  }
}

// ---- GPA-04: the page behind an open dialog is inert ---------------------------------------------

// The shapes of the page that `test_modal_inert_nested_dialog_r732.py` uses: the real page, a
// dialog nested four levels down with neighbours at each level, and a dialog outside the container.
function reshape(kind) {
  const container = document.querySelector(".container");
  const make = (tag, cls, ...kids) => {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    node.append(...kids);
    return node;
  };
  const dialogs = ["settings-panel", "code-paste-panel", "image-modal"].map((id) => document.getElementById(id));
  if (kind === "synthetic") {
    for (const dialog of dialogs) {
      const deep = make("div", "gpa-c", make("div", "gpa-n", make("p")), dialog, make("div", "gpa-n", make("button")));
      container.append(make("div", "gpa-b", deep, make("div", "gpa-n", make("button"))));
    }
  } else if (kind === "outside") {
    for (const dialog of dialogs) document.body.append(dialog);
  }
}

const inertReport = (page, id) =>
  page.evaluate((id) => {
    const container = document.querySelector(".container");
    const dialog = document.getElementById(id);
    const effective = (node) => node.closest("[inert]") !== null;
    const name = (node) => {
      const parts = [];
      for (let n = node; n && n !== document.body; n = n.parentElement) parts.unshift(n.id ? `#${n.id}` : `${n.tagName.toLowerCase()}${typeof n.className === "string" && n.className ? `.${n.className.split(" ")[0]}` : ""}`);
      // The ids of the tiles hold the time of their making.
      return parts.join(" > ").replace(/preview-[0-9.]+/g, "preview-ID");
    };
    const inside = [...container.querySelectorAll("*")];
    const reachable = inside.filter((n) => !n.contains(dialog) && !dialog.contains(n) && !effective(n)).map(name);
    const blockedPath = [];
    for (let n = dialog; n && n !== container && n !== document.body; n = n.parentElement) if (n.hasAttribute("inert") || n.inert === true) blockedPath.push(name(n));
    return {
      dialogInert: effective(dialog),
      blockedPath,
      insideDialogInert: [...dialog.querySelectorAll("*")].filter((n) => effective(n)).map(name),
      reachable,
      depth: (() => {
        let d = 0;
        for (let n = dialog; n && n !== container && n !== document.body; n = n.parentElement) d += 1;
        return d;
      })(),
    };
  }, id);

const leftovers = (page) => page.evaluate(() => [...document.querySelectorAll("[inert]")].map((n) => window.__label(n)));

async function inertSection(E, browser, running) {
  for (const shape of ["template", "synthetic", "outside"]) {
    const open = await openBoth(browser, running, { variant: "mac" });
    try {
      await bothPages(open, async (kind, page) => {
        await resetPage(open, kind);
        await page.evaluate(reshape, shape);
      });
      for (const dialog of ["settings", "code", "image"]) {
        const seen = await bothPages(open, async (kind, page) => {
          await resetPage(open, kind);
          await openByScript(page, dialog);
          const shown = await isOpen(page, DIALOGS[dialog].id);
          const report = await inertReport(page, DIALOGS[dialog].id);
          const marked = (await leftovers(page)).length;
          await page.keyboard.press("Escape");
          await sleep(300);
          return { shown, report, marked, closed: !(await isOpen(page, DIALOGS[dialog].id)), leftover: await leftovers(page) };
        });
        const label = `${shape} page, ${dialog}`;
        // The permission notice is on the current page only. Drop its nodes from the comparison,
        // and keep the count of everything else. A dialog that marks the page must mark the notice.
        const withoutBar = (value) => {
          if (Array.isArray(value)) return value.filter((item) => !(typeof item === "string" && item.includes("notif-permission-bar"))).map(withoutBar);
          if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, withoutBar(item)]));
          return value;
        };
        const freshShared = withoutBar(seen.fresh);
        const oldShared = withoutBar(seen.old);
        if (dialog !== "image" && seen.fresh.marked === seen.old.marked + 1) freshShared.marked = seen.old.marked;
        same(E, "GPA-04", `${label}: what is inert while it is open, and after`, freshShared, oldShared);
        if (dialog !== "image") check(E, "GPA-04", `${label}: the open dialog marks the permission notice inert`, seen.fresh.marked === seen.old.marked + 1, `${seen.fresh.marked} and ${seen.old.marked}`);
        const f = seen.fresh;
        if (dialog === "image") {
          // The image view traps Tab and sets no inert mark, as the old page.
          check(E, "GPA-04", `${label}: the view marks nothing inert, and closes`, f.shown && f.closed && f.marked === 0 && f.leftover.length === 0, show(f));
          continue;
        }
        const r = f.report;
        check(E, "GPA-04", `${label}: the dialog and its path stay interactive, the rest of the container is inert`, f.shown && r.dialogInert === false && r.blockedPath.length === 0 && r.insideDialogInert.length === 0 && r.reachable.length === 0, show(r));
        check(E, "GPA-04", `${label}: closing leaves nothing inert`, f.closed && f.leftover.length === 0, show(f.leftover));
        if (shape === "synthetic") check(E, "GPA-04", `${label}: the tree is nested`, r.depth >= 3, `depth ${r.depth}`);
      }
      if (shape === "template") {
        // The inert property throws, as in an engine that has none: the attribute does the work.
        const throwing = await bothPages(open, async (kind, page) => {
          await resetPage(open, kind);
          await page.evaluate(() => {
            window.__inertDescriptor = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "inert");
            Object.defineProperty(HTMLElement.prototype, "inert", {
              configurable: true,
              get() {
                return this.hasAttribute("inert");
              },
              set() {
                throw new Error("this engine has no inert");
              },
            });
          });
          const out = {};
          try {
            for (const dialog of ["settings", "code"]) {
              await openByScript(page, dialog);
              out[dialog] = { shown: await isOpen(page, DIALOGS[dialog].id), marked: (await leftovers(page)).length > 0 };
              await page.keyboard.press("Escape");
              await sleep(300);
              out[dialog].left = (await leftovers(page)).length;
            }
          } finally {
            await page.evaluate(() => {
              if (window.__inertDescriptor) Object.defineProperty(HTMLElement.prototype, "inert", window.__inertDescriptor);
              else delete HTMLElement.prototype.inert;
            });
          }
          return out;
        });
        same(E, "GPA-04", "an inert property that throws: what is marked while the dialog is open, and after", throwing.fresh, throwing.old);
        const t = throwing.fresh;
        check(E, "GPA-04", "an inert property that throws: the attribute marks the page and is lifted again", ["settings", "code"].every((name) => t[name].shown && t[name].marked && t[name].left === 0), show(t));
      }
      check(E, "GPA-04", `${shape} page: no page error on the Rust page`, open.logs.fresh.errors.length === 0, show(open.logs.fresh.errors));
    } finally {
      await open.close();
    }
  }
}

// ---- GPA-05: the backdrop ------------------------------------------------------------------------

async function backdropSection(E, browser, running) {
  const open = await openBoth(browser, running, { variant: "mac" });
  try {
    for (const dialog of ["settings", "code", "image"]) {
      const seen = await bothPages(open, async (kind, page) => {
        await resetPage(open, kind);
        const opened = await openDialog(page, dialog);
        // A click inside the dialog, on its own heading or picture, does not close it.
        const inner = { settings: "#settings-title", code: "#code-paste-title", image: "#modal-image" }[dialog];
        await page.click(inner);
        await sleep(250);
        const afterInner = await isOpen(page, DIALOGS[dialog].id);
        await page.mouse.click(4, 4);
        await sleep(350);
        const afterBackdrop = await isOpen(page, DIALOGS[dialog].id);
        const again = await openDialog(page, dialog);
        await page.mouse.click(4, 4);
        await sleep(350);
        const afterSecond = await isOpen(page, DIALOGS[dialog].id);
        await closeAll(page);
        return { opened, afterInner, afterBackdrop, again, afterSecond };
      });
      const label = `${dialog}`;
      same(E, "GPA-05", `${label}: inside stays, the backdrop closes, and again`, seen.fresh, seen.old);
      const f = seen.fresh;
      check(E, "GPA-05", `${label}: a click inside keeps it open and a click on the backdrop closes it, twice`, f.opened && f.afterInner && !f.afterBackdrop && f.again && !f.afterSecond, show(f));
    }
    check(E, "GPA-05", "no page error on the Rust page", open.logs.fresh.errors.length === 0, show(open.logs.fresh.errors));
  } finally {
    await open.close();
  }
}

// ---- GPA-06: the image view is wired without an inline handler ---------------------------------

async function markupSection(E, browser, running) {
  const open = await openBoth(browser, running, { variant: "mac" });
  try {
    const seen = await bothPages(open, async (kind, page) => {
      await resetPage(open, kind);
      return page.evaluate(() => {
        const inline = [];
        for (const el of document.querySelectorAll("*")) {
          for (const attribute of el.attributes) if (/^on[a-z]+$/.test(attribute.name)) inline.push(`${el.tagName.toLowerCase()}[${attribute.name}]`);
        }
        const modal = document.getElementById("image-modal");
        const buttons = [...modal.querySelectorAll(".image-modal-close")];
        return {
          inline,
          role: modal.getAttribute("role"),
          modal: modal.getAttribute("aria-modal"),
          buttons: buttons.map((b) => ({ tag: b.tagName.toLowerCase(), type: b.getAttribute("type"), label: b.getAttribute("aria-label"), text: b.textContent.trim() })),
        };
      });
    });
    same(E, "GPA-06", "the image view and the handlers on the page", seen.fresh, seen.old);
    const f = seen.fresh;
    check(E, "GPA-06", "no element of the page has an inline event handler", f.inline.length === 0, show(f.inline));
    check(E, "GPA-06", "the close button is one labelled button inside the dialog", f.buttons.length === 1 && f.buttons[0].tag === "button" && f.buttons[0].type === "button" && Boolean(f.buttons[0].label) && f.role === "dialog" && f.modal === "true", show(f));
    // The listeners are wired once: after three openings one click on the cross and one Escape each close it once.
    const wired = await bothPages(open, async (kind, page) => {
      await resetPage(open, kind);
      const log = [];
      for (let round = 0; round < 3; round += 1) await openByScript(page, "image");
      await page.click("#image-modal .image-modal-close");
      await sleep(300);
      log.push(await isOpen(page, "image-modal"));
      await openByScript(page, "image");
      await page.keyboard.press("Escape");
      await sleep(300);
      log.push(await isOpen(page, "image-modal"));
      return { log, keys: await page.evaluate(() => window.__seen.filter((entry) => entry.key === "Escape").length) };
    });
    same(E, "GPA-06", "three openings, then one click on the cross, then one Escape", wired.fresh, wired.old);
    check(E, "GPA-06", "each close path closes the view once", wired.fresh.log.every((open) => open === false), show(wired.fresh));
    check(E, "GPA-06", "no page error on the Rust page", open.logs.fresh.errors.length === 0, show(open.logs.fresh.errors));
  } finally {
    await open.close();
  }

  // A page whose view has no close button: the backdrop is wired all the same
  // (`test_init_without_a_close_button_still_wires_the_backdrop`).
  const bare = await openBoth(browser, running, {
    variant: "mac",
    html: (text) => text.replace(/<button\s+class="image-modal-close"[\s\S]*?<\/button>/, ""),
  });
  try {
    const closed = await bothPages(bare, async (kind, page) => {
      await resetPage(bare, kind);
      const buttons = await page.evaluate(() => document.querySelectorAll("#image-modal .image-modal-close").length);
      await openByScript(page, "image");
      const before = await isOpen(page, "image-modal");
      await page.click("#image-modal", { position: { x: 4, y: 4 } });
      await sleep(300);
      return { buttons, before, after: await isOpen(page, "image-modal") };
    });
    same(E, "GPA-06", "no close button: the backdrop still closes the view", closed.fresh, closed.old);
    check(E, "GPA-06", "no close button: a click on the backdrop closes the view", closed.fresh.buttons === 0 && closed.fresh.before && !closed.fresh.after, show(closed.fresh));
    check(E, "GPA-06", "no close button: no page error on the Rust page", bare.logs.fresh.errors.length === 0, show(bare.logs.fresh.errors));
  } finally {
    await bare.close();
  }
}

// ---- GPA-07: Tab stays in a dialog and skips what is hidden --------------------------------------

async function trapSection(E, browser, running) {
  const open = await openBoth(browser, running, { variant: "mac" });
  try {
    for (const dialog of ["settings", "code", "image"]) {
      const seen = await bothPages(open, async (kind, page) => {
        await resetPage(open, kind);
        await openDialog(page, dialog);
        // Controls that nobody can reach: they must never get the focus.
        await page.evaluate((id) => {
          const panel = document.getElementById(id);
          const gone = document.createElement("button");
          gone.id = "gpa-ghost";
          gone.style.display = "none";
          gone.textContent = "ghost";
          const hidden = document.createElement("div");
          hidden.style.display = "none";
          hidden.innerHTML = '<button id="gpa-ghost-inner">ghost</button>';
          panel.querySelector("button").before(gone, hidden);
        }, DIALOGS[dialog].id);
        const total = await page.evaluate(
          ({ id, selector }) => [...document.getElementById(id).querySelectorAll(selector)].filter((el) => el.offsetParent !== null).length,
          { id: DIALOGS[dialog].id, selector: FOCUSABLE },
        );
        const look = () =>
          page.evaluate((id) => ({ label: window.__label(document.activeElement), inside: document.getElementById(id).contains(document.activeElement) }), DIALOGS[dialog].id);
        const forward = [];
        const outside = [];
        for (let step = 0; step < total + 3; step += 1) {
          await page.keyboard.press("Tab");
          const at = await look();
          forward.push(at.label);
          if (!at.inside) outside.push(`${step}:${at.label}`);
        }
        const backward = [];
        for (let step = 0; step < total + 3; step += 1) {
          await page.keyboard.press("Shift+Tab");
          const at = await look();
          backward.push(at.label);
          if (!at.inside) outside.push(`-${step}:${at.label}`);
        }
        const inside = outside.length === 0;
        await page.evaluate(() => {
          document.getElementById("gpa-ghost")?.remove();
          document.getElementById("gpa-ghost-inner")?.parentElement.remove();
        });
        await closeAll(page);
        return { total, forward, backward, inside, outside };
      });
      same(E, "GPA-07", `${dialog}: the sequence of Tab and Shift+Tab`, seen.fresh, seen.old);
      const f = seen.fresh;
      const all = [...f.forward, ...f.backward];
      // WebKit does not move the focus to buttons and boxes with the Tab key unless the person
      // turns that on. The trap then never sees the Tab key at the true last control, and the
      // focus walks out of the dialog on the old page too. The two pages must still walk alike.
      // Chromium and Firefox move the focus to buttons and boxes, so the trap holds in them.
      const stays = E === "webkit" ? true : f.inside;
      check(E, "GPA-07", `${dialog}: the focus never leaves the dialog${E === "webkit" ? " (not in WebKit)" : ""} and never reaches a hidden control`, stays && !all.some((label) => label && label.startsWith("#gpa-ghost")) && new Set(f.forward).size >= Math.min(2, f.total), show({ total: f.total, outside: f.outside, forward: f.forward }));
    }
    check(E, "GPA-07", "no page error on the Rust page", open.logs.fresh.errors.length === 0, show(open.logs.fresh.errors));
  } finally {
    await open.close();
  }
}

// ---- GPA-08: the help sheet -----------------------------------------------------------------------

const helpOpen = (page) => page.evaluate((id) => document.getElementById(id) !== null, OVERLAY);

async function helpSection(E, browser, running) {
  const open = await openBoth(browser, running, { variant: "mac" });
  try {
    // The question mark is taken in the capture phase: a handler of the button that has the focus,
    // and stops the event, does not keep the sheet from opening. The platform key plus slash is
    // taken by the handler of the page in the bubble phase, so there the same handler does keep it.
    const capture = await bothPages(open, async (kind, page) => {
      await resetPage(open, kind);
      const probe = async (focus, combo) => {
        await page.evaluate((focus) => {
          const target = document.querySelector(focus);
          window.__stopper = (event) => event.stopPropagation();
          target.addEventListener("keydown", window.__stopper);
          window.__stopped = target;
          target.focus();
        }, focus);
        await page.keyboard.press(combo);
        await sleep(250);
        const opened = await helpOpen(page);
        if (opened) {
          await page.keyboard.press("Escape");
          await sleep(250);
        }
        await page.evaluate(() => window.__stopped.removeEventListener("keydown", window.__stopper));
        return { opened, closed: !(await helpOpen(page)) };
      };
      return {
        questionMarkOnAButton: await probe(".theme-toggle-btn", "?"),
        slashInTheBox: await probe("#feedback-text", "Meta+/"),
        slashOnAButton: await probe(".theme-toggle-btn", "Meta+/"),
      };
    });
    same(E, "GPA-08", "a handler that stops the key at the target: ? and the platform key plus slash", capture.fresh, capture.old);
    check(E, "GPA-08", "? opens the sheet in the capture phase although the button stops the event", capture.fresh.questionMarkOnAButton.opened && capture.fresh.questionMarkOnAButton.closed, show(capture.fresh));

    // The old page falls back to a plain `focus()` when `focus({ preventScroll })` throws.
    const fallback = await bothPages(open, async (kind, page) => {
      await resetPage(open, kind);
      await page.evaluate(() => {
        window.__focus = HTMLElement.prototype.focus;
        HTMLElement.prototype.focus = function (options) {
          if (options !== undefined) throw new TypeError("this engine takes no options");
          return window.__focus.call(this);
        };
        document.querySelector(".theme-toggle-btn").focus();
      });
      await page.keyboard.press("?");
      await sleep(300);
      const state = await page.evaluate((id) => {
        const overlay = document.getElementById(id);
        return { open: overlay !== null, onCard: document.activeElement && document.activeElement.classList.contains("aiia-kshelp-card") };
      }, OVERLAY);
      await page.keyboard.press("Escape");
      await sleep(250);
      const back = await activeLabel(page);
      await page.evaluate(() => {
        HTMLElement.prototype.focus = window.__focus;
      });
      return { state, back };
    });
    same(E, "GPA-08", "the sheet takes the focus when the engine refuses the scroll option", fallback.fresh, fallback.old);
    check(E, "GPA-08", "the card has the focus although focus({ preventScroll }) throws", fallback.fresh.state.open && fallback.fresh.state.onCard, show(fallback.fresh));

    // A second opening notes its own opener. A Tab after the sheet is closed is not held back.
    const second = await bothPages(open, async (kind, page, _rec, shared) => {
      await resetPage(open, kind);
      const consoleBefore = shared.logs[kind].console.length;
      const openerA = await page.evaluate(() => {
        document.querySelector(".theme-toggle-btn").focus();
        return window.__label(document.activeElement);
      });
      await page.keyboard.press("?");
      await sleep(250);
      await page.keyboard.press("Escape");
      await sleep(250);
      const first = await activeLabel(page);
      const openerB = await page.evaluate(() => {
        document.getElementById("settings-btn").focus();
        return window.__label(document.activeElement);
      });
      await page.keyboard.press("?");
      await sleep(250);
      await page.keyboard.press("Escape");
      await sleep(250);
      const next = await activeLabel(page);
      await page.keyboard.press("Tab");
      await sleep(150);
      // The notice of the current page is the next stop after the gear. The old page has no
      // such stop, so the walk continues until the focus is on a control both pages have.
      for (let n = 0; n < 4; n += 1) {
        const onBar = await page.evaluate(() => Boolean(document.activeElement && document.activeElement.closest("#notif-permission-bar")));
        if (!onBar) break;
        await page.keyboard.press("Tab");
        await sleep(150);
      }
      const tabbed = await activeLabel(page);
      const printed = shared.logs[kind].console.slice(consoleBefore).filter((entry) => entry.type !== "error" && entry.type !== "debug" && !entry.text.startsWith("[aiia]")).map((entry) => `${entry.type}:${entry.text.slice(0, 60)}`);
      return { openerA, first, openerB, next, tabbed, printed };
    });
    // The platform key and slash while the sheet is open does nothing: one sheet stays, and Escape
    // closes it and gives the focus back to the opener of the first opening.
    const again = await bothPages(open, async (kind, page) => {
      await resetPage(open, kind);
      const opener = await page.evaluate(() => {
        document.querySelector(".theme-toggle-btn").focus();
        return window.__label(document.activeElement);
      });
      await page.keyboard.press("?");
      await sleep(250);
      await page.keyboard.press("Meta+/");
      await sleep(250);
      const count = () => page.evaluate((id) => document.querySelectorAll(`#${id}`).length, OVERLAY);
      const during = { count: await count(), onCard: await page.evaluate(() => document.activeElement.classList.contains("aiia-kshelp-card")) };
      await page.keyboard.press("Escape");
      await sleep(250);
      const after = { count: await count(), inert: await page.evaluate(() => document.querySelectorAll(".container [inert]").length) };
      return { opener, during, after, back: await activeLabel(page) };
    });
    same(E, "GPA-08", "the platform key and slash while the sheet is open", again.fresh, again.old);
    const a = again.fresh;
    check(E, "GPA-08", "a second opener while the sheet is open leaves one sheet, and Escape closes it and gives the focus back", a.during.count === 1 && a.during.onCard && a.after.count === 0 && a.after.inert === 0 && a.back === a.opener, show(a));

    same(E, "GPA-08", "two openers in a row, a Tab after the sheet, and what the console got", second.fresh, second.old);
    const s = second.fresh;
    check(E, "GPA-08", "each opening gives the focus back to its own opener", s.first === s.openerA && s.next === s.openerB && s.openerA !== s.openerB, show(s));
    check(E, "GPA-08", "a Tab after the sheet moves the focus on", s.tabbed !== s.next && s.tabbed !== null, show(s));
    check(E, "GPA-08", "the shortcut prints nothing to the console", s.printed.length === 0, show(s.printed));
    check(E, "GPA-08", "no page error on the Rust page", open.logs.fresh.errors.length === 0, show(open.logs.fresh.errors));
  } finally {
    await open.close();
  }
}

// ---- main -------------------------------------------------------------------------------------

const SECTIONS = {
  keys: keysSection,
  ime: imeSection,
  focus: focusSection,
  inert: inertSection,
  backdrop: backdropSection,
  markup: markupSection,
  trap: trapSection,
  help: helpSection,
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
          try {
            await run(engine, browser, running);
          } catch (error) {
            const first = String((error && error.stack) || error).split("\n").slice(0, 3).join(" | ");
            check(engine, `GPA-${name}`, `the section ${name} ran to its end`, false, first);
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
