// Step 3: the panel of the extension in a browser, against each server.
//
// `openPanel` (panel.mjs) puts the real extension, the real page and the server together. For each
// engine (Chromium, WebKit) and each server (Rust, oracle) one story runs the checks below in
// order, with a fresh server, a fresh browser context and their own ports and state.
//
// Usage: node tools/vscode-connect/page.mjs [--out FILE] [--target rust|oracle] [--engine chromium|webkit]

import assert from "node:assert/strict";

import {
  Results,
  Story,
  WEBVIEW_ORIGIN,
  api,
  canonical,
  loadPlaywright,
  oracleMissing,
  parseArgs,
  scrub,
  startFakeBark,
  startServer,
} from "./lib.mjs";
import { compileExtension } from "./ext.mjs";
import { openPanel } from "./panel.mjs";

const TEST = "tools/vscode-connect/page.mjs";

// A 1 by 1 PNG, the same bytes for every story.
const PNG_BASE64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==";
const PNG = Buffer.from(PNG_BASE64, "base64");

const CHECKS = [
  ["P01", "the panel loads, says ready and shows the server as connected"],
  ["P02", "the tasks are shown: tabs, text, options and the image of the prompt"],
  ["P03", "a click on a waiting task tab activates it on the server"],
  ["P04", "a task created over HTTP shows up without a reload"],
  ["P05", "a task answered elsewhere leaves the panel"],
  ["P06", "an answer with an option and text reaches the server"],
  ["P07", "an answer with an image reaches the server with the same bytes"],
  ["P08", "an answer with an option only reaches the server"],
  ["P09", "the settings show what the server has (notification config)"],
  ["P10", "a changed notification setting is saved on the server"],
  ["P11", "the settings show and save the feedback prompts"],
  ["P12", "the Bark test reaches the server and the server pushes to Bark"],
  ["P13", "the slash menu asks for the skills"],
  ["P14", "the code button asks the host for the clipboard and inserts it"],
  ["P15", "every request with the panel origin got the same CORS answer as the oracle gives (summary)"],
  ["P16", "the messages that the page posted to the host (summary)"],
];

// ---- helpers for the page --------------------------------------------------------------------

const tabLabels = (page) => page.$$eval("#tasksTabsScroll .task-tab", (tabs) => tabs.map((tab) => tab.textContent.trim()));
const activeLabel = (page) => page.$$eval("#tasksTabsScroll .task-tab.active", (tabs) => tabs.map((tab) => tab.textContent.trim()));
const optionRows = (page) =>
  page.$$eval("#optionsContainer .option-item", (items) => items.map((item) => ({ text: item.textContent.trim(), selected: item.classList.contains("selected") })));

// Replace what differs between two runs of the same story: ports, the state directory.
function normalizer(ctx) {
  const pairs = [
    [ctx.server.state, "<state>"],
    [`127.0.0.1:${ctx.server.port}`, "<server>"],
    [`127.0.0.1:${ctx.panel.proxy.port}`, "<server>"],
    [`127.0.0.1:${ctx.panel.static.port}`, "<page>"],
    [`${ctx.bark.port}`, "<bark>"],
  ];
  return (value) => {
    let text = typeof value === "string" ? value : JSON.stringify(value);
    for (const [from, to] of pairs) text = text.split(from).join(to);
    text = text.replace(/\b(?:10|172|192)\.\d+\.\d+\.\d+\b/g, "<lan>");
    return typeof value === "string" ? text : JSON.parse(text);
  };
}

async function openSettings(ctx) {
  const { page } = ctx.panel;
  if (!(await page.locator("#settingsClose").isVisible())) await page.locator("#settingsBtn, #settingsBtnNoContent").first().click();
  await ctx.story.waitFor("the settings panel to be visible", () => page.locator("#settingsClose").isVisible());
}

async function closeSettings(ctx) {
  const { page } = ctx.panel;
  if (await page.locator("#settingsClose").isVisible()) await page.locator("#settingsClose").click();
  await ctx.story.waitFor("the settings panel to close", async () => !(await page.locator("#settingsClose").isVisible()));
}

const formValues = (page, ids) =>
  page.evaluate(
    (names) =>
      Object.fromEntries(
        names.map((id) => {
          const el = document.getElementById(id);
          return [id, !el ? null : el.type === "checkbox" ? el.checked : el.value];
        }),
      ),
    ids,
  );

// A task that the checks create and name themselves.
async function createTask(ctx, id, extra = {}) {
  const created = await api(ctx.server.base, "POST", "/api/tasks", {
    json: { task_id: id, prompt: `Question ${id}`, auto_resubmit_timeout: 0, ...extra },
  });
  assert.equal(created.status, 200, created.text);
}

const taskOf = async (ctx, id) => (await api(ctx.server.base, "GET", `/api/tasks/${encodeURIComponent(id)}`)).json.task;

// The server has handled a request of the panel once the proxy holds its answer. Waiting for that
// is waiting for the event itself. It asks the server nothing, so the rate limit of a route (10 a
// second) cannot refuse the check, as it would refuse a probe that polls the route every few
// milliseconds. `where` picks one of several requests that the page sends to the same route.
function answered(ctx, method, route, { from = 0, ms = 30000, where = () => true } = {}) {
  return ctx.story.waitFor(
    `the answer to ${method} ${route}`,
    () => ctx.panel.proxy.exchanges.slice(from).find((entry) => entry.method === method && entry.path === route && typeof entry.status === "number" && where(entry)),
    { ms },
  );
}

// Show the tab of task `id` and wait until the page has made it the task on screen.
async function showTask(ctx, id) {
  const { page } = ctx.panel;
  await ctx.story.waitFor(`the tab of ${id}`, async () => (await tabLabels(page)).includes(id));
  if ((await activeLabel(page))[0] !== id) await page.locator(`#tasksTabsScroll .task-tab[data-task-id="${id}"]`).click();
  await ctx.story.waitFor(`${id} to be the active tab`, async () => (await activeLabel(page))[0] === id);
}

// ---- the checks ------------------------------------------------------------------------------

const PROMPT_ONE = "# Pick one\n\nA **bold** question with `code` ![pic](/api/tasks/vsc-1/images/0)";

async function setup(ctx) {
  await createTask(ctx, "vsc-1", {
    prompt: PROMPT_ONE,
    predefined_options: ["alpha", "beta"],
    predefined_options_defaults: [false, true],
    prompt_images: [{ data: PNG_BASE64 }],
  });
  await createTask(ctx, "vsc-2", { prompt: "Second question" });
  await createTask(ctx, "vsc-3", { prompt: "Third question \u4efb\u52a1" });
}

const CHECK_FUNCTIONS = {
  async P01(ctx) {
    const { panel, story } = ctx;
    await story.waitFor("the ready message of the page", () => panel.posted.some((entry) => entry.message.type === "ready"), { ms: 40000 });
    await story.waitFor("the status light to say connected", () => panel.page.$eval("#statusLight", (el) => el.classList.contains("connected")), { ms: 30000 });
    // `/api/` paths are for the server. WebKit asks the page origin for the prompt image once
    // before the page gives the image its full address, and that request is not about a file.
    const missing = panel.static.served.filter((entry) => entry.status !== 200 && entry.path !== "/favicon.ico" && !entry.path.startsWith("/api/"));
    assert.deepEqual(missing, [], "the page asked for files that the static server does not have");
    const errors = panel.log.filter((line) => line.startsWith("[pageerror]"));
    assert.deepEqual(errors, [], "the page raised errors");
    assert.equal(panel.messages("ready").length, 1, "the page says ready once");
    return {
      ready: panel.messages("ready").length,
      statusText: (await panel.page.locator("#statusTextStandalone").textContent()).trim(),
      hostSaw: panel.host.events("webview.ready").length > 0,
    };
  },

  async P02(ctx) {
    const { panel, story } = ctx;
    const { page } = panel;
    await story.waitFor("three tabs", async () => (await tabLabels(page)).length === 3, { ms: 30000 });
    await story.waitFor("the prompt of the first task", async () => (await page.locator("#markdownContent h1").count()) > 0, { ms: 30000 });
    await story.waitFor("the prompt image", () => page.$eval("#markdownContent img", (img) => img.complete && img.naturalWidth > 0), { ms: 30000 });
    const normalize = normalizer(ctx);
    const image = await page.$eval("#markdownContent img", (img) => ({ src: img.getAttribute("src"), width: img.naturalWidth, height: img.naturalHeight }));
    const imageRequest = panel.proxy.exchanges.find((entry) => entry.path === "/api/tasks/vsc-1/images/0");
    assert.ok(imageRequest, "the proxy saw no request for the prompt image");
    assert.equal(imageRequest.status, 200);
    return {
      tabs: await tabLabels(page),
      active: await activeLabel(page),
      heading: (await page.locator("#markdownContent h1").textContent()).trim(),
      text: (await page.locator("#markdownContent p").first().textContent()).trim(),
      options: await optionRows(page),
      image: { ...image, src: normalize(image.src) },
      imageType: imageRequest.response["content-type"],
    };
  },

  async P03(ctx) {
    const { page } = ctx.panel;
    // The text of the task on screen. The page draws it a moment after the server has answered.
    const onScreen = async () => (await page.locator("#markdownContent").innerText()).trim();
    let from = ctx.panel.proxy.exchanges.length;
    await showTask(ctx, "vsc-2");
    const first = await answered(ctx, "POST", "/api/tasks/vsc-2/activate", { from });
    assert.equal(first.status, 200);
    assert.equal((await taskOf(ctx, "vsc-2")).status, "active");
    const listed = (await api(ctx.server.base, "GET", "/api/tasks")).json.tasks.map((task) => [task.task_id, task.status]);
    await ctx.story.waitFor("the prompt of vsc-2 on screen", async () => (await onScreen()).includes("Second question"));
    from = ctx.panel.proxy.exchanges.length;
    await showTask(ctx, "vsc-1");
    const second = await answered(ctx, "POST", "/api/tasks/vsc-1/activate", { from });
    assert.equal(second.status, 200);
    assert.equal((await taskOf(ctx, "vsc-1")).status, "active");
    await ctx.story.waitFor("the prompt of vsc-1 on screen", async () => (await onScreen()).includes("Pick one"));
    return { afterClickOnSecond: listed, shown: (await onScreen()).slice(0, 40) };
  },

  async P04(ctx) {
    const { page } = ctx.panel;
    const before = await tabLabels(page);
    await createTask(ctx, "live-1", { prompt: "Created while the panel is open" });
    await ctx.story.waitFor("the new tab", async () => (await tabLabels(page)).includes("live-1"));
    return { before, after: await tabLabels(page) };
  },

  async P05(ctx) {
    const { page } = ctx.panel;
    const active = (await activeLabel(page))[0];
    assert.equal(active, "vsc-1");
    const form = new FormData();
    form.append("feedback_text", "answered elsewhere");
    const answered = await api(ctx.server.base, "POST", "/api/tasks/vsc-1/submit", { form });
    assert.equal(answered.status, 200, answered.text);
    await ctx.story.waitFor("the tab of vsc-1 to leave", async () => !(await tabLabels(page)).includes("vsc-1"));
    await ctx.story.waitFor("another task to be shown", async () => (await activeLabel(page)).length === 1);
    return { tabs: await tabLabels(page), active: await activeLabel(page) };
  },

  async P06(ctx) {
    const { page } = ctx.panel;
    await createTask(ctx, "ans-text", { prompt: "Answer with an option and text", predefined_options: ["alpha", "beta"], predefined_options_defaults: [false, false] });
    await showTask(ctx, "ans-text");
    await page.locator("#optionsContainer .option-item", { hasText: "alpha" }).click();
    await page.locator("#feedbackText").fill("typed in the panel \u4efb\u52a1");
    const before = ctx.panel.proxy.exchanges.length;
    await page.locator("#submitBtn").click();
    const submit = await answered(ctx, "POST", "/api/tasks/ans-text/submit", { from: before });
    assert.equal(submit.status, 200);
    const task = await taskOf(ctx, "ans-text");
    assert.equal(task.status, "completed");
    return {
      result: task.result,
      submitStatus: submit.status,
      parts: submit.parts.map((part) => ({ name: part.name, text: part.text, filename: part.filename, type: part.type })),
    };
  },

  async P07(ctx) {
    const { page } = ctx.panel;
    await createTask(ctx, "ans-image", { prompt: "Answer with an image" });
    await showTask(ctx, "ans-image");
    await page.locator("#imageInput").setInputFiles({ name: "dot.png", mimeType: "image/png", buffer: PNG });
    await ctx.story.waitFor("the upload preview", async () => (await page.locator("#uploadedImages > *").count()) === 1, { ms: 20000 });
    // The page hands the images to the host from a debounced timer. Waiting for the message keeps
    // the story the same on every run: an answer that is quicker than the timer would skip it.
    const kept = () => ctx.panel.messages("keepImages");
    await ctx.story.waitFor("the page to hand the image to the host", () => kept().some((message) => (message.images["ans-image"] || []).length === 1), { ms: 20000 });
    const before = ctx.panel.proxy.exchanges.length;
    await page.locator("#submitBtn").click();
    const submit = await answered(ctx, "POST", "/api/tasks/ans-image/submit", { from: before });
    assert.equal(submit.status, 200);
    await ctx.story.waitFor("the page to tell the host that the image is gone", () => !(kept().at(-1).images["ans-image"] || []).length, { ms: 20000 });
    const task = await taskOf(ctx, "ans-image");
    assert.equal(task.status, "completed");
    const [image] = task.result.images;
    assert.ok(image, "no image in the result");
    assert.equal(Buffer.from(image.data, "base64").equals(PNG), true, "the bytes of the image changed on the way");
    return { user_input: task.result.user_input, selected_options: task.result.selected_options, image: { content_type: image.content_type, filename: image.filename, size: image.size } };
  },

  async P08(ctx) {
    const { page } = ctx.panel;
    await createTask(ctx, "ans-option", { prompt: "Answer with an option only", predefined_options: ["alpha", "beta"], predefined_options_defaults: [false, false] });
    await showTask(ctx, "ans-option");
    await page.locator("#optionsContainer .option-item", { hasText: "beta" }).click();
    const before = ctx.panel.proxy.exchanges.length;
    await page.locator("#submitBtn").click();
    const submit = await answered(ctx, "POST", "/api/tasks/ans-option/submit", { from: before });
    assert.equal(submit.status, 200);
    const task = await taskOf(ctx, "ans-option");
    assert.equal(task.status, "completed");
    return { result: task.result };
  },

  async P09(ctx) {
    const { page } = ctx.panel;
    const updated = await api(ctx.server.base, "POST", "/api/update-notification-config", {
      json: { enabled: false, bark_enabled: true, bark_url: ctx.bark.url, bark_device_key: "device-key-1", bark_group: "from-http", sound_volume: 33 },
    });
    assert.equal(updated.status, 200, updated.text);
    await openSettings(ctx);
    await ctx.story.waitFor("the settings to show the server values", async () => (await page.locator("#notifyBarkGroup").inputValue()) === "from-http", { ms: 20000 });
    const values = await formValues(page, ["notifyEnabled", "notifyMacOSNativeEnabled", "notifyBarkEnabled", "notifyBarkUrl", "notifyBarkDeviceKey", "notifyBarkGroup", "notifyBarkLevel", "notifyBarkAction"]);
    const normalize = normalizer(ctx);
    return normalize(values);
  },

  async P10(ctx) {
    const { page } = ctx.panel;
    await openSettings(ctx);
    await ctx.story.waitFor("the Bark fields to show", () => page.locator("#notifyBarkDeviceKey").isVisible(), { ms: 20000 });
    const before = ctx.panel.proxy.exchanges.length;
    await page.locator("#notifyMacOSNativeEnabled").click();
    await page.locator("#notifyBarkDeviceKey").fill("device-key-from-panel");
    await page.locator("#notifyBarkDeviceKey").blur();
    const post = await answered(ctx, "POST", "/api/update-notification-config", { from: before, where: (entry) => String(entry.bodyText).includes("device-key-from-panel") });
    assert.equal(post.status, 200);
    const config = (await api(ctx.server.base, "GET", "/api/get-notification-config")).json.config;
    assert.equal(config.bark_device_key, "device-key-from-panel");
    assert.equal(config.macos_native_enabled, false);
    await ctx.story.waitFor("the host to hear about the change", () => ctx.panel.messages("notificationSettingsChanged").length > 0, { ms: 20000 });
    const preflights = ctx.panel.proxy.exchanges.slice(before).filter((entry) => entry.kind === "preflight" && entry.path === "/api/update-notification-config");
    return { saved: normalizer(ctx)(config), preflighted: preflights.length > 0 };
  },

  async P11(ctx) {
    const { page } = ctx.panel;
    const set = await api(ctx.server.base, "POST", "/api/update-feedback-config", {
      json: { resubmit_prompt: "resubmit text from HTTP", prompt_suffix: "suffix from HTTP", frontend_countdown: 123 },
    });
    assert.equal(set.status, 200, set.text);
    await closeSettings(ctx);
    await openSettings(ctx);
    await ctx.story.waitFor("the feedback fields to show the server values", async () => (await page.locator("#feedbackResubmitPrompt").inputValue()) === "resubmit text from HTTP", { ms: 20000 });
    const loaded = await formValues(page, ["feedbackCountdown", "feedbackResubmitPrompt", "feedbackPromptSuffix", "feedbackResubmitMode"]);
    const before = ctx.panel.proxy.exchanges.length;
    await page.locator("#feedbackResubmitPrompt").fill("resubmit text from the panel");
    await page.locator("#feedbackResubmitPrompt").blur();
    const post = await answered(ctx, "POST", "/api/update-feedback-config", { from: before, where: (entry) => String(entry.bodyText).includes("resubmit text from the panel") });
    assert.equal(post.status, 200);
    const saved = (await api(ctx.server.base, "GET", "/api/get-feedback-prompts")).json;
    assert.equal(saved.config.resubmit_prompt, "resubmit text from the panel");
    return { loaded, saved: normalizer(ctx)(saved.config), meta: normalizer(ctx)(saved.meta) };
  },

  async P12(ctx) {
    const { page } = ctx.panel;
    await openSettings(ctx);
    await ctx.story.waitFor("the Bark test button", () => page.locator("#settingsTestBarkBtn").isVisible(), { ms: 20000 });
    const before = ctx.bark.requests.length;
    const exchanges = ctx.panel.proxy.exchanges.length;
    const notices = ctx.panel.messages("notify").length;
    await page.locator("#settingsTestBarkBtn").click();
    await ctx.story.waitFor("the push to reach the fake Bark server", () => ctx.bark.requests.length > before, { ms: 30000 });
    const call = ctx.panel.proxy.exchanges.slice(exchanges).find((entry) => entry.method === "POST" && entry.path === "/api/test-bark");
    assert.ok(call, "the panel never called /api/test-bark");
    await ctx.story.waitFor("the page to tell the host how the test went", () => ctx.panel.messages("notify").length > notices, { ms: 20000 });
    const notice = ctx.panel.messages("notify")[notices];
    const push = ctx.bark.requests[before];
    const normalize = normalizer(ctx);
    let body = push.body;
    try {
      body = JSON.parse(push.body);
    } catch {
      // keep the text
    }
    return {
      status: call.status,
      requestBody: call.bodyText ? normalize(JSON.parse(call.bodyText)) : null,
      push: { method: push.method, url: normalize(push.url), body: normalize(scrub(body, ["timestamp"])) },
      notice: { title: notice.event.title, message: notice.event.message, types: notice.event.types },
    };
  },

  async P13(ctx) {
    const { page } = ctx.panel;
    await closeSettings(ctx);
    await createTask(ctx, "slash-1", { prompt: "Type a slash" });
    await showTask(ctx, "slash-1");
    const before = ctx.panel.proxy.exchanges.length;
    await page.locator("#feedbackText").fill("");
    await page.locator("#feedbackText").pressSequentially("/");
    const call = await ctx.story.waitFor("the skills request", () => ctx.panel.proxy.exchanges.slice(before).find((entry) => entry.path.startsWith("/api/skills")), { ms: 20000 });
    await ctx.story.waitFor("the skills answer", () => typeof call.status === "number");
    return { status: call.status, acao: call.response["access-control-allow-origin"], type: call.response["content-type"] };
  },

  async P14(ctx) {
    const { page, posted } = ctx.panel;
    ctx.panel.host.state.clipboard = "const answer = 42;";
    await page.locator("#feedbackText").fill("");
    const before = posted.length;
    await page.locator("#insertCodeBtn").click();
    await ctx.story.waitFor("the request for the clipboard", () => posted.slice(before).some((entry) => entry.message.type === "requestClipboardText"));
    await ctx.story.waitFor("the code block in the text box", async () => (await page.locator("#feedbackText").inputValue()).includes("const answer = 42;"), { ms: 20000 });
    await ctx.story.waitFor("the info message of the page", () => posted.slice(before).some((entry) => entry.message.type === "showInfo"), { ms: 20000 });
    const request = posted.slice(before).find((entry) => entry.message.type === "requestClipboardText").message;
    assert.equal(typeof request.requestId, "string");
    const reply = ctx.panel.received.map((entry) => entry.message).find((message) => message.type === "clipboardText");
    assert.ok(reply, "the host never sent clipboardText");
    return {
      textBox: await page.locator("#feedbackText").inputValue(),
      reply: { type: reply.type, success: reply.success, text: reply.text, sameRequestId: reply.requestId === request.requestId },
      info: posted.slice(before).filter((entry) => entry.message.type === "showInfo").map((entry) => entry.message.message),
    };
  },
};

// The two summaries run last. They read what the proxy and the page recorded for the whole story.
export async function summarizeExchanges(ctx, { ms = 20000 } = {}) {
  const normalize = normalizer(ctx);
  const template = (route) => route.replace(/\/api\/tasks\/[^/?]+/, "/api/tasks/<id>").split("?")[0];
  // The page polls the server. A poll may be on its way at this moment: the proxy holds the
  // request and no answer yet, and a row for it would say that the server sent no CORS header.
  // Wait until every request has an answer or was dropped by the browser. A server that never
  // answers fails here, and the error names the request.
  await ctx.story.waitFor(
    "every request of the panel to have an answer",
    () => {
      const open = ctx.panel.proxy.exchanges.filter((entry) => entry.swapped && entry.status === null);
      if (open.length > 0) throw new Error(`still waiting for the answer to ${open.map((entry) => `${entry.method} ${entry.path}`).join(", ")}`);
      return true;
    },
    { ms },
  );
  const rows = new Set();
  for (const entry of ctx.panel.proxy.exchanges) {
    // A request that the browser dropped before the server answered has no answer to judge.
    if (!entry.swapped || entry.status === "abandoned") continue;
    const response = entry.response || {};
    const pick = (name) => response[name] ?? "-";
    rows.add(
      normalize(
        [
          entry.kind,
          entry.method,
          template(entry.path),
          entry.status,
          `acao=${pick("access-control-allow-origin")}`,
          `acam=${pick("access-control-allow-methods")}`,
          `acah=${pick("access-control-allow-headers")}`,
          `acac=${pick("access-control-allow-credentials")}`,
          `vary=${pick("vary")}`,
        ].join(" | "),
      ),
    );
  }
  return [...rows].sort();
}

// Lines that the page writes when two answers of the server reach it in one order and not in the
// other. A submit and the `task_changed` event that it causes travel on two connections, and no
// server promises which of them arrives first. When the event is first, the page already shows the
// next task when the answer comes, so it leaves that form alone and writes this line instead of
// clearing the form (`finishSuccessfulSubmit` in webview-ui.js). Both orders are right. A run that
// has the line on one side only has found no difference between the servers; it made P16 flip
// between runs (run 2 of 3 on e1d74d3f, Rust server, Chromium). The lines are left out of the
// summary. A line that is not on this list still counts.
const ORDER_DEPENDENT_LOGS = [/^Submitted .* but .* is on screen; form left untouched$/];

export function isOrderDependentLog(message) {
  return Boolean(message) && message.type === "log" && ORDER_DEPENDENT_LOGS.some((pattern) => pattern.test(String(message.message)));
}

export function summarizeMessages(ctx) {
  const normalize = normalizer(ctx);
  const shape = (message) => {
    const copy = { ...message };
    if (copy.type === "log" || copy.type === "showInfo") {
      copy.message = String(copy.message).replace(/\d+(\.\d+)?\s*ms/g, "<n> ms").replace(/\b\d{6,}\b/g, "<n>");
    }
    if (copy.type === "requestClipboardText") copy.requestId = "<id>";
    // The counts follow the moment of the post. The checks above prove the counts, so only the
    // fact that the page reported its state is compared here.
    if (copy.type === "tasksStats") return { type: copy.type, connected: copy.connected };
    if (copy.type === "keepImages") copy.images = Object.fromEntries(Object.entries(copy.images || {}).map(([id, list]) => [id, list.map((image) => ({ name: image.name, size: image.data.length }))]));
    if (copy.type === "notify") copy.event = scrub(copy.event, ["dedupeKey", "timestamp"]);
    return normalize(copy);
  };
  const posted = new Set(ctx.panel.posted.filter((entry) => !isOrderDependentLog(entry.message)).map((entry) => canonical(shape(entry.message))));
  const received = new Set(ctx.panel.received.map((entry) => canonical(shape({ ...entry.message, requestId: entry.message.requestId ? "<id>" : undefined }))));
  return { posted: [...posted].sort(), received: [...received].sort() };
}

// ---- one story -------------------------------------------------------------------------------

async function pageStory({ engine, target, playwright, buildDir, rec }) {
  const story = new Story(`page-${engine}-${target}`);
  let browser = null;
  try {
    try {
      browser = await playwright[engine].launch({ headless: true });
    } catch (error) {
      for (const [id, title] of CHECKS) rec.skip(id, title, `${engine} did not start: ${String(error.message).split("\n")[0]}`);
      return;
    }
    story.onClose(() => browser.close());
    const bark = await startFakeBark(story);
    const server = await startServer(target, { story });
    const ctx = { story, server, bark, panel: null };
    await setup(ctx);
    ctx.panel = await openPanel({ story, browser, server, buildDir, name: `${engine}-${target}` });
    for (const [id, title] of CHECKS) {
      if (id === "P15") {
        await rec.check(id, title, async () => {
          const rows = await summarizeExchanges(ctx);
          assert.ok(rows.length > 0, "the proxy recorded no request of the panel");
          const bad = rows.filter((row) => !row.includes(`acao=${WEBVIEW_ORIGIN}`) && !row.includes("/images/"));
          assert.deepEqual(bad, [], "a request of the panel did not get the panel origin back");
          return rows;
        });
      } else if (id === "P16") {
        await rec.check(id, title, async () => summarizeMessages(ctx));
      } else {
        await rec.check(id, title, () => CHECK_FUNCTIONS[id](ctx));
      }
    }
  } catch (error) {
    rec.record("P00", `story ${engine}/${target} could not run`, "fail", { detail: String(error.stack || error) });
  } finally {
    await story.close();
  }
}

// ---- main ------------------------------------------------------------------------------------

export async function main(argv = process.argv.slice(2)) {
  const args = parseArgs(argv);
  const engines = args.engines.length > 0 ? args.engines : ["chromium", "webkit"];
  const buildDir = compileExtension();
  let playwright = null;
  let missing = null;
  try {
    playwright = loadPlaywright();
  } catch (error) {
    missing = error.message;
  }
  const recorders = [];
  const running = [];
  for (const engine of engines) {
    for (const target of args.targets) {
      const rec = new Results({ out: args.out, step: "page", engine, target, test: TEST });
      recorders.push(rec);
      const why = missing || (target === "oracle" ? oracleMissing() : null);
      if (why) {
        for (const [id, title] of CHECKS) rec.skip(id, title, why);
        continue;
      }
      running.push(
        pageStory({ engine, target, playwright, buildDir, rec }).catch((error) =>
          rec.record("P00", `story ${engine}/${target} crashed`, "fail", { detail: String(error.stack || error) }),
        ),
      );
    }
  }
  await Promise.all(running);
  return recorders.reduce((sum, rec) => sum + rec.counts.fail, 0);
}

if (import.meta.url === `file://${process.argv[1]}`) {
  main().then(
    (failed) => process.exit(failed > 0 ? 1 : 0),
    (error) => {
      console.error(error);
      process.exit(1);
    },
  );
}
