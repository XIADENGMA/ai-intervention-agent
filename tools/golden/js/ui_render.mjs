// Records what the old page shows for a Markdown prompt.
//
// Each case is run through the real old pipeline (see `_render_oracle.mjs`): the math guard,
// `marked` with the page's extensions, the restore of the math, and the passes over the DOM for
// code blocks, strikethrough, links and images. The file keeps the markup of `#description`
// afterwards and the facts that the page reads from it: whether MathJax is needed, the text that
// each copy button was made for, and the images that become zoomable.
//
//     node tools/golden/js/ui_render.mjs
//
// Writes `contract/vectors/ui_render_corpus.json[.gz]` (the 115 research cases and the hand-written
// ones) and `contract/vectors/ui_render_fuzz.json[.gz]` (random documents).

import { createOldPage } from "./_render_oracle.mjs";
import { HAND_CASES, fuzzMarkdown, readInput } from "./_render_cases.mjs";
import { writeVectors } from "./_util.mjs";

const page = createOldPage();
const harvest = readInput("ui_render_harvest.json");

const FUZZ_SEED = 20261202;
const FUZZ_COUNT = 1500;

function fromTable(prefix, table) {
  return Object.entries(table).map(([name, text]) => ({ name: `${prefix}:${name}`, text }));
}

// A destination that Markdown can carry between angle brackets.
function carriable(value) {
  return !/[\n\r<>\\]/.test(value);
}

function harvested() {
  const cases = [
    ...fromTable("r1058", harvest.r1058_shown),
    ...fromTable("r1057", harvest.r1057_cases),
    ...fromTable("r1057_control", harvest.r1057_controls),
    ...fromTable("r769", harvest.r769_cases),
    ...fromTable("r769_attack", harvest.r769_attacks),
    ...fromTable("r769_context", harvest.r769_contexts),
  ];
  for (const text of Object.keys(harvest.r801_MARKDOWN)) cases.push({ name: `r801_markdown:${text.slice(0, 40)}`, text });
  const hrefs = [
    ...harvest.r801_LEFT_ALONE,
    ...harvest.r801_NEW_TAB,
    ...harvest.r801_NOT_A_LINK,
  ];
  hrefs.filter(carriable).forEach((href, index) => {
    cases.push({ name: `r801_link:${index}`, text: `before [label](<${href}>) after` });
  });
  harvest.r886_corpus.filter(carriable).forEach((src, index) => {
    cases.push({ name: `r886_image:${index}`, text: `before ![alt text](<${src}>) after` });
  });
  return cases;
}

function record(cases, set) {
  return cases.map(({ name, text }) => {
    const shown = page.render(text);
    return {
      name,
      set,
      text,
      html: shown.html,
      has_math: shown.has_math,
      copied: shown.copied,
      zoomable: shown.zoomable,
    };
  });
}

const corpus = record(readInput("ui_render_corpus.json"), "corpus");
const extra = record([...HAND_CASES, ...harvested()], "extra");
const fuzz = record(fuzzMarkdown(FUZZ_SEED, FUZZ_COUNT), "fuzz");

const names = new Set();
for (const one of [...corpus, ...extra, ...fuzz]) {
  if (names.has(one.name)) throw new Error(`duplicate case name ${one.name}`);
  names.add(one.name);
}

const meta = {
  origin: "tools/golden/js/ui_render.mjs: the old pipeline of the page in jsdom",
  page_url: "http://127.0.0.1:8080/",
};
writeVectors("ui_render_corpus", { meta, corpus, extra });
writeVectors("ui_render_fuzz", { meta: { ...meta, seed: FUZZ_SEED }, fuzz });
console.error(`recorded ${corpus.length} corpus, ${extra.length} extra, ${fuzz.length} fuzz cases`);
