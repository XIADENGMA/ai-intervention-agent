// The screenshot and DOM matrix of the old page and the Rust page (rows K-01, K-02, K-03, K-05 and
// A-02 of docs/rust-rewrite/frontend/parity-checklist.md).
//
// A cell is one engine, one viewport, one theme, one language and one state. For each cell the same
// steps run against the Python oracle (the old page) and the Rust server (the new page, with
// AIIA_WASM_UI=1), and the two are compared on:
//   dom   the tree of tags, ids, classes, role, aria-*, hidden, data-* and text (A-02, K-05), and
//         the Tab order;
//   shot  the picture of the viewport (and of the whole page for the long states). At most 0.1
//         percent of the pixels may differ by more than 48 in any channel (K-01);
//   log   console errors, warnings and page errors of the new page (K-02).
//
// The states: waiting, task, tabs, composer, settings, help, viewer, toast, closed. See
// k_matrix/states.mjs for what each one does and how it is made steady.
//
// Usage: node tools/browser/k_matrix.mjs [options]
//   --engine chromium|webkit|firefox   default: chromium and webkit
//   --only a,b                 states by name; `perf` runs the K-03 measure (Chromium only)
//   --lang en|zh-CN|zh-TW      default: all three
//   --theme light|dark         default: both
//   --viewport desktop|phone   default: both
//   --out DIR                  pictures and reports of failed cells (default $AIIA_BROWSER_WORK, else
//                              /private/tmp/aiia-parity-b)
//   --keep-all                 write the pictures of passing cells too
//   --retries N                run a failing cell again up to N times (default 2)
//   --control                  a negative control: the new page gets a class on `body` and an 8 px
//                              border, so every cell must fail on dom and on shot
// Without --only the nine states run, and then the K-03 measure if Chromium is among the engines.
// Environment: AIIA_ORACLE_PYTHON, AIIA_RUST_BINARY or CARGO_TARGET_DIR, PLAYWRIGHT_DIR.
// Exit code: 1 when a cell fails.

import fs from "node:fs";
import path from "node:path";
import { loadPlaywright, skipWithoutOracle } from "../ui-dev/lib.mjs";
import { diffSnapshots, pageSnapshot } from "./k_matrix/dom.mjs";
import { DEFAULT_ENGINES, ENGINES, LANGS, THEMES, VIEWPORTS, logLines, newContext, openSide, settle, startPair, steadyShot } from "./k_matrix/harness.mjs";
import { comparePixels, decodePng, diffPicture, failsRule } from "./k_matrix/png.mjs";
import { formatPerf, measure } from "./k_matrix/perf.mjs";
import { STATES, writeSkills } from "./k_matrix/states.mjs";

// The Python oracle is the backend of this script or its reference. Without it the script says so
// and exits with status 0.
skipWithoutOracle();

// ---- the command line ------------------------------------------------------------------------

const DEFAULT_OUT = "/private/tmp/aiia-parity-b";

function parseArgs(argv) {
  const options = { engine: DEFAULT_ENGINES, only: null, lang: LANGS, theme: THEMES, viewport: Object.keys(VIEWPORTS), out: process.env.AIIA_BROWSER_WORK || DEFAULT_OUT, keepAll: false, retries: 2, control: false };
  const pick = (name, value, allowed) => {
    const list = value.split(",");
    for (const item of list) if (!allowed.includes(item)) throw new Error(`--${name} ${item}: expected one of ${allowed.join(", ")}`);
    return list;
  };
  for (let at = 0; at < argv.length; at += 1) {
    const flag = argv[at];
    const value = () => {
      at += 1;
      if (at >= argv.length) throw new Error(`${flag} needs a value`);
      return argv[at];
    };
    if (flag === "--engine") options.engine = pick("engine", value(), ENGINES);
    else if (flag === "--only") options.only = pick("only", value(), [...STATES.map((state) => state.id), "perf"]);
    else if (flag === "--lang") options.lang = pick("lang", value(), LANGS);
    else if (flag === "--theme") options.theme = pick("theme", value(), THEMES);
    else if (flag === "--viewport") options.viewport = pick("viewport", value(), Object.keys(VIEWPORTS));
    else if (flag === "--out") options.out = value();
    else if (flag === "--keep-all") options.keepAll = true;
    else if (flag === "--control") options.control = true;
    else if (flag === "--retries") options.retries = Number(value());
    else throw new Error(`unknown option ${flag}`);
  }
  return options;
}

// ---- one side of a cell ----------------------------------------------------------------------

const errorText = (error) => String(error && error.stack ? error.stack.split("\n").slice(0, 3).join(" | ") : error);

// Press Tab through the page from its start and keep what had focus. The walk ends when focus comes
// back to the first element or leaves the document twice.
async function tabWalk(page, limit = 70) {
  await page.evaluate(() => {
    if (document.activeElement && document.activeElement !== document.body) document.activeElement.blur();
    window.scrollTo(0, 0);
  });
  const seen = [];
  let outside = 0;
  for (let step = 0; step < limit; step += 1) {
    await page.keyboard.press("Tab");
    const stop = await page.evaluate(() => {
      const el = document.activeElement;
      if (!el || el === document.body || el === document.documentElement) return "outside";
      const aria = [...el.attributes]
        .filter((attribute) => attribute.name.startsWith("aria-"))
        .map((attribute) => `${attribute.name}=${attribute.value}`)
        .sort()
        .join(",");
      return `${el.localName}${el.id ? `#${el.id}` : ""}${[...el.classList].sort().map((name) => `.${name}`).join("")} {${aria}}`;
    });
    if (stop === "outside") {
      outside += 1;
      seen.push(stop);
      if (outside >= 2) break;
      continue;
    }
    if (seen.length > 0 && stop === seen[0]) break;
    seen.push(stop);
  }
  return seen;
}

// A difference that is there on purpose, for the new page only.
async function injectControl(page) {
  await page.addStyleTag({ content: "body { border-top: 8px solid #c0392b !important; }" });
  await page.evaluate(() => document.body.classList.add("k-control"));
}

async function runSide({ browser, engine, viewport, theme, lang, state, pair, kind, control }) {
  const context = await newContext(browser, { viewport, theme });
  let side = { kind, views: [], tabs: {}, notes: [], error: null, logs: { console: [], errors: [], failed: [], http: [] } };
  try {
    if (state.prepare) await state.prepare(context, { kind });
    const opened = await openSide({ context, server: pair[kind], kind });
    side = Object.assign(opened, { tabs: {}, error: null });
    if (control && kind === "new") await injectControl(side.page);
    const cell = {
      page: side.page,
      kind,
      engine,
      viewport,
      theme,
      lang,
      note: (text) => side.notes.push(text),
      settle: () => settle(side),
      async shot(name, { full = false, clip } = {}) {
        const taken = await steadyShot(side.page, { clip });
        const dom = await side.page.evaluate(pageSnapshot);
        side.views.push({ name, png: taken.png, unstable: taken.unstable, dom });
        if (full) {
          const whole = await steadyShot(side.page, { full: true });
          side.views.push({ name: `${name} (full page)`, png: whole.png, unstable: whole.unstable, dom: null });
        }
      },
      async tabWalk(name) {
        side.tabs[name] = await tabWalk(side.page);
        side.notes.push(`tab walk ${name}: ${side.tabs[name].length} stops`);
      },
    };
    await state.run(cell);
  } catch (error) {
    side.error = errorText(error);
  } finally {
    await context.close().catch(() => {});
  }
  return side;
}

// ---- the comparison of a cell ----------------------------------------------------------------

function compareSides(old, next, state) {
  const network = !state.stopsServer;
  const result = { failures: [], shots: [], domDiffs: [], tabDiffs: [], logs: { old: logLines(old.logs, { network }), new: logLines(next.logs, { network }) }, maxRatio: 0, marks: { old: 0, new: 0 }, ids: { old: 0, new: 0 } };
  if (old.error) result.failures.push(`old page: ${old.error}`);
  if (next.error) result.failures.push(`new page: ${next.error}`);
  const oldNames = old.views.map((view) => view.name);
  const newNames = next.views.map((view) => view.name);
  if (JSON.stringify(oldNames) !== JSON.stringify(newNames)) result.failures.push(`the pages took different pictures: old [${oldNames.join(", ")}] new [${newNames.join(", ")}]`);
  const count = Math.min(old.views.length, next.views.length);
  for (let at = 0; at < count; at += 1) {
    const left = old.views[at];
    const right = next.views[at];
    const compare = comparePixels(decodePng(left.png), decodePng(right.png));
    result.shots.push({ name: left.name, ...compare, unstable: left.unstable || right.unstable });
    if (compare.ratio > result.maxRatio) result.maxRatio = compare.ratio;
    if (left.dom && right.dom) {
      const diffs = diffSnapshots(left.dom, right.dom);
      for (const diff of diffs) result.domDiffs.push({ view: left.name, ...diff });
      result.marks.old += left.dom.marks.length;
      result.marks.new += right.dom.marks.length;
      result.ids.old = Math.max(result.ids.old, left.dom.ids.length);
      result.ids.new = Math.max(result.ids.new, right.dom.ids.length);
    }
  }
  for (const name of new Set([...Object.keys(old.tabs), ...Object.keys(next.tabs)])) {
    if (JSON.stringify(old.tabs[name]) !== JSON.stringify(next.tabs[name])) {
      result.tabDiffs.push({ name, old: old.tabs[name], new: next.tabs[name] });
    }
  }
  const failedShots = result.shots.filter((shot) => failsRule(shot));
  if (failedShots.length) result.failures.push(`shot: ${failedShots.map((shot) => `${shot.name} ${shot.sameSize ? `${(shot.ratio * 100).toFixed(2)}%` : `size ${shot.left} vs ${shot.right}`}`).join("; ")}`);
  if (result.domDiffs.length) result.failures.push(`dom: ${result.domDiffs.length} differences`);
  if (result.tabDiffs.length) result.failures.push(`tab order differs in ${result.tabDiffs.map((item) => item.name).join(", ")}`);
  if (result.logs.new.length) result.failures.push(`log: the new page logged ${result.logs.new.length} error line(s)`);
  result.unstable = result.shots.filter((shot) => shot.unstable).map((shot) => shot.name);
  return result;
}

function describeCell(cell, result) {
  const head = `${cell.engine} ${cell.viewport} ${cell.theme} ${cell.lang} ${cell.state}`;
  const ran = !result.failures.some((line) => /^(old|new) page:/.test(line));
  const dom = ran ? (result.domDiffs.length ? "dom=diff" : "dom=same") : "dom=n/a";
  const failedShot = result.shots.some((shot) => failsRule(shot)) || !ran;
  const shot = failedShot ? `shot=FAIL(${(result.maxRatio * 100).toFixed(2)}%)` : `shot=${(result.maxRatio * 100).toFixed(2)}%`;
  const log = result.logs.new.length ? `log=ERR(${result.logs.new.length})` : "log=ok";
  const tab = result.tabDiffs.length ? "tab=diff" : "tab=same";
  const extra = [result.retried ? "retried" : "", result.unstable.length ? `unstable(${result.unstable.length})` : "", ran ? "" : result.failures.filter((line) => /^(old|new) page:/.test(line)).join(" ")].filter(Boolean).join(" ");
  return `${head} ${dom} ${shot} ${log} ${tab}${extra ? ` ${extra}` : ""}`;
}

// The pictures and notes of a failed cell, for a person to look at.
function writeArtifacts(cell, old, next, result, outDir, keepAll, attempt = "") {
  const folder = path.join(outDir, "cells", `${cell.engine}-${cell.viewport}-${cell.theme}-${cell.lang}-${cell.state}${attempt}`);
  fs.mkdirSync(folder, { recursive: true });
  const safe = (name) => name.replace(/[^A-Za-z0-9]+/g, "-").replace(/^-|-$/g, "");
  old.views.forEach((view, at) => {
    const other = next.views[at];
    const shot = result.shots[at];
    const failed = !shot || failsRule(shot);
    if (!failed && !keepAll) return;
    const stem = path.join(folder, `${String(at + 1).padStart(2, "0")}-${safe(view.name)}`);
    fs.writeFileSync(`${stem}-old.png`, view.png);
    if (other) fs.writeFileSync(`${stem}-new.png`, other.png);
    if (other && failed && shot && shot.sameSize) fs.writeFileSync(`${stem}-diff.png`, diffPicture(decodePng(view.png), decodePng(other.png)));
  });
  const lines = [];
  lines.push(`failures: ${result.failures.join(" | ")}`);
  for (const diff of result.domDiffs.slice(0, 40)) lines.push(`dom [${diff.view}] ${diff.part} ${diff.path} :: ${diff.field}: ${diff.old} => ${diff.new}`);
  for (const diff of result.tabDiffs) lines.push(`tab [${diff.name}] old ${JSON.stringify(diff.old)}\n tab [${diff.name}] new ${JSON.stringify(diff.new)}`);
  lines.push(`log old: ${JSON.stringify(result.logs.old)}`);
  lines.push(`log new: ${JSON.stringify(result.logs.new)}`);
  for (const note of [...old.notes, ...next.notes]) lines.push(`note: ${note}`);
  fs.writeFileSync(path.join(folder, "notes.txt"), `${lines.join("\n")}\n`);
}

// ---- the run ---------------------------------------------------------------------------------

async function main() {
  const options = parseArgs(process.argv.slice(2));
  const wantedStates = STATES.filter((state) => !options.only || options.only.includes(state.id));
  const wantPerf = options.only ? options.only.includes("perf") : options.engine.includes("chromium");
  const playwright = loadPlaywright();
  const runId = new Date().toISOString().replace(/[:.]/g, "-");
  fs.mkdirSync(options.out, { recursive: true });
  const results = [];
  let counter = 0;

  for (const engine of options.engine) {
    if (wantedStates.length === 0) break;
    const browser = await playwright[engine].launch();
    try {
      for (const lang of options.lang) {
        for (const state of wantedStates) {
          let pair = null;
          const start = async () => {
            counter += 1;
            const work = path.join(options.out, "work", `${runId}-${counter}-${engine}-${lang}-${state.id}`);
            const started = await startPair({ work, lang });
            if (state.seed) await started.seed(state.seed);
            const mismatch = started.sameCalls();
            if (mismatch) throw new Error(`the servers got different calls: ${mismatch}`);
            if (state.skills) writeSkills([path.join(work, "oracle-home"), path.join(work, "rust-home")]);
            return started;
          };
          try {
            for (const viewport of options.viewport) {
              for (const theme of options.theme) {
                const cell = { engine, viewport, theme, lang, state: state.id };
                let result = null;
                let sides = null;
                const earlier = [];
                for (let attempt = 0; attempt <= options.retries; attempt += 1) {
                  sides = null;
                  try {
                    if (!pair || state.ownPair) {
                      if (pair) pair.stop();
                      pair = await start();
                    }
                    const [old, next] = await Promise.all(["old", "new"].map((kind) => runSide({ browser, engine, viewport, theme, lang, state, pair, kind, control: options.control })));
                    sides = { old, next };
                    result = compareSides(old, next, state);
                  } catch (error) {
                    result = { failures: [`old page: harness: ${errorText(error)}`], shots: [], domDiffs: [], tabDiffs: [], logs: { old: [], new: [] }, maxRatio: 0, marks: { old: 0, new: 0 }, ids: { old: 0, new: 0 }, unstable: [] };
                    if (pair) {
                      pair.stop();
                      pair = null;
                    }
                  }
                  if (result.failures.length === 0) {
                    result.retried = attempt > 0;
                    break;
                  }
                  earlier.push(result.failures[0].slice(0, 160));
                  // The pictures of a run that failed are kept, also when a later run passes.
                  if (sides && attempt < options.retries) writeArtifacts(cell, sides.old, sides.next, result, options.out, false, `-run${attempt + 1}`);
                  // A failing cell runs again alone: a loaded machine is a fault of the harness, not of a page.
                  if (attempt < options.retries) {
                    if (pair) {
                      pair.stop();
                      pair = null;
                    }
                  }
                }
                result.earlier = earlier;
                const line = describeCell(cell, result);
                console.log(line);
                if (result.retried) for (const reason of earlier) console.log(`    first run: ${reason}`);
                if (result.failures.length) {
                  for (const failure of result.failures) console.log(`    ${failure.slice(0, 400)}`);
                }
                if (sides && (result.failures.length || options.keepAll)) writeArtifacts(cell, sides.old, sides.next, result, options.out, options.keepAll);
                results.push({ ...cell, pass: result.failures.length === 0, retried: !!result.retried, maxRatio: result.maxRatio, failures: result.failures, domDiffs: result.domDiffs.slice(0, 40), tabDiffs: result.tabDiffs, logs: result.logs, unstable: result.unstable, marks: result.marks, ids: result.ids, notes: sides ? sides.old.notes : [], earlier, shots: result.shots.map((shot) => ({ name: shot.name, ratio: shot.ratio, sameSize: shot.sameSize })) });
              }
            }
          } finally {
            if (pair) pair.stop();
          }
        }
      }
    } finally {
      await browser.close();
    }
  }

  const perf = wantPerf ? await runPerf(playwright, options, runId) : null;
  const report = path.join(options.out, `report-${runId}.json`);
  const failed = summarize(results, perf, options.out, report);
  fs.writeFileSync(report, JSON.stringify({ options, results, perf }, null, 1));
  process.exitCode = failed > 0 ? 1 : 0;
}

async function runPerf(playwright, options, runId) {
  const browser = await playwright.chromium.launch();
  const work = path.join(options.out, "work", `${runId}-perf`);
  let pair = null;
  try {
    pair = await startPair({ work, lang: "en" });
    await pair.seed(async (api) => {
      const answer = await api("POST", "/api/tasks", { task_id: "k-perf", prompt: "## Quick check\n\nReply with a note.", predefined_options: ["Looks good", "Needs work"], auto_resubmit_timeout: 0 });
      if (answer.status !== 200) throw new Error(`seed: ${answer.status}`);
    });
    const { runs, summary } = await measure(browser, { old: pair.old.base, new: pair.new.base });
    console.log("K-03");
    console.log(formatPerf(summary));
    return { ...summary, runs };
  } finally {
    if (pair) pair.stop();
    await browser.close();
  }
}

// Print the table and the lines that tools/browser/run-all.sh reads (`[engine] row FAIL  name` and
// `N of M checks pass`). Returns the number of failed checks. A cell is one check, and so is K-03.
function summarize(results, perf, outDir, report) {
  const checks = results.map((result) => ({
    engine: result.engine,
    row: "K-matrix",
    name: `${result.viewport} ${result.theme} ${result.lang} ${result.state}`,
    pass: result.pass,
    detail: (result.failures[0] || "").slice(0, 300),
  }));
  if (perf) {
    checks.push({
      engine: "chromium",
      row: "K-03",
      name: "DOMContentLoaded of the new page, median",
      pass: perf.rule.newMedianOk,
      detail: `${perf.new.dclMedian.toFixed(0)} ms against the limit of ${perf.rule.limitMs} ms, the old page took ${perf.old.dclMedian.toFixed(0)} ms in the same run`,
    });
  }
  if (results.length > 0) {
    console.log("");
    const states = [...new Set(results.map((result) => result.state))];
    const engines = [...new Set(results.map((result) => result.engine))];
    const header = ["state", ...engines.map((engine) => `${engine} pass/total`)];
    const count = (state, engine) => {
      const own = results.filter((result) => (!state || result.state === state) && result.engine === engine);
      return own.length ? `${own.filter((result) => result.pass).length}/${own.length}` : "-";
    };
    const rows = states.map((state) => [state, ...engines.map((engine) => count(state, engine))]);
    const total = ["all", ...engines.map((engine) => count(null, engine))];
    const widths = header.map((_, column) => Math.max(...[header, ...rows, total].map((row) => String(row[column]).length)));
    const format = (row) => row.map((cell, column) => String(cell).padEnd(widths[column])).join("  ");
    console.log(format(header));
    for (const row of rows) console.log(format(row));
    console.log(format(total));
    const failedCells = results.filter((result) => !result.pass).length;
    const flaky = results.filter((result) => result.retried).length;
    console.log(`cells ${results.length}, pass ${results.length - failedCells}, fail ${failedCells}, passed only on a second run ${flaky}`);
    if (failedCells) console.log(`pictures and notes of the failed cells: ${path.join(outDir, "cells")}`);
  }
  const failed = checks.filter((check) => !check.pass);
  for (const check of failed) console.log(`[${check.engine}] ${check.row} FAIL  ${check.name}${check.detail ? `  (${check.detail})` : ""}`);
  console.log(`\n${checks.length - failed.length} of ${checks.length} checks pass. Report: ${report}`);
  return failed.length;
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
