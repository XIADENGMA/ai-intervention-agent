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
// ones), `contract/vectors/ui_render_fuzz.json[.gz]` (random documents) and
// `contract/vectors/ui_render_lines.json[.gz]` (short mixtures of lines).

import { createOldPage } from "./_render_oracle.mjs";
import { FUZZ_SEED, LINES_SEED, corpusInputs, extraInputs, fuzzInputs, lineInputs } from "./_render_inputs.mjs";
import { writeVectors } from "./_util.mjs";

const page = createOldPage({ prism: true });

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

const corpus = record(corpusInputs(), "corpus");
const extra = record(extraInputs(), "extra");
const fuzz = record(fuzzInputs(), "fuzz");
const lines = record(lineInputs(), "lines");

const names = new Set();
for (const one of [...corpus, ...extra, ...fuzz, ...lines]) {
  if (names.has(one.name)) throw new Error(`duplicate case name ${one.name}`);
  names.add(one.name);
}

const meta = {
  origin: "tools/golden/js/ui_render.mjs: the old pipeline of the page in jsdom",
  page_url: "http://127.0.0.1:8080/",
};
writeVectors("ui_render_corpus", { meta, corpus, extra });
writeVectors("ui_render_fuzz", { meta: { ...meta, seed: FUZZ_SEED }, fuzz });
writeVectors("ui_render_lines", { meta: { ...meta, seed: LINES_SEED }, lines });
console.error(`recorded ${corpus.length} corpus, ${extra.length} extra, ${fuzz.length} fuzz, ${lines.length} line mixtures`);
