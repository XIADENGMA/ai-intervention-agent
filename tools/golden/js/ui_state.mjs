// Records `static/js/state.js` (`AIIAState.createMachine`): the three state machines of the page.
//
// A scenario creates one machine, then runs a list of steps: `transition`, `can`, `is`, `reset`,
// `subscribe` and `unsubscribe`. After every step the recorder writes the result of the call, the
// status of the machine, and the listener calls that the step caused, as `name:previous>next`.
// Listeners are named functions with a spec. A spec can throw, and can unsubscribe or subscribe
// other listeners from inside a call. That is how the recorder meets two quirks of the script:
// a listener is called from a live array, so one that unsubscribes itself makes the next listener
// miss a call, and `unsubscribe` removes the first subscription of a function, not the one that
// it came from. A function that throws does not stop the listeners after it.
//
// The page uses the `content` machine only. The other two are recorded for the whole file.
// The Rust replay is `crates/aiia-ui/tests/vectors_ui_state.rs`.
//
// Output: contract/vectors/ui_state.json.
//
//     node tools/golden/js/ui_state.mjs

import vm from "node:vm";
import { loadPageScripts, rng, writeVectors } from "./_util.mjs";

const KINDS = ["connection", "content", "interaction"];

function load() {
  const context = loadPageScripts(["state.js"]);
  return vm.runInContext("AIIAState", context);
}

function message(error) {
  return `${error.name}: ${error.message}`;
}

function run(api, scenario) {
  const out = { created: null, snapshots: [] };
  let machine;
  try {
    machine = api.createMachine(scenario.kind, scenario.initial);
    out.created = "ok";
  } catch (error) {
    out.created = message(error);
    return out;
  }

  let calls = [];
  const handles = {};
  const fired = {};
  const functions = {};
  const subscribe = (id, fn) => {
    handles[id] = machine.onChange(functions[fn]);
  };
  for (const [name, spec] of Object.entries(scenario.fns)) {
    functions[name] = (previous, next) => {
      calls.push(`${name}:${previous}>${next}`);
      if (!spec.once || !fired[name]) {
        fired[name] = true;
        for (const id of spec.unsubscribe ?? []) if (handles[id]) handles[id]();
        for (const item of spec.subscribe ?? []) subscribe(item.id, item.fn);
      }
      if (spec.throw) throw new Error(`${name} failed`);
    };
  }

  for (const step of scenario.steps) {
    calls = [];
    let result = "ok";
    try {
      switch (step.op) {
        case "transition":
          machine.transition(step.target);
          break;
        case "can":
          result = machine.canTransition(step.target);
          break;
        case "is":
          result = machine.is(step.target);
          break;
        case "reset":
          machine.reset(step.to);
          break;
        case "subscribe":
          subscribe(step.id, step.fn);
          break;
        case "unsubscribe":
          if (handles[step.id]) handles[step.id]();
          break;
        case "status":
          break;
        default:
          throw new Error(`unknown step ${step.op}`);
      }
    } catch (error) {
      result = message(error);
    }
    out.snapshots.push({ result, status: machine.status, calls });
  }
  out.machine_kind = machine.kind;
  return out;
}

const r = rng(20261204);
const api = load();

const allStates = [
  ...new Set(KINDS.flatMap((kind) => Object.keys(api.TRANSITIONS[kind]))),
];
const junk = ["", " ", "READY", "Ready", "__proto__", "constructor", "toString", "hasOwnProperty", "ready ", "中文", "😀"];

const pickState = (kind) =>
  r.chance(0.7) ? r.pick(Object.keys(api.TRANSITIONS[kind])) : r.chance(0.6) ? r.pick(allStates) : r.pick(junk);

function randomFns() {
  const fns = { a: {}, b: {}, c: { throw: true } };
  if (r.chance(0.4)) fns.d = { unsubscribe: ["s0"], once: r.chance(0.5) };
  if (r.chance(0.3)) fns.e = { subscribe: [{ id: "s9", fn: "a" }], once: true };
  if (r.chance(0.2)) fns.f = { unsubscribe: ["s1", "s2"] };
  return fns;
}

function randomSteps(kind, count, names) {
  const steps = [];
  let subscriptions = 0;
  for (let i = 0; i < count; i += 1) {
    const roll = r.next();
    if (roll < 0.4) steps.push({ op: "transition", target: pickState(kind) });
    else if (roll < 0.5) steps.push({ op: "can", target: pickState(kind) });
    else if (roll < 0.55) steps.push({ op: "is", target: pickState(kind) });
    else if (roll < 0.62) steps.push({ op: "reset", to: pickState(kind) });
    else if (roll < 0.85) {
      steps.push({ op: "subscribe", id: `s${subscriptions}`, fn: r.pick(names) });
      subscriptions += 1;
    } else if (roll < 0.95) steps.push({ op: "unsubscribe", id: `s${r.int(0, Math.max(0, subscriptions))}` });
    else steps.push({ op: "status" });
  }
  return steps;
}

const scenarios = [];

// Creation, including the statuses that only an own property check refuses. A kind such as
// `__proto__` is not recorded: `TRANSITIONS["__proto__"]` is `Object.prototype`, so the script
// builds a machine over the properties of every object. The Rust page has three kinds and no way
// to name another one in a way that does that.
for (const kind of [...KINDS, "nope", "", "Content"]) {
  scenarios.push({ kind, initial: "idle", fns: {}, steps: [{ op: "status" }] });
  for (const initial of [...allStates, ...junk]) {
    scenarios.push({ kind, initial, fns: {}, steps: [{ op: "status" }, { op: "can", target: initial }] });
  }
}

// Every pair of states of every kind: the grid of the transition table, with and without a
// listener, from every starting state. A step is a fresh machine, so a refused call is visible.
for (const kind of KINDS) {
  for (const from of Object.keys(api.TRANSITIONS[kind])) {
    const steps = [{ op: "subscribe", id: "s0", fn: "a" }];
    for (const to of [...allStates, "", "Ready"]) {
      steps.push({ op: "can", target: to });
      steps.push({ op: "transition", target: to });
      steps.push({ op: "reset", to: from });
    }
    scenarios.push({ kind, initial: from, fns: { a: {} }, steps });
  }
}

// Listener quirks, written out.
scenarios.push({
  kind: "content",
  initial: "skeleton",
  fns: { a: { unsubscribe: ["s0"] }, b: {}, c: {} },
  steps: [
    { op: "subscribe", id: "s0", fn: "a" },
    { op: "subscribe", id: "s1", fn: "b" },
    { op: "subscribe", id: "s2", fn: "c" },
    { op: "transition", target: "loading" },
    { op: "transition", target: "ready" },
    { op: "unsubscribe", id: "s0" },
    { op: "transition", target: "empty" },
  ],
});
scenarios.push({
  kind: "content",
  initial: "ready",
  fns: { a: {}, b: {} },
  steps: [
    { op: "subscribe", id: "s0", fn: "a" },
    { op: "subscribe", id: "s1", fn: "b" },
    { op: "subscribe", id: "s2", fn: "a" },
    { op: "transition", target: "loading" },
    { op: "unsubscribe", id: "s2" },
    { op: "transition", target: "ready" },
    { op: "unsubscribe", id: "s0" },
    { op: "transition", target: "loading" },
    { op: "unsubscribe", id: "s0" },
    { op: "unsubscribe", id: "s2" },
    { op: "transition", target: "empty" },
  ],
});
scenarios.push({
  kind: "connection",
  initial: "idle",
  fns: { a: { subscribe: [{ id: "s5", fn: "b" }], once: true }, b: {}, c: { throw: true } },
  steps: [
    { op: "subscribe", id: "s0", fn: "c" },
    { op: "subscribe", id: "s1", fn: "a" },
    { op: "transition", target: "connecting" },
    { op: "transition", target: "connected" },
    { op: "transition", target: "connected" },
    { op: "transition", target: "idle" },
    { op: "transition", target: "closed" },
    { op: "transition", target: "idle" },
  ],
});
scenarios.push({
  kind: "interaction",
  initial: "viewing",
  fns: { a: {} },
  steps: [
    { op: "subscribe", id: "s0", fn: "a" },
    { op: "reset", to: "submitting" },
    { op: "transition", target: "cooldown" },
    { op: "reset", to: "nope" },
    { op: "status" },
    { op: "transition", target: "viewing" },
  ],
});

// Random walks.
for (const kind of KINDS) {
  for (let i = 0; i < 60; i += 1) {
    const initial = r.pick(Object.keys(api.TRANSITIONS[kind]));
    const fns = randomFns();
    scenarios.push({ kind, initial, fns, steps: randomSteps(kind, r.int(6, 30), Object.keys(fns)) });
  }
}

const recorded = scenarios.map((scenario) => ({ ...scenario, ...run(api, scenario) }));

writeVectors("ui_state", {
  source: "src/ai_intervention_agent/static/js/state.js",
  connection_status: api.ConnectionStatus,
  content_status: api.ContentStatus,
  interaction_phase: api.InteractionPhase,
  transitions: api.TRANSITIONS,
  scenarios: recorded,
});
