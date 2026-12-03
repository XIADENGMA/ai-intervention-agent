// Run `rust-server.test.js` in a real VS Code, against the Rust Web UI.
//
//   node tools/vscode-connect/host/run.mjs [--dry-run] [--vscode-path PATH] [--version V]
//
// What it does, in order:
//   1. starts the Rust binary with a state dir, a home, a temp dir and a port of its own, and a
//      config that turns off the desktop notification, so that the run does not pop up anything;
//   2. builds an extension folder from packages/vscode, which stays as it is: the files that the
//      .vsix holds, copied, and `dist` from `tsc -p . --outDir`;
//   3. writes the user settings of a fresh VS Code profile, with serverUrl set to the server;
//   4. writes the Mocha configuration for `@vscode/test-cli`, which points at the extension
//      folder, the profile, the test file and the server;
//   5. starts VS Code through `@vscode/test-cli` and prints what it prints, without the lines that
//      the host tests of the extension already hide.
//
// `--dry-run` does steps 1 to 4, checks every piece (the syntax of the test file, the shape of the
// configuration, the extension folder, the server) and stops before it starts VS Code. Nothing is
// downloaded and no window opens.
//
// `--vscode-path PATH` (or AIIA_VSCODE_PATH) uses a VS Code that is already installed, such as
// `/Applications/Visual Studio Code.app/Contents/MacOS/Electron`. Without it, test-cli downloads
// VS Code 1.110.0, the version that packages/vscode/.vscode-test.mjs names, into a cache that
// the next run reuses (`AIIA_VSC_CACHE`).
//
// Nothing is deleted. The folders of a run stay below /private/tmp for a look afterwards.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import Module, { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { runFiltered } from "../../../scripts/run_vscode_host_tests.mjs";
import { EXT_DIR, Story, api, startServer } from "../lib.mjs";
import { findTsc } from "../ext.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const TEST_FILE = path.join(HERE, "rust-server.test.js");
const DEFAULT_VERSION = "1.110.0";

// The files that the .vsix holds, as in scripts/package_vscode_vsix.mjs (`dist` is built here).
const PACKAGED = [
  "package.json",
  "webview-state.js",
  "webview-ui.js",
  "slash-commands.js",
  "webview-helpers.js",
  "webview-notify-core.js",
  "webview-settings-ui.js",
  "i18n.js",
  "prism-bootstrap.js",
  "webview.css",
  "tri-state-panel.js",
  "tri-state-panel-loader.js",
  "tri-state-panel-bootstrap.js",
  "tri-state-panel.css",
  "vendor",
  "activity-icon.svg",
  "icon.png",
  "icon.svg",
  "lottie",
  "mathjax",
  "lottie.min.js",
  "marked.min.js",
  "prism.min.css",
  "prism.min.js",
  "code-highlight.js",
  "prism-components",
  "locales",
  "l10n",
  "package.nls.json",
  "package.nls.zh-cn.json",
  "package.nls.zh-tw.json",
];

function parseArgs(argv) {
  const args = { dryRun: false, vscodePath: process.env.AIIA_VSCODE_PATH || "", version: DEFAULT_VERSION };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === "--dry-run") args.dryRun = true;
    else if (arg === "--vscode-path") args.vscodePath = argv[++index];
    else if (arg === "--version") args.version = argv[++index];
    else throw new Error(`unknown argument ${arg}`);
  }
  return args;
}

// The extension folder: a copy of what the .vsix holds, so that packages/vscode is never written.
function buildExtensionFolder(root) {
  const folder = path.join(root, "extension");
  fs.mkdirSync(folder, { recursive: true });
  for (const name of PACKAGED) {
    const from = path.join(EXT_DIR, name);
    if (fs.existsSync(from)) fs.cpSync(from, path.join(folder, name), { recursive: true });
  }
  const dist = path.join(folder, "dist");
  const prebuilt = process.env.AIIA_VSC_BUILD;
  if (prebuilt && fs.existsSync(path.join(prebuilt, "extension.js"))) {
    fs.cpSync(prebuilt, dist, { recursive: true });
  } else {
    const tsc = findTsc();
    if (!tsc) throw new Error("no tsc: run `npm ci` in packages/vscode, then try again");
    const built = spawnSync(tsc, ["-p", ".", "--outDir", dist], { cwd: EXT_DIR, encoding: "utf8", timeout: 600000 });
    if (built.status !== 0) throw new Error(`tsc -p . failed with ${built.status}\n${built.stdout}\n${built.stderr}`);
  }
  return folder;
}

// The user settings of the fresh profile. serverUrl points at the server from the first moment,
// and the rest keeps VS Code quiet: no telemetry, no update check, no welcome page, no trust prompt.
function writeProfile(userData, serverUrl) {
  const settings = path.join(userData, "User", "settings.json");
  fs.mkdirSync(path.dirname(settings), { recursive: true });
  const content = {
    "ai-intervention-agent.serverUrl": serverUrl,
    "telemetry.telemetryLevel": "off",
    "update.mode": "none",
    "extensions.autoCheckUpdates": false,
    "extensions.autoUpdate": false,
    "workbench.startupEditor": "none",
    "security.workspace.trust.enabled": false,
  };
  fs.writeFileSync(settings, `${JSON.stringify(content, null, 2)}\n`);
}

// The Mocha configuration for `@vscode/test-cli`, as a plain object: `defineConfig` only returns
// what it gets, and a file below /private/tmp cannot import `@vscode/test-cli`.
function writeConfig({ configDir, folder, userData, workspace, server, args }) {
  const config = {
    files: TEST_FILE,
    version: args.version,
    extensionDevelopmentPath: folder,
    workspaceFolder: workspace,
    launchArgs: [`--user-data-dir=${userData}`],
    env: { AIIA_VSC_SERVER_URL: server.base, AIIA_VSC_SERVER_LOG: path.join(path.dirname(server.state), "server.log") },
    mocha: { ui: "tdd", timeout: 180000 },
  };
  if (args.vscodePath) config.useInstallation = { fromPath: args.vscodePath };
  fs.mkdirSync(configDir, { recursive: true });
  const file = path.join(configDir, ".vscode-test.mjs");
  fs.writeFileSync(file, `export default ${JSON.stringify(config, null, 2)};\n`);
  return { file, config };
}

// Load the test file the way Mocha does, with stand-ins for `vscode` and for the Mocha globals, and
// list what it registers. A file that loads and registers nothing would pass a syntax check and
// then run no test in VS Code.
function registeredBy(file) {
  const found = { suites: [], setups: 0, tests: [] };
  const require = createRequire(import.meta.url);
  const originalLoad = Module._load;
  const context = { timeout() {} };
  globalThis.suite = (name, body) => {
    found.suites.push(name);
    body.call(context);
  };
  globalThis.suiteSetup = () => {
    found.setups += 1;
  };
  globalThis.test = (name) => {
    found.tests.push(name);
  };
  Module._load = function load(request, ...rest) {
    return request === "vscode" ? {} : originalLoad.call(this, request, ...rest);
  };
  try {
    require(file);
  } finally {
    Module._load = originalLoad;
    delete globalThis.suite;
    delete globalThis.suiteSetup;
    delete globalThis.test;
  }
  return found;
}

// What a dry run checks, so that a run that starts VS Code does not fail on something simple.
async function dryRun({ file, config, folder, server, cliBin, userData }) {
  const syntax = spawnSync(process.execPath, ["--check", TEST_FILE], { encoding: "utf8" });
  assert.equal(syntax.status, 0, `the test file has a syntax error:\n${syntax.stderr}`);
  const found = registeredBy(TEST_FILE);
  assert.equal(found.suites.length, 1, `suites: ${found.suites}`);
  assert.equal(found.setups, 1);
  assert.equal(found.tests.length, 3, `tests: ${found.tests}`);
  console.log(`test file loads: suite "${found.suites[0]}" with ${found.tests.length} tests`);
  for (const name of found.tests) console.log(`  - ${name}`);

  const loaded = (await import(`${pathToFileURL(file).href}?dry=${Date.now()}`)).default;
  assert.deepEqual(Object.keys(loaded).sort(), Object.keys(config).sort(), "the configuration lost a key on the way");
  assert.ok(fs.existsSync(loaded.files), `the test file ${loaded.files} is missing`);
  assert.ok(path.isAbsolute(loaded.files) && path.isAbsolute(loaded.extensionDevelopmentPath), "test-cli reads a relative path against the config folder, so use absolute ones");
  assert.equal(loaded.mocha.ui, "tdd", "the suite uses suite() and test()");

  const manifest = JSON.parse(fs.readFileSync(path.join(folder, "package.json"), "utf8"));
  assert.equal(manifest.main, "./dist/extension.js");
  assert.ok(fs.existsSync(path.join(folder, manifest.main)), `the extension folder has no ${manifest.main}`);
  for (const name of PACKAGED) {
    if (fs.existsSync(path.join(EXT_DIR, name))) assert.ok(fs.existsSync(path.join(folder, name)), `the extension folder lacks ${name}`);
  }
  const settings = JSON.parse(fs.readFileSync(path.join(userData, "User", "settings.json"), "utf8"));
  assert.equal(settings["ai-intervention-agent.serverUrl"], server.base);

  assert.ok(fs.existsSync(cliBin), `@vscode/test-cli has no ${cliBin}: run npm ci in packages/vscode`);
  const health = await api(server.base, "GET", "/api/health");
  assert.equal(health.status, 200);
  const config2 = await api(server.base, "GET", "/api/get-notification-config");
  assert.equal(config2.json.config.macos_native_enabled, false, "the server would raise a desktop notification during the run");
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const story = new Story("real-vscode");
  // A short path: the IPC socket of VS Code lives in the user data dir, and macOS allows 104 bytes.
  const short = fs.mkdtempSync("/private/tmp/aiia-vscr-");
  const userData = path.join(short, "ud");
  const workspace = path.join(short, "workspace");
  fs.mkdirSync(workspace, { recursive: true });
  // The download of VS Code is kept between runs, in the folder that holds the configuration.
  const cache = process.env.AIIA_VSC_CACHE || "/private/tmp/aiia-vscode-connect/real-cache";
  const configDir = path.join(cache, "config");

  let exitCode = 1;
  try {
    const server = await startServer("rust", {
      story,
      config: (text) => text.replace(/^macos_native_enabled = .*$/m, "macos_native_enabled = false"),
    });
    const folder = buildExtensionFolder(short);
    writeProfile(userData, server.base);
    const { file, config } = writeConfig({ configDir, folder, userData, workspace, server, args });
    const require = createRequire(import.meta.url);
    const cliBin = path.join(path.dirname(require.resolve("@vscode/test-cli")), "bin.mjs");

    console.log(`server:           ${server.base}`);
    console.log(`server log:       ${path.join(path.dirname(server.state), "server.log")}`);
    console.log(`extension folder: ${folder}`);
    console.log(`user data:        ${userData}`);
    console.log(`configuration:    ${file}`);
    console.log(`command:          ${process.execPath} ${cliBin} --config ${file}`);

    if (args.dryRun) {
      await dryRun({ file, config, folder, server, cliBin, userData });
      console.log("dry run ok: nothing started VS Code");
      exitCode = 0;
    } else {
      exitCode = await runFiltered(process.execPath, [cliBin, "--config", file], { cwd: configDir, env: { ...process.env } });
    }
  } catch (error) {
    console.error(String(error && error.stack ? error.stack : error));
    console.error(story.logs());
  } finally {
    await story.close();
  }
  process.exit(exitCode);
}

await main();
