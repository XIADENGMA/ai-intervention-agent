// Record what the old page does about its live link: the task poll, the task stream, the health
// check and the group of tabs that share one stream. The Rust machine `LiveSync` must give the
// same effects and the same state after every step.
//
// Each world runs the real `multi_task.js` in one Node `vm` context per tab, with a fake clock,
// a fake `EventSource` and a fake `BroadcastChannel` (see `_live_env.mjs`). A step of a trace
// holds the time of the call, the input that the page received, the effects that came out in
// order, and a snapshot of the page state afterwards.
//
//     node tools/golden/js/ui_live.mjs

import { rng, writeVectors } from "./_util.mjs";
import { World } from "./_live_env.mjs";

// A vector file stays under 400 KB, so the random worlds go into two files.
const files = { ui_live: [], ui_live_random_1: [], ui_live_random_2: [] };
let target = files.ui_live;

async function record(name, { world: worldOptions = {}, tabs, steps, drive, randomFor }) {
  const world = new World(worldOptions);
  for (const [tabName, config] of Object.entries(tabs)) world.addTab(tabName, config);
  if (steps) await world.run(steps, randomFor);
  if (drive) await drive(world);
  target.push({ name, tabs: world.traces() });
}

const A = { clientId: "tab-a" };
const B = { clientId: "tab-b" };
const C = { clientId: "tab-c" };

function task(id) {
  return JSON.stringify({ task_id: id, old_status: "pending", new_status: "active" });
}

// The time at which the timer of this name is next due, or null.
function dueOf(world, tabName, timerName) {
  const tab = world.tabs.get(tabName);
  const found = world.clock.timers.filter((timer) => timer.tab === tab && timer.name === timerName);
  return found.length ? Math.min(...found.map((timer) => timer.due)) : null;
}

// ---- one tab with no channel ----

await record("direct stream, events and the config echo window", {
  tabs: { a: { ...A, channel: "none" } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 50, tab: "a", sse: "open" },
    { at: 1000, tab: "a", sse: "event", name: "task_changed", data: task("t1"), id: "5" },
    { at: 1030, tab: "a", sse: "event", name: "task_changed", data: task("t2"), id: "6" },
    { at: 1500, tab: "a", sse: "event", name: "task_changed", data: task("t3") },
    { at: 2000, tab: "a", sse: "event", name: "gap_warning", data: '{"missed":3}' },
    { at: 2100, tab: "a", sse: "event", name: "heartbeat", data: '{"ts":1}' },
    { at: 2150, tab: "a", sse: "event", name: "log_level_changed", data: "{}" },
    { at: 2200, tab: "a", sse: "event", name: "config_changed", data: '{"hint":"from the server"}' },
    { at: 2300, tab: "a", input: { kind: "suppress_config_echo" } },
    { at: 2400, tab: "a", sse: "event", name: "config_changed", data: '{"hint":"echo"}' },
    { at: 8000, tab: "a", sse: "event", name: "config_changed", data: '{"hint":"after the window"}' },
    { at: 8100, tab: "a", input: { kind: "suppress_config_echo", ms: 500 } },
    { at: 8200, tab: "a", input: { kind: "suppress_config_echo", ms: 100 } },
    { at: 8300, tab: "a", sse: "event", name: "config_changed", data: "{}" },
    { at: 8900, tab: "a", sse: "event", name: "config_changed", data: "{}" },
    { at: 9000, tab: "a", input: { kind: "suppress_config_echo", ms: 0 } },
    { at: 9100, tab: "a", input: { kind: "suppress_config_echo", ms: -4 } },
    { at: 9200, tab: "a", input: { kind: "suppress_config_echo", ms: 1e308 } },
    { at: 12000, until: true },
  ],
});

for (const translation of [null, "", "Neu laden", "The config file changed. Refresh the page to see the latest content."]) {
  const payloads = [
    '{"hint":"from the server"}', "{}", "", "not json", "null", "[]", '{"hint":""}', '{"hint":3}',
    '{"hint":"é 中 😀"}', ' {"hint":"padded"} ', '{"hint":"a"}{"hint":"b"}',
    '[{"hint":"in an array"}]', '"hint"', "0", "false", '{"hint":null}', '{"hint":["a"]}', '{"hint":" "}',
  ];
  await record(`config_changed with the translation ${JSON.stringify(translation)}`, {
    tabs: { a: { ...A, channel: "none", translation } },
    steps: [
      { at: 0, tab: "a", input: { kind: "start_polling" } },
      { at: 10, tab: "a", sse: "open" },
      ...payloads.map((data, index) => ({ at: 100 + index * 10, tab: "a", sse: "event", name: "config_changed", data })),
      { at: 1000, until: true },
    ],
  });
}

await record("no EventSource: the poll alone, with failing reads and jitter", {
  tabs: { a: { ...A, eventSource: false, reads: [false, false, false, false, false, false, false, true, false, true] } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 3000, tab: "a", input: { kind: "refresh_tasks_list" } },
    { at: 120000, until: true },
  ],
  randomFor: (() => {
    const values = [0, 0.5, 0.999999, 0.25, 0.1, 0.75, 0.33, 0.9, 0.01, 0.6];
    let index = 0;
    return () => values[index++ % values.length];
  })(),
});

await record("the poll with a stream that opens and closes", {
  tabs: { a: { ...A, channel: "none", reads: [true, false, true, false, false, true] } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 5000, tab: "a", sse: "open" },
    { at: 70000, tab: "a", sse: "error" },
    { at: 200000, until: true },
  ],
  randomFor: () => 0.42,
});

// ---- the reconnect back-off ----

await record("a stream that fails at once, again and again", {
  tabs: { a: { ...A, channel: "none" } },
  drive: async (world) => {
    await world.run([{ at: 0, tab: "a", input: { kind: "start_polling" } }]);
    for (let i = 0; i < 9; i += 1) {
      await world.run([{ at: world.clock.mono + 5, tab: "a", sse: "error" }]);
      const due = dueOf(world, "a", "reconnect");
      await world.run([{ at: due + 1, until: true }]);
    }
  },
});

await record("a stream that opens and drops, with short and long lives", {
  tabs: { a: { ...A, channel: "none" } },
  drive: async (world) => {
    await world.run([{ at: 0, tab: "a", input: { kind: "start_polling" } }]);
    const lives = [100, 9999, 10000, 10001, 50, 30000, 3, 9000, 9999, 12000, 500];
    for (const life of lives) {
      const t0 = world.clock.mono + 2;
      await world.run([{ at: t0, tab: "a", sse: "open" }]);
      await world.run([{ at: t0 + life, tab: "a", sse: "error" }]);
      const due = dueOf(world, "a", "reconnect");
      await world.run([{ at: due + 1, until: true }]);
    }
    // After the last drop the stream fails to open a few times in a row.
    for (let i = 0; i < 6; i += 1) {
      await world.run([{ at: world.clock.mono + 5, tab: "a", sse: "error" }]);
      const due = dueOf(world, "a", "reconnect");
      await world.run([{ at: due + 1, until: true }]);
    }
  },
});

for (const [label, skew] of [["forward", 3_600_000], ["back", -3_600_000], ["back a little", -9000], ["forward a little", 9000]]) {
  await record(`a clock that jumps ${label} while the stream is open`, {
    tabs: { a: { ...A, channel: "none" } },
    steps: [
      { at: 0, tab: "a", input: { kind: "start_polling" } },
      { at: 100, tab: "a", sse: "open" },
      { at: 5000, skew },
      { at: 5100, tab: "a", sse: "error" },
      { at: 20000, until: true },
      { at: 20100, tab: "a", sse: "open" },
      { at: 20200, tab: "a", input: { kind: "suppress_config_echo", ms: 3000 } },
      { at: 20300, skew: -skew },
      { at: 20400, tab: "a", sse: "event", name: "config_changed", data: "{}" },
      { at: 20500, tab: "a", sse: "error" },
      { at: 60000, until: true },
    ],
  });
}

await record("a late event of a stream that was closed is ignored", {
  tabs: { a: { ...A, channel: "none" } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 10, tab: "a", sse: "open" },
    { at: 20, tab: "a", sse: "error" },
    { at: 1100, tab: "a", sse: "open" },
    { at: 1200, tab: "a", sse: "event", name: "task_changed", data: task("late"), id: "99", source: 1 },
    { at: 1210, tab: "a", sse: "open", source: 1 },
    { at: 1220, tab: "a", sse: "error", source: 1 },
    { at: 1230, tab: "a", sse: "event", name: "task_changed", data: task("new"), id: "3" },
    { at: 1240, tab: "a", input: { kind: "stop_polling" } },
    { at: 1250, tab: "a", sse: "event", name: "task_changed", data: task("stopped"), id: "100", source: 2 },
    { at: 1260, tab: "a", sse: "open", source: 2 },
    { at: 5000, until: true },
  ],
});

await record("Last-Event-ID goes into the next address, encoded", {
  tabs: { a: { ...A, channel: "none" } },
  drive: async (world) => {
    await world.run([{ at: 0, tab: "a", input: { kind: "start_polling" } }]);
    const ids = ["17", "3", "a b&c=é", "9", "abc", "0x10", " 12 ", "1e2", "٣", "-5", "", "1_0", "Infinity", "😀", "50"];
    let t = 10;
    for (const id of ids) {
      await world.run([{ at: t, tab: "a", sse: "open" }]);
      await world.run([{ at: t + 5, tab: "a", sse: "event", name: "task_changed", data: task("t"), id }]);
      await world.run([{ at: t + 6, tab: "a", sse: "error" }]);
      const due = dueOf(world, "a", "reconnect");
      t = due + 1;
      await world.run([{ at: t, until: true }]);
      t += 10;
    }
  },
});

// ---- visibility, health check, unload, online ----

await record("a page that starts in the background", {
  tabs: { a: { ...A, channel: "none", hidden: true } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 100, tab: "a", sse: "open" },
    { at: 3000, tab: "a", sse: "event", name: "task_changed", data: task("bg"), id: "1" },
    { at: 3100, tab: "a", sse: "event", name: "gap_warning", data: "{}" },
    { at: 5000, tab: "a", input: { kind: "start_polling" } },
    { at: 5100, tab: "a", input: { kind: "start_health_check" } },
    { at: 5200, tab: "a", input: { kind: "refresh_tasks_list" } },
    { at: 40000, until: true },
    { at: 40100, tab: "a", input: { kind: "visibility", hidden: false } },
    { at: 80000, until: true },
    { at: 80100, tab: "a", input: { kind: "visibility", hidden: true } },
    { at: 80200, tab: "a", sse: "error" },
    { at: 120000, until: true },
    { at: 120100, tab: "a", input: { kind: "online" } },
    { at: 125000, until: true },
  ],
});

await record("visibility, unload, online and page show", {
  tabs: { a: { ...A, channel: "none" } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 1, tab: "a", input: { kind: "start_health_check" } },
    { at: 10, tab: "a", sse: "open" },
    { at: 1000, tab: "a", input: { kind: "visibility", hidden: true } },
    { at: 1100, tab: "a", sse: "event", name: "task_changed", data: task("x"), id: "2" },
    { at: 2000, tab: "a", input: { kind: "visibility", hidden: false } },
    { at: 3000, tab: "a", input: { kind: "page_show", persisted: false } },
    { at: 3100, tab: "a", input: { kind: "page_show", persisted: true } },
    { at: 4000, tab: "a", input: { kind: "online" } },
    { at: 5000, tab: "a", input: { kind: "before_unload" } },
    { at: 5100, tab: "a", input: { kind: "online" } },
    { at: 40000, until: true },
    { at: 40100, tab: "a", input: { kind: "stop_polling", keep_sse: true } },
    { at: 40200, tab: "a", input: { kind: "stop_health_check" } },
    { at: 40300, tab: "a", input: { kind: "stop_health_check" } },
    { at: 40400, tab: "a", input: { kind: "start_health_check" } },
    { at: 40500, tab: "a", input: { kind: "start_health_check" } },
    { at: 80000, until: true },
  ],
});

await record("the health check after a stream failed once", {
  tabs: { a: { ...A, channel: "none" } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 1, tab: "a", input: { kind: "start_health_check" } },
    { at: 10, tab: "a", sse: "open" },
    { at: 100, tab: "a", sse: "error" },
    { at: 150000, until: true },
  ],
});

await record("the health check restarts a stopped poll", {
  tabs: { a: { ...A, channel: "none" } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 10, tab: "a", sse: "open" },
    { at: 20, tab: "a", input: { kind: "stop_polling", keep_sse: true } },
    { at: 30, tab: "a", input: { kind: "start_health_check" } },
    { at: 100000, until: true },
  ],
});

await record("a read that settles late and a list that was never read", {
  tabs: { a: { ...A, channel: "none", autoReads: false } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 1, until: true },
    { at: 500, tab: "a", input: { kind: "refresh_tasks_list" } },
    { at: 900, tab: "a", input: { kind: "read_done", reason: "poll", ok: false, random: 0.5 } },
    { at: 1500, tab: "a", input: { kind: "read_done", reason: "manual", ok: true } },
    { at: 9000, until: true },
    { at: 9100, tab: "a", input: { kind: "read_done", reason: "poll", ok: true } },
    { at: 9200, tab: "a", input: { kind: "snapshot_loaded" } },
    { at: 20000, until: true },
  ],
});

// ---- the group of tabs ----

await record("two tabs start at the same time", {
  tabs: { a: { ...A }, b: { ...B } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 0, tab: "b", input: { kind: "start_polling" } },
    { at: 300, tab: "a", sse: "open" },
    { at: 400, tab: "a", sse: "event", name: "task_changed", data: task("t1"), id: "1" },
    { at: 500, tab: "b", sse: "open" },
    { at: 6000, tab: "a", sse: "event", name: "config_changed", data: '{"hint":"h"}' },
    { at: 8000, tab: "a", sse: "event", name: "gap_warning", data: "{}" },
    { at: 12000, until: true },
  ],
});

for (const latency of [0, 5, 159, 160, 161, 400]) {
  await record(`two tabs start together, channel delay ${latency} ms`, {
    world: { latency },
    tabs: { a: { ...A }, b: { ...B } },
    steps: [
      { at: 0, tab: "b", input: { kind: "start_polling" } },
      { at: 0, tab: "a", input: { kind: "start_polling" } },
      { at: 1000, tab: "a", sse: "open" },
      { at: 1000, tab: "b", sse: "open" },
      { at: 3000, tab: "a", sse: "event", name: "task_changed", data: task("t1"), id: "7" },
      { at: 3000, tab: "b", sse: "event", name: "task_changed", data: task("t1"), id: "8" },
      { at: 15000, until: true },
    ],
  });
}

await record("a tab that joins late finds the leader", {
  world: { latency: 3 },
  tabs: { a: { ...A }, b: { ...B }, c: { ...C, hidden: true } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 200, tab: "a", sse: "open" },
    { at: 300, tab: "a", sse: "event", name: "task_changed", data: task("t1"), id: "4" },
    { at: 1000, tab: "b", input: { kind: "start_polling" } },
    { at: 1500, tab: "c", input: { kind: "start_polling" } },
    { at: 2000, tab: "a", sse: "event", name: "task_changed", data: task("t2"), id: "5" },
    { at: 2500, tab: "c", input: { kind: "snapshot_loaded" } },
    { at: 3000, tab: "a", sse: "event", name: "gap_warning", data: "{}" },
    { at: 3100, tab: "a", sse: "event", name: "heartbeat", data: "{}" },
    { at: 3200, tab: "a", sse: "event", name: "config_changed", data: "{}" },
    { at: 20000, until: true },
  ],
});

await record("the leader leaves and another tab takes over", {
  world: { latency: 2 },
  tabs: { a: { ...A }, b: { ...B }, c: { ...C } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 200, tab: "a", sse: "open" },
    { at: 1000, tab: "b", input: { kind: "start_polling" } },
    { at: 1000, tab: "c", input: { kind: "start_polling" } },
    { at: 3000, tab: "a", input: { kind: "before_unload" } },
    { at: 3500, tab: "b", sse: "open" },
    { at: 4000, tab: "b", sse: "event", name: "task_changed", data: task("t1"), id: "9" },
    { at: 9000, tab: "b", input: { kind: "visibility", hidden: true } },
    { at: 9500, tab: "c", input: { kind: "stop_polling" } },
    { at: 20000, until: true },
  ],
});

await record("the leader's stream fails and comes back", {
  world: { latency: 1 },
  tabs: { a: { ...A }, b: { ...B } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 200, tab: "a", sse: "open" },
    { at: 250, tab: "b", input: { kind: "start_polling" } },
    { at: 2000, tab: "a", sse: "error" },
    { at: 3200, tab: "a", sse: "open" },
    { at: 3300, tab: "a", sse: "event", name: "task_changed", data: task("t1"), id: "2" },
    { at: 4000, tab: "a", sse: "error" },
    { at: 5100, tab: "a", sse: "error" },
    { at: 30000, until: true },
  ],
});

await record("a leader that goes silent", {
  tabs: { a: { ...A } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 100, foreign: { kind: "leader", clientId: "tab-0", leaderId: "tab-0", ts: 1 } },
    { at: 2000, foreign: { kind: "leader", clientId: "tab-0", leaderId: "tab-0", ts: 2 } },
    { at: 4000, foreign: { kind: "leader", clientId: "tab-0", leaderId: "tab-0", ts: 3 } },
    { at: 30000, until: true },
    { at: 30100, foreign: { kind: "leader", clientId: "tab-0", leaderId: "tab-0", ts: 4 } },
    { at: 60000, until: true },
  ],
});

await record("the leader beats before and after the watchdog limit", {
  tabs: { a: { ...A } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 100, foreign: { kind: "leader", clientId: "tab-0", leaderId: "tab-0" } },
    { at: 4999, foreign: { kind: "event", clientId: "tab-0", eventType: "heartbeat", data: "{}" } },
    { at: 9998, foreign: { kind: "event", clientId: "tab-0", eventType: "heartbeat", data: "{}" } },
    { at: 15000, foreign: { kind: "leader", clientId: "tab-0", leaderId: "tab-0" } },
    { at: 20000, until: true },
  ],
});

await record("a tab that holds the stream meets a lower and a higher id", {
  world: { latency: 1 },
  tabs: { a: { clientId: "tab-m" } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 200, tab: "a", sse: "open" },
    { at: 300, foreign: { kind: "leader", clientId: "tab-z", leaderId: "tab-z", lastEventId: "10" } },
    { at: 400, foreign: { kind: "leader", clientId: "tab-m", leaderId: "tab-m" } },
    { at: 500, foreign: { kind: "leader", clientId: "tab-a", leaderId: "tab-a", lastEventId: "4" } },
    { at: 600, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "3" } },
    { at: 700, foreign: { kind: "event", clientId: "tab-a", eventType: "task_changed", data: "{}" } },
    { at: 800, foreign: { kind: "error", clientId: "tab-a", reconnectInMs: 1000 } },
    { at: 900, foreign: { kind: "leader_gone", clientId: "tab-a", leaderId: "tab-a" } },
    { at: 10000, until: true },
  ],
});

await record("a leader that is told it is not the leader, and a lower id that claims the lead", {
  world: { latency: 1 },
  tabs: { a: { clientId: "tab-m" } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 200, tab: "a", sse: "open" },
    { at: 300, foreign: { kind: "leader", clientId: "tab-a", leaderId: "tab-a", lastEventId: "4" } },
    { at: 3000, until: true },
    { at: 3100, foreign: { kind: "open", clientId: "tab-a", leaderId: "tab-a" } },
    { at: 3200, foreign: { kind: "hello", clientId: "tab-b" } },
    { at: 3300, foreign: { kind: "leader_gone", clientId: "tab-b", leaderId: "tab-b" } },
    { at: 3400, foreign: { kind: "leader_gone", clientId: "tab-a", leaderId: "tab-a" } },
    { at: 3500, foreign: { kind: "leader_gone", clientId: "tab-a" } },
    { at: 10000, until: true },
  ],
});

// Ids are compared by UTF-16 units. U+1F600 is written as the pair D83D DE00, which sorts before
// U+FF5E. By bytes it sorts after it. A tab that compared bytes would lead where the page steps
// down, and the other way round.
for (const [own, other] of [["tab-\uff5e", "tab-\u{1F600}"], ["tab-\u{1F600}", "tab-\uff5e"]]) {
  await record(`ids that differ between UTF-16 order and byte order, own ${JSON.stringify(own)}`, {
    world: { latency: 1 },
    tabs: { a: { clientId: own } },
    steps: [
      { at: 0, tab: "a", input: { kind: "start_polling" } },
      { at: 200, tab: "a", sse: "open" },
      { at: 300, foreign: { kind: "leader", clientId: other, leaderId: other } },
      { at: 3000, until: true },
      { at: 3100, foreign: { kind: "leader", clientId: other, leaderId: other } },
      { at: 8000, until: true },
    ],
  });
}

// The election that the health check starts 160 ms after it ran finds the leader's last word
// exactly 5000 ms old. A word that old is stale: the tab takes the lead.
{
  const beats = [];
  for (let at = 100; at < 25000; at += 2000) {
    beats.push({ at, foreign: { kind: "leader", clientId: "tab-0", leaderId: "tab-0" } });
  }
  await record("an election that finds the leader exactly five seconds old", {
    world: { latency: 1 },
    tabs: { a: { ...A } },
    steps: [
      { at: 0, tab: "a", input: { kind: "start_polling" } },
      { at: 1, tab: "a", input: { kind: "start_health_check" } },
      ...beats,
      { at: 25161, foreign: { kind: "leader", clientId: "tab-0", leaderId: "tab-0" } },
      { at: 25200, foreign: { kind: "error", clientId: "tab-0", reconnectInMs: 1000 } },
      { at: 40000, until: true },
    ],
  });
}

// The window of a page that saved its own config ends at the 5000th millisecond after the call.
// An event in the last millisecond of the window is held back, one at the end is shown.
await record("the echo window of the standard length ends at its end", {
  world: { latency: 1 },
  tabs: { a: { ...A, channel: "none" } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 100, tab: "a", sse: "open" },
    { at: 1000, tab: "a", input: { kind: "suppress_config_echo" } },
    { at: 5500, tab: "a", sse: "event", name: "config_changed", data: "{}" },
    { at: 5999, tab: "a", sse: "event", name: "config_changed", data: "{}" },
    { at: 6000, tab: "a", sse: "event", name: "config_changed", data: "{}" },
    { at: 6001, tab: "a", sse: "event", name: "config_changed", data: "{}" },
    { at: 7000, until: true },
  ],
});

// Ids that are the same number written differently: the later one is kept, as `>=` says. A word
// that is not a number replaces the id too, and so does an id when the old one is no number.
await record("event ids that are equal as numbers and different as text", {
  world: { latency: 1 },
  tabs: { a: { ...A } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 100, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "5" } },
    { at: 200, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "05" } },
    { at: 300, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "5.0" } },
    { at: 400, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "4" } },
    { at: 500, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "0x5" } },
    { at: 600, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "abc" } },
    { at: 700, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "3" } },
    { at: 800, foreign: { kind: "hello", clientId: "tab-x", lastEventId: " 7 " } },
    { at: 900, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "7" } },
    { at: 1000, foreign: { kind: "hello", clientId: "tab-x", lastEventId: "" } },
    { at: 5000, until: true },
  ],
});

await record("an older tab keeps talking after a restart of its numbers", {
  world: { latency: 1 },
  tabs: { a: { ...A }, b: { ...B } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 200, tab: "a", sse: "open" },
    { at: 250, tab: "b", input: { kind: "start_polling" } },
    { at: 1000, tab: "a", sse: "event", name: "task_changed", data: task("t"), id: "500" },
    { at: 1100, foreign: { kind: "hello", clientId: "tab-0", lastEventId: "7" } },
    { at: 1200, foreign: { kind: "event", clientId: "tab-0", eventType: "task_changed", data: "{}", eventLastEventId: "3", lastEventId: "9" } },
    { at: 1300, tab: "a", sse: "event", name: "task_changed", data: task("t"), id: "2" },
    { at: 1400, tab: "a", sse: "event", name: "task_changed", data: task("t"), id: "abc" },
    { at: 1500, tab: "a", sse: "event", name: "task_changed", data: task("t"), id: "4" },
    { at: 5000, until: true },
  ],
});

await record("no channel API in a tab that is told so, and one that refuses to open", {
  tabs: { a: { ...A, channel: "none" }, b: { ...B, channel: "broken" }, c: { ...C, eventSource: false } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 0, tab: "b", input: { kind: "start_polling" } },
    { at: 0, tab: "c", input: { kind: "start_polling" } },
    { at: 100, tab: "a", sse: "open" },
    { at: 100, tab: "b", sse: "open" },
    { at: 200, tab: "a", sse: "event", name: "task_changed", data: task("t"), id: "1" },
    { at: 200, tab: "b", sse: "event", name: "task_changed", data: task("t"), id: "1" },
    { at: 1000, tab: "b", sse: "error" },
    { at: 1500, tab: "b", input: { kind: "start_polling" } },
    { at: 1600, foreign: { kind: "leader", clientId: "tab-z", leaderId: "tab-z" } },
    { at: 30000, until: true },
  ],
});

await record("a tab that starts again and again", {
  world: { latency: 1 },
  tabs: { a: { ...A }, b: { ...B } },
  steps: [
    { at: 0, tab: "a", input: { kind: "start_polling" } },
    { at: 1, tab: "b", input: { kind: "start_polling" } },
    { at: 50, tab: "a", input: { kind: "start_polling" } },
    { at: 100, tab: "a", input: { kind: "start_polling" } },
    { at: 170, tab: "a", input: { kind: "start_polling" } },
    { at: 400, tab: "a", sse: "open", optional: true },
    { at: 450, tab: "b", sse: "open", optional: true },
    { at: 500, tab: "a", input: { kind: "stop_polling", keep_sse: true } },
    { at: 600, tab: "a", input: { kind: "start_polling" } },
    { at: 700, tab: "a", input: { kind: "stop_polling" } },
    { at: 800, tab: "a", input: { kind: "start_polling" } },
    { at: 900, tab: "b", input: { kind: "stop_polling" } },
    { at: 1000, tab: "b", input: { kind: "start_polling" } },
    { at: 20000, until: true },
  ],
});

// ---- messages of every shape ----

{
  const r = rng(20261203);
  const kinds = ["hello", "leader", "open", "leader_gone", "event", "error", "", "shout", "HELLO", "Leader", 7, 0, null, true, [], ["leader"], {}, "leader "];
  const ids = [undefined, "tab-a", "tab-b", "tab-0", "tab-z", "tab-\u{1f600}", "tab-\uff5e", "", 0, 7, 1.5, true, false, null, [], ["x"], {}, "tab-m"];
  const lastIds = [undefined, "", "0", "5", "50", "abc", "0x10", " 3 ", "1e2", 5, null, []];
  const types = [undefined, "task_changed", "gap_warning", "config_changed", "heartbeat", "log_level_changed", "", 7, null, "Task_Changed"];
  const datas = [undefined, "", "{}", '{"hint":"h"}', 5, null, "not json", '{"hint":"é"}'];
  const pick = (items) => items[r.int(0, items.length - 1)];
  const messages = [];
  for (let i = 0; i < 400; i += 1) {
    const message = {};
    const put = (key, items) => {
      const value = pick(items);
      if (value !== undefined) message[key] = value;
    };
    put("kind", kinds);
    put("clientId", ids);
    put("leaderId", ids);
    put("lastEventId", lastIds);
    put("eventLastEventId", lastIds);
    put("eventType", types);
    put("data", datas);
    if (r.chance(0.3)) message.ts = r.int(0, 1e12);
    if (r.chance(0.1)) message.reconnectInMs = r.int(0, 40000);
    messages.push(message);
  }
  const plain = [null, 0, 1, "", "hello", true, false, [], [1, 2], ["hello"], [{ kind: "hello" }]];
  for (const hidden of [false, true]) {
    for (const snapshot of [false, true]) {
      await record(`messages of every shape, hidden ${hidden}, list read ${snapshot}`, {
        world: { latency: 0 },
        tabs: { a: { clientId: "tab-m", hidden } },
        steps: [
          { at: 0, tab: "a", input: { kind: "start_polling" } },
          ...(snapshot ? [{ at: 1, tab: "a", input: { kind: "snapshot_loaded" } }] : []),
          { at: 500, until: true },
          ...[...plain, ...messages].map((message, index) => ({ at: 1000 + index * 7, foreign: message })),
          { at: 30000, until: true },
        ],
      });
    }
  }
}

// ---- random worlds ----

const ACTIONS = [
  ["start_polling", 6], ["stop_polling", 2], ["stop_polling_keep", 2], ["start_health_check", 2], ["stop_health_check", 1],
  ["refresh", 3], ["visibility", 4], ["before_unload", 1], ["online", 2], ["page_show", 2], ["snapshot_loaded", 1],
  ["suppress", 2], ["open", 8], ["error", 6], ["task_changed", 10], ["gap_warning", 3], ["heartbeat", 2], ["config_changed", 3],
  ["unknown_event", 1], ["old_source_event", 2], ["skew", 2], ["foreign", 8], ["wait", 12],
];
const TOTAL_WEIGHT = ACTIONS.reduce((sum, [, weight]) => sum + weight, 0);

function pickAction(r) {
  let roll = r.int(0, TOTAL_WEIGHT - 1);
  for (const [name, weight] of ACTIONS) {
    if (roll < weight) return name;
    roll -= weight;
  }
  return "wait";
}

function randomWait(r) {
  const roll = r.next();
  if (roll < 0.3) return r.int(0, 20);
  if (roll < 0.6) return r.int(21, 400);
  if (roll < 0.8) return r.pick([79, 80, 81, 159, 160, 161, 1999, 2000, 2001, 2499, 2500, 2501, 4999, 5000, 5001, 9999, 10000, 10001]);
  if (roll < 0.95) return r.int(401, 12000);
  return r.int(12001, 70000);
}

async function fuzz(seed, tabCount, steps) {
  const r = rng(seed);
  const names = ["a", "b", "c"].slice(0, tabCount);
  const ids = { a: "tab-a", b: "tab-b", c: "tab-c" };
  const tabs = {};
  for (const name of names) {
    const channel = r.chance(0.1) ? r.pick(["none", "broken"]) : "works";
    tabs[name] = {
      clientId: ids[name],
      hidden: r.chance(0.2),
      channel,
      eventSource: r.chance(0.95),
      translation: r.pick([null, null, "Neu laden"]),
      reads: r.chance(0.5) ? Array.from({ length: r.int(1, 8) }, () => r.chance(0.7)) : [],
    };
  }
  const randomValues = Array.from({ length: 64 }, () => r.next());
  let randomIndex = 0;
  await record(`random world ${seed}`, {
    world: { latency: r.pick([0, 0, 1, 5, 40, 160, 700]), readMs: r.pick([0, 20, 20, 300]) },
    tabs,
    randomFor: () => randomValues[randomIndex++ % randomValues.length],
    drive: async (world) => {
      for (let i = 0; i < steps; i += 1) {
        const action = pickAction(r);
        const name = r.pick(names);
        const tab = world.tabs.get(name);
        const at = world.clock.mono + randomWait(r);
        const step = { at, tab: name };
        const source = tab.latestSource();
        switch (action) {
          case "start_polling": step.input = { kind: "start_polling" }; break;
          case "stop_polling": step.input = { kind: "stop_polling" }; break;
          case "stop_polling_keep": step.input = { kind: "stop_polling", keep_sse: true }; break;
          case "start_health_check": step.input = { kind: "start_health_check" }; break;
          case "stop_health_check": step.input = { kind: "stop_health_check" }; break;
          case "refresh": step.input = { kind: "refresh_tasks_list" }; break;
          case "visibility": step.input = { kind: "visibility", hidden: !tab.document.hidden }; break;
          case "before_unload": step.input = { kind: "before_unload" }; break;
          case "online": step.input = { kind: "online" }; break;
          case "page_show": step.input = { kind: "page_show", persisted: r.chance(0.5) }; break;
          case "snapshot_loaded": step.input = { kind: "snapshot_loaded" }; break;
          case "suppress": step.input = r.chance(0.5) ? { kind: "suppress_config_echo" } : { kind: "suppress_config_echo", ms: r.pick([0, 100, 1000, 6000, -1]) }; break;
          case "skew": step.skew = r.pick([-100000, -7000, -1, 1, 7000, 100000]); delete step.tab; break;
          case "foreign": {
            delete step.tab;
            const sender = r.pick(["tab-a", "tab-b", "tab-c", "tab-0", "tab-z"]);
            const kind = r.pick(["hello", "leader", "leader", "open", "leader_gone", "event", "error"]);
            const message = { kind, clientId: sender, ts: at };
            if (kind === "leader" || kind === "open" || kind === "leader_gone") message.leaderId = r.chance(0.8) ? sender : r.pick(["tab-a", "tab-b", "tab-9"]);
            if (r.chance(0.5)) message.lastEventId = String(r.int(0, 40));
            if (kind === "event") {
              message.eventType = r.pick(["task_changed", "gap_warning", "config_changed", "heartbeat"]);
              message.data = r.pick(["{}", '{"hint":"h"}', ""]);
              if (r.chance(0.5)) message.eventLastEventId = String(r.int(0, 40));
            }
            if (kind === "error") message.reconnectInMs = r.pick([1000, 2000, 5000]);
            step.foreign = message;
            break;
          }
          case "wait": step.until = true; delete step.tab; break;
          default: {
            if (!source) { step.until = true; delete step.tab; break; }
            if (action === "open") step.sse = "open";
            else if (action === "error") step.sse = "error";
            else if (action === "old_source_event") {
              const old = tab.sources[r.int(0, tab.sources.length - 1)];
              step.sse = "event"; step.source = old.__id; step.name = "task_changed"; step.data = task("old"); step.id = String(r.int(0, 99));
            } else {
              step.sse = "event";
              step.name = action === "unknown_event" ? "log_level_changed" : action;
              step.data = action === "config_changed" ? r.pick(["{}", '{"hint":"h"}']) : task("t" + r.int(0, 5));
              if (action === "task_changed" && r.chance(0.8)) step.id = r.chance(0.1) ? r.pick(["abc", "", "0x5", " 7 "]) : String(r.int(0, 99));
            }
          }
        }
        await world.run([step], () => randomValues[randomIndex++ % randomValues.length]);
      }
      await world.run([{ at: world.clock.mono + 40000, until: true }]);
    },
  });
}

for (let seed = 1; seed <= 90; seed += 1) {
  target = seed <= 45 ? files.ui_live_random_1 : files.ui_live_random_2;
  await fuzz(seed, 1 + (seed % 3), 55);
}

for (const [name, worlds] of Object.entries(files)) writeVectors(name, { worlds });
