// Record what the composer keeps for each task while another task is on screen: `setActiveTaskId`
// with `saveComposerState`, `clearComposerInputs` and `restoreComposerInputs`, the two autosave
// handlers, `clearTaskLocalState`, and the request for the focus. The Rust module `composer_port`
// must leave the same text, option boxes and pictures on screen and parked after every step.
//
// The real functions run on fake elements. The option boxes are drawn by the details of a task,
// which another slice owns, so an operation draws them here the way that code does: it writes the
// owner into `dataset.renderedTaskId` and makes the checkboxes.
//
//     node tools/golden/js/ui_composer.mjs

import vm from "node:vm";

import { rng, writeVectors } from "./_util.mjs";
import { Box, makePage, peek } from "./_s3_env.mjs";

const r = rng(20261205);

const IDS = ["a", "b", "c", "d"];
const TEXTS = ["", "one", "second draft", "line\nbreak", "😀", "  spaced  ", "x".repeat(40)];
const START = 1_700_000_000_000;

function build() {
  const textarea = new Box("feedback-text");
  const previews = new Box("image-previews", { innerHTML: "" });
  const options = new Box("options-container");
  options.checkboxes = [];
  options.querySelectorAll = (selector) => {
    if (selector !== 'input[type="checkbox"]') throw new Error(`unexpected selector ${selector}`);
    return options.checkboxes;
  };
  const page = makePage({
    elements: { "feedback-text": textarea, "image-previews": previews, "options-container": options },
  });
  const { ctx } = page;
  // The page keeps its pictures in a top-level `let` of `image-upload.js`.
  vm.runInContext("let selectedImages = [];", ctx);
  const counter = { refreshes: 0 };
  ctx.window.AIIA_FEEDBACK_CHAR_COUNTER = {
    refresh() {
      counter.refreshes += 1;
    },
  };
  ctx.renderImagePreview = () => {};
  ctx.updateImageCounter = () => {};
  ctx.updateImagePreviewVisibility = () => {};
  return { ...page, textarea, options, counter };
}

// The states of the option boxes as a list of flags. The page parks an array and the autosave of
// the options writes an object with the id of each box, and both are read by position later.
function flags(states) {
  if (Array.isArray(states)) return states.map(Boolean);
  const out = [];
  for (const [key, value] of Object.entries(states)) {
    const match = /^option-(\d+)$/.exec(key);
    if (!match) throw new Error(`unexpected key ${key}`);
    out[Number(match[1])] = Boolean(value);
  }
  return out;
}

function sorted(object, map) {
  const out = {};
  for (const key of Object.keys(object).sort()) {
    const value = map(object[key]);
    if (value !== undefined) out[key] = value;
  }
  return out;
}

function snapshot(page) {
  const { ctx, textarea, options, counter } = page;
  return {
    active: peek(ctx, "activeTaskId"),
    text: textarea.value,
    images: peek(ctx, "selectedImages").map((item) => item.id),
    options: {
      owner: options.dataset.renderedTaskId ?? null,
      states: options.checkboxes.map((box) => box.checked),
    },
    parked: {
      text: sorted(peek(ctx, "taskTextareaContents"), (text) => (typeof text === "string" ? text : undefined)),
      options: sorted(peek(ctx, "taskOptionsStates"), flags),
      images: sorted(peek(ctx, "taskImages"), (list) => (list.length > 0 ? list.map((item) => item.id) : undefined)),
    },
    loads: counter.refreshes,
    typing: { at: ctx.window.lastFeedbackTypingAtMs ?? null, task: ctx.window.lastFeedbackTypingTaskId ?? null },
  };
}

function apply(page, op) {
  const { ctx, textarea, options } = page;
  switch (op.op) {
    case "tasks":
      ctx.window.currentTasks.length = 0;
      for (const [id, status] of op.list) ctx.window.currentTasks.push({ task_id: id, status });
      break;
    case "activate":
      ctx.setActiveTaskId(op.id);
      break;
    case "type":
      textarea.value = op.text;
      ctx.handleRealtimeTextareaAutosave({ currentTarget: textarea });
      break;
    case "type_quiet":
      textarea.value = op.text;
      break;
    case "draw_options":
      options.dataset.renderedTaskId = op.owner;
      options.checkboxes = op.states.map((checked, n) => ({ id: `option-${n}`, checked, type: "checkbox" }));
      break;
    case "tick":
      options.checkboxes[op.index].checked = op.checked;
      ctx.handleRealtimeOptionsAutosave({ target: options.checkboxes[op.index], currentTarget: options });
      break;
    case "images":
      vm.runInContext(`selectedImages = ${JSON.stringify(op.ids.map((id) => ({ id, name: id })))}`, ctx);
      break;
    case "forget":
      ctx.clearTaskLocalState(op.id);
      break;
    default:
      throw new Error(`unknown op ${op.op}`);
  }
}

function run(ops) {
  const page = build();
  return ops.map((op, index) => {
    page.clock.now = START + (index + 1) * 1000;
    apply(page, op);
    return snapshot(page);
  });
}

// A random walk. A tick needs a box to tick, so the walk runs on a page of its own and picks the
// box among those that are drawn at that step; a tick with no box drawn is left out.
function randomOps() {
  const page = build();
  const ops = [{ op: "tasks", list: [["a", "active"], ["b", "pending"], ["c", "pending"]] }];
  const length = r.int(4, 16);
  for (let i = 0; i < length; i += 1) {
    const roll = r.int(0, 19);
    let op;
    if (roll < 5) op = { op: "activate", id: r.chance(0.1) ? null : r.pick(IDS) };
    else if (roll < 9) op = { op: "type", text: r.pick(TEXTS) };
    else if (roll < 10) op = { op: "type_quiet", text: r.pick(TEXTS) };
    else if (roll < 12) {
      op = { op: "draw_options", owner: r.pick(IDS), states: Array.from({ length: r.int(0, 4) }, () => r.chance(0.5)) };
    } else if (roll < 14) {
      if (page.options.checkboxes.length === 0) continue;
      op = { op: "tick", index: r.int(0, page.options.checkboxes.length - 1), checked: r.chance(0.5) };
    } else if (roll < 16) op = { op: "images", ids: Array.from({ length: r.int(0, 3) }, () => `i${r.int(1, 9)}`) };
    else if (roll < 17) op = { op: "forget", id: r.pick(IDS) };
    else {
      const list = IDS.filter(() => r.chance(0.7)).map((id) => [id, r.chance(0.3) ? "completed" : r.pick(["active", "pending"])]);
      op = { op: "tasks", list };
    }
    page.clock.now = START + (ops.length + 1) * 1000;
    apply(page, op);
    ops.push(op);
  }
  return ops;
}

const named = [
  ["a text, an option and a picture come back after a round trip", [
    { op: "tasks", list: [["a", "active"], ["b", "pending"]] }, { op: "activate", id: "a" },
    { op: "draw_options", owner: "a", states: [true, false, true] }, { op: "type", text: "for a" },
    { op: "images", ids: ["i1", "i2"] }, { op: "activate", id: "b" }, { op: "type", text: "for b" },
    { op: "activate", id: "a" }, { op: "activate", id: "b" },
  ]],
  ["a task that closed is not parked", [
    { op: "tasks", list: [["a", "active"], ["b", "pending"]] }, { op: "activate", id: "a" }, { op: "type", text: "lost" },
    { op: "tasks", list: [["a", "completed"], ["b", "active"]] }, { op: "activate", id: "b" },
  ]],
  ["a task that left the list is not parked", [
    { op: "tasks", list: [["a", "active"], ["b", "pending"]] }, { op: "activate", id: "a" }, { op: "type", text: "lost" },
    { op: "tasks", list: [["b", "active"]] }, { op: "activate", id: "b" },
  ]],
  ["the options are parked for the task they were drawn for", [
    { op: "tasks", list: [["a", "active"], ["b", "pending"]] }, { op: "activate", id: "a" },
    { op: "draw_options", owner: "b", states: [true] }, { op: "activate", id: "b" },
    { op: "draw_options", owner: "b", states: [true, true] }, { op: "activate", id: "a" },
  ]],
  ["a task with no options drawn parks an empty list", [
    { op: "tasks", list: [["a", "active"], ["b", "pending"]] }, { op: "activate", id: "a" },
    { op: "draw_options", owner: "a", states: [] }, { op: "activate", id: "b" },
  ]],
  ["a tick is written under the task the boxes were drawn for", [
    { op: "tasks", list: [["a", "active"], ["b", "pending"]] }, { op: "activate", id: "a" },
    { op: "draw_options", owner: "a", states: [false, false] }, { op: "tick", index: 1, checked: true },
    { op: "activate", id: "b" }, { op: "tick", index: 0, checked: true }, { op: "activate", id: "a" },
  ]],
  ["a text typed with no task on screen is parked for nobody", [
    { op: "tasks", list: [["a", "active"]] }, { op: "type", text: "before any task" }, { op: "activate", id: "a" },
    { op: "type", text: "now for a" },
  ]],
  ["the first task keeps what was typed before it came", [
    { op: "tasks", list: [["a", "active"]] }, { op: "type_quiet", text: "early" }, { op: "activate", id: "a" },
  ]],
  ["a task that leaves forgets its parked state", [
    { op: "tasks", list: [["a", "active"], ["b", "pending"]] }, { op: "activate", id: "a" }, { op: "type", text: "a" },
    { op: "images", ids: ["i1"] }, { op: "activate", id: "b" }, { op: "forget", id: "a" }, { op: "activate", id: "a" },
  ]],
  ["the same task twice parks nothing and loads nothing", [
    { op: "tasks", list: [["a", "active"]] }, { op: "activate", id: "a" }, { op: "type", text: "x" },
    { op: "activate", id: "a" },
  ]],
  ["no active task parks the one that was on screen", [
    { op: "tasks", list: [["a", "active"]] }, { op: "activate", id: "a" }, { op: "type", text: "x" },
    { op: "activate", id: null }, { op: "activate", id: "a" },
  ]],
  ["an empty id is no task", [
    { op: "tasks", list: [["a", "active"]] }, { op: "activate", id: "a" }, { op: "type", text: "x" },
    { op: "activate", id: "" }, { op: "activate", id: "a" },
  ]],
  ["pictures that were removed before leaving do not come back", [
    { op: "tasks", list: [["a", "active"], ["b", "pending"]] }, { op: "activate", id: "a" },
    { op: "images", ids: ["i1", "i2"] }, { op: "activate", id: "b" }, { op: "activate", id: "a" },
    { op: "images", ids: [] }, { op: "activate", id: "b" }, { op: "activate", id: "a" },
  ]],
];

const scenarios = [];
for (const [name, ops] of named) scenarios.push({ name, ops, steps: run(ops) });
for (let i = 0; i < 400; i += 1) {
  const ops = randomOps();
  scenarios.push({ name: `random ${i}`, ops, steps: run(ops) });
}

// ---- the request for the focus ----

// One call of `maybeApplyPendingInputFocus` with a request made `ago` milliseconds before it, or
// no request when `ago` is null, a box in the state `field` and the page hidden or not. The
// answer is what the call did: how often it focused, and what became of the request.
function focusCase(ago, hidden, field) {
  const textarea = new Box("feedback-text", { style: { display: "" } });
  const page = makePage({ elements: { "feedback-text": textarea } });
  const { ctx, clock, document, byId } = page;
  const requestedAt = ago === null ? 0 : clock.now - ago;
  ctx.window.__aiiaFocusInputRequestAtMs = requestedAt;
  document.hidden = hidden;
  if (field === "missing") byId.delete("feedback-text");
  textarea.focus = field === "no_focus" ? undefined : Box.prototype.focus;
  textarea.style.display = field === "hidden" ? "none" : "";
  ctx.maybeApplyPendingInputFocus();
  const after = ctx.window.__aiiaFocusInputRequestAtMs;
  return {
    ago,
    hidden,
    field,
    focused: textarea.focused,
    request: after === requestedAt ? "kept" : after === 0 ? "ended" : "other",
  };
}

const AGOS = [null, 0, 1, 100, 7999, 8000, 8001, 20000];
const focus = [];
for (const ago of AGOS) {
  for (const hidden of [false, true]) {
    for (const field of ["shown", "hidden", "missing", "no_focus"]) focus.push(focusCase(ago, hidden, field));
  }
}

writeVectors("ui_composer", { scenarios, focus });
