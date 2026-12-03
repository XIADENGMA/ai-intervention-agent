// Records the two paints of a message: `renderMarkdownContent(element, text, true)` of `app.js` and
// `updateDescriptionDisplay(prompt)` of `multi_task.js`.
//
// The recorder runs the real functions in jsdom, on the real scripts of the page (`marked`,
// `dom-security.js`, the passes of `app.js`). It replaces the four steps that follow the markup
// with spies that write down that they ran (Prism, the code blocks, the zoom, MathJax), and it
// watches the element with a mutation observer for the marks that the paint leaves on it. The
// frame of the first path is a queue that a step empties by hand.
//
// A scenario starts from an element with some marks and some children, then makes a list of
// calls. After every call the recorder writes the steps that ran, in order, the marks on the
// element and whether it has children. The steps are the words of `RecordingSurface`:
// `i18n`, `html|plain copied|direct`, `mark_content`, `mark_prompt`, `prism`, `buttons`, `zoom`,
// `math` and `loading`.
//
// The Rust replay is `crates/aiia-ui/tests/vectors_ui_description.rs`.
//
// jsdom is not a dependency of the repository (see `_render_oracle.mjs`).
//
// Output: contract/vectors/ui_description.json.
//
//     node tools/golden/js/ui_description.mjs

import fs from "node:fs";
import path from "node:path";

import { PAGE_JS, writeVectors } from "./_util.mjs";
import { createOldPage, extractFunction } from "./_render_oracle.mjs";

const page = createOldPage();
const { win, document, run } = page;

const app = fs.readFileSync(path.join(PAGE_JS, "app.js"), "utf8");
run(extractFunction(app, "_scheduleNextFrame"), "app.js:_scheduleNextFrame");
run(extractFunction(app, "renderMarkdownContent"), "app.js:renderMarkdownContent");

// ---- instruments --------------------------------------------------------------------------

let raw = [];
let observer = null;
const frames = [];

function drain() {
  if (!observer) return;
  for (const record of observer.takeRecords()) {
    if (record.type !== "attributes") continue;
    if (record.attributeName === "data-i18n") raw.push("i18n");
    else if (record.attributeName === "data-rendered-content") raw.push("mark_content");
    else if (record.attributeName === "data-rendered-prompt") raw.push("mark_prompt");
  }
}

win.requestAnimationFrame = (callback) => {
  frames.push(callback);
  return frames.length;
};
win.Prism = {
  highlightAllUnder() {
    drain();
    raw.push("prism");
  },
};
for (const [name, token] of [
  ["processCodeBlocks", "buttons"],
  ["enablePromptImageZoom", "zoom"],
]) {
  const original = win[name];
  win[name] = (element) => {
    drain();
    raw.push(token);
    return original(element);
  };
}
win.loadMathJaxIfNeeded = () => {
  drain();
  raw.push("math");
};

function instrument(element) {
  observer = new win.MutationObserver(() => {});
  observer.observe(element, { attributes: true });

  const html = Object.getOwnPropertyDescriptor(win.Element.prototype, "innerHTML");
  Object.defineProperty(element, "innerHTML", {
    configurable: true,
    get() {
      return html.get.call(this);
    },
    set(value) {
      drain();
      raw.push(value === "" ? "set-empty" : "set-html");
      html.set.call(this, value);
    },
  });
  const text = Object.getOwnPropertyDescriptor(win.Node.prototype, "textContent");
  Object.defineProperty(element, "textContent", {
    configurable: true,
    get() {
      return text.get.call(this);
    },
    set(value) {
      drain();
      raw.push("set-text");
      text.set.call(this, value);
    },
  });
  element.appendChild = function (node) {
    drain();
    raw.push(node.nodeType === 11 ? "append-fragment" : "append-node");
    return win.Node.prototype.appendChild.call(this, node);
  };
}

// The steps as the words of the Rust surface. `how` is the path that was called.
function words(steps, how) {
  const out = [];
  for (let at = 0; at < steps.length; at += 1) {
    const step = steps[at];
    if (step === "set-empty") {
      const next = steps[at + 1];
      if (next === "append-fragment") {
        out.push("html copied");
        at += 1;
      } else if (next === "append-node") {
        out.push(`plain ${how}`);
        at += 1;
      } else {
        out.push("html direct");
      }
    } else if (step === "set-html") {
      out.push("html direct");
    } else if (step === "set-text") {
      out.push("loading");
    } else if (step === "append-fragment" || step === "append-node") {
      throw new Error(`an append without an empty before it: ${steps.join(",")}`);
    } else {
      out.push(step);
    }
  }
  return out;
}

// `{repeat, count}` stands for a long text, so that the file stays small.
const expand = (text) => (typeof text === "string" ? text : text.repeat.repeat(text.count));

// The marks hold the long texts again. A run of one character is written as `{repeat, count}` too.
function compact(value) {
  if (typeof value !== "string" || value.length <= 100) return value;
  return value === value[0].repeat(value.length) ? { repeat: value[0], count: value.length } : value;
}

function play(scenario) {
  document.body.innerHTML =
    '<div id="description" class="description markdown-content" data-i18n="page.loading"></div>';
  const element = document.getElementById("description");
  const initial = scenario.initial;
  if (initial.children) element.innerHTML = "<p>old</p>";
  if (initial.content !== null) element.dataset.renderedContent = initial.content;
  if (initial.prompt !== null) element.dataset.renderedPrompt = initial.prompt;
  frames.length = 0;
  raw = [];
  instrument(element);

  const results = [];
  for (const call of scenario.calls) {
    // The shell has `data-i18n` on the element. A paint removes it, and a removal that finds
    // nothing leaves no record, so put it back before each call and forget the record of that.
    element.setAttribute("data-i18n", "page.loading");
    observer.takeRecords();
    raw = [];
    let scheduled = null;
    let how = "copied";
    switch (call.op) {
      case "markdown": {
        const before = frames.length;
        win.renderMarkdownContent(element, expand(call.text), true);
        scheduled = frames.length > before;
        break;
      }
      case "frame": {
        const waiting = frames.splice(0, frames.length);
        for (const callback of waiting) callback(0);
        break;
      }
      case "update":
        how = "direct";
        win.updateDescriptionDisplay(expand(call.text));
        break;
      default:
        throw new Error(`unknown call ${call.op}`);
    }
    drain();
    results.push({
      scheduled,
      steps: words(raw, how),
      marks: {
        content: compact(element.getAttribute("data-rendered-content")),
        prompt: compact(element.getAttribute("data-rendered-prompt")),
      },
      children: element.childNodes.length > 0,
    });
  }
  observer.disconnect();
  observer = null;
  return results;
}

// ---- scenarios ----------------------------------------------------------------------------

const markdown = (text) => ({ op: "markdown", text });
const update = (text) => ({ op: "update", text });
const frame = { op: "frame" };

const LIMIT = 200000;
const longText = (extra) => ({ repeat: "x", count: LIMIT + extra });

const initials = [
  { name: "an empty element", content: null, prompt: null, children: false },
  { name: "children and a content mark", content: "A", prompt: null, children: true },
  { name: "children and a prompt mark", content: null, prompt: "A", children: true },
  { name: "children and both marks", content: "A", prompt: "A", children: true },
  { name: "a prompt mark and no children", content: null, prompt: "A", children: false },
  { name: "a content mark and no children", content: "A", prompt: null, children: false },
  { name: "empty marks and children", content: "", prompt: "", children: true },
  { name: "other marks and children", content: "Z", prompt: "Y", children: true },
];

const sequences = [
  ["markdown then its frame", [markdown("A"), frame]],
  ["markdown twice before the frame", [markdown("A"), markdown("A"), frame]],
  ["two different messages before the frame", [markdown("A"), markdown("B"), frame]],
  ["markdown, frame, markdown again", [markdown("A"), frame, markdown("A"), frame]],
  ["markdown, frame, another message", [markdown("A"), frame, markdown("B"), frame]],
  ["empty content", [markdown(""), frame]],
  ["empty content twice", [markdown(""), frame, markdown(""), frame]],
  ["update twice", [update("A"), update("A")]],
  ["update, then another prompt", [update("A"), update("B"), update("B")]],
  ["empty prompt twice", [update(""), update("")]],
  ["update, then markdown of the same text", [update("A"), markdown("A"), frame]],
  ["markdown, frame, then update of the same text", [markdown("A"), frame, update("A"), update("B")]],
  ["update comes before the frame of a markdown", [markdown("A"), update("B"), frame]],
  ["a message with code, math, an image and a link", [
    markdown("# T\n\n```python\nprint(1)\n```\n\n$x$ ![a](/x.png) [l](https://e.com)"),
    frame,
    update("# T\n\n```python\nprint(1)\n```\n\n$x$ ![a](/x.png) [l](https://e.com)"),
  ]],
  ["a message at the limit", [markdown(longText(0)), frame, update(longText(0))]],
  ["a message over the limit", [markdown(longText(1)), frame, update(longText(1)), update("short")]],
  ["a message over the limit by update first", [update(longText(1)), markdown(longText(1)), frame]],
];

const scenarios = [];
for (const initial of initials) {
  for (const [name, calls] of sequences) {
    scenarios.push({
      name: `${name}, from ${initial.name}`,
      initial: { content: initial.content, prompt: initial.prompt, children: initial.children },
      calls,
    });
  }
}

const recorded = scenarios.map((scenario) => ({ ...scenario, results: play(scenario) }));

// The recording must reach every word of the surface, or it proves nothing about the order.
const seen = new Set(recorded.flatMap((s) => s.results.flatMap((r) => r.steps)));
for (const need of [
  "i18n", "html copied", "html direct", "plain copied", "plain direct",
  "mark_content", "mark_prompt", "prism", "buttons", "zoom", "math", "loading",
]) {
  if (!seen.has(need)) throw new Error(`no scenario reaches ${need}`);
}

writeVectors("ui_description", {
  source: "static/js/app.js renderMarkdownContent, static/js/multi_task.js updateDescriptionDisplay",
  limit: LIMIT,
  scenarios: recorded,
});
