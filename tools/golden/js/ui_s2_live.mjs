// Records four small rules of `multi_task.js` that the live driver of the Rust page has to keep:
//
//   typed_input  `_hasTypedInput`: whether a reload would lose what the reader made.
//   deep_link    `getDeepLinkedTaskIdFromUrl`: the task that the address names.
//   pill         `_setSseStatus`: the attributes and the words of the status pill.
//   prompts      `fetchFeedbackPromptsFresh`: which answers replace the prompts, and the path of
//                the config file that the answer carries.
//
// The old script runs in a Node `vm` context with a stubbed page. Inputs are generated around each
// rule, plus random strings. The generators are seeded, so the file is the same on every run.
//
// Output: contract/vectors/ui_s2_live.json(.gz). The replays are
// `crates/aiia-ui/tests/vectors_ui_s2_live.rs` (the first three) and the `prompts` module of
// `crates/aiia-ui/src/tasks_sync/tests.rs`.
//
//     node tools/golden/js/ui_s2_live.mjs

import vm from "node:vm";

import { loadPageScripts, rng, trickyStrings, writeVectors } from "./_util.mjs";

function element(id) {
  return {
    id,
    value: "",
    style: {},
    attributes: {},
    textContent: "",
    label: null,
    classList: { add() {}, remove() {}, contains: () => false, toggle() {} },
    setAttribute(name, value) {
      this.attributes[name] = String(value);
    },
    getAttribute(name) {
      return name in this.attributes ? this.attributes[name] : null;
    },
    removeAttribute(name) {
      delete this.attributes[name];
    },
    addEventListener() {},
    removeEventListener() {},
    querySelector(selector) {
      return selector === ".sse-status-label" ? this.label : null;
    },
    appendChild() {},
  };
}

// The old script in a fresh context. `extra` adds globals, such as `fetchWithTimeout`, which
// `app.js` defines and this recorder does not load.
function loadPage(extra = {}) {
  const elements = new Map();
  const document = {
    readyState: "complete",
    hidden: false,
    getElementById: (id) => elements.get(id) ?? null,
    querySelector: () => null,
    querySelectorAll: () => [],
    addEventListener() {},
    removeEventListener() {},
    createElement: (tag) => element(tag),
    body: element("body"),
    documentElement: element("html"),
  };
  const quiet = { log() {}, info() {}, debug() {}, warn() {}, error() {} };
  const context = loadPageScripts(["multi_task.js"], {
    console: quiet,
    document,
    navigator: { userAgent: "node", onLine: true },
    URLSearchParams,
    URL,
    fetch: () => Promise.reject(new Error("no network")),
    Intl,
    AbortController,
    performance: { now: () => 0 },
    CSS: { escape: (value) => String(value) },
    ...extra,
  });
  return { context, elements };
}

const call = (context, source) => vm.runInContext(source, context);

// Inputs that reach each branch of the rule: the box, the pictures on screen, and the text and
// pictures parked for other tasks, with ids that read like the words null and undefined.
function recordTypedInput() {
  const { context, elements } = loadPage();
  const box = element("feedback-text");
  elements.set("feedback-text", box);
  const apply = call(
    context,
    `(function (input) {
      selectedImages = new Array(input.shown_images).fill({});
      taskTextareaContents = {};
      taskImages = {};
      for (const entry of input.per_task) {
        if (entry.text !== null) taskTextareaContents[entry.id] = entry.text;
        if (entry.images !== null) taskImages[entry.id] = new Array(entry.images).fill({});
      }
      activeTaskId = input.active;
    })`,
  );
  const run = (input) => {
    box.value = input.box_text;
    apply(input);
    return { ...input, typed: call(context, "_hasTypedInput()") };
  };

  const r = rng(11);
  const ids = ["a", "b", "c", "t1", "null", "undefined", "0", " ", "x y", "🙂", "A", "task-2"];
  const texts = [null, "", " ", "\n\t", "\u00a0", "\ufeff", "\u2028", "\u3000", "\u001c", "\u0085", "hi", " hi ", "0", "中", ...trickyStrings(5, 12, 6)];
  const cases = [];
  const add = (input) => cases.push(run(input));

  add({ box_text: "", shown_images: 0, per_task: [], active: null });
  add({ box_text: "x", shown_images: 0, per_task: [], active: null });
  add({ box_text: "", shown_images: 1, per_task: [], active: null });
  add({ box_text: "  \n", shown_images: 0, per_task: [{ id: "a", text: "x", images: null }], active: "a" });
  add({ box_text: "", shown_images: 0, per_task: [{ id: "a", text: "x", images: null }], active: "b" });
  add({ box_text: "", shown_images: 0, per_task: [{ id: "a", text: null, images: 2 }], active: "b" });
  add({ box_text: "", shown_images: 0, per_task: [{ id: "a", text: null, images: 0 }], active: "b" });
  // `String(activeTaskId)` is "null" before a task is on screen, so a task of that name is skipped.
  add({ box_text: "", shown_images: 0, per_task: [{ id: "null", text: "kept", images: null }], active: null });
  add({ box_text: "", shown_images: 0, per_task: [{ id: "undefined", text: "kept", images: null }], active: null });
  add({ box_text: "", shown_images: 0, per_task: [{ id: "null", text: "kept", images: null }], active: "x" });
  for (let n = 0; n < 700; n += 1) {
    const count = r.int(0, 4);
    const chosen = [];
    while (chosen.length < count) {
      const id = r.pick(ids);
      if (!chosen.includes(id)) chosen.push(id);
    }
    add({
      box_text: r.chance(0.5) ? "" : r.pick(texts) ?? "",
      shown_images: r.chance(0.8) ? 0 : r.int(1, 2),
      per_task: chosen.map((id) => ({
        id,
        text: r.pick(texts),
        images: r.chance(0.6) ? null : r.int(0, 2),
      })),
      active: r.chance(0.25) ? null : r.pick(ids),
    });
  }
  return cases;
}

// Addresses that name a task in each of the three parameters, the words of the test request,
// white space, bad escapes and the limit of 200 UTF-16 units.
function recordDeepLink() {
  const { context } = loadPage();
  const location = {};
  context.window.location = location;
  const run = (search) => {
    location.search = search;
    call(context, "barkTestOpenedPending = false");
    const id = call(context, "getDeepLinkedTaskIdFromUrl()");
    const bark = call(context, "barkTestOpenedPending");
    const params = new URLSearchParams(search);
    const get = (name) => params.get(name);
    return {
      search,
      params: { aiia_test: get("aiia_test"), task_id: get("task_id"), taskId: get("taskId"), tid: get("tid") },
      id,
      bark_pending: bark,
    };
  };

  const astral = "😀";
  const fixed = [
    "",
    "?",
    "?task_id=a",
    "?taskId=b",
    "?tid=c",
    "?task_id=&taskId=b",
    "?task_id=&taskId=&tid=c",
    "?task_id=%20a%20",
    "?task_id=a+b",
    "?task_id=a%2Bb",
    "?task_id=a&task_id=b",
    "?task_id",
    "?&&task_id=a&&",
    "?task%5Fid=a",
    "?TASK_ID=a",
    "?tid=c&taskId=b&task_id=a",
    "?task_id=%E4%B8%AD%E6%96%87",
    "?task_id=%zz",
    "?task_id=%E0%A4%A",
    "?task_id=%0A%09x%0D",
    "?task_id=%C2%A0x%C2%A0",
    "?task_id=%EF%BB%BFx",
    "?aiia_test=1&task_id=a",
    "?aiia_test=true",
    "?aiia_test=TRUE",
    "?aiia_test=yes",
    "?aiia_test=%20Yes%20",
    "?aiia_test=0&task_id=a",
    "?aiia_test=no&tid=c",
    "?aiia_test=&task_id=a",
    "?aiia_test=2",
    `?task_id=${"a".repeat(200)}`,
    `?task_id=${"a".repeat(201)}`,
    `?task_id=${encodeURIComponent(astral.repeat(100))}`,
    `?task_id=${encodeURIComponent(astral.repeat(101))}`,
    `?task_id=${encodeURIComponent(` ${"a".repeat(200)} `)}`,
    `?task_id=${encodeURIComponent(` ${"a".repeat(201)} `)}`,
    "?task_id=a#frag",
    "?x=1;task_id=a",
  ];
  const cases = fixed.map(run);
  const r = rng(23);
  const names = ["task_id", "taskId", "tid", "aiia_test", "other"];
  const values = trickyStrings(41, 60, 10);
  for (let n = 0; n < 500; n += 1) {
    const parts = [];
    const count = r.int(0, 4);
    for (let k = 0; k < count; k += 1) {
      const name = r.pick(names);
      const value = name === "aiia_test" && r.chance(0.6) ? r.pick(["1", "true", "yes", "0", "no", " YES ", ""]) : r.pick(values);
      parts.push(`${name}=${encodeURIComponent(value)}`);
    }
    cases.push(run(parts.length ? `?${parts.join("&")}` : ""));
  }
  return cases;
}

// Every state of the pill with no translation, with all of them, with empty ones, with the key as
// the text and with one key only.
const PILL_KEYS = [
  "page.sseStatus.label",
  "page.sseStatus.connected",
  "page.sseStatus.reconnecting",
  "page.sseStatus.disconnected",
  "page.sseStatus.labelDisconnected",
];

function recordPill() {
  const { context, elements } = loadPage();
  const indicator = element("sse-status-indicator");
  indicator.label = element("label");
  elements.set("sse-status-indicator", indicator);
  let table = {};
  context.window.AIIA_I18N = { t: (key) => (Object.hasOwn(table, key) ? table[key] : key) };

  const run = (state, entries) => {
    table = { ...entries };
    indicator.attributes = {};
    indicator.label.attributes = {};
    indicator.label.textContent = "";
    call(context, `_setSseStatus(${JSON.stringify(state)})`);
    return {
      state,
      table: entries,
      attributes: { ...indicator.attributes },
      label_i18n: indicator.label.attributes["data-i18n"] ?? null,
      label_text: indicator.label.textContent,
    };
  };

  const states = ["connected", "reconnecting", "disconnected"];
  const cases = [];
  for (const state of states) {
    cases.push(run(state, {}));
    cases.push(run(state, Object.fromEntries(PILL_KEYS.map((key) => [key, `T:${key}`]))));
    cases.push(run(state, Object.fromEntries(PILL_KEYS.map((key) => [key, ""]))));
    cases.push(run(state, Object.fromEntries(PILL_KEYS.map((key) => [key, key]))));
    for (const key of PILL_KEYS) cases.push(run(state, { [key]: "only this" }));
  }
  const r = rng(31);
  const words = ["", " ", "Live", "已连接", "Reconnecting…", ...trickyStrings(9, 10, 8)];
  for (let n = 0; n < 240; n += 1) {
    const entries = {};
    for (const key of PILL_KEYS) {
      const mode = r.int(0, 3);
      if (mode === 1) entries[key] = r.pick(words);
      else if (mode === 2) entries[key] = key;
    }
    cases.push(run(r.pick(states), entries));
  }
  return cases;
}

// Answers of the server that replace the prompts, and answers that leave them alone.
async function recordPrompts() {
  const cases = [];
  const full = { frontend_countdown: 90, resubmit_prompt: "again", prompt_suffix: "!", resubmit_followups: ["a"], resubmit_mode: "fixed", prompt_suffix_presets: [] };
  const answers = [
    { name: "success with the file", http: { ok: true, status: 200 }, body: { status: "success", config: full, meta: { config_file: "/home/me/config.toml" } } },
    { name: "success without meta", http: { ok: true, status: 200 }, body: { status: "success", config: full } },
    { name: "success with meta but no file", http: { ok: true, status: 200 }, body: { status: "success", config: full, meta: { override_env: "X" } } },
    { name: "success with an empty file", http: { ok: true, status: 200 }, body: { status: "success", config: full, meta: { config_file: "" } } },
    { name: "success with a null meta", http: { ok: true, status: 200 }, body: { status: "success", config: full, meta: null } },
    { name: "an empty config object", http: { ok: true, status: 200 }, body: { status: "success", config: {} } },
    { name: "a null config", http: { ok: true, status: 200 }, body: { status: "success", config: null } },
    { name: "no config", http: { ok: true, status: 200 }, body: { status: "success" } },
    { name: "status error", http: { ok: true, status: 200 }, body: { status: "error", config: full, meta: { config_file: "/x" } } },
    { name: "no status", http: { ok: true, status: 200 }, body: { config: full, meta: { config_file: "/x" } } },
    { name: "an uppercase status", http: { ok: true, status: 200 }, body: { status: "Success", config: full } },
    { name: "http 500", http: { ok: false, status: 500 }, body: { status: "success", config: full, meta: { config_file: "/x" } } },
    { name: "http 429", http: { ok: false, status: 429 }, body: { status: "success", config: full } },
    { name: "json that is not an object", http: { ok: true, status: 200 }, body: [1, 2] },
    { name: "json null", http: { ok: true, status: 200 }, body: null },
    { name: "a body that is not json", http: { ok: true, status: 200 }, body: "throw" },
    { name: "a file with unicode", http: { ok: true, status: 200 }, body: { status: "success", config: full, meta: { config_file: "/home/中文/配置 file.toml" } } },
  ];
  for (const answer of answers) {
    const { context, elements } = loadPage({
      fetchWithTimeout: async () => ({
        ok: answer.http.ok,
        status: answer.http.status,
        json: async () => {
          if (answer.body === "throw") throw new SyntaxError("Unexpected token");
          return answer.body;
        },
      }),
    });
    const path = element("config-file-path");
    path.value = "keep me";
    path.attributes["data-i18n-value"] = "page.configFile";
    elements.set("config-file-path", path);
    const sentinel = { sentinel: true };
    context.window.feedbackPrompts = sentinel;
    await call(context, "fetchFeedbackPromptsFresh()");
    cases.push({
      name: answer.name,
      http: answer.http,
      body: answer.body,
      accepted: context.window.feedbackPrompts !== sentinel,
      file_value: path.value,
      file_key_removed: !("data-i18n-value" in path.attributes),
    });
  }
  return cases;
}

const data = {
  typed_input: recordTypedInput(),
  deep_link: recordDeepLink(),
  pill: recordPill(),
  prompts: await recordPrompts(),
};
writeVectors("ui_s2_live", data);
