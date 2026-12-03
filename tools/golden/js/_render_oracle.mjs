// The old Markdown pipeline of the page, loaded into jsdom.
//
// The render recorders call `createOldPage()` and get a page whose scripts are the real ones:
// the vendored `marked.js`, `dom-security.js`, `mathjax-loader.js`, and the functions of `app.js`
// and `multi_task.js` that turn a prompt into DOM. Nothing is re-implemented here. The functions
// are cut out of the sources by name and evaluated in the jsdom window, so the recorded answers
// are what the page gives.
//
// jsdom is not a dependency of the repository. Install it once in a temporary folder:
//
//     mkdir -p /private/tmp/aiia-render-node && cd /private/tmp/aiia-render-node \
//         && npm init -y && npm i jsdom
//
// Set `AIIA_NODE_ROOT` to another folder when jsdom lives elsewhere.

import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";

import { PAGE_JS } from "./_util.mjs";

const NODE_ROOT = process.env.AIIA_NODE_ROOT ?? "/private/tmp/aiia-render-node";
const requireFromRoot = createRequire(path.join(NODE_ROOT, "package.json"));

export const PAGE_URL = "http://127.0.0.1:8080/";

function readScript(name) {
  return fs.readFileSync(path.join(PAGE_JS, name), "utf8");
}

// Cut `function name(...) { ... }` (or `async function`) out of a script. Braces are counted
// without a tokenizer, which holds for the functions that this file names: none of them has a
// brace inside a string, a regular expression or a comment. `window.eval` fails loudly when that
// stops being true.
export function extractFunction(source, name) {
  const pattern = new RegExp(`^(?:async )?function ${name}\\(`, "m");
  const found = pattern.exec(source);
  if (!found) throw new Error(`function ${name} not found`);
  const start = found.index;
  const open = source.indexOf("{", start);
  let depth = 1;
  let at = open + 1;
  while (depth > 0) {
    if (at >= source.length) throw new Error(`unbalanced braces in ${name}`);
    const char = source[at];
    if (char === "{") depth += 1;
    else if (char === "}") depth -= 1;
    at += 1;
  }
  return source.slice(start, at);
}

const APP_FUNCTIONS = [
  "t",
  "configureMarkedSecurity",
  "processCodeBlocks",
  "processStrikethrough",
  "classifyPromptLink",
  "processLinks",
  "classifyPromptImage",
  "processPromptImages",
  "openPromptImage",
  "_promptImageClickHandler",
  "_promptImageKeydownHandler",
  "_promptImageErrorHandler",
  "enablePromptImageZoom",
];

// A page with the Markdown scripts loaded and `marked` configured the way `app.js` does it.
//
// With `prism: true` the page also has the real core of Prism, as the shell loads it. The page
// runs `Prism.highlightAllUnder` before `processCodeBlocks`, and Prism rewrites the class of each
// `<code>` that has a `language-` class (`getLanguage` and `setLanguage`). `processCodeBlocks`
// then reads the label of the toolbar from the new class, so `language-TEXT` has no label and a
// class that Prism's pattern rejects (`language-+x`) gets the label `NONE`. The grammars are
// removed, so a block gets no token spans: the Rust crate writes the markup that the page hands
// to Prism, and the page colours it afterwards. The class, the `tabindex` and the content that
// Prism writes are put back at the end of `render` and `passes` for the same reason. The label
// stays as `processCodeBlocks` made it from the rewritten class.
export function createOldPage({ url = PAGE_URL, prism = false } = {}) {
  const { JSDOM, VirtualConsole } = requireFromRoot("jsdom");
  const dom = new JSDOM(
    '<!doctype html><html><head></head><body><div id="description" class="description markdown-content"></div></body></html>',
    {
      url,
      runScripts: "outside-only",
      pretendToBeVisual: true,
      // The page logs a debug line when it finds math. The recorders print their own summary.
      virtualConsole: new VirtualConsole(),
    },
  );
  const win = dom.window;
  const run = (code, label) => win.eval(`${code}\n//# sourceURL=${label}`);

  run(readScript("marked.js"), "marked.js");
  run(readScript("dom-security.js"), "dom-security.js");
  run(readScript("mathjax-loader.js"), "mathjax-loader.js");

  const app = readScript("app.js");
  for (const name of APP_FUNCTIONS) run(extractFunction(app, name), `app.js:${name}`);
  run("window.__aiiaMarkedSecurityConfigured = false; configureMarkedSecurity();", "configure");
  if (!win.__aiiaMarkedSecurityConfigured) throw new Error("marked was not configured");

  // The task path of the page. The async function has no await, so its DOM work is done when it
  // returns.
  const multi = readScript("multi_task.js");
  run("function _debugLog() {}", "stub:_debugLog");
  run(extractFunction(multi, "updateDescriptionDisplay"), "multi_task.js:updateDescriptionDisplay");

  // The copy button is a click handler plus markup that does not depend on the prompt. Record the
  // text each button was made for, so that a test can compare it with the text of its code block.
  run(
    `window.__copied = [];
     (function () {
       const original = DOMSecurity.createCopyButton;
       DOMSecurity.createCopyButton = function (text) {
         window.__copied.push(text);
         return original.call(DOMSecurity, text);
       };
     })();`,
    "wrap:createCopyButton",
  );

  const document = win.document;

  if (prism) {
    // `Prism.manual` keeps the core from highlighting the document when it loads.
    run("window.Prism = { manual: true };", "prism:manual");
    run(readScript("prism.min.js"), "prism.min.js");
    run(
      `(function () {
         for (const name of Object.keys(Prism.languages)) {
           if (typeof Prism.languages[name] === "object") delete Prism.languages[name];
         }
         window.__prismSeen = [];
         const original = Prism.highlightAllUnder;
         Prism.highlightAllUnder = function (container, ...rest) {
           for (const el of container.querySelectorAll("pre, code")) {
             window.__prismSeen.push([el, el.getAttribute("class"), el.getAttribute("tabindex"), el.innerHTML]);
           }
           return original.call(this, container, ...rest);
         };
       })();`,
      "prism:setup",
    );
  }

  // Put back the class and the tabindex that Prism wrote, so that the recorded markup is the
  // markup that the page hands to Prism.
  function restorePrismAttributes() {
    if (!prism) return;
    for (const [el, className, tabindex, inner] of win.__prismSeen) {
      if (className === null) el.removeAttribute("class");
      else el.setAttribute("class", className);
      if (tabindex === null) el.removeAttribute("tabindex");
      else el.setAttribute("tabindex", tabindex);
      if (el.innerHTML !== inner) el.innerHTML = inner;
    }
    win.__prismSeen.length = 0;
  }

  // What the page shows for one prompt: the markup of `#description` after all passes, and the
  // facts that the page reads from it afterwards.
  function render(prompt) {
    document.body.innerHTML =
      '<div id="description" class="description markdown-content"></div>';
    win.__copied.length = 0;
    win.updateDescriptionDisplay(prompt);
    restorePrismAttributes();
    const element = document.getElementById("description");
    const zoomable = [...element.querySelectorAll('img[data-aiia-zoom="1"]')].map((image) => ({
      src: image.getAttribute("src"),
      alt: image.getAttribute("alt"),
    }));
    return {
      html: element.innerHTML,
      has_math: element.classList.contains("tex2jax_ignore"),
      copied: [...win.__copied],
      zoomable,
    };
  }

  // The markup that `marked` gives before restore and the DOM passes, for diagnosis.
  function markedOnly(prompt) {
    const guard = win.protectMathDelimiters(prompt);
    return {
      guarded: guard.text,
      segments: [...guard.segments],
      html: win.marked.parse(guard.text),
    };
  }

  // The steps of the Markdown stage one by one: the text after the math guard, the segments that
  // it holds, the markup of `marked`, and the markup after the math is put back. This is what
  // `updateDescriptionDisplay` does before it sets the markup.
  function stages(prompt) {
    const guard = win.protectMathDelimiters(prompt);
    const raw = win.marked.parse(guard.text);
    return {
      guarded: guard.text,
      segments: [...guard.segments],
      raw,
      restored: win.restoreMathDelimiters(raw, guard.segments),
    };
  }

  // The DOM passes of `updateDescriptionDisplay` on markup that is given: what the page shows,
  // the text of each copy button and the images that became zoomable.
  function passes(markup) {
    document.body.innerHTML =
      '<div id="description" class="description markdown-content"></div>';
    win.__copied.length = 0;
    const element = document.getElementById("description");
    element.innerHTML = markup;
    if (prism) win.Prism.highlightAllUnder(element);
    win.processCodeBlocks(element);
    win.processStrikethrough(element);
    win.processLinks(element);
    win.processPromptImages(element);
    win.enablePromptImageZoom(element);
    restorePrismAttributes();
    const zoomable = [...element.querySelectorAll('img[data-aiia-zoom="1"]')].map((image) => ({
      src: image.getAttribute("src"),
      alt: image.getAttribute("alt"),
    }));
    return { html: element.innerHTML, copied: [...win.__copied], zoomable };
  }

  return { win, document, run, render, markedOnly, stages, passes };
}
