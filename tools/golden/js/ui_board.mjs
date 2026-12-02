// Record what the old page does with the task list: the countdowns, the notices, the tabs, the
// lock of a task switch and the sign-in guard. The Rust machine `Board` must give the same effects
// and hold the same state after every step.
//
// The real `multi_task.js` runs in a Node `vm` context with a fake clock, a fake `fetch`, a fake
// session storage and a small model of the server (see `_board_env.mjs`). A step of a trace holds
// the time of the call, the input in the shape of the Rust `Input`, the effects in order, and the
// state keys that changed or went away.
//
// The scripted worlds cover the odd cases: the clock that jumps, a tab that stays hidden for
// minutes, an extension that the server refuses, two reads that cross, a list that arrives during a
// task switch, a sign-in that ends. The random worlds mix all of it with a seeded generator, so the
// same run gives the same file.
//
//     node tools/golden/js/ui_board.mjs

import { rng, writeVectors } from "./_util.mjs";
import { BoardWorld, OFFLINE_KEY, SEEN_KEY, SIGN_IN_KEY } from "./_board_env.mjs";

const files = { ui_board: [], ui_board_random_1: [], ui_board_random_2: [] };
let target = files.ui_board;

async function record(name, options, steps) {
  const world = new BoardWorld(options);
  await world.run(steps);
  target.push({ name, trace: world.trace() });
}

// A script helper: add the tasks, then do the rest at the same time.
const add = (...tasks) => (server) => {
  for (const task of tasks) server.add(task);
};

// ---- the countdown ----

await record(
  "a countdown runs to zero and the answer is sent once in 30 seconds",
  {},
  [
    { at: 0, server: add({ id: "a", timeout: 10 }, { id: "b", timeout: 25 }), read: "poll" },
    { at: 4000, read: "poll" },
    { at: 11500, read: "manual" },
    { at: 20000, read: "poll" },
    { at: 31000, read: "poll" },
    { at: 31200, read: "poll" },
    { at: 45000, read: "poll" },
    { at: 70000, until: true },
  ],
);

await record(
  "a server clock that runs ahead and a list that arrives late",
  { serverOffsetS: 100, readMs: 900 },
  [
    { at: 0, server: add({ id: "a", timeout: 30 }), read: "poll" },
    { at: 5000, read: "poll" },
    { at: 15000, read: "sse" },
    { at: 40000, until: true },
  ],
);

await record(
  "the wall clock jumps forward and back while a countdown runs",
  {},
  [
    { at: 0, server: add({ id: "a", timeout: 600 }, { id: "b", timeout: 90 }), read: "poll" },
    { at: 3000, until: true },
    { at: 3001, skew: 120_000 },
    { at: 5000, until: true },
    { at: 5001, skew: -400_000 },
    { at: 9000, read: "poll" },
    { at: 12000, until: true },
    { at: 12001, skew: 3_600_000 },
    { at: 15000, read: "poll" },
    { at: 18000, until: true },
  ],
);

await record(
  "a clock that was set back holds the automatic answer until it catches up",
  {},
  [
    { at: 0, server: add({ id: "a", timeout: 3 }), read: "poll" },
    { at: 4000, until: true },
    { at: 4001, skew: -20_000 },
    { at: 5000, read: "poll" },
    { at: 8000, read: "poll" },
    { at: 30000, read: "poll" },
    { at: 60000, read: "poll" },
  ],
);

await record(
  "a tab in the background ticks slowly and catches up when it is shown",
  {},
  [
    { at: 0, server: add({ id: "a", timeout: 300 }, { id: "b", timeout: 40 }), read: "poll" },
    { at: 3000, hidden: true, throttle: 60_000 },
    { at: 3500, read: "poll" },
    { at: 3600, read: "sse" },
    { at: 200_000, until: true },
    { at: 200_100, hidden: false },
    { at: 200_200, throttle: 0 },
    { at: 203_000, until: true },
  ],
);

await record(
  "a task without a deadline counts down by one a tick and stops at zero",
  {
    // The server leaves out the deadline, so the page counts the seconds by itself.
    reads: ["ok"],
  },
  [
    {
      at: 0,
      server: (server) => {
        server.add({ id: "a", timeout: 4 });
        server.override = (list) => {
          for (const task of list.tasks) task.deadline = 0;
          return list;
        };
      },
      read: "poll",
    },
    { at: 9000, until: true },
    { at: 9100, read: "poll" },
    { at: 12000, until: true },
  ],
);

await record(
  "countdown lengths and remaining times that are odd",
  {},
  [
    {
      at: 0,
      server: (server) => {
        server.add({ id: "zero", timeout: 0 });
        server.add({ id: "neg", timeout: -5 });
        server.add({ id: "neg-remaining", timeout: 20 });
        server.add({ id: "none", timeout: 20 });
        server.add({ id: "done", timeout: 20, status: "completed" });
        server.override = (list) => {
          for (const task of list.tasks) {
            if (task.task_id === "neg-remaining") {
              task.remaining_time = -3;
              task.deadline = null;
            }
            if (task.task_id === "none") {
              task.auto_resubmit_timeout = null;
              task.remaining_time = null;
              task.deadline = null;
            }
          }
          return list;
        };
      },
      read: "poll",
    },
    { at: 3000, until: true },
    { at: 3100, read: "poll" },
    { at: 8000, server: (server) => { server.setTimeout("zero", 30); }, read: "poll" },
    { at: 9000, server: (server) => { server.setTimeout("zero", 0); }, read: "poll" },
    { at: 12000, until: true },
  ],
);

await record(
  "a list with a time of the server that is zero or missing leaves the offset alone",
  { serverOffsetS: 50 },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" },
    {
      at: 3000,
      server: (server) => {
        server.override = (list) => ({ ...list, server_time: 0 });
      },
      read: "poll",
    },
    {
      at: 6000,
      server: (server) => {
        server.override = (list) => {
          const { server_time: _gone, ...rest } = list;
          return rest;
        };
      },
      read: "poll",
    },
    { at: 9000, server: (server) => { server.override = null; }, read: "poll" },
    { at: 12000, until: true },
  ],
);

// ---- typing and the extension ----

await record(
  "typing holds the countdown, the server extends it three times and the limit ends it",
  { extends: ["ok", "ok", "ok", "limit"] },
  [
    { at: 0, server: add({ id: "a", timeout: 20 }), read: "poll" },
    ...Array.from({ length: 36 }, (_, index) => ({ at: 4000 + index * 7000, typed: true })),
    { at: 300_000, until: true },
  ],
);

await record(
  "the first extension is refused with the limit, so the typed text goes out at zero",
  { extends: ["limit"] },
  [
    { at: 0, server: add({ id: "a", timeout: 12 }), read: "poll" },
    ...Array.from({ length: 12 }, (_, index) => ({ at: 3000 + index * 1000, typed: true })),
    { at: 30_000, until: true },
  ],
);

await record(
  "extensions that fail, that are slow and that come back odd keep the gap of 6 seconds",
  { extends: ["fail", "invalid", "null_body", "unsuccessful", "fail", "ok"], extendMs: 2500 },
  [
    { at: 0, server: add({ id: "a", timeout: 40 }), read: "poll" },
    ...Array.from({ length: 50 }, (_, index) => ({ at: 20_000 + index * 800, typed: true })),
    { at: 80_000, until: true },
  ],
);

await record(
  "a request that takes longer than the gap blocks the next one",
  { extends: ["ok", "ok", "ok"], extendMs: 9000 },
  [
    { at: 0, server: add({ id: "a", timeout: 20 }), read: "poll" },
    ...Array.from({ length: 30 }, (_, index) => ({ at: 1000 + index * 2000, typed: true })),
    { at: 90_000, until: true },
  ],
);

await record(
  "a task whose list gives no length is never extended",
  { extends: ["ok", "ok"] },
  [
    {
      at: 0,
      server: (server) => {
        server.add({ id: "a", timeout: 20 });
        server.override = (list) => {
          for (const task of list.tasks) {
            delete task.auto_resubmit_timeout;
            task.remaining_time = 12;
            delete task.deadline;
          }
          return list;
        };
      },
      read: "poll",
    },
    ...Array.from({ length: 30 }, (_, index) => ({ at: 1000 + index * 1000, typed: true })),
    { at: 70_000, until: true },
  ],
);

await record(
  "a keystroke belongs to the task it was made in",
  { extends: ["ok", "ok"] },
  [
    { at: 0, server: add({ id: "a", timeout: 30 }, { id: "b", timeout: 18 }), read: "poll" },
    { at: 1000, typed: true },
    { at: 2000, switch: "b" },
    { at: 2600, until: true },
    { at: 2700, typed: true },
    { at: 3000, switch: "a" },
    { at: 3600, until: true },
    { at: 5000, switch: "b" },
    { at: 30_000, until: true },
  ],
);

await record(
  "typing with no task on screen counts for the task that comes next",
  { extends: ["ok"] },
  [
    { at: 0, typed: true },
    { at: 100, server: add({ id: "a", timeout: 9 }), read: "poll" },
    { at: 4000, typed: true },
    { at: 9000, typed: true },
    { at: 20_000, until: true },
  ],
);

await record(
  "a task with no countdown is never extended",
  { extends: ["ok"] },
  [
    { at: 0, server: add({ id: "a", timeout: 0 }), read: "poll" },
    { at: 1000, typed: true },
    { at: 3000, typed: true },
    { at: 6000, until: true },
  ],
);

// ---- reads in flight ----

await record(
  "a new read aborts the one in flight and the old one ends with false",
  { readMs: 300, reads: ["ok", "ok", "ok"] },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" },
    { at: 100, read: "manual" },
    { at: 150, read: "sse" },
    { at: 2000, read: "poll" },
    { at: 2100, abort: true },
    { at: 4000, read: "poll" },
    { at: 4010, abort: true },
    { at: 4020, abort: true },
    { at: 6000, until: true },
  ],
);

await record(
  "a read that nobody answers stops after 6 seconds",
  { reads: ["hang", "ok", "hang", "hang", "ok"] },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" },
    { at: 7000, read: "poll" },
    { at: 8000, read: "poll" },
    { at: 8500, read: "poll" },
    { at: 20_000, until: true },
  ],
);

await record(
  "reads that fail in each way end with false and leave the page alone",
  { reads: ["fail", "http500", "badjson", "unsuccessful", "ok", "fail"] },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" },
    { at: 1000, read: "poll" },
    { at: 2000, read: "poll" },
    { at: 3000, read: "poll" },
    { at: 4000, read: "poll" },
    { at: 5000, read: "poll" },
    { at: 8000, until: true },
  ],
);

await record(
  "a page in the background reads only for the stream",
  { hidden: true },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" },
    { at: 100, read: "manual" },
    { at: 200, read: "sse" },
    { at: 300, read: "sse-gap" },
    { at: 400, read: "sse-open" },
    { at: 500, read: "switch-settled" },
    { at: 600, read: "activate-failed" },
    { at: 5000, until: true },
  ],
);

await record(
  "a read that crosses another is answered in the order the server chooses",
  { reads: ["ok", "ok"], readMs: 500 },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" },
    { at: 700, server: add({ id: "b", timeout: 60 }), read: "sse" },
    { at: 1000, server: add({ id: "c", timeout: 60 }), read: "sse" },
    { at: 3000, until: true },
  ],
);

// ---- a task switch ----

await record(
  "a list that arrives during a switch is held and read again when the lock opens",
  { readMs: 100, activationMs: 400 },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }), read: "poll" },
    { at: 500, switch: "b" },
    { at: 520, read: "poll" },
    { at: 530, read: "sse" },
    { at: 540, read: "manual" },
    { at: 2000, read: "poll" },
    { at: 4000, until: true },
  ],
);

await record(
  "a list asked for before a switch and answered after it is thrown away and read again",
  { readMs: 300, activationMs: 20 },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }), read: "poll" },
    { at: 1000, read: "poll" },
    { at: 1050, switch: "b" },
    { at: 1400, until: true },
    { at: 3000, until: true },
  ],
);

await record(
  "a switch whose activation fails reads the list again",
  { activations: ["refused", "fail", "ok"], activationMs: 30 },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }, { id: "c", timeout: 60 }), read: "poll" },
    { at: 1000, switch: "b" },
    { at: 2000, switch: "c" },
    { at: 3000, switch: "a" },
    { at: 4000, switch: "a" },
    { at: 8000, until: true },
  ],
);

await record(
  "a switch that is never answered opens its lock after 15 seconds",
  { activations: ["hang"], reads: ["ok", "ok", "ok"] },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }), read: "poll" },
    { at: 1000, switch: "b" },
    { at: 2000, read: "sse" },
    { at: 5000, read: "poll" },
    { at: 17_000, until: true },
    { at: 18_000, read: "poll" },
  ],
);

await record(
  "two switches in a row: only the latest opens the lock",
  { activationMs: 300 },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }, { id: "c", timeout: 60 }), read: "poll" },
    { at: 1000, switch: "b" },
    { at: 1100, read: "sse-gap" },
    { at: 1150, switch: "c" },
    { at: 1170, switch: "a" },
    { at: 5000, until: true },
  ],
);

// ---- new tasks ----

await record(
  "new tasks are announced once, after 150 ms, with the words of a single one",
  {},
  [
    { at: 0, server: add({ id: "a", timeout: 60, prompt: "First question" }), read: "poll" },
    { at: 2000, server: add({ id: "b", timeout: 60, prompt: "Second question" }), read: "poll" },
    { at: 3000, server: add({ id: "c", timeout: 60, prompt: "Third" }, { id: "d", timeout: 60, prompt: "Fourth" }), read: "poll" },
    { at: 3050, server: add({ id: "e", timeout: 60, prompt: "   " }), read: "poll" },
    { at: 3100, server: add({ id: "f", timeout: 60, prompt: "Sixth" }), read: "poll" },
    { at: 4000, server: add({ id: "g", timeout: 60, prompt: "Seventh", status: "completed" }), read: "poll" },
    { at: 4500, server: add({ id: "h", timeout: 60, prompt: "Eighth" }), read: "poll" },
    { at: 4560, server: add({ id: "i", timeout: 60, prompt: "Ninth" }), read: "poll" },
    { at: 6000, until: true },
  ],
);

await record(
  "a page in the background announces at once, and so does a page with no active task",
  { hidden: true },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }), read: "sse" },
    { at: 1000, server: add({ id: "b", timeout: 60, prompt: "Hidden news" }), read: "sse" },
    { at: 2000, hidden: false },
    { at: 3000, server: add({ id: "c", timeout: 60 }), read: "poll" },
    { at: 4000, server: (server) => { server.tasks = []; }, read: "poll" },
    { at: 5000, server: add({ id: "d", timeout: 60, prompt: "No active task" }), read: "poll" },
    { at: 7000, until: true },
  ],
);

await record(
  "the first list of a page that the offline page reloaded announces what was not seen",
  {
    storage: { [OFFLINE_KEY]: String(1_700_000_000_000 - 2000), [SEEN_KEY]: JSON.stringify(["a", 7, null]) },
  },
  [
    { at: 0, server: add({ id: "a", timeout: 60, prompt: "Seen before" }, { id: "b", timeout: 60, prompt: "New one" }, { id: "c", timeout: 60, status: "completed" }), read: "poll" },
    { at: 1000, server: add({ id: "d", timeout: 60 }), read: "poll" },
    { at: 3000, until: true },
  ],
);

for (const [label, mark, seen] of [
  ["an offline mark that is too old", String(1_700_000_000_000 - 70_000), JSON.stringify(["a"])],
  ["an offline mark in the future", String(1_700_000_000_000 + 5000), JSON.stringify(["a"])],
  ["an offline mark that is not a number", "soon", JSON.stringify(["a"])],
  ["an offline mark that is empty", "", JSON.stringify(["a"])],
  ["an offline mark of exactly a minute", String(1_700_000_000_000 - 60_000), null],
  ["an offline mark with ids that are not an array", String(1_700_000_000_000), JSON.stringify({ a: 1 })],
  ["an offline mark with ids that are not JSON", String(1_700_000_000_000), "[a"],
  ["an offline mark with no ids at all", String(1_700_000_000_000), null],
  ["an offline mark with an empty text of ids", String(1_700_000_000_000), ""],
]) {
  await record(
    label,
    { storage: { [OFFLINE_KEY]: mark, ...(seen === null ? {} : { [SEEN_KEY]: seen }) } },
    [
      { at: 0, server: add({ id: "a", timeout: 60, prompt: "A" }, { id: "b", timeout: 60, prompt: "B" }), read: "poll" },
      { at: 1000, read: "poll" },
      { at: 2000, until: true },
    ],
  );
}

// ---- tasks that go ----

await record(
  "tasks that are removed or completed lose their countdowns and their local state",
  {},
  [
    { at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }, { id: "c", timeout: 60 }, { id: "d", timeout: 60 }), read: "poll" },
    { at: 3000, server: (server) => { server.remove("b"); server.complete("c"); }, read: "poll" },
    { at: 6000, server: (server) => { server.complete("a"); }, read: "poll" },
    { at: 9000, server: (server) => { server.remove("d"); }, read: "poll" },
    { at: 10_000, page: { content: true }, server: (server) => { server.tasks = []; }, read: "poll" },
    { at: 12_000, until: true },
    { at: 12_100, page: { content: false, noContent: true }, server: add({ id: "e", timeout: 30 }), read: "poll" },
    { at: 15_000, until: true },
  ],
);

await record(
  "the task on screen follows the server's active task",
  {},
  [
    { at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }, { id: "c", timeout: 60 }), read: "poll" },
    { at: 2000, server: (server) => { server.activate("c"); }, read: "poll" },
    { at: 4000, server: (server) => { server.activate("b"); server.complete("c"); }, read: "poll" },
    { at: 6000, server: (server) => { for (const task of server.tasks) if (task.status === "active") task.status = "pending"; }, read: "poll" },
    { at: 8000, switch: "c" },
    { at: 9000, read: "poll" },
    { at: 12_000, until: true },
  ],
);

await record(
  "a task with an empty id is no task on screen",
  {},
  [
    { at: 0, server: add({ id: "", timeout: 30 }, { id: "a", timeout: 30 }), read: "poll" },
    { at: 2000, switch: "" },
    { at: 2100, read: "poll" },
    { at: 3000, server: (server) => { server.remove(""); }, read: "poll" },
    { at: 5000, until: true },
  ],
);

await record(
  "ids that look like numbers keep the order that the old page walks them in",
  {},
  [
    { at: 0, server: add({ id: "10", timeout: 5 }, { id: "9", timeout: 5 }, { id: "b", timeout: 5 }, { id: "01", timeout: 5 }, { id: "1", timeout: 5 }, { id: "a", timeout: 5 }, { id: "4294967295", timeout: 5 }, { id: "4294967294", timeout: 5 }), read: "poll" },
    { at: 7000, read: "poll" },
    { at: 9000, server: (server) => { server.remove("9"); server.remove("a"); }, read: "poll" },
    { at: 20_000, until: true },
  ],
);

// ---- the page asks about the details of a task ----

await record(
  "the details of the task on screen come, with options and a countdown that starts there",
  {},
  [
    { at: 0, server: add({ id: "a", timeout: 0, options: ["Yes", "No"], defaults: [true, false] }, { id: "b", timeout: 60, options: ["x"], defaults: [false] }), read: "poll" },
    { at: 1000, server: (server) => { server.setTimeout("a", 30); }, read: "poll" },
    { at: 3000, switch: "b" },
    { at: 3500, until: true },
    { at: 6000, until: true },
  ],
);

await record(
  "a countdown starts from the details when the list has no numbers",
  {},
  [
    {
      at: 0,
      server: (server) => {
        server.add({ id: "a", timeout: 30 });
        server.add({ id: "b", timeout: 50 });
        server.add({ id: "c", timeout: 0 });
        server.override = (list) => {
          for (const task of list.tasks) {
            delete task.auto_resubmit_timeout;
            delete task.remaining_time;
            delete task.deadline;
          }
          return list;
        };
      },
      read: "poll",
    },
    { at: 3000, until: true },
    { at: 3100, switch: "b" },
    { at: 3200, read: "poll" },
    { at: 4000, switch: "c" },
    { at: 4100, read: "poll" },
    { at: 7000, until: true },
  ],
);

await record(
  "details that are late, missing or for another task",
  { details: ["ok", "missing", "fail", "ok"], detailsMs: 700 },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }), read: "poll" },
    { at: 300, switch: "b" },
    { at: 3000, read: "poll" },
    { at: 5000, server: (server) => { server.remove("b"); }, read: "poll" },
    { at: 8000, until: true },
  ],
);

// ---- a link names a task ----

for (const [label, search, steps] of [
  [
    "a link that names the task already on screen",
    "?task_id=a",
    [{ at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }), read: "poll" }, { at: 2000, until: true }],
  ],
  [
    "a link that names another task",
    "?task_id=b",
    [{ at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }), read: "poll" }, { at: 2000, until: true }],
  ],
  [
    "a link that names a task that comes later",
    "?tid=late",
    [
      { at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" },
      { at: 1000, read: "poll" },
      { at: 2000, server: add({ id: "late", timeout: 60 }), read: "poll" },
      { at: 4000, until: true },
    ],
  ],
  [
    "a link that names a completed task",
    "?taskId=done",
    [
      { at: 0, server: add({ id: "a", timeout: 60 }, { id: "done", timeout: 60, status: "completed" }), read: "poll" },
      { at: 2000, until: true },
    ],
  ],
  ["a link that names no task", "?x=1", [{ at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" }, { at: 2000, until: true }]],
  ["a link with a test flag", "?aiia_test=1&task_id=a", [{ at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" }, { at: 2000, until: true }]],
  ["a link with spaces and a plus", "?task_id=%20a+b%20", [{ at: 0, server: add({ id: "a b", timeout: 60 }), read: "poll" }, { at: 2000, until: true }]],
  ["a link with a name that is too long", `?task_id=${"x".repeat(201)}`, [{ at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" }, { at: 2000, until: true }]],
  ["a link with a name of 200 characters", `?task_id=${"y".repeat(200)}`, [{ at: 0, server: add({ id: "y".repeat(200), timeout: 60 }, { id: "a", timeout: 60 }), read: "poll" }, { at: 2000, until: true }]],
  [
    "a link while a switch holds the lock",
    "?task_id=b",
    [
      { at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" },
      { at: 100, switch: "a" },
      { at: 120, server: add({ id: "b", timeout: 60 }), read: "sse" },
      { at: 3000, until: true },
    ],
  ],
]) {
  await record(label, { search, activationMs: 60 }, steps);
}

// ---- a sign-in that ended ----

await record(
  "a 401 reloads the page at most every 30 seconds and tells the reader at most every minute",
  { reads: ["signed_out"] },
  [
    { at: 0, read: "poll" },
    { at: 5000, read: "poll" },
    { at: 31_000, read: "poll" },
    { at: 50_000, read: "poll" },
    { at: 61_000, read: "poll" },
    { at: 70_000, read: "poll" },
    { at: 125_000, read: "poll" },
    { at: 200_000, until: true },
  ],
);

await record(
  "a 401 reloads after exactly 30 seconds and not before",
  { reads: ["signed_out"] },
  [
    // A read is answered 20 ms after it is made, and the gap runs from the answer.
    { at: 0, read: "poll" },
    { at: 29_950, read: "poll" },
    { at: 30_000, read: "poll" },
    { at: 59_950, read: "poll" },
    { at: 60_000, read: "poll" },
    { at: 89_950, read: "poll" },
    { at: 120_000, until: true },
  ],
);

await record(
  "a 401 with text typed tells the reader after exactly 60 seconds and not before",
  { reads: ["signed_out"] },
  [
    { at: 0, composer: { text: "unsaved" }, read: "poll" },
    { at: 30_000, read: "poll" },
    { at: 59_950, read: "poll" },
    { at: 60_000, read: "poll" },
    { at: 119_950, read: "poll" },
    { at: 120_000, read: "poll" },
    { at: 150_000, until: true },
  ],
);

await record(
  "a 401 with something typed never reloads",
  { reads: ["signed_out"] },
  [
    { at: 0, composer: { text: "I was writing" }, read: "poll" },
    { at: 2000, read: "poll" },
    { at: 62_000, composer: { text: "   " }, read: "poll" },
    { at: 63_000, composer: { text: null }, read: "poll" },
    { at: 100_000, until: true },
  ],
);

await record(
  "a 401 after a reload of another tab, and with clocks that were set back",
  { reads: ["signed_out"] },
  [
    { at: 0, storage: { [SIGN_IN_KEY]: String(1_700_000_000_000 - 10_000) }, read: "poll" },
    { at: 25_000, read: "poll" },
    { at: 100_000, storage: { [SIGN_IN_KEY]: String(1_700_000_000_000 + 900_000) }, read: "poll" },
    { at: 100_100, skew: -300_000 },
    { at: 101_000, read: "poll" },
    { at: 102_000, read: "poll" },
    { at: 140_000, storage: { [SIGN_IN_KEY]: "garbage" }, read: "poll" },
    { at: 160_000, until: true },
  ],
);

await record(
  "a list after a 401 applies as usual",
  { reads: ["signed_out", "ok", "signed_out", "ok"] },
  [
    { at: 0, server: add({ id: "a", timeout: 60 }), read: "poll" },
    { at: 1000, read: "poll" },
    { at: 2000, read: "poll" },
    { at: 3000, read: "poll" },
    { at: 5000, until: true },
  ],
);

// ---- an answer is accepted ----

await record(
  "the countdown of an accepted answer ends and the next list does not bring it back until it is open",
  {},
  [
    { at: 0, server: add({ id: "a", timeout: 60 }, { id: "b", timeout: 60 }), read: "poll" },
    { at: 2000, clear: "a" },
    { at: 2500, clear: "a" },
    { at: 2600, clear: "nobody" },
    { at: 3000, read: "poll" },
    { at: 4000, server: (server) => { server.complete("a"); }, read: "poll" },
    { at: 6000, clear: "b" },
    { at: 7000, until: true },
  ],
);

// ---- random worlds ----

const TIMEOUTS = [0, 3, 8, 15, 30, 90, 240];
const REASONS = ["poll", "poll", "manual", "sse", "sse", "sse-gap", "sse-open", "switch-settled"];
const GAPS = [1, 20, 120, 400, 1000, 1000, 2500, 7000, 20_000, 70_000];

function fuzzWorld(seed) {
  const r = rng(seed);
  const names = ["t1", "t2", "t3", "t10", "t9", "7", "x-1", "x-2"];
  const outcome = (weights) => Array.from({ length: 12 }, () => r.pick(weights.flatMap(([name, count]) => Array(count).fill(name))));
  const options = {
    readMs: r.pick([10, 20, 120, 600, 3000, 7000]),
    extendMs: r.pick([10, 50, 400, 2500]),
    detailsMs: r.pick([10, 80, 900]),
    activationMs: r.pick([10, 100, 600, 20_000]),
    reads: outcome([["ok", 12], ["fail", 1], ["http500", 1], ["unsuccessful", 1], ["badjson", 1], ["hang", 1], ["signed_out", 1]]),
    extends: outcome([["ok", 5], ["limit", 2], ["fail", 1], ["invalid", 1], ["null_body", 1], ["unsuccessful", 1]]),
    details: outcome([["ok", 8], ["missing", 1], ["fail", 1]]),
    activations: outcome([["ok", 6], ["refused", 1], ["fail", 1], ["hang", 1]]),
    serverOffsetS: r.pick([0, 0, 0, 2, -2, 40, -3600]),
    hidden: r.chance(0.1),
    search: r.chance(0.12) ? `?task_id=${r.pick(names)}` : "",
    storage: r.chance(0.15) ? { [OFFLINE_KEY]: String(1_700_000_000_000 - r.pick([0, 500, 30_000, 61_000])), ...(r.chance(0.6) ? { [SEEN_KEY]: JSON.stringify(r.chance(0.5) ? [r.pick(names)] : names.slice(0, 3)) } : {}) } : {},
  };
  const steps = [];
  let at = 0;
  const count = r.int(25, 70);
  steps.push({ at, server: add({ id: r.pick(names), timeout: r.pick(TIMEOUTS), prompt: r.pick(["Q", "Longer question", " ", ""]) }), read: "poll" });
  for (let i = 0; i < count; i += 1) {
    at += r.pick(GAPS);
    const kind = r.pick(["read", "read", "read", "add", "add", "typed", "typed", "burst", "burst", "hidden", "switch", "switch", "complete", "remove", "activate", "clear", "abort", "skew", "page", "composer", "settimeout"]);
    const step = { at };
    if (kind === "read") step.read = r.pick(REASONS);
    else if (kind === "add") {
      const id = r.pick(names);
      const timeout = r.pick(TIMEOUTS);
      const prompt = r.pick(["Q", "A longer question than the others", "   ", ""]);
      const status = r.chance(0.1) ? "completed" : undefined;
      step.server = (server) => {
        if (!server.find(id)) server.add({ id, timeout, prompt, status, label: r.chance(0.2) ? " Label " : null, iteration: r.chance(0.2) ? "2/3" : null });
      };
      if (r.chance(0.8)) step.read = r.pick(REASONS);
    } else if (kind === "typed") {
      step.typed = true;
    } else if (kind === "burst") {
      // A reader who writes: keys every second or two for a while.
      step.typed = true;
      const keys = r.int(3, 12);
      const gap = r.pick([600, 1500, 3000, 8000]);
      for (let key = 1; key < keys; key += 1) {
        steps.push({ at, typed: true });
        at += gap;
      }
    } else if (kind === "hidden") {
      const hidden = r.chance(0.5);
      step.hidden = hidden;
      if (hidden && r.chance(0.5)) step.throttle = r.pick([5000, 60_000]);
      if (!hidden) step.throttle = 0;
    } else if (kind === "switch") {
      const pick = r.int(0, 100);
      step.switch = (world) => {
        const tasks = world.server.tasks;
        return tasks.length ? tasks[pick % tasks.length].task_id : "t1";
      };
    } else if (kind === "complete" || kind === "remove" || kind === "activate") {
      const pick = r.int(0, 100);
      step.server = (server) => {
        if (!server.tasks.length) return;
        const task = server.tasks[pick % server.tasks.length];
        if (kind === "complete") server.complete(task.task_id);
        else if (kind === "remove") server.remove(task.task_id);
        else server.activate(task.task_id);
      };
      if (r.chance(0.7)) step.read = r.pick(REASONS);
    } else if (kind === "clear") {
      const pick = r.int(0, 100);
      step.clear = (world) => {
        const tasks = world.server.tasks;
        return tasks.length ? tasks[pick % tasks.length].task_id : "t1";
      };
    } else if (kind === "abort") {
      step.abort = true;
    } else if (kind === "skew") {
      step.skew = r.pick([-90_000, -5000, 3000, 45_000, 600_000]);
    } else if (kind === "page") {
      step.page = r.pick([
        { noContent: false, content: false },
        { noContent: true, content: false },
        { noContent: false, content: true },
      ]);
    } else if (kind === "composer") {
      step.composer = { text: r.pick([null, "", "typed", "   "]) };
    } else if (kind === "settimeout") {
      const pick = r.int(0, 100);
      const timeout = r.pick(TIMEOUTS);
      step.server = (server) => {
        if (server.tasks.length) server.setTimeout(server.tasks[pick % server.tasks.length].task_id, timeout);
      };
    }
    steps.push(step);
  }
  steps.push({ at: at + 90_000, until: true });
  return { options, steps };
}

let seed = 20_261_204;
for (const file of ["ui_board_random_1", "ui_board_random_2"]) {
  target = files[file];
  for (let index = 0; index < 40; index += 1) {
    const { options, steps } = fuzzWorld(seed);
    await record(`random world ${seed}`, options, steps);
    seed += 1;
  }
}

for (const [name, worlds] of Object.entries(files)) writeVectors(name, { worlds });
