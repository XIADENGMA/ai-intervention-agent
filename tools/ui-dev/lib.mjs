// Shared pieces for the browser tests and the dev server of the Rust page.
//
// The Rust server sends the page itself. `startRust` starts it, and the server answers `/` with
// the loader of the WebAssembly page and serves the three files. A script that needs no Python
// uses `startRust` alone.
//
// A script that compares the old page with the new one needs the Python oracle too. It needs
// three things:
//   1. a backend that answers the API: the Python oracle;
//   2. the HTML shell of the current Rust page, with the loader of the WebAssembly page. The
//      oracle page is the old page and no longer carries the markup the new page needs;
//   3. a proxy in front of the backend that serves the shell, the WebAssembly files, the
//      current static files of this checkout, and the install files of this checkout
//      (the manifest, the icons, the sounds and the worker script), passes the API through,
//      and can hold an answer back or rewrite its JSON.
//
// `startOracle`, `makeShell` and `startProxy` do the three. `openPage` opens a page in a
// Playwright context and waits for the line `[aiia] started` in the console. Pass
// `{ serveWasm: false }` to `startProxy` to put the proxy in front of the Rust server.
//
// Prerequisites for any script that uses this file:
//   - `cargo xtask build-ui` has written `crates/ai-intervention-agent/assets/wasm/`.
//   - `npm i playwright@1.64.0` in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`). The browsers
//     come from `~/Library/Caches/ms-playwright`. Version 1.64.0 matches them.
//   - For `startRust`: `cargo build -p ai-intervention-agent` after `cargo xtask build-ui`, so
//     that the binary holds the build. `AIIA_RUST_BINARY` or `CARGO_TARGET_DIR` says where it is.
//   - For the oracle: `AIIA_ORACLE_ROOT` names a worktree of the tag `python-oracle-final`
//     (`oracleRoot()` says what to run), and `AIIA_ORACLE_PYTHON` names a Python that has the
//     packages of the oracle. A script that needs the oracle calls `skipWithoutOracle()` first.

import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

export const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
export const WASM_DIR = path.join(REPO, "crates/ai-intervention-agent/assets/wasm");
export const FIXED_NONCE = "aiiaBrowserTestNonce";

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// The preferences that every Firefox of the tests gets, through `loadPlaywright()`.
//
// `network.http.network-changed.timeout`: when the operating system reports a network change, Firefox
// marks each active HTTP/1 connection. After this many seconds (5 by default, 600 at most) it closes each
// one that saw no traffic in that time, with the status NS_ERROR_ABORT. Loopback is not exempt. The event
// stream of a page that waits for an event is quiet for up to 25 s at a time (the heartbeat of the
// server), so a network change during a run cuts the stream. EventSource does not reconnect after that
// status. It writes "The connection to <url> was interrupted while the page was loading." to the
// console, and K-02 counts that line as an error. macOS reports such a change on its own, for example when
// the link of the Wi-Fi interface comes up again and the system publishes the IP configuration of the
// service again. One run of `s1_foundation` showed the line once, 26 s after it began, and the log of
// the host has such an event in that window (`network changed: v4(en0:...)`).
// With 600 s a stream that has a heartbeat is never quiet for the whole time, so the page keeps it.
// `docs/rust-rewrite/evidence/final/firefox/probes/netchange*.mjs.txt` reproduce the cut and show the fix.
export const FIREFOX_PREFS = Object.freeze({
  "network.http.network-changed.timeout": 600,
});

// The Playwright package of `PLAYWRIGHT_DIR`. Its `firefox.launch()` adds `FIREFOX_PREFS` to the
// preferences of the call (a value in the call wins).
export function loadPlaywright() {
  const dir = process.env.PLAYWRIGHT_DIR || "/private/tmp/aiia-pw";
  if (!fs.existsSync(path.join(dir, "package.json"))) {
    throw new Error(`no Playwright in ${dir}: mkdir -p ${dir} && cd ${dir} && npm i playwright@1.64.0`);
  }
  const playwright = createRequire(path.join(dir, "package.json"))("playwright");
  const { firefox } = playwright;
  if (!firefox.launch.addsFirefoxPrefs) {
    const launch = firefox.launch.bind(firefox);
    firefox.launch = (options = {}) => launch({ ...options, firefoxUserPrefs: { ...FIREFOX_PREFS, ...options.firefoxUserPrefs } });
    firefox.launch.addsFirefoxPrefs = true;
  }
  return playwright;
}

export function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
    server.on("error", reject);
  });
}

// ---- what an engine adds to a page ---------------------------------------------------------
//
// Firefox words the console lines that come from the engine with the place of the script:
//   [JavaScript Warning: "text" {file: "http://host/static/js/app.js?v=1" line: 12}]
// The two pages run different files, so one line never reads the same on both. The place is cut
// off, which leaves `[JavaScript Warning: "text"]`. Chromium and WebKit print no place.
//
// Two lines of Firefox are left out. K-02 prints how many were left out, on the Rust pages and on
// the other pages (`K-02 left out`). A line that is left out never reaches a check, so each one has
// a cause that is not the page and a bound that a page which caused it would break.
//   - The notification manager makes its AudioContext when the page starts, and Firefox says that
//     the context was prevented from starting: one line for each load of a page, from
//     `notification-manager.js` on the old page and from `app.js` (the glue of the Rust page) on
//     the Rust page. A script that reloads a page, or goes to other addresses in it, gets one line
//     for each load. Chromium and WebKit print nothing. S8 compares the `audio-context` notes of the
//     two pages at the start of each scenario (S8-init), in every engine, so a Rust page that made
//     more or fewer contexts than the old page fails there. The bound is `parity`: no Rust page
//     prints more of this line on one page than the most that one other page printed in the run
//     (one, when the run has no other page). K-02 counts a Rust page that prints more as a warning
//     that no check allowed.
//   - The Juggler of the harness says that it forced a layout, now and then. The count has the
//     bound `max` in a run. A page that forced a layout at each load would print it dozens of
//     times, so a line beyond `max` is not left out and K-02 counts it.
const PLACE = / \{file: "[^"]*" line: \d+\}\]$/;
const LEFT_OUT = [
  {
    engine: "firefox",
    pattern: /^\[JavaScript Warning: "An AudioContext was prevented from starting automatically\. It must be created or resumed after a user gesture on the page\."/,
    reason: "the AudioContext that both pages make when they load",
    count: 0,
    max: Infinity,
    parity: true,
  },
  {
    engine: "firefox",
    pattern: /^\[JavaScript Warning: "Layout was forced before the page was fully loaded\./,
    reason: "the layout that the Juggler of the harness forces, at most 3 in a run",
    count: 0,
    max: 3,
  },
];

export const engineOf = (page) => page.context().browser().browserType().name();

// Chromium and WebKit write this line for each request that fails, with the status or the network
// error after it. Firefox does not write it.
export const FAILED_LOAD = /^Failed to load resource: /;

// The path and query of the request behind a "Failed to load resource" entry. The entry keeps the
// text of the engine as it is, so that a check which compares two pages reads the same text, and
// the route lives here.
const ROUTES = new WeakMap();

function routeOf(address) {
  // A blob address has the id of one object, which changes from run to run.
  if (address.startsWith("blob:")) return "blob:";
  try {
    const url = new URL(address);
    return url.pathname + url.search;
  } catch {
    return address;
  }
}

// What K-02 matches an allowance against. It is the text of the entry, and for a failed request it
// goes on with ` @ ` and the route of the request, for example
// `Failed to load resource: the server responded with a status of 500 (Internal Server Error) @ /api/tasks`.
// An allowance for a failed request names the route that the test makes fail, so a failure of any
// other request stays a finding.
export function noiseText(entry) {
  const route = ROUTES.get(entry);
  return route === undefined ? entry.text : `${entry.text} @ ${route}`;
}

// `{ entry }` for a console message as the checks read it, or `{ left }` for a line that is left
// out. The text of a Firefox line has no place. `seen` is the count of each left-out line of one
// page, and it is null when the caller has no page.
function classify(engine, message, seen) {
  let text = message.text();
  if (engine === "firefox") text = text.replace(PLACE, "]");
  const left = LEFT_OUT.find((item) => item.engine === engine && item.pattern.test(text));
  if (left && left.count < left.max) {
    left.count += 1;
    if (seen) seen.set(left, (seen.get(left) || 0) + 1);
    return { entry: null, left };
  }
  const entry = { type: message.type(), text };
  // Chromium and WebKit give the line for a failed request the address of the request as its location.
  const address = message.location().url;
  if (address && FAILED_LOAD.test(text)) ROUTES.set(entry, routeOf(address));
  return { entry, left: null };
}

// `{ type, text }` of a console message as the checks read it, or null for a line that is left
// out.
export function consoleEntry(engine, message) {
  return classify(engine, message, null).entry;
}

// The lines that were left out of each page: page -> Map(item of `LEFT_OUT` -> count).
const LEFT_PAGES = new Map();

// Hand each console entry of `page` to `handler`, as `consoleEntry` makes it.
export function onConsole(page, handler) {
  const engine = engineOf(page);
  const seen = new Map();
  LEFT_PAGES.set(page, seen);
  page.on("console", (message) => {
    const { entry } = classify(engine, message, seen);
    if (entry !== null) handler(entry);
  });
}

// Keep the console entries of `page` in `logs.console`.
export function captureConsole(page, logs) {
  onConsole(page, (entry) => logs.console.push(entry));
}

// `route.fetch()` sends the headers of the request of the browser, and Firefox offers zstd. The
// oracle then answers in zstd, which Playwright does not unpack, and `response.json()` reads the
// compressed bytes. A script that reads the body of an answer asks for an encoding that Playwright
// unpacks.
export const fetchReadable = (route) => route.fetch({ headers: { ...route.request().headers(), "accept-encoding": "gzip" } });

// Playwright's Firefox gives a page the color scheme of its context. A page that comes with
// `Cross-Origin-Opener-Policy: same-origin`, as the old page does, loses it when Firefox moves the
// page into a new browsing context group: the first script of the page reads a light system. The
// override is back after `emulateMedia` and a reload, since a page of that kind does not move a
// second time. A real Firefox has no override. The setting of the system reaches every page. So
// the scheme that the context asks for is set again here, for the engine that loses it.
// `tools/browser/README.md` names the probes that show this. Returns true when it reloaded the
// page, and the caller then waits for the page to start again.
export async function holdColorScheme(page, scheme) {
  if (engineOf(page) !== "firefox" || !scheme || scheme === "no-preference") return false;
  const read = () => page.evaluate(() => (window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light"));
  if ((await read()) === scheme) return false;
  await page.emulateMedia({ colorScheme: scheme });
  await page.reload({ waitUntil: "load" });
  const now = await read();
  if (now !== scheme) throw new Error(`Firefox reads a ${now} system after the reload, and the context asks for ${scheme}`);
  return true;
}

export async function fetchText(url, headers = {}) {
  const response = await fetch(url, { headers });
  return { status: response.status, headers: response.headers, text: await response.text() };
}

// The build of the WebAssembly page, from `manifest.json`.
export function wasmManifest(wasmDir = WASM_DIR) {
  const file = path.join(wasmDir, "manifest.json");
  if (!fs.existsSync(file)) throw new Error("no build of the page: run `cargo xtask build-ui`");
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

// ---- the oracle ----------------------------------------------------------------------------

// The Python product lives at the tag `python-oracle-final`. A script that needs it reads the
// folder from `AIIA_ORACLE_ROOT`. The folder holds `src/ai_intervention_agent/server.py` and the
// `tools/golden/serve.py` of the same commit. Without the variable, this checkout counts as the
// oracle for as long as it still holds that file. The same rule is in
// `crates/aiia-contract/src/oracle.rs`.
export const ORACLE_MARKER = "src/ai_intervention_agent/server.py";
export const ORACLE_SETUP = "git worktree add /private/tmp/aiia-oracle python-oracle-final";

// Thrown when there is no oracle to start. The message says what to run.
export class OracleMissing extends Error {}

const howToGetOracle = () => `Run \`${ORACLE_SETUP}\` and set AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle.`;

// The folder of the oracle.
export function oracleRoot() {
  const named = process.env.AIIA_ORACLE_ROOT;
  if (named) {
    if (!fs.existsSync(path.join(named, ORACLE_MARKER))) {
      throw new OracleMissing(`AIIA_ORACLE_ROOT=${named} holds no ${ORACLE_MARKER}. ${howToGetOracle()}`);
    }
    return path.resolve(named);
  }
  if (fs.existsSync(path.join(REPO, ORACLE_MARKER))) return REPO;
  throw new OracleMissing(
    `this checkout holds no Python oracle (${REPO} has no ${ORACLE_MARKER}) and AIIA_ORACLE_ROOT is not set. ${howToGetOracle()}`,
  );
}

// The Python that runs the oracle: `AIIA_ORACLE_PYTHON`, else the `.venv` of the oracle folder.
export function oraclePython(root = oracleRoot()) {
  const python = process.env.AIIA_ORACLE_PYTHON || path.join(root, ".venv/bin/python");
  if (!fs.existsSync(python)) {
    throw new OracleMissing(`the oracle python is not at ${python}. Set AIIA_ORACLE_PYTHON to a Python that has the packages of the oracle.`);
  }
  return python;
}

// The number that the program under test says it is: the last word of the line that
// `binary --version` prints. Null when the binary is not there or does not answer, so that a script
// that needs only the oracle still starts.
export function rustVersion(binary = rustBinary()) {
  try {
    const line = execFileSync(binary, ["--version"], { encoding: "utf8", timeout: 20000, stdio: ["ignore", "pipe", "ignore"] });
    const number = line.trim().split(/\s+/).pop();
    return /^\d+\.\d+\.\d+/.test(number) ? number : null;
  } catch {
    return null;
  }
}

// The oracle is the tag as it is. A changed file in its worktree makes the comparison of the old page
// with the new one untrue, and the run does not say so. A page that was copied in to record a vector
// made the old product answer 404 for a file that it does not have (J-01 of `s12_pages.mjs` failed),
// and the same copy made the old page look like the new one (H-03 of `s8_notify.mjs` passed on the
// wrong page). So a tracked file with a change stops the start. A file that git does not track
// (`.venv`, caches) does not count. Three cases are not looked at: this checkout (the place of work
// of the old layout), a folder that is no worktree, and a copy of the tag inside another repository
// (the repository around it is not the oracle). `startOracle` calls this.
export function assertOracleUnchanged(root = oracleRoot()) {
  if (fs.realpathSync(root) === fs.realpathSync(REPO)) return;
  const git = (...args) =>
    execFileSync("git", ["-C", root, ...args], { encoding: "utf8", timeout: 20000, stdio: ["ignore", "pipe", "ignore"] }).trimEnd();
  let changed;
  try {
    if (fs.realpathSync(git("rev-parse", "--show-toplevel")) !== fs.realpathSync(root)) return;
    changed = git("status", "--porcelain", "--untracked-files=no");
  } catch {
    return;
  }
  if (changed) {
    throw new Error(
      `the oracle worktree ${root} has changed files:\n${changed.split("\n").slice(0, 8).join("\n")}\n` +
        `The oracle is the tag python-oracle-final as it is. Restore the files (git -C ${root} checkout -- .) or make a new worktree. ` +
        "A vector with a changed page is recorded in a second worktree (tools/golden/README.md).",
    );
  }
}

// A record of the Python package that says the oracle is installed as `version`: a `*.dist-info`
// folder in `dir`, which the process finds when `dir` is on its `PYTHONPATH`. The oracle reads its
// number with `importlib.metadata.version("ai-intervention-agent")` and, when no package says it,
// from the `pyproject.toml` of its folder, which holds 1.9.2. The Rust program says what its
// `Cargo.toml` says, and both pages show the number (the title of the link to GitHub in the
// settings dialog). Without this record a run of a later version fails every check that reads that
// text, and the screenshots of the settings dialog differ in the pixels of the number. The code of
// the oracle is not touched. Returns `dir`.
export function installOracleVersion(dir, version) {
  const record = path.join(dir, `ai_intervention_agent-${version}.dist-info`);
  fs.mkdirSync(record, { recursive: true });
  fs.writeFileSync(path.join(record, "METADATA"), `Metadata-Version: 2.1\nName: ai-intervention-agent\nVersion: ${version}\n`);
  return dir;
}

// Why the oracle cannot start, or null when it can. A check that cannot run is recorded as
// skipped.
export function oracleUnavailable() {
  try {
    oraclePython(oracleRoot());
    return null;
  } catch (error) {
    if (error instanceof OracleMissing) return error.message;
    throw error;
  }
}

// For a script that compares the old page with the new one. Without an oracle it says so and
// exits with status 0, so that a run of every script goes on.
export function skipWithoutOracle() {
  const why = oracleUnavailable();
  if (why === null) return;
  console.log(`skipped: ${why}`);
  process.exit(0);
}

// Start the Python Web UI on a free port with a fresh state directory under `work`.
//   prompt, options: the first task that the server creates from its command line.
//   env: more variables for the process.
//   host: `--host` of the server. The default is the loopback address.
//   edit: a function from the text of `config.toml.default` to the text of the config file, which
//     is written before the start. Without it the server makes its own file.
// The process runs in the oracle folder with `PYTHONPATH` set to its `src`, and, when the binary of
// the Rust program answers `--version`, to a record that says the oracle is installed as that
// version (`installOracleVersion`). So both servers report one number, and a check that compares the
// pages does not see the difference between 1.9.2 and the version that is built now.
// Returns { port, base, state, configPath, render(lang), setLanguage(lang), stop() }.
export async function startOracle({ work, prompt = "# Hello", options = "A|||B", env = {}, host, edit } = {}) {
  const root = oracleRoot();
  const python = oraclePython(root);
  assertOracleUnchanged(root);
  if (!work) throw new Error("startOracle needs a work directory");
  const port = await freePort();
  const state = path.join(work, "oracle-state");
  const home = path.join(work, "oracle-home");
  fs.mkdirSync(home, { recursive: true });
  fs.mkdirSync(state, { recursive: true });
  const version = rustVersion();
  const record = version ? installOracleVersion(path.join(work, "oracle-package"), version) : null;
  if (edit) {
    fs.writeFileSync(path.join(state, "config.toml"), edit(fs.readFileSync(path.join(REPO, "config.toml.default"), "utf8")));
  }
  const child = spawn(
    python,
    ["tools/golden/serve.py", state, "--prompt", prompt, "--predefined-options", options, "--port", String(port), ...(host ? ["--host", host] : [])],
    {
      cwd: root,
      env: { ...process.env, HOME: home, PYTHONPATH: [record, path.join(root, "src")].filter(Boolean).join(path.delimiter), PYTHONDONTWRITEBYTECODE: "1", ...env },
      stdio: "ignore",
    },
  );
  const base = `http://127.0.0.1:${port}`;
  for (let attempt = 0; ; attempt += 1) {
    try {
      const health = await fetch(`${base}/api/health`);
      if (health.status === 200) break;
    } catch {
      // not up yet
    }
    if (attempt > 100) {
      child.kill("SIGTERM");
      throw new Error("the oracle did not start");
    }
    await sleep(200);
  }
  const configPath = path.join(state, "config.toml");
  const setLanguage = (lang) => {
    const text = fs.readFileSync(configPath, "utf8");
    if (!/^language = ".*"$/m.test(text)) throw new Error("no language key in the oracle config");
    fs.writeFileSync(configPath, text.replace(/^language = ".*"$/m, `language = "${lang}"`));
  };
  // The page of the oracle in `lang`: the HTML and the CSP header. The config watcher needs a
  // moment to notice the file, so the call asks again until the page says the language.
  const render = async (lang) => {
    setLanguage(lang);
    for (let attempt = 0; attempt < 12; attempt += 1) {
      await sleep(attempt === 0 ? 1500 : 1000);
      const { status, headers, text } = await fetchText(`${base}/`);
      if (status === 200 && text.includes(`window.AIIA_CONFIG_LANG = "${lang}";`)) {
        return { html: text, csp: headers.get("content-security-policy") };
      }
      if (status === 429) await sleep(5000);
    }
    throw new Error(`the oracle did not render language ${lang}`);
  };
  return { port, base, state, configPath, render, setLanguage, stop: () => child.kill("SIGTERM") };
}

// The binary that `cargo build -p ai-intervention-agent` writes: `AIIA_RUST_BINARY`, else the
// debug binary of `CARGO_TARGET_DIR` (default `target` in the repository).
export function rustBinary() {
  if (process.env.AIIA_RUST_BINARY) return process.env.AIIA_RUST_BINARY;
  const target = process.env.CARGO_TARGET_DIR || path.join(REPO, "target");
  return path.join(target, "debug", "ai-intervention-agent");
}

// Start the Rust Web UI on a free port with a fresh state directory under `work`. The binary
// embeds the build of the page that was there when it was built, so run `cargo xtask build-ui`
// and then `cargo build -p ai-intervention-agent`.
//   binary: the executable. The default is `rustBinary()`.
//   prompt, options: the first task that the server creates from its command line.
//   language: `web_ui.language` of the config file, written before the start.
//   host: `--host` of the server. edit: a function from the text of the config file to its new text.
//   env: more variables for the process. A value here wins over `AIIA_WASM_UI`.
// The process gets a clean environment, an isolated `HOME` and a config file written from
// `config.toml.default`, so it never reads your own. The server reads the file once, when it
// starts, so a test that needs another language starts another server.
// Returns { port, base, state, configPath, log(), stop() }: the shape of `startOracle`, without
// `render` and `setLanguage`, because the oracle's config watcher has no counterpart here.
export async function startRust({ work, binary = rustBinary(), prompt = "# Hello", options = "A|||B", language, env = {}, host = "127.0.0.1", edit } = {}) {
  if (!work) throw new Error("startRust needs a work directory");
  if (!fs.existsSync(binary)) throw new Error(`no binary at ${binary}: run \`cargo build -p ai-intervention-agent\``);
  const port = await freePort();
  const state = path.join(work, "rust-state");
  const home = path.join(work, "rust-home");
  fs.mkdirSync(path.join(state, "data"), { recursive: true });
  fs.mkdirSync(home, { recursive: true });
  const configPath = path.join(state, "config.toml");
  fs.copyFileSync(path.join(REPO, "config.toml.default"), configPath);
  if (edit) fs.writeFileSync(configPath, edit(fs.readFileSync(configPath, "utf8")));
  const setLanguage = (lang) => {
    const text = fs.readFileSync(configPath, "utf8");
    if (!/^language = ".*"$/m.test(text)) throw new Error("no language key in the Rust config");
    fs.writeFileSync(configPath, text.replace(/^language = ".*"$/m, `language = "${lang}"`));
  };
  if (language) setLanguage(language);
  const logPath = path.join(state, "server.log");
  const log = fs.openSync(logPath, "w");
  const child = spawn(
    binary,
    ["web", "--host", host, "--port", String(port), "--prompt", prompt, "--predefined-options", options],
    {
      cwd: REPO,
      env: {
        PATH: process.env.PATH,
        HOME: home,
        TMPDIR: home,
        LANG: "en_US.UTF-8",
        NO_COLOR: "1",
        AI_INTERVENTION_AGENT_CONFIG_FILE: configPath,
        ...env,
      },
      stdio: ["ignore", log, log],
    },
  );
  fs.closeSync(log);
  let exited = null;
  child.on("exit", (code) => {
    exited = code;
  });
  const readLog = () => fs.readFileSync(logPath, "utf8");
  const base = `http://127.0.0.1:${port}`;
  for (let attempt = 0; ; attempt += 1) {
    if (exited !== null) throw new Error(`the Rust server stopped with ${exited}: ${readLog()}`);
    try {
      const health = await fetch(`${base}/api/health`);
      if (health.status === 200) break;
    } catch {
      // not up yet
    }
    if (attempt > 100) {
      child.kill("SIGTERM");
      throw new Error(`the Rust server did not start: ${readLog()}`);
    }
    await sleep(200);
  }
  return { port, base, state, configPath, log: readLog, stop: () => child.kill("SIGTERM") };
}

// ---- the shell -----------------------------------------------------------------------------

// A copy of the page of the oracle for the WebAssembly page: the external scripts of the old
// page are gone and `boot.js` stands in their place. The inline scripts stay, because they carry
// the page globals. The nonce is fixed so that the copy can be served again and again. The CSP
// gets `'wasm-unsafe-eval'`. `marked.js` stays, as it does in the template: the page calls it to
// parse a message, and without it every message shows as a plain block.
const KEPT_SCRIPTS = ["/static/js/marked.js"];

export function makeShell(html, csp, version, nonce = FIXED_NONCE) {
  const original = /nonce-([A-Za-z0-9_-]+)/.exec(csp)[1];
  let out = html.split(original).join(nonce);
  out = out.replace(/<script\b[^>]*\bsrc="[^"]*"[^>]*>\s*<\/script>/g, (tag) =>
    KEPT_SCRIPTS.some((src) => tag.includes(src)) ? tag : "",
  );
  out = out.replace(/<link\b[^>]*\brel="preload"[^>]*\bas="script"[^>]*\/?>/g, "");
  const loader = `<script type="module" nonce="${nonce}" src="/static/js/wasm/boot.js?v=${version}"></script>`;
  out = out.replace("</body>", `${loader}\n  </body>`);
  const policy = csp
    .split(original)
    .join(nonce)
    .replace("script-src 'self'", "script-src 'self' 'wasm-unsafe-eval'");
  return { html: out, csp: policy };
}

const WASM_FILES = {
  "/static/js/wasm/boot.js": "text/javascript; charset=utf-8",
  "/static/js/wasm/app.js": "text/javascript; charset=utf-8",
  "/static/js/wasm/app_bg.wasm": "application/wasm",
};

const PRODUCT = path.join(REPO, "src/ai_intervention_agent");
const ASSET_TYPES = {
  ".css": "text/css; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".wav": "audio/wav",
  ".woff2": "font/woff2",
  ".webmanifest": "application/manifest+json",
};

function productAsset(pathname) {
  let decoded;
  try {
    decoded = decodeURIComponent(pathname);
  } catch {
    return null;
  }
  const prefixes = [
    ["/static/", "static"],
    ["/icons/", "icons"],
    ["/sounds/", "sounds"],
  ];
  for (const [prefix, folder] of prefixes) {
    if (!decoded.startsWith(prefix)) continue;
    const rel = decoded.slice(prefix.length);
    if (!rel || rel.includes("\0") || rel.includes("\\")) return null;
    const root = path.join(PRODUCT, folder);
    const file = path.resolve(root, rel);
    if (file !== root && !file.startsWith(root + path.sep)) return null;
    try {
      if (fs.statSync(file).isFile()) return file;
    } catch {
      return null;
    }
  }
  return null;
}

function assetType(file) {
  return ASSET_TYPES[path.extname(file).toLowerCase()] || "application/octet-stream";
}

// The install files the product page loads outside `/static/`. The frozen oracle can still
// answer them today, but a change in this checkout must reach the page under test. The headers
// are the ones the product server sends, so a parity check that compares them with the old page
// still sees the same answer while the bytes match.
const INSTALL_TYPES = {
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".gif": "image/gif",
  ".svg": "image/svg+xml; charset=utf-8",
  ".ico": "image/x-icon",
  ".webmanifest": "application/manifest+json",
  ".wav": "audio/x-wav",
  ".mp3": "audio/mpeg",
  ".ogg": "audio/ogg",
};

function checkoutFile(folder, rel) {
  if (!rel || rel.includes("\0") || rel.includes("\\") || rel.includes("/")) return null;
  const root = path.join(PRODUCT, folder);
  const file = path.resolve(root, rel);
  if (file !== root && !file.startsWith(root + path.sep)) return null;
  try {
    if (fs.statSync(file).isFile()) return file;
  } catch {
    return null;
  }
  return null;
}

function installFile(pathname) {
  let decoded;
  try {
    decoded = decodeURIComponent(pathname);
  } catch {
    return null;
  }
  if (decoded === "/manifest.webmanifest") {
    const file = checkoutFile("icons", "manifest.webmanifest");
    return file && { file, type: "application/manifest+json", cache: "public, max-age=3600" };
  }
  if (decoded === "/notification-service-worker.js") {
    const file = checkoutFile("static/js", "notification-service-worker.js");
    return (
      file && {
        file,
        type: "text/javascript; charset=utf-8",
        cache: "no-cache, no-store, must-revalidate",
        worker: "/",
      }
    );
  }
  const prefixes = [
    ["/icons/", "icons"],
    ["/sounds/", "sounds"],
  ];
  for (const [prefix, folder] of prefixes) {
    if (!decoded.startsWith(prefix)) continue;
    const file = checkoutFile(folder, decoded.slice(prefix.length));
    if (!file) return null;
    const ext = path.extname(file).toLowerCase();
    const type = INSTALL_TYPES[ext];
    if (!type) return null;
    const cache = ext === ".ico" ? "no-cache" : "public, max-age=604800";
    return { file, type, cache };
  }
  return null;
}

// A scratch folder for one short Rust server. It is made in the temp folder of the machine
// (`os.tmpdir()`): `/private/tmp` exists on macOS only, and the tests of the proxy run on Linux in CI.
function scratchDir() {
  return fs.mkdtempSync(path.join(os.tmpdir(), "aiia-shell-"));
}

// Remove the folder when the server has stopped. A server that is still stopping can write a last
// file; then the folder stays, and the system cleans the temp folder later.
function dropScratch(work) {
  try {
    fs.rmSync(work, { recursive: true, force: true, maxRetries: 3 });
  } catch {
    // see above
  }
}

// The shell of the page this checkout serves. The oracle HTML is the old page: it has none of
// the markup the current page draws, and its static files stop at the frozen tag.
export async function renderCurrentPage(lang = "auto") {
  const work = scratchDir();
  try {
    const rust = await startRust({ work, language: lang });
    try {
      const response = await fetch(`${rust.base}/`);
      const html = await response.text();
      const csp = response.headers.get("content-security-policy") || "";
      if (response.status !== 200) throw new Error(`the Rust page answered ${response.status}`);
      if (!/nonce-[A-Za-z0-9_-]+/.test(csp)) throw new Error("the Rust page has no CSP nonce");
      return { html, csp };
    } finally {
      rust.stop();
    }
  } finally {
    dropScratch(work);
  }
}

// The offline page of this checkout, as the Rust server sends it: the bytes and the headers. The
// frozen oracle has the old page (another look, no animation), and the page under test must get the
// current one when the worker keeps it. The page and the CSP header belong together (the header
// holds the nonce that the markup uses), so both are kept as the server sent them. A Rust server
// starts for this and stops at once, as it does for `renderCurrentPage`. The answer is read once
// for each process.
const NOT_REPLAYED = new Set(["connection", "content-encoding", "content-length", "date", "keep-alive", "transfer-encoding"]);
let CURRENT_OFFLINE = null;
export function currentOfflinePage() {
  if (!CURRENT_OFFLINE) {
    CURRENT_OFFLINE = (async () => {
      const work = scratchDir();
      try {
        const rust = await startRust({ work });
        try {
          const response = await fetch(`${rust.base}/offline.html`);
          if (response.status !== 200) throw new Error(`the Rust offline page answered ${response.status}`);
          const body = Buffer.from(await response.arrayBuffer());
          const headers = {};
          for (const [name, value] of response.headers) if (!NOT_REPLAYED.has(name)) headers[name] = value;
          if (!/nonce-[A-Za-z0-9_-]+/.test(headers["content-security-policy"] || "")) throw new Error("the Rust offline page has no CSP nonce");
          return { body, headers };
        } finally {
          rust.stop();
        }
      } finally {
        dropScratch(work);
      }
    })();
    CURRENT_OFFLINE.catch(() => {
      CURRENT_OFFLINE = null;
    });
  }
  return CURRENT_OFFLINE;
}

// ---- the proxy -----------------------------------------------------------------------------

// A server in front of `backend` ({ port }). Returns { state, port, base, close, hold }.
//   state.shells: name -> { html, csp }. `GET /` answers the shell named by `state.variant`. When
//     there is none, `/` goes to the backend.
//   state.log: every request, as { method, path, search }.
//   state.streams: every event stream (`/api/events`) that the proxy passed through, as
//     { path, openedAt, endedAt, by }. `by` is null while the stream is open, then `browser` (the
//     browser closed the line first), `backend end` (the backend finished the answer), `backend
//     close` or `backend cut` (the backend closed the line, with the answer complete or not).
//     A console line about an interrupted stream is read against it.
//   state.patches: path -> (json) => json. The answer of the backend for that path is read as
//     JSON and replaced by the result.
//   hold(path): the answers for `path` wait until the returned function is called. The request
//     reaches the proxy and waits, as a slow network makes it wait.
//   serveWasm: serve the WebAssembly files of `wasmDir` here. Pass false when the backend serves
//     them itself, as the Rust server does.
//   serveProduct: answer `/static/` and the install files from this checkout when the file
//     exists, and `/offline.html` as a Rust server sends it (the page of the oracle, when no Rust
//     server starts). The page under test needs the files the current page added after the frozen
//     oracle, and the offline page that the worker keeps must be the current one (the oracle has
//     the old look and no animation). The install files use the headers of the product server. A
//     missing file still goes to the oracle, so a 404 page stays the one the old page gets.
//     Leave it off for a proxy in front of the old page, so that page still gets the oracle files.
export function startProxy(backend, { wasmDir = WASM_DIR, serveWasm = true, serveProduct = false } = {}) {
  const state = { shells: new Map(), variant: "auto", log: [], streams: [], gates: new Map(), patches: new Map() };
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, "http://localhost");
    state.log.push({ method: req.method, path: url.pathname, search: url.search });
    const shell = url.pathname === "/" ? state.shells.get(state.variant) : undefined;
    if (shell) {
      res.writeHead(200, {
        "content-type": "text/html; charset=utf-8",
        "content-security-policy": shell.csp,
        "cache-control": "no-store",
      });
      res.end(shell.html);
      return;
    }
    if (serveWasm && WASM_FILES[url.pathname]) {
      const body = fs.readFileSync(path.join(wasmDir, path.basename(url.pathname)));
      res.writeHead(200, {
        "content-type": WASM_FILES[url.pathname],
        "content-length": body.length,
        "cache-control": "no-store",
        "x-content-type-options": "nosniff",
      });
      res.end(body);
      return;
    }
    const serveCurrent = () => {
      // The page under test is the current one. The frozen oracle does not have the files that
      // page added after `python-oracle-final`, so those requests are answered from this checkout.
      // A hold still waits, and a patch still rewrites a JSON file, as it does for the oracle.
      if (!serveProduct || (req.method !== "GET" && req.method !== "HEAD")) return false;
      const install = installFile(url.pathname);
      if (install) {
        const body = fs.readFileSync(install.file);
        const headers = {
          "content-type": install.type,
          "content-length": body.length,
          "cache-control": install.cache,
          "x-content-type-options": "nosniff",
        };
        if (install.worker) headers["service-worker-allowed"] = install.worker;
        res.writeHead(200, headers);
        res.end(req.method === "HEAD" ? undefined : body);
        return true;
      }
      if (!url.pathname.startsWith("/static/")) return false;
      const file = productAsset(url.pathname);
      if (!file) return false;
      let body = fs.readFileSync(file);
      const patch = state.patches.get(url.pathname);
      if (patch) {
        try {
          body = Buffer.from(JSON.stringify(patch(JSON.parse(body.toString("utf8")))));
        } catch {
          res.writeHead(502);
          res.end();
          return true;
        }
      }
      res.writeHead(200, {
        "content-type": assetType(file),
        "content-length": body.length,
        "cache-control": "no-store",
        "x-content-type-options": "nosniff",
      });
      res.end(req.method === "HEAD" ? undefined : body);
      return true;
    };
    const toBackend = () => {
      if (serveCurrent()) return;
      // A patched path is answered in plain text, so that the patch can read the JSON.
      const patch = state.patches.get(url.pathname);
      const headers = { ...req.headers, host: `127.0.0.1:${backend.port}` };
      if (patch) delete headers["accept-encoding"];
      const proxied = http.request(
        { host: "127.0.0.1", port: backend.port, method: req.method, path: req.url, headers },
        (answer) => {
          if (!patch) {
            res.writeHead(answer.statusCode, answer.headers);
            answer.pipe(res);
            // A backend that dies in the middle of an answer breaks the line to the browser too,
            // as a network would. Without this a cut event stream stays open for the browser.
            answer.on("close", () => {
              if (!answer.complete) res.destroy();
            });
            if (url.pathname === "/api/events") {
              const stream = { path: req.url, openedAt: Date.now(), endedAt: null, by: null };
              state.streams.push(stream);
              const ended = (by) => {
                if (stream.by === null) Object.assign(stream, { by, endedAt: Date.now() });
              };
              res.on("close", () => ended("browser"));
              answer.on("end", () => ended("backend end"));
              answer.on("close", () => ended(answer.complete ? "backend close" : "backend cut"));
            }
            return;
          }
          const chunks = [];
          answer.on("data", (chunk) => chunks.push(chunk));
          answer.on("end", () => {
            const body = Buffer.from(JSON.stringify(patch(JSON.parse(Buffer.concat(chunks).toString("utf8")))));
            res.writeHead(answer.statusCode, { ...answer.headers, "content-length": body.length });
            res.end(body);
          });
        },
      );
      proxied.on("error", () => {
        res.writeHead(502);
        res.end();
      });
      req.pipe(proxied);
    };
    const forward = () => {
      // The offline page is a template that the server renders, so it is not a file of this checkout
      // that the proxy could read. It comes from a Rust server (`currentOfflinePage`). Where no Rust
      // server starts (no binary), the page of the oracle stays, as it was before this branch.
      if (serveProduct && (req.method === "GET" || req.method === "HEAD") && url.pathname === "/offline.html") {
        currentOfflinePage().then(({ body, headers }) => {
          res.writeHead(200, { ...headers, "content-length": body.length });
          res.end(req.method === "HEAD" ? undefined : body);
        }, toBackend);
        return;
      }
      toBackend();
    };
    const gate = state.gates.get(url.pathname);
    if (gate) gate.then(forward);
    else forward();
  });
  const hold = (pathname) => {
    let release;
    state.gates.set(
      pathname,
      new Promise((resolve) => {
        release = resolve;
      }),
    );
    return () => {
      state.gates.delete(pathname);
      release();
    };
  };
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      resolve({ state, port, base: `http://127.0.0.1:${port}`, close: () => server.close(), hold });
    });
  });
}

// ---- the page ------------------------------------------------------------------------------

// K-02: what the Rust pages of this process printed. `trackPage` keeps the logs of a page, and
// `openPage` calls it for each page it opens. A page that printed a line that starts with `[aiia]`
// is a Rust page, since the old page prints none. A Rust page that prints no such line (the offline
// page, a page that cannot start) says so with `{ rust: true }`. When the process ends, one line
// says how many console errors, console warnings and page errors of the Rust pages no check
// allowed, and `tools/browser/run-all.sh` shows it under the result of the script.
//
// A script allows a line that it provokes on purpose (a failure that the test injects, a line that
// the old page prints too). The three ways go from wide to narrow, and a script takes the narrowest
// that fits:
//   allowNoise(pattern, reason)          every Rust page of the process
//   allowNoiseIn(logs, pattern, reason)  the one page that `logs` belongs to
//   explainNoise(reason, explain)        the lines of a page that `explain(logs)` returns
// The lines that an allowance covered are printed at the end with its reason, so the log shows
// what each allowance hid.
const OPENED = [];
const PAGE_LOGS = new Map(); // page -> logs, for the pages that `trackPage` keeps
const ALLOWED_NOISE = [];
const EXPLAINERS = [];

export function allowNoise(pattern, reason) {
  ALLOWED_NOISE.push({ pattern, reason });
}

export function allowNoiseIn(logs, pattern, reason) {
  if (!logs.allowed) logs.allowed = [];
  logs.allowed.push({ pattern, reason });
}

// `explain(logs)` returns the entries of `logs.console` that the test explains, for example the
// lines that the answers of a limited route cause, as many as there were answers.
export function explainNoise(reason, explain) {
  EXPLAINERS.push({ reason, explain });
}

// The harness opens its contexts with `serviceWorkers: "block"`, and the page says so once for each
// load. The line comes from the harness, so no check has to name it.
allowNoise(/Service Worker registration blocked by Playwright/, "the contexts of the harness block service workers");

// A headless page has had no gesture that unlocks audio, so the sound code says that it tries the
// fallback. The old page prints the same line.
allowNoise(/^Audio context not initialized; trying fallback$/, "no gesture has unlocked audio in a headless page, and the old page prints the same line");

// The reason why K-02 allows `entry` of a page, or null. `explained` is what each explainer named
// for that page.
function allowanceOf(logs, entry, explained) {
  const text = noiseText(entry);
  const wide = ALLOWED_NOISE.find((item) => item.pattern.test(text));
  if (wide) return wide.reason;
  const own = (logs.allowed || []).find((item) => item.pattern.test(text));
  if (own) return own.reason;
  const named = explained.find((item) => item.lines.has(entry));
  return named ? named.reason : null;
}

process.on("exit", () => {
  const rustPages = OPENED.filter((logs) => logs.rust || logs.console.some((entry) => entry.text.startsWith("[aiia]")));
  if (rustPages.length === 0) return;
  let errors = 0;
  let warnings = 0;
  let allowed = 0;
  let pageErrors = 0;
  const groups = new Map();
  const covered = new Map();
  const fold = (line) => line.replace(/\s+/g, " ").replace(/\d+/g, "#").slice(0, 260);
  const bump = (map, key) => map.set(key, (map.get(key) || 0) + 1);
  for (const logs of rustPages) {
    const explained = EXPLAINERS.map((item) => ({ reason: item.reason, lines: new Set(item.explain(logs)) }));
    for (const entry of logs.console) {
      if (entry.type !== "error" && entry.type !== "warning") continue;
      const reason = allowanceOf(logs, entry, explained);
      if (reason !== null) {
        allowed += 1;
        bump(covered, `${reason}\u0000${fold(`${entry.type}: ${noiseText(entry)}`)}`);
      } else {
        if (entry.type === "error") errors += 1;
        else warnings += 1;
        bump(groups, fold(`${entry.type}: ${noiseText(entry)}`));
      }
    }
    pageErrors += logs.errors.length;
    for (const error of logs.errors) bump(groups, `page error: ${fold(String(error).split("\n")[0])}`);
  }
  // The lines that an engine writes and no page controls (see `LEFT_OUT`) never reached a log. The
  // line says how many pages of each kind had them. A line with `parity` is bound by the other pages:
  // a Rust page that prints more of it on one page than the other pages do counts as a warning.
  const rustSet = new Set(rustPages);
  const leftOut = [];
  for (const item of LEFT_OUT) {
    if (item.count === 0) continue;
    const kinds = { Rust: [], other: [] };
    for (const [page, seen] of LEFT_PAGES) {
      const n = seen.get(item) || 0;
      if (n > 0) kinds[rustSet.has(PAGE_LOGS.get(page)) ? "Rust" : "other"].push(n);
    }
    const bound = item.parity ? Math.max(1, ...kinds.other) : null;
    const most = Math.max(0, ...kinds.Rust);
    if (bound !== null && most > bound) {
      warnings += 1;
      bump(groups, `warning: left out in ${item.engine} (${item.reason}): a Rust page printed ${most} lines, and a Rust page may print ${bound}`);
    }
    leftOut.push({ item, kinds, bound });
  }
  // The lines come first, most frequent first with digits folded, so that the summary stays the
  // last `K-02` line of the log.
  for (const [line, count] of [...groups].sort((a, b) => b[1] - a[1]).slice(0, 15)) console.log(`K-02 not allowed x${count}: ${line}`);
  for (const { item, kinds, bound } of leftOut) {
    const show = (list) => `${list.length} pages, ${list.reduce((sum, n) => sum + n, 0)} lines, at most ${Math.max(0, ...list)} on one page`;
    const limit = bound === null ? "" : `; a Rust page may print ${bound} on one page`;
    console.log(`K-02 left out in ${item.engine} x${item.count} (${item.reason}): Rust pages: ${show(kinds.Rust)}; other pages: ${show(kinds.other)}${limit}`);
  }
  // What each allowance hid, so that a reader can see whether it hid more than its reason says.
  for (const [key, count] of [...covered].sort((a, b) => b[1] - a[1]).slice(0, 40)) {
    const [reason, line] = key.split("\u0000");
    console.log(`K-02 allowed x${count} (${reason}): ${line}`);
  }
  console.log(`K-02 Rust-page console: ${errors} errors, ${warnings} warnings and ${pageErrors} page errors that no check allowed; ${allowed} lines allowed; ${rustPages.length} Rust pages`);
});

// Keep the console entries, the page errors and the failed requests of `page` in a new `logs`,
// which K-02 reads. `rust: true` says that the page is a Rust page even when it prints no line
// that starts with `[aiia]`. `onEntry` sees each console entry as it comes.
export function trackPage(page, { rust = false, onEntry = null } = {}) {
  const logs = { console: [], errors: [], failed: [], rust };
  OPENED.push(logs);
  PAGE_LOGS.set(page, logs);
  onConsole(page, (entry) => {
    logs.console.push(entry);
    if (onEntry) onEntry(entry);
  });
  page.on("pageerror", (error) => logs.errors.push(String(error)));
  page.on("requestfailed", (request) =>
    logs.failed.push({ url: request.url(), error: request.failure() && request.failure().errorText }),
  );
  return logs;
}

// Open `url` in a new page of `context`. Returns { page, logs } where `logs` collects the console
// messages, the page errors and the failed requests. Unless `waitStarted` is false, the call
// waits up to `timeoutMs` for the console line `[aiia] started` and fails without it.
export async function openPage(context, url, { waitStarted = true, timeoutMs = 20000, rust = false } = {}) {
  const page = await context.newPage();
  let markStarted;
  const started = new Promise((resolve) => {
    markStarted = resolve;
  });
  const logs = trackPage(page, {
    rust,
    onEntry: (entry) => {
      if (entry.text.startsWith("[aiia] started")) markStarted(entry.text);
    },
  });
  await page.goto(url, { waitUntil: "load" });
  if (waitStarted) {
    const winner = await Promise.race([started, sleep(timeoutMs).then(() => null)]);
    if (!winner) throw new Error(`the page did not start: ${JSON.stringify(logs)}`);
  }
  return { page, logs };
}

// The oracle, the shell of the language `lang` and the proxy in front, ready for a page. The
// caller closes both with `stop()`. `site.base` is the page with the WebAssembly loader,
// `oracle.base` is the page with the old scripts.
export async function startSite({ work, lang = "auto", prompt, options, env } = {}) {
  const manifest = wasmManifest();
  const oracle = await startOracle({ work, prompt, options, env });
  try {
    const site = await startProxy(oracle, { serveProduct: true });
    await oracle.render(lang);
    const { html, csp } = await renderCurrentPage(lang);
    site.state.shells.set("auto", makeShell(html, csp, manifest.version));
    return {
      oracle,
      site,
      version: manifest.version,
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
