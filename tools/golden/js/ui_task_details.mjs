// Records `loadTaskDetails` of `multi_task.js`: the answer of `/api/tasks/ID` and what the page
// does with it.
//
// The recorder cuts the real functions out of the script (`loadTaskDetails`,
// `rememberTaskOptionSet` and the two helpers it calls) and runs them in a `vm` context. The
// seams of other parts of the page (the description paint, the option boxes, the placeholder, the
// countdown and the focus request) are stubs that write what they were called with. The state the
// function reads (`currentTasks`, `activeTaskId`, `taskCountdowns`) is set per scenario, and the
// answer of `fetchWithTimeout` is one of seven kinds: a task, a refusal, an answer without a task,
// a request that fails, a body that is not JSON.
//
// Each scenario ends with the calls in the order the stubs saw them, the option set that the
// function remembered and `window.lastLoadedDetailsTaskId`. The Rust replay is
// `crates/aiia-ui/tests/vectors_ui_task_details.rs`.
//
// Output: contract/vectors/ui_task_details.json.
//
//     node tools/golden/js/ui_task_details.mjs

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

import { PAGE_JS, writeVectors } from "./_util.mjs";
import { extractFunction } from "./_render_oracle.mjs";

const source = fs.readFileSync(path.join(PAGE_JS, "multi_task.js"), "utf8");
const CODE = ["normalizeTaskIdValue", "findOpenTaskById", "rememberTaskOptionSet", "loadTaskDetails"]
  .map((name) => extractFunction(source, name))
  .join("\n\n");

// What an error or a text that reached `console.error` looks like in the vector. The text of an
// engine error is not part of the contract, only that one was thrown.
function shown(value) {
  if (value === undefined) return { text: "undefined" };
  if (typeof value === "string") return { text: value };
  if (value !== null && typeof value === "object" && "message" in value) return { thrown: true };
  return { other: String(value) };
}

function task(id, fields) {
  return {
    task_id: id,
    status: "active",
    prompt: "# Title\n\nbody",
    predefined_options: ["yes", "no"],
    predefined_options_defaults: [true, false],
    auto_resubmit_timeout: 120,
    remaining_time: 119,
    feedback_placeholder: "Say it",
    ...fields,
  };
}

function without(object, ...names) {
  const copy = { ...object };
  for (const name of names) delete copy[name];
  return copy;
}

// One answer is a name, the kind of reply and the body.
function answers(id) {
  const full = task(id, {});
  const ok = (name, fields, drop = []) => ({ name, kind: "body", body: { success: true, server_time: 1.5, task: without(task(id, fields), ...drop) } });
  return [
    ok("full", {}),
    ok("no_options_no_placeholder", {}, ["predefined_options", "predefined_options_defaults", "feedback_placeholder"]),
    ok("null_fields", { predefined_options: null, predefined_options_defaults: null, feedback_placeholder: null, remaining_time: null }),
    ok("blank_placeholder", { feedback_placeholder: "   " }),
    ok("options_without_defaults", {}, ["predefined_options_defaults"]),
    ok("timeout_zero", { auto_resubmit_timeout: 0, remaining_time: 30 }),
    ok("timeout_negative", { auto_resubmit_timeout: -1 }),
    ok("no_remaining", { auto_resubmit_timeout: 60 }, ["remaining_time"]),
    ok("remaining_zero", { auto_resubmit_timeout: 60, remaining_time: 0 }),
    ok("no_timeout_with_remaining", { remaining_time: 45 }, ["auto_resubmit_timeout"]),
    ok("no_time", {}, ["auto_resubmit_timeout", "remaining_time"]),
    ok("empty_prompt", { prompt: "" }),
    ok("answer_names_another_task", { task_id: `${id}-other` }),
    { name: "refused_with_error", kind: "body", body: { success: false, error: "task not found" } },
    { name: "refused_without_error", kind: "body", body: { success: false } },
    { name: "refused_with_empty_error", kind: "body", body: { success: false, error: "" } },
    { name: "refused_with_task", kind: "body", body: { success: false, error: "no", task: full } },
    { name: "success_without_task", kind: "body", body: { success: true } },
    { name: "request_fails", kind: "fetch_error" },
    { name: "body_is_not_json", kind: "json_error" },
  ];
}

async function play(scenario) {
  const calls = [];
  const sandbox = {
    window: {},
    console: {
      error(what, detail) {
        calls.push(["error", String(what), shown(detail)]);
      },
      warn() {},
      log() {},
      debug() {},
    },
    currentTasks: scenario.listed === "absent" ? [{ task_id: "unrelated", status: "active" }] : [{ task_id: scenario.id, status: scenario.listed === "open" ? "active" : "completed" }],
    taskOptionSets: {},
    taskCountdowns: scenario.countdown ? { [scenario.countdown]: { timer: 1 } } : {},
    activeTaskId: scenario.active,
    fetchWithTimeout(url, options, timeout) {
      calls.push(["fetch", url, options === undefined ? "undefined" : "given", timeout]);
      if (scenario.answer.kind === "fetch_error") return Promise.reject(new Error("timeout"));
      if (scenario.answer.kind === "json_error") return Promise.resolve({ json: () => Promise.reject(new SyntaxError("Unexpected token <")) });
      return Promise.resolve({ json: () => Promise.resolve(JSON.parse(JSON.stringify(scenario.answer.body))) });
    },
    _debugLog(message) {
      calls.push(["debug", message]);
    },
    updateDescriptionDisplay(prompt) {
      calls.push(["description", prompt]);
    },
    updateOptionsDisplay(options, defaults) {
      calls.push(["options", options || [], defaults || []]);
    },
    updateFeedbackPlaceholder(text) {
      calls.push(["placeholder", typeof text === "string" ? text : null]);
    },
    startTaskCountdown(id, remaining, total) {
      calls.push(["countdown", id, remaining === undefined ? null : remaining, total === undefined ? null : total]);
    },
    maybeApplyPendingInputFocus() {
      calls.push(["focus"]);
    },
  };
  vm.createContext(sandbox);
  vm.runInContext(CODE, sandbox);
  await sandbox.loadTaskDetails(scenario.id);
  const remembered = sandbox.taskOptionSets[scenario.id];
  return {
    calls,
    remembered: remembered ? { options: remembered.options, defaults: remembered.defaults } : null,
    details_task: sandbox.window.lastLoadedDetailsTaskId === undefined ? null : sandbox.window.lastLoadedDetailsTaskId,
  };
}

const scenarios = [];
function add(name, id, active, listed, countdown, answer) {
  scenarios.push({ name, id, active, listed, countdown, answer });
}

// Every answer against every relation between the asked task and the active one, and every
// state of the list.
for (const answer of answers("t1")) {
  for (const active of ["t1", "t2", null]) {
    for (const listed of ["open", "completed", "absent"]) {
      add(`${answer.name} / active ${active === null ? "none" : active === "t1" ? "same" : "other"} / ${listed}`, "t1", active, listed, null, answer);
    }
  }
}

// A countdown that runs already, keyed by the id of the task in the answer.
for (const answer of answers("t1").filter((a) => a.name !== "answer_names_another_task")) {
  add(`${answer.name} / countdown runs`, "t1", "t1", "open", "t1", answer);
}
add("answer_names_another_task / countdown of the other task runs", "t1", "t1", "open", "t1-other", answers("t1").find((a) => a.name === "answer_names_another_task"));
add("answer_names_another_task / countdown of the asked task runs", "t1", "t1", "open", "t1", answers("t1").find((a) => a.name === "answer_names_another_task"));

// Ids that the address has to escape.
for (const id of ["a b/c?d=1&e", "任务 1", "50%", "x#y"]) {
  for (const answer of answers(id).slice(0, 2)) {
    add(`${answer.name} / id ${id}`, id, id, "open", null, answer);
  }
}

const results = [];
for (const scenario of scenarios) {
  results.push({ ...scenario, expect: await play(scenario) });
}

writeVectors("ui_task_details", { source: "multi_task.js loadTaskDetails", scenarios: results });
