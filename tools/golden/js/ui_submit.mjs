// Record the rules of the Submit button and of the answer that a countdown sends, from the old page.
//
// The real `app.js` and `multi_task.js` run in one Node `vm` context with a fake document
// (`_submit_page.mjs`). A recorder case calls the page function itself, with spies where it would
// reach the network or the screen, and writes the inputs with what the function did. The Rust
// replay is `crates/aiia-ui-core/tests/vectors_ui_submit.rs`.
//
// Groups:
//   fetch_error     `_classifyFetchError`: the status key for a failed request.
//   http_status     `_classifyHttpResponse`: the status key for a refused request.
//   target_current  `isSubmitTargetStillCurrent`.
//   button_url      The address that `submitFeedback` posts to.
//   task_answer     The request that `submitTaskFeedback` builds: address, timeout and form fields.
//   extend          The request that `maybeAutoExtendCountdownForTyping` sends.
//   failure         `_showSubmitFailure`: the text that goes to the status line.
//   card_text       `_restoreCardText`: what a card text becomes when the card is left.
//
// Output: contract/vectors/ui_submit.json.
//
//     node tools/golden/js/ui_submit.mjs

import vm from "node:vm";
import { rng, trickyStrings, writeVectors } from "./_util.mjs";
import { El, installTranslation, KEY_MARK, makePage } from "./_submit_page.mjs";

const page = makePage();
const { context, make } = page;
installTranslation(context);

// ---- the classes of a failed request ----

const NAMES = [undefined, "", "AbortError", "TimeoutError", "TypeError", "SyntaxError", "Error", "RangeError", "typeerror", "TypeError "];
const MESSAGES = [
  undefined,
  "",
  "Failed to fetch",
  "failed to fetch",
  "FAILED TO FETCH",
  "NetworkError when attempting to fetch resource.",
  "networkerror",
  "Load failed",
  "load failed",
  "Network request failed",
  "Unexpected token < in JSON at position 0",
  "xx failed to fetch yy",
  "İ load failed",
  "Cannot read properties of null (reading 'message')",
];

function errorObject(spec) {
  const error = {};
  if ("name" in spec) error.name = spec.name;
  if ("message" in spec) error.message = spec.message;
  return error;
}

const fetchErrorCases = [];
for (const name of NAMES) {
  for (const message of MESSAGES) {
    const spec = {};
    if (name !== undefined) spec.name = name;
    if (message !== undefined) spec.message = message;
    fetchErrorCases.push({ error: spec, want: context._classifyFetchError(errorObject(spec)) });
  }
}
// A request with no error object at all: `null`, `undefined`, and the other falsy values.
for (const [label, value] of [["null", null], ["undefined", undefined], ["zero", 0], ["empty", ""], ["false", false]]) {
  fetchErrorCases.push({ error: null, falsy: label, want: context._classifyFetchError(value) });
}

// ---- the classes of a refused request ----

const STATUSES = [0, 99, 100, 199, 200, 201, 204, 299, 301, 304, 399, 400, 401, 402, 403, 404, 405, 408, 409, 410, 413, 422, 429, 499, 500, 501, 502, 503, 504, 505, 511, 599, 600, 999];
const httpStatusCases = STATUSES.map((status) => ({ status, want: context._classifyHttpResponse({ status }) ?? null }));

// ---- the task that an answer was meant for ----

const IDS = [undefined, null, "", "a", "b", "t1", "0"];
const targetCases = [];
for (const target of IDS) {
  for (const active of IDS) {
    context.window.activeTaskId = active === undefined ? undefined : active;
    const input = { active: active ?? null };
    if (target !== undefined) input.target = target;
    targetCases.push({ ...input, want: context.isSubmitTargetStillCurrent(target) });
  }
}

// ---- the addresses ----

const TASK_IDS = ["t1", "a b/c?d#e", "中文", "😀", "%", "a+b", "'()*!~", "x".repeat(70), "a_b-c.d", "../../x", "\u0000", "a\nb"];

// The address of the Submit button comes from the active task. The button runs against a page
// that holds one box with a word in it, and `fetchWithTimeout` is the spy that ends the call.
function buttonAddress(active) {
  make("submit-btn", "button");
  make("feedback-text", "textarea").value = "x";
  context.window.activeTaskId = active;
  context.selectedImages = [];
  const seen = [];
  context.fetchWithTimeout = async (url, init, timeoutMs) => {
    seen.push({ url, method: init.method, timeout: timeoutMs, body: init.body instanceof FormData });
    throw new Error("stop here");
  };
  context.showStatus = () => {};
  context.hideInlineStatus = () => {};
  return context.submitFeedback().then(() => {
    page.registry.delete("submit-btn");
    page.registry.delete("feedback-text");
    return seen;
  });
}

const buttonUrlCases = [];
for (const active of [null, undefined, "", ...TASK_IDS]) {
  const seen = await buttonAddress(active);
  if (seen.length !== 1) throw new Error(`the button sent ${seen.length} requests`);
  // The page script is loaded again for the next group, so the button gets a fresh capture.
  buttonUrlCases.push({ active: active ?? null, want: seen[0] });
  vm.runInContext("SUBMIT_BTN_ORIGINAL_HTML = null", context);
}

// ---- the form of an answer ----

function fileOf(name) {
  return new File(["bytes"], name, { type: "image/png" });
}

// The images of a case: a file, an image without a file, a hole. A hole is an index that the array
// does not have, which `waitForImageProcessing` may leave when it drops an image.
function imageList(spec) {
  const list = [];
  spec.forEach((item, index) => {
    if (item === "hole") {
      list.length = index + 1;
    } else if (item === "file") {
      list[index] = { file: fileOf(`image-${index}.png`) };
    } else {
      list[index] = { file: null };
    }
  });
  return list;
}

function describeForm(body) {
  return [...body.entries()].map(([name, value]) => [name, typeof value === "string" ? value : { file: value.name }]);
}

async function taskAnswer(taskId, text, options, images, onlyPrompt) {
  context.window.activeTaskId = null;
  const seen = [];
  context.fetchWithTimeout = async (url, init, timeoutMs) => {
    seen.push({ url, method: init.method, timeout: timeoutMs, fields: describeForm(init.body) });
    throw new Error("stop here");
  };
  context.showStatus = () => {};
  context.requestFeedbackInputFocus = () => {};
  await context.submitTaskFeedback(taskId, text, options, imageList(images), onlyPrompt);
  if (seen.length !== 1) throw new Error(`the answer sent ${seen.length} requests`);
  return seen[0];
}

const r = rng(20261203);
const TEXTS = ["", "hello", "  padded  ", "line\nbreak", "中文 😀", "a=b&c", "\"quoted\"", "\u2028", ...trickyStrings(77, 6, 10)];
const OPTION_SETS = [[], ["Yes"], ["Yes", "No"], ["a,b", "\"q\""], ["中文", "😀"], ["line\nbreak"]];
const IMAGE_SETS = [[], ["file"], ["file", "file"], ["none"], ["file", "none", "file"], ["hole", "file"], ["file", "hole", "hole", "file"], ["none", "hole", "file"]];

const taskAnswerCases = [];
for (const taskId of TASK_IDS) {
  const input = { task_id: taskId, text: "hi", options: [], images: [], only_prompt: false };
  taskAnswerCases.push({ ...input, want: await taskAnswer(taskId, "hi", [], [], false) });
}
for (let index = 0; index < 160; index += 1) {
  const input = {
    task_id: r.pick(TASK_IDS),
    text: r.pick(TEXTS),
    options: r.pick(OPTION_SETS),
    images: r.pick(IMAGE_SETS),
    only_prompt: r.chance(0.3),
  };
  taskAnswerCases.push({ ...input, want: await taskAnswer(input.task_id, input.text, input.options, input.images, input.only_prompt) });
}
// The same form from the Submit button: it has no `auto_resubmit` field.
const buttonFormCases = [];
for (let index = 0; index < 60; index += 1) {
  const spec = { text: r.pick(TEXTS.slice(1)), options: r.pick(OPTION_SETS), images: r.pick(IMAGE_SETS) };
  make("submit-btn", "button");
  const box = make("feedback-text", "textarea");
  const container = make("options-container", "div");
  box.value = spec.text;
  spec.options.forEach((label) => {
    const check = new El("", "input");
    check.value = label;
    check.checked = true;
    container.appendChild(check);
  });
  context.window.activeTaskId = "t1";
  context.selectedImages = imageList(spec.images);
  const seen = [];
  context.fetchWithTimeout = async (url, init, timeoutMs) => {
    seen.push({ url, timeout: timeoutMs, fields: describeForm(init.body) });
    throw new Error("stop here");
  };
  context.showStatus = () => {};
  context.hideInlineStatus = () => {};
  await context.submitFeedback();
  for (const id of ["submit-btn", "feedback-text", "options-container"]) page.registry.delete(id);
  vm.runInContext("SUBMIT_BTN_ORIGINAL_HTML = null", context);
  // A page whose text is blank, with no option and no file in any image, sends nothing.
  buttonFormCases.push({ ...spec, want: seen.length === 0 ? null : seen[0] });
}

// ---- the extension that typing asks for ----

function extendRequest(taskId) {
  const seen = [];
  context.window.activeTaskId = taskId;
  context.window.currentTasks = [{ task_id: taskId, auto_resubmit_timeout: 60 }];
  context.currentTasks = context.window.currentTasks;
  context.window.lastFeedbackTypingAtMs = Date.now();
  context.window.lastFeedbackTypingTaskId = taskId;
  context.window.__aiiaTypingAutoExtendInFlight = false;
  context.window.__aiiaTypingAutoExtendBlocked = {};
  context.window.__aiiaTypingAutoExtendNextAtMs = 0;
  context.fetch = (url, init) => {
    seen.push({ url, method: init.method, headers: init.headers, body: init.body });
    return new Promise(() => {});
  };
  context.maybeAutoExtendCountdownForTyping(taskId, 10);
  return seen;
}

const extendCases = TASK_IDS.map((taskId) => {
  const seen = extendRequest(taskId);
  if (seen.length !== 1) throw new Error(`the extension sent ${seen.length} requests`);
  return { task_id: taskId, want: seen[0] };
});

// ---- the words of a refused answer ----

function failureText(response, result, error) {
  const shown = [];
  context.showStatus = (text, kind) => shown.push({ text, kind });
  context._showSubmitFailure(response, result, error);
  if (shown.length !== 1) throw new Error(`the failure showed ${shown.length} messages`);
  return shown[0];
}

const RESULTS = [
  { label: "missing" },
  { label: "value", value: null },
  { label: "value", value: {} },
  { label: "value", value: { message: "The task was answered elsewhere." } },
  { label: "value", value: { message: "" } },
  { label: "value", value: { message: 5 } },
  { label: "value", value: { message: null } },
  { label: "value", value: { message: ["a"] } },
  { label: "value", value: { message: "中文 😀" } },
  { label: "value", value: { error: "task_already_answered" } },
  { label: "value", value: "plain text" },
  { label: "value", value: 5 },
  { label: "value", value: [] },
  { label: "value", value: true },
];
const FAILURE_STATUSES = [null, 200, 400, 401, 403, 404, 409, 413, 422, 429, 500, 502, 503, 504, 599];
const FAILURE_ERRORS = [null, { name: "TypeError", message: "Failed to fetch" }, { name: "SyntaxError", message: "Unexpected end of JSON input" }, { name: "TimeoutError", message: "signal timed out" }, { name: "TypeError", message: "x is not a function" }, { name: "Error", message: "boom" }];

const failureCases = [];
for (const status of FAILURE_STATUSES) {
  for (const result of RESULTS) {
    for (const error of FAILURE_ERRORS) {
      if (error !== null && status !== null) continue;
      const input = { status, error };
      if (result.label === "value") input.result = result.value;
      const response = status === null ? null : { status };
      const resultValue = result.label === "missing" ? undefined : result.value;
      failureCases.push({ ...input, want: failureText(response, resultValue, error) });
    }
  }
}

// ---- a card text that is given back ----

function restoredCardText(key, text, table) {
  context.window.AIIA_I18N.t = (name) => (name in table ? table[name] : name);
  const element = new El("", "h2");
  element.textContent = "changed by the card";
  element.setAttribute("data-i18n", "status.closedTitle");
  context._restoreCardText({ element, i18nKey: key, text });
  installTranslation(context);
  return { attr: element.getAttribute("data-i18n"), text: element.textContent };
}

const cardTextCases = [];
for (const key of [null, "", "page.noContent.title", "k"]) {
  // A card text without a key is given back as it was, so the table is never asked.
  const translations = key ? [null, "Translated", "", "Waiting for your AI", "中文"] : [null];
  for (const text of ["Waiting for your AI", "", "中文"]) {
    for (const translation of translations) {
      const table = translation === null ? {} : { [key]: translation };
      cardTextCases.push({ key, text, translation, want: restoredCardText(key, text, table) });
    }
  }
}

// ---- what the page does when the answer comes back ----

// A reply as `fetch` gives it: `json()` rejects with a SyntaxError when the text is not JSON.
function replyOf(status, body) {
  return { ok: status >= 200 && status < 300, status, json: async () => JSON.parse(body) };
}

// What a status line shows is what `textContent` makes of the value that was passed.
function shownText(value) {
  const sink = new El("", "div");
  sink.textContent = value;
  return sink.textContent;
}

const REPLY_STATUSES = [200, 204, 400, 401, 404, 409, 413, 500, 502, 503, 504];
const REPLY_BODIES = [
  '{"message":"Sent"}', '{"message":5}', '{"message":0}', '{"message":""}', '{"message":["a"]}',
  '{"message":null}', '{"message":"中文 😀"}', "{}", "null", "5", '"text"', "[]", "true",
  '{"success":true}', '{"success":false}', '{"success":1}', '{"success":"yes"}', '{"success":0}',
  '{"error":"task_already_answered"}', '{"error":"other"}', "<html>", "",
];

function spyOnScreen(shown, counts) {
  context.showStatus = (text, kind) => shown.push({ text: shownText(text), kind });
  context.hideInlineStatus = () => {};
  context.requestFeedbackInputFocus = () => {
    counts.focus += 1;
  };
}

async function buttonReply(status, body, { active, switched }) {
  const shown = [];
  spyOnScreen(shown, { focus: 0 });
  make("submit-btn", "button");
  const box = make("feedback-text", "textarea");
  box.value = "answer";
  const container = make("options-container", "div");
  const tick = new El("", "input");
  tick.value = "Yes";
  tick.checked = true;
  container.appendChild(tick);
  context.window.activeTaskId = active;
  context.selectedImages = [{ file: fileOf("a.png") }];
  context.taskTextareaContents = { t1: "saved" };
  context.taskOptionsStates = { t1: [true] };
  context.taskImages = { t1: [{}] };
  let counterRefreshed = false;
  let imagesCleared = false;
  let refreshed = 0;
  context.refreshFeedbackCharCounter = () => {
    counterRefreshed = true;
  };
  context.clearAllImages = () => {
    imagesCleared = true;
  };
  context.refreshTasksList = async () => {
    refreshed += 1;
  };
  context.fetchWithTimeout = async () => {
    if (switched) context.window.activeTaskId = "other";
    return replyOf(status, body);
  };
  await context.submitFeedback();
  const want = {
    shown: [...shown],
    textarea_cleared: box.value === "",
    counter_refreshed: counterRefreshed,
    options_unchecked: tick.checked === false,
    images_cleared: imagesCleared,
    saved_cleared:
      !("t1" in context.taskTextareaContents) &&
      !("t1" in context.taskOptionsStates) &&
      !("t1" in context.taskImages),
    refreshed,
    button_enabled: page.registry.get("submit-btn").disabled === false,
  };
  for (const id of ["submit-btn", "feedback-text", "options-container"]) page.registry.delete(id);
  vm.runInContext("SUBMIT_BTN_ORIGINAL_HTML = null", context);
  return want;
}

const buttonReplyCases = [];
for (const status of REPLY_STATUSES) {
  for (const body of REPLY_BODIES) {
    for (const where of [
      { active: "t1", switched: false },
      { active: "t1", switched: true },
      { active: null, switched: false },
      { active: null, switched: true },
    ]) {
      buttonReplyCases.push({ status, body, ...where, want: await buttonReply(status, body, where) });
    }
  }
}

const OPEN_TASKS = [
  { task_id: "t1", status: "active" },
  { task_id: "done", status: "completed" },
  { task_id: "b", status: "pending" },
  { task_id: "c", status: "pending" },
];

async function taskReply(status, body, { active, onlyPrompt, sse }) {
  const shown = [];
  const counts = { focus: 0 };
  spyOnScreen(shown, counts);
  const box = make("feedback-text", "textarea");
  box.value = "typed";
  context.window.activeTaskId = active;
  context.selectedImages = [{ file: fileOf("a.png") }];
  context.taskCountdowns = { t1: { remaining: 5 } };
  context.taskTextareaContents = { t1: "saved" };
  context.taskOptionsStates = { t1: [true] };
  context.taskImages = { t1: [{}] };
  context.window.currentTasks = OPEN_TASKS;
  context.currentTasks = OPEN_TASKS;
  vm.runInContext(`_sseConnected = ${sse}`, context);
  let countdownCleared = false;
  let imagesCleared = false;
  let refreshed = 0;
  const switched = [];
  const timers = [];
  context._clearTaskCountdown = () => {
    countdownCleared = true;
  };
  context.clearAllImages = () => {
    imagesCleared = true;
  };
  context.refreshTasksList = async () => {
    refreshed += 1;
  };
  context.switchTask = (id) => switched.push(id);
  context.setTimeout = (fn, ms) => {
    timers.push({ fn, ms });
    return timers.length;
  };
  context.fetchWithTimeout = async () => replyOf(status, body);
  await context.submitTaskFeedback("t1", "typed", [], [], onlyPrompt);
  const afterCall = { refreshed, switched: [...switched] };
  for (const timer of timers) await timer.fn();
  const want = {
    shown: [...shown],
    focus: counts.focus,
    countdown_cleared: countdownCleared,
    saved_cleared:
      !("t1" in context.taskTextareaContents) &&
      !("t1" in context.taskOptionsStates) &&
      !("t1" in context.taskImages),
    textarea_cleared: box.value === "",
    images_cleared: imagesCleared,
    refreshed_now: afterCall.refreshed,
    timers: timers.map((timer) => timer.ms),
    refreshed_after_timers: refreshed,
    switched: switched,
  };
  page.registry.delete("feedback-text");
  return want;
}

const taskReplyCases = [];
for (const status of REPLY_STATUSES) {
  for (const body of REPLY_BODIES) {
    for (const active of [null, "t1", "other"]) {
      for (const onlyPrompt of [false, true]) {
        const where = { active, onlyPrompt, sse: false };
        taskReplyCases.push({ status, body, ...where, want: await taskReply(status, body, where) });
      }
    }
  }
}
// With the task stream connected the page leaves the list reads to the stream.
for (const status of [200, 409]) {
  for (const body of ['{"success":true}', '{"error":"task_already_answered"}', "{}"]) {
    for (const active of [null, "t1", "other"]) {
      for (const onlyPrompt of [false, true]) {
        const where = { active, onlyPrompt, sse: true };
        taskReplyCases.push({ status, body, ...where, want: await taskReply(status, body, where) });
      }
    }
  }
}

const marked = KEY_MARK;
writeVectors("ui_submit", {
  source: "static/js/app.js and static/js/multi_task.js",
  key_mark: marked,
  fetch_error: fetchErrorCases,
  http_status: httpStatusCases,
  target_current: targetCases,
  button_url: buttonUrlCases,
  task_answer: taskAnswerCases,
  button_form: buttonFormCases,
  extend: extendCases,
  failure: failureCases,
  card_text: cardTextCases,
  button_reply: buttonReplyCases,
  task_reply: taskReplyCases,
});
