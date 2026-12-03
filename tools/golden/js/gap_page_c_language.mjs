// Records the language save queue of the settings page: what `settings-manager.js` sends when the
// reader chooses a language, when it says that the file was not written, and when it stays quiet.
//
//     node tools/golden/js/gap_page_c_language.mjs
//
// Writes contract/vectors/gap_page_c_language.json. Replayed by
// crates/aiia-ui/src/settings/tests/gap_page_c_language.rs.
//
// The recorder runs the real script in a Node `vm` context against the small fake page of
// `tests/test_settings_manager_feedback_config_save_queue_r452.py`: a `fetch` that keeps every
// request until a step answers it, a `showStatus` that keeps what it is told, a `t` that gives
// back the key. A script is a list of steps:
//
// * `choose`: the reader picks a language. The page holds it and queues the save.
// * `answer`: the request `call` gets a status and a body text. A body that is not JSON makes
//   `json()` reject, as the real `Response.json()` does. With `no_json` the answer has no
//   `json` method at all.
// * `reject`: the request `call` never arrives.
// * `flush`: let the promises of the page settle. `drain`: wait until the queue is empty.
// * `look`: write down how many statuses were shown and how many requests were sent so far.
//
// The page does not know which request a step means, so the answers are in the order that the
// page sent the requests. After the last step the recorder chooses once more, to see whether the
// queue is free: a new request goes out at once when it is, and none when the queue is stuck.
// Both copies of the script, the source and the minified file, run every script. The recorder
// stops when their outputs differ.
//
// Sections:
//
// * `single`: one choice and one answer of each kind.
// * `route`: one choice and each answer that the real route gave in `routes_language_file`.
// * `pairs`, `triples`: runs of choices, where each one but the first waits behind a request.
// * `rounds`: two runs of one choice each, one after the other.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { PAGE_JS, REPO, VECTOR_DIR, writeVectors } from "./_util.mjs";

const COPIES = ["settings-manager.js", "settings-manager.min.js"];
const FAILED = "Persist language preference failed:";

function world(file) {
  const code = fs.readFileSync(path.join(PAGE_JS, file), "utf8");
  const calls = [];
  const sent = [];
  const statuses = [];
  const warned = [];
  const element = () => ({
    addEventListener() {},
    classList: { add() {}, remove() {} },
    dataset: {},
    querySelector() {
      return null;
    },
    querySelectorAll() {
      return [];
    },
    setAttribute() {},
    style: {},
  });
  const sandbox = {
    Array,
    Error,
    JSON,
    Map,
    Math,
    Number,
    Object,
    Promise,
    RegExp,
    Set,
    String,
    console: {
      debug() {},
      error() {},
      info() {},
      log() {},
      warn(...args) {
        warned.push(args.map(String).join(" "));
      },
    },
    document: {
      activeElement: null,
      addEventListener() {},
      body: { appendChild() {}, removeChild() {} },
      contains() {
        return false;
      },
      createElement: element,
      execCommand() {
        return true;
      },
      getElementById() {
        return null;
      },
      querySelector() {
        return null;
      },
      querySelectorAll() {
        return [];
      },
      removeEventListener() {},
    },
    fetch(url, init) {
      sent.push({ url, body: init && init.body ? JSON.parse(init.body) : null });
      return new Promise((resolve, reject) => {
        calls.push({
          answer(status, text, noJson) {
            const response = { ok: status >= 200 && status < 300, status };
            if (!noJson) {
              response.json = () =>
                new Promise((done, fail) => {
                  try {
                    done(JSON.parse(text));
                  } catch (error) {
                    fail(error);
                  }
                });
            }
            resolve(response);
          },
          reject,
        });
      });
    },
    localStorage: { getItem: () => null, setItem() {} },
    module: { exports: {} },
    exports: {},
    notificationManager: {
      clearCustomSound: () => Promise.resolve({ success: true }),
      getCustomSoundMeta: () => null,
      playSound: () => Promise.resolve(),
      saveCustomSoundFromFile: () => Promise.resolve({ success: true }),
      updateConfig() {},
    },
    setTimeout: (fn) => ({ fn }),
    clearTimeout() {},
    showStatus(message, kind) {
      statuses.push([message, kind]);
    },
    t: (key) => key,
    window: null,
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  sandbox.addEventListener = () => {};
  sandbox.suppressLocalConfigChangedEcho = () => {};
  vm.createContext(sandbox);
  vm.runInContext(code, sandbox);
  return { sandbox, manager: new sandbox.module.exports.SettingsManager(), calls, sent, statuses, warned };
}

const settle = async (count = 10) => {
  for (let i = 0; i < count; i += 1) await Promise.resolve();
};

async function play(file, steps) {
  const w = world(file);
  const looks = [];
  for (const step of steps) {
    if (step.op === "choose") {
      await w.manager._handleLanguageSelectChange(step.language);
    } else if (step.op === "answer") {
      w.calls[step.call].answer(step.status, step.text ?? "", step.no_json === true);
    } else if (step.op === "reject") {
      w.calls[step.call].reject(new Error("network down"));
    } else if (step.op === "flush") {
      await settle();
    } else if (step.op === "drain") {
      while (w.manager._languagePersistPromise) await w.manager._languagePersistPromise;
    } else if (step.op === "look") {
      looks.push({ label: step.label, statuses: w.statuses.length, requests: w.sent.length });
    } else {
      throw new Error(`unknown step ${step.op}`);
    }
  }
  const held = w.sandbox.AIIA_CONFIG_LANG ?? null;
  const settled = {
    urls: w.sent.map((call) => call.url),
    bodies: w.sent.map((call) => call.body),
    statuses: w.statuses.map((status) => [...status]),
    held,
    warned: w.warned.filter((line) => line.startsWith(FAILED)).length,
    looks,
  };
  // The queue is free when a new choice goes out at once.
  await w.manager._handleLanguageSelectChange("zh-TW");
  await settle();
  settled.probe = { requests: w.sent.length, body: w.sent.at(-1).body };
  return settled;
}

// A script gives one answer, for both copies. Different answers are a bug in a copy.
async function record(name, steps) {
  const [source, minified] = await Promise.all(COPIES.map((file) => play(file, steps)));
  if (JSON.stringify(source) !== JSON.stringify(minified)) {
    throw new Error(`the copies differ on ${name}:\n${JSON.stringify(source)}\n${JSON.stringify(minified)}`);
  }
  return { name, steps, out: source };
}

const body = (fields) => JSON.stringify({ status: "success", language: "en", ...fields });
const answer = (call, text, status = 200) => ({ op: "answer", call, status, text });

// One answer of each kind. `persisted` is read as `!data || data.persisted !== false`, so only
// an object that holds a real `false` counts.
const KINDS = {
  "not written": (call) => answer(call, body({ persisted: false })),
  written: (call) => answer(call, body({ persisted: true })),
  "no field": (call) => answer(call, body({})),
  "null field": (call) => answer(call, body({ persisted: null })),
  "zero field": (call) => answer(call, body({ persisted: 0 })),
  "text false": (call) => answer(call, body({ persisted: "false" })),
  "empty object": (call) => answer(call, "{}"),
  "null body": (call) => answer(call, "null"),
  "empty list": (call) => answer(call, "[]"),
  "text body": (call) => answer(call, '"not written"'),
  "false body": (call) => answer(call, "false"),
  "zero body": (call) => answer(call, "0"),
  "a body that is not json": (call) => answer(call, "not json"),
  "an empty body": (call) => answer(call, ""),
  "an answer with no json method": (call) => ({ op: "answer", call, status: 200, no_json: true }),
  refused: (call) => answer(call, JSON.stringify({ status: "error", message: "no" }), 500),
  "refused with the flag": (call) => answer(call, body({ persisted: false }), 500),
  "refused with a bad request": (call) => answer(call, JSON.stringify({ status: "error" }), 400),
  "never arrived": (call) => ({ op: "reject", call }),
};

const single = [];
for (const [kind, make] of Object.entries(KINDS)) {
  single.push(
    await record(kind, [{ op: "choose", language: "en" }, make(0), { op: "drain" }]),
  );
}
// Before the answer the page says nothing.
single.push(
  await record("nothing is said before the answer", [
    { op: "choose", language: "zh-CN" },
    { op: "look", label: "before" },
    answer(0, body({ persisted: false })),
    { op: "drain" },
    { op: "look", label: "after" },
  ]),
);
single.push(
  await record("the same choice twice is two requests", [
    { op: "choose", language: "en" },
    { op: "choose", language: "en" },
    answer(0, body({})),
    { op: "flush" },
    answer(1, body({})),
    { op: "drain" },
  ]),
);

// The answers that the real route gave, as the recorded vector holds them: the broken files, the
// good file, the refusals and the bodies that are no objects.
const recorded = JSON.parse(fs.readFileSync(path.join(VECTOR_DIR, "routes_language_file.json"), "utf8"));
const seen = new Set();
const route = [];
for (const entry of recorded.cases) {
  for (const result of entry.out) {
    if (result === null || typeof result !== "object" || typeof result.text !== "string") continue;
    const key = `${result.status} ${result.text}`;
    if (seen.has(key)) continue;
    seen.add(key);
    route.push(
      await record(`route answer ${result.status} ${result.text.trim()}`, [
        { op: "choose", language: "en" },
        answer(0, result.text, result.status),
        { op: "drain" },
      ]),
    );
  }
}

// Runs of choices. The first goes out at once, each later one waits behind the request in flight,
// and a request that is answered lets the newest choice go.
const PAIR_KINDS = ["not written", "no field", "refused", "never arrived", "null body"];
const pairs = [];
for (const first of PAIR_KINDS) {
  for (const second of PAIR_KINDS) {
    pairs.push(
      await record(`two choices: ${first}, then ${second}`, [
        { op: "choose", language: "en" },
        { op: "choose", language: "zh-CN" },
        KINDS[first](0),
        { op: "flush" },
        { op: "look", label: "after the first answer" },
        KINDS[second](1),
        { op: "drain" },
      ]),
    );
  }
}

const TRIPLE_KINDS = ["not written", "no field", "refused", "never arrived"];
const triples = [];
for (const first of TRIPLE_KINDS) {
  for (const second of TRIPLE_KINDS) {
    for (const third of TRIPLE_KINDS) {
      triples.push(
        await record(`three choices: ${first}, ${second}, ${third}`, [
          { op: "choose", language: "en" },
          { op: "choose", language: "zh-CN" },
          KINDS[first](0),
          { op: "flush" },
          { op: "choose", language: "zh-TW" },
          KINDS[second](1),
          { op: "flush" },
          { op: "look", label: "after the second answer" },
          KINDS[third](2),
          { op: "drain" },
        ]),
      );
    }
  }
}

// Two runs, one after the other. Each run says its own note.
const rounds = [];
for (const first of PAIR_KINDS) {
  for (const second of PAIR_KINDS) {
    rounds.push(
      await record(`two runs: ${first}, then ${second}`, [
        { op: "choose", language: "en" },
        KINDS[first](0),
        { op: "drain" },
        { op: "look", label: "after the first run" },
        { op: "choose", language: "zh-TW" },
        KINDS[second](1),
        { op: "drain" },
      ]),
    );
  }
}

writeVectors("gap_page_c_language", {
  copies: COPIES,
  single,
  route,
  pairs,
  triples,
  rounds,
});
