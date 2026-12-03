// Records the rules of the render pipeline one at a time, from the old page.
//
// `ui_render.mjs` records whole prompts. This file records the pieces that the Rust crate has as
// separate functions, so that a failure points at one rule: how a link and an image are
// classified, how a destination is cleaned, the `~~` rule, the language of a code block, the size
// cap and the plain view, the math guard and its restore, and the DOM passes on markup.
//
//     node tools/golden/js/ui_render_rules.mjs
//
// Writes `contract/vectors/ui_render_rules.json[.gz]` (small rules), `ui_render_math.json[.gz]`
// (the math guard of every prompt of `ui_render.mjs`) and `ui_render_passes.json[.gz]` (the DOM
// passes on the markup of `marked`).

import { createOldPage } from "./_render_oracle.mjs";
import { corpusInputs, extraInputs, fuzzInputs, harvest } from "./_render_inputs.mjs";
import {
  PASS_FRAGMENTS,
  PLAIN_TEXTS,
  codeClasses,
  encodeStrings,
  imageSources,
  limitCases,
  linkTargets,
  strikeTexts,
} from "./_render_rule_cases.mjs";
import { trickyStrings, writeVectors } from "./_util.mjs";

const page = createOldPage({ prism: true });
const { win, document } = page;

const meta = {
  origin: "tools/golden/js/ui_render_rules.mjs: the old pipeline of the page in jsdom",
  page_url: "http://127.0.0.1:8080/",
};

// What `cleanUrl` of marked does to a destination (`oe` in the vendored file).
function cleanUrl(href) {
  try {
    return encodeURI(href).replace(/%25/g, "%");
  } catch {
    return null;
  }
}

// The language label of a code block, or null when the toolbar has none. The label comes from the
// class after Prism has rewritten it, as on the page.
function codeLabel(className) {
  document.body.innerHTML = '<div id="description"></div>';
  const element = document.getElementById("description");
  const pre = document.createElement("pre");
  const code = document.createElement("code");
  if (className !== "") code.className = className;
  code.textContent = "x";
  pre.appendChild(code);
  element.appendChild(pre);
  // The page runs Prism first. It rewrites the class that `processCodeBlocks` reads.
  win.Prism.highlightAllUnder(element);
  win.processCodeBlocks(element);
  const label = element.querySelector(".language-label");
  return label ? label.textContent : null;
}

// What `processStrikethrough` makes of one text node.
function strikeHtml(text) {
  document.body.innerHTML = '<div id="description"></div>';
  const element = document.getElementById("description");
  const paragraph = document.createElement("p");
  paragraph.appendChild(document.createTextNode(text));
  element.appendChild(paragraph);
  win.processStrikethrough(element);
  return element.innerHTML;
}

// The plain view as the page builds it: the block is appended to the element, then the pass that
// wraps code blocks runs. The block is not written to a string and parsed again, because that
// round trip changes a carriage return and drops a NUL, which the page keeps in its DOM.
function plainView(text) {
  document.body.innerHTML = '<div id="description" class="description markdown-content"></div>';
  win.__copied.length = 0;
  const element = document.getElementById("description");
  element.appendChild(win.DOMSecurity.plainTextBlock(text));
  win.processCodeBlocks(element);
  return {
    html: element.innerHTML,
    copied: [...win.__copied],
    code_text: element.querySelector("pre code").textContent,
  };
}

const rules = {
  meta,
  link_kinds: linkTargets(harvest, 101, 900).map((href) => ({ href, kind: win.classifyPromptLink(href) })),
  image_kinds: imageSources(harvest, 102, 1500).map((src) => ({ src, kind: win.classifyPromptImage(src) })),
  clean_urls: encodeStrings(trickyStrings(103, 400, 16), 104, 400)
    .map((href) => ({ href, cleaned: cleanUrl(href) }))
    .filter((one) => one.cleaned !== null),
  strike: strikeTexts(105, 500).map((text) => ({ text, html: strikeHtml(text) })),
  code_language: codeClasses().map((class_name) => ({ class_name, label: codeLabel(class_name) })),
  limit: limitCases().map(({ chunk, times }) => ({
    chunk,
    times,
    exceeds: win.DOMSecurity.exceedsMarkdownLimit(chunk.repeat(times)),
  })),
  plain: PLAIN_TEXTS.map((text) => ({ text, ...plainView(text) })),
};

// The math guard, joined to the prompts of `ui_render.mjs` by name.
const prompts = [
  ...corpusInputs().map((one) => ({ ...one, set: "corpus" })),
  ...extraInputs().map((one) => ({ ...one, set: "extra" })),
  ...fuzzInputs().map((one) => ({ ...one, set: "fuzz" })),
];
const guard = [];
const restore = [];
const passes = [];
const FUZZ_PASSES = 350;
let fuzzSeen = 0;
for (const { name, text, set } of prompts) {
  const stage = page.stages(text);
  guard.push({ name, guarded: stage.guarded === text ? null : stage.guarded, segments: stage.segments });
  if (stage.segments.length > 0) {
    restore.push({ name, raw: stage.raw, segments: stage.segments, restored: stage.restored });
  }
  if (set === "fuzz") {
    fuzzSeen += 1;
    if (fuzzSeen > FUZZ_PASSES) continue;
  }
  passes.push({ name, markup: stage.restored, ...page.passes(stage.restored) });
}
for (const [name, markup] of PASS_FRAGMENTS) {
  passes.push({ name: `fragment:${name}`, markup, ...page.passes(markup) });
}

writeVectors("ui_render_rules", rules);
writeVectors("ui_render_math", { meta, guard, restore });
writeVectors("ui_render_passes", { meta, cases: passes });
console.error(
  `recorded ${rules.link_kinds.length} links, ${rules.image_kinds.length} images, ${rules.clean_urls.length} urls, ` +
    `${rules.strike.length} strike, ${rules.code_language.length} languages, ${rules.limit.length} limits, ` +
    `${rules.plain.length} plain, ${guard.length} guards, ${restore.length} restores, ${passes.length} passes`,
);
