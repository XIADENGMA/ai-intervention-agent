// Records `static/js/code-highlight.js`: the Prism plugin that loads grammars on demand.
//
// The recorder loads the real script into a vm with a fake `Prism` and a fake `document`. The
// fake `Prism` keeps the hooks that the plugin adds. A scenario calls those hooks the way Prism
// does, finishes the scripts that the plugin put into the head (loaded or failed, with or without
// a grammar behind them) and writes down what the plugin did after every step: which script it
// asked for, which language it shared under another name, which block it highlighted again.
//
// The Rust replay is `crates/aiia-ui/tests/vectors_ui_prism.rs`. The table of components has its
// own check in `crates/aiia-ui-core/tests/vectors_ui_prism.rs`.
//
// Output: contract/vectors/ui_prism.json.
//
//     node tools/golden/js/ui_prism.mjs

import fs from "node:fs";
import path from "node:path";

import { PAGE_JS, loadPageScripts, writeVectors } from "./_util.mjs";

const SCRIPT_BASE = "/static/js/prism-components/";

// The table of components and the limit, read out of the script. Both sit inside the closure of
// the script, so the recorder cuts the literal out of the text and evaluates only that.
function readTable() {
  const source = fs.readFileSync(path.join(PAGE_JS, "code-highlight.js"), "utf8");
  const marker = "const COMPONENTS = ";
  const start = source.indexOf(marker) + marker.length;
  const end = source.indexOf("\n  }\n", start) + "\n  }".length;
  const table = new Function(`return (${source.slice(start, end)})`)();
  return {
    components: Object.entries(table).map(([name, entry]) => ({
      name,
      requires: entry.requires ?? [],
      aliases: entry.aliases ?? [],
    })),
    max_chars: Number(/const MAX_CODE_CHARS = (\d+)/.exec(source)[1]),
  };
}

async function flush() {
  // `setImmediate` runs after every microtask, so all the promise callbacks have run.
  await new Promise((resolve) => setImmediate(resolve));
}

function makeEnvironment(version, nonce) {
  const trace = [];
  const hooks = {};
  const grammars = {};
  const attributes = [];
  const waiting = [];

  const languages = new Proxy(grammars, {
    set(target, key, value) {
      // The plugin shares a grammar under another name: say which grammar and which name.
      const owner = Object.keys(target).find((name) => target[name] === value);
      trace.push(`share ${owner} ${String(key)}`);
      target[key] = value;
      return true;
    },
  });

  const Prism = {
    hooks: {
      add(name, callback) {
        (hooks[name] ||= []).push(callback);
      },
    },
    languages,
    plugins: {},
    highlightElement(element) {
      trace.push(`rehighlight ${element.id}`);
    },
  };

  const document = {
    currentScript: { dataset: version === null ? {} : { version }, nonce },
    createElement() {
      return {
        remove() {},
      };
    },
    head: {
      appendChild(element) {
        trace.push(`script ${element.src}`);
        attributes.push({ async: element.async === true, nonce: element.nonce ?? "" });
        waiting.push(element);
      },
    },
  };

  const debug = [];
  const context = loadPageScripts(["code-highlight.js"], {
    Prism,
    document,
    console: { debug: (...args) => debug.push(args.map(String).join(" ")), warn() {}, error() {}, log() {} },
  });
  return { context, Prism, grammars, hooks, trace, attributes, waiting, debug };
}

function blockEnv(env, step) {
  return {
    code: "x".repeat(step.code_len),
    language: step.language,
    grammar: step.grammar ? { tokens: true } : undefined,
    element: { id: step.element, isConnected: step.connected },
  };
}

async function play(scenario) {
  const env = makeEnvironment(scenario.version, scenario.nonce);
  const results = [];
  for (const step of scenario.steps) {
    const before = env.trace.length;
    let note = null;
    switch (step.op) {
      case "complete": {
        const hookEnv = blockEnv(env, step);
        for (const callback of env.hooks.complete ?? []) callback(hookEnv);
        break;
      }
      case "before": {
        const hookEnv = blockEnv(env, step);
        for (const callback of env.hooks["before-highlight"] ?? []) callback(hookEnv);
        note = hookEnv.grammar === null ? "dropped" : hookEnv.grammar === undefined ? "none" : "kept";
        break;
      }
      case "grammar":
        env.grammars[step.name] = { tokens: step.name };
        break;
      case "finish": {
        const index = env.waiting.findIndex((element) => element.src.startsWith(`${SCRIPT_BASE}prism-${step.name}.min.js`));
        if (index < 0) throw new Error(`no script waits for ${step.name}`);
        const [element] = env.waiting.splice(index, 1);
        if (step.result === "load") {
          if (step.defines) env.grammars[step.name] = { tokens: step.name };
          element.onload();
        } else {
          element.onerror();
        }
        break;
      }
      default:
        throw new Error(`unknown step ${step.op}`);
    }
    await flush();
    results.push({ effects: env.trace.slice(before), note });
  }
  return {
    results,
    waiting: env.waiting.map((element) => element.src),
    attributes: env.attributes,
    debug: env.debug,
    max_chars: env.Prism.plugins.aiiaCodeHighlight?.maxChars ?? null,
  };
}

// ---- scenarios ----------------------------------------------------------------------------

const done = (name, defines = true) => ({ op: "finish", name, result: "load", defines });
const fail = (name) => ({ op: "finish", name, result: "error" });
const block = (language, over = {}) => ({
  op: "complete",
  language,
  code_len: 40,
  grammar: false,
  connected: true,
  element: "e1",
  ...over,
});

const scenarios = [];
const add = (name, steps, version = "v1", nonce = "n1") => scenarios.push({ name, version, nonce, steps });

// Every language and alias of the table, alone.
const LANGUAGES = [
  "bash", "sh", "shell", "zsh", "c", "cpp", "csharp", "cs", "dotnet", "diff", "patch", "docker",
  "dockerfile", "go", "golang", "ini", "java", "json", "webmanifest", "jsonc", "jsx", "kotlin", "kt",
  "kts", "lua", "makefile", "make", "markdown", "md", "markup-templating", "nginx", "php",
  "powershell", "pwsh", "ps1", "python", "py", "ruby", "rb", "rust", "rs", "scss", "shell-session",
  "shellsession", "sh-session", "console", "sql", "swift", "toml", "tsx", "typescript", "ts", "yaml",
  "yml",
];
const COMPONENT_OF = {
  sh: "bash", shell: "bash", zsh: "bash", cs: "csharp", dotnet: "csharp", patch: "diff",
  dockerfile: "docker", golang: "go", webmanifest: "json", jsonc: "json", kt: "kotlin", kts: "kotlin",
  make: "makefile", md: "markdown", pwsh: "powershell", ps1: "powershell", py: "python", rb: "ruby",
  rs: "rust", shellsession: "shell-session", "sh-session": "shell-session", console: "shell-session",
  ts: "typescript", yml: "yaml",
};
const REQUIRES = { cpp: ["c"], php: ["markup-templating"], "shell-session": ["bash"], tsx: ["jsx", "typescript"] };
for (const language of LANGUAGES) {
  const component = COMPONENT_OF[language] ?? language;
  const steps = [block(language)];
  for (const required of REQUIRES[component] ?? []) steps.push(done(required));
  steps.push(done(component));
  add(`language ${language}`, steps);
}

// The outcome of a load.
add("a failed load does not highlight again", [block("python"), fail("python")]);
add("a load that defines no grammar does not highlight again", [block("python"), done("python", false)]);
add("a block that left the page is not highlighted again", [block("python", { connected: false }), done("python")]);
add("a failed requirement stops the language that needs it", [block("cpp"), fail("c")]);
add("a requirement that loads without a grammar stops the language that needs it", [block("cpp"), done("c", false)]);
add("tsx waits for both requirements", [block("tsx"), done("jsx"), done("typescript"), done("tsx")]);
add("tsx with one failed requirement loads nothing more", [block("tsx"), done("jsx"), fail("typescript")]);
add("php needs markup-templating first", [block("php"), done("markup-templating"), done("php")]);

// Memoization: one script per component, failures included.
add("two blocks of one language load one script", [block("python"), block("py", { element: "e2" }), done("python")]);
add("a failed load is not tried again", [block("python"), fail("python"), block("python", { element: "e2" })]);
add("a loaded language is not asked for again by a block that has its grammar", [
  block("python"), done("python"), block("python", { element: "e2", grammar: true }),
]);
add("a block of an alias after the load asks again and the memo answers", [
  block("python"), done("python"), block("py", { element: "e2" }),
]);
add("cpp and c share the c script", [block("c"), block("cpp", { element: "e2" }), done("c"), done("cpp")]);
add("languages at once keep the order of the blocks", [
  block("rust"), block("python", { element: "e2" }), block("go", { element: "e3" }), done("go"), done("rust"), done("python"),
]);
add("tsx and typescript together", [block("tsx"), block("typescript", { element: "e2" }), done("jsx"), done("typescript"), done("tsx")]);

// The gates of the hooks.
add("a block without text asks for nothing", [block("python", { code_len: 0 })]);
add("a block of exactly the limit is highlighted", [block("python", { code_len: 12000 }), done("python")]);
add("a block one over the limit is not", [block("python", { code_len: 12001 })]);
add("a block that has a grammar asks for nothing", [block("python", { grammar: true })]);
add("an unknown language asks for nothing", [block("brainfuck"), block("none", { element: "e2" }), block("Python", { element: "e3" }), block("", { element: "e4" })]);
add("before-highlight drops the grammar of a block over the limit and leaves the others", [
  { op: "before", language: "python", code_len: 12000, grammar: true, connected: true, element: "e1" },
  { op: "before", language: "python", code_len: 12001, grammar: true, connected: true, element: "e1" },
  { op: "before", language: "python", code_len: 12001, grammar: false, connected: true, element: "e1" },
  { op: "before", language: "python", code_len: 0, grammar: true, connected: true, element: "e1" },
  { op: "before", language: "brainfuck", code_len: 5, grammar: false, connected: true, element: "e1" },
]);

// The query of the script address.
add("no version leaves the query out", [block("python"), done("python")], null, "");
add("an empty version leaves the query out", [block("python"), done("python")], "", "");
add("a version is encoded", [block("python"), done("python")], "a b&c/é", "");
add("a nonce is copied to the script", [block("python"), done("python")], "v2", "nonce-xyz");

const recorded = [];
for (const scenario of scenarios) {
  recorded.push({ ...scenario, ...(await play(scenario)) });
}

const table = readTable();

writeVectors("ui_prism", {
  source: "static/js/code-highlight.js",
  components: table.components,
  max_chars: table.max_chars,
  scenarios: recorded,
});
