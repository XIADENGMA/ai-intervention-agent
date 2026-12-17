// The extension without VS Code.
//
// `compileExtension` builds `packages/vscode` with its own tool (`tsc -p .`, with the output moved
// out of the repository). `loadPure` imports the three modules that do not need `vscode`.
// `startExtension` runs the real `extension.js` and the real `webview.js` against a fake `vscode`
// and a fake `child_process`, so that the host code does what it does in VS Code and nothing
// reaches the machine of the person who runs the checks: no native notification, no editor.
//
// Nothing under `packages/vscode` changes. The fake only answers what the extension asks.

import { spawnSync } from "node:child_process";
import { EventEmitter } from "node:events";
import fs from "node:fs";
import Module, { createRequire } from "node:module";
import path from "node:path";

import { EXT_DIR, REPO, runRoot, tail } from "./lib.mjs";

// ---- the build -----------------------------------------------------------------------------

export function findTsc() {
  for (const dir of [path.join(REPO, "node_modules/.bin"), path.join(EXT_DIR, "node_modules/.bin")]) {
    const file = path.join(dir, "tsc");
    if (fs.existsSync(file)) return file;
  }
  return null;
}

// `tsc -p .` in `packages/vscode`, with `--outDir` pointing below `/private/tmp`, so that the
// repository gets no `dist` folder. A caller that has a build already (`AIIA_VSC_BUILD`, which
// `run.sh` sets) gets that one.
export function compileExtension(outDir = path.join(runRoot(), "ext-build")) {
  if (process.env.AIIA_VSC_BUILD && fs.existsSync(path.join(process.env.AIIA_VSC_BUILD, "extension.js"))) {
    placeRootFiles(process.env.AIIA_VSC_BUILD);
    return process.env.AIIA_VSC_BUILD;
  }
  const tsc = findTsc();
  if (!tsc) throw new Error("no tsc: run `npm ci` in packages/vscode, then try again");
  const result = spawnSync(tsc, ["-p", ".", "--outDir", outDir], { cwd: EXT_DIR, encoding: "utf8", timeout: 600000 });
  if (result.status !== 0) {
    throw new Error(`tsc -p . failed with ${result.status}\n${tail(`${result.stdout}\n${result.stderr}`, 6000)}`);
  }
  placeRootFiles(outDir);
  return outDir;
}

// In the shipped extension `dist/` sits beside the files of the package root, and the compiled `webview.js` reads
// one of them: `require("../strip-markdown.js")` (R1127). The build goes to a folder outside the repository, so the
// same file is copied next to that folder. Without it the host and the page stories die with "cannot find".
// The steps of `run.sh` call this at the same time, so a copy that is already right is left alone and a new copy
// goes in by a rename: no step reads a half-written file.
function placeRootFiles(buildDir) {
  const from = path.join(EXT_DIR, "strip-markdown.js");
  const to = path.join(path.dirname(path.resolve(buildDir)), "strip-markdown.js");
  if (fs.existsSync(to) && fs.readFileSync(to).equals(fs.readFileSync(from))) return;
  const part = `${to}.${process.pid}.part`;
  fs.copyFileSync(from, part);
  fs.renameSync(part, to);
}

// The modules of the extension that import nothing from `vscode`: the real SSE parser, the
// helper that drops a response body and the normalizer of the server URL.
export function loadPure(buildDir) {
  const load = createRequire(path.join(buildDir, "load.js"));
  return {
    sse: load("./sse-parser"),
    net: load("./net-utils"),
    serverUrl: load("./server-url"),
  };
}

// ---- the fake vscode -----------------------------------------------------------------------

const packageJson = () => JSON.parse(fs.readFileSync(path.join(EXT_DIR, "package.json"), "utf8"));

// The defaults that VS Code reads from `contributes.configuration` of `package.json`.
function settingDefaults() {
  const properties = packageJson().contributes?.configuration?.properties ?? {};
  return Object.fromEntries(Object.entries(properties).map(([key, spec]) => [key, spec.default]));
}

// `vscode.Uri` as far as the extension uses it. A URL with an empty path gets `/`, as in VS Code.
class Uri {
  constructor(scheme, authority, uriPath, query = "", fragment = "") {
    this.scheme = scheme;
    this.authority = authority;
    this.path = uriPath;
    this.query = query;
    this.fragment = fragment;
  }

  static file(file) {
    return new Uri("file", "", file);
  }

  static parse(value) {
    const url = new URL(String(value));
    return new Uri(url.protocol.slice(0, -1), url.host, url.pathname || "/", url.search.slice(1), url.hash.slice(1));
  }

  static joinPath(base, ...segments) {
    return new Uri(base.scheme, base.authority, path.posix.join(base.path, ...segments), base.query, base.fragment);
  }

  get fsPath() {
    return this.path;
  }

  with(change) {
    return new Uri(
      change.scheme ?? this.scheme,
      change.authority ?? this.authority,
      change.path ?? this.path,
      change.query ?? this.query,
      change.fragment ?? this.fragment,
    );
  }

  toString() {
    const query = this.query ? `?${this.query}` : "";
    const fragment = this.fragment ? `#${this.fragment}` : "";
    return `${this.scheme}://${this.authority}${this.path}${query}${fragment}`;
  }
}

// `vscode.l10n.t`: positional `{0}`, a record `{name}` or an options object.
function t(message, ...args) {
  let text = message;
  let values = args;
  if (message && typeof message === "object") {
    text = message.message;
    values = message.args ?? [];
  } else if (args.length === 1 && Array.isArray(args[0])) {
    values = args[0];
  }
  const record = values.length === 1 && values[0] && typeof values[0] === "object" && !Array.isArray(values[0]) ? values[0] : null;
  return String(text).replace(/\{([A-Za-z0-9_]+)\}/g, (whole, key) => {
    if (record) return key in record ? String(record[key]) : whole;
    const index = Number(key);
    return Number.isInteger(index) && index < values.length ? String(values[index]) : whole;
  });
}

const disposable = () => ({ dispose() {} });

// A `child_process` that never starts anything. A call is written down, and then it fails as if
// the program were not installed, which is how the extension sees a machine without the tool.
export function makeChildProcess(calls) {
  const missing = (file) => Object.assign(new Error(`spawn ${file} ENOENT (harness)`), { code: "ENOENT" });
  const fakeChild = () => {
    const child = new EventEmitter();
    child.stdout = new EventEmitter();
    child.stderr = new EventEmitter();
    child.stdin = { write() {}, end() {}, on() {} };
    child.kill = () => true;
    child.pid = 0;
    return child;
  };
  const stub = (file, args) => {
    calls.push({ file, args: Array.isArray(args) ? args : [] });
    const child = fakeChild();
    // A real `spawn` of a missing program reports on the child, and a caller without a listener
    // would crash. The extension has one for each call, so the fake reports the same way.
    setImmediate(() => child.emit("error", missing(file)));
    return child;
  };
  return {
    execFile(file, args, options, callback) {
      const done = typeof args === "function" ? args : typeof options === "function" ? options : callback;
      calls.push({ file, args: Array.isArray(args) ? args : [] });
      // `execFile` with a callback reports through the callback only.
      if (typeof done === "function") setImmediate(() => done(missing(file), "", ""));
      return fakeChild();
    },
    execFileSync(file, args) {
      calls.push({ file, args: Array.isArray(args) ? args : [] });
      throw missing(file);
    },
    execSync(command) {
      calls.push({ file: String(command), args: [] });
      throw missing(command);
    },
    spawn: stub,
    exec(command, options, callback) {
      return this.execFile(command, [], options, callback);
    },
  };
}

// Everything that the extension asks of `vscode`, with a record of what it did.
//   settings: values of `ai-intervention-agent.*` that win over the defaults of `package.json`.
//   language: `vscode.env.language`.
//   clipboard: what `vscode.env.clipboard.readText()` returns.
export function makeVscode({ settings = {}, language = "en", clipboard = "", focused = true } = {}) {
  const state = {
    lines: [],
    statusBars: [],
    statusMessages: [],
    notifications: [],
    registered: new Map(),
    executed: [],
    providers: new Map(),
    configListeners: [],
    windowListeners: [],
    external: [],
    nativeCalls: [],
    settings: { ...settingDefaults(), ...settings },
    clipboard,
    focused,
    language,
  };

  const showMessage = (kind) => (message, ...items) => {
    state.notifications.push({ kind, message: String(message), items: items.filter((item) => typeof item === "string") });
    return new Promise((resolve) => setImmediate(() => resolve(undefined)));
  };

  const vscode = {
    Uri,
    l10n: { t },
    StatusBarAlignment: { Left: 1, Right: 2 },
    ConfigurationTarget: { Global: 1, Workspace: 2, WorkspaceFolder: 3 },
    ProgressLocation: { Notification: 15, Window: 10, SourceControl: 1 },
    Disposable: class Disposable {
      constructor(callOnDispose) {
        this.callOnDispose = callOnDispose;
      }

      static from(...items) {
        return new vscode.Disposable(() => items.forEach((item) => item.dispose?.()));
      }

      dispose() {
        this.callOnDispose?.();
      }
    },
    env: {
      get language() {
        return state.language;
      },
      appName: "Visual Studio Code",
      clipboard: {
        readText: async () => state.clipboard,
        writeText: async (text) => {
          state.clipboard = String(text);
        },
      },
      asExternalUri: async (uri) => uri,
      openExternal: async (uri) => {
        state.external.push(String(uri));
        return true;
      },
    },
    workspace: {
      getConfiguration(section) {
        return {
          get(key, fallback) {
            const full = section ? `${section}.${key}` : key;
            return full in state.settings && state.settings[full] !== undefined ? state.settings[full] : fallback;
          },
          has: (key) => `${section}.${key}` in state.settings,
          async update(key, value) {
            state.settings[`${section}.${key}`] = value;
          },
        };
      },
      onDidChangeConfiguration(listener) {
        state.configListeners.push(listener);
        return disposable();
      },
      fs: { readFile: async (uri) => new Uint8Array(fs.readFileSync(uri.fsPath)) },
      openTextDocument: async (target) => ({ uri: target }),
    },
    window: {
      state: {
        get focused() {
          return state.focused;
        },
      },
      createOutputChannel: (name) => ({
        name,
        append() {},
        appendLine: (line) => state.lines.push(line),
        clear() {},
        show() {},
        hide() {},
        dispose() {},
      }),
      createStatusBarItem: () => {
        const item = {
          text: "",
          tooltip: "",
          command: undefined,
          visible: false,
          show() {
            item.visible = true;
          },
          hide() {
            item.visible = false;
          },
          dispose() {},
        };
        state.statusBars.push(item);
        return item;
      },
      setStatusBarMessage(text, timeout) {
        state.statusMessages.push({ text: String(text), timeout });
        return disposable();
      },
      onDidChangeWindowState(listener) {
        state.windowListeners.push(listener);
        return disposable();
      },
      registerWebviewViewProvider(viewType, provider) {
        state.providers.set(viewType, provider);
        return disposable();
      },
      showInformationMessage: showMessage("info"),
      showWarningMessage: showMessage("warning"),
      showErrorMessage: showMessage("error"),
      showTextDocument: async () => undefined,
      withProgress: async (_options, task) => task({ report() {} }, { isCancellationRequested: false, onCancellationRequested: disposable }),
    },
    commands: {
      registerCommand(name, handler) {
        state.registered.set(name, handler);
        return disposable();
      },
      async executeCommand(name, ...args) {
        state.executed.push({ name, args });
        const handler = state.registered.get(name);
        return handler ? handler(...args) : undefined;
      },
    },
  };
  return { vscode, state, childProcess: makeChildProcess(state.nativeCalls) };
}

// ---- a private copy of the build -----------------------------------------------------------

// Load `file` and the files it requires from the build as new modules, so that two extensions in
// one process share nothing. `vscode` and `child_process` come from the arguments.
export function loadIsolated(file, { vscode, childProcess }) {
  const cache = new Map();
  const resolveFile = (target) => {
    for (const candidate of [target, `${target}.js`, path.join(target, "index.js")]) {
      if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) return candidate;
    }
    throw new Error(`cannot find ${target}`);
  };
  const load = (target) => {
    if (cache.has(target)) return cache.get(target).exports;
    if (target.endsWith(".json")) return JSON.parse(fs.readFileSync(target, "utf8"));
    const mod = new Module(target, null);
    mod.filename = target;
    mod.paths = Module._nodeModulePaths(path.dirname(target));
    cache.set(target, mod);
    const outer = createRequire(target);
    mod.require = (id) => {
      if (id === "vscode") return vscode;
      if (id === "child_process" || id === "node:child_process") return childProcess;
      if (id.startsWith(".")) return load(resolveFile(path.resolve(path.dirname(target), id)));
      return outer(id);
    };
    mod._compile(fs.readFileSync(target, "utf8"), target);
    return mod.exports;
  };
  return load(file);
}

// ---- the running extension -----------------------------------------------------------------

// Activate the real extension against `serverUrl`. Returns the handle that the checks use:
//   state: what the fake recorded (lines, status bars, notifications, providers, ...);
//   events(name, from): the log lines `event=<name> ...` from index `from`;
//   provider(): the real `WebviewProvider` that the extension registered;
//   changeServerUrl(url): the way VS Code tells the extension that the setting changed;
//   setFocused(bool): the window gets or loses focus;
//   stop(): deactivate.
export async function startExtension({ buildDir, serverUrl, settings = {}, language = "en", clipboard = "" }) {
  const fake = makeVscode({
    settings: {
      "ai-intervention-agent.serverUrl": serverUrl,
      "ai-intervention-agent.logLevel": "debug",
      ...settings,
    },
    language,
    clipboard,
  });
  const entry = loadIsolated(path.join(buildDir, "extension.js"), fake);
  const context = {
    subscriptions: [],
    extensionPath: EXT_DIR,
    extensionUri: Uri.file(EXT_DIR),
    extension: { packageJSON: packageJson() },
    globalState: { get: () => undefined, update: async () => undefined },
    workspaceState: { get: () => undefined, update: async () => undefined },
  };
  await entry.activate(context);
  const { state } = fake;
  const handle = {
    state,
    context,
    lines: () => state.lines,
    events: (name, from = 0) => state.lines.slice(from).filter((line) => new RegExp(`event=${name.replace(/[.]/g, "\\.")}(\\s|$)`).test(line)),
    provider: () => state.providers.get("aiInterventionAgent.feedbackView"),
    statusBar: () => state.statusBars[0],
    changeServerUrl(url) {
      state.settings["ai-intervention-agent.serverUrl"] = url;
      for (const listener of state.configListeners) {
        listener({ affectsConfiguration: (key) => key === "ai-intervention-agent.serverUrl" });
      }
    },
    setFocused(focused) {
      state.focused = focused;
      for (const listener of state.windowListeners) listener({ focused });
    },
    async stop() {
      try {
        entry.deactivate();
      } finally {
        for (const item of context.subscriptions) item.dispose?.();
      }
    },
  };
  return handle;
}
