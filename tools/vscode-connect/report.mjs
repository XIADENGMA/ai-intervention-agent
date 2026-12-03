// Step 4: one line for each check, with the answer of the Rust server and of the oracle side by side.
//
// Input: the NDJSON files that `host.mjs`, `page.mjs` and `cors.mjs` write with `--out`. A check
// is a pair (id, engine). Its line reads
//
//   <id> <engine> rust=<pass|FAIL|skip> oracle=<pass|FAIL|skip> <same|DIFF|known|-> <title>
//
// `same` means that both servers passed and gave equal facts. `DIFF` means that both passed and
// the facts differ: the two servers behave differently for the extension. `known` is a DIFF that
// `known.json` lists with a reason. `-` means that a side did not pass or did not run, so there is
// nothing to compare. The exit code is 1 for a failed check or a DIFF that is not known.
//
// Usage: node tools/vscode-connect/report.mjs FILE... [--verbose]
//        node tools/vscode-connect/report.mjs --compare DIR DIR... [--verbose]
//        node tools/vscode-connect/report.mjs --markdown DIR
//
// `--markdown` prints the lines of one run (DIR holds its NDJSON files) as a Markdown table.
//
// `--compare` reads the files of several runs (each DIR holds host.ndjson, page.ndjson and
// cors.ndjson) and says which row changed from one run to the next. A row that changes is a flake.
// The exit code is 1 for a flake, for a failed check, or for a DIFF that is not known.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { canonical } from "./lib.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));

export function readRows(files) {
  const rows = [];
  for (const file of files) {
    if (!fs.existsSync(file)) continue;
    for (const line of fs.readFileSync(file, "utf8").split("\n")) {
      if (line.trim()) rows.push(JSON.parse(line));
    }
  }
  return rows;
}

// The first few places where two JSON values differ, as `path: left | right` lines. `names` are
// the words that stand for the two sides.
export function differences(left, right, where = "$", out = [], limit = 6, names = ["rust", "oracle"]) {
  if (out.length >= limit) return out;
  if (canonical(left) === canonical(right)) return out;
  const isObject = (value) => value && typeof value === "object";
  if (isObject(left) && isObject(right) && Array.isArray(left) === Array.isArray(right)) {
    const keys = new Set([...Object.keys(left), ...Object.keys(right)]);
    for (const key of keys) differences(left[key], right[key], Array.isArray(left) ? `${where}[${key}]` : `${where}.${key}`, out, limit, names);
    return out;
  }
  const show = (value) => (value === undefined ? "(missing)" : JSON.stringify(value));
  out.push(`${where}: ${names[0]} ${show(left)}  |  ${names[1]} ${show(right)}`);
  return out;
}

const label = (row) => (!row ? "none" : row.status === "pass" ? "pass" : row.status === "skip" ? "skip" : "FAIL");

export function build(rows, known = []) {
  const groups = new Map();
  for (const row of rows) {
    const key = `${row.step}\u0000${row.engine}\u0000${row.id}`;
    if (!groups.has(key)) groups.set(key, { id: row.id, engine: row.engine, step: row.step, title: row.title, test: row.test, rust: null, oracle: null });
    const group = groups.get(key);
    group[row.target] = row;
    if (row.title.length > group.title.length && !group.title.startsWith("story")) group.title = row.title;
  }
  const lines = [];
  const totals = {
    checks: 0,
    pass: { rust: 0, oracle: 0 },
    fail: { rust: 0, oracle: 0 },
    skip: { rust: 0, oracle: 0 },
    none: { rust: 0, oracle: 0 },
    skipReasons: new Map(),
    same: 0,
    diff: 0,
    known: 0,
  };
  const order = (group) => [group.step, group.id, group.engine];
  const sorted = [...groups.values()].sort((a, b) => (order(a).join("|") < order(b).join("|") ? -1 : 1));
  for (const group of sorted) {
    totals.checks += 1;
    for (const side of ["rust", "oracle"]) {
      const status = group[side] ? group[side].status : null;
      if (status) totals[status][side] += 1;
      else totals.none[side] += 1;
      if (status === "skip") {
        const reason = String(group[side].detail || "no reason given").split("\n")[0];
        totals.skipReasons.set(reason, (totals.skipReasons.get(reason) || 0) + 1);
      }
    }
    let verdict = "-";
    let detail = [];
    if (group.rust && group.oracle && group.rust.status === "pass" && group.oracle.status === "pass") {
      const same = canonical(group.rust.facts) === canonical(group.oracle.facts);
      if (same) {
        verdict = "same";
        totals.same += 1;
      } else {
        const entry = known.find((item) => item.id === group.id && (!item.engine || item.engine === group.engine));
        verdict = entry ? "known" : "DIFF";
        totals[entry ? "known" : "diff"] += 1;
        detail = differences(group.rust.facts, group.oracle.facts);
        if (entry) detail.unshift(`known: ${entry.why}`);
      }
    }
    lines.push({ group, verdict, detail });
  }
  return { lines, totals };
}

export function render({ lines, totals }, { verbose = false } = {}) {
  const out = [];
  for (const { group, verdict, detail } of lines) {
    out.push(
      `${group.id.padEnd(4)} ${group.engine.padEnd(8)} rust=${label(group.rust).padEnd(4)} oracle=${label(group.oracle).padEnd(4)} ${verdict.padEnd(5)} ${group.title}`,
    );
    const failing = ["rust", "oracle"].filter((side) => group[side] && group[side].status === "fail");
    for (const side of failing) {
      const first = String(group[side].detail || "").split("\n").slice(0, verbose ? 12 : 2).join("\n");
      out.push(`       ${side}: ${first.split("\n").join("\n       ")}`);
    }
    for (const line of detail) out.push(`       ${line}`);
    if (verbose && group.rust && group.rust.status === "skip") out.push(`       rust skipped: ${group.rust.detail}`);
    if (verbose && group.oracle && group.oracle.status === "skip") out.push(`       oracle skipped: ${group.oracle.detail}`);
  }
  out.push("");
  out.push(
    `checks ${totals.checks}: rust pass ${totals.pass.rust} fail ${totals.fail.rust} skip ${totals.skip.rust}; ` +
      `oracle pass ${totals.pass.oracle} fail ${totals.fail.oracle} skip ${totals.skip.oracle}; ` +
      `same ${totals.same} DIFF ${totals.diff} known ${totals.known}`,
  );
  // A skip is not a pass. The line above counts it apart, and the reasons are listed here.
  for (const [reason, count] of totals.skipReasons) out.push(`skipped ${count}: ${reason}`);
  if (totals.none.rust + totals.none.oracle > 0) {
    out.push(`not run: rust ${totals.none.rust}, oracle ${totals.none.oracle} (no row at all, for example after --target)`);
  }
  return out.join("\n");
}

export function exitCode({ totals }) {
  return totals.fail.rust + totals.fail.oracle + totals.diff > 0 ? 1 : 0;
}

// The same lines as a Markdown table, for a page of documentation. A `<` would start a tag in the
// rendered page, and a `|` would end the cell.
export function renderMarkdown({ lines }) {
  const cell = (text) => String(text).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll("|", "\\|");
  const out = ["| Check | Engine | Rust | Oracle | Result | What it proves |", "| --- | --- | --- | --- | --- | --- |"];
  for (const { group, verdict } of lines) {
    out.push(`| ${group.id} | ${group.engine} | ${label(group.rust)} | ${label(group.oracle)} | ${verdict} | ${cell(group.title)} |`);
  }
  return out.join("\n");
}

// What one row stands for when two runs are compared: its status, and for a pass its facts. A
// failure or a skip counts by its first line of text, because the rest may hold timings.
function signature(row) {
  if (!row) return "none";
  if (row.status === "pass") return `pass ${canonical(row.facts)}`;
  return `${row.status} ${String(row.detail || "").split("\n")[0]}`;
}

// Put the rows of several runs side by side. A row is stable when every run has the same
// signature for it. The rows are keyed by step, engine, id and target (rust or oracle).
export function compareRuns(runs) {
  const rows = new Map();
  runs.forEach((list, index) => {
    for (const row of list) {
      const key = `${row.step}\u0000${row.engine}\u0000${row.id}\u0000${row.target}`;
      if (!rows.has(key)) rows.set(key, { id: row.id, engine: row.engine, step: row.step, target: row.target, title: row.title, perRun: runs.map(() => null) });
      rows.get(key).perRun[index] = row;
    }
  });
  const flaky = [];
  let stable = 0;
  for (const entry of [...rows.values()].sort((a, b) => `${a.step}|${a.id}|${a.engine}|${a.target}`.localeCompare(`${b.step}|${b.id}|${b.engine}|${b.target}`))) {
    const first = signature(entry.perRun[0]);
    if (entry.perRun.every((row) => signature(row) === first)) stable += 1;
    else flaky.push(entry);
  }
  return { runs: runs.length, rows: rows.size, stable, flaky };
}

export function renderCompare({ runs, rows, stable, flaky }) {
  const out = [];
  for (const entry of flaky) {
    out.push(`FLAKE ${entry.id.padEnd(4)} ${entry.engine.padEnd(8)} ${entry.target.padEnd(6)} ${entry.title}`);
    entry.perRun.forEach((row, index) => {
      out.push(`       run ${index + 1}: ${row ? row.status : "no row"}${row && row.status !== "pass" ? ` ${String(row.detail || "").split("\n")[0]}` : ""}`);
    });
    const passes = entry.perRun.filter((row) => row && row.status === "pass");
    if (passes.length > 1) {
      for (const line of differences(passes[0].facts, passes[passes.length - 1].facts, "$", [], 6, ["first run", "last run"])) out.push(`       ${line}`);
    }
  }
  out.push(`runs ${runs}: ${rows} rows, stable ${stable}, flaky ${flaky.length}`);
  return out.join("\n");
}

function readKnown() {
  const knownFile = path.join(HERE, "known.json");
  return fs.existsSync(knownFile) ? JSON.parse(fs.readFileSync(knownFile, "utf8")) : [];
}

function stepFiles(dir) {
  return ["host", "page", "cors"].map((step) => path.join(dir, `${step}.ndjson`));
}

export function main(argv = process.argv.slice(2)) {
  const verbose = argv.includes("--verbose");
  const compare = argv.includes("--compare");
  const markdown = argv.includes("--markdown");
  const args = argv.filter((arg) => !arg.startsWith("--"));
  const known = readKnown();
  if (markdown) {
    // One run: the directory of its NDJSON files.
    const result = build(readRows(args.length === 1 && fs.statSync(args[0]).isDirectory() ? stepFiles(args[0]) : args), known);
    console.log(renderMarkdown(result));
    return exitCode(result);
  }
  if (compare) {
    // One directory for each run. Each run is reported by its own totals line first.
    const perRun = args.map((dir) => readRows(stepFiles(dir)));
    let status = 0;
    perRun.forEach((rows, index) => {
      const result = build(rows, known);
      const totals = render(result).split("\n").filter((line) => line.startsWith("checks "));
      console.log(`run ${index + 1} (${args[index]}): ${totals.join(" ")}`);
      status ||= exitCode(result);
    });
    const comparison = compareRuns(perRun);
    console.log(renderCompare(comparison));
    return status || (comparison.flaky.length > 0 ? 1 : 0);
  }
  const result = build(readRows(args), known);
  console.log(render(result, { verbose }));
  return exitCode(result);
}

if (import.meta.url === `file://${process.argv[1]}`) {
  process.exit(main());
}
