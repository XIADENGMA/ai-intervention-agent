#!/usr/bin/env node
// Browser checks of row K-05: the Tab order and the accessibility attributes of the whole page.
// The old page comes from the Python oracle and the Rust page from the Rust server, which serves
// its own shell, with the scripts that the real page keeps (Prism among them). The two servers
// get the same tasks. For the waiting page, one task, three tasks and the open settings dialog,
// each page is walked with the Tab key from its start. Each
// stop records the element (tag, id, type, tabindex), its role, its accessible name, its `aria-*`
// attributes and whether it is disabled. The walks of the two pages must be equal. A second view
// lists every element of the page that has a role or an `aria-*` attribute, and the two lists
// must be equal too.
//
// The accessible name follows the usual order: `aria-labelledby`, `aria-label`, the label of a
// form control, `alt`, the visible text without the parts that are `aria-hidden`, then `title` and
// `placeholder`. Digits in a name are kept, so a countdown that differs shows as a difference.
//
// Usage:
//   node tools/browser/s13_a11y.mjs [--engine chromium|webkit|chromium,webkit] [--only a,b] [--work DIR]
//
// `--work` names the folder for the state of the oracle and defaults to `AIIA_BROWSER_WORK`, which
// `run-all.sh` sets. The scenarios are waiting, one, three and dialog.
// Prerequisites are in `tools/ui-dev/README.md`.

import fs from "node:fs";
import path from "node:path";
import { isDeepStrictEqual } from "node:util";

import { loadPlaywright, openPage, skipWithoutOracle, sleep, startOracle, startRust } from "../ui-dev/lib.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : fallback;
};
const engines = option("--engine", "chromium,webkit").split(",");
const only = option("--only", "").split(",").filter(Boolean);
const WORK = option("--work", process.env.AIIA_BROWSER_WORK || "/private/tmp/aiia-ui-s13-a11y");

const results = [];
const check = (engine, row, name, pass, detail = "") => {
  results.push({ engine, row, name, pass: Boolean(pass), detail });
  console.log(`[${engine}] ${row} ${pass ? "pass" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
};

const show = (value) => JSON.stringify(value);

async function waitFor(read, { timeoutMs = 15000, stepMs = 50 } = {}) {
  const until = Date.now() + timeoutMs;
  for (;;) {
    const value = await read();
    if (value) return value;
    if (Date.now() > until) return null;
    await sleep(stepMs);
  }
}

// Runs in the page. `describe` is the record of one element, `ariaMap` the list of the elements
// that carry a role or an `aria-*` attribute, `focusables` the elements that the Tab key can reach.
function readerScript() {
  const text = (node) => {
    let out = "";
    for (const child of node.childNodes) {
      if (child.nodeType === 3) out += child.data;
      else if (child.nodeType === 1) {
        if (child.getAttribute("aria-hidden") === "true" || child.hidden) continue;
        if (child.tagName === "SVG" || child.tagName === "svg" || child.tagName === "STYLE" || child.tagName === "SCRIPT") continue;
        out += ` ${text(child)} `;
      }
    }
    return out.replace(/\s+/g, " ").trim();
  };
  const implicitRole = (el) => {
    const tag = el.tagName.toLowerCase();
    if (tag === "a") return el.hasAttribute("href") ? "link" : null;
    if (tag === "button") return "button";
    if (tag === "select") return "combobox";
    if (tag === "textarea") return "textbox";
    if (tag === "summary") return "button";
    if (tag === "input") {
      const type = (el.getAttribute("type") || "text").toLowerCase();
      if (["button", "submit", "reset", "image"].includes(type)) return "button";
      if (type === "checkbox") return "checkbox";
      if (type === "radio") return "radio";
      if (type === "range") return "slider";
      if (type === "number") return "spinbutton";
      if (type === "file") return "file";
      return "textbox";
    }
    return null;
  };
  const nameOf = (el) => {
    const by = el.getAttribute("aria-labelledby");
    if (by) {
      const named = by
        .split(/\s+/)
        .map((id) => document.getElementById(id))
        .filter(Boolean)
        .map(text)
        .join(" ");
      if (named) return named;
    }
    const label = el.getAttribute("aria-label");
    if (label && label.trim()) return label.trim();
    if (el.labels && el.labels.length) return [...el.labels].map(text).join(" ");
    const alt = el.getAttribute("alt");
    if (alt) return alt;
    if (el.tagName === "INPUT" && ["button", "submit", "reset"].includes(el.type)) return el.value;
    const content = text(el);
    if (content) return content;
    return el.getAttribute("title") || el.getAttribute("placeholder") || "";
  };
  const ariaOf = (el) => {
    const out = {};
    for (const attribute of [...el.attributes].sort((a, b) => (a.name < b.name ? -1 : 1))) {
      if (attribute.name.startsWith("aria-")) out[attribute.name] = attribute.value;
    }
    return out;
  };
  // The name of a task tab ends with the seconds that are left, and the two pages load at two
  // moments, so the number is taken out. Its place in the name stays. Firefox gives a scroller a
  // Tab stop, and the name of a scroller is its text, which holds the address of the page (the
  // settings dialog prints it). The two servers have two ports, so the address is written as HOST.
  const describe = (el) => {
    const role = el.getAttribute("role") || implicitRole(el);
    const name = nameOf(el).replace(/127\.0\.0\.1:\d+/g, "HOST");
    return {
      tag: el.tagName.toLowerCase(),
      id: el.id || null,
      type: el.getAttribute("type"),
      tabindex: el.getAttribute("tabindex"),
      role,
      name: role === "tab" ? name.replace(/\s\d+$/, " <seconds>") : name,
      aria: ariaOf(el),
      disabled: el.disabled === true || el.getAttribute("aria-disabled") === "true",
      bar: el.id === "notif-permission-bar" || el.closest("#notif-permission-bar") !== null,
    };
  };
  const everything = () => [...document.querySelectorAll("*")];
  window.__a11y = {
    // The state of the focus now: the element, or `null` when the focus is on the page itself.
    active: () => {
      const el = document.activeElement;
      if (!el || el === document.body || el === document.documentElement) return null;
      return { ...describe(el), at: everything().indexOf(el) };
    },
    ariaMap: () =>
      everything()
        .filter((el) => el.hasAttribute("role") || [...el.attributes].some((attribute) => attribute.name.startsWith("aria-")))
        .map((el) => ({ tag: el.tagName.toLowerCase(), id: el.id || null, role: el.getAttribute("role"), aria: ariaOf(el), bar: el.id === "notif-permission-bar" || el.closest("#notif-permission-bar") !== null })),
    focusables: () =>
      everything()
        .filter((el) => {
          if (el.disabled || el.hidden || el.closest("[inert]")) return false;
          const tabindex = el.getAttribute("tabindex");
          const natural = el.matches("a[href], button, input:not([type=hidden]), select, textarea, summary, [contenteditable=true]");
          if (!natural && (tabindex === null || Number(tabindex) < 0)) return false;
          if (natural && tabindex !== null && Number(tabindex) < 0) return false;
          const style = getComputedStyle(el);
          return style.visibility !== "hidden" && style.display !== "none" && el.getClientRects().length > 0;
        })
        .map(describe),
  };
}

// Press `key` from the start of the page until the focus comes back to an element that it visited,
// or leaves the page, and keep what each stop was. `limit` ends a walk that never closes.
// WebKit on macOS follows the setting of Safari that Tab visits form controls only, so links and
// buttons need Option plus Tab there.
const tabKey = (engine) => (engine === "webkit" && process.platform === "darwin" ? "Alt+Tab" : "Tab");
async function walk(page, key, limit = 150) {
  await page.evaluate(() => document.activeElement && document.activeElement !== document.body && document.activeElement.blur());
  const stops = [];
  const seen = new Set();
  let ended = "limit";
  for (let step = 0; step < limit; step += 1) {
    await page.keyboard.press(key);
    const stop = await page.evaluate(() => window.__a11y.active());
    if (!stop) {
      ended = "left the page";
      break;
    }
    if (seen.has(stop.at)) {
      ended = "came back";
      break;
    }
    seen.add(stop.at);
    delete stop.at;
    stops.push(stop);
  }
  return { stops, ended };
}

const differences = (left, right) => {
  const at = left.findIndex((item, index) => !isDeepStrictEqual(item, right[index]));
  const index = at >= 0 ? at : left.length === right.length ? -1 : Math.min(left.length, right.length);
  return index < 0 ? "" : `first difference at ${index}: old ${show(left[index])} rust ${show(right[index])}`;
};

const SCENARIOS = {
  waiting: { label: "the waiting page", tasks: 0 },
  one: { label: "one task", tasks: 1 },
  three: { label: "three tasks", tasks: 3 },
  dialog: { label: "the open settings dialog", tasks: 1, dialog: true },
};

const PROMPT = "# Question\n\nA [link](https://example.com/page) and `code`.\n\n```js\nconst a = 1;\n```\n\nPick one.";

async function main() {
  const playwright = loadPlaywright();
  fs.mkdirSync(WORK, { recursive: true });
  const servers = { old: await startOracle({ work: path.join(WORK, "oracle"), prompt: "# Hello", options: "A|||B" }) };
  try {
    servers.rust = await startRust({ work: path.join(WORK, "rust"), prompt: "# Hello", options: "A|||B" });
  } catch (error) {
    servers.old.stop();
    throw error;
  }
  const make = async (kind, prefix, count) => {
    for (let index = 1; index <= count; index += 1) {
      const response = await fetch(`${servers[kind].base}/api/tasks`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          task_id: `${prefix}-${index}`,
          prompt: PROMPT,
          predefined_options: ["Option A", "Option B"],
          predefined_options_defaults: [false, false],
          auto_resubmit_timeout: 600,
        }),
      });
      if (response.status !== 200 && response.status !== 201) throw new Error(`${kind}: creating task ${index} gave ${response.status}`);
    }
  };
  // Answer every open task, so that the next scenario starts from an empty board.
  const clear = async (kind) => {
    for (let round = 0; round < 4; round += 1) {
      const listed = await fetch(`${servers[kind].base}/api/tasks`).then((response) => response.json());
      const open = (listed.tasks ?? []).filter((task) => task.status !== "completed");
      if (!open.length) return;
      for (const task of open) {
        const form = new FormData();
        form.set("feedback_text", "answered from outside");
        form.set("selected_options", "[]");
        await fetch(`${servers[kind].base}/api/tasks/${encodeURIComponent(task.task_id)}/submit`, { method: "POST", body: form });
      }
      await sleep(300);
    }
  };

  try {
    for (const engine of engines) {
      const browser = await playwright[engine].launch();
      try {
        for (const [name, scenario] of Object.entries(SCENARIOS)) {
          if (only.length && !only.includes(name)) continue;
          const seen = {};
          const logs = {};
          try {
            for (const kind of ["old", "rust"]) {
              await clear(kind);
              await make(kind, `a11y-${engine}-${name}`, scenario.tasks);
              const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: "en-US", serviceWorkers: "block" });
              await context.addInitScript(readerScript);
              try {
                const opened = await openPage(context, `${servers[kind].base}/`, { waitStarted: kind === "rust" });
                const { page } = opened;
                logs[kind] = opened.logs;
                if (scenario.tasks > 0) {
                  const drawn = await waitFor(() => page.evaluate((count) => document.querySelectorAll("#task-tabs .task-tab:not(.task-tab-exit)").length === count, scenario.tasks));
                  if (!drawn) throw new Error(`${kind}: the ${scenario.tasks} tabs did not appear`);
                } else {
                  const waiting = await waitFor(() => page.evaluate(() => getComputedStyle(document.getElementById("no-content-container")).display === "flex"));
                  if (!waiting) throw new Error(`${kind}: the waiting card did not appear`);
                }
                await sleep(1800);
                if (scenario.dialog) {
                  await page.click("#settings-btn");
                  await sleep(900);
                }
                seen[kind] = {
                  walk: await walk(page, tabKey(engine)),
                  focusables: await page.evaluate(() => window.__a11y.focusables()),
                  ariaMap: await page.evaluate(() => window.__a11y.ariaMap()),
                };
              } finally {
                await context.close();
              }
            }
          } catch (error) {
            check(engine, "K-05", `${scenario.label}: the walk ran on both pages`, false, String(error.stack || error).split("\n").slice(0, 3).join(" | "));
            continue;
          }
          if (process.env.AIIA_DUMP) fs.writeFileSync(`${WORK}/dump-${engine}-${name}.json`, JSON.stringify(seen, null, 2));
          const { old, rust } = seen;
          // The permission notice is on the current page only. Its stops and its aria nodes are
          // not on the old page, so the comparison keeps the shared controls. The notice itself
          // still has to be reachable when it is shown.
          const shared = (items) => items.filter((item) => !item.bar).map(({ bar, ...rest }) => rest);
          const rustBar = rust.focusables.some((item) => item.bar);
          check(engine, "K-05", `${scenario.label}: the Tab walk visits the same elements in the same order, with the same role, name and aria-* (${old.walk.stops.length} stops)`, isDeepStrictEqual(shared(old.walk.stops), shared(rust.walk.stops)), differences(shared(old.walk.stops), shared(rust.walk.stops)));
          check(engine, "K-05", `${scenario.label}: both walks end the same way (${old.walk.ended})`, old.walk.ended === rust.walk.ended, `old ${old.walk.ended}, rust ${rust.walk.ended}`);
          check(engine, "K-05", `${scenario.label}: the walk reaches the controls (at least 3 stops)`, old.walk.stops.length >= 3 && rust.walk.stops.length >= 3, `old ${old.walk.stops.length}, rust ${rust.walk.stops.length}`);
          check(engine, "K-05", `${scenario.label}: the elements that can take focus are the same, in the order of the page (${old.focusables.length})`, isDeepStrictEqual(shared(old.focusables), shared(rust.focusables)), differences(shared(old.focusables), shared(rust.focusables)));
          check(engine, "K-05", `${scenario.label}: every element with a role or an aria-* attribute is the same (${old.ariaMap.length})`, isDeepStrictEqual(shared(old.ariaMap), shared(rust.ariaMap)), differences(shared(old.ariaMap), shared(rust.ariaMap)));
          if (!scenario.dialog) check(engine, "K-05", `${scenario.label}: the permission notice is a Tab stop when it is shown`, rustBar === rust.walk.stops.some((stop) => stop.bar), JSON.stringify({ focusable: rustBar, walked: rust.walk.stops.some((stop) => stop.bar) }));
          const noise = [...logs.rust.errors, ...logs.rust.console.filter((entry) => entry.type === "error" && !/Failed to load resource/.test(entry.text)).map((entry) => entry.text)];
          check(engine, "K-05", `${scenario.label}: the Rust page printed no error while it was walked`, noise.length === 0, show(noise));
        }
      } finally {
        await browser.close();
      }
    }
  } finally {
    servers.old.stop();
    servers.rust.stop();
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
