// Shared pieces for the browser tests and the dev server of the Rust page.
//
// The Rust server sends the page itself. `startRust` starts it, and the server answers `/` with
// the loader of the WebAssembly page and serves the three files. A script that needs no Python
// uses `startRust` alone.
//
// A script that compares the old page with the new one needs the Python oracle too. It needs
// three things:
//   1. a backend that answers the API: the Python oracle;
//   2. the HTML shell of the page with the loader of the WebAssembly page in place of the old
//      scripts (the oracle serves the old page, so the shell is a copy);
//   3. a proxy in front of the backend that serves the shell and the WebAssembly files, passes
//      everything else through, and can hold an answer back or rewrite its JSON.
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

import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

export const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
export const WASM_DIR = path.join(REPO, "crates/ai-intervention-agent/assets/wasm");
export const FIXED_NONCE = "aiiaBrowserTestNonce";

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// The Playwright package of `PLAYWRIGHT_DIR`.
export function loadPlaywright() {
  const dir = process.env.PLAYWRIGHT_DIR || "/private/tmp/aiia-pw";
  if (!fs.existsSync(path.join(dir, "package.json"))) {
    throw new Error(`no Playwright in ${dir}: mkdir -p ${dir} && cd ${dir} && npm i playwright@1.64.0`);
  }
  return createRequire(path.join(dir, "package.json"))("playwright");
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
// Two lines of Firefox are left out, and the number of lines left out is printed with K-02.
//   - The notification manager makes its AudioContext when the page starts, before any gesture.
//     The old page does it (`notification-manager.js`), the Rust page does it at the same moment
//     (S8 checks that), and Firefox says so for each page. Chromium and WebKit print nothing.
//   - The Juggler of the harness says once that it forced a layout.
const PLACE = / \{file: "[^"]*" line: \d+\}\]$/;
const LEFT_OUT = [
  {
    engine: "firefox",
    pattern: /^\[JavaScript Warning: "An AudioContext was prevented from starting automatically\. It must be created or resumed after a user gesture on the page\."/,
    reason: "the AudioContext that both pages make at the start",
    count: 0,
  },
  {
    engine: "firefox",
    pattern: /^\[JavaScript Warning: "Layout was forced before the page was fully loaded\./,
    reason: "the layout that the Juggler of the harness forces",
    count: 0,
  },
];

export const engineOf = (page) => page.context().browser().browserType().name();

// `{ type, text }` of a console message as the checks read it, or null for a line that is left
// out. The text of a Firefox line has no place.
export function consoleEntry(engine, message) {
  let text = message.text();
  if (engine === "firefox") text = text.replace(PLACE, "]");
  const left = LEFT_OUT.find((item) => item.engine === engine && item.pattern.test(text));
  if (left) {
    left.count += 1;
    return null;
  }
  return { type: message.type(), text };
}

// Hand each console entry of `page` to `handler`, as `consoleEntry` makes it.
export function onConsole(page, handler) {
  const engine = engineOf(page);
  page.on("console", (message) => {
    const entry = consoleEntry(engine, message);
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
// The process runs in the oracle folder with `PYTHONPATH` set to its `src`.
// Returns { port, base, state, configPath, render(lang), setLanguage(lang), stop() }.
export async function startOracle({ work, prompt = "# Hello", options = "A|||B", env = {}, host, edit } = {}) {
  const root = oracleRoot();
  const python = oraclePython(root);
  if (!work) throw new Error("startOracle needs a work directory");
  const port = await freePort();
  const state = path.join(work, "oracle-state");
  const home = path.join(work, "oracle-home");
  fs.mkdirSync(home, { recursive: true });
  fs.mkdirSync(state, { recursive: true });
  if (edit) {
    fs.writeFileSync(path.join(state, "config.toml"), edit(fs.readFileSync(path.join(REPO, "config.toml.default"), "utf8")));
  }
  const child = spawn(
    python,
    ["tools/golden/serve.py", state, "--prompt", prompt, "--predefined-options", options, "--port", String(port), ...(host ? ["--host", host] : [])],
    {
      cwd: root,
      env: { ...process.env, HOME: home, PYTHONPATH: path.join(root, "src"), PYTHONDONTWRITEBYTECODE: "1", ...env },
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

// ---- the proxy -----------------------------------------------------------------------------

// A server in front of `backend` ({ port }). Returns { state, port, base, close, hold }.
//   state.shells: name -> { html, csp }. `GET /` answers the shell named by `state.variant`. When
//     there is none, `/` goes to the backend.
//   state.log: every request, as { method, path, search }.
//   state.patches: path -> (json) => json. The answer of the backend for that path is read as
//     JSON and replaced by the result.
//   hold(path): the answers for `path` wait until the returned function is called. The request
//     reaches the proxy and waits, as a slow network makes it wait.
//   serveWasm: serve the WebAssembly files of `wasmDir` here. Pass false when the backend serves
//     them itself, as the Rust server does.
export function startProxy(backend, { wasmDir = WASM_DIR, serveWasm = true } = {}) {
  const state = { shells: new Map(), variant: "auto", log: [], gates: new Map(), patches: new Map() };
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
    const forward = () => {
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

// K-02: what the Rust pages of this process printed. `openPage` keeps the logs of each page it
// opens. A page that printed a line that starts with `[aiia]` is a Rust page, since the old page
// prints none. When the process ends, one line says how many console errors, console warnings and
// page errors of the Rust pages no check allowed, and `tools/browser/run-all.sh` shows it under
// the result of the script. A check that allows a line (a failure that the test injects, a line
// that the old page prints too) calls `allowNoise`, which takes the line out of that count.
const OPENED = [];
const ALLOWED_NOISE = [];

export function allowNoise(pattern, reason) {
  ALLOWED_NOISE.push({ pattern, reason });
}

// The harness opens its contexts with `serviceWorkers: "block"`, and the page says so once for each
// load. The line comes from the harness, so no check has to name it.
allowNoise(/Service Worker registration blocked by Playwright/, "the contexts of the harness block service workers");

// A headless page has had no gesture that unlocks audio, so the sound code says that it tries the
// fallback. The old page prints the same line.
allowNoise(/^Audio context not initialized; trying fallback$/, "no gesture has unlocked audio in a headless page, and the old page prints the same line");

// Chromium and WebKit write this line for each request that fails, with the status or the network
// error after it. A script that makes the server fail or cuts the network on purpose allows it with
// its own reason. Firefox does not write it.
export const FAILED_LOAD = /^Failed to load resource: /;

process.on("exit", () => {
  const rustPages = OPENED.filter((logs) => logs.console.some((entry) => entry.text.startsWith("[aiia]")));
  if (rustPages.length === 0) return;
  let errors = 0;
  let warnings = 0;
  let allowed = 0;
  let pageErrors = 0;
  const groups = new Map();
  const note = (line) => {
    const key = line.replace(/\d+/g, "#").slice(0, 240);
    groups.set(key, (groups.get(key) || 0) + 1);
  };
  for (const logs of rustPages) {
    for (const entry of logs.console) {
      if (entry.type !== "error" && entry.type !== "warning") continue;
      if (ALLOWED_NOISE.some((item) => item.pattern.test(entry.text))) allowed += 1;
      else {
        if (entry.type === "error") errors += 1;
        else warnings += 1;
        note(`${entry.type}: ${entry.text}`);
      }
    }
    pageErrors += logs.errors.length;
    for (const error of logs.errors) note(`page error: ${String(error).split("\n")[0]}`);
  }
  // The lines come first, most frequent first with digits folded, so that the summary stays the
  // last `K-02` line of the log.
  for (const [line, count] of [...groups].sort((a, b) => b[1] - a[1]).slice(0, 15)) console.log(`K-02 not allowed x${count}: ${line}`);
  // The lines that an engine writes and no page controls (see `LEFT_OUT`) never reached a log.
  for (const item of LEFT_OUT) if (item.count > 0) console.log(`K-02 left out in ${item.engine} x${item.count}: ${item.reason}`);
  console.log(`K-02 Rust-page console: ${errors} errors, ${warnings} warnings and ${pageErrors} page errors that no check allowed; ${allowed} lines allowed; ${rustPages.length} Rust pages`);
});

// Open `url` in a new page of `context`. Returns { page, logs } where `logs` collects the console
// messages, the page errors and the failed requests. Unless `waitStarted` is false, the call
// waits up to `timeoutMs` for the console line `[aiia] started` and fails without it.
export async function openPage(context, url, { waitStarted = true, timeoutMs = 20000 } = {}) {
  const page = await context.newPage();
  const logs = { console: [], errors: [], failed: [] };
  OPENED.push(logs);
  let markStarted;
  const started = new Promise((resolve) => {
    markStarted = resolve;
  });
  onConsole(page, (entry) => {
    logs.console.push(entry);
    if (entry.text.startsWith("[aiia] started")) markStarted(entry.text);
  });
  page.on("pageerror", (error) => logs.errors.push(String(error)));
  page.on("requestfailed", (request) =>
    logs.failed.push({ url: request.url(), error: request.failure() && request.failure().errorText }),
  );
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
    const site = await startProxy(oracle);
    const { html, csp } = await oracle.render(lang);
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
