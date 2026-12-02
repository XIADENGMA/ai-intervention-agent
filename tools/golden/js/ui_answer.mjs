// Record what the old page sends when the countdown of a task ends: the text that was typed, the
// options that were chosen, the images, and the resubmit prompt when nothing else was entered.
// The Rust functions `typed_feedback`, `selected_options`, `auto_answer` and `prompt_answer`
// of `aiia_ui_core::countdown` must give the same answers. A last group records the grace of the
// "service stopped" card (`noteServiceAnswered` of `app.js`), which a list that arrives from a live
// service ends.
//
// The real `multi_task.js` runs in a Node `vm` context. The page of a recorder case is a small
// fake: an answer box, an options container with check boxes, and the stores that the composer
// fills (`taskTextareaContents`, `taskOptionSets`, `taskOptionsStates`, `taskImages`). The call that
// sends the answer (`submitTaskFeedback`) and the request for the prompt
// (`fetchFeedbackPromptsFresh`) are spies that write down what they were given.
//
//     node tools/golden/js/ui_answer.mjs

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { loadPageScripts, memoryStorage, PAGE_JS, rng, writeVectors } from "./_util.mjs";

const r = rng(20261204);

function makePage() {
  const state = { textarea: null, container: null, prompts: null, processed: null };
  const calls = [];
  const document = {
    hidden: false,
    getElementById: (id) => (id === "feedback-text" ? state.textarea : id === "options-container" ? state.container : null),
    addEventListener() {},
    querySelector: () => null,
    querySelectorAll: () => [],
    contains: () => true,
    body: { contains: () => true },
    documentElement: { setAttribute() {}, getAttribute: () => null },
  };
  const ctx = loadPageScripts([path.join(PAGE_JS, "multi_task.js")], {
    document,
    navigator: {},
    setTimeout: () => 1,
    clearTimeout() {},
    setInterval: () => 1,
    clearInterval() {},
    addEventListener() {},
    console: { log() {}, info() {}, warn() {}, error() {}, debug() {} },
    sessionStorage: memoryStorage(),
    fetch: async () => {
      throw new Error("the answer recorder does not read the network");
    },
    AbortController: class {
      abort() {}
    },
    selectedImages: [],
  });
  ctx.window.AIIA_I18N = { t: (key) => key };
  ctx.submitTaskFeedback = async (...args) => {
    calls.push(args);
  };
  ctx.fetchFeedbackPromptsFresh = async () => state.prompts;
  ctx.waitForImageProcessing = async (images) => state.processed ?? images;
  return { ctx, state, calls };
}

const page = makePage();

// ---- the facts of one case ----
//
// A case is JSON. `undefined` is written by leaving the key out. A value that the page checks with
// `typeof x === "string"` is given in several types so that the check is part of the record.

const TASK_ID = "t1";

function container(spec) {
  if (spec === null) return null;
  const boxes = spec.boxes.map((box) => ({
    checked: box.checked,
    value: box.value,
    dataset: "recommended" in box ? { recommended: box.recommended } : undefined,
  }));
  return {
    dataset: "rendered" in spec ? { renderedTaskId: spec.rendered } : undefined,
    querySelectorAll: spec.query === false ? undefined : () => boxes,
  };
}

function setUp(facts) {
  const { ctx, state } = page;
  state.textarea = "textarea" in facts ? { value: facts.textarea } : null;
  state.container = container(facts.container ?? null);
  ctx.activeTaskId = facts.active ? TASK_ID : "other";
  ctx.taskTextareaContents = "saved" in facts ? { [TASK_ID]: facts.saved } : {};
  ctx.taskOptionSets = facts.known ? { [TASK_ID]: { options: facts.known.options, defaults: facts.known.defaults } } : {};
  ctx.taskOptionsStates = "states" in facts ? { [TASK_ID]: facts.states } : {};
  const images = (facts.images ?? []).map((item) => (item === null ? null : item.file ? { file: {} } : { file: null }));
  ctx.selectedImages = facts.active ? images : [];
  ctx.taskImages = facts.active ? {} : { [TASK_ID]: images };
  state.processed = facts.processed ? facts.processed.map((item) => (item === null ? null : item.file ? { file: {} } : { file: null })) : null;
  state.prompts = "prompts" in facts ? facts.prompts : null;
  ctx.autoSubmitAttempted = {};
}

// ---- typed text ----

const TEXTS = ["", "   ", "\u00a0", "\ufeff", "\u0085", "\u2028", "\n\t", "hello", "  padded  ", "line\nbreak", "中文 😀", "x".repeat(40)];
const NON_STRINGS = [42, null, true, ["a"], { v: 1 }];

const typedCases = [];
for (const active of [true, false]) {
  for (const textarea of [undefined, ...TEXTS.slice(0, 9), ...NON_STRINGS.slice(0, 3)]) {
    for (const saved of [undefined, ...TEXTS.slice(0, 8), 7, null]) {
      const facts = { active };
      if (textarea !== undefined) facts.textarea = textarea;
      if (saved !== undefined) facts.saved = saved;
      setUp(facts);
      typedCases.push({ facts, want: page.ctx.collectTypedFeedbackForTask(TASK_ID) });
    }
  }
}

// ---- chosen options ----

const LABELS = ["Yes", "No", "Maybe", "", "  spaced  ", "中文", "😀", "a,b"];

function randomBoxes() {
  const count = r.pick([0, 1, 2, 2, 3, 4]);
  const boxes = [];
  for (let index = 0; index < count; index += 1) {
    const box = { checked: r.pick([true, true, true, false, false, "true", null]), value: r.pick(LABELS) };
    const recommended = r.pick(["true", "true", "false", "false", "TRUE", "", undefined]);
    if (recommended !== undefined) box.recommended = recommended;
    boxes.push(box);
  }
  return boxes;
}

function randomContainer() {
  if (r.chance(0.2)) return null;
  const spec = { boxes: randomBoxes() };
  const rendered = r.pick([TASK_ID, TASK_ID, TASK_ID, TASK_ID, TASK_ID, "other", "", undefined, 5]);
  if (rendered !== undefined) spec.rendered = rendered;
  if (r.chance(0.1)) spec.query = false;
  return spec;
}

function randomKnown() {
  if (r.chance(0.15)) return null;
  const count = r.pick([0, 1, 2, 3, 4]);
  const options = Array.from({ length: count }, () => r.pick(LABELS));
  const defaults = Array.from({ length: r.pick([0, count, count, count, count + 1]) }, () => r.pick([true, true, true, false, false, "true", null]));
  return { options, defaults };
}

function randomStates(count) {
  const kind = r.pick(["none", "array", "array", "array", "object", "ids", "ids", "short", "null", "empty"]);
  if (kind === "none") return undefined;
  if (kind === "null") return null;
  if (kind === "empty") return r.pick([[], {}]);
  const ticks = Array.from({ length: kind === "short" ? Math.max(0, count - 1) : count }, () => r.pick([true, true, false, false, "x", 0, null]));
  if (kind === "array" || kind === "short") return ticks;
  const out = {};
  ticks.forEach((tick, index) => {
    out[kind === "object" ? index : `option-${index}`] = tick;
  });
  return out;
}

function randomOptionFacts() {
  const facts = { active: r.chance(0.75) };
  const spec = randomContainer();
  if (spec !== null) facts.container = spec;
  const known = randomKnown();
  if (known !== null) {
    facts.known = known;
    const states = randomStates(known.options.length);
    if (states !== undefined) facts.states = states;
  }
  return facts;
}

const optionCases = [];
for (let index = 0; index < 1600; index += 1) {
  const facts = randomOptionFacts();
  setUp(facts);
  optionCases.push({ facts, want: page.ctx.collectSelectedOptionsForTask(TASK_ID) });
}

// ---- the answer ----

const PROMPTS = [undefined, null, {}, { resubmit_prompt: "" }, { resubmit_prompt: "Please continue" }, { resubmit_prompt: "   " }, { resubmit_prompt: "继续 😀" }];

function randomImages() {
  const count = r.pick([0, 0, 0, 1, 2, 3]);
  return Array.from({ length: count }, () => r.pick([{ file: true }, { file: true }, { file: false }, null]));
}

const answerCases = [];
for (let index = 0; index < 1600; index += 1) {
  const facts = randomOptionFacts();
  if (r.chance(0.5)) facts.textarea = r.pick(TEXTS);
  if (r.chance(0.5)) facts.saved = r.pick(TEXTS);
  const images = randomImages();
  if (images.length) {
    facts.images = images;
    // Compression may drop the file of an image, or hand back a hole.
    if (r.chance(0.5)) facts.processed = images.map((item) => (item !== null && r.chance(0.7) ? { file: item.file && r.chance(0.8) } : item));
  }
  const prompts = r.pick(PROMPTS);
  if (prompts !== undefined) facts.prompts = prompts;
  setUp(facts);
  page.calls.length = 0;
  await page.ctx.autoSubmitTask(TASK_ID);
  let want = null;
  if (page.calls.length > 1) throw new Error("the answer was sent twice");
  if (page.calls.length === 1) {
    const [taskId, text, options, sent, onlyPrompt] = page.calls[0];
    if (taskId !== TASK_ID) throw new Error(`the answer went to ${taskId}`);
    want = { text, options: JSON.parse(JSON.stringify(options)), images: sent.length, only_prompt: onlyPrompt === true };
  }
  answerCases.push({ facts, want });
}

// ---- the grace of the "service stopped" card ----
//
// `noteServiceAnswered` is the one rule of `app.js` that the list needs. The page file cannot be
// loaded without its whole document, so the recorder cuts the constant and the function out of the
// file at the lines that the inventory names, and stops at once if they have moved.

function closedCardRule() {
  const lines = fs.readFileSync(path.join(PAGE_JS, "app.js"), "utf8").split("\n");
  const constant = lines.findIndex((line) => line.startsWith("const CLOSED_CARD_GRACE_MS"));
  const start = lines.findIndex((line) => line.startsWith("function noteServiceAnswered"));
  if (constant < 0 || start < 0) throw new Error("the closed card rule has moved in app.js");
  const end = lines.findIndex((line, index) => index > start && line === "}");
  const source = [lines[constant], "let _closedCard = null;", "let _left = 0;", "function leaveClosedTerminalState() { _left += 1; return true; }", ...lines.slice(start, end + 1)].join("\n");
  const clock = { now: 0 };
  const sandbox = { Date: { now: () => clock.now } };
  const context = vm.createContext(sandbox);
  vm.runInContext(source, context);
  return {
    grace: vm.runInContext("CLOSED_CARD_GRACE_MS", context),
    run(closedAt, now) {
      clock.now = now;
      vm.runInContext("_left = 0", context);
      vm.runInContext(closedAt === null ? "_closedCard = null" : `_closedCard = { at: ${closedAt} }`, context);
      const answer = vm.runInContext("noteServiceAnswered()", context);
      return { answer, left: vm.runInContext("_left", context) };
    },
  };
}

const card = closedCardRule();
const closedCardCases = [];
const CLOSED_AT = 1_700_000_000_000;
for (const since of [-1_000_000, -5001, -5000, -1, 0, 1, 2500, 4998, 4999, 5000, 5001, 5002, 10_000, 3_600_000]) {
  const result = card.run(CLOSED_AT, CLOSED_AT + since);
  closedCardCases.push({ closed_at: CLOSED_AT, now: CLOSED_AT + since, want: result.answer });
  if (result.answer !== (result.left === 1)) throw new Error("the card was left without a true answer");
}
{
  const result = card.run(null, CLOSED_AT);
  closedCardCases.push({ closed_at: null, now: CLOSED_AT, want: result.answer });
}

writeVectors("ui_answer", {
  task_id: TASK_ID,
  grace_ms: card.grace,
  typed: typedCases,
  options: optionCases,
  answer: answerCases,
  closed_card: closedCardCases,
});
