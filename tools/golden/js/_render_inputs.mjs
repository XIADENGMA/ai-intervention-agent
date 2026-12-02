// The sets of Markdown prompts that the render recorders replay through the old page: the
// research corpus, the hand-written and harvested cases, the random documents and the short
// mixtures of lines. The names are the join key between the vector files, so every recorder
// takes its inputs from here.

import { HAND_CASES, fuzzMarkdown, lineMixtures, readInput } from "./_render_cases.mjs";

export const harvest = readInput("ui_render_harvest.json");

export const FUZZ_SEED = 20261202;
export const FUZZ_COUNT = 1500;
export const LINES_SEED = 20261203;
export const LINES_COUNT = 5000;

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

export function corpusInputs() {
  return readInput("ui_render_corpus.json");
}

export function extraInputs() {
  return [...HAND_CASES, ...harvested()];
}

export function fuzzInputs() {
  return fuzzMarkdown(FUZZ_SEED, FUZZ_COUNT);
}

export function lineInputs() {
  return lineMixtures(LINES_SEED, LINES_COUNT);
}
