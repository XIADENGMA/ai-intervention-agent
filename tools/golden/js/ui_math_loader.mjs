// Records `static/js/mathjax-loader.js`: `hasMathContent` and `loadMathJaxIfNeeded`.
//
// The recorder loads the real script into a vm with a fake `document` and fake elements. A
// scenario is a list of steps: a call of `loadMathJaxIfNeeded` for an element with a given text
// and with or without a `.tex2jax_process` span, the arrival of the MathJax typesetter, and the
// end of the load of the script (loaded or failed). After every step the recorder writes what
// the script did, in order (the class it put on the element, the typeset call, the push to the
// list of waiting elements, the script it added to the head), the three flags that it keeps on
// `window`, and what it wrote to the console.
//
// The Rust replay is `crates/aiia-ui/tests/vectors_ui_math_loader.rs`. It checks `plan` and
// `has_math_content` against these steps. The real script elements and flags are checked in the
// browser (`tools/browser/s7_render.mjs`).
//
// Output: contract/vectors/ui_math_loader.json.
//
//     node tools/golden/js/ui_math_loader.mjs

import { loadPageScripts, trickyStrings, writeVectors } from "./_util.mjs";

const SCRIPT_URL = "/static/js/tex-mml-chtml.js";

function makeEnvironment() {
  const trace = [];
  const logs = [];
  const waiting = [];

  const document = {
    createElement() {
      return { id: "", async: false, src: "", onload: null, onerror: null };
    },
    head: {
      appendChild(element) {
        trace.push(`load id=${element.id} async=${element.async} src=${element.src}`);
        waiting.push(element);
      },
    },
  };
  const console = {
    debug: (...args) => logs.push(`debug ${args.map(String).join(" ")}`),
    error: (...args) => logs.push(`error ${args.map(String).join(" ")}`),
    warn: (...args) => logs.push(`warn ${args.map(String).join(" ")}`),
    log() {},
  };
  const context = loadPageScripts(["mathjax-loader.js"], { document, console });
  // The script keeps the waiting elements in a plain array. A spy sees each push.
  const queue = [];
  context._mathJaxPendingElements = {
    push(element) {
      trace.push("queue");
      queue.push(element);
      return queue.length;
    },
  };
  context._mathJaxTypeset = () => {
    trace.push("typeset");
  };
  return { context, trace, logs, waiting };
}

function makeElement(hasFormula, trace) {
  return {
    classList: {
      add(name) {
        trace.push(`class ${name}`);
      },
    },
    querySelector(selector) {
      return selector === ".tex2jax_process" && hasFormula ? { tag: "span" } : null;
    },
  };
}

function flags(context) {
  return {
    loading: context._mathJaxLoading === true,
    loaded: context._mathJaxLoaded === true,
    typeset_ready: Boolean(context.MathJax && context.MathJax.typesetPromise),
  };
}

function play(scenario) {
  const env = makeEnvironment();
  const results = [];
  for (const step of scenario.steps) {
    const traceBefore = env.trace.length;
    const logsBefore = env.logs.length;
    switch (step.op) {
      case "call":
        env.context.loadMathJaxIfNeeded(makeElement(step.formula, env.trace), step.text);
        break;
      case "typesetter":
        if (step.on) env.context.MathJax.typesetPromise = () => Promise.resolve();
        else delete env.context.MathJax.typesetPromise;
        break;
      case "finish": {
        const element = env.waiting.shift();
        if (!element) throw new Error("no script is waiting");
        if (step.result === "load") element.onload();
        else element.onerror();
        break;
      }
      default:
        throw new Error(`unknown step ${step.op}`);
    }
    results.push({
      effects: env.trace.slice(traceBefore),
      logs: env.logs.slice(logsBefore),
      flags: flags(env.context),
    });
  }
  return { results, waiting: env.waiting.length };
}

// ---- scenarios ----------------------------------------------------------------------------

const call = (text, formula = true) => ({ op: "call", text, formula });
const typesetter = (on) => ({ op: "typesetter", on });
const finish = (result) => ({ op: "finish", result });

const scenarios = [];
const add = (name, steps) => scenarios.push({ name, steps });

const TEXTS = [
  "",
  "plain text",
  "costs $5 and $6",
  "$E=mc^2$",
  "\\(x\\)",
  "\\[x\\]",
  "$$x$$",
  "\\begin{align}x\\end{align}",
  "\\begin without a brace",
  "a backslash \\ alone",
  "(x) and [x]",
  "price: 5$",
  "text\n$x$\ntext",
];

for (const text of TEXTS) {
  add(`a fresh page, text ${JSON.stringify(text)}, with a formula`, [call(text, true)]);
  add(`a fresh page, text ${JSON.stringify(text)}, without a formula`, [call(text, false)]);
}

add("the first formula starts the load and the second only waits", [
  call("$x$"),
  call("$y$"),
  call("\\(z\\)"),
]);
add("after the load and the typesetter a formula is typeset at once", [
  call("$x$"),
  typesetter(true),
  finish("load"),
  call("$y$"),
  call("$z$"),
]);
add("a loaded script without a typesetter keeps queueing", [
  call("$x$"),
  finish("load"),
  call("$y$"),
  typesetter(true),
  call("$z$"),
]);
add("a failed load lets the next formula try again", [
  call("$x$"),
  finish("error"),
  call("$y$"),
  call("$z$"),
  typesetter(true),
  finish("load"),
  call("$w$"),
]);
add("an element without a formula span never starts the load", [
  call("costs $5 and $6", false),
  call("costs $5 and $6", false),
  call("$x$", true),
]);
add("a text without a sign is skipped even with a formula span", [
  call("plain", true),
  call("", true),
]);
add("the typesetter alone, without the load flag, is not enough", [
  typesetter(true),
  call("$x$"),
  finish("load"),
  call("$y$"),
]);

// `hasMathContent`, over the texts above and random ones.
const checked = [...TEXTS, ...trickyStrings(11, 60, 12), "$", "\\(", "\\[", "\\begin{", "\\begin"];
const hasMath = checked.map((text) => ({ text }));

const recorded = scenarios.map((scenario) => ({ ...scenario, ...play(scenario) }));

// A check that a recording that proves nothing cannot slip through: the sequences above must reach
// each of the four steps.
const seen = new Set(recorded.flatMap((s) => s.results.flatMap((r) => r.effects.map((e) => e.split(" ")[0]))));
for (const need of ["class", "typeset", "queue", "load"]) {
  if (!seen.has(need)) throw new Error(`no scenario reaches ${need}`);
}

const context = loadPageScripts(["mathjax-loader.js"], {
  document: { createElement: () => ({}), head: { appendChild() {} } },
  console: { debug() {}, error() {}, warn() {}, log() {} },
});
for (const item of hasMath) item.result = context.hasMathContent(item.text);

writeVectors("ui_math_loader", {
  source: "static/js/mathjax-loader.js",
  script_url: SCRIPT_URL,
  has_math: hasMath,
  scenarios: recorded,
});
