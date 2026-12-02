// Record the pure rules of the task list that `multi_task.js` applies: the diff of two lists, the
// task to show, the ids that a recovered page remembers, the offline mark, the new-task summary and
// hint, the words and ring of a tab, and the way the tab bar changes. The Rust module `task_diff`
// must give the same answers.
//
// The tab functions run on a small fake DOM, and the recorder reads the result from the elements
// they built. A tab label that the page cuts through a surrogate pair is written as the browser
// draws it, with U+FFFD for the half character, because JSON cannot carry a lone surrogate.
//
//     node tools/golden/js/ui_task_diff.mjs

import path from "node:path";
import vm from "node:vm";
import { loadPageScripts, memoryStorage, PAGE_JS, rng, trickyStrings, writeVectors } from "./_util.mjs";
import { FakeElement, makeDocument } from "./_dom_env.mjs";

const r = rng(20261203);

const SEEN_KEY = "aiia:seen-task-ids";
const MARK_KEY = "aiia:offline-recovered-at";
const NOW = 1_700_000_000_000;

function makePage() {
  const document = makeDocument();
  const clock = { now: NOW };
  const RealDate = Date;
  function FakeDate(...args) {
    return args.length ? new RealDate(...args) : new RealDate(clock.now);
  }
  FakeDate.now = () => clock.now;
  FakeDate.prototype = RealDate.prototype;
  const timers = [];
  const ctx = loadPageScripts([path.join(PAGE_JS, "multi_task.js")], {
    document,
    Date: FakeDate,
    navigator: {},
    setTimeout: (fn, ms) => {
      timers.push({ fn, ms });
      return timers.length;
    },
    clearTimeout() {},
    setInterval: () => 1,
    clearInterval() {},
    addEventListener() {},
    console: { log() {}, info() {}, warn() {}, error() {}, debug() {} },
    fetch: async () => {
      throw new Error("the task_diff recorder does not read the network");
    },
    AbortController: class {
      abort() {}
    },
    sessionStorage: memoryStorage(),
  });
  ctx.window.AIIA_I18N = { t: (key, params) => (key === "page.countdown" ? `page.countdown|${params.seconds}` : key) };
  return { ctx, document, clock, timers };
}

const page = makePage();
const { ctx, document } = page;

// ---- tasks ----

const ID_POOL = [
  "t1", "t2", "t3", "t4", "t5", "task-1", "task-2", "a-b-c", "abcdefghijkl-1", "abcdefghijklm-1", "abcdefghij😀-7", "abcdefghi😀x-7",
  "abcdefghij😀xyz-7", "plain", "-", "a--b", "x-", "-y", "1", "2", "10", "4294967294", 'a"b', "a\\b", "line\nbreak", "ünï-1", "中文-1", "q'r",
  "sp ace-1", "tab\t-1", "session-2026-12-02-abcdef", "a-b",
];
const HEADER_POOL = [
  null, null, "", "  ", "Short", "  padded  ", "x".repeat(16), "x".repeat(17), "y".repeat(40), "😀".repeat(20), "中文 mixed 😀 label that is long", "\u00a0nbsp\u00a0",
  "\ufeffbom\ufeff", "\u0085nel\u0085", "a\u0301".repeat(10), "👨‍👩‍👧 family", "tab\tinside",
];
const ITER_POOL = [null, null, null, "", " ", " 2/5 ", "Round 3", "\u00a0x\u00a0", "\ufeffy"];
const STATUS_POOL = ["pending", "active", "active", "completed", "removed", "archived", undefined];
const TIMEOUT_POOL = [null, 0, -5, 30, 60, 240, 240, 3600];
const REMAINING_POOL = [null, 0, 1, 12, 59, 100, 240];
const PROMPT_POOL = ["", " ", "# Title\n\nbody", "  padded  ", "\u00a0\u00a0", "\ufeff", "\u0085", "x".repeat(100), "中文 😀", "\n\n\t", "a"];

function makeTask(id) {
  const task = {
    task_id: id,
    status: r.pick(STATUS_POOL),
    prompt: r.pick(PROMPT_POOL),
    created_at: null,
    auto_resubmit_timeout: r.pick(TIMEOUT_POOL),
    remaining_time: r.pick(REMAINING_POOL),
    deadline: null,
    extends_used: 0,
    extends_max: 3,
    feedback_placeholder: null,
    header_label: r.pick(HEADER_POOL),
    loop_id: null,
    loop_objective: null,
    loop_phase: null,
    success_criteria: null,
    iteration_label: r.pick(ITER_POOL),
  };
  if (task.status === undefined) delete task.status;
  return task;
}

function makeList(maxLen = 6) {
  const count = r.int(0, maxLen);
  const ids = [];
  while (ids.length < count) {
    const id = r.pick(ID_POOL);
    if (!ids.includes(id)) ids.push(id);
  }
  return ids.map(makeTask);
}

// A list that shares some ids with another one, in a new order, with new ones added.
function relatedList(base) {
  const keep = base.filter(() => r.chance(0.6)).map((task) => ({ ...task, status: r.pick(STATUS_POOL) }));
  const ids = new Set(keep.map((task) => task.task_id));
  for (let i = r.int(0, 2); i > 0; i -= 1) {
    const id = r.pick(ID_POOL);
    if (!ids.has(id)) {
      ids.add(id);
      keep.push(makeTask(id));
    }
  }
  if (r.chance(0.3)) keep.reverse();
  return keep.map((task) => {
    const copy = { ...task };
    if (copy.status === undefined) delete copy.status;
    return copy;
  });
}

// ---- the diff and the task to show ----

const diffs = [];
for (let i = 0; i < 300; i += 1) {
  const previous = makeList();
  const next = r.chance(0.7) ? relatedList(previous) : makeList();
  const result = ctx._buildTaskListDiff(previous, next);
  diffs.push({
    previous,
    next,
    added_ids: result.addedTaskIds,
    added_match: result.addedTasks.map((task) => task.task_id),
    removed_ids: result.removedTaskIds,
  });
}
// A list may hold one id twice. The old page keeps both entries.
for (let i = 0; i < 20; i += 1) {
  const base = makeList(4);
  const doubled = base.length ? [...base, { ...base[0] }] : base;
  const next = relatedList(doubled);
  const result = ctx._buildTaskListDiff(doubled, [...next, ...(next.length ? [{ ...next[0] }] : [])]);
  diffs.push({
    previous: doubled,
    next: [...next, ...(next.length ? [{ ...next[0] }] : [])],
    added_ids: result.addedTaskIds,
    added_match: result.addedTasks.map((task) => task.task_id),
    removed_ids: result.removedTaskIds,
  });
}

const refreshes = [];
for (let i = 0; i < 500; i += 1) {
  const tasks = makeList(7);
  if (r.chance(0.15)) tasks.push(makeTask(""));
  const preferred = r.pick([null, "", ...tasks.map((task) => task.task_id), "missing"]);
  const result = ctx._buildTaskRefreshState(tasks, preferred);
  refreshes.push({
    tasks,
    preferred,
    completed_ids: result.completedTaskIds,
    has_active_tasks: result.hasActiveTasks,
    server_active_index: result.serverActiveTask ? tasks.indexOf(result.serverActiveTask) : null,
    next_active_id: result.nextActiveTaskId,
  });
}

// ---- the ids that a recovered page remembers ----

const SEEN_RAWS = [
  null, "", "[]", '["a","b"]', "[1,2,3]", '["a",1,null,[1,2],true,{"x":1}]', '{"a":1}', "not json", "[1,", '"a"', "null", "123", '["é","😀"]',
  "[1.5,-0,1e21,1e-7]", '[["a","b"],[]]', "[true,false]", '["t1","t1"]', " [\"t1\"] ", "[\"a\"]x", "0", "false", '[""]', "[0.1,100000000000000000000000]",
];
for (const text of trickyStrings(5, 12, 8)) SEEN_RAWS.push(JSON.stringify([text, "t1"]));
const seenReads = SEEN_RAWS.map((raw) => {
  const store = memoryStorage();
  if (raw !== null) store.setItem(SEEN_KEY, raw);
  ctx.sessionStorage = store;
  const set = ctx._readSeenTaskIds();
  return { raw, ids: set === null ? null : [...set].sort() };
});

const seenWrites = [];
for (let i = 0; i < 60; i += 1) {
  const tasks = makeList(6);
  if (r.chance(0.2)) tasks.push(makeTask(""));
  const store = memoryStorage();
  ctx.sessionStorage = store;
  ctx._rememberSeenTaskIds(tasks);
  seenWrites.push({ tasks, text: store.getItem(SEEN_KEY) });
}

// ---- the offline mark ----

const markCases = [];
const markTexts = [
  null, "", " ", "abc", "0", "-5", "Infinity", "NaN", "1e3", "0x10", ` ${NOW} `, "1e999",
  String(NOW), String(NOW - 1), String(NOW - 1000), String(NOW - 59_999), String(NOW - 60_000), String(NOW - 60_001), String(NOW + 1), String(NOW + 60_000),
  String(NOW - 30_000.5), `${NOW - 5000}abc`, `0x${(NOW - 5000).toString(16)}`,
];
for (const raw of markTexts) {
  for (const offset of [0, 7, 61_000]) {
    const store = memoryStorage();
    if (raw !== null) store.setItem(MARK_KEY, raw);
    ctx.sessionStorage = store;
    page.clock.now = NOW + offset;
    const fresh = ctx._consumeOfflineRecoveryMark();
    markCases.push({ raw, now_ms: NOW + offset, fresh, removed: raw !== null && store.getItem(MARK_KEY) === null });
  }
}
page.clock.now = NOW;

// ---- the new-task summary and the hint ----

const summaries = PROMPT_POOL.concat(trickyStrings(9, 40, 10)).map((prompt) => ({ prompt, summary: ctx._newTaskSummary({ prompt }) }));
summaries.push({ prompt: null, summary: ctx._newTaskSummary({ prompt: null }), skip_rust: true });

const hints = [];
{
  const container = document.register("task-tabs-container", new FakeElement("div"));
  void container;
  for (const translated of ["page.noContent.newTasks", "", "3 neue Fragen", "Received 7 things", " ", null, 5]) {
    for (const count of [1, 2, 3, 12]) {
      ctx.window.AIIA_I18N = { t: (key) => (key === "page.noContent.newTasks" ? translated : key) };
      document.body.children = [];
      ctx.showNewTaskVisualHint(count);
      const hint = document.body.children[0];
      hints.push({ translated, count, label: hint.children[1].textContent });
    }
  }
  ctx.window.AIIA_I18N = { t: (key, params) => (key === "page.countdown" ? `page.countdown|${params.seconds}` : key) };
  document.unregister("task-tabs-container");
}

// ---- one tab ----

// What a tab holds, as text that the replay can compare: the label, the badge and the ring markup
// the page wrote, read back into its numbers.
function describeTab(tab) {
  const label = tab.children[0].textContent.toWellFormed();
  let iteration = null;
  let ring = null;
  for (const child of tab.children.slice(1)) {
    if (child.classes.has("task-tab-iter")) iteration = child.textContent;
    if (child.classes.has("countdown-ring")) {
      const html = child.innerHTML;
      const grab = (pattern) => {
        const found = html.match(pattern);
        if (!found) throw new Error(`the ring markup has no ${pattern}: ${html}`);
        return found[1];
      };
      ring = {
        stroke: grab(/stroke="([^"]*)"/),
        dasharray: grab(/stroke-dasharray="([^"]*)"/),
        dashoffset: grab(/stroke-dashoffset="([^"]*)"/),
        number: grab(/<span class="countdown-number">([^<]*)<\/span>/),
        title: child.title,
        element_id: child.id,
      };
    }
  }
  return { task_id: tab.dataset.taskId, label, iteration, ring };
}

function countdownEntry() {
  const roll = r.next();
  if (roll < 0.35) return null;
  const remaining = r.pick([0, 1, 5, 12, 59, 100, 239, 240, 12.5, "NaN", -3]);
  const timeout = r.pick([0, 60, 100, 240, 300, "NaN", 7]);
  return { remaining, timeout };
}

function install(taskId, entry) {
  const counts = ctx.window.taskCountdowns;
  for (const key of Object.keys(counts)) delete counts[key];
  if (entry) {
    counts[taskId] = {
      remaining: entry.remaining === "NaN" ? NaN : entry.remaining,
      timeout: entry.timeout === "NaN" ? NaN : entry.timeout,
      timer: "shared-countdown-ticker",
    };
  }
}

const tabs = [];
for (let i = 0; i < 400; i += 1) {
  const id = r.pick(ID_POOL);
  const task = makeTask(id);
  if (r.chance(0.5)) {
    task.auto_resubmit_timeout = r.pick([60, 100, 240, null]);
    task.status = r.pick(["pending", "active"]);
  }
  const entry = countdownEntry();
  const active = r.pick([null, id, "other"]);
  install(id, entry);
  ctx.activeTaskId = active;
  const tab = ctx.createTaskTab(task);
  tabs.push({ task, countdown: entry, active, tab: describeTab(tab) });
}
install("", null);

// ---- the bar ----

const bars = [];
{
  const container = document.register("task-tabs-container", new FakeElement("div"));
  const strip = document.register("task-tabs", new FakeElement("div"));
  let needsRebuild = null;
  const buildState = ctx._buildTaskTabRenderState;
  ctx._buildTaskTabRenderState = (tasks, tabsContainer) => {
    const state = buildState(tasks, tabsContainer);
    needsRebuild = state.needsRebuild;
    return state;
  };
  for (let i = 0; i < 700; i += 1) {
    const tasks = r.chance(0.75) ? makeList(6) : makeList(2);
    const open = tasks.filter((task) => task.status !== "completed");
    // The bar shows the open tasks, in order, most of the time. Otherwise it is out of date.
    let shown = open.map((task) => task.task_id);
    const roll = r.next();
    if (roll < 0.5) shown = shown.filter(() => r.chance(0.8));
    if (roll > 0.35 && roll < 0.65) shown = [...shown, ...[r.pick(ID_POOL), r.pick(ID_POOL)].filter((id) => !shown.includes(id) && r.chance(0.6))];
    if (roll > 0.8) shown.reverse();
    if (roll > 0.9) shown = [];
    shown = shown.filter((id, index) => shown.indexOf(id) === index);
    const exiting = r.chance(0.2) ? [r.pick(ID_POOL)].filter((id) => !shown.includes(id)) : [];
    const active = r.pick([null, ...open.map((task) => task.task_id), "other"]);

    strip.children = [];
    const tabElements = new Map();
    for (const id of [...shown, ...exiting]) {
      const el = new FakeElement("div");
      el.classes.add("task-tab");
      el.dataset.taskId = id;
      if (exiting.includes(id)) el.classes.add("task-tab-exit");
      if (r.chance(0.3)) el.classes.add("active");
      strip.appendChild(el);
      tabElements.set(el, id);
    }
    // Entries of the countdowns that the tabs read.
    const counts = ctx.window.taskCountdowns;
    for (const key of Object.keys(counts)) delete counts[key];
    const entries = {};
    for (const task of open) {
      if (r.chance(0.5)) {
        const entry = { remaining: r.pick([0, 5, 59, 240, 12.5]), timeout: r.pick([0, 60, 240]) };
        entries[task.task_id] = entry;
        counts[task.task_id] = { ...entry, timer: "shared-countdown-ticker" };
      }
    }
    container.classes.delete("hidden");
    if (r.chance(0.3)) container.classes.add("hidden");
    ctx.currentTasks = tasks;
    ctx.activeTaskId = active;
    needsRebuild = null;
    const beforeChildren = new Set(strip.children);
    const beforeExit = new Set(strip.children.filter((el) => el.classes.has("task-tab-exit")));
    const clearedBefore = strip.writes.length;
    ctx.renderTaskTabs();
    const cleared = strip.writes.slice(clearedBefore).some((write) => write[0] === "innerHTML");
    const finalTabs = strip.children.filter((el) => !el.classes.has("task-tab-exit"));
    const removed = strip.children.filter((el) => el.classes.has("task-tab-exit") && !beforeExit.has(el)).map((el) => el.dataset.taskId);
    const created = strip.children.filter((el) => !beforeChildren.has(el));
    let mode;
    if (needsRebuild === null) mode = "keep";
    else if (!needsRebuild) mode = "keep";
    else mode = cleared ? "rebuild" : "incremental";
    bars.push({
      tasks,
      shown,
      exiting,
      active,
      countdowns: entries,
      hide: container.classes.has("hidden"),
      mode,
      remove: removed,
      create: created.map((el) => describeTab(el)),
      active_tabs: finalTabs.filter((el) => el.classes.has("active")).map((el) => el.dataset.taskId),
      staggered: created.map((el) => el.style.animationDelay ?? null),
    });
  }
  ctx._buildTaskTabRenderState = buildState;
  void vm;
}

writeVectors("ui_task_diff", {
  diffs,
  refreshes,
  seen_reads: seenReads,
  seen_writes: seenWrites,
  offline_marks: markCases,
  summaries,
  hints,
  tabs,
  bars,
});
