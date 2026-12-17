// Shared pieces of the VS Code connection checks.
//
// The checks prove that the unchanged VS Code extension (`packages/vscode`) works with the Rust
// server as it works with the Python Web UI. Every check runs twice, once against each server,
// with the same code and the same story, and the report puts the two answers side by side.
//
// This file holds what every script needs:
//   - a work directory for each story, so that no two checks share a state dir, home, temp dir
//     or port;
//   - the two servers (`startServer("rust" | "oracle", ...)`), both with their own log file;
//   - `Story`, a bundle of cleanups and log sources with `waitFor`, whose deadline error shows the
//     log of every process that the story started;
//   - `Results`, which prints one line for each check and keeps it for `report.mjs`;
//   - small helpers: `api`, `scrub`, `canonical`.
//
// Run by hand: see `docs/rust-rewrite/api/vscode-connect.md`.

import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

import { REPO, freePort, installOracleVersion, loadPlaywright, oraclePython, oracleRoot, oracleUnavailable, rustBinary, rustVersion, sleep } from "../ui-dev/lib.mjs";

export { REPO, freePort, loadPlaywright, sleep };

export const EXT_DIR = path.join(REPO, "packages/vscode");

// What a real webview sends as `Origin`. VS Code uses a random id for each webview. Any id matches
// the regex `^vscode-webview://` of both servers, so one fixed id stands for all.
export const WEBVIEW_ORIGIN = "vscode-webview://1q2w3e4r5t6y7u8i9o0p1a2s3d4f5g6h7j8k9l0z1x2c3v4b5n6m";

export const TARGETS = ["rust", "oracle"];

// The machine of the author runs many builds at once, so every deadline can be stretched.
const TIME_SCALE = Number(process.env.AIIA_VSC_TIME_SCALE || 1);
export const scaled = (ms) => Math.round(ms * TIME_SCALE);

// ---- work directories ----------------------------------------------------------------------

let runDir = null;

// One directory for the whole run. `AIIA_VSC_WORK` names the parent. Nothing in it is deleted by
// the harness, so that a failure can be looked at afterwards.
export function runRoot() {
  if (runDir) return runDir;
  const parent = process.env.AIIA_VSC_WORK || "/private/tmp/aiia-vscode-connect";
  fs.mkdirSync(parent, { recursive: true });
  runDir = fs.mkdtempSync(path.join(parent, "run-"));
  return runDir;
}

// A directory for one story: `home`, `tmp` and the server states live below it.
export function storyDir(name) {
  const dir = path.join(runRoot(), name.replace(/[^A-Za-z0-9_.-]/g, "_"));
  fs.mkdirSync(path.join(dir, "home"), { recursive: true });
  fs.mkdirSync(path.join(dir, "tmp"), { recursive: true });
  return dir;
}

// ---- processes -----------------------------------------------------------------------------

const live = new Set();

function killAll() {
  for (const child of live) {
    try {
      child.kill("SIGKILL");
    } catch {
      // already gone
    }
  }
}

process.on("exit", killAll);
for (const signal of ["SIGINT", "SIGTERM"]) {
  process.on(signal, () => {
    killAll();
    process.exit(130);
  });
}

export const tail = (text, chars = 3000) => (text.length > chars ? `...${text.slice(-chars)}` : text);

// A story owns cleanups and log sources. `waitFor` is the only way a check waits: it polls a
// probe until the probe says yes or the deadline passes, and a timeout names what it waited for
// and shows the logs of every process of the story.
export class Story {
  constructor(name) {
    this.name = name;
    this.dir = storyDir(name);
    this.sources = new Map();
    this.cleanups = [];
  }

  logSource(name, read) {
    this.sources.set(name, read);
  }

  onClose(fn) {
    this.cleanups.push(fn);
  }

  logs() {
    const parts = [];
    for (const [name, read] of this.sources) {
      let text = "";
      try {
        text = read();
      } catch (error) {
        text = `(cannot read: ${error.message})`;
      }
      parts.push(`--- ${name} ---\n${tail(String(text))}`);
    }
    return parts.join("\n");
  }

  // Poll `probe` until it returns something truthy. The deadline is `ms` (scaled).
  async waitFor(what, probe, { ms = 20000, every = 25 } = {}) {
    const limit = scaled(ms);
    const deadline = Date.now() + limit;
    let lastError = null;
    for (;;) {
      try {
        const value = await probe();
        if (value) return value;
      } catch (error) {
        if (error && error.fatal) throw error;
        lastError = error;
      }
      if (Date.now() > deadline) {
        const why = lastError ? ` (last error: ${lastError.message})` : "";
        throw new Error(`timed out after ${limit} ms waiting for ${what}${why}\n${this.logs()}`);
      }
      await sleep(every);
    }
  }

  async close() {
    const errors = [];
    while (this.cleanups.length > 0) {
      const fn = this.cleanups.pop();
      try {
        await fn();
      } catch (error) {
        errors.push(error);
      }
    }
    return errors;
  }
}

// ---- servers -------------------------------------------------------------------------------

function cleanEnv(home, tmp, extra) {
  return {
    PATH: process.env.PATH,
    HOME: home,
    TMPDIR: tmp,
    LANG: "en_US.UTF-8",
    NO_COLOR: "1",
    ...extra,
  };
}

// Start one server under `dir` (a story directory) and wait for `/api/health`.
//   kind: "rust" or "oracle".
//   name: the folder of this server below the story. A story that starts two servers gives each
//         its own, so that no two servers share a state dir, a home or a log.
//   prompt, options: the first task from the command line. The default is none.
//   config: a function from the text of `config.toml` to the text to write before the start.
//   env: more variables for the process.
//   port, append: a restart. `port` is the port of the server that stopped, and `append` keeps its
//         log. The state dir comes from `name`, so a restart gives the same name.
// Returns { kind, base, port, state, home, tmp, configPath, tasksFile, log(), editConfig(fn),
//           stop(), exited() }.
// The oracle runs in the folder that `AIIA_ORACLE_ROOT` names, with `PYTHONPATH` set to its `src` and,
// when the Rust binary answers `--version`, to a record that says the oracle is that version.
export async function startServer(kind, { story, name = kind, prompt = "", options = "", config, env = {}, deadlineMs = 90000, port: fixedPort = null, append = false }) {
  const root = path.join(story.dir, name);
  const state = path.join(root, "state");
  const home = path.join(root, "home");
  const tmp = path.join(root, "tmp");
  for (const dir of [path.join(state, "data"), home, tmp]) fs.mkdirSync(dir, { recursive: true });
  const configPath = path.join(state, "config.toml");
  let text = fs.readFileSync(path.join(REPO, "config.toml.default"), "utf8");
  if (config) text = config(text);
  fs.writeFileSync(configPath, text);
  const port = fixedPort ?? (await freePort());
  const logPath = path.join(root, "server.log");
  const log = fs.openSync(logPath, append ? "a" : "w");
  let command;
  let args;
  let childEnv;
  let cwd = REPO;
  if (kind === "rust") {
    const binary = rustBinary();
    if (!fs.existsSync(binary)) throw new Error(`no binary at ${binary}: run \`cargo build -p ai-intervention-agent\``);
    command = binary;
    args = ["web", "--host", "127.0.0.1", "--port", String(port), "--prompt", prompt, "--predefined-options", options];
    childEnv = cleanEnv(home, tmp, { AI_INTERVENTION_AGENT_CONFIG_FILE: configPath, ...env });
  } else if (kind === "oracle") {
    cwd = oracleRoot();
    command = oraclePython(cwd);
    args = ["tools/golden/serve.py", state, "--prompt", prompt, "--predefined-options", options, "--port", String(port)];
    // The oracle says the version of the Rust binary, as in `startOracle` of `tools/ui-dev/lib.mjs`.
    const version = rustVersion();
    const record = version ? installOracleVersion(path.join(root, "package"), version) : null;
    childEnv = cleanEnv(home, tmp, {
      PYTHONPATH: [record, path.join(cwd, "src")].filter(Boolean).join(path.delimiter),
      PYTHONUNBUFFERED: "1",
      PYTHONDONTWRITEBYTECODE: "1",
      ...env,
    });
  } else {
    throw new Error(`unknown server kind ${kind}`);
  }
  const child = spawn(command, args, { cwd, env: childEnv, stdio: ["ignore", log, log] });
  fs.closeSync(log);
  live.add(child);
  let exitCode = null;
  child.on("exit", (code, signal) => {
    exitCode = code === null ? `signal ${signal}` : code;
    live.delete(child);
  });
  const readLog = () => fs.readFileSync(logPath, "utf8");
  story.logSource(`${name} server`, readLog);
  const base = `http://127.0.0.1:${port}`;
  const server = {
    kind,
    base,
    port,
    state,
    home,
    tmp,
    configPath,
    tasksFile: path.join(state, "data", "tasks.json"),
    log: readLog,
    exited: () => exitCode,
    // Rewrite `config.toml` the way a person with an editor does.
    editConfig(fn) {
      fs.writeFileSync(configPath, fn(fs.readFileSync(configPath, "utf8")));
    },
    // SIGTERM first. "term" says that the server left by itself, "kill" that it was still there
    // after five seconds and SIGKILL ended it, and null that it had left before.
    async stop() {
      if (exitCode !== null) return null;
      child.kill("SIGTERM");
      const until = Date.now() + scaled(5000);
      while (exitCode === null && Date.now() < until) await sleep(25);
      if (exitCode !== null) return "term";
      child.kill("SIGKILL");
      const killed = Date.now() + 5000;
      while (exitCode === null && Date.now() < killed) await sleep(25);
      return "kill";
    },
  };
  story.onClose(() => server.stop());
  await story.waitFor(
    `the ${kind} server to answer /api/health`,
    async () => {
      if (exitCode !== null) {
        const error = new Error(`the ${kind} server stopped with ${exitCode}\n${tail(readLog())}`);
        error.fatal = true;
        throw error;
      }
      const response = await fetch(`${base}/api/health`, { signal: AbortSignal.timeout(2000) });
      return response.status === 200;
    },
    { ms: deadlineMs, every: 100 },
  );
  return server;
}

// Why the oracle cannot run, or null when it can. A check that cannot run is recorded as skipped.
// The report counts the skips and never counts one as a pass.
export function oracleMissing() {
  return oracleUnavailable();
}

// A Bark server that takes every push and answers 200. It stands in for api.day.app so that a test
// push never leaves the machine. `requests` lists what came in.
export async function startFakeBark(story) {
  const http = await import("node:http");
  const requests = [];
  const server = http.createServer((req, res) => {
    const chunks = [];
    req.on("data", (chunk) => chunks.push(chunk));
    req.on("end", () => {
      requests.push({ method: req.method, url: req.url, headers: req.headers, body: Buffer.concat(chunks).toString("utf8") });
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({ code: 200, message: "success", timestamp: 0 }));
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  story.onClose(
    () =>
      new Promise((resolve) => {
        server.close(resolve);
        server.closeAllConnections();
      }),
  );
  return { url: `http://127.0.0.1:${port}/push`, port, requests };
}

// ---- HTTP ----------------------------------------------------------------------------------

// One request with a deadline. `json` sends a JSON body, `form` a FormData, `body` raw bytes.
// Returns { status, headers, text, json } with `json` null when the body is not JSON.
export async function api(base, method, route, { json, form, body, headers = {}, timeoutMs = 20000 } = {}) {
  const init = { method, headers: { ...headers }, signal: AbortSignal.timeout(scaled(timeoutMs)) };
  if (json !== undefined) {
    init.body = JSON.stringify(json);
    if (!Object.keys(init.headers).some((name) => name.toLowerCase() === "content-type")) {
      init.headers["content-type"] = "application/json";
    }
  } else if (form) {
    init.body = form;
  } else if (body !== undefined) {
    init.body = body;
  }
  const response = await fetch(base + route, init);
  const text = await response.text();
  let parsed = null;
  try {
    parsed = JSON.parse(text);
  } catch {
    // not JSON
  }
  return { status: response.status, headers: response.headers, text, json: parsed };
}

// ---- comparing -----------------------------------------------------------------------------

// A JSON value with its keys in order, so that two values compare as text.
export function canonical(value) {
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  if (value && typeof value === "object") {
    return `{${Object.keys(value)
      .sort()
      .map((key) => `${JSON.stringify(key)}:${canonical(value[key])}`)
      .join(",")}}`;
  }
  return JSON.stringify(value);
}

// Replace the values of the named keys, at any depth, with a marker. Used for numbers that follow
// the clock: both servers send them, but they can never be equal.
export function scrub(value, keys, marker = "<varies>") {
  const names = new Set(keys);
  const walk = (node) => {
    if (Array.isArray(node)) return node.map(walk);
    if (node && typeof node === "object") {
      const out = {};
      for (const [key, inner] of Object.entries(node)) out[key] = names.has(key) ? marker : walk(inner);
      return out;
    }
    return node;
  };
  return walk(value);
}

// The headers of a response as a plain object with lower case names, without the ones that
// differ for reasons that have nothing to do with the contract (time, the length of the date).
export function headerFacts(headers, { drop = [] } = {}) {
  const skip = new Set(["date", "server", "connection", "keep-alive", "x-ratelimit-reset", ...drop]);
  const out = {};
  for (const [name, value] of headers) {
    if (!skip.has(name)) out[name] = value;
  }
  return Object.fromEntries(Object.entries(out).sort(([a], [b]) => (a < b ? -1 : 1)));
}

// ---- results -------------------------------------------------------------------------------

// One line for each check, printed as it finishes, and kept in an NDJSON file for `report.mjs`.
//   step: "host", "page" or "cors". engine: "node", "chromium" or "webkit". target: "rust" or
//   "oracle". `test` names the code that runs the check.
export class Results {
  constructor({ out, step, engine, target, test }) {
    this.out = out;
    this.step = step;
    this.engine = engine;
    this.target = target;
    this.test = test;
    this.counts = { pass: 0, fail: 0, skip: 0 };
  }

  record(id, title, status, { detail = "", facts = null, test = this.test } = {}) {
    this.counts[status] += 1;
    const row = { id, title, step: this.step, engine: this.engine, target: this.target, test, status, detail, facts };
    if (this.out) fs.appendFileSync(this.out, `${JSON.stringify(row)}\n`);
    const mark = status === "pass" ? "ok  " : status === "skip" ? "skip" : "FAIL";
    const extra = detail ? `  ${detail.split("\n")[0]}` : "";
    console.log(`${mark} ${id.padEnd(8)} ${this.engine.padEnd(8)} ${this.target.padEnd(6)} ${title}${extra}`);
    if (status === "fail" && detail) console.log(detail.split("\n").map((line) => `       ${line}`).join("\n"));
  }

  // Run `fn`. A return value is the facts. An exception is a failed check.
  async check(id, title, fn, options = {}) {
    try {
      const facts = await fn();
      this.record(id, title, "pass", { facts: facts === undefined ? null : facts, ...options });
      return true;
    } catch (error) {
      this.record(id, title, "fail", { detail: String(error && error.stack ? error.stack : error), ...options });
      return false;
    }
  }

  skip(id, title, why) {
    this.record(id, title, "skip", { detail: why });
  }
}

// Parse `--out FILE` style arguments: `--out`, `--only NAME` (repeatable), `--target rust|oracle`
// (repeatable), `--engine chromium|webkit` (repeatable).
export function parseArgs(argv = process.argv.slice(2)) {
  const args = { out: null, only: [], targets: [], engines: [], keep: false };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === "--out") args.out = argv[++index];
    else if (arg === "--only") args.only.push(argv[++index]);
    else if (arg === "--target") args.targets.push(argv[++index]);
    else if (arg === "--engine") args.engines.push(argv[++index]);
    else if (arg === "--keep") args.keep = true;
    else throw new Error(`unknown argument ${arg}`);
  }
  if (args.targets.length === 0) args.targets = [...TARGETS];
  return args;
}
