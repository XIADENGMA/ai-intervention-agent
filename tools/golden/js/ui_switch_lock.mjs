// Record the lock that a manual tab switch holds: `switchTask` of `multi_task.js` with the timers
// of the page under the control of the recorder. The Rust module `switch_lock` must give the same
// events, the same lock state and the same timers after every step.
//
// Each scenario is a list of operations: a click on a tab, an answer of the server to one of the
// activation requests, or a span of time. The real `switchTask` runs, and the parts that other
// slices own (drawing the tabs, loading the details, the status line, the read of the task list)
// are replaced by functions that write one line to a log.
//
//     node tools/golden/js/ui_switch_lock.mjs

import { rng, writeVectors } from "./_util.mjs";
import { makePage, peek } from "./_s3_env.mjs";

const r = rng(20261204);

const IDS = ["a", "b", "c", "x y", "中文", "a/b", "q?x=1"];
const SPANS = [1, 49, 50, 150, 199, 200, 201, 249, 250, 1000, 9999, 10000, 14999, 15000, 20000];
const OUTCOMES = ["ok", "ok", "ok", "refused", "bad_json", "network"];

class CustomEvent {
  constructor(type, init) {
    this.type = type;
    this.detail = init && init.detail;
  }
}

async function run(ops) {
  const page = makePage({ extra: { CustomEvent } });
  const { ctx, timers } = page;
  const log = [];
  const requests = [];
  ctx.dispatchEvent = (event) => {
    log.push(`${event.type}:${event.detail.taskId}`);
    return true;
  };
  ctx.renderTaskTabs = () => {};
  ctx.showRememberedOptionsOfActiveTask = () => {};
  ctx.loadTaskDetails = () => Promise.resolve();
  ctx.showStatus = (message, kind) => log.push(`status:${kind}:${message}`);
  ctx.fetchAndApplyTasks = (reason) => log.push(`read:${reason}`);
  ctx.fetchWithTimeout = (url, options, ms) =>
    new Promise((resolve, reject) => {
      const id = decodeURIComponent(url.split("/")[3]);
      log.push(`activate:${id}:${options.method}:${ms}`);
      requests.push({ resolve, reject, done: false });
    });

  const steps = [];
  for (const op of ops) {
    const before = log.length;
    if (op.op === "switch") {
      ctx.switchTask(op.id);
    } else if (op.op === "answer") {
      const request = requests[op.n];
      request.done = true;
      if (op.how === "ok") request.resolve({ json: async () => ({ success: true }) });
      else if (op.how === "refused") request.resolve({ json: async () => ({ success: false, error: "no" }) });
      else if (op.how === "bad_json") request.resolve({ json: async () => { throw new Error("not json"); } });
      else request.reject(new Error("network"));
      // The chain of promises in the page has only microtasks. One turn of the loop runs them all.
      await new Promise((resolve) => setImmediate(resolve));
    } else {
      timers.advance(op.ms);
    }
    steps.push({
      switching: peek(ctx, "isManualSwitching"),
      seq: peek(ctx, "manualSwitchSeq"),
      active: ctx.activeTaskId,
      log: log.slice(before),
      timers: timers.pending().map((timer) => timer.ms),
    });
  }
  return steps;
}

function randomScenario() {
  const ops = [];
  let requests = 0;
  const open = new Set();
  const length = r.int(3, 12);
  for (let i = 0; i < length; i += 1) {
    const roll = r.int(0, 9);
    if (roll < 4 || requests === 0) {
      ops.push({ op: "switch", id: r.pick(IDS) });
      open.add(requests);
      requests += 1;
    } else if (roll < 7 && open.size > 0) {
      const n = r.pick([...open]);
      open.delete(n);
      ops.push({ op: "answer", n, how: r.pick(OUTCOMES) });
    } else {
      ops.push({ op: "advance", ms: r.pick(SPANS) });
    }
  }
  return ops;
}

const named = [
  ["a click that is answered at once opens the lock after 200 ms", [
    { op: "switch", id: "a" }, { op: "answer", n: 0, how: "ok" }, { op: "advance", ms: 199 }, { op: "advance", ms: 1 },
  ]],
  ["a slow answer keeps the lock closed until it comes", [
    { op: "switch", id: "a" }, { op: "advance", ms: 5000 }, { op: "answer", n: 0, how: "ok" },
  ]],
  ["no answer at all: the cap opens the lock", [
    { op: "switch", id: "a" }, { op: "advance", ms: 14999 }, { op: "advance", ms: 1 }, { op: "answer", n: 0, how: "network" },
  ]],
  ["two clicks: only the second one opens the lock", [
    { op: "switch", id: "a" }, { op: "switch", id: "b" }, { op: "answer", n: 0, how: "ok" }, { op: "advance", ms: 300 },
    { op: "answer", n: 1, how: "ok" },
  ]],
  ["two clicks and the cap of the first one fires while the second waits", [
    { op: "switch", id: "a" }, { op: "advance", ms: 100 }, { op: "switch", id: "b" }, { op: "advance", ms: 14950 },
    { op: "advance", ms: 100 }, { op: "advance", ms: 1000 },
  ]],
  ["a refused activation of the task on screen reads the list again", [
    { op: "switch", id: "a" }, { op: "answer", n: 0, how: "refused" }, { op: "advance", ms: 200 }, { op: "advance", ms: 50 },
  ]],
  ["a refused activation of a task that is no longer on screen is silent", [
    { op: "switch", id: "a" }, { op: "switch", id: "b" }, { op: "answer", n: 0, how: "refused" },
    { op: "answer", n: 1, how: "ok" }, { op: "advance", ms: 300 },
  ]],
  ["a body that is not JSON and a network error recover as well", [
    { op: "switch", id: "a" }, { op: "answer", n: 0, how: "bad_json" }, { op: "advance", ms: 300 },
    { op: "switch", id: "b" }, { op: "answer", n: 1, how: "network" }, { op: "advance", ms: 300 },
  ]],
  ["a click on the task that is on screen switches again", [
    { op: "switch", id: "a" }, { op: "answer", n: 0, how: "ok" }, { op: "advance", ms: 200 },
    { op: "switch", id: "a" }, { op: "answer", n: 1, how: "ok" }, { op: "advance", ms: 200 },
  ]],
  ["a refused activation after the lock was opened by the cap", [
    { op: "switch", id: "a" }, { op: "advance", ms: 15000 }, { op: "answer", n: 0, how: "refused" }, { op: "advance", ms: 250 },
  ]],
];

const scenarios = [];
for (const [name, ops] of named) {
  scenarios.push({ name, ops, steps: await run(ops) });
}
for (let i = 0; i < 400; i += 1) {
  const ops = randomScenario();
  scenarios.push({ name: `random ${i}`, ops, steps: await run(ops) });
}

writeVectors("ui_switch_lock", { scenarios });
