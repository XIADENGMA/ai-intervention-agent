// Record the rules of the unsent text bar of `multi_task.js`: which closed task's text is offered
// back, how a preview is cut, and what the box holds after "restore". The Rust module `unsent`
// must give the same answers.
//
// The real `rememberUnsentText`, `unsentTextPreview` and `restoreUnsentText` run on fake
// elements. A text with a lone surrogate is left out because JSON cannot carry it.
//
//     node tools/golden/js/ui_unsent.mjs

import { rng, trickyStrings, writeVectors } from "./_util.mjs";
import { Box, makePage, peek, poke } from "./_s3_env.mjs";

const r = rng(20261203);

const box = new Box("feedback-text");
const bar = new Box("unsent-text-bar", { hidden: true });
const preview = new Box("unsent-text-preview");
const restoreButton = new Box("unsent-text-restore-btn");
const dismissButton = new Box("unsent-text-dismiss-btn");
const page = makePage({
  elements: {
    "feedback-text": box,
    "unsent-text-bar": bar,
    "unsent-text-preview": preview,
    "unsent-text-restore-btn": restoreButton,
    "unsent-text-dismiss-btn": dismissButton,
  },
});
const { ctx, byId } = page;
ctx.bindUnsentTextBar();

const IDS = ["a", "b", "c", "d", "task-1", "task-2", "", "x y", "中文-1"];
const TEXTS = [
  null, null, "", " ", "\n\t ", "\u00a0\ufeff", "hello", "  padded  ", "line one\nline two", "typing for b",
  "\u2028", "text\u2003", "😀 emoji", "x".repeat(120),
];

function pickText() {
  return r.chance(0.35) ? r.pick(trickyStrings(r.int(1, 1e6), 1, 12)) : r.pick(TEXTS);
}

function pickIds(max) {
  const count = r.int(0, max);
  const ids = [];
  for (let i = 0; i < count; i += 1) ids.push(r.pick(IDS));
  return ids;
}

// ---- which text is offered ----

const picks = [];
function recordPick(removed, completed, active, boxText, parked) {
  poke(ctx, "unsentText", "");
  // The bar keeps what an earlier case drew when nothing is found, so each case starts blank.
  bar.hidden = true;
  preview.textContent = "";
  ctx.activeTaskId = active;
  const saved = peek(ctx, "taskTextareaContents");
  for (const key of Object.keys(saved)) delete saved[key];
  for (const [key, value] of Object.entries(parked)) saved[key] = value;
  if (boxText === null) byId.delete("feedback-text");
  else {
    byId.set("feedback-text", box);
    box.value = boxText;
  }
  ctx.rememberUnsentText(removed, completed);
  picks.push({
    removed,
    completed,
    active,
    box_text: boxText,
    parked,
    unsent: peek(ctx, "unsentText"),
    bar_hidden: bar.hidden,
    bar_preview: preview.textContent,
  });
}

// The cases of `test_unsent_text_is_offered_back_r981.py`.
recordPick(["a"], [], "a", "my long answer", {});
recordPick([], ["a"], "a", "my long answer", {});
recordPick(["a"], [], "b", "typing for b", { a: "saved for a" });
recordPick(["a"], [], "a", "on screen", { c: "background" });
recordPick(["c", "a"], [], "a", "on screen", { c: "background" });
recordPick(["c"], ["a"], "a", "on screen", { c: "background" });
recordPick(["a"], [], "a", "  \n\t ", {});
recordPick([], [], "a", "still typing", {});
recordPick(["a"], [], "a", null, { a: "parked only" });
recordPick(["a"], [], null, "box with no task", { a: "parked" });
recordPick(["a", "b"], [], "b", "second on screen", { a: "first parked", b: "ignored parked" });
recordPick(["a", "b"], [], "a", "first on screen", { a: "x", b: "y" });
recordPick(["b"], ["a"], "a", "completed one on screen", { b: "removed one" });
recordPick(["", "a"], [], "", "empty id is not a task", { a: "kept" });
for (let i = 0; i < 300; i += 1) {
  const removed = pickIds(3);
  const completed = pickIds(3);
  const active = r.chance(0.2) ? null : r.pick(IDS);
  const boxText = r.chance(0.15) ? null : pickText() ?? "";
  const parked = {};
  for (const id of IDS) {
    if (id === "") continue;
    const text = pickText();
    if (text !== null && r.chance(0.5)) parked[id] = text;
  }
  recordPick(removed, completed, active, boxText, parked);
}

// ---- the preview ----

const previews = [];
function recordPreview(text) {
  previews.push({ text, preview: ctx.unsentTextPreview(text) });
}
const cut = (count, unit = "x") => unit.repeat(count);
for (const text of [
  "", " ", "a", "  a \n\n b\t\tc  ", "<b>first</b>\n\n  second " + "😀".repeat(100), cut(78), cut(79), cut(80), cut(81), cut(200),
  cut(40, "😀"), cut(41, "😀"), cut(79, "中"), cut(80, "中") + "z", "e\u0301".repeat(50), "e\u0301".repeat(41), "a" + " ".repeat(200) + "b",
  "\u00a0lead and trail\ufeff", "\u2028\u2029line separators\u2028", "\u0085not space\u0085", "tab\tinside", "👨‍👩‍👧".repeat(30),
  cut(79) + "  " + cut(5), cut(80) + " ", " " + cut(80),
]) {
  recordPreview(text);
}
for (let i = 0; i < 200; i += 1) recordPreview(r.pick(trickyStrings(r.int(1, 1e6), 1, r.pick([6, 24, 90, 120]))));

// ---- restore ----

const restores = [];
function recordRestore(current, unsent) {
  poke(ctx, "unsentText", unsent);
  box.value = current;
  box.focused = 0;
  box.selection = null;
  box.events = [];
  restoreButton.handlers.get("click")();
  restores.push({
    current,
    unsent,
    value: box.value,
    selection: box.selection,
    events: box.events,
    focused: box.focused,
    unsent_after: peek(ctx, "unsentText"),
    bar_hidden: bar.hidden,
  });
}
for (const [current, unsent] of [
  ["", "my long answer"], ["new start  \n", "my long answer"], ["   ", "old"], ["\n\t", "old"], ["  lead", "old"], ["a", "b"],
  ["trail \u00a0\ufeff", "old"], ["\u2028", "old"], ["x\u0085", "old"], ["😀 ", "😀"], ["中文  ", "text"], ["a\n\n\n", "b\n"],
]) {
  recordRestore(current, unsent);
}
for (let i = 0; i < 120; i += 1) {
  recordRestore(r.pick(trickyStrings(r.int(1, 1e6), 1, 14)), r.pick(trickyStrings(r.int(1, 1e6), 1, 14)) || "unsent");
}

// Dismiss leaves the box alone and focuses it.
poke(ctx, "unsentText", "offered");
box.value = "other";
box.focused = 0;
box.events = [];
dismissButton.handlers.get("click")();
const dismiss = {
  value: box.value,
  focused: box.focused,
  events: box.events,
  unsent_after: peek(ctx, "unsentText"),
  bar_hidden: bar.hidden,
};

writeVectors("ui_unsent", { picks, previews, restores, dismiss });
